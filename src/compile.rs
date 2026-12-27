//! Compiles checked programs to stack bytecode.
use crate::{ast::*, diag::Span, types::*, value::*, vm::Check, builtins};
use std::{collections::HashMap, rc::Rc};
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Const(u32), Load(u16), Take(u16), Store(u16), Pop,
    Add, Sub, Mul, Div, Rem, Neg, AddK(i32), FAdd, FSub, FMul, FDiv, FRem, FNeg, Not, Eq, Ne, Lt, Le, Gt, Ge, ILt, ILe, IGt, IGe,
    Jump(u32), JumpF(u32), JumpT(u32), Call(u32), CallConst(u32), CallV(u16), Native(u16, u8), Effect(u16, u8), Ret, /** what `serve.run` is made of; see `Host` */ Attempt, Begin, Keep,
    Closure(u32, u16), Data(u32, u16), List(u32), Field(u16), TagIs(u32), LenIs(u32), LenGe(u32), Elem(u32), Rest(u32), Index, Range, SetPath(u16, u32), Text(u16), Spread,
    // Fused forms of common sequences, produced by `fuse`.
    JumpCmp(Cmp, u16, u16, u32), JumpCmpK(Cmp, u16, i32, u32), LoadAdd(u16, i32), Inc(u16, i32), LoadIndex(u16, u16), LoadField(u16, u16), JumpTag(u16, u32, u32),
    ForList(u16, u32), ForRange(u16, u32), Mark(u16), Unwind(u16), Check(Check), AssertCmp(Bin),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmp { Lt, Le, Gt, Ge }
#[derive(Clone, Debug)]
pub enum PathSeg { Field(u16), Index }
#[derive(Debug)]
pub struct Code { pub name: String, pub arity: usize, pub nslots: usize, pub ops: Vec<Op>, pub spans: Vec<Span>, pub params: usize }
#[derive(Default)]
pub struct Compiled { pub codes: Vec<Code>, pub consts: Vec<Value>, pub paths: Vec<Vec<PathSeg>>, pub natives: Vec<builtins::Native>, pub ctors: Vec<(String, Option<Vec<String>>)>, /** code of each type's `where` condition */ pub invs: HashMap<usize, u32>, /** (world, body) of each test */ pub tests: Vec<(Option<u32>, u32)> }
impl Names for Compiled { fn ctor_name(&self, c: u32) -> &str { &self.ctors[c as usize].0 } fn record_fields(&self, c: u32) -> Option<&[String]> { self.ctors[c as usize].1.as_deref() } }

