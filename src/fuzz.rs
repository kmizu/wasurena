//! Generated inputs: finding counterexamples to contracts, and comparing two versions of a program.
use crate::{ast::*, compile::*, fmt, host::{mix, Sim}, lexer::{Lexer, StrTok, Tok}, types::*, value::*, vm::*};
use std::{collections::{BTreeMap, BTreeSet}, rc::Rc};

pub struct Rng(pub u64);
impl Rng { pub fn next(&mut self) -> u64 { self.0 = self.0.wrapping_add(1); mix(self.0) } pub fn below(&mut self, n: usize) -> usize { (self.next() % n.max(1) as u64) as usize } }
#[derive(Default, Clone)]
pub struct Pool { ints: Vec<i64>, texts: Vec<String> }
/// Literals from the source are the values most likely to reach special cases.
pub fn pool(p: &Program) -> Pool {
    let mut ints = BTreeSet::new(); let mut texts = BTreeSet::new();
    fn go(t: &[crate::lexer::Token], i: &mut BTreeSet<i64>, s: &mut BTreeSet<String>) { for t in t { match &t.tok { Tok::Int(n) => { i.insert(*n); } Tok::Str(p) => for p in p { match p { StrTok::Lit(l) => { if l.len() < 40 { s.insert(l.clone()); } } StrTok::Toks(t) => go(t, i, s) } }, _ => {} } } }
    for (n, (_, src)) in p.sources.files.iter().enumerate().skip(1) { go(&Lexer::new(src, n as u16).lex(), &mut ints, &mut texts) }
    Pool { ints: ints.into_iter().take(200).collect(), texts: texts.into_iter().take(200).collect() }
}
pub struct Gen<'a> { pub p: &'a Program, pub c: &'a Compiled, pub pool: Pool, pub rng: Rng }
pub fn well_formed(p: &Program, c: &Compiled, v: &Value) -> bool { Gen { p, c, pool: Pool { ints: vec![], texts: vec![] }, rng: Rng(0) }.valid(v) }
impl Gen<'_> {
    pub fn value(&mut self, t: &Type, size: usize, depth: usize) -> Option<Value> {
        if depth > 14 { return None }
        Some(match t {
            Type::Unit => Value::Unit, Type::Bool => Value::Bool(self.rng.below(2) == 0),
            Type::Int | Type::Param(_) | Type::Var(_) => { let r = self.rng.below(10); let v = if r < 4 { self.rng.below(14) as i64 - 3 } else if r < 7 && !self.pool.ints.is_empty() { let k = self.rng.below(self.pool.ints.len()); self.pool.ints[k].saturating_add(self.rng.below(3) as i64 - 1) } else if r < 9 { self.rng.below(2001) as i64 - 1000 } else { self.rng.below(2_000_001) as i64 - 1_000_000 }; Value::Int(v) }
            Type::Float => { let r = self.rng.below(8); Value::Float(match r { 0 => 0.0, 1 => 1.0, 2 => -1.5, 3 => 1e9, _ => (self.rng.below(20001) as f64 - 10000.0) / 8.0 }) }
            Type::Text => { let r = self.rng.below(10); if r < 4 && !self.pool.texts.is_empty() { let k = self.rng.below(self.pool.texts.len()); Value::text(self.pool.texts[k].clone()) } else if r < 5 { Value::text(self.rng.below(200).to_string()) } else { const C: &[&str] = &["a", "b", "z", "A", "0", "1", "9", " ", ",", "-", "=", "\"", "\n", ".", "é", "日"]; let n = self.rng.below(size.min(12) + 1); Value::text((0..n).map(|_| C[self.rng.below(C.len())]).collect::<String>()) } }
            Type::List(e) => { let n = self.rng.below(size.min(12) + 1); let mut v = vec![]; for _ in 0..n { match self.value(e, size / 2, depth + 1) { Some(x) => v.push(x), None => break } } if v.is_empty() && matches!(**e, Type::Fn(..)) { return None } Value::list(v) }
            Type::Map(k, w) => { let n = self.rng.below(size.min(8) + 1); let mut m = crate::pmap::PMap::new(); for _ in 0..n { if let (Some(a), Some(b)) = (self.value(k, size / 2, depth + 1), self.value(w, size / 2, depth + 1)) { m.insert(a, b); } } Value::Map(Rc::new(m)) }
            Type::Tuple(v) => Value::data(TUPLE, v.iter().map(|t| self.value(t, size, depth + 1)).collect::<Option<_>>()?),
            Type::Named(n, a) => {
                let cs = self.p.types[*n].ctors.clone(); let small: Vec<usize> = cs.iter().copied().filter(|c| !self.p.ctors[*c].fields.iter().any(|f| mentions(&f.1, *n))).collect();
                let c = if size == 0 && !small.is_empty() { small[self.rng.below(small.len())] } else { cs[self.rng.below(cs.len())] }; let ts = self.p.field_types(c, a);
                for _ in 0..40 { let f = ts.iter().map(|t| self.value(t, size / 2, depth + 1)).collect::<Option<Vec<_>>>()?;
                    if let Some(k) = self.c.invs.get(n) { let mut h = crate::host::NoHost; let mut vm = Vm::new(self.c, &self.p.sources, &mut h); vm.steps = 100_000; if !matches!(vm.call(*k, f.clone()), Ok(Value::Bool(true))) { continue } } return Some(Value::data(c as u32, f)) } return None }
            Type::Fn(..) | Type::Never => return None,
        })
    }
    fn valid(&self, v: &Value) -> bool {
        match v { Value::List(l) => l.iter().all(|v| self.valid(v)), Value::Map(m) => m.iter().all(|(k, v)| self.valid(k) && self.valid(v)),
            Value::Data(d) => d.fields.iter().all(|v| self.valid(v)) && (d.ctor == TUPLE || self.c.invs.get(&self.p.ctors[d.ctor as usize].ty).is_none_or(|k| { let mut h = crate::host::NoHost; let mut vm = Vm::new(self.c, &self.p.sources, &mut h); vm.steps = 100_000; matches!(vm.call(*k, d.fields.clone()), Ok(Value::Bool(true))) })), _ => true }
    }
    /// Makes a failing input smaller for as long as `fails` still holds.
    pub fn shrink(&self, mut args: Vec<Value>, fails: &mut dyn FnMut(&[Value]) -> bool) -> Vec<Value> {
        let mut left = 600;
        'again: loop { for i in 0..args.len() { for s in smaller(&args[i]) { if left == 0 { return args } if !self.valid(&s) { continue } left -= 1; let mut a = args.clone(); a[i] = s; if fails(&a) { args = a; continue 'again } } } return args }
    }
}
fn mentions(t: &Type, n: usize) -> bool { match t { Type::Named(m, a) => *m == n || a.iter().any(|t| mentions(t, n)), Type::List(t) => mentions(t, n), Type::Map(a, b) => mentions(a, n) || mentions(b, n), Type::Tuple(v) => v.iter().any(|t| mentions(t, n)), _ => false } }
fn smaller(v: &Value) -> Vec<Value> {
    let with = |f: &[Value], c: u32| -> Vec<Value> { let mut o = vec![]; for i in 0..f.len() { for s in smaller(&f[i]) { let mut g = f.to_vec(); g[i] = s; o.push(Value::data(c, g)) } } o };
    match v {
        Value::Bool(true) => vec![Value::Bool(false)], Value::Int(0) => vec![], Value::Int(i) => { let mut o = vec![Value::Int(0), Value::Int(i / 2)]; if *i < 0 { o.push(Value::Int(-i)) } o.push(Value::Int(i - i.signum())); o.retain(|x| x != v); o }
        Value::Float(f) if *f != 0.0 => [0.0, 1.0, f.trunc()].into_iter().filter(|x| x != f && x.abs() <= f.abs()).map(Value::Float).collect(),
        Value::Text(s) => { let c: Vec<char> = s.chars().collect(); let n = c.len(); let mut o = vec![]; if n > 1 { o.push(Value::text("")); o.push(Value::text(c[..n / 2].iter().collect::<String>())); o.push(Value::text(c[n / 2..].iter().collect::<String>())) } for i in 0..n.min(20) { let mut d = c.clone(); d.remove(i); o.push(Value::text(d.into_iter().collect::<String>())) } o }
        Value::List(l) => { let n = l.len(); let mut o = vec![]; if n > 1 { o.push(Value::list(vec![])); o.push(Value::list(l[..n / 2].to_vec())); o.push(Value::list(l[n / 2..].to_vec())) } for i in 0..n { let mut d = (**l).clone(); d.remove(i); o.push(Value::list(d)) } for i in 0..n { for s in smaller(&l[i]) { let mut d = (**l).clone(); d[i] = s; o.push(Value::list(d)) } } o }
        Value::Map(m) => { let mut o = vec![]; for k in m.keys() { let mut d = (**m).clone(); d.remove(k); o.push(Value::Map(Rc::new(d))) } for (k, v) in m.iter() { for s in smaller(v) { let mut d = (**m).clone(); d.insert(k.clone(), s); o.push(Value::Map(Rc::new(d))) } } o }
        Value::Data(d) => with(&d.fields, d.ctor), _ => vec![],
    }
}

