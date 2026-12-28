//! The outside world, behind one interface. Everything a program does to the world is a `perform` call,
//! so recording, replaying, resuming, simulating and refusing are all just different hosts.
use crate::{builtins::Effect, json::{self, Json}, value::*, vm::{Kind, Trap}, state::Codec};
use std::collections::BTreeMap;
pub type Answer = Result<Value, (Kind, String)>;
pub trait Host {
    fn perform(&mut self, e: Effect, args: &[Value]) -> Answer;
    /// `serve.run` begins. The answer is the state to begin with.
    fn begin(&mut self, start: Value) -> Answer { Ok(start) }
    /// `serve.run` is between two requests, and this is its state.
    fn keep(&mut self, _state: &Value) -> Result<(), (Kind, String)> { Ok(()) }
    /// The message, if the journal says that the request at hand ended in an error. Then there is no need to run into it again.
    fn known_failure(&mut self) -> Option<String> { None }
    /// A request met an error of the program. The text leaves out the arguments, which can hold what a client sent in confidence. Its state was undone, and the service goes on.
    fn caught(&mut self, _t: &Trap, _text: &str) -> Result<(), (Kind, String)> { Ok(()) }
}

/// Answers nothing. Contracts and pure functions run here.
pub struct NoHost;
impl Host for NoHost { fn perform(&mut self, e: Effect, _: &[Value]) -> Answer { Err((Kind::Denied, format!("`{}` is not available here", e.name()))) } }

