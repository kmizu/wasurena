//! `wasurena lsp`: a language server on standard input and output, for any editor that speaks LSP.
//! It offers errors while typing, their fixes, types on hover, go to definition, an outline, and formatting. On open and save it also marks the conditions that are not proved.
use crate::{api, ast::*, check::{self, Parsed}, compile, diag::*, json::{self, Json}, prove, types::*};
use std::{collections::HashMap, io::{BufRead, Write}, path::Path};
use api::{obj, s};

/// Positions in LSP count UTF-16 units, spans count bytes.
fn pos(t: &str, at: u32) -> Json { let mut at = (at as usize).min(t.len()); while !t.is_char_boundary(at) { at -= 1 } let b = &t[..at]; let l = b.rfind('\n').map_or(0, |i| i + 1); obj(vec![("line", Json::Int(b.matches('\n').count() as i64)), ("character", Json::Int(b[l..].encode_utf16().count() as i64))]) }
fn offset(t: &str, p: &Json) -> u32 {
    let g = |k| p.get(k).and_then(Json::int).unwrap_or(0).max(0) as usize; let mut at = 0; for _ in 0..g("line") { match t[at..].find('\n') { Some(i) => at += i + 1, None => return t.len() as u32 } }
    let mut n = g("character"); for c in t[at..].chars() { if n == 0 || c == '\n' { break } n = n.saturating_sub(c.len_utf16()); at += c.len_utf8() } at as u32
}
fn range(t: &str, a: Span) -> Json { obj(vec![("start", pos(t, a.start)), ("end", pos(t, a.end))]) }
pub fn path_of(uri: &str) -> String { let p = uri.strip_prefix("file://").unwrap_or(uri); let b = p.as_bytes(); let mut o = vec![]; let mut i = 0; while i < b.len() { if b[i] == b'%' { if let Some(x) = p.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) { o.push(x); i += 3; continue } } o.push(b[i]); i += 1 } String::from_utf8_lossy(&o).into_owned() }
fn uri_of(path: &str) -> String { "file://".to_string() + &path.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{:02X}", b) }).collect::<String>() }

#[derive(Default)]
pub struct Lsp { docs: HashMap<String, String>, pub stopped: bool }
impl Lsp {
    fn load(&self, path: &str) -> Option<Parsed> {
        let src = self.docs.get(path)?; let dir = Path::new(path).parent().map(Path::to_path_buf).unwrap_or_default();
        Some(check::load(path, src, &|n| { let p = dir.join(format!("{}.wsr", n)).display().to_string(); self.docs.get(&p).cloned().or_else(|| std::fs::read_to_string(&p).ok()).map(|t| (p, t)) }))
    }
    fn problems(&self, path: &str, deep: bool) -> Json {
        let mut o = vec![]; if let Some(p) = self.load(path) {
            let t = &p.prog.sources.files[MAIN].1; let mut put = |sp: Span, sev: i64, code: &str, m: String| { let (sp, m) = if sp.file as usize == MAIN { (sp, m) } else { (Span { file: MAIN as u16, start: 0, end: 0 }, format!("{}: {}", p.prog.sources.loc(sp), m)) }; o.push(obj(vec![("range", range(t, sp)), ("severity", Json::Int(sev)), ("source", s("wasurena")), ("code", s(code)), ("message", s(m))])) };
            for d in &p.diags { put(d.span, 1, d.code, d.msg.clone() + &d.help.as_ref().map(|h| format!("\n{}", h)).unwrap_or_default()) }
            if deep && p.diags.is_empty() { for b in prove::prove(&p.prog) { if !b.proved && b.span.file as usize == MAIN { put(b.span, 4, "unproved", format!("not proved: this {} is checked at run time", b.kind)) } } }
        }
        obj(vec![("jsonrpc", s("2.0")), ("method", s("textDocument/publishDiagnostics")), ("params", obj(vec![("uri", s(uri_of(path))), ("diagnostics", Json::List(o))]))])
    }
    /// The smallest expression around a position, with the generics in scope there.
    fn at(p: &Program, at: u32) -> Option<(Expr, Vec<String>)> {
        let mut best: Option<(Expr, Vec<String>)> = None; let mut look = |e: &Expr, g: &Vec<String>| if e.span.file as usize == MAIN && e.span.start <= at && at <= e.span.end && best.as_ref().is_none_or(|b| e.span.end - e.span.start <= b.0.span.end - b.0.span.start) { best = Some((e.clone(), g.clone())) };
        for f in p.funcs.iter().filter(|f| f.module == MAIN) { for e in f.decl.requires.iter().chain(&f.decl.ensures) { compile::walk(e, &mut |e| look(e, &f.generics)) } if let Some(b) = &f.decl.body { compile::walk_block(b, &mut |e| look(e, &f.generics)) } }
        for t in p.tests.iter().filter(|t| t.module == MAIN) { if let Some(w) = &t.world { compile::walk(w, &mut |e| look(e, &vec![])) } compile::walk_block(&t.body, &mut |e| look(e, &vec![])) } best
    }
    fn ask(&self, method: &str, q: &Json) -> Option<Json> {
        let path = path_of(q.get("textDocument")?.get("uri")?.str()?); let t = self.docs.get(&path)?;
        if method == "textDocument/formatting" { let f = api::format(&path, t).ok()?; return Some(Json::List(if f == *t { vec![] } else { vec![obj(vec![("range", range(t, Span { file: 1, start: 0, end: t.len() as u32 })), ("newText", s(f))])] })) }
        let p = self.load(&path)?;
        match method {
            "textDocument/codeAction" => { let r = q.get("range")?; let (a, b) = (offset(t, r.get("start")?), offset(t, r.get("end")?));
                Some(Json::List(p.diags.iter().filter(|d| !d.fix.is_empty() && d.span.start <= b && a <= d.span.end && d.fix.iter().all(|e| e.span.file as usize == MAIN)).map(|d| obj(vec![("title", s(format!("Fix: {}", d.msg))), ("kind", s("quickfix")), ("isPreferred", Json::Bool(true)), ("edit", obj(vec![("changes", Json::Obj(vec![(uri_of(&path), Json::List(d.fix.iter().map(|e| obj(vec![("range", range(t, e.span)), ("newText", s(e.text.clone()))])).collect()))]))]))])).collect())) }
            "textDocument/documentSymbol" => { let p = &p.prog; let one = |n: &str, k: i64, a: Span, b: Span| obj(vec![("name", s(n)), ("kind", Json::Int(k)), ("range", range(t, a)), ("selectionRange", range(t, b))]);
                Some(Json::List(p.types.iter().filter(|x| x.module == MAIN).map(|x| one(&x.name, 23, x.decl.span.to(x.decl.name.span), x.decl.name.span)).chain(p.funcs.iter().filter(|f| f.module == MAIN).map(|f| one(&f.name, if f.kind == FnKind::Const { 14 } else { 12 }, f.decl.span.to(f.decl.name.span), f.decl.name.span))).collect())) }
            "textDocument/hover" | "textDocument/definition" => { let p = &p.prog; let (e, g) = Self::at(p, offset(t, q.get("position")?))?; let r = p.res.get(e.id as usize).copied().unwrap_or(Res::None);
                if method.ends_with("definition") { let (sp, f) = match r { Res::Fn(f) | Res::QualFn(f) | Res::Const(f) | Res::QualConst(f) => (p.funcs[f].decl.name.span, p.funcs[f].module), Res::Ctor(c) | Res::QualCtor(c) => { let d = &p.types[p.ctors[c].ty]; (d.decl.name.span, d.module) } _ => return None }; if !p.is_user(f) { return None } let (n, src) = &p.sources.files[sp.file as usize]; return Some(obj(vec![("uri", s(uri_of(n))), ("range", range(src, sp))])) }
                let ty = p.ty.get(e.id as usize)?; let m = match r { Res::Fn(f) | Res::QualFn(f) if p.funcs[f].kind != FnKind::Const => p.signature(f), _ => format!("{}: {}", t[e.span.start as usize..e.span.end as usize].lines().next().unwrap_or(""), p.show(ty, &g)) };
                Some(obj(vec![("contents", obj(vec![("kind", s("markdown")), ("value", s(format!("```wasurena\n{}\n```", m)))])), ("range", range(t, e.span))])) }
            _ => None,
        }
    }
    /// Handles one message and returns what to send.
    pub fn handle(&mut self, m: &Json) -> Vec<Json> {
        let method = m.get("method").and_then(Json::str).unwrap_or(""); let none = Json::Obj(vec![]); let q = m.get("params").unwrap_or(&none); let doc = q.get("textDocument"); let path = doc.and_then(|d| d.get("uri")).and_then(Json::str).map(path_of).unwrap_or_default();
        let answer = |r: Json| vec![obj(vec![("jsonrpc", s("2.0")), ("id", m.get("id").cloned().unwrap_or(Json::Null)), ("result", r)])];
        match method {
            "initialize" => answer(obj(vec![("capabilities", obj(vec![("textDocumentSync", obj(vec![("openClose", Json::Bool(true)), ("change", Json::Int(1)), ("save", Json::Bool(true))])), ("hoverProvider", Json::Bool(true)), ("definitionProvider", Json::Bool(true)), ("documentSymbolProvider", Json::Bool(true)), ("documentFormattingProvider", Json::Bool(true)), ("codeActionProvider", Json::Bool(true))])), ("serverInfo", obj(vec![("name", s("wasurena")), ("version", s(env!("CARGO_PKG_VERSION")))]))])),
            "shutdown" => { self.stopped = true; answer(Json::Null) }
            "textDocument/didOpen" => { if let Some(t) = doc.and_then(|d| d.get("text")).and_then(Json::str) { self.docs.insert(path.clone(), t.into()); } vec![self.problems(&path, true)] }
            "textDocument/didChange" => { if let Some(Json::List(l)) = q.get("contentChanges") { if let Some(t) = l.last().and_then(|c| c.get("text")).and_then(Json::str) { self.docs.insert(path.clone(), t.into()); } } vec![self.problems(&path, false)] }
            "textDocument/didSave" => vec![self.problems(&path, true)], "textDocument/didClose" => { self.docs.remove(&path); vec![self.problems(&path, false)] }
            _ if m.get("id").is_none() => vec![],
            "textDocument/formatting" | "textDocument/codeAction" | "textDocument/documentSymbol" | "textDocument/hover" | "textDocument/definition" => answer(self.ask(method, q).unwrap_or(Json::Null)),
            _ => vec![obj(vec![("jsonrpc", s("2.0")), ("id", m.get("id").cloned().unwrap()), ("error", obj(vec![("code", Json::Int(-32601)), ("message", s(format!("{} is not supported", method)))]))])],
        }
    }
}
pub fn serve(mut i: impl BufRead, mut o: impl Write) -> i32 {
    let mut l = Lsp::default();
    loop {
        let mut len = None; loop { let mut h = String::new(); match i.read_line(&mut h) { Ok(n) if n > 0 => {} _ => return 1 } let h = h.trim(); if h.is_empty() { break } if let Some((k, v)) = h.split_once(':') { if k.eq_ignore_ascii_case("content-length") { len = v.trim().parse::<usize>().ok() } } }
        let Some(n) = len.filter(|n| *n < 1 << 28) else { return 1 }; let mut b = vec![0; n]; if i.read_exact(&mut b).is_err() { return 1 } let Ok(m) = json::parse(&String::from_utf8_lossy(&b)) else { continue };
        if m.get("method").and_then(Json::str) == Some("exit") { return !l.stopped as i32 }
        for r in l.handle(&m) { let r = r.to_string(); if write!(o, "Content-Length: {}\r\n\r\n{}", r.len(), r).and_then(|_| o.flush()).is_err() { return 1 } }
    }
}