pub const STEPS: u64 = 200_000;
fn routes<'a>(t: impl Iterator<Item = &'a String>) -> Rc<Vec<String>> { let s: BTreeSet<String> = t.filter(|s| s.starts_with('/')).cloned().chain(["/".to_string()]).collect(); Rc::new(s.into_iter().collect()) }
fn world(seed: u64, routes: &Rc<Vec<String>>) -> Sim { Sim { seed, routes: routes.clone(), invent: true, args: if seed % 3 == 0 { vec![] } else { vec!["in.txt".into(), "2".into()] }, now: 1_700_000_000_000, ..Default::default() } }
fn run(p: &Program, c: &Compiled, f: usize, args: &[Value], seed: u64, routes: &Rc<Vec<String>>) -> (Result<Value, Trap>, Sim) { let mut s = world(seed, routes); let r = { let mut vm = Vm::new(c, &p.sources, &mut s); vm.steps = STEPS; vm.max_depth = 20_000; vm.call(f as u32, args.to_vec()) }; (r, s) }
/// The caller broke `requires`, so the input says nothing about the function.
fn rejected(p: &Program, f: usize, t: &Trap) -> bool { t.kind == Kind::Contract(Check::Requires) && t.calls.len() == 1 && t.calls[0].name == p.fn_name(f) && t.span.start >= p.funcs[f].decl.span.start && t.msg.starts_with("the call breaks") }