// ---- a simulated world
#[derive(Clone, Default)]
pub struct Sim {
    pub files: BTreeMap<String, String>, pub env: BTreeMap<String, String>, pub args: Vec<String>, pub stdin: Vec<String>, pub http: BTreeMap<String, String>, pub now: i64, pub seed: u64, pub printed: Vec<String>, pub requests: Vec<Value>, pub replies: Vec<Value>, /** a request was taken and not answered yet */ pub open: bool, /** paths that the program mentions, for invented requests */ pub routes: std::rc::Rc<Vec<String>>, pub invented_requests: usize, /** errors that ended only their request */ pub caught: Vec<Trap>,
    /// Which fallible request fails (0 is the first), and how many were made.
    pub fail_at: Option<usize>, pub fallible: usize, pub failed: Option<&'static str>,
    /// Invent files, variables, input and pages that do not exist. Used to compare two versions of a program.
    pub invent: bool, /** every request, with its answer */ pub log: Vec<(Effect, Vec<Value>, Value)>,
}
pub fn mix(mut z: u64) -> u64 { z = z.wrapping_add(0x9E3779B97F4A7C15); z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9); z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB); z ^ (z >> 31) }
impl Sim {
    pub fn from_world(v: &Value) -> Sim {
        let Value::Data(d) = v else { return Sim { seed: 1, ..Default::default() } };
        let m = |v: &Value| if let Value::Map(m) = v { m.iter().map(|(k, v)| (k.str().into(), v.str().into())).collect() } else { BTreeMap::new() }; let l = |v: &Value| if let Value::List(l) = v { l.iter().map(|s| s.str().to_string()).collect() } else { vec![] };
        Sim { files: m(&d.fields[0]), env: m(&d.fields[1]), args: l(&d.fields[2]), stdin: l(&d.fields[3]), http: m(&d.fields[4]), now: d.fields[5].int(), seed: d.fields[6].int() as u64, requests: if let Value::List(l) = &d.fields[7] { (**l).clone() } else { vec![] }, ..Default::default() }
    }
    fn invented(&self, what: &str) -> Option<String> {
        if !self.invent { return None } let mut h = self.seed; for b in what.bytes() { h = mix(h ^ b as u64) }
        const W: &[&str] = &["", "0", "1", "-5", "42", "alpha", "beta,7", "x=1", "3\n4\n5", "a,1\nb,2\n", "{\"id\":1}", "key: value", " spaced ", "日本"]; let i = h as usize % (W.len() + 2); W.get(i).map(|s| s.to_string())
    }
    fn invent_request(&self) -> Value {
        let mut h = mix(self.seed ^ 0x5e77e).wrapping_add(self.invented_requests as u64); let mut pick = |n: usize| { h = mix(h); (h % n as u64) as usize };
        let mut path = if self.routes.is_empty() { "/".to_string() } else { self.routes[pick(self.routes.len())].clone() }; if pick(3) == 0 { if !path.ends_with('/') { path.push('/') } path += ["1", "a", "x y", "-7"][pick(4)] }
        let method = ["GET", "GET", "POST", "PUT", "DELETE"][pick(5)]; let body = if method == "GET" { String::new() } else { let k = pick(1 << 20); self.invented(&format!("body{}", k)).unwrap_or_default() };
        let none = || Value::Map(Default::default()); Value::data(REQUEST, vec![Value::text(method), Value::text(path), none(), none(), Value::text(body)])
    }
    fn answer(&mut self, e: Effect, a: &[Value]) -> Value {
        let s = |i: usize| a[i].str().to_string(); let t = |s: &str| Value::text(s);
        let fallible = matches!(e, Effect::Read | Effect::List | Effect::Write | Effect::Append | Effect::Remove | Effect::Get | Effect::Post);
        if fallible { self.fallible += 1; if self.fail_at == Some(self.fallible - 1) { self.failed = Some(e.name()); return Value::result(Err("simulated failure".into())) } }
        match e {
            Effect::Print => { self.printed.push(s(0)); Value::Unit }
            Effect::ReadLine => { if self.stdin.is_empty() { let k = self.log.len(); return Value::some(self.invented(&format!("stdin{}", k)).map(|s| t(s.lines().next().unwrap_or("")))) } Value::some(Some(t(&self.stdin.remove(0)))) }
            Effect::Read => { let p = s(0); if let Some(f) = self.files.get(&p) { return Value::result(Ok(t(f))) } match self.invented(&p) { Some(x) => { self.files.insert(p, x.clone()); Value::result(Ok(t(&x))) } None => Value::result(Err(format!("{}: no such file", p))) } }
            Effect::Exists => { let d = s(0) + "/"; Value::Bool(self.files.keys().any(|k| *k == s(0) || k.starts_with(&d)) || self.invented(&s(0)).is_some()) }
            Effect::List => { let d = s(0); let d = d.trim_end_matches('/'); let pre = if d.is_empty() || d == "." { String::new() } else { format!("{}/", d) }; let mut v: Vec<String> = self.files.keys().filter_map(|k| k.strip_prefix(&pre)).map(|k| k.split('/').next().unwrap().to_string()).collect(); v.dedup(); if v.is_empty() && !pre.is_empty() { Value::result(Err(format!("{}: no such directory", d))) } else { Value::result(Ok(Value::list(v.iter().map(|x| t(x)).collect()))) } }
            Effect::Write => { self.files.insert(s(0), s(1)); Value::result(Ok(Value::Unit)) } Effect::Append => { let f = self.files.entry(s(0)).or_default(); f.push_str(a[1].str()); Value::result(Ok(Value::Unit)) }
            Effect::Remove => Value::result(self.files.remove(&s(0)).map(|_| Value::Unit).ok_or(format!("{}: no such file", s(0)))),
            Effect::Get | Effect::Post => { let u = s(0); match self.http.get(&u).cloned().or_else(|| self.invented(&u)) { Some(b) => Value::result(Ok(Value::data(RESPONSE, vec![Value::Int(200), t(&b)]))), None => Value::result(Ok(Value::data(RESPONSE, vec![Value::Int(404), t("")]))) } }
            Effect::Now => Value::Int(self.now), Effect::Sleep => { self.now = self.now.saturating_add(a[0].int()); Value::Unit }
            Effect::Random => { self.seed = self.seed.wrapping_add(1); Value::Int(pick(mix(self.seed), a[0].int(), a[1].int())) }
            Effect::Env => Value::some(self.env.get(a[0].str()).map(|x| t(x)).or_else(|| self.invented(a[0].str()).map(|x| t(&x)))), Effect::Args => Value::list(self.args.iter().map(|x| t(x)).collect()), Effect::Printed => Value::list(self.printed.iter().map(|x| t(x)).collect()),
            Effect::Next => { let r = if !self.requests.is_empty() { Some(self.requests.remove(0)) } else if self.invent && self.invented_requests < 3 { self.invented_requests += 1; Some(self.invent_request()) } else { None }; self.open = r.is_some(); Value::some(r) }
            Effect::Reply => { self.open = false; self.replies.push(a[0].clone()); Value::Unit } Effect::Replies => Value::list(self.replies.clone()),
        }
    }
}
pub fn pick(r: u64, lo: i64, hi: i64) -> i64 { let n = (hi as i128 - lo as i128 + 1) as u128; (lo as i128 + (r as u128 % n) as i128) as i64 }
/// The declared `requires` of effects, which every host enforces before anything happens.
pub fn precondition(e: Effect, a: &[Value]) -> Result<(), (Kind, String)> {
    let bad = match e { Effect::Random if a[0].int() > a[1].int() => format!("random.int needs low <= high, but got {} and {}", a[0].int(), a[1].int()), Effect::Sleep if a[0].int() < 0 => "clock.sleep needs ms >= 0".into(), Effect::Reply => match reply_problem(&a[0]) { Some(m) => m, None => return Ok(()) }, _ => return Ok(()) };
    Err((Kind::Contract(crate::vm::Check::Requires), bad))
}
/// Why a reply cannot be sent. A line break in a header would let its text pose as another reply.
pub fn reply_problem(v: &Value) -> Option<String> {
    let Value::Data(d) = v else { unreachable!() }; let st = d.fields[0].int(); if !(200..=599).contains(&st) { return Some(format!("serve.reply needs a status from 200 to 599, but got {}", st)) } let Value::Map(h) = &d.fields[1] else { unreachable!() };
    for (k, v) in h.iter() { let (k, v) = (k.str(), v.str()); if k.is_empty() || !k.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)) { return Some(format!("serve.reply: {:?} is not a header name", k)) } if v.chars().any(|c| c.is_control() && c != '\t') { return Some(format!("serve.reply: the header {} contains a line break or another control character", k)) } if ["content-length", "transfer-encoding", "connection"].contains(&k.to_ascii_lowercase().as_str()) { return Some(format!("serve.reply sets the header {} itself", k)) } } None
}
impl Host for Sim { fn perform(&mut self, e: Effect, a: &[Value]) -> Answer { precondition(e, a)?; if e == Effect::Reply && !self.open { return Err((Kind::Contract(crate::vm::Check::Requires), "serve.reply needs a request that has not been answered yet".into())) } let r = self.answer(e, a); self.log.push((e, a.to_vec(), r.clone())); Ok(r) }
    fn caught(&mut self, t: &Trap, _: &str) -> Result<(), (Kind, String)> { self.caught.push(t.clone()); Ok(()) } }

