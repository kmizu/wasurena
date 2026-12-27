//! A small prover. It runs each function symbolically and tries to show that contracts, indexes, divisions and
//! `where` conditions can never fail. It knows linear integer arithmetic, list lengths, variants and records.
//!
//! "Proved" means: if evaluation reaches this point, the condition holds. Integers here are unbounded, which is
//! safe because the VM stops on overflow. Every contract is still checked at run time, so a bug in this file can
//! make a report wrong but never a result.
use crate::{ast::*, compile::walk, diag::Span, types::*, value::TUPLE};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Lin { k: i128, t: BTreeMap<u32, i128> }
impl Lin {
    fn c(k: i128) -> Lin { Lin { k, t: BTreeMap::new() } }
    fn var(v: u32) -> Lin { Lin { k: 0, t: [(v, 1)].into() } }
    fn add(&self, o: &Lin, m: i128) -> Option<Lin> { let mut r = self.clone(); r.k = r.k.checked_add(o.k.checked_mul(m)?)?; for (v, c) in &o.t { let e = r.t.entry(*v).or_insert(0); *e = e.checked_add(c.checked_mul(m)?)?; if *e == 0 { r.t.remove(v); } } Some(r) }
    fn scale(&self, m: i128) -> Option<Lin> { Lin::c(0).add(self, m) }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Form { True, False, /** the value is at most zero */ Le(Lin), Atom(u32, bool), And(Vec<Form>), Or(Vec<Form>) }
use Form::*;
fn and(v: Vec<Form>) -> Form { let mut o = vec![]; for f in v { match f { True => {} False => return False, And(x) => o.extend(x), f => o.push(f) } } match o.len() { 0 => True, 1 => o.pop().unwrap(), _ => And(o) } }
fn or(v: Vec<Form>) -> Form { let mut o = vec![]; for f in v { match f { False => {} True => return True, Or(x) => o.extend(x), f => o.push(f) } } match o.len() { 0 => False, 1 => o.pop().unwrap(), _ => Or(o) } }
fn not(f: &Form) -> Form { match f { True => False, False => True, Le(l) => match Lin::c(1).add(l, -1) { Some(l) => le0(l), None => True }, Atom(a, b) => Atom(*a, !b), And(v) => or(v.iter().map(not).collect()), Or(v) => and(v.iter().map(not).collect()) } }
fn le0(l: Lin) -> Form { if l.t.is_empty() { if l.k <= 0 { True } else { False } } else { Le(l) } }
fn implies(a: &Form, b: Form) -> Form { or(vec![not(a), b]) }

#[derive(Clone, Debug, PartialEq)]
enum SV { Int(Lin), Bool(Form), Data(usize, Vec<SV>), Opaque(u32) }
#[derive(Clone, Default)]
struct St { env: HashMap<usize, SV>, path: Vec<Form> }
#[derive(Clone, Debug)]
pub struct Obligation { pub func: usize, pub kind: &'static str, pub span: Span, pub proved: bool }

struct Prover<'a> {
    p: &'a Program, n: u32, memo: HashMap<String, (SV, Vec<Form>)>, st: St, obs: Vec<Obligation>, mute: u32, /** above zero while evaluating something the program has not evaluated yet */ guess: u32, func: usize, fuel: u64, inline: u32,
    /// What `return` must establish: the function whose `ensures` apply, or nothing inside an anonymous function.
    ret: Option<usize>, exits: Vec<(Vec<St>, Vec<St>)>,
}
pub fn prove(p: &Program) -> Vec<Obligation> {
    let mut out = vec![];
    for (f, i) in p.funcs.iter().enumerate() {
        if !p.is_user(i.module) || i.kind == FnKind::Extern { continue }
        let mut v = Prover { p, n: 0, memo: HashMap::new(), st: St::default(), obs: vec![], mute: 0, guess: 0, func: f, fuel: 400_000, inline: 0, ret: Some(f), exits: vec![] };
        let d = &i.decl; for (q, t) in d.params.iter().zip(&i.params) { let s = v.fresh(t, 0); v.st.env.insert(p.binds[&q.id], s); }
        for r in &d.requires { let f = v.quiet(r); v.assume(f) }
        let b = d.body.as_ref().unwrap(); let r = v.block(b); if b.last.as_ref().is_none_or(|l| p.ty[l.id as usize] != Type::Never) { v.returns(r) }
        out.append(&mut v.obs);
    }
    out
}
fn cmp_forms(op: Bin, a: &Lin, b: &Lin) -> Option<Form> {
    let d = a.add(b, -1)?; let lt = |l: &Lin| l.add(&Lin::c(1), 1).map(le0);
    Some(match op { Bin::Le => le0(d), Bin::Lt => lt(&d)?, Bin::Ge => le0(d.scale(-1)?), Bin::Gt => lt(&d.scale(-1)?)?, Bin::Eq => and(vec![le0(d.clone()), le0(d.scale(-1)?)]), Bin::Ne => or(vec![lt(&d)?, lt(&d.scale(-1)?)?]), _ => return None })
}
#[derive(Clone)]
enum Cand<'e> { Bound(usize, Bin, Lin), Len(usize, Bin, Lin), Relax(&'e Expr, Bin, &'e Expr) }

impl<'a> Prover<'a> {
    fn id(&mut self) -> u32 { self.n += 1; self.n }
    fn assume(&mut self, f: Form) { if f != True { self.st.path.push(f) } }
    fn fresh(&mut self, t: &Type, d: u32) -> SV {
        match t {
            Type::Int => SV::Int(Lin::var(self.id())), Type::Bool => SV::Bool(Atom(self.id(), true)),
            Type::Tuple(v) if d < 4 => SV::Data(TUPLE as usize, v.iter().map(|t| self.fresh(t, d + 1)).collect()),
            Type::Named(n, a) if d < 4 && self.p.types[*n].record => { let c = self.p.types[*n].ctors[0]; let v: Vec<SV> = self.p.field_types(c, a).iter().map(|t| self.fresh(t, d + 1)).collect(); let f = self.where_form(*n, &v); self.assume(f); SV::Data(c, v) }
            _ => SV::Opaque(self.id()),
        }
    }
    /// Evaluates a pure expression in a separate environment, without recording obligations.
    fn isolated(&mut self, env: HashMap<usize, SV>, e: &Expr) -> SV { let o = std::mem::replace(&mut self.st.env, env); self.mute += 1; let r = self.expr(e); self.mute -= 1; self.st.env = o; r }
    fn quiet(&mut self, e: &Expr) -> Form { self.mute += 1; let r = self.expr(e); self.mute -= 1; self.form(r) }
    fn form(&mut self, v: SV) -> Form { match v { SV::Bool(f) => f, _ => Atom(self.id(), true) } }
    fn lin(&mut self, v: SV) -> Lin { match v { SV::Int(l) => l, _ => Lin::var(self.id()) } }
    fn where_form(&mut self, t: usize, v: &[SV]) -> Form { let d = self.p.types[t].decl.clone(); match &d.inv { Some(e) => { let env = d.inv_ids.iter().zip(v).map(|(i, v)| (self.p.binds[i], v.clone())).collect(); let r = self.isolated(env, e); self.form(r) } None => True } }
    fn key(&self, v: &SV) -> Option<String> { let s = match v { SV::Opaque(i) => format!("o{}", i), v => format!("{:?}", v) }; if s.len() < 2000 { Some(s) } else { None } }
    /// The same question about the same values has the same answer. Facts learnt about it come back every time.
    fn memo(&mut self, key: Option<String>, make: impl FnOnce(&mut Self) -> SV) -> SV {
        let Some(k) = key else { return make(self) };
        if let Some((v, f)) = self.memo.get(&k).cloned() { for x in f { self.assume(x) } return v }
        let n = self.st.path.len(); let v = make(self); let f = self.st.path[n..].to_vec(); self.memo.insert(k, (v.clone(), f)); v
    }
    fn len(&mut self, v: &SV) -> Lin { let k = self.key(v).map(|k| format!("len:{}", k)); let r = self.memo(k, |s| { let i = s.id(); s.assume(le0(Lin { k: 0, t: [(i, -1)].into() })); SV::Int(Lin::var(i)) }); self.lin(r) }
    fn tag(&mut self, v: &SV, c: usize) -> Form {
        match v { SV::Data(d, _) => if *d == c { True } else { False },
            v => { let i = &self.p.ctors[c]; let (tag, n) = (i.tag, self.p.types[i.ty].ctors.len()); if n == 1 { return True } let k = self.key(v).map(|k| format!("tag:{}", k)); let r = self.memo(k, |s| { let i = s.id(); s.assume(le0(Lin { k: 0, t: [(i, -1)].into() })); s.assume(le0(Lin { k: 1 - n as i128, t: [(i, 1)].into() })); SV::Int(Lin::var(i)) }); let l = self.lin(r); cmp_forms(Bin::Eq, &l, &Lin::c(tag as i128)).unwrap_or(True) } }
    }
    fn part(&mut self, v: &SV, c: usize, i: usize, t: &Type) -> SV { match v { SV::Data(d, f) if *d == c => f[i].clone(), v => { let k = self.key(v).map(|k| format!("part:{}:{}:{}", c, i, k)); let t = t.clone(); self.memo(k, |s| s.fresh(&t, 0)) } } }
    fn equal(&mut self, a: &SV, b: &SV) -> Form {
        if a == b { return True }
        match (a, b) {
            (SV::Int(x), SV::Int(y)) => cmp_forms(Bin::Eq, x, y).unwrap_or_else(|| Atom(self.id(), true)),
            (SV::Bool(x), SV::Bool(y)) => or(vec![and(vec![x.clone(), y.clone()]), and(vec![not(x), not(y)])]),
            (SV::Data(c, x), SV::Data(d, y)) => if c != d { False } else { let v = x.iter().zip(y).map(|(x, y)| self.equal(x, y)).collect(); and(v) },
            (SV::Data(c, x), o) | (o, SV::Data(c, x)) if *c != TUPLE as usize => { let mut v = vec![self.tag(o, *c)]; let ts: Vec<Type> = self.p.ctors[*c].fields.iter().map(|f| f.1.clone()).collect();
                for (i, x) in x.iter().enumerate() { if matches!(ts[i], Type::Param(_)) { if !matches!(o, SV::Data(..)) { let k = self.key(o).map(|k| format!("part:{}:{}:{}", c, i, k)); match k.and_then(|k| self.memo.get(&k).cloned()) { Some((y, _)) => v.push(self.equal(x, &y)), None => v.push(Atom(self.id(), true)) } continue } } let y = self.part(o, *c, i, &ts[i]); v.push(self.equal(x, &y)) } and(v) }
            (a, b) => { let (Some(x), Some(y)) = (self.key(a), self.key(b)) else { return Atom(self.id(), true) }; let k = if x < y { format!("eq:{}={}", x, y) } else { format!("eq:{}={}", y, x) }; let r = self.memo(Some(k), |s| SV::Bool(Atom(s.id(), true))); self.form(r) }
        }
    }
    fn prove(&mut self, kind: &'static str, span: Span, goal: Form) -> bool {
        let ok = self.valid(&goal);
        if self.mute == 0 { match self.obs.iter_mut().find(|o| o.span == span && o.kind == kind) { Some(o) => o.proved &= ok, None => self.obs.push(Obligation { func: self.func, kind, span, proved: ok }) } }
        // Whatever comes later only runs if the run-time check passed.
        if self.guess == 0 { self.assume(goal) } ok
    }
    fn valid(&mut self, goal: &Form) -> bool {
        if *goal == True { return true } let mut all: Vec<Form> = self.st.path.clone(); if all.contains(&False) { return true } let g = not(goal);
        // First try with the facts that share variables with the goal, then with all of them.
        let mut vars = BTreeSet::new(); form_vars(&g, &mut vars); let sets: Vec<BTreeSet<(bool, u32)>> = all.iter().map(|f| { let mut s = BTreeSet::new(); form_vars(f, &mut s); s }).collect(); let mut used = vec![false; all.len()];
        for _ in 0..3 { let mut grew = false; for i in 0..all.len() { if !used[i] && !sets[i].is_disjoint(&vars) { used[i] = true; vars.extend(sets[i].iter().copied()); grew = true } } if !grew { break } }
        let mut near: Vec<Form> = all.iter().zip(&used).filter(|x| *x.1).map(|x| x.0.clone()).collect(); near.push(g.clone());
        let mut b = 3000u64.min(self.fuel); let s = b; let r = unsat(near, &mut b); self.fuel -= s - b; if r { return true } if used.iter().all(|u| *u) { return false }
        all.push(g); let mut b = 3000u64.min(self.fuel); let s = b; let r = unsat(all, &mut b); self.fuel -= s - b; r
    }

