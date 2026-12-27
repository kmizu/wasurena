//! Diagnostics. Every diagnostic has a stable code, and many carry a machine-applicable fix.
use crate::json::Json;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub struct Span { pub file: u16, pub start: u32, pub end: u32 }
impl Span {
    pub fn to(self, o: Span) -> Span { Span { file: self.file, start: self.start.min(o.start), end: self.end.max(o.end) } }
    pub fn at_start(self) -> Span { Span { end: self.start, ..self } }
    pub fn at_end(self) -> Span { Span { start: self.end, ..self } }
}

#[derive(Clone, Debug)]
pub struct Edit { pub span: Span, pub text: String }

#[derive(Clone, Debug)]
pub struct Diag { pub code: &'static str, pub span: Span, pub msg: String, pub help: Option<String>, pub fix: Vec<Edit> }
impl Diag {
    pub fn new(code: &'static str, span: Span, msg: impl Into<String>) -> Diag { Diag { code, span, msg: msg.into(), help: None, fix: vec![] } }
    pub fn help(mut self, h: impl Into<String>) -> Diag { self.help = Some(h.into()); self }
    pub fn fix(mut self, span: Span, text: impl Into<String>) -> Diag { self.fix.push(Edit { span, text: text.into() }); self }
}

#[derive(Clone, Debug, Default)]
pub struct Sources { pub files: Vec<(String, String)> }
impl Sources {
    pub fn text(&self, s: Span) -> &str { &self.files[s.file as usize].1[s.start as usize..s.end as usize] }
    pub fn line_col(&self, s: Span) -> (usize, usize) {
        let t = &self.files[s.file as usize].1;
        let pos = (s.start as usize).min(t.len());
        let before = &t[..pos];
        let ls = before.rfind('\n').map_or(0, |i| i + 1);
        (before.matches('\n').count() + 1, before[ls..].chars().count() + 1)
    }
    pub fn loc(&self, s: Span) -> String {
        let (l, c) = self.line_col(s);
        format!("{}:{}:{}", self.files[s.file as usize].0, l, c)
    }
    pub fn render(&self, d: &Diag) -> String {
        let mut o = format!("error[{}]: {}\n  --> {}\n", d.code, d.msg, self.loc(d.span));
        o += &self.snippet(d.span);
        if let Some(h) = &d.help { o += &format!("  help: {}\n", h); }
        if !d.fix.is_empty() { o += "  fix: available, run `wasurena fix`\n"; }
        o
    }
    pub fn snippet(&self, s: Span) -> String {
        let (l, c) = self.line_col(s);
        let line = self.files[s.file as usize].1.lines().nth(l - 1).unwrap_or("");
        let width = line.chars().count() + 1 - c.min(line.chars().count() + 1);
        let n = self.text(s).chars().count().clamp(1, width.max(1));
        format!("{:>5} | {}\n      | {}{}\n", l, line, " ".repeat(c - 1), "^".repeat(n))
    }
    pub fn loc_json(&self, s: Span) -> Vec<(String, Json)> {
        let (l, c) = self.line_col(s);
        vec![("file".into(), Json::Str(self.files[s.file as usize].0.clone())), ("line".into(), Json::Int(l as i64)), ("column".into(), Json::Int(c as i64)),
             ("start".into(), Json::Int(s.start as i64)), ("end".into(), Json::Int(s.end as i64))]
    }
    pub fn json(&self, d: &Diag) -> Json {
        let mut o = vec![("code".to_string(), Json::Str(d.code.into())), ("message".into(), Json::Str(d.msg.clone()))];
        o.extend(self.loc_json(d.span));
        if let Some(h) = &d.help { o.push(("help".into(), Json::Str(h.clone()))); }
        if !d.fix.is_empty() {
            o.push(("fix".into(), Json::List(d.fix.iter().map(|e| {
                let mut v = self.loc_json(e.span);
                v.push(("replacement".into(), Json::Str(e.text.clone())));
                Json::Obj(v)
            }).collect())));
        }
        Json::Obj(o)
    }
}