// ---- the journal
pub fn encode(v: &Value) -> Json {
    match v { Value::Unit => Json::Null, Value::Bool(b) => Json::Bool(*b), Value::Int(i) => Json::Int(*i), Value::Text(s) => Json::Str((**s).clone()), Value::List(l) => Json::List(l.iter().map(encode).collect()),
        Value::Enum(c) => Json::Obj(vec![(PRELUDE_CTORS[*c as usize].into(), Json::List(vec![]))]), Value::Data(d) => Json::Obj(vec![(PRELUDE_CTORS[d.ctor as usize].into(), Json::List(d.fields.iter().map(encode).collect()))]), Value::Map(m) => Json::Obj(vec![("map_of".into(), Json::List(m.iter().map(|(k, v)| Json::List(vec![encode(k), encode(v)])).collect()))]), v => unreachable!("not an effect value: {:?}", v) }
}
pub fn decode(j: &Json) -> Option<Value> {
    Some(match j { Json::Null => Value::Unit, Json::Bool(b) => Value::Bool(*b), Json::Int(i) => Value::Int(*i), Json::Num(_) => return None, Json::Str(s) => Value::text(s.clone()), Json::List(l) => Value::list(l.iter().map(decode).collect::<Option<_>>()?),
        Json::Obj(o) => { let (k, v) = o.first()?; if k == "map_of" { let Json::List(l) = v else { return None }; return Some(Value::Map(std::rc::Rc::new(l.iter().map(|p| match p { Json::List(p) if p.len() == 2 => Some((decode(&p[0])?, decode(&p[1])?)), _ => None }).collect::<Option<_>>()?))) } let c = PRELUDE_CTORS.iter().position(|n| n == k)? as u32; let Json::List(l) = v else { return None }; Value::data(c, l.iter().map(decode).collect::<Option<_>>()?) } })
}
#[derive(Clone, Debug)]
pub struct Entry { pub op: String, pub args: Json, pub result: Option<Value>, /** the host refused, and only this request ended */ pub refused: Option<String> }
/// Marks where a request ended in an error of the program.
const FAILED: &str = "serve.failed";
impl Entry { fn done(&self) -> bool { self.result.is_some() || self.refused.is_some() } }
#[derive(Clone, Debug, Default)]
pub struct Journal { /** the files of the version that wrote the entries, main first */ pub program: Option<Vec<(String, String)>>, /** the state that `serve.run` began with, if not its own */ pub state: Option<Json>, pub entries: Vec<Entry>, /** "ok", or the message of the trap that ended the run */ pub end: Option<String>, /** bytes up to the last complete line */ pub valid: usize }
impl Journal {
    pub fn header() -> String { "{\"wasurena_journal\":1}\n".into() }
    /// The beginning of the journal of a service: the program that writes it, and the state it took over.
    pub fn chapter(program: Option<&[(String, String)]>, state: Option<&Json>) -> String { let f = |f: &(String, String)| Json::List(vec![Json::Str(f.0.clone()), Json::Str(f.1.clone())]); Self::header() + &Json::Obj(vec![("program".into(), program.map_or(Json::Null, |p| Json::List(p.iter().map(f).collect()))), ("state".into(), state.map_or(Json::Null, |s| Json::List(vec![s.clone()])))]).to_string() + "\n" }
    /// Whether a request ever reached the program. If not, the state is still the one the journal begins with.
    pub fn served(&self) -> bool { self.entries.iter().any(|e| e.op == "serve.next" && e.result.is_some()) }
    pub fn parse(s: &str) -> Result<Journal, String> {
        let mut j = Journal::default(); let mut n = 0;
        // A line without its newline was cut off by a crash. It counts as never written.
        for line in s.split_inclusive('\n') { if !line.ends_with('\n') { break } n += 1; j.valid += line.len();
            let v = json::parse(line).map_err(|e| format!("line {} is damaged: {}", n, e))?;
            if n == 1 { if v.get("wasurena_journal").and_then(Json::int) != Some(1) { return Err("this is not a Wasurena journal (version 1)".into()) } continue }
            if let Some(op) = v.get("do").and_then(Json::str) { if j.entries.last().is_some_and(|e: &Entry| !e.done()) { return Err(format!("line {}: the request before it has no result", n)) } j.end = None; j.entries.push(Entry { op: op.into(), args: v.get("with").cloned().unwrap_or(Json::Null), result: None, refused: None }) }
            else if let (2, Some(f)) = (n, v.get("program")) {
                let file = |f: &Json| if let Json::List(f) = f { Some((f.first()?.str()?.to_string(), f.get(1)?.str()?.to_string())) } else { None };
                j.program = match f { Json::Null => None, Json::List(l) => Some(l.iter().map(file).collect::<Option<Vec<_>>>().filter(|l| !l.is_empty()).ok_or("line 2: malformed program")?), _ => return Err("line 2: malformed program".into()) };
                j.state = match v.get("state") { Some(Json::List(l)) if l.len() == 1 => Some(l[0].clone()), _ => None }
            }
            else if let Some(m) = v.get("failed").and_then(Json::str) { if let Some(e) = j.entries.last_mut().filter(|e| !e.done()) { e.refused = Some(m.into()) } j.entries.push(Entry { op: FAILED.into(), args: Json::Str(m.into()), result: None, refused: Some(m.into()) }) }
            else if let Some(r) = v.get("got") { let e = j.entries.last_mut().filter(|e| !e.done()).ok_or(format!("line {}: a result without a request", n))?; e.result = Some(decode(r).ok_or(format!("line {}: unknown value", n))?) }
            else if let Some(e) = v.get("end").and_then(Json::str) { j.end = Some(e.into()) } else { return Err(format!("line {} is not a journal entry", n)) }
        }
        if n == 0 { return Err("the journal is empty".into()) } Ok(j)
    }
}
/// Where journal lines go. The flag asks for the line to be on disk before the call returns.
pub type Sink<'a> = Box<dyn FnMut(&str, bool) -> Result<(), String> + 'a>;
/// What to do with an effect that a crash cut off, when repeating it could do harm.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum InDoubt { #[default] Ask, /** it did not happen: do it again */ Retry, /** it did happen: go on */ Done, /** it did happen, and this is the body of the answer that got lost */ Answer(String) }
/// Answers from the journal first, then (if there is a live host) from the world, writing down each request before it is made.
#[derive(Default)]
pub struct Recorder<'a> { pub past: Vec<Entry>, pub pos: usize, pub live: Option<&'a mut dyn Host>, pub sink: Option<Sink<'a>>, pub in_doubt: InDoubt,
    /// For services: how to write the state, the state to begin with, and the files of the program.
    pub codec: Option<Codec<'a>>, pub saved: Option<Json>, pub program: Vec<(String, String)>,
    /// Replaces the whole journal in one step. With it, the journal of a service is cut down when it has grown by `limit` bytes.
    pub replace: Option<Box<dyn FnMut(&str) -> Result<(), String> + 'a>>, pub limit: usize,
    /// Stop with `Handover` when the journal is used up and the service asks for a new request.
    pub hand_over: bool, /** the state between requests */ pub state: Option<Value>,
    /// Written when `serve.run` began: what the program had asked before. A shorter journal still needs it.
    pub before: String, pub began: bool, /** bytes of journal since then */ pub grown: usize }