/// Like `run`, but an error that ended only its request counts as an error of the program.
fn strict(p: &Program, c: &Compiled, f: usize, args: &[Value], seed: u64, routes: &Rc<Vec<String>>) -> Result<Value, Trap> { let (r, s) = run(p, c, f, args, seed, routes); match s.caught.into_iter().find(|t| !t.kind.is_limit() && t.kind != Kind::Denied) { Some(t) if r.is_ok() => Err(t), _ => r } }

pub enum Verdict { /** held for this many inputs */ Held(usize), Broken { args: Vec<String>, trap: Trap }, /** why nothing was tried */ Untested(String) }
pub fn explore(p: &Program, c: &Compiled, f: usize, runs: usize, seed: u64) -> Verdict {
    let i = &p.funcs[f]; let mut g = Gen { p, c, pool: pool(p), rng: Rng(seed ^ mix(f as u64)) }; let rt = routes(g.pool.texts.iter()); let mut ok = 0; let tries = if i.params.is_empty() { if i.effs.is_empty() { 1 } else { runs.min(40) } } else { runs * 20 };
    for k in 0..tries {
        if ok >= runs { break } let Some(args) = i.params.iter().map(|t| g.value(t, 1 + k % 12, 0)).collect::<Option<Vec<_>>>() else { if i.params.iter().any(|t| matches!(t, Type::Fn(..))) { return Verdict::Untested("it takes a function".into()) } continue };
        let ws = seed.wrapping_add(k as u64);
        match strict(p, c, f, &args, ws, &rt) {
            Err(t) if t.kind.is_limit() || rejected(p, f, &t) => {}
            Err(t) => { let (kind, span) = (t.kind, t.span); let args = g.shrink(args, &mut |a| matches!(strict(p, c, f, a, ws, &rt), Err(u) if u.kind == kind && u.span == span && !rejected(p, f, &u))); let trap = strict(p, c, f, &args, ws, &rt).err().unwrap_or(t); return Verdict::Broken { args: named(p, c, f, &args), trap } }
            Ok(_) => ok += 1,
        }
    }
    if ok == 0 { Verdict::Untested("no generated input met its conditions within the limits".into()) } else { Verdict::Held(ok) }
}
fn named(p: &Program, c: &Compiled, f: usize, a: &[Value]) -> Vec<String> { p.funcs[f].decl.params.iter().zip(a).map(|(q, v)| format!("{}: {}", q.name.text, brief(v, c))).collect() }