    // ---- control flow
    fn branch(&mut self, c: &Form, t: &Type, a: impl FnOnce(&mut Self) -> SV, b: impl FnOnce(&mut Self) -> SV) -> SV {
        if *c == True { return a(self) } if *c == False { return b(self) }
        let base = self.st.clone(); let n = base.path.len();
        self.assume(c.clone()); let va = a(self); let mut sa = std::mem::replace(&mut self.st, base.clone());
        self.assume(not(c)); let vb = b(self); let mut sb = std::mem::replace(&mut self.st, base);
        let (mut ea, mut eb) = (sa.path.split_off(n), sb.path.split_off(n)); let (da, db) = (ea.contains(&False), eb.contains(&False));
        if da { self.st = sb; self.st.path.push(not(c)); self.st.path.extend(eb); return vb } if db { self.st = sa; self.st.path.push(c.clone()); self.st.path.extend(ea); return va }
        let mut keys: Vec<usize> = sa.env.keys().filter(|k| sb.env.contains_key(k)).copied().collect(); keys.sort();
        let mut env = HashMap::new(); for k in keys { let t = self.p.locals[k].ty.clone(); let v = self.join(&sa.env[&k], &sb.env[&k], &t, &mut ea, &mut eb); env.insert(k, v); }
        let v = self.join(&va, &vb, t, &mut ea, &mut eb); self.st.env = env; self.assume(implies(c, and(ea))); self.assume(or(vec![c.clone(), and(eb)])); v
    }
    fn join(&mut self, a: &SV, b: &SV, t: &Type, ea: &mut Vec<Form>, eb: &mut Vec<Form>) -> SV {
        if a == b { return a.clone() }
        if let (SV::Data(c, x), SV::Data(d, y)) = (a, b) { if c == d { let ts: Vec<Type> = match t { Type::Tuple(v) => v.clone(), Type::Named(_, a) => self.p.field_types(*c, a), _ => return SV::Opaque(self.id()) }; return SV::Data(*c, x.iter().zip(y).zip(&ts).map(|((x, y), t)| self.join(x, y, t, ea, eb)).collect()) } }
        let n = self.st.path.len(); let v = self.fresh(t, 0); for (s, e) in [(a, ea), (b, eb)] { let f = self.link(&v, s, t); e.push(f) } let extra = self.st.path.split_off(n); for f in extra { if let Le(_) = f { self.assume(f) } } v
    }
    fn link(&mut self, v: &SV, s: &SV, t: &Type) -> Form { match t { Type::List(_) | Type::Text | Type::Map(..) => { let (a, b) = (self.len(v), self.len(s)); cmp_forms(Bin::Eq, &a, &b).unwrap_or(True) } _ => self.equal(v, s) } }
    fn returns(&mut self, v: SV) {
        if let Some(f) = self.ret { let d = self.p.funcs[f].decl.clone(); for e in &d.ensures { let mut env = self.st.env.clone(); env.insert(self.p.binds[&d.result_id], v.clone()); let n = self.st.path.len(); let r = self.isolated(env, e); let r = self.form(r); self.prove("ensures", e.span, r); let _ = n; } }
        self.st.path.push(False)
    }
    fn block(&mut self, b: &Block) -> SV { for s in &b.stmts { self.stmt(s) } match &b.last { Some(e) => self.expr(e), None => SV::Opaque(0) } }
    fn assigned(&self, b: &Block) -> Vec<usize> {
        fn go(p: &Program, b: &Block, o: &mut BTreeSet<usize>) { for s in &b.stmts { match &s.kind { SK::Assign(id, ..) => { if let Res::Local(l) = p.res[*id as usize] { o.insert(l); } } SK::While(_, _, b) | SK::For(_, _, b) => go(p, b, o), _ => {} } } let mut inner: Vec<Block> = vec![]; let mut f = |e: &Expr| match &e.kind { EK::Block(b) => inner.push(b.clone()), EK::If(_, b, _) => inner.push(b.clone()), _ => {} };
            for s in &b.stmts { match &s.kind { SK::Let(_, _, e) | SK::Var(_, _, _, e) | SK::Expr(e) | SK::Assert(e) | SK::Assign(_, _, _, _, e) | SK::While(e, _, _) | SK::For(_, e, _) => walk(e, &mut f) } } if let Some(l) = &b.last { walk(l, &mut f) } for b in inner { go(p, &b, o) } }
        let mut o = BTreeSet::new(); go(self.p, b, &mut o); o.into_iter().filter(|l| self.st.env.contains_key(l)).collect()
    }
    fn cand(&mut self, c: &Cand) -> Form { let r = match c { Cand::Bound(l, op, b) => { let v = self.st.env[l].clone(); let v = self.lin(v); cmp_forms(*op, &v, b) } Cand::Len(l, op, b) => { let v = self.st.env[l].clone(); let v = self.len(&v); cmp_forms(*op, &v, b) } Cand::Relax(a, op, b) => { self.mute += 1; self.guess += 1; let x = self.expr(a); let y = self.expr(b); self.mute -= 1; self.guess -= 1; let (x, y) = (self.lin(x), self.lin(y)); cmp_forms(*op, &x, &y) } }; r.unwrap_or(True) }
    fn holds(&mut self, c: &Cand, s: &St) -> bool { let o = std::mem::replace(&mut self.st, s.clone()); let f = self.cand(c); let r = self.valid(&f); self.st = o; r }
    /// Runs a loop. `cond` guards each round; `bind` sets up the loop variable of a `for`.
    fn looped<'e>(&mut self, cond: Option<&'e Expr>, invs: &'e [Expr], body: &'e Block, bind: &mut dyn FnMut(&mut Self)) {
        for i in invs { let f = self.quiet(i); self.prove("invariant", i.span, f); }
        let mods = self.assigned(body); let mut cands: Vec<Cand> = vec![];
        for l in &mods { match self.st.env[l].clone() { SV::Int(v) => { cands.push(Cand::Bound(*l, Bin::Ge, v.clone())); cands.push(Cand::Bound(*l, Bin::Le, v)) } v if matches!(self.p.locals[*l].ty, Type::List(_)) => { let n = self.len(&v); cands.push(Cand::Len(*l, Bin::Ge, n.clone())); cands.push(Cand::Len(*l, Bin::Le, n)) } _ => {} } }
        if let Some(c) = cond { let mut cs = vec![c]; while let Some(e) = cs.pop() { if let EK::Bin(op, a, b) = &e.kind { match op { Bin::And => { cs.push(a); cs.push(b) } Bin::Lt | Bin::Gt if self.p.ty[a.id as usize] == Type::Int => { let k = Cand::Relax(a, if *op == Bin::Lt { Bin::Le } else { Bin::Ge }, b); let s = self.st.clone(); if self.holds(&k, &s) { cands.push(k) } } _ => {} } } } }
        for l in &mods { let t = self.p.locals[*l].ty.clone(); let v = self.fresh(&t, 0); self.st.env.insert(*l, v); }
        let head = self.st.clone();
        let round = |s: &mut Self, cands: &[Cand<'e>], loud: bool, bind: &mut dyn FnMut(&mut Self)| {
            s.st = head.clone(); for c in cands { let f = s.cand(c); s.assume(f) } for i in invs { let f = s.quiet(i); s.assume(f) } let top = s.st.clone();
            if let Some(c) = cond { let v = s.expr(c); let f = s.form(v); s.assume(f) }
            bind(s); s.exits.push((vec![], vec![])); s.block(body); let (br, mut co) = s.exits.pop().unwrap(); co.push(s.st.clone());
            if loud { for c in &co { s.st = c.clone(); for i in invs { let f = s.quiet(i); s.prove("invariant", i.span, f); } } } (top, br, co)
        };
        self.mute += 1;
        while !cands.is_empty() && self.fuel > 0 { let (_, _, co) = round(self, &cands, false, bind); let n = cands.len(); let mut keep = vec![]; for c in cands { let ok = co.iter().all(|s| self.holds(&c, s)); if ok { keep.push(c) } } cands = keep; if cands.len() == n { break } }
        if self.fuel == 0 { cands.clear() } self.mute -= 1;
        let (top, br, _) = round(self, &cands, true, bind);
        if br.is_empty() { self.st = top; if let Some(c) = cond { let f = self.quiet(c); let f = not(&f); self.assume(f) } }
        else { let mut keep = vec![]; for c in cands { if br.iter().all(|s| self.holds(&c, s)) { keep.push(c) } } self.st = head; for c in &keep { let f = self.cand(c); self.assume(f) } }
    }
    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            SK::Let(p, _, e) => { let v = self.expr(e); let t = self.p.ty[e.id as usize].clone(); let f = self.pat(p, &v, &t); self.assume(f) }
            SK::Var(id, _, _, e) => { let v = self.expr(e); self.st.env.insert(self.p.binds[id], v); }
            SK::Expr(e) => { self.expr(e); }
            SK::Assert(e) => { let v = self.expr(e); let f = self.form(v); self.prove("assert", e.span, f); }
            SK::Assign(id, _, segs, _, v) => { let Res::Local(l) = self.p.res[*id as usize] else { return }; let mut idx = vec![]; for g in segs { if let Seg::Index(e) = g { idx.push((self.expr(e), e.span)) } } let v = self.expr(v); let old = self.st.env.get(&l).cloned().unwrap_or(SV::Opaque(0)); let t = self.p.locals[l].ty.clone(); idx.reverse(); let n = self.set(old, &t, segs, &mut idx, v); self.st.env.insert(l, n); }
            SK::While(c, inv, b) => self.looped(Some(c), inv, b, &mut |_| {}),
            SK::For(p, e, b) => {
                let t = match &self.p.ty[e.id as usize] { Type::List(t) => (**t).clone(), _ => Type::Unit };
                let range = if let EK::Range(x, y) = &e.kind { let a = self.expr(x); let b = self.expr(y); Some((self.lin(a), self.lin(b))) } else { self.expr(e); None };
                self.looped(None, &[], b, &mut |s| { let v = s.fresh(&t, 0); if let (Some((a, b)), SV::Int(i)) = (&range, &v) { for f in [cmp_forms(Bin::Le, a, i), cmp_forms(Bin::Lt, i, b)].into_iter().flatten() { s.assume(f) } } let f = s.pat(p, &v, &t); s.assume(f) })
            }
        }
    }
    fn index(&mut self, l: &SV, i: &SV, sp: Span) { let n = self.len(l); if let SV::Int(i) = i { if let (Some(a), Some(b)) = (cmp_forms(Bin::Ge, i, &Lin::c(0)), cmp_forms(Bin::Lt, i, &n)) { self.prove("index", sp, and(vec![a, b])); } } }
    fn set(&mut self, old: SV, t: &Type, segs: &[Seg], idx: &mut Vec<(SV, Span)>, v: SV) -> SV {
        match (segs.first(), t) {
            (None, _) => v,
            (Some(Seg::Index(_)), Type::List(el)) => { let (i, sp) = idx.pop().unwrap(); self.index(&old, &i, sp); let e = self.fresh(el, 0); self.set(e, el, &segs[1..], idx, v); let n = SV::Opaque(self.id()); let (a, b) = (self.len(&n), self.len(&old)); if let Some(f) = cmp_forms(Bin::Eq, &a, &b) { self.assume(f) } n }
            (Some(Seg::Field(n)), Type::Named(k, a)) => { let c = self.p.types[*k].ctors[0]; let ts = self.p.field_types(c, a); let i = self.p.ctors[c].fields.iter().position(|f| f.0 == n.text).unwrap(); let mut fs: Vec<SV> = (0..ts.len()).map(|i| self.part(&old, c, i, &ts[i])).collect(); fs[i] = self.set(fs[i].clone(), &ts[i], &segs[1..], idx, v); SV::Data(c, fs) }
            _ => SV::Opaque(self.id()),
        }
    }
    /// Binds the names of a pattern and returns the condition under which it matches.
    fn pat(&mut self, p: &Pat, v: &SV, t: &Type) -> Form {
        match &p.kind {
            PK::Wild => True, PK::Bind(_) => { self.st.env.insert(self.p.binds[&p.id], v.clone()); True }
            PK::Int(i) => { let l = self.lin(v.clone()); cmp_forms(Bin::Eq, &l, &Lin::c(*i as i128)).unwrap_or(True) } PK::Bool(b) => { let f = self.form(v.clone()); if *b { f } else { not(&f) } }
            PK::Str(s) => { let x = self.literal(s); self.equal(v, &x) }
            PK::Tuple(ps) => { let ts = if let Type::Tuple(t) = t { t.clone() } else { vec![Type::Unit; ps.len()] }; let f = ps.iter().enumerate().map(|(i, q)| { let x = if let SV::Data(_, f) = v { f[i].clone() } else { self.fresh(&ts[i], 0) }; self.pat(q, &x, &ts[i]) }).collect(); and(f) }
            PK::Ctor(..) | PK::Record(..) => { let Res::Ctor(c) = self.p.res[p.id as usize] else { return Atom(self.id(), true) }; let a = if let Type::Named(_, a) = t { a.clone() } else { vec![] }; let ts = self.p.field_types(c, &a); let mut fs = vec![self.tag(v, c)]; if fs[0] == False { let _ = self.bind_all(p, &ts, c); return False }
                match &p.kind { PK::Ctor(_, ps) => for (i, q) in ps.iter().enumerate() { let x = self.part(v, c, i, &ts[i]); let f = self.pat(q, &x, &ts[i]); fs.push(f) }, PK::Record(_, ps, _) => for (n, q) in ps { let i = self.p.ctors[c].fields.iter().position(|f| f.0 == n.text).unwrap(); let x = self.part(v, c, i, &ts[i]); let f = self.pat(q.as_ref().unwrap(), &x, &ts[i]); fs.push(f) }, _ => {} } and(fs) }
            PK::List(ps, r) => { let n = self.len(v); let el = if let Type::List(t) = t { (**t).clone() } else { Type::Unit }; let mut fs = vec![cmp_forms(if r.is_some() { Bin::Ge } else { Bin::Eq }, &n, &Lin::c(ps.len() as i128)).unwrap_or(True)];
                for q in ps { let x = self.fresh(&el, 0); let f = self.pat(q, &x, &el); fs.push(f) } if let Some(Some((id, _))) = r { let x = SV::Opaque(self.id()); let m = self.len(&x); if let Some(f) = n.add(&Lin::c(ps.len() as i128), -1).and_then(|n| cmp_forms(Bin::Eq, &m, &n)) { fs.push(f) } self.st.env.insert(self.p.binds[id], x); } and(fs) }
        }
    }
    fn bind_all(&mut self, p: &Pat, _ts: &[Type], c: usize) -> Form { let vs: Vec<Pat> = match &p.kind { PK::Ctor(_, v) => v.clone(), PK::Record(_, v, _) => v.iter().filter_map(|x| x.1.clone()).collect(), _ => vec![] }; let _ = c; for q in &vs { if let Some(l) = self.p.binds.get(&q.id) { let t = self.p.locals[*l].ty.clone(); let v = self.fresh(&t, 0); self.st.env.insert(*l, v); } self.bind_all(q, &[], 0); } if let PK::Tuple(v) | PK::List(v, _) = &p.kind { for q in v { if let Some(l) = self.p.binds.get(&q.id) { let t = self.p.locals[*l].ty.clone(); let v = self.fresh(&t, 0); self.st.env.insert(*l, v); } self.bind_all(q, &[], 0); } } False }
    fn literal(&mut self, s: &str) -> SV { let n = s.chars().count() as i128; self.memo(Some(format!("text:{:?}", s)), |p| { let v = SV::Opaque(p.id()); let l = p.len(&v); if let Some(f) = cmp_forms(Bin::Eq, &l, &Lin::c(n)) { p.assume(f) } v }) }
    fn call(&mut self, f: usize, a: Vec<SV>, ret: &Type, sp: Span) -> SV {
        let p = self.p; let i = &p.funcs[f]; let d = &i.decl;
        match i.name.as_str() { "List.len" | "Text.len" | "Map.len" if i.module == PRELUDE => return SV::Int(self.len(&a[0])), _ => {} }
        let env: HashMap<usize, SV> = d.params.iter().zip(&a).map(|(q, v)| (p.binds[&q.id], v.clone())).collect();
        if self.inline < 3 { self.inline += 1; for r in &d.requires { let v = self.isolated(env.clone(), r); let g = self.form(v); self.prove("requires", sp, g); } self.inline -= 1 } else if !d.requires.is_empty() { self.prove("requires", sp, Atom(0, true)); }
        let pure = i.effs.is_empty();
        // A pure function that is one expression, with nothing promised, is replaced by that expression.
        if let (true, true, Some(b)) = (pure && self.inline < 3, d.ensures.is_empty() && p.is_user(i.module), &d.body) { if b.stmts.is_empty() { if let Some(e) = &b.last { let mut plain = true; walk(e, &mut |x| if matches!(x.kind, EK::Return(_) | EK::Try(_) | EK::Lambda(..)) { plain = false }); if plain { self.inline += 1; let v = self.isolated(env, e); self.inline -= 1; return v } } } }
        let k = if pure { a.iter().map(|v| self.key(v)).collect::<Option<Vec<_>>>().map(|v| format!("call:{}:{}", f, v.join(";"))) } else { None }; let ret = ret.clone(); let deep = self.inline >= 3;
        self.memo(k, |s| { let r = s.fresh(&ret, 0); if !deep { s.inline += 1; for e in &d.ensures { let mut env = env.clone(); env.insert(p.binds[&d.result_id], r.clone()); let v = s.isolated(env, e); let g = s.form(v); s.assume(g) } s.inline -= 1 } r })
    }
    fn expr(&mut self, e: &Expr) -> SV {
        if self.fuel == 0 { return SV::Opaque(self.id()) } self.fuel -= 1;
        let p = self.p; let t = &p.ty[e.id as usize]; let sp = e.span;
        match &e.kind {
            EK::Int(i) => SV::Int(Lin::c(*i as i128)), EK::Bool(b) => SV::Bool(if *b { True } else { False }), EK::Unit => SV::Opaque(0), EK::Float(f) => self.memo(Some(format!("float:{:?}", f)), |s| SV::Opaque(s.id())),
            EK::Str(ps) => { if let [StrPart::Lit(l)] = ps.as_slice() { return self.literal(l) } for x in ps { if let StrPart::Expr(x) = x { self.expr(x); } } SV::Opaque(self.id()) }
            EK::Var(_) | EK::Field(..) if p.res[e.id as usize] != Res::None => match p.res[e.id as usize] {
                Res::Local(l) => match self.st.env.get(&l) { Some(v) => v.clone(), None => { let v = self.fresh(t, 0); self.st.env.insert(l, v.clone()); v } },
                Res::Const(f) | Res::QualConst(f) => { let b = p.funcs[f].decl.body.as_ref().unwrap(); if self.inline > 3 { return self.fresh(t, 0) } self.inline += 1; let v = self.isolated(HashMap::new(), b.last.as_ref().unwrap()); self.inline -= 1; v }
                Res::Ctor(c) | Res::QualCtor(c) if p.ctors[c].fields.is_empty() => SV::Data(c, vec![]), _ => SV::Opaque(self.id()) },
            EK::Var(_) => self.fresh(t, 0),
            EK::List(v) => { let vs: Vec<SV> = v.iter().map(|x| self.expr(x)).collect(); let k = vs.iter().map(|v| self.key(v)).collect::<Option<Vec<_>>>().map(|k| format!("list:{}", k.join(";"))); self.memo(k, |s| { let l = SV::Opaque(s.id()); let n = s.len(&l); if let Some(f) = cmp_forms(Bin::Eq, &n, &Lin::c(vs.len() as i128)) { s.assume(f) } l }) }
            EK::Tuple(v) => SV::Data(TUPLE as usize, v.iter().map(|x| self.expr(x)).collect()),
            EK::Range(a, b) => { let (a, b) = (self.expr(a), self.expr(b)); let (a, b) = (self.lin(a), self.lin(b)); let l = SV::Opaque(self.id()); let n = self.len(&l); if let (Some(d), Some(c)) = (b.add(&a, -1), cmp_forms(Bin::Le, &a, &b)) { if let Some(f) = cmp_forms(Bin::Eq, &n, &d) { self.assume(implies(&c, f)) } if let Some(f) = cmp_forms(Bin::Eq, &n, &Lin::c(0)) { self.assume(or(vec![c, f])) } } l }
            EK::Neg(a) => { let v = self.expr(a); match v { SV::Int(l) => l.scale(-1).map(SV::Int).unwrap_or_else(|| self.fresh(t, 0)), _ => SV::Opaque(self.id()) } }
            EK::Not(a) => { let v = self.expr(a); let f = self.form(v); SV::Bool(not(&f)) }
            EK::Bin(op @ (Bin::And | Bin::Or), a, b) => { let v = self.expr(a); let x = self.form(v); let guard = if *op == Bin::And { x.clone() } else { not(&x) }; let n = self.st.path.len(); self.assume(guard.clone()); let m = self.st.path.len(); let v = self.expr(b); let y = self.form(v); let ex = self.st.path.split_off(m); self.st.path.truncate(n); self.assume(implies(&guard, and(ex))); SV::Bool(if *op == Bin::And { and(vec![x, y]) } else { or(vec![x, y]) }) }
            EK::Bin(op, a, b) => { let x = self.expr(a); let y = self.expr(b); self.bin(*op, x, y, t, sp) }
            EK::If(c, a, b) => { let v = self.expr(c); let c = self.form(v); self.branch(&c, t, |s| s.block(a), |s| match b { Some(b) => s.expr(b), None => SV::Opaque(0) }) }
            EK::Block(b) => self.block(b),
            EK::Match(s, arms) => { let v = self.expr(s); let st = p.ty[s.id as usize].clone(); self.arms(&v, &st, arms, t) }
            EK::Lambda(ps, b) => {
                let o = self.st.clone(); let r = self.ret.take(); let ex = std::mem::take(&mut self.exits); for i in 0..ps.len() { let l = p.binds[&(e.id + 1 + i as u32)]; let v = self.fresh(&p.locals[l].ty, 0); self.st.env.insert(l, v); } self.expr(b); self.st = o; self.ret = r; self.exits = ex; SV::Opaque(self.id()) }
            EK::Record(_, base, fs) => { let Res::Ctor(c) = p.res[e.id as usize] else { return SV::Opaque(0) }; let a = if let Type::Named(_, a) = t { a.clone() } else { vec![] }; let ts = p.field_types(c, &a); let b = base.as_ref().map(|b| self.expr(b)); let vs: Vec<(usize, SV)> = fs.iter().map(|(n, x)| (p.ctors[c].fields.iter().position(|f| f.0 == n.text).unwrap(), self.expr(x))).collect();
                let v: Vec<SV> = (0..ts.len()).map(|i| match vs.iter().find(|x| x.0 == i) { Some(x) => x.1.clone(), None => self.part(b.as_ref().unwrap(), c, i, &ts[i]) }).collect(); self.make(c, v, sp) }
            EK::Field(b, n) => { let v = self.expr(b); let Type::Named(k, a) = &p.ty[b.id as usize] else { return self.fresh(t, 0) }; let c = p.types[*k].ctors[0]; let i = p.ctors[c].fields.iter().position(|f| f.0 == n.text).unwrap(); let ts = p.field_types(c, a); self.part(&v, c, i, &ts[i]) }
            EK::Index(b, i) => { let l = self.expr(b); let i = self.expr(i); self.index(&l, &i, sp); let k = self.key(&l).zip(self.key(&i)).map(|(a, b)| format!("at:{}:{}", a, b)); self.memo(k, |s| s.fresh(t, 0)) }
            EK::Call(f, args) => match (&f.kind, p.res[f.id as usize]) {
                (EK::Var(_), Res::Fn(g)) => { let a = args.iter().map(|a| self.expr(&a.e)).collect(); self.call(g, a, t, sp) } (EK::Var(_), Res::Ctor(c)) => { let a = args.iter().map(|a| self.expr(&a.e)).collect(); self.make(c, a, sp) }
                _ => { self.expr(f); for a in args { self.expr(&a.e); } self.fresh(t, 0) } },
            EK::Method(r, _, args) => match p.res[e.id as usize] { Res::Fn(f) => { let mut a = vec![self.expr(r)]; for x in args { a.push(self.expr(&x.e)) } self.call(f, a, t, sp) } Res::QualFn(f) => { let a = args.iter().map(|a| self.expr(&a.e)).collect(); self.call(f, a, t, sp) } Res::QualCtor(c) => { let a = args.iter().map(|a| self.expr(&a.e)).collect(); self.make(c, a, sp) } _ => self.fresh(t, 0) },
            EK::Try(x) => { let v = self.expr(x); let Type::Named(n, a) = &p.ty[x.id as usize] else { return self.fresh(t, 0) }; let (g, b) = (p.types[*n].ctors[0], p.types[*n].ctors[1]); let ok = self.tag(&v, g); let o = self.st.clone(); self.assume(not(&ok)); let bt = p.field_types(b, a); let f = (0..bt.len()).map(|i| self.part(&v, b, i, &bt[i])).collect(); self.returns(SV::Data(b, f)); self.st = o; self.assume(ok); self.part(&v, g, 0, &a[0]) }
            EK::Return(v) => { let v = match v { Some(v) => self.expr(v), None => SV::Opaque(0) }; self.returns(v); SV::Opaque(0) }
            EK::Break | EK::Continue => { let s = self.st.clone(); if let Some(x) = self.exits.last_mut() { if matches!(e.kind, EK::Break) { x.0.push(s) } else { x.1.push(s) } } self.st.path.push(False); SV::Opaque(0) }
        }
    }
    fn make(&mut self, c: usize, v: Vec<SV>, sp: Span) -> SV { let t = self.p.ctors[c].ty; if self.p.types[t].decl.inv.is_some() { let f = self.where_form(t, &v); self.prove("where", sp, f); } SV::Data(c, v) }
    fn arms(&mut self, v: &SV, st: &Type, arms: &[Arm], t: &Type) -> SV {
        let Some(a) = arms.first() else { self.st.path.push(False); return SV::Opaque(0) };
        let n = self.st.path.len(); let mut c = self.pat(&a.pat, v, st); if let Some(g) = &a.guard { let m = self.st.path.len(); self.assume(c.clone()); let k = self.st.path.len(); let x = self.expr(g); let f = self.form(x); let ex = self.st.path.split_off(k); self.st.path.truncate(m); self.assume(implies(&c, and(ex))); c = and(vec![c, f]) } let _ = n;
        self.branch(&c, t, |s| s.expr(&a.body), |s| s.arms(v, st, &arms[1..], t))
    }
    fn bin(&mut self, op: Bin, x: SV, y: SV, t: &Type, sp: Span) -> SV {
        if matches!(op, Bin::Eq | Bin::Ne) { let f = self.equal(&x, &y); return SV::Bool(if op == Bin::Eq { f } else { not(&f) }) }
        let (SV::Int(a), SV::Int(b)) = (&x, &y) else { return self.fresh(t, 0) };
        let r = match op {
            Bin::Add => a.add(b, 1), Bin::Sub => a.add(b, -1), Bin::Mul => if b.t.is_empty() { a.scale(b.k) } else if a.t.is_empty() { b.scale(a.k) } else { None },
            Bin::Div | Bin::Rem => { if let Some(f) = cmp_forms(Bin::Ne, b, &Lin::c(0)) { self.prove("divide", sp, f); } if a.t.is_empty() && b.t.is_empty() && b.k != 0 { Some(Lin::c(if op == Bin::Div { a.k / b.k } else { a.k % b.k })) } else { None } }
            _ => return cmp_forms(op, a, b).map(SV::Bool).unwrap_or_else(|| SV::Bool(Atom(self.id(), true))),
        };
        if let Some(r) = r { return SV::Int(r) }
        let mut ks = [format!("{:?}", a), format!("{:?}", b)]; if op == Bin::Mul { ks.sort() } let (a, b) = (a.clone(), b.clone()); let z = Lin::c(0);
        // Division truncates towards zero, so state its bounds separately for each sign.
        let same = if op == Bin::Mul { "mul" } else { "quot" }; let q = self.memo(Some(format!("{}:{}:{}", same, ks[0], ks[1])), |s| { let q = Lin::var(s.id()); let ge = |x: &Lin, y: &Lin| cmp_forms(Bin::Ge, x, y).unwrap_or(True); let lt = |x: &Lin, y: &Lin| cmp_forms(Bin::Lt, x, y).unwrap_or(True); let pa = ge(&a, &z);
            if op == Bin::Mul { let pb = ge(&b, &z); s.assume(implies(&and(vec![pa.clone(), pb.clone()]), ge(&q, &z))); if a == b { s.assume(ge(&q, &z)); s.assume(ge(&q, &a)) } }
            else if b.t.is_empty() && b.k > 0 { if let (Some(bq), Some(na)) = (q.scale(b.k), a.scale(-1)) { let up = bq.add(&b, 1).unwrap_or_default(); let dn = bq.add(&b, -1).unwrap_or_default(); let _ = na; s.assume(implies(&pa, and(vec![ge(&a, &bq), lt(&a, &up)]))); s.assume(or(vec![pa, and(vec![ge(&bq, &a), lt(&dn, &a)])])) } }
            else { let pos = cmp_forms(Bin::Gt, &b, &z).unwrap_or(False); s.assume(implies(&and(vec![pa, pos]), and(vec![ge(&q, &z), ge(&a, &q)]))) } SV::Int(q) });
        if op != Bin::Rem { return q }
        let q = self.lin(q); if b.t.is_empty() { if let Some(r) = q.scale(b.k).and_then(|m| a.add(&m, -1)) { return SV::Int(r) } }
        self.memo(Some(format!("rem:{}:{}", ks[0], ks[1])), |s| { let r = Lin::var(s.id()); let c = |o, x: &Lin, y: &Lin| cmp_forms(o, x, y).unwrap_or(True); let pa = c(Bin::Ge, &a, &z); let pos = cmp_forms(Bin::Gt, &b, &z).unwrap_or(False); s.assume(implies(&and(vec![pa, pos.clone()]), and(vec![c(Bin::Ge, &r, &z), c(Bin::Le, &r, &a)]))); s.assume(implies(&pos, c(Bin::Lt, &r, &b))); SV::Int(r) })
    }
}
fn form_vars(f: &Form, o: &mut BTreeSet<(bool, u32)>) { match f { Le(l) => o.extend(l.t.keys().map(|v| (true, *v))), Atom(a, _) => { o.insert((false, *a)); } And(v) | Or(v) => for x in v { form_vars(x, o) }, _ => {} } }