impl Recorder<'_> { fn write(&mut self, j: Json, sync: bool) -> Result<(), (Kind, String)> { let l = j.to_string() + "\n"; if !self.began && self.codec.is_some() { self.before += &l } self.grown += l.len(); if let Some(s) = &mut self.sink { s(&l, sync).map_err(|e| (Kind::Journal, format!("cannot write the journal, so the program stops here: {}", e)))? } Ok(()) }
    pub fn end(&mut self, m: &str) { let _ = self.write(Json::Obj(vec![("end".into(), Json::Str(m.into()))]), true); } }
impl Host for Recorder<'_> {
    fn begin(&mut self, start: Value) -> Answer {
        let v = match (&self.saved, &self.codec) { (Some(j), Some(c)) => c.decode(j, Some(&start)).map_err(|m| (Kind::Journal, format!("this version cannot take over the saved state: {}", m)))?.unwrap(), _ => start }; self.began = true; self.grown = self.past[self.pos..].len() * 64; Ok(v)
    }
    fn keep(&mut self, v: &Value) -> Result<(), (Kind, String)> {
        self.state = Some(v.clone()); if self.pos < self.past.len() || self.grown < self.limit { return Ok(()) }
        if let (Some(c), Some(r)) = (&self.codec, &mut self.replace) {
            // A journal that cannot be shortened is long, not wrong. Try again later.
            let short = c.encode(v).map(|j| Journal::chapter(Some(&self.program), Some(&j)) + &self.before); let n = short.as_ref().map_or(0, |s| s.len()); if let Err(e) = short.and_then(|s| r(&s)) { eprintln!("wasurena: the journal was not shortened: {}", e) } self.limit = self.limit.max(4 * n); self.grown = 0
        } Ok(())
    }
    fn caught(&mut self, t: &Trap, text: &str) -> Result<(), (Kind, String)> {
        if self.past.get(self.pos).is_some_and(|e| e.op == FAILED) { self.pos += 1 } else if self.live.is_some() { self.write(Json::Obj(vec![("failed".into(), Json::Str(t.msg.clone()))]), false)?; }
        match &mut self.live { Some(l) => l.caught(t, text), None => { eprint!("a request met an error\n{}", text); Ok(()) } }
    }
    fn known_failure(&mut self) -> Option<String> {
        // A replay without a live host is there to show the error.
        if self.live.is_none() && !self.hand_over { return None } let n = self.past[self.pos.min(self.past.len())..].iter().position(|e| ["serve.next", "serve.reply", FAILED].contains(&e.op.as_str()))? + self.pos; let e = &self.past[n]; if e.op != FAILED { return None } self.pos = n + 1; e.refused.clone()
    }
    fn perform(&mut self, e: Effect, a: &[Value]) -> Answer {
        precondition(e, a)?; let args = Json::List(a.iter().map(encode).collect()); let mut told = false;
        // The journal says that a reply was being sent. The client may have it, so the request counts.
        if self.hand_over && self.live.is_none() && e == Effect::Reply && self.past.get(self.pos).is_some_and(|p| p.op == e.name() && p.args == args && !p.done()) { self.pos += 1; return Ok(Value::Unit) }
        // An unanswered `serve.next` was only waiting, so it counts as not asked.
        if self.hand_over && self.began && self.past.get(self.pos).is_none_or(|p| !p.done()) && (e == Effect::Next || self.live.is_none()) { return Err((Kind::Handover, "the old version is done".into())) }
        if let Some(p) = self.past.get(self.pos) {
            if p.op != e.name() || p.args != args { return Err((Kind::Diverged, format!("step {} of the journal is {}{}, but the program now asks for {}{}", self.pos + 1, p.op, cut(&p.args), e.name(), cut(&args)))) }
            self.pos += 1; if !self.began && self.codec.is_some() { self.before += &(Json::Obj(vec![("do".into(), Json::Str(p.op.clone())), ("with".into(), p.args.clone())]).to_string() + "\n"); if let Some(r) = &p.result { self.before += &(Json::Obj(vec![("got".into(), encode(r))]).to_string() + "\n") } }
            if let Some(m) = &p.refused { return Err((Kind::Denied, m.clone())) } if let Some(r) = &p.result { return Ok(r.clone()) }
            if self.live.is_none() { return Err((Kind::Killed, format!("the recorded run was cut off during {}{}", e.name(), cut(&args)))) }
            if e.unsafe_to_repeat() { let net = e == Effect::Post; match std::mem::take(&mut self.in_doubt) {
                InDoubt::Ask => return Err((Kind::InDoubt, format!("the last run was cut off during {}{}, so it may or may not have happened. Check, then run again with `--in-doubt {} if it happened or `--in-doubt retry` if it did not", e.name(), cut(&args), if net { "answer=TEXT` (TEXT is the body that the lost response had)" } else { "done`" }))),
                InDoubt::Done if matches!(e, Effect::Append | Effect::Remove) => { let r = Value::result(Ok(Value::Unit)); self.write(Json::Obj(vec![("got".into(), encode(&r))]), true)?; return Ok(r) }
                InDoubt::Answer(t) if net => { let r = Value::result(Ok(Value::data(RESPONSE, vec![Value::Int(200), Value::text(t)]))); self.write(Json::Obj(vec![("got".into(), encode(&r))]), true)?; return Ok(r) }
                InDoubt::Done | InDoubt::Answer(_) => return Err((Kind::InDoubt, format!("{} needs `--in-doubt {}`, because the program goes on with what it got", e.name(), if net { "answer=TEXT" } else { "done" }))), InDoubt::Retry => {} } }
            told = true;
        }
        if self.live.is_none() { return Err((Kind::Diverged, format!("the journal ends here, but the program now asks for {}{}", e.name(), cut(&args)))) }
        // Reaching the disk before a change to the world makes sure that a crash can never hide the change.
        // A reply tells somebody that the work is done, so everything before it must be on disk first.
        let changes = e.unsafe_to_repeat() || e == Effect::Write; if !told { self.write(Json::Obj(vec![("do".into(), Json::Str(e.name().into())), ("with".into(), args)]), changes || e == Effect::Reply)? }
        let r = self.live.as_mut().unwrap().perform(e, a)?; self.write(Json::Obj(vec![("got".into(), encode(&r))]), changes)?; Ok(r)
    }
}
fn cut(j: &Json) -> String { let s = j.to_string(); let s = s.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(&s); if s.chars().count() > 160 { format!("({}…)", s.chars().take(160).collect::<String>()) } else { format!("({})", s) } }