pub struct TestResult { pub name: String, pub trap: Option<Trap>, /** (request that failed, resulting trap) */ pub faults: Vec<(String, Trap)>, pub injected: usize }
pub fn run_test(p: &Program, c: &Compiled, k: usize) -> TestResult {
    let (w, body) = c.tests[k]; let mut r = TestResult { name: p.tests[k].name.clone(), trap: None, faults: vec![], injected: 0 };
    let base = match w { Some(w) => { let mut h = crate::host::NoHost; let mut vm = Vm::new(c, &p.sources, &mut h); vm.steps = 50_000_000; match vm.call(w, vec![]) { Ok(v) => Sim::from_world(&v), Err(t) => { r.trap = Some(t); return r } } } None => Sim { seed: 1, ..Default::default() } };
    let go = |fail: Option<usize>, steps: u64| { let mut s = Sim { fail_at: fail, ..base.clone() }; let r = { let mut vm = Vm::new(c, &p.sources, &mut s); vm.steps = steps; vm.call(body, vec![]) }; let r = match s.caught.iter().find(|t| !t.kind.is_limit()) { Some(t) if r.is_ok() || fail.is_some() => Err(t.clone()), _ => r }; (r, s) };
    let (res, s) = go(None, 50_000_000); if let Err(t) = res { r.trap = Some(t); return r }
    // Make each fallible request fail once. The test's own asserts may then fail; the program itself must not stop.
    for n in 0..s.fallible.min(50) { r.injected += 1; let (res, s) = go(Some(n), 5_000_000); if let Err(t) = res { if t.calls.len() > 1 && !t.kind.is_limit() { r.faults.push((s.failed.unwrap_or("?").into(), t)) } } }
    r
}

