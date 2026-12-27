//! The real world, limited to what the command line allows.
use crate::{builtins::Effect, host::*, value::*, vm::{Kind, Trap}};
use std::{fs, io::{BufRead, Write}, path::{Path, PathBuf}};
#[derive(Default, Debug)]
pub struct Permits { pub read: Vec<PathBuf>, pub write: Vec<PathBuf>, pub net: Vec<String>, pub env: Vec<String>, /** the address to serve on */ pub serve: Option<String> }
impl Permits {
    pub fn add(&mut self, spec: &str) -> Result<(), String> {
        let (k, v) = spec.split_once('=').filter(|(_, v)| !v.is_empty()).ok_or(format!("`--allow {}` needs a value, for example `--allow fs.read=data`", spec))?;
        let dir = || resolve(Path::new(v)).map_err(|e| format!("--allow {}: {}", spec, e));
        match k { "fs.read" => self.read.push(dir()?), "fs.write" => self.write.push(dir()?), "fs" => { self.read.push(dir()?); self.write.push(dir()?) } "net" => self.net.push(v.to_lowercase()), "env" => self.env.push(v.into()), "serve" => self.serve = Some(if v.contains(':') { v.into() } else { format!("127.0.0.1:{}", v) }), _ => return Err(format!("unknown permission `{}`; use fs.read, fs.write, fs, net, env or serve", k)) } Ok(())
    }
}
/// The real location of a path, following links. The last parts may not exist yet.
fn resolve(p: &Path) -> std::io::Result<PathBuf> {
    let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir()?.join(p) }; let mut base = abs.clone(); let mut rest = vec![];
    loop { match base.canonicalize() { Ok(mut r) => { for x in rest.iter().rev() { r.push(x) } return Ok(r) } Err(e) => {
        // A dangling link would let a write escape through its target.
        if base.symlink_metadata().is_ok() { return Err(e) } let Some(n) = base.file_name().map(|n| n.to_owned()) else { return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "`..` after a directory that does not exist")) }; rest.push(n); if !base.pop() { return Err(e) } } } }
}
pub struct Real { pub permits: Permits, pub args: Vec<String>, /** wait until changes are on disk, so that a journal never claims more than happened */ pub durable: bool, pub agent: Option<ureq::Agent>, pub server: Option<crate::serve::Server> }
impl Real {
    fn path(&self, p: &str, write: bool) -> Result<Result<PathBuf, String>, (Kind, String)> {
        if p.contains('\0') { return Ok(Err(format!("{:?}: invalid path", p))) } let r = match resolve(Path::new(p)) { Ok(r) => r, Err(e) => return Ok(Err(format!("{}: {}", p, e))) }; let (l, n) = if write { (&self.permits.write, "fs.write") } else { (&self.permits.read, "fs.read") };
        if l.iter().any(|d| r.starts_with(d)) { Ok(Ok(r)) } else { Err((Kind::Denied, format!("the program may not use {} on {}. To allow it, run with --allow {}={}", n, r.display(), n, r.parent().unwrap_or(&r).display()))) }
    }
    fn net(&mut self, url: &str, body: Option<&str>) -> Answer {
        let a = self.agent.get_or_insert_with(|| ureq::AgentBuilder::new().redirects(0).timeout(std::time::Duration::from_secs(30)).build()).clone(); let r = if body.is_some() { a.post(url) } else { a.get(url) };
        let host = match r.request_url() { Ok(u) if u.scheme() == "http" || u.scheme() == "https" => match u.port() { Some(p) => format!("{}:{}", u.host(), p), None => u.host().to_string() }, Ok(_) => return Ok(Value::result(Err(format!("{}: only http and https are supported", url)))), Err(e) => return Ok(Value::result(Err(format!("{}: {}", url, e)))) }.to_lowercase();
        if !self.permits.net.iter().any(|n| n == "*" || *n == host || Some(n.as_str()) == host.split(':').next()) { return Err((Kind::Denied, format!("the program may not use net on {}. To allow it, run with --allow net={}", host, host))) }
        let r = match body { Some(b) => r.send_string(b), None => r.call() }; let r = match r { Ok(r) | Err(ureq::Error::Status(_, r)) => r, Err(e) => return Ok(Value::result(Err(e.to_string()))) }; let st = r.status() as i64;
        Ok(Value::result(r.into_string().map(|b| Value::data(RESPONSE, vec![Value::Int(st), Value::text(b)])).map_err(|e| format!("{}: {}", url, e))))
    }
    fn write(&self, p: &Path, s: &str) -> std::io::Result<()> {
        // Write next to the target and rename, so that a crash leaves either the old file or the new one.
        if p.is_dir() { return Err(std::io::Error::other("it is a directory")) } let mut t = p.as_os_str().to_owned(); t.push(format!(".wsr-{}.tmp", std::process::id())); let t = PathBuf::from(t);
        let r = (|| { let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&t)?; f.write_all(s.as_bytes())?; if let Ok(m) = fs::metadata(p) { f.set_permissions(m.permissions())? } if self.durable { f.sync_all()? } fs::rename(&t, p) })(); if r.is_err() { let _ = fs::remove_file(&t); } r
    }
}
impl Host for Real {
    fn caught(&mut self, _: &Trap, text: &str) -> Result<(), (Kind, String)> { eprint!("wasurena: a request met an error; its changes to the state were undone\n{}", text); Ok(()) }
    fn perform(&mut self, e: Effect, a: &[Value]) -> Answer {
        precondition(e, a)?;
        let io = |p: &str, r: std::io::Result<Value>| Ok(Value::result(r.map_err(|e| format!("{}: {}", p, e))));
        macro_rules! at { ($w:expr) => { match self.path(a[0].str(), $w)? { Ok(p) => p, Err(e) => return Ok(if e.is_empty() { Value::Unit } else { Value::result(Err(e)) }) } } }
        match e {
            Effect::Print => { let mut o = std::io::stdout().lock(); if writeln!(o, "{}", a[0].str()).and_then(|_| o.flush()).is_err() { return Err((Kind::Killed, "standard output is closed".into())) } Ok(Value::Unit) }
            Effect::ReadLine => { let mut s = String::new(); match std::io::stdin().lock().read_line(&mut s) { Ok(0) | Err(_) => Ok(Value::Enum(NONE)), Ok(_) => Ok(Value::some(Some(Value::text(s.trim_end_matches(['\n', '\r']))))) } }
            Effect::Read => { let p = at!(false); io(a[0].str(), fs::read_to_string(p).map(Value::text)) }
            Effect::List => { let p = at!(false); io(a[0].str(), fs::read_dir(p).and_then(|d| d.map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned())).collect::<Result<Vec<_>, _>>()).map(|mut v| { v.sort(); Value::list(v.into_iter().map(Value::text).collect()) })) }
            Effect::Exists => Ok(Value::Bool(self.path(a[0].str(), false)?.is_ok_and(|p| p.exists()))),
            Effect::Write => { let p = at!(true); io(a[0].str(), self.write(&p, a[1].str()).map(|_| Value::Unit)) }
            Effect::Append => { let p = at!(true); io(a[0].str(), fs::OpenOptions::new().append(true).create(true).open(p).and_then(|mut f| { f.write_all(a[1].str().as_bytes())?; if self.durable { f.sync_all()? } Ok(Value::Unit) })) }
            Effect::Remove => { let p = at!(true); io(a[0].str(), fs::remove_file(p).map(|_| Value::Unit)) }
            Effect::Get => self.net(a[0].str(), None), Effect::Post => self.net(a[0].str(), Some(a[1].str())),
            Effect::Now => Ok(Value::Int(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64))), Effect::Sleep => { std::thread::sleep(std::time::Duration::from_millis(a[0].int() as u64)); Ok(Value::Unit) }
            Effect::Random => { use std::hash::{BuildHasher, Hasher}; Ok(Value::Int(pick(std::collections::hash_map::RandomState::new().build_hasher().finish(), a[0].int(), a[1].int()))) }
            Effect::Env => { let n = a[0].str(); if !self.permits.env.iter().any(|x| x == "*" || x == n) { return Err((Kind::Denied, format!("the program may not read the variable {}. To allow it, run with --allow env={}", n, n))) } Ok(Value::some(std::env::var(n).ok().map(Value::text))) }
            Effect::Args => Ok(Value::list(self.args.iter().map(|s| Value::text(s.clone())).collect())), Effect::Printed | Effect::Replies => Err((Kind::Denied, format!("{} works only in tests", e.name()))),
            Effect::Next => match &mut self.server { Some(s) => Ok(Value::some(s.next())), None => Err((Kind::Denied, "the program may not serve. To allow it, run with --allow serve=PORT".into())) },
            // After a crash the client of an old request is gone. Its reply goes nowhere.
            Effect::Reply => { if let Some(s) = &mut self.server { s.reply(&a[0]) } Ok(Value::Unit) }
        }
    }
}
