use crate::{ast::Bin, builtins, compile::*, diag::*, host::Host, json::Json, value::*};
use std::{cmp::Ordering, collections::HashMap, rc::Rc};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check { Requires, Ensures, Invariant, Where, Assert, Unreachable }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind { Contract(Check), Index, Divide, Overflow, Panic, Stack, Steps, Memory, /** the host refused, for example for lack of permission */ Denied, Diverged, InDoubt, Journal, Killed, /** the old version has done its last request */ Handover }
impl Kind {
    pub fn code(self) -> &'static str { match self { Kind::Contract(Check::Requires) => "requires", Kind::Contract(Check::Ensures) => "ensures", Kind::Contract(Check::Invariant) => "invariant", Kind::Contract(Check::Where) => "where", Kind::Contract(Check::Assert) => "assert", Kind::Contract(Check::Unreachable) => "internal",
        Kind::Index => "index", Kind::Divide => "divide", Kind::Overflow => "overflow", Kind::Panic => "panic", Kind::Stack => "stack", Kind::Steps => "steps", Kind::Memory => "memory", Kind::Denied => "denied", Kind::Diverged => "diverged", Kind::InDoubt => "in_doubt", Kind::Journal => "journal", Kind::Killed => "killed", Kind::Handover => "handover" } }
    /// Running out of a resource says nothing about whether the program is right.
    pub fn is_limit(self) -> bool { matches!(self, Kind::Stack | Kind::Steps | Kind::Memory | Kind::Overflow) }
    /// Errors of the program itself end only the request that met them. The others mean that the run as a whole cannot go on.
    pub fn is_contained(self) -> bool { !matches!(self, Kind::Diverged | Kind::InDoubt | Kind::Journal | Kind::Killed | Kind::Handover) }
}
#[derive(Clone, Debug)]
pub struct Call { pub name: String, pub args: Vec<String>, pub span: Span }
/// The program stopped. The calls are listed innermost first, with the arguments they received.
#[derive(Clone, Debug)]
pub struct Trap { pub kind: Kind, pub msg: String, pub span: Span, pub calls: Vec<Call> }
impl Trap {
    pub fn render(&self, s: &Sources) -> String {
        let mut o = format!("stopped[{}]: {}\n  --> {}\n{}", self.kind.code(), self.msg, s.loc(self.span), s.snippet(self.span));
        for (i, c) in self.calls.iter().enumerate() { if i == 12 && self.calls.len() > 14 { o += &format!("  ... {} more calls\n", self.calls.len() - 12); break } o += &format!("  in {}({}) at {}\n", c.name, c.args.join(", "), s.loc(c.span)) }
        o
    }
    pub fn json(&self, s: &Sources) -> Json {
        let mut o = vec![("kind".to_string(), Json::Str(self.kind.code().into())), ("message".into(), Json::Str(self.msg.clone()))]; o.extend(s.loc_json(self.span));
        o.push(("calls".into(), Json::List(self.calls.iter().take(20).map(|c| { let mut v = vec![("function".to_string(), Json::Str(c.name.clone())), ("arguments".into(), Json::List(c.args.iter().map(|a| Json::Str(a.clone())).collect()))]; v.extend(s.loc_json(c.span)); Json::Obj(v) }).collect())));
        Json::Obj(o)
    }
}
/// Calls and loop rounds that one request may use. Counting steps instead of time makes a replay stop at the same place.
pub const REQUEST_STEPS: u64 = 50_000_000;
struct Frame { code: u32, ip: u32, base: u32, trunc: u32 }
pub struct Vm<'a> { pub c: &'a Compiled, pub sources: &'a Sources, pub host: &'a mut dyn Host, stack: Vec<Value>, frames: Vec<Frame>, consts: HashMap<u32, Value>, pub steps: u64, pub max_depth: usize }
type Fail = (Kind, String);