// ---- comparing two versions
#[derive(Debug)]
pub enum Change { Added(Effs), Removed, /** the interface differs: (old, new) */ Signature(String, String), Differs { args: Vec<String>, old: String, new: String }, Same(usize), Unknown(String) }
/// The formatted source of `f` and of every user function and type it reaches. Equal text means equal behaviour.
fn closure_text(p: &Program, f: usize) -> String {
    let mut seen = BTreeSet::from([f]); let mut todo = vec![f]; let mut out = BTreeMap::new(); let mut types = BTreeSet::new();
    fn ty(p: &Program, t: &Type, o: &mut BTreeSet<usize>) { match t { Type::Named(n, a) => { for t in a { ty(p, t, o) } if o.insert(*n) { for c in &p.types[*n].ctors { for f in &p.ctors[*c].fields { ty(p, &f.1, o) } } } } Type::List(t) => ty(p, t, o), Type::Map(a, b) => { ty(p, a, o); ty(p, b, o) } Type::Tuple(v) => for t in v { ty(p, t, o) }, Type::Fn(a, r, _) => { for t in a { ty(p, t, o) } ty(p, r, o) } _ => {} } }
    while let Some(f) = todo.pop() {
        let i = &p.funcs[f]; if !p.is_user(i.module) { continue } out.insert(p.fn_name(f), fmt::function(&p.sources, &i.decl)); for t in i.params.iter().chain([&i.ret]) { ty(p, t, &mut types) }
        let mut see = |e: &Expr| { if let Res::Fn(g) | Res::QualFn(g) | Res::Const(g) | Res::QualConst(g) = p.res[e.id as usize] { if seen.insert(g) { todo.push(g) } } ty(p, &p.ty[e.id as usize], &mut types) };
        for e in i.decl.requires.iter().chain(&i.decl.ensures) { walk(e, &mut see) } if let Some(b) = &i.decl.body { walk_block(b, &mut see) }
    }
    // A `where` condition may call functions that are not reached otherwise, so include them by name.
    let mut s: String = out.values().cloned().collect(); for t in types { if p.is_user(p.types[t].module) { s += &fmt::type_decl(&p.sources, &p.types[t].decl); if let Some(e) = &p.types[t].decl.inv { walk(e, &mut |x| if let Res::Fn(g) | Res::QualFn(g) | Res::Const(g) | Res::QualConst(g) = p.res[x.id as usize] { if p.is_user(p.funcs[g].module) { s += &fmt::function(&p.sources, &p.funcs[g].decl) } }) } } } s
}
/// Rewrites a value of the new program into the old one, whose constructors are numbered differently.
fn translate(v: &Value, map: &BTreeMap<u32, u32>) -> Option<Value> {
    Some(match v { Value::List(l) => Value::list(l.iter().map(|v| translate(v, map)).collect::<Option<_>>()?), Value::Map(m) => Value::Map(Rc::new(m.iter().map(|(k, v)| Some((translate(k, map)?, translate(v, map)?))).collect::<Option<_>>()?)),
        Value::Enum(c) => Value::Enum(*map.get(c)?), Value::Data(d) => Value::data(if d.ctor == TUPLE { TUPLE } else { *map.get(&d.ctor)? }, d.fields.iter().map(|v| translate(v, map)).collect::<Option<_>>()?), v => v.clone() })
}
pub struct Side<'a> { pub p: &'a Program, pub c: &'a Compiled }
pub fn diff(old: Side, new: Side, runs: usize, seed: u64) -> Vec<(String, Change)> {
    let user = |p: &Program| -> BTreeMap<String, usize> { (0..p.funcs.len()).filter(|f| p.is_user(p.funcs[*f].module)).map(|f| (p.fn_name(f), f)).collect() }; let (a, b) = (user(old.p), user(new.p)); let mut out = vec![];
    let ck = |p: &Program, c: usize| format!("{}.{}({})", p.type_name(p.ctors[c].ty), p.ctors[c].name, p.ctors[c].fields.iter().map(|f| format!("{}:{}", f.0, p.show(&f.1, &[]))).collect::<Vec<_>>().join(","));
    let olds: BTreeMap<String, u32> = (0..old.p.ctors.len()).map(|c| (ck(old.p, c), c as u32)).collect(); let map: BTreeMap<u32, u32> = (0..new.p.ctors.len()).filter_map(|c| Some((c as u32, *olds.get(&ck(new.p, c))?))).collect();
    for (n, f) in &a { if !b.contains_key(n) { out.push((n.clone(), Change::Removed)); let _ = f; } }
    for (n, g) in &b {
        let Some(f) = a.get(n) else { out.push((n.clone(), Change::Added(new.p.funcs[*g].effs.minus(Effs::POLY)))); continue };
        if closure_text(old.p, *f) == closure_text(new.p, *g) { continue }
        let (so, sn) = (old.p.signature(*f), new.p.signature(*g)); if so != sn { out.push((n.clone(), Change::Signature(so, sn))) }
        let (x, y) = (&old.p.funcs[*f], &new.p.funcs[*g]); let ps = |p: &Program, i: &FuncInfo| i.params.iter().map(|t| p.show(t, &[])).collect::<Vec<_>>(); if ps(old.p, x) != ps(new.p, y) || old.p.show(&x.ret, &[]) != new.p.show(&y.ret, &[]) { out.push((n.clone(), Change::Unknown("its parameters or result have other types, so the versions cannot be run side by side".into()))); continue }
        if y.params.iter().any(|t| matches!(t, Type::Fn(..))) { out.push((n.clone(), Change::Unknown("it takes a function, which cannot be generated".into()))); continue }
        let mut gen = Gen { p: new.p, c: new.c, pool: pool(new.p), rng: Rng(seed) }; let q = pool(old.p); gen.pool.ints.extend(q.ints); gen.pool.texts.extend(q.texts); let rt = routes(gen.pool.texts.iter());
        // What each version did, or None if this input decides nothing.
        let both = |args: &[Value], ws: u64| -> Option<(String, String)> {
            let oa = args.iter().map(|v| translate(v, &map)).collect::<Option<Vec<_>>>()?; let one = |s: &Side, f: usize, a: &[Value]| -> Option<String> { let (r, w) = run(s.p, s.c, f, a, ws, &rt); let mut o = String::new(); for (e, a, _) in &w.log { o += &format!("{}({}); ", e.name(), a.iter().map(|v| brief(v, s.c)).collect::<Vec<_>>().join(", ")) }
                Some(match r { Ok(v) => format!("{}returns {}", o, shown(&v, s.c)), Err(t) if t.kind.is_limit() => return None, Err(t) if rejected(s.p, f, &t) => "rejects the input".into(), Err(t) => format!("{}stops [{}]", o, t.kind.code()) }) };
            Some((one(&old, *f, &oa)?, one(&new, *g, args)?)) };
        let mut same = 0; let mut found = None;
        for k in 0..runs * 10 { if same >= runs { break } let Some(args) = y.params.iter().map(|t| gen.value(t, 1 + k % 12, 0)).collect::<Option<Vec<_>>>() else { continue }; let ws = seed.wrapping_add(k as u64);
            match both(&args, ws) { Some((p, q)) if p != q => { found = Some((args, ws)); break } Some((p, _)) if p != "rejects the input" => same += 1, _ => {} } }
        out.push((n.clone(), match found { Some((args, ws)) => { let args = gen.shrink(args, &mut |a| matches!(both(a, ws), Some((p, q)) if p != q)); let (p, q) = both(&args, ws).unwrap(); Change::Differs { args: named(new.p, new.c, *g, &args), old: p, new: q } } None if same == 0 => Change::Unknown("no input could be compared within the limits".into()), None => Change::Same(same) }));
    }
    out
}
