use std::{cell::RefCell, fs, io::{Read, Seek, Write}, path::{Path, PathBuf}, process::exit};
use wasurena::{api::{self, obj, s, Report}, host::*, json::{self, Json}, state::Codec, real::*, types::*, value::*, vm::*};
const USAGE: &str = "Wasurena 0.3.0, a language for authors who forget

  wasurena check FILE              types, effects, and which conditions are proved
  wasurena run FILE [-- ARGS]      run `main`
      --allow KIND=VALUE           permit fs.read=DIR, fs.write=DIR, fs=DIR, net=HOST, env=NAME,
                                   or serve=PORT (this computer only) or serve=ADDRESS:PORT
      --journal J                  write every effect to J; if J exists, continue that run
      --in-doubt retry|done        settle the one effect that a crash left in doubt
      --in-doubt answer=TEXT       the same for net.post: it did happen, and TEXT is the body it returned
      --reload                     begin again from the kept state, as after a change of the program
      --journal-limit BYTES        shorten a service's journal when it grew by this much (16777216)
  wasurena state J [STATE.json]    print the state of a service, or set it for the next run
  wasurena replay FILE J           run again from the journal J, touching nothing
  wasurena test FILE               tests, simulated failures, and generated inputs
      --runs N  --seed N
  wasurena diff OLD NEW            what a change does to behaviour and permissions
  wasurena context FILE FUNCTION   what you need to know to edit one function
  wasurena outline FILE            all types and function interfaces
  wasurena fix FILE                apply the fixes that errors carry
  wasurena fmt FILE [--check]      canonical layout
  wasurena lsp                     language server for editors, on standard input and output
  wasurena guide                   the whole language on one page