impl<'a> Vm<'a> {
    pub fn new(c: &'a Compiled, sources: &'a Sources, host: &'a mut dyn Host) -> Self { Vm { c, sources, host, stack: Vec::with_capacity(1024), frames: vec![], consts: HashMap::new(), steps: u64::MAX, max_depth: 1_000_000 } }
    pub fn call(&mut self, code: u32, args: Vec<Value>) -> Result<Value, Trap> {
        self.stack.clear(); self.frames.clear(); self.stack.extend(args); self.enter(code, 0);
        self.exec().map_err(|(k, m)| self.trap(k, m))
    }
    fn enter(&mut self, code: u32, trunc: usize) { let c = &self.c.codes[code as usize]; let base = self.stack.len() - c.arity; self.stack.resize(base + c.nslots.max(c.arity), Value::Unit); self.frames.push(Frame { code, ip: 0, base: base as u32, trunc: trunc as u32 }) }
    fn trap(&self, kind: Kind, msg: String) -> Trap {
        let mut calls = vec![]; let mut span = Span::default(); let mut set = false;
        for (i, f) in self.frames.iter().enumerate().rev() {
            let c = &self.c.codes[f.code as usize]; let at = c.spans[(f.ip as usize).saturating_sub(1).min(c.spans.len() - 1)];
            // Blame the innermost place in user code: file 0 is the prelude. A broken `requires` is the caller's fault.
            let skip = at.file == 0 || (i > 0 && matches!(kind, Kind::Contract(Check::Requires)) && i == self.frames.len() - 1);
            if !set && !skip { span = at; set = true }
            if calls.len() < 40 { calls.push(Call { name: c.name.clone(), args: (0..c.params).map(|k| brief(&self.stack[f.base as usize + k], self.c)).collect(), span: if i > 0 { let g = &self.frames[i - 1]; self.c.codes[g.code as usize].spans[(g.ip as usize).saturating_sub(1)] } else { at } }) }
        }
        Trap { kind, msg, span, calls }
    }
    fn exec(&mut self) -> Result<Value, Fail> {
        let floor = self.frames.len() - 1; let cc = self.c;
        let (mut code, mut ip, mut base) = { let f = self.frames.last().unwrap(); (&cc.codes[f.code as usize], f.ip as usize, f.base as usize) };
        macro_rules! pop { () => { self.stack.pop().unwrap() } }
        macro_rules! top { () => { self.stack.last_mut().unwrap() } }
        macro_rules! fail { ($k:expr, $($m:tt)*) => {{ self.frames.last_mut().unwrap().ip = ip as u32; return Err(($k, format!($($m)*))) }} }
        macro_rules! ints { ($f:ident, $s:expr) => {{ let b = pop!().int(); let t = top!(); let a = t.int(); match a.$f(b) { Some(v) => *t = Value::Int(v), None => fail!(Kind::Overflow, "{} {} {} does not fit in 64 bits", a, $s, b) } }} }
        macro_rules! floats { ($o:tt) => {{ let Value::Float(b) = pop!() else { unreachable!() }; let Value::Float(a) = top!() else { unreachable!() }; *a = *a $o b; }} }
        macro_rules! icmp { ($o:tt) => {{ let b = pop!().int(); let t = top!(); let a = t.int(); *t = Value::Bool(a $o b) }} }
        macro_rules! cmp { ($p:pat) => {{ let b = pop!(); let t = top!(); let r = matches!(order(t, &b), $p); *t = Value::Bool(r) }} }
        macro_rules! call { ($k:expr, $trunc:expr) => {{ if self.frames.len() >= self.max_depth { fail!(Kind::Stack, "more than {} nested calls", self.max_depth) } let t = $trunc; self.frames.last_mut().unwrap().ip = ip as u32; self.enter($k, t); if self.steps == 0 { return Err((Kind::Steps, "the step limit was reached".into())) } self.steps -= 1; let f = self.frames.last().unwrap(); code = &cc.codes[f.code as usize]; ip = 0; base = f.base as usize; }} }
        loop {
            let op = code.ops[ip]; ip += 1;
            match op {
                Op::Const(k) => self.stack.push(cc.consts[k as usize].clone()),
                Op::Load(s) => { let v = self.stack[base + s as usize].clone(); self.stack.push(v) }
                Op::Take(s) => { let v = std::mem::replace(&mut self.stack[base + s as usize], Value::Unit); self.stack.push(v) }
                Op::Store(s) => { let v = pop!(); self.stack[base + s as usize] = v }
                Op::Pop => { self.stack.pop(); }
                Op::Add => ints!(checked_add, "+"), Op::Sub => ints!(checked_sub, "-"), Op::Mul => ints!(checked_mul, "*"),
                Op::AddK(k) => { let t = top!(); let a = t.int(); match a.checked_add(k as i64) { Some(v) => *t = Value::Int(v), None => fail!(Kind::Overflow, "{} + {} does not fit in 64 bits", a, k) } }
                Op::Div | Op::Rem => { let b = pop!().int(); let t = top!(); let a = t.int(); if b == 0 { fail!(Kind::Divide, "{} is divided by zero", a) } match if op == Op::Div { a.checked_div(b) } else { a.checked_rem(b) } { Some(v) => *t = Value::Int(v), None => fail!(Kind::Overflow, "{} / {} does not fit in 64 bits", a, b) } }
                Op::Neg => { let t = top!(); let a = t.int(); match a.checked_neg() { Some(v) => *t = Value::Int(v), None => fail!(Kind::Overflow, "-({}) does not fit in 64 bits", a) } }
                Op::FAdd => floats!(+), Op::FSub => floats!(-), Op::FMul => floats!(*), Op::FDiv => floats!(/), Op::FRem => floats!(%),
                Op::FNeg => { let Value::Float(a) = top!() else { unreachable!() }; *a = -*a }
                Op::Not => { let Value::Bool(a) = top!() else { unreachable!() }; *a = !*a }
                Op::Eq => { let b = pop!(); let t = top!(); let r = *t == b; *t = Value::Bool(r) } Op::Ne => { let b = pop!(); let t = top!(); let r = *t != b; *t = Value::Bool(r) }
                Op::ILt => icmp!(<), Op::ILe => icmp!(<=), Op::IGt => icmp!(>), Op::IGe => icmp!(>=),
                Op::Lt => cmp!(Some(Ordering::Less)), Op::Le => cmp!(Some(Ordering::Less | Ordering::Equal)), Op::Gt => cmp!(Some(Ordering::Greater)), Op::Ge => cmp!(Some(Ordering::Greater | Ordering::Equal)),
                Op::Jump(t) => { if (t as usize) < ip { if self.steps == 0 { fail!(Kind::Steps, "the step limit was reached") } self.steps -= 1 } ip = t as usize }
                Op::JumpF(t) => if let Value::Bool(false) = pop!() { ip = t as usize }, Op::JumpT(t) => if let Value::Bool(true) = pop!() { ip = t as usize },
                Op::Call(k) => call!(k, self.stack.len() - cc.codes[k as usize].arity),
                Op::CallConst(k) => match self.consts.get(&k) { Some(v) => { let v = v.clone(); self.stack.push(v) } None => call!(k, self.stack.len()) },
                Op::CallV(n) => {
                    let at = self.stack.len() - n as usize - 1; let Value::Fn(f) = self.stack[at].clone() else { unreachable!() };
                    self.stack.extend(f.caps.iter().cloned()); call!(f.code, at)
                }
                Op::Ret => {
                    let v = pop!(); let f = self.frames.pop().unwrap(); self.stack.truncate(f.trunc as usize);
                    if code.arity == 0 && self.frames.len() > floor { let g = self.frames.last().unwrap(); if cc.codes[g.code as usize].ops[g.ip as usize - 1] == Op::CallConst(f.code) { self.consts.insert(f.code, v.clone()); } }
                    if self.frames.len() == floor { return Ok(v) }
                    self.stack.push(v); let g = self.frames.last().unwrap(); code = &cc.codes[g.code as usize]; ip = g.ip as usize; base = g.base as usize;
                }
                Op::Native(k, n) => { let at = self.stack.len() - n as usize; match cc.natives[k as usize](&mut self.stack[at..]) { Ok(v) => { self.stack.truncate(at); self.stack.push(v) } Err((k, m)) => fail!(k, "{}", m) } }
                Op::Effect(e, n) => { let at = self.stack.len() - n as usize; match self.host.perform(builtins::Effect::ALL[e as usize], &self.stack[at..]) { Ok(v) => { self.stack.truncate(at); self.stack.push(v) } Err((k, m)) => fail!(k, "{}", m) } }
                Op::Attempt => {
                    let Value::Fn(f) = pop!() else { unreachable!() }; if let Some(m) = self.host.known_failure() { self.stack.push(Value::data(ERR, vec![Value::text(m)])); continue } let (frames, height) = (self.frames.len(), self.stack.len()); self.frames.last_mut().unwrap().ip = ip as u32;
                    let all = self.steps; let some = all.min(REQUEST_STEPS); self.steps = some; self.stack.extend(f.caps.iter().cloned()); self.enter(f.code, height); let r = self.exec(); self.steps = all - (some - self.steps);
                    match r { Ok(v) => self.stack.push(Value::data(OK, vec![v])), Err((k, m)) if !k.is_contained() => return Err((k, m)),
                        Err((k, m)) => { let t = self.trap(k, m); self.frames.truncate(frames); self.stack.truncate(height); let brief = Trap { calls: t.calls.iter().map(|c| Call { args: if c.args.is_empty() { vec![] } else { vec!["…".into()] }, ..c.clone() }).collect(), ..t.clone() }; let text = brief.render(self.sources); if let Err((k, m)) = self.host.caught(&t, &text) { fail!(k, "{}", m) } self.stack.push(Value::data(ERR, vec![Value::text(t.msg)])) } }
                }
                Op::Begin => { let v = pop!(); match self.host.begin(v) { Ok(v) => self.stack.push(v), Err((k, m)) => fail!(k, "{}", m) } }
                Op::Keep => { let v = pop!(); match self.host.keep(&v) { Ok(()) => self.stack.push(Value::Unit), Err((k, m)) => fail!(k, "{}", m) } }
                Op::Closure(k, n) => { let at = self.stack.len() - n as usize; let caps = self.stack.split_off(at); self.stack.push(Value::Fn(Rc::new(Closure { code: k, caps }))) }
                Op::Data(c, n) => { let at = self.stack.len() - n as usize; let fields = self.stack.split_off(at); self.stack.push(Value::data(c, fields)) }
                Op::List(n) => { let at = self.stack.len() - n as usize; let v = self.stack.split_off(at); self.stack.push(Value::list(v)) }
                Op::Field(i) => { let Value::Data(d) = pop!() else { unreachable!() }; let v = d.fields[i as usize].clone(); self.stack.push(v) }
                Op::TagIs(c) => { let t = top!(); let r = t.ctor() == c; *t = Value::Bool(r) }
                Op::LenIs(n) => { let t = top!(); let Value::List(l) = t else { unreachable!() }; let r = l.len() == n as usize; *t = Value::Bool(r) } Op::LenGe(n) => { let t = top!(); let Value::List(l) = t else { unreachable!() }; let r = l.len() >= n as usize; *t = Value::Bool(r) }
                Op::Elem(n) => { let Value::List(l) = pop!() else { unreachable!() }; self.stack.push(l[n as usize].clone()) } Op::Rest(n) => { let Value::List(l) = pop!() else { unreachable!() }; self.stack.push(Value::list(l[n as usize..].to_vec())) }
                Op::Index => { let i = pop!().int(); let Value::List(l) = pop!() else { unreachable!() }; match usize::try_from(i).ok().and_then(|i| l.get(i)) { Some(v) => self.stack.push(v.clone()), None => fail!(Kind::Index, "index {} is outside a list of {} element(s)", i, l.len()) } }
                Op::Range => { let b = pop!().int(); let a = pop!().int(); if b.saturating_sub(a) > 100_000_000 { fail!(Kind::Memory, "the list {}..{} is too large", a, b) } self.stack.push(Value::list((a..b).map(Value::Int).collect())) }
                Op::Text(n) => { let at = self.stack.len() - n as usize; let mut s = String::new(); for v in &self.stack[at..] { show(v, cc, true, &mut s) } self.stack.truncate(at); self.stack.push(Value::text(s)) }
                Op::Spread => { let Value::Data(d) = top!().clone() else { unreachable!() }; self.stack.extend(d.fields.iter().cloned()) }
                Op::SetPath(s, p) => {
                    let v = pop!(); let path = &cc.paths[p as usize]; let n = path.iter().filter(|x| matches!(x, PathSeg::Index)).count(); let at = self.stack.len() - n; let mut few = [0i64; 4]; let many: Vec<i64>;
                    let idx: &[i64] = if n <= 4 { for (k, v) in self.stack[at..].iter().enumerate() { few[k] = v.int() } &few[..n] } else { many = self.stack[at..].iter().map(|v| v.int()).collect(); &many }; self.stack.truncate(at);
                    if let Err((i, n)) = set_path(&mut self.stack[base + s as usize], path, idx, v) { fail!(Kind::Index, "index {} is outside a list of {} element(s)", i, n) }
                }
                Op::ForList(s, t) => { let at = base + s as usize; let i = self.stack[at + 1].int(); let Value::List(l) = &self.stack[at] else { unreachable!() }; match l.get(i as usize) { Some(v) => { let v = v.clone(); self.stack[at + 1] = Value::Int(i + 1); self.stack.push(v) } None => ip = t as usize } }
                Op::ForRange(s, t) => { let at = base + s as usize; let i = self.stack[at].int(); if i < self.stack[at + 1].int() { self.stack[at] = Value::Int(i + 1); self.stack.push(Value::Int(i)) } else { ip = t as usize } }
                Op::JumpCmp(c, a, b, t) => { let (x, y) = (self.stack[base + a as usize].int(), self.stack[base + b as usize].int()); if !test(c, x, y) { ip = t as usize } }
                Op::JumpCmpK(c, a, k, t) => if !test(c, self.stack[base + a as usize].int(), k as i64) { ip = t as usize },
                Op::JumpTag(a, c, t) => if self.stack[base + a as usize].ctor() != c { ip = t as usize },
                Op::LoadAdd(a, k) => { let x = self.stack[base + a as usize].int(); match x.checked_add(k as i64) { Some(v) => self.stack.push(Value::Int(v)), None => fail!(Kind::Overflow, "{} + {} does not fit in 64 bits", x, k) } }
                Op::Inc(a, k) => { let v = &mut self.stack[base + a as usize]; let x = v.int(); match x.checked_add(k as i64) { Some(y) => *v = Value::Int(y), None => fail!(Kind::Overflow, "{} + {} does not fit in 64 bits", x, k) } }
                Op::LoadIndex(a, b) => { let i = self.stack[base + b as usize].int(); let Value::List(l) = &self.stack[base + a as usize] else { unreachable!() }; match usize::try_from(i).ok().and_then(|i| l.get(i)) { Some(v) => { let v = v.clone(); self.stack.push(v) } None => { let n = l.len(); fail!(Kind::Index, "index {} is outside a list of {} element(s)", i, n) } } }
                Op::LoadField(a, i) => { let Value::Data(d) = &self.stack[base + a as usize] else { unreachable!() }; let v = d.fields[i as usize].clone(); self.stack.push(v) }
                Op::Mark(s) => { let n = self.stack.len() as i64; self.stack[base + s as usize] = Value::Int(n) } Op::Unwind(s) => { let n = self.stack[base + s as usize].int(); self.stack.truncate(n as usize) }
                Op::Check(k) => if let Value::Bool(false) = pop!() {
                    let src = self.sources.text(code.spans[ip - 1]).to_string();
                    match k { Check::Requires => fail!(Kind::Contract(k), "the call breaks `requires {}` of `{}`", src, code.name), Check::Ensures => fail!(Kind::Contract(k), "`{}` breaks its own `ensures {}`", code.name, src), Check::Invariant => fail!(Kind::Contract(k), "the loop breaks `invariant {}`", src),
                        Check::Where => fail!(Kind::Contract(k), "the value {} breaks the `where` condition of its type", brief(top!(), cc)), Check::Assert => fail!(Kind::Contract(k), "`assert {}` does not hold", src), Check::Unreachable => fail!(Kind::Contract(k), "no arm of this match applies; this is a bug in Wasurena") }
                },
                Op::AssertCmp(b) => { let y = pop!(); let x = pop!(); let o = order(&x, &y); let ok = match b { Bin::Eq => x == y, Bin::Ne => x != y, Bin::Lt => o == Some(Ordering::Less), Bin::Le => matches!(o, Some(Ordering::Less | Ordering::Equal)), Bin::Gt => o == Some(Ordering::Greater), _ => matches!(o, Some(Ordering::Greater | Ordering::Equal)) };
                    if !ok { fail!(Kind::Contract(Check::Assert), "`assert {}` does not hold: left is {}, right is {}", self.sources.text(code.spans[ip - 1]), brief(&x, cc), brief(&y, cc)) } }
            }
        }
    }
}
/// The order that `<` uses. Unlike `==` and map keys, comparisons with NaN are false.
fn order(a: &Value, b: &Value) -> Option<Ordering> { match (a, b) { (Value::Float(a), Value::Float(b)) => a.partial_cmp(b), _ => Some(a.cmp(b)) } }
#[inline(always)]
fn test(c: Cmp, a: i64, b: i64) -> bool { match c { Cmp::Lt => a < b, Cmp::Le => a <= b, Cmp::Gt => a > b, Cmp::Ge => a >= b } }
fn set_path(cur: &mut Value, path: &[PathSeg], idx: &[i64], v: Value) -> Result<(), (i64, usize)> {
    let Some(g) = path.first() else { *cur = v; return Ok(()) };
    match (g, cur) {
        (PathSeg::Field(i), Value::Data(d)) => set_path(&mut Rc::make_mut(d).fields[*i as usize], &path[1..], idx, v),
        (PathSeg::Index, Value::List(l)) => { let n = l.len(); let i = idx[0]; if i < 0 || i as usize >= n { return Err((i, n)) } set_path(&mut Rc::make_mut(l)[i as usize], &path[1..], &idx[1..], v) }
        _ => unreachable!(),
    }
}
