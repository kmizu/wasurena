use crate::diag::{Diag, Span};
#[derive(Clone, Debug, PartialEq)]
pub enum Tok { Ident(String), Int(i64), Float(f64), Str(Vec<StrTok>), Sym(&'static str), Eof }
#[derive(Clone, Debug, PartialEq)]
pub enum StrTok { Lit(String), Toks(Vec<Token>) }
#[derive(Clone, Debug, PartialEq)]
pub struct Token { pub tok: Tok, pub span: Span, pub nl: bool }
#[derive(Clone, Debug)]
pub struct Comment { pub span: Span, pub text: String, pub own_line: bool }

pub const KEYWORDS: &[&str] = &["fn", "let", "var", "if", "else", "match", "for", "in", "while", "return", "break", "continue", "type", "const", "test",
    "requires", "ensures", "invariant", "uses", "use", "true", "false", "with", "assert", "where", "extern"];
const SYMS: &[&str] = &["->", "=>", "==", "!=", "<=", ">=", "&&", "||", "..", "+=", "-=", "*=", "/=", "%=", "(", ")", "{", "}", "[", "]", "<", ">", "+", "-", "*", "/", "%", "=", "!", "?", ".", ",", ":", ";", "|", "_"];

pub struct Lexer<'a> { s: &'a str, i: usize, file: u16, pub diags: Vec<Diag>, pub comments: Vec<Comment> }
impl<'a> Lexer<'a> {
    pub fn new(s: &'a str, file: u16) -> Self { Lexer { s, i: 0, file, diags: vec![], comments: vec![] } }
    fn sp(&self, a: usize) -> Span { Span { file: self.file, start: a as u32, end: self.i as u32 } }
    fn ch(&self) -> char { self.s[self.i..].chars().next().unwrap_or('\0') }
    pub fn lex(&mut self) -> Vec<Token> { self.run(false, 0) }
    /// `nested` lexes the inside of a `{...}` interpolation, up to its closing brace.
    fn run(&mut self, nested: bool, depth: usize) -> Vec<Token> {
        let mut out: Vec<Token> = vec![]; let mut nl = true; let mut braces = 0;
        loop {
            while self.i < self.s.len() {
                let c = self.ch();
                if c == '\n' { if nested { self.diags.push(Diag::new("E002", self.sp(self.i), "a text literal, with its interpolations, must stay on one line").help("give the inner value a name with `let` first")) } nl = true; self.i += 1 } else if c.is_whitespace() { self.i += c.len_utf8() }
                else if self.s[self.i..].starts_with("//") {
                    let a = self.i; self.i = self.s[a..].find('\n').map_or(self.s.len(), |k| a + k);
                    let span = self.sp(a);
                    self.comments.push(Comment { span, text: self.s[a..self.i].trim_end().into(), own_line: nl });
                } else { break }
            }
            let a = self.i;
            if self.i >= self.s.len() { out.push(Token { tok: Tok::Eof, span: self.sp(a), nl: true }); return out; }
            let c = self.ch();
            let tok = if c.is_alphabetic() || (c == '_' && self.s[self.i + 1..].starts_with(|c: char| c.is_alphanumeric() || c == '_')) {
                while { let c = self.ch(); c.is_alphanumeric() || c == '_' } { self.i += self.ch().len_utf8() }
                Tok::Ident(self.s[a..self.i].into())
            } else if c.is_ascii_digit() { self.number(a) }
            else if c == '"' { self.string(depth) }
            else if let Some(s) = SYMS.iter().find(|s| self.s[a..].starts_with(**s)) {
                self.i += s.len();
                if nested { if *s == "{" { braces += 1 } if *s == "}" { if braces == 0 { self.i = a; out.push(Token { tok: Tok::Eof, span: self.sp(a), nl: true }); return out; } braces -= 1 } }
                Tok::Sym(s)
            } else {
                self.i += c.len_utf8();
                self.diags.push(Diag::new("E001", self.sp(a), format!("unexpected character `{}`", c))); continue
            };
            out.push(Token { tok, span: self.sp(a), nl }); nl = false;
        }
    }
    fn number(&mut self, a: usize) -> Tok {
        let b = self.s.as_bytes(); let mut fl = false;
        let dig = |i: &mut usize| while *i < b.len() && (b[*i].is_ascii_digit() || b[*i] == b'_') { *i += 1 };
        dig(&mut self.i);
        if b.get(self.i) == Some(&b'.') && b.get(self.i + 1).is_some_and(|c| c.is_ascii_digit()) { fl = true; self.i += 1; dig(&mut self.i) }
        if matches!(b.get(self.i), Some(b'e' | b'E')) {
            let mut j = self.i + 1; if matches!(b.get(j), Some(b'+' | b'-')) { j += 1 }
            if b.get(j).is_some_and(|c| c.is_ascii_digit()) { fl = true; self.i = j; dig(&mut self.i) }
        }
        let t: String = self.s[a..self.i].chars().filter(|c| *c != '_').collect();
        if fl { match t.parse::<f64>() { Ok(f) if f.is_finite() => Tok::Float(f), _ => { self.diags.push(Diag::new("E001", self.sp(a), "float literal out of range")); Tok::Float(0.0) } } }
        else { t.parse().map(Tok::Int).unwrap_or_else(|_| { self.diags.push(Diag::new("E001", self.sp(a), "integer literal does not fit in 64 bits")); Tok::Int(0) }) }
    }
    fn string(&mut self, depth: usize) -> Tok {
        let a = self.i; self.i += 1; let mut parts = vec![]; let mut lit = String::new();
        loop {
            if self.i >= self.s.len() || self.ch() == '\n' {
                self.diags.push(Diag::new("E002", self.sp(a), "unterminated text literal").help("close it with `\"`; write a line break as \\n")); break
            }
            let c = self.ch(); let p = self.i; self.i += c.len_utf8();
            match c {
                '"' => break,
                '\\' => { let e = self.ch(); self.i += if e == '\0' { 0 } else { e.len_utf8() };
                    match e { 'n' => lit.push('\n'), 't' => lit.push('\t'), 'r' => lit.push('\r'), '"' | '\\' | '{' | '}' => lit.push(e),
                        'u' => {
                            let r = self.s[self.i..].strip_prefix('{').and_then(|r| r.split_once('}')).map(|x| x.0);
                            match r.and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32) {
                                Some(ch) => { lit.push(ch); self.i += r.unwrap().len() + 2 }
                                None => self.diags.push(Diag::new("E002", self.sp(p), "bad unicode escape; write \\u{1F600}")) }
                        }
                        _ => self.diags.push(Diag::new("E002", self.sp(p), "unknown escape; use \\n \\t \\r \\\" \\\\ \\{ \\} or \\u{...}")) } }
                '{' => {
                    if depth > 8 { self.diags.push(Diag::new("E002", self.sp(p), "interpolation nested too deeply")); break }
                    if !lit.is_empty() { parts.push(StrTok::Lit(std::mem::take(&mut lit))) }
                    let t = self.run(true, depth + 1);
                    if self.i >= self.s.len() { self.diags.push(Diag::new("E002", self.sp(p).at_start(), "this `{` in a text literal is never closed").help("write a literal brace as \\{")); break }
                    self.i += 1;
                    parts.push(StrTok::Toks(t));
                }
                _ => lit.push(c),
            }
        }
        if !lit.is_empty() || parts.is_empty() { parts.push(StrTok::Lit(lit)) }
        Tok::Str(parts)
    }
}