Add --json for machine-readable output. Exit codes: 0 yes, 1 no, 2 wrong usage.
";
fn die(m: impl std::fmt::Display) -> ! { eprintln!("wasurena: {}", m); exit(2) }
fn main() {
    // Deeply nested data is freed recursively, so give the interpreter a large stack.
    let go = |n: usize| std::thread::Builder::new().stack_size(n).spawn(real_main); let h = go(4 << 30).or_else(|_| go(256 << 20)).unwrap_or_else(|e| die(e)); exit(h.join().unwrap_or(101))
}
struct Args { pos: Vec<String>, json: bool, allow: Permits, journal: Option<PathBuf>, doubt: InDoubt, runs: usize, seed: u64, check: bool, reload: bool, limit: usize, rest: Vec<String> }
fn args() -> Args {
    let mut a = Args { pos: vec![], json: false, allow: Permits::default(), journal: None, doubt: InDoubt::Ask, runs: 200, seed: 1, check: false, reload: false, limit: 16 << 20, rest: vec![] }; let mut it = std::env::args().skip(1);
    while let Some(x) = it.next() { let mut val = || it.next().unwrap_or_else(|| die(format!("{} needs a value", x))); match x.as_str() {
        "--" => { a.rest = it.by_ref().collect(); break } "--json" => a.json = true, "--allow" => { let v = val(); for p in v.split(',') { a.allow.add(p).unwrap_or_else(|e| die(e)) } } "--journal" => a.journal = Some(val().into()), "--in-doubt" => a.doubt = match val().as_str() { "retry" => InDoubt::Retry, "done" => InDoubt::Done, x => match x.strip_prefix("answer=") { Some(t) => InDoubt::Answer(t.into()), None => die("--in-doubt is `retry`, `done` or `answer=TEXT`") } },
        "--runs" => a.runs = val().parse().unwrap_or_else(|_| die("--runs needs a number")), "--seed" => a.seed = val().parse().unwrap_or_else(|_| die("--seed needs a number")), "--check" => a.check = true, "--reload" => a.reload = true, "--journal-limit" => a.limit = val().parse().unwrap_or_else(|_| die("--journal-limit needs a number of bytes")), "-h" | "--help" => { print!("{}", USAGE); exit(0) } "--version" => { println!("wasurena {}", env!("CARGO_PKG_VERSION")); exit(0) }
        x if x.starts_with('-') => die(format!("unknown option {}", x)), _ => a.pos.push(x) } } a
}
fn read(f: &str) -> String { fs::read_to_string(f).unwrap_or_else(|e| die(format!("{}: {}", f, e))) }
fn loader(f: &str) -> impl Fn(&str) -> Option<(String, String)> { let d = Path::new(f).parent().map(Path::to_path_buf).unwrap_or_default(); move |n| { let p = d.join(format!("{}.wsr", n)); fs::read_to_string(&p).ok().map(|t| (p.display().to_string(), t)) } }
fn real_main() -> i32 {
    let a = args(); let Some(cmd) = a.pos.first() else { print!("{}", USAGE); return 2 }; let need = |n: usize| if a.pos.len() != n + 1 { die(format!("`{}` takes {} argument(s); see --help", cmd, n)) }; let f = a.pos.get(1).cloned().unwrap_or_default();
    let show = |r: Report| { if a.json { println!("{}", r.json) } else { print!("{}", r.text) } !r.ok as i32 };
    match cmd.as_str() {
        "state" => { if a.pos.len() == 2 { need(1) } else { need(2) } state(&a) } "lsp" => wasurena::lsp::serve(std::io::stdin().lock(), std::io::stdout().lock()), "guide" => { print!("{}", include_str!("../GUIDE.md")); 0 }
        "check" => { need(1); show(api::check(&f, &read(&f), &loader(&f))) } "test" => { need(1); show(api::test(&f, &read(&f), &loader(&f), a.runs, a.seed)) } "outline" => { need(1); show(api::outline(&f, &read(&f), &loader(&f))) }
        "context" => { need(2); show(api::context(&f, &read(&f), &loader(&f), &a.pos[2])) } "diff" => { need(2); let g = &a.pos[2]; show(api::diff((&f, &read(&f), &loader(&f)), (g, &read(g), &loader(g)), a.runs, a.seed)) }
        "fix" => { need(1); let src = read(&f); let (t, n) = api::fix(&f, &src, &loader(&f)); if t != src { fs::write(&f, &t).unwrap_or_else(|e| die(e)) } if !a.json { println!("{} fix(es) applied", n) } show(api::check(&f, &t, &loader(&f))) }
        "fmt" => { need(1); let src = read(&f); match api::format(&f, &src) { Err(r) => show(r), Ok(t) => { let same = t == src; if a.check { if !same { println!("{} is not in canonical layout", f) } return !same as i32 } if !same { fs::write(&f, t).unwrap_or_else(|e| die(e)) } 0 } } }
        "run" => { need(1); run(a, &f) } "replay" => { need(2); replay(&a, &f) } x => die(format!("unknown command `{}`; see --help", x)),
    }
}
fn finish(json: bool, r: Result<Value, Trap>, p: &Program, c: &wasurena::compile::Compiled) -> i32 {
    let (code, j) = match &r { Err(t) => { if !json { eprint!("{}", t.render(&p.sources)) } (1, obj(vec![("ok", Json::Bool(false)), ("stopped", t.json(&p.sources))])) }
        Ok(Value::Data(d)) if d.ctor == ERR => { if !json { eprintln!("error: {}", d.fields[0].str()) } (1, obj(vec![("ok", Json::Bool(false)), ("error", s(d.fields[0].str()))])) } Ok(v) => (0, obj(vec![("ok", Json::Bool(true)), ("result", s(shown(v, c)))])) };
    // The program's own output goes to stdout, so the report goes to stderr.
    if json { eprintln!("{}", j) } code
}
fn load(a: &Args, f: &str) -> Result<(Program, wasurena::compile::Compiled, usize), i32> {
    let (p, c) = api::build(f, &read(f), &loader(f)).map_err(|r| { if a.json { eprintln!("{}", r.json) } else { eprint!("{}", r.text) } 1 })?; let p = p.prog; let m = p.find_fn("main").filter(|m| p.funcs[*m].module == MAIN).unwrap_or_else(|| die(format!("{} has no `main`", f))); Ok((p, c, m))
}
fn replay(a: &Args, f: &str) -> i32 {
    let (p, c, m) = match load(a, f) { Ok(x) => x, Err(e) => return e }; let j = Journal::parse(&read(&a.pos[2])).unwrap_or_else(|e| die(e)); let n = j.entries.len(); let end = j.end.clone();
    let mut h = Recorder { past: j.entries, saved: j.state, codec: Codec::of(&p, &c).unwrap_or_else(|e| die(e)), ..Default::default() }; let r = { let mut vm = Vm::new(&c, &p.sources, &mut h); vm.call(m as u32, vec![]) }; let used = h.pos;
    if !a.json { for e in &h.past[..used] { if e.op == "console.print" { if let Json::List(l) = &e.args { println!("{}", l[0].str().unwrap_or("")) } } } eprintln!("replayed {} of {} step(s); the recorded run ended with: {}", used, n, end.as_deref().unwrap_or("a crash")) }
    if r.is_ok() && used < n { eprintln!("wasurena: the program finished early, before step {}: {}", used + 1, h.past[used].op); return 1 } finish(a.json, r, &p, &c)
}
fn run(a: Args, f: &str) -> i32 {
    let (p, c, m) = match load(&a, f) { Ok(x) => x, Err(e) => return e }; let e = p.funcs[m].effs;
    // Refuse before the first effect rather than in the middle of the work.
    let miss: Vec<_> = [("fs.read", a.allow.read.is_empty(), "DIR"), ("fs.write", a.allow.write.is_empty(), "DIR"), ("net", a.allow.net.is_empty(), "HOST"), ("serve", a.allow.serve.is_none(), "PORT")].into_iter().filter(|(n, x, _)| *x && e.has(Effs::parse(n).unwrap())).map(|(n, _, v)| format!("--allow {}={}", n, v)).collect(); if !miss.is_empty() { eprintln!("wasurena: this program uses {}. To allow it, add {}", e.minus(Effs::POLY), miss.join(" ")); return 1 }
    let server = a.allow.serve.as_ref().filter(|_| e.has(Effs::parse("serve").unwrap())).map(|at| { let s = wasurena::serve::Server::bind(at).unwrap_or_else(|e| die(format!("cannot serve on {}: {}", at, e))); eprintln!("wasurena: serving on http://{}", s.addr); s });
    let mut real = Real { permits: a.allow, args: a.rest, durable: a.journal.is_some(), agent: None, server }; let Some(jp) = &a.journal else { let r = Vm::new(&c, &p.sources, &mut real).call(m as u32, vec![]); return finish(a.json, r, &p, &c) };
    let codec = Codec::of(&p, &c).unwrap_or_else(|e| die(e)); let files: Vec<(String, String)> = p.sources.files[1..].to_vec(); let file = JournalFile::open(jp);
    let mut j = file.parse(); let show = |j: &Journal| j.entries.iter().filter(|e| e.result.is_some()).count();
    if j.end.as_deref() == Some("ok") { eprintln!("wasurena: the run in {} already finished; nothing to do", jp.display()); return 0 }
    let text = |f: &[(String, String)]| f.iter().map(|f| f.1.clone()).collect::<Vec<_>>();
    if j.valid == 0 { file.replace(&if codec.is_some() { Journal::chapter(Some(&files), None) } else { Journal::header() }).unwrap_or_else(|e| die(e)) }
    else if (j.program.is_some() || j.state.is_some()) && (a.reload || j.program.as_deref().map(text) != Some(text(&files))) {
        // The version that wrote the journal also reads it. Only its state goes on to this version.
        let Some(k) = &codec else { die("the journal belongs to a service, but this version does not call serve.run") };
        let state = if !j.served() { j.state.clone() } else {
            eprintln!("wasurena: the program changed; the version that wrote the journal is rebuilding its state from {} step(s)", show(&j)); let old = std::mem::take(&mut j); let mut sink = |l: &str, sync: bool| file.append(l, sync);
            Some(last_state(&old, Some(&mut real), Some(Box::new(&mut sink)), a.doubt.clone()).unwrap_or_else(|e| die(format!("the old version could not finish, so its state cannot be handed over. The journal is unchanged up to that point.\n{}", e))).0) };
        if let Some(s) = &state { if let Err(e) = k.decode(s, None) { die(format!("this version cannot take over the saved state: {}\nChange the program, or convert the state: `wasurena state {} > s.json`, edit it, then `wasurena state {} s.json`", e, jp.display(), jp.display())) } }
        file.replace(&Journal::chapter(Some(&files), state.as_ref())).unwrap_or_else(|e| die(e)); j = file.parse(); eprintln!("wasurena: this version goes on with the saved state")
    } else { file.cut(j.valid); eprintln!("wasurena: continuing after {} recorded step(s)", show(&j)) }
    let mut sink = |l: &str, sync: bool| file.append(l, sync); let replace = |t: &str| file.replace(t);
    let mut h = Recorder { past: j.entries, live: Some(&mut real), sink: Some(Box::new(&mut sink)), in_doubt: a.doubt, saved: j.state, replace: codec.as_ref().map(|_| Box::new(replace) as _), limit: a.limit, codec, program: files, ..Default::default() }; let r = Vm::new(&c, &p.sources, &mut h).call(m as u32, vec![]);
    if r.is_ok() && h.pos < h.past.len() { eprintln!("wasurena: the program finished, but the journal has {} more step(s); it was written by a different program", h.past.len() - h.pos); return 1 }
    // An `Err` from `main` is unfinished work, like a stop: after a repair the same command goes on.
    let end = match &r { Ok(Value::Data(d)) if d.ctor == ERR => "main returned an error".to_string(), Ok(_) => "ok".into(), Err(t) => t.msg.clone() }; h.end(&end); finish(a.json, r, &p, &c)
}
/// Runs the version of the program that the journal holds, up to its next new request, and returns the state then, and whether a request was cut off on the way.
fn last_state(j: &Journal, live: Option<&mut dyn Host>, sink: Option<Sink>, in_doubt: InDoubt) -> Result<(Json, bool), String> {
    let f = j.program.as_ref().ok_or("the journal does not hold its program")?; let l = |n: &str| f[1..].iter().find(|x| Path::new(&x.0).file_stem().is_some_and(|s| s == n)).cloned();
    let (p, c) = api::build(&f[0].0, &f[0].1, &l).map_err(|r| format!("the recorded version does not pass the checks of this Wasurena:\n{}", r.text))?; let p = p.prog; let m = p.find_fn("main").ok_or("no `main`")?; let k = Codec::of(&p, &c)?.ok_or("the recorded version does not call serve.run")?;
    let dead = live.is_none(); let mut h = Recorder { past: j.entries.clone(), live: live.map(|l| l as _), sink: sink.map(|s| s as _), in_doubt, saved: j.state.clone(), codec: Some(k.clone()), hand_over: true, limit: usize::MAX, ..Default::default() }; let r = Vm::new(&c, &p.sources, &mut h).call(m as u32, vec![]);
    match r { Err(t) if t.kind == Kind::Handover => {} Err(t) => return Err(t.render(&p.sources)), Ok(_) => return Err("the recorded version ended by itself".into()) }
    let open = dead && h.past.iter().rfind(|e| e.op == "serve.next" || e.op == "serve.reply").is_some_and(|e| e.op == "serve.next" && e.result.is_some()); Ok((k.encode(&h.state.ok_or("the service had not begun")?)?, open))
}
/// `wasurena state J` prints the state of a service, and `wasurena state J FILE` sets it for the next run.
fn state(a: &Args) -> i32 {
    let jp = Path::new(&a.pos[1]); if !jp.exists() { die(format!("{}: no such journal", jp.display())) } let file = JournalFile::open(jp); let j = file.parse();
    if let Some(n) = a.pos.get(2) { let s = json::parse(&read(n)).unwrap_or_else(|e| die(format!("{}: {}", n, e))); file.replace(&Journal::chapter(None, Some(&s))).unwrap_or_else(|e| die(e)); eprintln!("wasurena: the next run begins with this state; the journal as it was is in {}.old", jp.display()); return 0 }
    match if j.served() { last_state(&j, None, None, InDoubt::Ask) } else { j.state.map(|s| (s, false)).ok_or("the journal holds no state of a service yet".into()) } { Ok((s, open)) => { println!("{}", s); if open { eprintln!("wasurena: a request was cut off before its reply; this is the state before it") } 0 } Err(e) => die(e) }
}
/// The journal on disk, locked for as long as this value lives.
struct JournalFile { path: PathBuf, file: RefCell<fs::File> }
impl JournalFile {
    fn make(p: &Path, fresh: bool) -> std::io::Result<fs::File> { let mut o = fs::OpenOptions::new(); o.read(true).write(true).create(true).truncate(fresh); #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; o.mode(0o600); } o.open(p) }
    fn beside(&self, x: &str) -> PathBuf { let mut p = self.path.as_os_str().to_owned(); p.push(x); p.into() }
    fn open(p: &Path) -> JournalFile {
        let bad = |e: &dyn std::fmt::Display| -> ! { die(format!("{}: {}", p.display(), e)) };
        for _ in 0..20 {
            // Two processes continuing one journal would do everything twice.
            let f = Self::make(p, false).unwrap_or_else(|e| bad(&e)); if let Err(e) = f.try_lock() { die(format!("{} is in use by another run ({})", p.display(), e)) }
            // Another run may have replaced the file between opening and locking it. Then this lock is on a file that is gone.
            #[cfg(unix)] { use std::os::unix::fs::MetadataExt; let id = |m: fs::Metadata| (m.dev(), m.ino()); if f.metadata().map(id).ok() != fs::metadata(p).map(id).ok() { continue } } return JournalFile { path: p.canonicalize().unwrap_or_else(|e| bad(&e)), file: RefCell::new(f) }
        } bad(&"it is being replaced over and over")
    }
    fn parse(&self) -> Journal { let mut s = String::new(); let mut f = self.file.borrow_mut(); let bad = |e: &dyn std::fmt::Display| -> ! { die(format!("{}: {}", self.path.display(), e)) }; f.seek(std::io::SeekFrom::Start(0)).and_then(|_| f.read_to_string(&mut s)).unwrap_or_else(|e| bad(&e)); let j = if s.contains('\n') { Journal::parse(&s).unwrap_or_else(|e| bad(&e)) } else { Journal::default() }; f.seek(std::io::SeekFrom::Start(j.valid as u64)).unwrap_or_else(|e| bad(&e)); j }
    /// Drops a last line that a crash cut off.
    fn cut(&self, n: usize) { let mut f = self.file.borrow_mut(); f.set_len(n as u64).and_then(|_| f.seek(std::io::SeekFrom::End(0))).unwrap_or_else(|e| die(e)); }
    fn append(&self, l: &str, sync: bool) -> Result<(), String> { let mut f = self.file.borrow_mut(); f.write_all(l.as_bytes()).and_then(|_| if sync { f.sync_data() } else { Ok(()) }).map_err(|e| e.to_string()) }
    /// Puts a new journal in place of the old one, which stays as `.old`. A crash leaves one or the other, whole.
    fn replace(&self, t: &str) -> Result<(), String> {
        let new = self.beside(".new"); let go = || -> std::io::Result<fs::File> { let mut f = Self::make(&new, true)?; f.try_lock().map_err(std::io::Error::other)?; f.write_all(t.as_bytes())?; f.sync_all()?; if self.file.borrow().metadata()?.len() > 0 { let old = self.beside(".old"); let _ = fs::remove_file(&old); fs::hard_link(&self.path, &old)? } fs::rename(&new, &self.path)?; if let Some(d) = self.path.parent() { fs::File::open(d)?.sync_all()? } Ok(f) };
        let f = go().map_err(|e| format!("{}: {}", new.display(), e))?; *self.file.borrow_mut() = f; Ok(())
    }
}