fn special(n: &str) -> Option<Op> { match n { "serve.attempt" => Some(Op::Attempt), "serve.begin" => Some(Op::Begin), "serve.keep" => Some(Op::Keep), _ => None } }
pub fn compile(p: &Program) -> Compiled {
    let mut c = Compiled { ctors: p.ctors.iter().map(|c| (c.name.clone(), if p.types[c.ty].record { Some(c.fields.iter().map(|f| f.0.clone()).collect()) } else { None })).collect(), ..Default::default() };
    let mut natives = HashMap::new();
    // Codes 0..funcs.len() belong to functions, so that calls can be compiled in any order.
    for (i, f) in p.funcs.iter().enumerate() {
        if f.kind == FnKind::Extern && builtins::effect(&f.name).is_none() && special(&f.name).is_none() { natives.insert(i, c.natives.len() as u16); c.natives.push(builtins::native(&f.name).unwrap_or_else(|| panic!("no native `{}`", f.name))) }
        c.codes.push(Code { name: p.fn_name(i), arity: f.params.len(), nslots: 0, ops: vec![], spans: vec![], params: f.params.len() });
    }
    let mut g = Gen { p, c, natives, f: F::default() };
    for (i, t) in p.types.iter().enumerate() { if let Some(e) = &t.decl.inv { g.f = F::default(); for id in &t.decl.inv_ids { g.slot_of(p.binds[id]); } g.expr(e); g.op(Op::Ret, e.span); let n = t.decl.inv_ids.len(); let k = g.finish(format!("the `where` condition of {}", p.type_name(i)), n, n); g.c.invs.insert(i, k); } }
    for (i, f) in p.funcs.iter().enumerate() {
        g.f = F::default(); let d = &f.decl; let sp = d.name.span;
        for q in &d.params { g.slot_of(p.binds[&q.id]); }
        match &d.body {
            None => { for k in 0..f.params.len() { g.op(Op::Load(k as u16), sp) } g.extern_call(i, f.params.len(), sp); g.op(Op::Ret, sp) }
            Some(b) => {
                let user = p.is_user(f.module);
                if user { for r in &d.requires { g.expr(r); g.op(Op::Check(Check::Requires), r.span) } }
                let ens = user && !d.ensures.is_empty();
                if ens { let s = g.slot_of(p.binds[&d.result_id]); g.f.epilogue = Some((s, vec![])) }
                g.block(b); g.ret(b.last.as_ref().map_or(b.span, |l| l.span));
                if let Some((s, js)) = g.f.epilogue.take() { let at = g.here(); for j in js { g.patch(j, at) } for r in &d.ensures { g.expr(r); g.op(Op::Check(Check::Ensures), r.span) } g.op(Op::Load(s), sp); g.op(Op::Ret, sp) }
            }
        }
        let k = g.finish(p.fn_name(i), f.params.len(), f.params.len()); let code = g.c.codes.pop().unwrap(); debug_assert_eq!(k as usize, g.c.codes.len()); g.c.codes[i] = code;
    }
    for t in &p.tests {
        let w = t.world.as_ref().map(|e| { g.f = F::default(); g.expr(e); g.op(Op::Ret, e.span); g.finish(format!("the world of test {:?}", t.name), 0, 0) });
        g.f = F::default(); g.block(&t.body); g.op(Op::Ret, t.body.span); let b = g.finish(format!("test {:?}", t.name), 0, 0); g.c.tests.push((w, b));
    }
    g.c
}
#[derive(Default)]
struct F { ops: Vec<Op>, spans: Vec<Span>, slots: HashMap<usize, u16>, n: u16, epilogue: Option<(u16, Vec<usize>)>, loops: Vec<Loop> }
struct Loop { mark: u16, breaks: Vec<usize>, conts: Vec<usize> }
struct Gen<'a> { p: &'a Program, c: Compiled, natives: HashMap<usize, u16>, f: F }
impl Gen<'_> {
    fn op(&mut self, o: Op, s: Span) {
        // `x + 1` and `x - 1` are common enough to deserve one instruction.
        if let (Op::Add | Op::Sub, Some(Op::Const(k))) = (o, self.f.ops.last()) { if let Value::Int(i) = self.c.consts[*k as usize] { if i.abs() < i32::MAX as i64 { let n = self.f.ops.len() - 1; self.f.ops[n] = Op::AddK(if o == Op::Add { i as i32 } else { -i as i32 }); self.f.spans[n] = s; return } } }
        self.f.ops.push(o); self.f.spans.push(s)
    }
    fn here(&self) -> usize { self.f.ops.len() }
    fn jump(&mut self, o: Op, s: Span) -> usize { self.f.ops.push(o); self.f.spans.push(s); self.here() - 1 }
    fn patch(&mut self, at: usize, to: usize) { let t = to as u32; match &mut self.f.ops[at] { Op::Jump(x) | Op::JumpF(x) | Op::JumpT(x) | Op::ForList(_, x) | Op::ForRange(_, x) => *x = t, o => unreachable!("patch {:?}", o) } }
    fn finish(&mut self, name: String, arity: usize, params: usize) -> u32 { let mut f = std::mem::take(&mut self.f); fuse(&mut f, &self.c.consts); self.c.codes.push(Code { name, arity, nslots: f.n as usize, ops: f.ops, spans: f.spans, params }); self.c.codes.len() as u32 - 1 }
    fn tmp(&mut self) -> u16 { self.f.n = self.f.n.checked_add(1).expect("function too large"); self.f.n - 1 }
    fn slot_of(&mut self, l: usize) -> u16 { if let Some(s) = self.f.slots.get(&l) { return *s } let s = self.tmp(); self.f.slots.insert(l, s); s }
    fn konst(&mut self, v: Value, s: Span) { let k = self.c.consts.len() as u32; self.c.consts.push(v); self.f.ops.push(Op::Const(k)); self.f.spans.push(s) }
    fn ty(&self, e: &Expr) -> &Type { &self.p.ty[e.id as usize] }
    fn extern_call(&mut self, f: usize, n: usize, s: Span) { let o = match builtins::effect(&self.p.funcs[f].name) { Some(e) => Op::Effect(e as u16, n as u8), None if special(&self.p.funcs[f].name).is_some() => special(&self.p.funcs[f].name).unwrap(), None => Op::Native(self.natives[&f], n as u8) }; self.op(o, s) }
    fn call(&mut self, f: usize, n: usize, s: Span) { if self.p.funcs[f].kind == FnKind::Extern { self.extern_call(f, n, s) } else { self.op(Op::Call(f as u32), s) } }
    fn ret(&mut self, s: Span) { if let Some((r, _)) = self.f.epilogue { self.op(Op::Store(r), s); let j = self.jump(Op::Jump(0), s); self.f.epilogue.as_mut().unwrap().1.push(j) } else { if let Some(Op::Load(k)) = self.f.ops.last().copied() { let targets = self.f.ops.iter().any(|o| matches!(o, Op::Jump(t) | Op::JumpF(t) | Op::JumpT(t) if *t as usize == self.f.ops.len())); if !targets { let n = self.f.ops.len() - 1; self.f.ops[n] = Op::Take(k) } } self.op(Op::Ret, s) } }
    fn block(&mut self, b: &Block) { for s in &b.stmts { self.stmt(s) } match &b.last { Some(e) => self.expr(e), None => self.konst(Value::Unit, b.span) } }
    /// `x = x.f(...)`: hand the old value over instead of sharing it, so that builtins can update it in place.
    fn consuming(&mut self, l: usize, v: &Expr) -> bool {
        let EK::Method(r, _, args) = &v.kind else { return false }; let Res::Fn(f) = self.p.res[v.id as usize] else { return false };
        if self.p.funcs[f].kind != FnKind::Extern || !matches!(r.kind, EK::Var(_)) || self.p.res[r.id as usize] != Res::Local(l) || args.iter().any(|a| self.mentions(l, &a.e)) { return false }
        let s = self.slot_of(l); self.op(Op::Take(s), r.span); for a in args { self.expr(&a.e) } self.call(f, args.len() + 1, v.span); true
    }
    fn mentions(&self, l: usize, e: &Expr) -> bool { let mut found = false; walk(e, &mut |x| { if self.p.res[x.id as usize] == Res::Local(l) { found = true } if matches!(x.kind, EK::Return(_) | EK::Try(_) | EK::Break | EK::Continue) { found = true } }); found }
    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            SK::Let(p, _, e) => { self.expr(e); self.bind_pat(p) }
            SK::Var(id, _, _, e) => { self.expr(e); let l = self.slot_of(self.p.binds[id]); self.op(Op::Store(l), s.span) }
            SK::Expr(e) => { self.expr(e); self.op(Op::Pop, s.span) }
            SK::Assert(e) => match &e.kind { EK::Bin(b, x, y) if !matches!(b, Bin::And | Bin::Or | Bin::Add | Bin::Sub | Bin::Mul | Bin::Div | Bin::Rem) => { self.expr(x); self.expr(y); self.op(Op::AssertCmp(*b), e.span) } _ => { self.expr(e); self.op(Op::Check(Check::Assert), e.span) } },
            SK::Assign(id, _, segs, _, v) => {
                let Res::Local(l) = self.p.res[*id as usize] else { unreachable!() }; let slot = self.slot_of(l);
                if segs.is_empty() { if !self.consuming(l, v) { self.expr(v) } self.op(Op::Store(slot), s.span); return }
                let mut path = vec![]; let mut t = self.p.locals[l].ty.clone(); let mut sp = s.span;
                for g in segs { match g { Seg::Field(n) => { let Type::Named(k, a) = &t else { unreachable!() }; let c = self.p.types[*k].ctors[0]; let i = self.p.ctors[c].fields.iter().position(|f| f.0 == n.text).unwrap(); path.push(PathSeg::Field(i as u16)); t = self.p.field_types(c, a)[i].clone() }
                    Seg::Index(e) => { self.expr(e); sp = e.span; path.push(PathSeg::Index); if let Type::List(e) = &t { t = (**e).clone() } } } }
                self.expr(v); self.c.paths.push(path); self.op(Op::SetPath(slot, self.c.paths.len() as u32 - 1), sp)
            }
            SK::While(c, inv, b) => {
                let user = s.span.file != 0; let mark = self.tmp(); self.op(Op::Mark(mark), s.span); let top = self.here();
                if user { for i in inv { self.expr(i); self.op(Op::Check(Check::Invariant), i.span) } }
                self.expr(c); let out = self.jump(Op::JumpF(0), c.span); self.loop_body(mark, b, top, vec![out])
            }
            SK::For(p, e, b) => {
                let mark = self.tmp(); let a = self.tmp(); let i = self.tmp(); debug_assert_eq!(i, a + 1);
                let range = if let EK::Range(x, y) = &e.kind { self.expr(x); self.op(Op::Store(a), e.span); self.expr(y); self.op(Op::Store(i), e.span); true } else { self.expr(e); self.op(Op::Store(a), e.span); self.konst(Value::Int(0), e.span); self.op(Op::Store(i), e.span); false };
                self.op(Op::Mark(mark), s.span); let top = self.here(); let j = self.jump(if range { Op::ForRange(a, 0) } else { Op::ForList(a, 0) }, e.span); self.bind_pat(p); self.loop_body(mark, b, top, vec![j])
            }
        }
    }
    fn loop_body(&mut self, mark: u16, b: &Block, top: usize, mut outs: Vec<usize>) {
        self.f.loops.push(Loop { mark, breaks: vec![], conts: vec![] }); self.block(b); self.op(Op::Pop, b.span); let l = self.f.loops.pop().unwrap();
        for c in l.conts { self.patch(c, top) } self.op(Op::Jump(top as u32), b.span); outs.extend(l.breaks); let h = self.here(); for o in outs { self.patch(o, h) }
    }
    /// Pops a value and binds an irrefutable pattern to it.
    fn bind_pat(&mut self, p: &Pat) { match &p.kind { PK::Wild => self.op(Op::Pop, p.span), PK::Bind(_) => { let s = self.slot_of(self.p.binds[&p.id]); self.op(Op::Store(s), p.span) } _ => { let t = self.tmp(); self.op(Op::Store(t), p.span); let mut f = vec![]; self.test_pat(p, t, &mut f); let h = self.here(); for j in f { self.patch(j, h) } } } }
    /// Tests the value in slot `s`, jumping away (recorded in `fail`) on a mismatch.
    fn test_pat(&mut self, p: &Pat, s: u16, fail: &mut Vec<usize>) {
        let sp = p.span;
        let sub = |g: &mut Self, q: &Pat, o: Op, fail: &mut Vec<usize>| { if matches!(q.kind, PK::Wild) { return } g.op(Op::Load(s), q.span); g.op(o, q.span); let t = if matches!(q.kind, PK::Bind(_)) { g.slot_of(g.p.binds[&q.id]) } else { g.tmp() }; g.op(Op::Store(t), q.span); if !matches!(q.kind, PK::Bind(_)) { g.test_pat(q, t, fail) } };
        match &p.kind {
            PK::Wild => {}
            PK::Bind(_) => { let t = self.slot_of(self.p.binds[&p.id]); self.op(Op::Load(s), sp); self.op(Op::Store(t), sp) }
            PK::Int(_) | PK::Bool(_) | PK::Str(_) => { self.op(Op::Load(s), sp); self.konst(match &p.kind { PK::Int(i) => Value::Int(*i), PK::Bool(b) => Value::Bool(*b), PK::Str(t) => Value::text(t.clone()), _ => unreachable!() }, sp); self.op(Op::Eq, sp); fail.push(self.jump(Op::JumpF(0), sp)) }
            PK::Tuple(v) => for (i, q) in v.iter().enumerate() { sub(self, q, Op::Field(i as u16), fail) },
            PK::Ctor(..) | PK::Record(..) => {
                let Res::Ctor(c) = self.p.res[p.id as usize] else { unreachable!() }; let i = &self.p.ctors[c];
                if self.p.types[i.ty].ctors.len() > 1 { self.op(Op::Load(s), sp); self.op(Op::TagIs(c as u32), sp); fail.push(self.jump(Op::JumpF(0), sp)) }
                match &p.kind { PK::Ctor(_, v) => for (i, q) in v.iter().enumerate() { sub(self, q, Op::Field(i as u16), fail) }, PK::Record(_, fs, _) => for (n, q) in fs { let k = i.fields.iter().position(|f| f.0 == n.text).unwrap(); sub(self, q.as_ref().unwrap(), Op::Field(k as u16), fail) }, _ => {} }
            }
            PK::List(v, r) => {
                self.op(Op::Load(s), sp); self.op(if r.is_some() { Op::LenGe(v.len() as u32) } else { Op::LenIs(v.len() as u32) }, sp); fail.push(self.jump(Op::JumpF(0), sp));
                for (i, q) in v.iter().enumerate() { sub(self, q, Op::Elem(i as u32), fail) }
                if let Some(Some((id, n))) = r { self.op(Op::Load(s), n.span); self.op(Op::Rest(v.len() as u32), n.span); let t = self.slot_of(self.p.binds[id]); self.op(Op::Store(t), n.span) }
            }
        }
    }
    fn data(&mut self, c: usize, n: usize, s: Span) { self.op(Op::Data(c as u32, n as u16), s); if let Some(k) = self.c.invs.get(&self.p.ctors[c].ty).copied() { self.op(Op::Spread, s); self.op(Op::Call(k), s); self.op(Op::Check(Check::Where), s) } }
    fn expr(&mut self, e: &Expr) {
        let s = e.span;
        match &e.kind {
            EK::Int(i) => self.konst(Value::Int(*i), s), EK::Float(f) => self.konst(Value::Float(*f), s), EK::Bool(b) => self.konst(Value::Bool(*b), s), EK::Unit => self.konst(Value::Unit, s),
            EK::Str(ps) => { if let [StrPart::Lit(l)] = ps.as_slice() { return self.konst(Value::text(l.clone()), s) } for p in ps { match p { StrPart::Lit(l) => self.konst(Value::text(l.clone()), s), StrPart::Expr(x) => self.expr(x) } } self.op(Op::Text(ps.len() as u16), s) }
            EK::Var(_) | EK::Field(..) if !matches!(self.p.res[e.id as usize], Res::None) => match self.p.res[e.id as usize] {
                Res::Local(l) => { let k = self.slot_of(l); self.op(Op::Load(k), s) }
                Res::Const(f) | Res::QualConst(f) => self.op(Op::CallConst(f as u32), s),
                Res::Fn(f) | Res::QualFn(f) => self.op(Op::Closure(f as u32, 0), s),
                Res::Ctor(c) | Res::QualCtor(c) => { let n = self.p.ctors[c].fields.len(); if n == 0 { self.konst(Value::Enum(c as u32), s) } else {
                    let o = std::mem::take(&mut self.f); for _ in 0..n { let t = self.tmp(); self.op(Op::Load(t), s) } self.data(c, n, s); self.op(Op::Ret, s); let k = self.finish(self.p.ctors[c].name.clone(), n, n); self.f = o; self.op(Op::Closure(k, 0), s) } }
                Res::None => unreachable!(),
            },
            EK::Var(n) => unreachable!("unresolved {}", n),
            EK::List(v) => { for x in v { self.expr(x) } self.op(Op::List(v.len() as u32), s) }
            EK::Tuple(v) => { for x in v { self.expr(x) } self.op(Op::Data(TUPLE, v.len() as u16), s) }
            EK::Range(a, b) => { self.expr(a); self.expr(b); self.op(Op::Range, s) }
            EK::Neg(a) => { let f = *self.ty(e) == Type::Float; self.expr(a); self.op(if f { Op::FNeg } else { Op::Neg }, s) }
            EK::Not(a) => { self.expr(a); self.op(Op::Not, s) }
            EK::Bin(b @ (Bin::And | Bin::Or), x, y) => { self.expr(x); let j = self.jump(if *b == Bin::And { Op::JumpF(0) } else { Op::JumpT(0) }, s); self.expr(y); let k = self.jump(Op::Jump(0), s); let h = self.here(); self.patch(j, h); self.konst(Value::Bool(*b == Bin::Or), s); let h = self.here(); self.patch(k, h) }
            EK::Bin(b, x, y) => {
                let t = self.ty(x).clone(); let t = if t == Type::Never { self.ty(y).clone() } else { t }; let fl = t == Type::Float; let int = t == Type::Int; self.expr(x); self.expr(y);
                self.op(match (b, fl, int) { (Bin::Add, false, _) => Op::Add, (Bin::Sub, false, _) => Op::Sub, (Bin::Mul, false, _) => Op::Mul, (Bin::Div, false, _) => Op::Div, (Bin::Rem, false, _) => Op::Rem, (Bin::Add, ..) => Op::FAdd, (Bin::Sub, ..) => Op::FSub, (Bin::Mul, ..) => Op::FMul, (Bin::Div, ..) => Op::FDiv, (Bin::Rem, ..) => Op::FRem,
                    (Bin::Eq, ..) => Op::Eq, (Bin::Ne, ..) => Op::Ne, (Bin::Lt, _, true) => Op::ILt, (Bin::Le, _, true) => Op::ILe, (Bin::Gt, _, true) => Op::IGt, (Bin::Ge, _, true) => Op::IGe, (Bin::Lt, ..) => Op::Lt, (Bin::Le, ..) => Op::Le, (Bin::Gt, ..) => Op::Gt, (Bin::Ge, ..) => Op::Ge, (Bin::And | Bin::Or, ..) => unreachable!() }, s)
            }
            EK::If(c, t, f) => { self.expr(c); let j = self.jump(Op::JumpF(0), c.span); self.block(t); let k = self.jump(Op::Jump(0), s); let h = self.here(); self.patch(j, h); match f { Some(f) => self.expr(f), None => self.konst(Value::Unit, s) } let h = self.here(); self.patch(k, h) }
            EK::Block(b) => self.block(b),
            EK::Match(x, arms) => {
                self.expr(x); let t = self.tmp(); self.op(Op::Store(t), x.span); let mut ends = vec![]; let mut fail: Vec<usize> = vec![];
                for a in arms { let h = self.here(); for j in fail.drain(..) { self.patch(j, h) } self.test_pat(&a.pat, t, &mut fail); if let Some(g) = &a.guard { self.expr(g); fail.push(self.jump(Op::JumpF(0), g.span)) } self.expr(&a.body); ends.push(self.jump(Op::Jump(0), a.body.span)) }
                let h = self.here(); for j in fail { self.patch(j, h) }
                if self.p.ty[x.id as usize] == Type::Never { self.konst(Value::Unit, s) } else { self.konst(Value::Bool(false), s); self.op(Op::Check(Check::Unreachable), s); self.konst(Value::Unit, s) }
                let h = self.here(); for j in ends { self.patch(j, h) }
            }
            EK::Lambda(ps, b) => {
                let caps = self.p.captures.get(&e.id).cloned().unwrap_or_default(); let o = std::mem::take(&mut self.f);
                for i in 0..ps.len() { self.slot_of(self.p.binds[&(e.id + 1 + i as u32)]); } for c in &caps { self.slot_of(*c); }
                self.expr(b); self.ret(b.span); let k = self.finish("anonymous function".into(), ps.len() + caps.len(), ps.len()); self.f = o;
                for c in &caps { let l = self.slot_of(*c); self.op(Op::Load(l), s) } self.op(Op::Closure(k, caps.len() as u16), s)
            }
            EK::Record(_, base, fs) => {
                let Res::Ctor(c) = self.p.res[e.id as usize] else { unreachable!() }; let fields: Vec<String> = self.p.ctors[c].fields.iter().map(|f| f.0.clone()).collect();
                if base.is_none() && fs.iter().map(|f| &f.0.text).eq(fields.iter()) { for f in fs { self.expr(&f.1) } } else {
                    let b = base.as_ref().map(|b| { self.expr(b); let t = self.tmp(); self.op(Op::Store(t), b.span); t });
                    let ts: Vec<u16> = fs.iter().map(|f| { self.expr(&f.1); let t = self.tmp(); self.op(Op::Store(t), f.0.span); t }).collect();
                    for (i, n) in fields.iter().enumerate() { match fs.iter().position(|f| f.0.text == *n) { Some(k) => self.op(Op::Take(ts[k]), s), None => { self.op(Op::Load(b.unwrap()), s); self.op(Op::Field(i as u16), s) } } }
                }
                self.data(c, fields.len(), s)
            }
            EK::Field(b, n) => { let Type::Named(k, _) = self.ty(b).clone() else { unreachable!() }; let c = self.p.types[k].ctors[0]; let i = self.p.ctors[c].fields.iter().position(|f| f.0 == n.text).unwrap(); self.expr(b); self.op(Op::Field(i as u16), s) }
            EK::Index(b, i) => { self.expr(b); self.expr(i); self.op(Op::Index, s) }
            EK::Call(f, args) => match (&f.kind, self.p.res[f.id as usize]) {
                (EK::Var(_), Res::Fn(g)) => { for a in args { self.expr(&a.e) } self.call(g, args.len(), s) }
                (EK::Var(_), Res::Ctor(c)) => { for a in args { self.expr(&a.e) } self.data(c, args.len(), s) }
                _ => { self.expr(f); for a in args { self.expr(&a.e) } self.op(Op::CallV(args.len() as u16), s) }
            },
            EK::Method(r, _, args) => match self.p.res[e.id as usize] {
                Res::Fn(f) => { self.expr(r); for a in args { self.expr(&a.e) } self.call(f, args.len() + 1, s) }
                Res::QualFn(f) => { for a in args { self.expr(&a.e) } self.call(f, args.len(), s) }
                Res::QualCtor(c) => { for a in args { self.expr(&a.e) } self.data(c, args.len(), s) }
                _ => unreachable!(),
            },
            EK::Try(x) => { let good = if matches!(self.ty(x), Type::Named(n, _) if *n == self.p.prelude_type("Option")) { SOME } else { OK }; self.expr(x); let t = self.tmp(); self.op(Op::Store(t), s); self.op(Op::Load(t), s); self.op(Op::TagIs(good), s); let j = self.jump(Op::JumpT(0), s); self.op(Op::Load(t), s); self.ret(s); let h = self.here(); self.patch(j, h); self.op(Op::Take(t), s); self.op(Op::Field(0), s) }
            EK::Return(v) => { match v { Some(v) => self.expr(v), None => self.konst(Value::Unit, s) } self.ret(s) }
            EK::Break | EK::Continue => { let m = self.f.loops.last().unwrap().mark; self.op(Op::Unwind(m), s); let j = self.jump(Op::Jump(0), s); let l = self.f.loops.last_mut().unwrap(); if matches!(e.kind, EK::Break) { l.breaks.push(j) } else { l.conts.push(j) } }
        }
    }
}
/// Replaces common sequences by single instructions. A sequence is left alone if a jump lands inside it.
fn fuse(f: &mut F, consts: &[Value]) {
    let ops = std::mem::take(&mut f.ops); let spans = std::mem::take(&mut f.spans); let mut target = vec![false; ops.len() + 1];
    for o in &ops { if let Op::Jump(t) | Op::JumpF(t) | Op::JumpT(t) | Op::ForList(_, t) | Op::ForRange(_, t) = o { target[*t as usize] = true } }
    let cmp = |o: &Op| Some(match o { Op::ILt => Cmp::Lt, Op::ILe => Cmp::Le, Op::IGt => Cmp::Gt, Op::IGe => Cmp::Ge, _ => return None }); let small = |k: u32| if let Value::Int(i) = consts[k as usize] { i32::try_from(i).ok() } else { None };
    let mut map = vec![0u32; ops.len() + 1]; let mut i = 0;
    while i < ops.len() {
        map[i] = f.ops.len() as u32; let free = |n: usize| i + n <= ops.len() && !target[i + 1..i + n].contains(&true);
        // (instruction, how many it replaces, which of them can stop the program)
        let (o, n, at) = match &ops[i..] {
            [Op::Load(a), Op::Load(b), c, Op::JumpF(t), ..] if free(4) && cmp(c).is_some() => (Op::JumpCmp(cmp(c).unwrap(), *a, *b, *t), 4, 2),
            [Op::Load(a), Op::Const(k), c, Op::JumpF(t), ..] if free(4) && cmp(c).is_some() && small(*k).is_some() => (Op::JumpCmpK(cmp(c).unwrap(), *a, small(*k).unwrap(), *t), 4, 2),
            [Op::Load(a), Op::TagIs(c), Op::JumpF(t), ..] if free(3) => (Op::JumpTag(*a, *c, *t), 3, 1),
            [Op::Load(a), Op::AddK(k), Op::Store(b), ..] if a == b && free(3) => (Op::Inc(*a, *k), 3, 1),
            [Op::Load(a), Op::Load(b), Op::Index, ..] if free(3) => (Op::LoadIndex(*a, *b), 3, 2),
            [Op::Load(a), Op::AddK(k), ..] if free(2) => (Op::LoadAdd(*a, *k), 2, 1), [Op::Load(a), Op::Field(k), ..] if free(2) => (Op::LoadField(*a, *k), 2, 1),
            [o, ..] => (*o, 1, 0), [] => unreachable!() };
        f.ops.push(o); f.spans.push(spans[i + at]); i += n;
    }
    map[ops.len()] = f.ops.len() as u32;
    for o in &mut f.ops { if let Op::Jump(t) | Op::JumpF(t) | Op::JumpT(t) | Op::ForList(_, t) | Op::ForRange(_, t) | Op::JumpCmp(_, _, _, t) | Op::JumpCmpK(_, _, _, t) | Op::JumpTag(_, _, t) = o { *t = map[*t as usize] } }
}
/// Visits `e` and every expression inside it.
pub fn walk(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    f(e);
    match &e.kind {
        EK::Str(v) => for p in v { if let StrPart::Expr(x) = p { walk(x, f) } }, EK::List(v) | EK::Tuple(v) => for x in v { walk(x, f) },
        EK::Record(_, b, fs) => { if let Some(b) = b { walk(b, f) } for x in fs { walk(&x.1, f) } }
        EK::Call(c, a) | EK::Method(c, _, a) => { walk(c, f); for x in a { walk(&x.e, f) } }
        EK::Field(b, _) | EK::Neg(b) | EK::Not(b) | EK::Try(b) | EK::Return(Some(b)) | EK::Lambda(_, b) => walk(b, f),
        EK::Index(a, b) | EK::Bin(_, a, b) | EK::Range(a, b) => { walk(a, f); walk(b, f) }
        EK::If(c, t, e) => { walk(c, f); walk_block(t, f); if let Some(e) = e { walk(e, f) } }
        EK::Match(s, arms) => { walk(s, f); for a in arms { if let Some(g) = &a.guard { walk(g, f) } walk(&a.body, f) } }
        EK::Block(b) => walk_block(b, f), _ => {}
    }
}
pub fn walk_block(b: &Block, f: &mut dyn FnMut(&Expr)) {
    for s in &b.stmts { match &s.kind {
        SK::Let(_, _, e) | SK::Var(_, _, _, e) | SK::Expr(e) | SK::Assert(e) => walk(e, f),
        SK::Assign(_, _, p, _, e) => { for g in p { if let Seg::Index(i) = g { walk(i, f) } } walk(e, f) }
        SK::While(c, i, b) => { walk(c, f); for x in i { walk(x, f) } walk_block(b, f) } SK::For(_, e, b) => { walk(e, f); walk_block(b, f) } } }
    if let Some(l) = &b.last { walk(l, f) }
}
pub fn rc<T>(t: T) -> Rc<T> { Rc::new(t) }
