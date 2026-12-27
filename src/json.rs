//! A small JSON reader and writer. Integers stay exact (`i64`).
use std::fmt::Write;
#[derive(Clone, Debug, PartialEq)]
pub enum Json { Null, Bool(bool), Int(i64), Num(f64), Str(String), List(Vec<Json>), Obj(Vec<(String, Json)>) }
impl Json {
    pub fn get(&self, k: &str) -> Option<&Json> { if let Json::Obj(o) = self { o.iter().find(|(n, _)| n == k).map(|(_, v)| v) } else { None } }
    pub fn str(&self) -> Option<&str> { if let Json::Str(s) = self { Some(s) } else { None } }
    pub fn int(&self) -> Option<i64> { if let Json::Int(s) = self { Some(*s) } else { None } }
    pub fn write(&self, o: &mut String) {
        match self {
            Json::Null => o.push_str("null"),
            Json::Bool(b) => { let _ = write!(o, "{}", b); }
            Json::Int(i) => { let _ = write!(o, "{}", i); }
            Json::Num(f) if f.is_finite() => { let _ = write!(o, "{:?}", f); }
            Json::Num(_) => o.push_str("null"),
            Json::Str(s) => quote(s, o),
            Json::List(l) => { o.push('['); for (i, x) in l.iter().enumerate() { if i > 0 { o.push(',') } x.write(o) } o.push(']') }
            Json::Obj(l) => { o.push('{'); for (i, (k, x)) in l.iter().enumerate() { if i > 0 { o.push(',') } quote(k, o); o.push(':'); x.write(o) } o.push('}') }
        }
    }
}
impl std::fmt::Display for Json { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { let mut s = String::new(); self.write(&mut s); f.write_str(&s) } }
pub fn quote(s: &str, o: &mut String) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"), '\n' => o.push_str("\\n"), '\r' => o.push_str("\\r"), '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => { let _ = write!(o, "\\u{:04x}", c as u32); }
            c => o.push(c),
        }
    }
    o.push('"');
}
pub fn parse(s: &str) -> Result<Json, String> {
    let mut p = P { b: s.as_bytes(), s, i: 0 };
    let v = p.value(0)?;
    p.ws();
    if p.i < p.b.len() { return Err(p.err("unexpected text after the value")); }
    Ok(v)
}
struct P<'a> { b: &'a [u8], s: &'a str, i: usize }
impl P<'_> {
    fn err(&self, m: &str) -> String { format!("invalid JSON at byte {}: {}", self.i, m) }
    fn ws(&mut self) { while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') { self.i += 1 } }
    fn peek(&self) -> u8 { *self.b.get(self.i).unwrap_or(&0) }
    fn value(&mut self, d: usize) -> Result<Json, String> {
        if d > 500 { return Err(self.err("nested too deeply")); }
        self.ws();
        match self.peek() {
            b'{' => {
                self.i += 1; let mut o: Vec<(String, Json)> = vec![]; self.ws();
                if self.peek() == b'}' { self.i += 1; return Ok(Json::Obj(o)); }
                loop {
                    self.ws(); if self.peek() != b'"' { return Err(self.err("expected a string key")); }
                    let k = self.string()?; self.ws();
                    if self.peek() != b':' { return Err(self.err("expected `:`")); }
                    self.i += 1; let v = self.value(d + 1)?; o.push((k, v)); self.ws();
                    match self.peek() { b',' => self.i += 1, b'}' => { self.i += 1; return Ok(Json::Obj(o)) } _ => return Err(self.err("expected `,` or `}`")) }
                }
            }
            b'[' => {
                self.i += 1; let mut o = vec![]; self.ws();
                if self.peek() == b']' { self.i += 1; return Ok(Json::List(o)); }
                loop {
                    o.push(self.value(d + 1)?); self.ws();
                    match self.peek() { b',' => self.i += 1, b']' => { self.i += 1; return Ok(Json::List(o)) } _ => return Err(self.err("expected `,` or `]`")) }
                }
            }
            b'"' => Ok(Json::Str(self.string()?)),
            b't' if self.s[self.i..].starts_with("true") => { self.i += 4; Ok(Json::Bool(true)) }
            b'f' if self.s[self.i..].starts_with("false") => { self.i += 5; Ok(Json::Bool(false)) }
            b'n' if self.s[self.i..].starts_with("null") => { self.i += 4; Ok(Json::Null) }
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err(self.err("expected a value")),
        }
    }
    fn digits(&mut self) -> usize { let s = self.i; while self.peek().is_ascii_digit() { self.i += 1 } self.i - s }
    fn number(&mut self) -> Result<Json, String> {
        let st = self.i; let mut fl = false;
        if self.peek() == b'-' { self.i += 1 }
        let z = self.peek() == b'0';
        let n = self.digits();
        if n == 0 || (z && n > 1) { return Err(self.err("malformed number")); }
        if self.peek() == b'.' { fl = true; self.i += 1; if self.digits() == 0 { return Err(self.err("malformed number")); } }
        if matches!(self.peek(), b'e' | b'E') { fl = true; self.i += 1; if matches!(self.peek(), b'+' | b'-') { self.i += 1 } if self.digits() == 0 { return Err(self.err("malformed number")); } }
        let t = &self.s[st..self.i];
        if !fl { if let Ok(i) = t.parse() { return Ok(Json::Int(i)); } }
        match t.parse::<f64>() { Ok(f) if f.is_finite() => Ok(Json::Num(f)), _ => Err(self.err("number out of range")) }
    }
    fn hex(&mut self) -> Result<u32, String> {
        let h = self.b.get(self.i..self.i + 4).filter(|h| h.iter().all(|c| c.is_ascii_hexdigit())).ok_or_else(|| self.err("bad \\u escape"))?;
        let v = u32::from_str_radix(std::str::from_utf8(h).unwrap(), 16).unwrap(); self.i += 4; Ok(v)
    }
    fn string(&mut self) -> Result<String, String> {
        self.i += 1; let mut o = String::new();
        loop {
            let st = self.i;
            while self.i < self.b.len() && self.b[self.i] != b'"' && self.b[self.i] != b'\\' && self.b[self.i] >= 0x20 { self.i += 1 }
            o.push_str(&self.s[st..self.i]);
            match self.b.get(self.i) {
                Some(b'"') => { self.i += 1; return Ok(o) }
                Some(b'\\') => {
                    self.i += 1; let c = self.peek(); self.i += 1;
                    match c {
                        b'n' => o.push('\n'), b't' => o.push('\t'), b'r' => o.push('\r'), b'b' => o.push('\u{8}'), b'f' => o.push('\u{c}'),
                        b'"' | b'\\' | b'/' => o.push(c as char),
                        b'u' => {
                            let mut u = self.hex()?;
                            if (0xD800..0xDC00).contains(&u) {
                                if self.b.get(self.i..self.i + 2) != Some(b"\\u") { return Err(self.err("lone surrogate")); }
                                self.i += 2; let l = self.hex()?;
                                if !(0xDC00..0xE000).contains(&l) { return Err(self.err("lone surrogate")); }
                                u = 0x10000 + ((u - 0xD800) << 10) + (l - 0xDC00);
                            }
                            o.push(char::from_u32(u).ok_or_else(|| self.err("lone surrogate"))?)
                        }
                        _ => return Err(self.err("bad escape")),
                    }
                }
                _ => return Err(self.err("unterminated string")),
            }
        }
    }
}
