//! The browser entry point: JSON in, JSON out. The world is simulated; nothing leaves the page.
use crate::{api::{self, obj, s}, builtins::Effect, host::*, json::{self, Json}, types::MAIN, value::*, vm::*};
#[no_mangle] pub extern "C" fn wsr_alloc(n: usize) -> *mut u8 { Box::into_raw(vec![0u8; n].into_boxed_slice()) as *mut u8 }
/// Takes a request made with `wsr_alloc` and returns a length-prefixed reply, to be freed with `wsr_free`.
/// # Safety
/// `p` must come from `wsr_alloc(n)` and is consumed.
#[no_mangle] pub unsafe extern "C" fn wsr_call(p: *mut u8, n: usize) -> *mut u8 { let b = Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, n)); let r = answer(&String::from_utf8_lossy(&b)).to_string(); let mut o = (r.len() as u32).to_le_bytes().to_vec(); o.extend_from_slice(r.as_bytes()); Box::into_raw(o.into_boxed_slice()) as *mut u8 }
/// # Safety
/// `p` must be a reply of `wsr_call`, with `n` its length prefix.
#[no_mangle] pub unsafe extern "C" fn wsr_free(p: *mut u8, n: usize) { drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, n + 4))) }
/// Stops the run at a chosen request, as a power cut would.
struct Mortal<'a> { sim: &'a mut Sim, left: Option<usize>, after: bool }
impl Host for Mortal<'_> { fn perform(&mut self, e: Effect, a: &[Value]) -> Answer { if let Some(n) = &mut self.left { if *n == 0 { if self.after { self.sim.perform(e, a)?; } return Err((Kind::Killed, "the power went out".into())) } *n -= 1 } self.sim.perform(e, a) } }
pub fn answer(q: &str) -> Json {
    let q = match json::parse(q) { Ok(q) => q, Err(e) => return obj(vec![("ok", Json::Bool(false)), ("text", s(e))]) }; let g = |k: &str| q.get(k).and_then(Json::str).unwrap_or("").to_string(); let src = g("src"); let none = |_: &str| None; let rep = |r: api::Report| obj(vec![("ok", Json::Bool(r.ok)), ("text", s(r.text)), ("data", r.json)]);
    match g("cmd").as_str() {
        "check" => rep(api::check("main.wsr", &src, &none)), "test" => rep(api::test("main.wsr", &src, &none, 200, 1)), "context" => rep(api::context("main.wsr", &src, &none, &g("function"))),
        "diff" => rep(api::diff(("old.wsr", &g("old"), &none), ("new.wsr", &src, &none), 200, 1)), "fix" => { let (t, n) = api::fix("main.wsr", &src, &none); obj(vec![("ok", Json::Bool(true)), ("src", s(t)), ("count", Json::Int(n as i64))]) }
        "format" => match api::format("main.wsr", &src) { Ok(t) => obj(vec![("ok", Json::Bool(true)), ("src", s(t))]), Err(r) => rep(r) }, "run" => run(&q, &src), _ => obj(vec![("ok", Json::Bool(false)), ("text", s("unknown command"))]),
    }
}
fn g_doubt(q: &Json) -> &str { q.get("doubt").and_then(Json::str).unwrap_or("") }
fn run(q: &Json, src: &str) -> Json {
    let (p, c) = match api::build("main.wsr", src, &|_| None) { Ok(x) => x, Err(r) => return obj(vec![("ok", Json::Bool(false)), ("text", s(r.text)), ("status", s("errors"))]) }; let p = p.prog;
    let Some(m) = p.find_fn("main").filter(|m| p.funcs[*m].module == MAIN) else { return obj(vec![("ok", Json::Bool(false)), ("status", s("errors")), ("text", s("there is no `main`"))]) };
    let mut sim = Sim { seed: 1, now: 1_767_225_600_000, ..Default::default() }; if let Some(Json::Obj(f)) = q.get("files") { for (k, v) in f { sim.files.insert(k.clone(), v.str().unwrap_or("").into()); } } let mut text = q.get("journal").and_then(Json::str).unwrap_or("").to_string(); if text.is_empty() { text = Journal::header() }
    let j = match Journal::parse(&text) { Ok(j) => j, Err(e) => return obj(vec![("ok", Json::Bool(false)), ("status", s("errors")), ("text", s(e))]) }; text.truncate(j.valid); let past = j.entries.len(); let flag = |k: &str| q.get(k) == Some(&Json::Bool(true));
    let r = { let mut live = Mortal { sim: &mut sim, left: q.get("kill_at").and_then(Json::int).map(|n| n.max(0) as usize), after: flag("kill_after") }; let mut h = Recorder { past: j.entries, pos: 0, live: Some(&mut live), sink: Some(Box::new(|l, _| { text.push_str(l); Ok(()) })), in_doubt: match g_doubt(q) { "retry" => InDoubt::Retry, "done" => InDoubt::Done, _ => InDoubt::Ask }, ..Default::default() };
        let r = { let mut vm = Vm::new(&c, &p.sources, &mut h); vm.steps = 20_000_000; vm.max_depth = 10_000; vm.call(m as u32, vec![]) }; if !matches!(&r, Err(t) if t.kind == Kind::Killed) { h.end(match &r { Ok(_) => "ok", Err(t) => &t.msg }) } r };
    let (ok, status, msg) = match &r { Ok(Value::Data(d)) if d.ctor == ERR => (false, "error", format!("error: {}", d.fields[0].str())), Ok(_) => (true, "done", String::new()), Err(t) => (false, t.kind.code(), t.render(&p.sources)) };
    obj(vec![("ok", Json::Bool(ok)), ("status", s(status)), ("text", s(msg)), ("replayed", Json::Int(past as i64)), ("journal", s(text)), ("printed", Json::List(sim.printed.iter().map(s).collect())), ("files", Json::Obj(sim.files.iter().map(|(k, v)| (k.clone(), s(v.clone()))).collect()))])
}
