//! The HTTP/1.1 server behind `serve.next` and `serve.reply`.
//! Connections are read and written by their own threads, so a slow client delays nobody. The program sees one request at a time, in one order, which is what makes a recorded run repeatable.
use crate::value::*;
use std::{collections::BTreeMap, io::{Read, Write}, net::*, rc::Rc, sync::{atomic::{AtomicUsize, Ordering::SeqCst}, mpsc::*, Arc}, time::{Duration, Instant}};
const MAX_HEAD: usize = 16 << 10; const MAX_BODY: usize = 4 << 20; const MAX_CONNECTIONS: usize = 512;
/// From the first byte of a request to its last, and for writing a reply.
const PATIENCE: Duration = Duration::from_secs(20); const IDLE: Duration = Duration::from_secs(30);

#[derive(Debug, Default, PartialEq)]
pub struct Req { pub method: String, pub path: String, pub query: BTreeMap<String, String>, pub headers: BTreeMap<String, String>, pub body: String, pub keep: bool }
struct Rep { status: i64, headers: Vec<(String, String)>, body: String }
struct Incoming { req: Req, back: SyncSender<Rep> }
pub struct Server { rx: Receiver<Incoming>, open: Option<SyncSender<Rep>>, pub addr: SocketAddr, writing: Arc<AtomicUsize> }

impl Server {
    pub fn bind(at: &str) -> std::io::Result<Server> {
        let l = TcpListener::bind(at)?; let addr = l.local_addr()?; let (tx, rx) = channel(); let live = Arc::new(AtomicUsize::new(0)); let writing = Arc::new(AtomicUsize::new(0)); let w = writing.clone();
        std::thread::Builder::new().spawn(move || for c in l.incoming() {
            // Running out of file descriptors is temporary; do not spin while it lasts.
            let Ok(mut c) = c else { std::thread::sleep(Duration::from_millis(20)); continue };
            if live.load(SeqCst) >= MAX_CONNECTIONS { let _ = c.set_write_timeout(Some(Duration::from_millis(100))); let _ = c.write_all(b"HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"); continue }
            live.fetch_add(1, SeqCst); let (tx, n, w) = (tx.clone(), live.clone(), w.clone());
            if std::thread::Builder::new().stack_size(256 << 10).spawn(move || { connection(c, tx, &w); n.fetch_sub(1, SeqCst); }).is_err() { live.fetch_sub(1, SeqCst); }
        })?;
        Ok(Server { rx, open: None, addr, writing })
    }
    /// Waits for a request. A request that the program did not answer gets status 500.
    pub fn next(&mut self) -> Option<Value> {
        self.open = None; let i = self.rx.recv().ok()?; self.open = Some(i.back); let m = |m: BTreeMap<String, String>| Value::Map(Rc::new(m.into_iter().map(|(k, v)| (Value::text(k), Value::text(v))).collect())); let r = i.req;
        Some(Value::data(REQUEST, vec![Value::text(r.method), Value::text(r.path), m(r.query), m(r.headers), Value::text(r.body)]))
    }
    pub fn reply(&mut self, v: &Value) {
        let Some(b) = self.open.take() else { return }; let Value::Data(d) = v else { unreachable!() }; let Value::Map(h) = &d.fields[1] else { unreachable!() };
        self.writing.fetch_add(1, SeqCst); if b.send(Rep { status: d.fields[0].int(), headers: h.iter().map(|(k, v)| (k.str().to_string(), v.str().to_string())).collect(), body: d.fields[2].str().to_string() }).is_err() { self.writing.fetch_sub(1, SeqCst); }
    }
}
/// The process ends soon after this. Let the last replies reach their clients.
impl Drop for Server { fn drop(&mut self) { self.open = None; let t = Instant::now(); while self.writing.load(SeqCst) > 0 && t.elapsed() < Duration::from_secs(2) { std::thread::sleep(Duration::from_millis(1)) } } }

