//! The real command, on real files, a real socket and a real `kill -9`.
#![cfg(unix)]
use std::{fs, io::{Read, Write}, path::PathBuf, process::{Command, Stdio}, time::Duration};
fn dir(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("wsr-{}-{}", std::process::id(), n)); let _ = fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap(); d.canonicalize().unwrap() }
fn wsr(d: &PathBuf) -> Command { let mut c = Command::new(env!("CARGO_BIN_EXE_wasurena")); c.current_dir(d); c }
fn out(c: &mut Command) -> (i32, String) { let o = c.output().unwrap(); (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)) }
#[test]
fn files_stay_inside_the_permitted_directory() {
    let d = dir("fs"); fs::create_dir(d.join("in")).unwrap(); fs::write(d.join("secret"), "s").unwrap(); std::os::unix::fs::symlink(d.join("secret"), d.join("in/link")).unwrap(); std::os::unix::fs::symlink(d.join("made"), d.join("in/dangling")).unwrap();
    let go = |stmt: &str| { fs::write(d.join("p.wsr"), format!("fn main() uses fs, console {{\n  console.print(\"{{{}}}\")\n}}\n", stmt)).unwrap(); out(wsr(&d).args(["run", "p.wsr", "--allow", "fs=in"])) };
    assert!(go("fs.write(\"in/a\", \"x\")").1.contains("Ok(())")); assert!(go("fs.read(\"in/a\")").1.contains("Ok(\"x\")"));
    for bad in ["fs.read(\"secret\")", "fs.read(\"in/../secret\")", "fs.read(\"in/link\")", "fs.write(\"in/link\", \"x\")", "fs.list(\".\")", "fs.exists(\"/etc/passwd\")", "fs.remove(\"in/../p.wsr\")", "fs.write(\"in/no/../../made\", \"x\")", "fs.write(\"in/dangling\", \"x\")"] { let (c, t) = go(bad); assert!((c == 1 && t.contains("stopped[denied]")) || t.contains("Err("), "{}: {}", bad, t) }
    assert_eq!(fs::read_to_string(d.join("secret")).unwrap(), "s"); assert!(!d.join("made").exists());
}
#[test]
fn permissions_are_needed_before_anything_happens() { let d = dir("perm"); fs::write(d.join("p.wsr"), "fn main() uses fs, env, console {\n  console.print(\"start\")\n  let _ = fs.read(\"x\")\n  console.print(\"{env.get(\"HOME\")}\")\n}\n").unwrap(); let (c, t) = out(wsr(&d).args(["run", "p.wsr"])); assert!(c == 1 && !t.contains("start") && t.contains("--allow fs.read="), "{}", t); let (c, t) = out(wsr(&d).args(["run", "p.wsr", "--allow", "fs=."])); assert!(c == 1 && t.contains("--allow env=HOME"), "{}", t) }
#[test]
fn killed_for_real_and_resumed() {
    let d = dir("kill"); let src = "fn main() -> Result<Unit, Text> uses fs.write, clock {\n  for i in 0..60 {\n    fs.append(\"log\", \"{i}\\n\")?\n    clock.sleep(5)\n  }\n  Ok(())\n}\n"; fs::write(d.join("p.wsr"), src).unwrap(); let mut kills = 0;
    let args = ["run", "p.wsr", "--allow", "fs=.", "--journal", "j"];
    let mut doubt: Option<&str> = None;
    for _ in 0..40 { let mut c = wsr(&d).args(args).args(doubt.take().map(|x| vec!["--in-doubt", x]).unwrap_or_default()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap(); std::thread::sleep(Duration::from_millis(90)); if let Some(s) = c.try_wait().unwrap() { let mut e = String::new(); c.stderr.take().unwrap().read_to_string(&mut e).unwrap(); if s.success() { break } assert!(e.contains("in_doubt"), "{}", e);
            // Do what the message says: look at the world, and settle it.
            let want = fs::read_to_string(d.join("j")).unwrap().lines().filter(|l| l.starts_with("{\"do\":\"fs.append\"")).count(); let have = fs::read_to_string(d.join("log")).unwrap_or_default().lines().count(); doubt = Some(if have == want { "done" } else { "retry" }); continue }
        c.kill().unwrap(); c.wait().unwrap(); kills += 1 }
    assert!(kills > 0); let want: String = (0..60).map(|i| format!("{}\n", i)).collect(); assert_eq!(fs::read_to_string(d.join("log")).unwrap(), want, "after {} kills", kills);
    let (c, t) = out(wsr(&d).args(["replay", "p.wsr", "j"])); assert_eq!(c, 0, "{}", t); assert_eq!(fs::read_to_string(d.join("log")).unwrap(), want);
    fs::write(d.join("p.wsr"), src.replace("{i}", "n{i}")).unwrap(); let (c, t) = out(wsr(&d).args(["replay", "p.wsr", "j"])); assert!(c == 1 && t.contains("stopped[diverged]"), "{}", t);
}
#[test]
fn http_is_limited_to_the_named_host() {
    let d = dir("net"); let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || for s in l.incoming() { let mut s = s.unwrap(); let mut b = [0; 2000]; let n = s.read(&mut b).unwrap(); let t = String::from_utf8_lossy(&b[..n]).into_owned(); let r = if t.starts_with("GET /go") { "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.2:1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string() } else { "HTTP/1.1 500 X\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi".into() }; let _ = s.write_all(r.as_bytes()); });
    let go = |u: &str, allow: &str| { fs::write(d.join("p.wsr"), format!("fn main() uses net, console {{\n  console.print(\"{{net.get(\"{}\")}}\")\n}}\n", u)).unwrap(); out(wsr(&d).args(["run", "p.wsr", "--allow", allow])).1 }; let base = format!("http://127.0.0.1:{}", port);
    assert!(go(&base, "net=127.0.0.1").contains("Response { status: 500, body: \"hi\" }")); assert!(go(&format!("{}/go", base), &format!("net=127.0.0.1:{}", port)).contains("status: 302")); assert!(go(&base, "net=example.com").contains("stopped[denied]")); assert!(go(&format!("http://example.com@127.0.0.1:{}", port), "net=example.com").contains("stopped[denied]")); assert!(go("file:///etc/passwd", "net=*").contains("Err("));
}
#[test]
fn json_output_is_json() { let d = dir("json"); fs::write(d.join("p.wsr"), "fn f(a: Int) -> Int { 1 / a }\n").unwrap(); for a in [vec!["check", "p.wsr"], vec!["test", "p.wsr"], vec!["outline", "p.wsr"], vec!["context", "p.wsr", "f"], vec!["diff", "p.wsr", "p.wsr"]] { let (_, t) = out(wsr(&d).args(&a).arg("--json")); assert!(wasurena::json::parse(&t).is_ok(), "{:?}: {}", a, t) } }
#[test]
fn long_chains_are_freed_safely() { let d = dir("deep"); fs::write(d.join("p.wsr"), "type L = E | C(tail: L)\nfn main() uses console {\n  var l = E\n  for _ in 0..3000000 {\n    l = C(l)\n  }\n  l = E\n  console.print(\"done\")\n}\n").unwrap(); let (c, t) = out(wsr(&d).args(["run", "p.wsr"])); assert!(c == 0 && t.contains("done"), "{}", t) }
/// An `Err` from `main` is not the end of the work, and a lost answer can be given by hand.
#[test]
fn a_run_goes_on_after_main_returned_an_error_and_after_a_lost_answer() {
    let d = std::env::temp_dir().join(format!("wsr-err-{}", std::process::id())); let _ = fs::remove_dir_all(&d); fs::create_dir_all(&d).unwrap(); let f = d.join("a.wsr"); let run = |src: &str, more: &[&str]| { fs::write(&f, src).unwrap(); let o = wsr(&d).args(["run", "a.wsr", "--allow", "fs=.,net=127.0.0.1", "--journal", "j"]).args(more).output().unwrap(); (o.status.code().unwrap(), String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr)) };
    let src = "fn main() -> Result<Unit, Text> uses fs.write {\n  for x in [\"1\", \"two\", \"3\"] {\n    let n = x.to_int().ok_or(\"bad {x}\")?\n    fs.append(\"log\", \"{n}\\n\")?\n  }\n  Ok(())\n}\n";
    for _ in 0..2 { let (c, o) = run(src, &[]); assert!(c == 1 && o.contains("bad two"), "{}", o); }
    let fixed = src.replace(".ok_or(\"bad {x}\")?", ".unwrap_or(2)"); assert_eq!(run(&fixed, &[]).0, 0); assert_eq!(fs::read_to_string(d.join("log")).unwrap(), "1\n2\n3\n"); assert!(run(&fixed, &[]).1.contains("already finished"));
    fs::remove_file(d.join("j")).unwrap(); let post = "fn main() -> Result<Unit, Text> uses net, fs.write {\n  let r = net.post(\"http://127.0.0.1:9/pay\", body: \"x\")?\n  fs.write(\"got\", r.body)\n}\n"; run(post, &[]);
    let j = fs::read_to_string(d.join("j")).unwrap(); let cut = j.find("{\"got\"").unwrap(); fs::write(d.join("j"), &j[..cut]).unwrap();
    let (c, o) = run(post, &[]); assert!(c == 1 && o.contains("--in-doubt answer=TEXT"), "{}", o); assert!(run(post, &["--in-doubt", "done"]).1.contains("answer=TEXT")); assert_eq!(run(post, &["--in-doubt", "answer=R1"]).0, 0); assert_eq!(fs::read_to_string(d.join("got")).unwrap(), "R1");
}