/// True if the facts contradict each other. False also when the budget runs out.
fn unsat(facts: Vec<Form>, budget: &mut u64) -> bool { split(facts, vec![], HashMap::new(), vec![], budget, 0) }
fn split(mut todo: Vec<Form>, mut lins: Vec<Lin>, mut atoms: HashMap<u32, bool>, mut ors: Vec<Vec<Form>>, budget: &mut u64, depth: u32) -> bool {
    if depth > 60 { return false }
    loop {
        while let Some(f) = todo.pop() { match f { True => {} False => return true, And(v) => todo.extend(v), Le(l) => if !lins.contains(&l) { lins.push(l) }, Atom(a, b) => if *atoms.entry(a).or_insert(b) != b { return true }, Or(v) => ors.push(v) } }
        // Drop the alternatives that the known atoms rule out.
        let mut next = vec![]; let mut again = false;
        for v in ors.drain(..) { let mut w = vec![]; let mut sat = false; for f in v { match &f { Atom(a, b) => match atoms.get(a) { Some(c) if c == b => { sat = true; break } Some(_) => {} None => w.push(f) }, Le(l) if lins.contains(l) => { sat = true; break } _ => w.push(f) } } if sat { continue } if w.len() <= 1 { todo.push(w.pop().unwrap_or(False)); again = true } else { next.push(w) } }
        ors = next; if !again { break }
    }
    if *budget == 0 { return false } *budget -= 1;
    if infeasible(lins.clone(), budget) { return true }
    // An alternative that contradicts the linear facts on its own can go; this keeps the search small.
    ors.sort_by_key(|v| v.len()); let mut i = 0;
    while i < ors.len() && i < 24 { let v = &mut ors[i]; let mut k = 0; while k < v.len() { if *budget < 5 { return false } let mut l = lins.clone(); let n = l.len(); match &v[k] { Le(x) => l.push(x.clone()), And(x) => for y in x { if let Le(y) = y { l.push(y.clone()) } }, _ => {} } if l.len() > n && { *budget -= 1; infeasible(l, budget) } { v.swap_remove(k); } else { k += 1 } }
        if v.is_empty() { return true } if v.len() == 1 { let f = v.pop().unwrap(); ors.swap_remove(i); return split(vec![f], lins, atoms, ors, budget, depth + 1) } i += 1 }
    if ors.is_empty() { return false }
    let v = ors.remove(0); for f in v { if !split(vec![f], lins.clone(), atoms.clone(), ors.clone(), budget, depth + 1) { return false } } true
}
/// Fourier-Motzkin elimination with integer tightening. True if no integers satisfy every `l <= 0`.
fn infeasible(mut ls: Vec<Lin>, budget: &mut u64) -> bool {
    fn gcd(a: i128, b: i128) -> i128 { if b == 0 { a } else { gcd(b, a % b) } }
    loop {
        for l in &mut ls { let g = l.t.values().fold(0, |g, c| gcd(g, c.abs())); if g > 1 { for c in l.t.values_mut() { *c /= g } l.k = -((-l.k).div_euclid(g)) } }
        if ls.iter().any(|l| l.t.is_empty() && l.k > 0) { return true } ls.retain(|l| !l.t.is_empty());
        let mut best: BTreeMap<Vec<(u32, i128)>, i128> = BTreeMap::new(); for l in &ls { let k: Vec<_> = l.t.iter().map(|(a, b)| (*a, *b)).collect(); let e = best.entry(k).or_insert(l.k); *e = (*e).max(l.k) } ls = best.into_iter().map(|(t, k)| Lin { k, t: t.into_iter().collect() }).collect();
        let mut cnt: BTreeMap<u32, (usize, usize)> = BTreeMap::new(); for l in &ls { for (v, c) in &l.t { let e = cnt.entry(*v).or_default(); if *c > 0 { e.0 += 1 } else { e.1 += 1 } } }
        let Some((&v, _)) = cnt.iter().min_by_key(|(_, (a, b))| a * b) else { return false };
        let (with, mut rest): (Vec<Lin>, Vec<Lin>) = ls.into_iter().partition(|l| l.t.contains_key(&v)); let (pos, neg): (Vec<Lin>, Vec<Lin>) = with.into_iter().partition(|l| l.t[&v] > 0);
        if pos.len() * neg.len() + rest.len() > 600 { return false } *budget = budget.saturating_sub((pos.len() * neg.len()) as u64 / 20);
        for a in &pos { for b in &neg { let (x, y) = (a.t[&v], -b.t[&v]); let Some(n) = a.scale(y).and_then(|a| a.add(b, x)) else { return false }; rest.push(n) } } ls = rest;
    }
}