fn connection(mut c: TcpStream, tx: Sender<Incoming>, writing: &AtomicUsize) {
    let _ = c.set_nodelay(true); let _ = c.set_write_timeout(Some(PATIENCE)); let mut buf = vec![];
    loop {
        let req = match read_request(&mut c, &mut buf) { Ok(Some(r)) => r, Ok(None) => return, Err((st, m)) => { let _ = send(&mut c, &Rep { status: st, headers: vec![], body: m + "\n" }, false, false);
            // Closing with unread input makes the system drop the reply, so take in a little more first.
            let _ = c.shutdown(Shutdown::Write); let _ = c.set_read_timeout(Some(Duration::from_millis(200))); let mut b = [0; 8192]; for _ in 0..64 { if !matches!(c.read(&mut b), Ok(n) if n > 0) { break } } return } };
        let (keep, head) = (req.keep, req.method == "HEAD"); let (back, answer) = sync_channel(1); if tx.send(Incoming { req, back }).is_err() { return }
        let ok = match answer.recv() { Ok(r) => { let ok = send(&mut c, &r, keep, head).is_ok(); writing.fetch_sub(1, SeqCst); ok } Err(_) => { let _ = send(&mut c, &Rep { status: 500, headers: vec![], body: "the program did not answer\n".into() }, false, head); false } };
        if !ok || !keep { return }
    }
}
type Bad = (i64, String);
fn bad<T>(st: i64, m: &str) -> Result<T, Bad> { Err((st, m.into())) }
/// Reads one request and leaves what follows it in `buf`. None: the client went away between requests.
fn read_request(c: &mut TcpStream, buf: &mut Vec<u8>) -> Result<Option<Req>, Bad> {
    let mut start = if buf.is_empty() { None } else { Some(Instant::now()) }; let mut b = [0u8; 16 << 10]; let mut head: Option<(Req, usize, usize)> = None;
    loop {
        if head.is_none() { if let Some(n) = buf.windows(4).position(|w| w == b"\r\n\r\n") { if n > MAX_HEAD { return bad(431, "the headers are too long") } let (r, len) = parse_head(&buf[..n])?; if len > MAX_BODY { return bad(413, "the body is too long") }
            if len > 0 && r.headers.get("expect").is_some_and(|e| e.eq_ignore_ascii_case("100-continue")) { let _ = c.write_all(b"HTTP/1.1 100 Continue\r\n\r\n"); } head = Some((r, n + 4, len)) } else if buf.len() > MAX_HEAD { return bad(431, "the headers are too long") } }
        if head.as_ref().is_some_and(|(_, at, len)| buf.len() >= at + len) { let (mut r, at, len) = head.unwrap(); r.body = match String::from_utf8(buf[at..at + len].to_vec()) { Ok(s) => s, Err(_) => return bad(415, "the body is not UTF-8 text") }; buf.drain(..at + len); return Ok(Some(r)) }
        let left = match start { None => IDLE, Some(t) => PATIENCE.saturating_sub(t.elapsed()) }; if left.is_zero() { return bad(408, "the request took too long") } let _ = c.set_read_timeout(Some(left));
        match c.read(&mut b) { Ok(0) => return Ok(None), Ok(n) => { start.get_or_insert_with(Instant::now); buf.extend_from_slice(&b[..n]) } Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {} Err(_) if start.is_none() => return Ok(None), Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return bad(408, "the request took too long"), Err(_) => return Ok(None) }
    }
}
/// Parses everything before the empty line. Anything that two servers could read differently is refused, because such requests are used to smuggle a second request past a proxy.
pub fn parse_head(h: &[u8]) -> Result<(Req, usize), Bad> {
    let Ok(h) = std::str::from_utf8(h) else { return bad(400, "the headers are not UTF-8 text") }; let mut ls = h.split("\r\n"); let first = ls.next().unwrap_or(""); if h.replace("\r\n", "").chars().any(|c| c.is_control() && c != '\t') { return bad(400, "a control character in the headers") }
    let w: Vec<&str> = first.split(' ').collect(); let [method, target, version] = w[..] else { return bad(400, "malformed request line") }; let old = match version { "HTTP/1.1" => false, "HTTP/1.0" => true, _ => return bad(505, "only HTTP/1.1 is supported") };
    let token = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)); if !token(method) { return bad(400, "malformed method") } if !target.starts_with('/') { return bad(400, "the request target must start with /") }
    let mut r = Req { method: method.into(), ..Default::default() }; let (p, q) = target.split_once('?').unwrap_or((target, "")); r.path = decode(p, false).ok_or((400, "malformed path".to_string()))?;
    for kv in q.split('&').filter(|s| !s.is_empty()) { let (k, v) = kv.split_once('=').unwrap_or((kv, "")); let (Some(k), Some(v)) = (decode(k, true), decode(v, true)) else { return bad(400, "malformed query") }; r.query.entry(k).or_insert(v); }
    for l in ls { let Some((k, v)) = l.split_once(':').filter(|(k, _)| token(k)) else { return bad(400, "malformed header") }; let (k, v) = (k.to_ascii_lowercase(), v.trim_matches([' ', '\t'])); match r.headers.get_mut(&k) { None => { r.headers.insert(k, v.into()); } Some(_) if k == "content-length" || k == "host" => return bad(400, "a repeated header"), Some(o) => { o.push_str(if k == "cookie" { "; " } else { ", " }); o.push_str(v) } } }
    if r.headers.contains_key("transfer-encoding") { return bad(411, "send a content-length instead of transfer-encoding") } if !old && !r.headers.contains_key("host") { return bad(400, "the host header is missing") }
    let len = match r.headers.get("content-length") { None => 0, Some(v) if !v.is_empty() && v.len() < 16 && v.bytes().all(|b| b.is_ascii_digit()) => v.parse().unwrap(), Some(_) => return bad(400, "malformed content-length") };
    let conn = r.headers.get("connection").map(|c| c.to_ascii_lowercase()).unwrap_or_default(); r.keep = if old { false } else { !conn.split(',').any(|c| c.trim() == "close") }; Ok((r, len))
}
/// Undoes %XX, and `+` in a query. None if it is malformed or not UTF-8.
fn decode(s: &str, plus: bool) -> Option<String> {
    let b = s.as_bytes(); let mut o = vec![]; let mut i = 0;
    while i < b.len() { match b[i] { b'%' => { let h = b.get(i + 1..i + 3).filter(|h| h.iter().all(u8::is_ascii_hexdigit))?; o.push(u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()?); i += 3 } b'+' if plus => { o.push(b' '); i += 1 } c => { o.push(c); i += 1 } } } String::from_utf8(o).ok()
}
fn send(c: &mut TcpStream, r: &Rep, keep: bool, head: bool) -> std::io::Result<()> {
    let reason = match r.status { 200 => "OK", 201 => "Created", 204 => "No Content", 301 => "Moved Permanently", 302 => "Found", 303 => "See Other", 304 => "Not Modified", 400 => "Bad Request", 401 => "Unauthorized", 403 => "Forbidden", 404 => "Not Found", 405 => "Method Not Allowed", 409 => "Conflict", 422 => "Unprocessable Content", 429 => "Too Many Requests", 500 => "Internal Server Error", 503 => "Service Unavailable", _ => "Status" };
    let mut o = format!("HTTP/1.1 {} {}\r\n", r.status, reason); if !r.headers.iter().any(|h| h.0.eq_ignore_ascii_case("content-type")) { o += "content-type: text/plain; charset=utf-8\r\n" } for (k, v) in &r.headers { o += &format!("{}: {}\r\n", k, v) }
    let bodyless = matches!(r.status, 204 | 304); if !bodyless { o += &format!("content-length: {}\r\n", r.body.len()) } if !keep { o += "connection: close\r\n" } o += "\r\n"; if !bodyless && !head { o += &r.body } c.write_all(o.as_bytes())
}
