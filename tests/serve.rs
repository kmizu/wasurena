//! The HTTP server, driven over real sockets by the real command.
use std::{fs, io::{BufRead, BufReader, Read, Write}, net::TcpStream, path::PathBuf, process::*, time::*};
struct Srv { child: Child, addr: String }
impl Drop for Srv { fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); } }
fn dir(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("wsr-serve-{}-{}", std::process::id(), n)); let _ = fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap(); d }
fn start(prog: &str, extra: &[&str]) -> Srv {
    let mut child = Command::new(env!("CARGO_BIN_EXE_wasurena")).args(["run", prog, "--allow", "serve=0"]).args(extra).stderr(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
    let mut e = BufReader::new(child.stderr.take().unwrap()); let mut addr = String::new(); let mut all = String::new();
    while addr.is_empty() { let mut l = String::new(); assert!(e.read_line(&mut l).unwrap() > 0, "{}", all); all += &l; if let Some((_, a)) = l.trim().split_once("http://") { addr = a.into() } }
    std::thread::spawn(move || { let mut s = String::new(); let _ = e.read_to_string(&mut s); }); Srv { child, addr }
}
fn raw(addr: &str, req: &str) -> String { let mut c = TcpStream::connect(addr).unwrap(); c.set_read_timeout(Some(Duration::from_secs(10))).unwrap(); let _ = c.write_all(req.as_bytes()); let mut o = vec![]; let _ = c.read_to_end(&mut o); String::from_utf8_lossy(&o).into_owned() }
/// (status, body), or None if the connection broke.
fn ask(addr: &str, m: &str, p: &str, b: &str) -> Option<(u16, String)> {
    let mut c = TcpStream::connect(addr).ok()?; c.set_read_timeout(Some(Duration::from_secs(10))).ok()?; c.write_all(format!("{} {} HTTP/1.1\r\nhost: x\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{}", m, p, b.len(), b).as_bytes()).ok()?;
    let mut o = String::new(); c.read_to_string(&mut o).ok()?; let (h, b) = o.split_once("\r\n\r\n")?; let len: usize = h.lines().find_map(|l| l.strip_prefix("content-length: "))?.parse().ok()?; if b.len() != len { return None } Some((h.split(' ').nth(1)?.parse().ok()?, b.into()))
}

#[test]
fn answered_requests_survive_kill_9() {
    let d = dir("kill"); let j = d.join("j"); let j = j.to_str().unwrap(); let mut acknowledged: Vec<(String, String)> = vec![]; let mut sent = 0;
    for round in 0..6 {
        let s = start("examples/guestbook.wsr", &["--journal", j]); let addr = s.addr.clone(); let end = Instant::now() + Duration::from_millis(150 + 40 * round);
        let ws: Vec<_> = (0..8).map(|w| { let a = addr.clone(); std::thread::spawn(move || { let mut got = vec![]; let mut n = 0; while Instant::now() < end + Duration::from_millis(100) { let t = format!("r{}w{}n{}", round, w, n); n += 1; match ask(&a, "POST", "/entries", &t) { Some((201, id)) => got.push((id, t)), Some(x) => panic!("{:?}", x), None => break } } (n, got) }) }).collect();
        std::thread::sleep(end - Instant::now()); drop(s); for w in ws { let (n, g) = w.join().unwrap(); sent += n; acknowledged.extend(g) }
    }
    let s = start("examples/guestbook.wsr", &["--journal", j]); let (_, all) = ask(&s.addr, "GET", "/entries", "").unwrap(); let n = all.matches("\"id\":").count();
    assert!(acknowledged.len() > 50, "only {} requests", acknowledged.len()); for (id, t) in &acknowledged { assert!(all.contains(&format!("{{\"id\":{},\"text\":\"{}\"}}", id, t)), "lost {} {}", id, t); assert_eq!(all.matches(&format!("\"{}\"", t)).count(), 1, "{}", t) }
    assert!(n >= acknowledged.len() && n <= sent, "{} {} {}", acknowledged.len(), n, sent); eprintln!("{} acknowledged, {} kept, {} sent", acknowledged.len(), n, sent);
}
#[test]
fn a_silent_client_delays_nobody() {
    let s = start("examples/guestbook.wsr", &[]); let mut idle = vec![]; for _ in 0..50 { let mut c = TcpStream::connect(&s.addr).unwrap(); c.write_all(b"POST /entries HTTP/1.1\r\nhost: x\r\ncontent-length: 100\r\n\r\nabc").unwrap(); idle.push(c) }
    let t = Instant::now(); for _ in 0..20 { assert_eq!(ask(&s.addr, "GET", "/entries", "").unwrap(), (200, "[]".into())) } assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
}
#[test]
fn requests_that_break_the_rules_are_refused() {
    let s = start("examples/guestbook.wsr", &[]);
    for (r, st) in [("GET /entries HTTP/1.1\r\n\r\n", 400), ("GET / HTTP/2.0\r\nhost: x\r\n\r\n", 505), ("GET  / HTTP/1.1\r\nhost: x\r\n\r\n", 400), ("GET http://x/ HTTP/1.1\r\nhost: x\r\n\r\n", 400), ("GET /%zz HTTP/1.1\r\nhost: x\r\n\r\n", 400), ("GET /%ff HTTP/1.1\r\nhost: x\r\n\r\n", 400), ("GET / HTTP/1.1\r\nhost : x\r\n\r\n", 400), ("GET / HTTP/1.1\r\nhost: x\r\n folded: y\r\n\r\n", 400), ("GET / HTTP/1.1\r\nhost: x\nb: c\r\n\r\n", 400),
        ("POST / HTTP/1.1\r\nhost: x\r\ncontent-length: 1\r\ncontent-length: 2\r\n\r\nab", 400), ("POST / HTTP/1.1\r\nhost: x\r\ncontent-length: +1\r\n\r\na", 400), ("POST / HTTP/1.1\r\nhost: x\r\ncontent-length: 3\r\ntransfer-encoding: chunked\r\n\r\n0\r\n\r\n", 411), ("POST / HTTP/1.1\r\nhost: x\r\ncontent-length: 99999999\r\n\r\n", 413)] { let o = raw(&s.addr, r); assert!(o.starts_with(&format!("HTTP/1.1 {} ", st)), "{:?} gave {:?}", r, o) }
    assert!(raw(&s.addr, &format!("GET / HTTP/1.1\r\nhost: x\r\na: {}\r\n\r\n", "b".repeat(20000))).starts_with("HTTP/1.1 431 "));
    // Two requests in one packet, then HEAD without a body.
    let o = raw(&s.addr, "POST /entries HTTP/1.1\r\nhost: x\r\ncontent-length: 5\r\n\r\nhelloGET /entries?a=b HTTP/1.1\r\nhost: x\r\n\r\nHEAD /entries HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n");
    assert_eq!(o.matches("HTTP/1.1 ").count(), 3, "{}", o); assert!(o.contains("[{\"id\":1,\"text\":\"hello\"}]HTTP/1.1 404") && o.ends_with("\r\n\r\n"), "{}", o);
}
#[test]
fn requests_and_replies_carry_everything() {
    let d = dir("echo"); let f = d.join("p.wsr"); fs::write(&f, "fn main() uses serve {\n  while true {\n    match serve.next() {\n      Some(r) => {\n        if r.path == \"/quit\" {\n          serve.reply(serve.text(200, \"bye\"))\n          return\n        }\n        if r.path != \"/silent\" { serve.reply(Reply { status: 200, headers: map_of([(\"x-got\", r.query.get_or(\"v\", \"\"))]), body: \"{r.path}|{r.headers.get_or(\"a\", \"\")}|{r.body}\" }) }\n      }\n      None => break\n    }\n  }\n}\n").unwrap();
    let mut s = start(f.to_str().unwrap(), &[]); let o = raw(&s.addr, "POST /a%20b+c?v=1+2%26&v=9 HTTP/1.1\r\nHost: x\r\nA: 1\r\na: 2\r\ncontent-length: 3\r\nconnection: close\r\n\r\n\u{65e5}"); assert!(o.contains("x-got: 1 2&\r\n") && o.ends_with("/a b+c|1, 2|日"), "{}", o);
    // Without a reply the client is told so, as soon as the program asks for the next request.
    assert_eq!(ask(&s.addr, "GET", "/silent", "").unwrap().0, 500); assert_eq!(ask(&s.addr, "GET", "/quit", "").unwrap(), (200, "bye".into())); assert!(s.child.wait().unwrap().success());
    // A header cannot carry a second reply.
    let mut s = start(f.to_str().unwrap(), &[]); let o = raw(&s.addr, "GET /?v=a%0d%0aset-cookie:x HTTP/1.1\r\nhost: x\r\n\r\n"); assert!(!o.contains("set-cookie"), "{}", o); assert_eq!(s.child.wait().unwrap().code(), Some(1));
}
fn wsr(a: &[&str]) -> (i32, String, String) { let o = Command::new(env!("CARGO_BIN_EXE_wasurena")).args(a).output().unwrap(); (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into()) }
/// A service that counts. `field` and `reply` make versions differ.
fn counter(d: &std::path::Path, name: &str, reply: &str) -> String {
    let f = d.join(name); fs::write(&f, format!("type S = {{ n: Int, seen: Map<Text, Int> }}\n\nfn handle(s: S, r: Request) -> (S, Reply) uses fs.write, clock {{\n  let t = S {{ n: s.n + 1, seen: s.seen.insert(r.body, s.n + 1) }}\n  match r.path {{\n    \"/slow\" => {{\n      let _ = fs.append(\"{0}/log\", \"a\\n\")\n      clock.sleep(400)\n      let _ = fs.append(\"{0}/log\", \"b\\n\")\n    }}\n    \"/log-then-stop\" => {{\n      let _ = fs.append(\"{0}/log\", \"x\\n\")\n      let _ = 1 / (t.n - t.n)\n    }}\n    \"/denied\" => {{\n      let _ = fs.write(\"/etc/wsr-no\", \"\")\n    }}\n    \"/loop\" => {{\n      while true {{ let _ = 1 }}\n    }}\n    _ => {{}}\n  }}\n  (t, serve.text(200, {1}))\n}}\n\nfn main() uses serve, fs.write, clock {{\n  let _ = serve.run(S {{ n: 0, seen: map_of([]) }}, handle)\n}}\n", d.display(), reply)).unwrap(); f.to_str().unwrap().into()
}
#[test]
fn an_error_ends_only_its_request() {
    let d = dir("contain"); let p = counter(&d, "a.wsr", "\"{t.n}\""); let j = d.join("j"); let j = j.to_str().unwrap(); let allow = format!("fs.write={}", d.display()); let args = ["--allow", &allow, "--journal", j];
    { let s = start(&p, &args); let n = |b: &str| ask(&s.addr, "POST", "/", b).unwrap(); assert_eq!(n("a"), (200, "1".into())); for x in ["/log-then-stop", "/denied", "/loop"] { assert_eq!(ask(&s.addr, "GET", x, "secret"), Some((500, "internal error".into())), "{}", x) } assert_eq!(n("b"), (200, "2".into())); }
    // The errors are known now: no loop runs again, no line is written again.
    let t = Instant::now(); let s = start(&p, &args); assert_eq!(ask(&s.addr, "POST", "/", "c"), Some((200, "3".into()))); assert!(t.elapsed() < Duration::from_millis(1500), "{:?}", t.elapsed()); drop(s); assert_eq!(fs::read_to_string(d.join("log")).unwrap(), "x\n");
    let (c, o, _) = wsr(&["state", j]); assert_eq!((c, o.trim()), (0, "{\"n\":3,\"seen\":[[\"a\",1],[\"b\",2],[\"c\",3]]}"));
    // A replay shows them.
    let (_, _, e) = wsr(&["replay", &p, j]); assert!(e.contains("stopped[divide]") && e.contains("stopped[denied]") && e.contains("stopped[steps]") && !e.contains("secret"), "{}", e);
}
#[test]
fn a_new_version_takes_over_under_load_and_kill_9() {
    let d = dir("versions"); let j = d.join("j"); let j = j.to_str().unwrap(); let allow = format!("fs.write={}", d.display()); let mut sent = 0; let mut got: Vec<(String, String)> = vec![];
    for round in 0..8 {
        // Every version answers differently, so none could replay what another one did. The low limit shortens the journal all the time.
        let p = counter(&d, "a.wsr", &format!("\"v{} {{t.n}}\"", round / 2)); let s = start(&p, &["--allow", &allow, "--journal", j, "--journal-limit", if round % 3 == 0 { "20000" } else { "16777216" }]); let addr = s.addr.clone(); let end = Instant::now() + Duration::from_millis(250);
        let ws: Vec<_> = (0..8).map(|w| { let a = addr.clone(); std::thread::spawn(move || { let mut got = vec![]; let mut n = 0; while Instant::now() < end + Duration::from_millis(100) { let t = format!("r{}w{}n{}", round, w, n); n += 1; match ask(&a, "POST", "/", &t) { Some((200, r)) => { let (v, k) = r.split_once(' ').unwrap(); assert_eq!(v, format!("v{}", round / 2)); got.push((t, k.to_string())) } Some(x) => panic!("{:?}", x), None => break } } (n, got) }) }).collect();
        std::thread::sleep(end - Instant::now()); drop(s); for w in ws { let (n, g) = w.join().unwrap(); sent += n; got.extend(g) }
    }
    let (c, o, e) = wsr(&["state", j]); assert_eq!(c, 0, "{}", e); assert!(got.len() > 100); for (t, k) in &got { assert!(o.contains(&format!("[\"{}\",{}]", t, k)), "lost {} {}", t, k) } let kept = o.matches("[\"r").count(); assert!(kept >= got.len() && kept <= sent); assert!(o.starts_with(&format!("{{\"n\":{},", kept)));
    eprintln!("{} acknowledged, {} kept, {} sent, over 4 versions", got.len(), kept, sent);
}
#[test]
fn the_old_version_finishes_what_it_began() {
    let d = dir("finish"); let j = d.join("j"); let j = j.to_str().unwrap(); let allow = format!("fs.write={}", d.display()); let args = ["--allow", &allow, "--journal", j]; let s = start(&counter(&d, "a.wsr", "\"{t.n}\""), &args); let a = s.addr.clone(); let w = std::thread::spawn(move || ask(&a, "GET", "/slow", "q")); std::thread::sleep(Duration::from_millis(200)); drop(s); assert_eq!(w.join().unwrap(), None); assert_eq!(fs::read_to_string(d.join("log")).unwrap(), "a\n");
    let (_, o, e) = wsr(&["state", j]); assert!(o.starts_with("{\"n\":0") && e.contains("cut off"), "{} {}", o, e);
    // The new version would write other lines, but `a` is written, so the old one writes `b`.
    let p = counter(&d, "a.wsr", "\"new {t.n}\""); fs::write(&p, fs::read_to_string(&p).unwrap().replace("\"a\\n\"", "\"c\\n\"").replace("\"b\\n\"", "\"d\\n\"")).unwrap(); let s = start(&p, &args); assert_eq!(ask(&s.addr, "GET", "/", ""), Some((200, "new 2".into()))); assert_eq!(fs::read_to_string(d.join("log")).unwrap(), "a\nb\n");
}
#[test]
fn state_of_another_shape() {
    let d = dir("shape"); let j = d.join("j"); let j = j.to_str().unwrap(); let allow = format!("fs.write={}", d.display()); let args = ["--allow", &allow, "--journal", j]; let p = counter(&d, "a.wsr", "\"{t.n}\""); let old = fs::read_to_string(&p).unwrap(); { let s = start(&p, &args); ask(&s.addr, "GET", "/", "k").unwrap(); }
    let run = |src: String| { fs::write(&p, src).unwrap(); wsr(&["run", &p, "--allow", "serve=0", "--allow", &allow, "--journal", j]) };
    // Refused with the reason, and as often as one likes: the state stays where it is.
    for _ in 0..2 { let (c, _, e) = run(old.replace("seen: Map<Text, Int>", "seen: Map<Text, Text>").replace("s.n + 1) }", "\"\") }")); assert!(c == 2 && e.contains("state.seen.get(\"k\") should be Text, but the saved value is 1"), "{}", e); }
    let (c, _, e) = run(old.replace("seen", "met")); assert!(c == 2 && e.contains("state has a saved field `seen`, which S does not have"), "{}", e); let (c, _, e) = run(old.replace("Int> }", "Int> } where n > 5").replace("{ n: 0", "{ n: 6")); assert!(c == 2 && e.contains("breaks a `where` condition"), "{}", e);
    // A new field begins as `start` has it.
    let new = old.replace("n: Int, ", "n: Int, by: Int, ").replace("{ n: 0", "{ by: 10, n: 0").replace("S { n: s.n + 1", "S { by: s.by, n: s.n + s.by"); fs::write(&p, &new).unwrap(); { let s = start(&p, &args); assert_eq!(ask(&s.addr, "GET", "/", ""), Some((200, "11".into()))); }
    // Conversion by hand.
    let f = d.join("s.json"); fs::write(&f, wsr(&["state", j]).1.replace("\"by\":10", "\"by\":100")).unwrap(); assert_eq!(wsr(&["state", j, f.to_str().unwrap()]).0, 0); let s = start(&p, &args); assert_eq!(ask(&s.addr, "GET", "/", ""), Some((200, "111".into())));
    let (c, _, e) = wsr(&["state", j]); assert!(c == 2 && e.contains("in use"), "{}", e);
}
/// A kill can fall between any two lines of the journal, and inside a line. A request counts exactly when its reply was about to be sent.
#[test]
fn state_after_a_cut_at_every_byte() {
    let d = dir("cut"); let j = d.join("j"); let allow = format!("fs.write={}", d.display()); let p = counter(&d, "a.wsr", "\"{t.n}\""); { let s = start(&p, &["--allow", &allow, "--journal", j.to_str().unwrap()]); for x in ["/", "/log-then-stop", "/"] { ask(&s.addr, "GET", x, "k").unwrap(); } }
    let all = fs::read_to_string(&j).unwrap(); let k = d.join("k"); let first = all.match_indices('\n').nth(1).unwrap().0 + 1; let mut seen = vec![];
    for cut in (first..=all.len()).filter(|c| all.is_char_boundary(*c) && (all.as_bytes()[c - 1] == b'\n' || c % 29 == 0)) {
        fs::write(&k, &all[..cut]).unwrap(); let whole = &all[..all[..cut].rfind('\n').unwrap() + 1]; let want = whole.lines().filter(|l| l.starts_with("{\"do\":\"serve.reply\"") && !l.contains("500")).count(); let (c, o, e) = wsr(&["state", k.to_str().unwrap()]);
        if whole.contains("{\"got\":{\"Some\":[{\"Request\"") { assert!(c == 0 && o.starts_with(&format!("{{\"n\":{},", want)), "{} {} {} {}", cut, want, o, e); seen.push(want) } else { assert_eq!(c, 2) }
    } seen.dedup(); assert_eq!(seen, [0, 1, 2]);
}
