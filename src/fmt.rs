//! The canonical layout. There are no options.
use crate::{ast::*, diag::*, lexer::Comment};
const WIDTH: usize = 100;
struct Fmt<'a> { src: &'a str, cs: &'a [Comment], next: usize }
pub fn format(src: &str, items: &[Item], comments: &[Comment]) -> String {
    let mut f = Fmt { src, cs: comments, next: 0 }; let mut o = String::new(); let mut prev: Option<&Item> = None;
    for it in items {
        let s = it.span(); let lead = f.lead(s.start, 0);
        let tight = matches!((prev, it), (Some(Item::Use(..)), Item::Use(..)) | (Some(Item::Const(..)), Item::Const(..))) && !f.blank(s.start) && lead.is_empty();
        if prev.is_some() && !tight { o.push('\n') } o += &lead; o += &f.item(it); o += &f.trail(s.end); o.push('\n'); prev = Some(it);
    }
    let rest = f.lead(u32::MAX, 0); if !rest.is_empty() && !o.is_empty() { o.push('\n') } o += &rest; o
}
pub fn function(s: &Sources, d: &FnDecl) -> String { Fmt { src: &s.files[d.span.file as usize].1, cs: &[], next: 0 }.func(d) + "\n" }
pub fn type_decl(s: &Sources, d: &TypeDecl) -> String { Fmt { src: &s.files[d.span.file as usize].1, cs: &[], next: 0 }.tydecl(d) + "\n" }
fn pad(n: usize) -> String { "  ".repeat(n) }
/// Moves every line but the first one level deeper. Text literals never contain line breaks, so this is safe.
fn deeper(s: &str) -> String { s.replace('\n', "\n  ") }
impl Fmt<'_> {
    fn blank(&self, at: u32) -> bool { self.src[..at as usize].trim_end_matches([' ', '\t']).ends_with("\n\n") || self.src[..at as usize].trim_end_matches([' ', '\t']).ends_with("\n\r\n") }
    /// Comments that stand before `at`, each on its own line.
    fn lead(&mut self, at: u32, ind: usize) -> String { let mut o = String::new(); while let Some(c) = self.cs.get(self.next).filter(|c| c.span.start < at) { if !o.is_empty() && self.blank(c.span.start) { o.push('\n') } o += &pad(ind); o += &c.text; o.push('\n'); self.next += 1 } if !o.is_empty() && ind == 0 && at != u32::MAX && self.blank(at) { o.push('\n') } o }
    fn trail(&mut self, end: u32) -> String { match self.cs.get(self.next) { Some(c) if c.span.start >= end && !c.own_line && !self.src[end as usize..c.span.start as usize].contains('\n') && self.src[end as usize..c.span.start as usize].trim_matches([' ', ',', ';', '\t']).is_empty() => { self.next += 1; format!(" {}", c.text) } _ => String::new() } }
    fn text(&self, s: Span) -> &str { &self.src[s.start as usize..s.end as usize] }
    fn item(&mut self, i: &Item) -> String {
        match i { Item::Use(n, _) => format!("use {}", n.text), Item::Const(n, t, e, _) => format!("const {}: {} = {}", n.text, self.ty(t), self.expr(e, 0, 0)), Item::Type(t) => self.tydecl(t), Item::Fn(f) => self.func(f),
            Item::Test(_, n, w, b, _) => { let n = self.text(*n).to_string(); let w = w.as_ref().map(|w| format!(" with {}", self.expr(w, 0, 0))).unwrap_or_default(); format!("test {}{} {}", n, w, self.block(b, 0)) } }
    }
    fn generics(g: &[Name]) -> String { if g.is_empty() { String::new() } else { format!("<{}>", g.iter().map(|g| g.text.clone()).collect::<Vec<_>>().join(", ")) } }
    fn tydecl(&mut self, t: &TypeDecl) -> String {
        let head = format!("type {}{} =", t.name.text, Self::generics(&t.generics)); let fld = |s: &Self, f: &[(Name, TypeExpr)]| f.iter().map(|(n, t)| format!("{}: {}", n.text, s.ty(t))).collect::<Vec<_>>();
        let commented = self.cs.get(self.next).is_some_and(|c| c.span.start < t.span.end);
        let b = match &t.body {
            TypeBody::Record(f) => { let v = fld(self, f); let one = format!(" {{ {} }}", v.join(", ")); if !commented && head.len() + one.len() <= WIDTH { if v.is_empty() { " {}".into() } else { one } } else { let mut o = " {\n".to_string(); for ((n, ty), s) in f.iter().zip(v) { o += &self.lead(n.span.start, 1); o += &format!("  {},", s); o += &self.trail(ty.span().end); o.push('\n') } o + "}" } }
            TypeBody::Sum(vs) => { let one: Vec<String> = vs.iter().map(|v| if v.fields.is_empty() { v.name.text.clone() } else { format!("{}({})", v.name.text, fld(self, &v.fields).join(", ")) }).collect(); let flat = format!(" {}", one.join(" | ")); if !commented && head.len() + flat.len() <= WIDTH { flat } else { let mut o = String::new(); for (v, s) in vs.iter().zip(one) { o.push('\n'); o += &self.lead(v.name.span.start, 1); o += &format!("  | {}", s); let end = v.fields.last().map_or(v.name.span.end, |f| f.1.span().end); let end = if v.fields.is_empty() { end } else { end + self.src[end as usize..].find(')').map_or(0, |i| i as u32 + 1) }; o += &self.trail(end) } o } }
        };
        head + &b + &t.inv.as_ref().map(|e| format!(" where {}", self.expr(e, 0, 0))).unwrap_or_default()
    }
    fn func(&mut self, f: &FnDecl) -> String {
        let ps: Vec<String> = f.params.iter().map(|p| format!("{}{}: {}", if p.unlabeled { "_ " } else { "" }, p.name.text, self.ty(&p.ty))).collect();
        let Some(b) = &f.body else { return self.text(f.span).into() };
        if f.sig == f.name.span { return format!("const {}: {} = {}", f.name.text, f.ret.as_ref().map(|t| self.ty(t)).unwrap_or_default(), b.last.as_ref().map(|e| self.expr(e, 0, 0)).unwrap_or_default()) }
        let tail = format!("{}{}", f.ret.as_ref().map(|t| format!(" -> {}", self.ty(t))).unwrap_or_default(), if f.uses.is_empty() { String::new() } else { format!(" uses {}", f.uses.iter().map(|u| u.text.clone()).collect::<Vec<_>>().join(", ")) });
        let mut s = format!("fn {}{}", f.name.text, Self::generics(&f.generics)); let flat = format!("({})", ps.join(", ")); s += &if s.len() + flat.len() + tail.len() + 2 <= WIDTH { flat } else { format!("(\n{})", ps.iter().map(|p| format!("  {},\n", p)).collect::<String>()) }; s += &tail;
        for (k, v) in [("requires", &f.requires), ("ensures", &f.ensures)] { for e in v { let x = self.cond(e, 1); s += &format!("\n  {} {}", k, x) } }
        s += if f.requires.is_empty() && f.ensures.is_empty() { " " } else { "\n" }; s + &self.block(b, 0)
    }
    fn path(p: &Path) -> String { match &p.module { Some(m) => format!("{}.{}", m, p.name), None => p.name.clone() } }
    #[allow(clippy::only_used_in_recursion)]
    fn ty(&self, t: &TypeExpr) -> String { let l = |v: &[TypeExpr]| v.iter().map(|t| self.ty(t)).collect::<Vec<_>>().join(", "); match t { TypeExpr::Path(p, a) if a.is_empty() => Self::path(p), TypeExpr::Path(p, a) => format!("{}<{}>", Self::path(p), l(a)), TypeExpr::Tuple(v, _) => format!("({})", l(v)), TypeExpr::Fn(a, r, u, _) => format!("fn({}) -> {}{}", l(a), self.ty(r), if u.is_empty() { String::new() } else { format!(" uses {}", u.iter().map(|u| u.text.clone()).collect::<Vec<_>>().join(", ")) }) } }
    fn block(&mut self, b: &Block, ind: usize) -> String {
        let end = b.span.end - 1; if b.stmts.is_empty() && b.last.is_none() && self.cs.get(self.next).is_none_or(|c| c.span.start >= end) { return "{}".into() }
        let mut o = "{\n".to_string(); let mut first = true;
        let mut put = |f: &mut Self, sp: Span, r: &mut dyn FnMut(&mut Self) -> String| { let start = f.cs.get(f.next).filter(|c| c.span.start < sp.start).map_or(sp.start, |c| c.span.start); if !first && f.blank(start) { o.push('\n') } first = false; let had = f.next; o += &f.lead(sp.start, ind + 1); if f.next > had && f.blank(sp.start) { o.push('\n') } o += &pad(ind + 1); o += &r(f); o += &f.trail(sp.end); o.push('\n') };
        for s in &b.stmts { put(self, s.span, &mut |f| f.stmt(s, ind + 1)) } if let Some(l) = &b.last { put(self, l.span, &mut |f| f.expr(l, ind + 1, 0)) }
        o += &self.lead(end, ind + 1); o + &pad(ind) + "}"
    }
    /// `{ expr }` on one line, if the block is just that.
    fn inline(&mut self, b: &Block) -> Option<String> { if self.cs.get(self.next).is_some_and(|c| c.span.start < b.span.end) { return None } if b.stmts.is_empty() { let Some(l) = &b.last else { return Some("{}".into()) }; let s = self.expr(l, 0, 0); return if s.contains('\n') { None } else { Some(format!("{{ {} }}", s)) } } if let ([s], None) = (b.stmts.as_slice(), &b.last) { if matches!(s.kind, SK::Assign(..)) { let s = self.stmt(s, 0); if !s.contains('\n') { return Some(format!("{{ {} }}", s)) } } } None }
    fn cond(&mut self, e: &Expr, ind: usize) -> String { let mut rec = false; crate::compile::walk(e, &mut |x| if matches!(x.kind, EK::Record(..)) { rec = true }); let s = self.expr(e, ind, 0); if rec { format!("({})", s) } else { s } }
    fn stmt(&mut self, s: &Stmt, ind: usize) -> String {
        let an = |f: &Self, t: &Option<TypeExpr>| t.as_ref().map(|t| format!(": {}", f.ty(t))).unwrap_or_default();
        match &s.kind {
            SK::Let(p, t, e) => format!("let {}{} = {}", self.pat(p), an(self, t), self.expr(e, ind, 0)), SK::Var(_, n, t, e) => format!("var {}{} = {}", n.text, an(self, t), self.expr(e, ind, 0)),
            SK::Assign(_, n, segs, op, v) => { let mut l = n.text.clone(); for g in segs { match g { Seg::Field(f) => { l.push('.'); l += &f.text } Seg::Index(e) => l += &format!("[{}]", self.expr(e, ind, 0)) } } match (op, &v.kind) { (Some(o), EK::Bin(_, _, r)) => format!("{} {}= {}", l, o.sym(), self.expr(r, ind, 0)), _ => format!("{} = {}", l, self.expr(v, ind, 0)) } }
            SK::Expr(e) => self.expr(e, ind, 0), SK::Assert(e) => format!("assert {}", self.expr(e, ind, 0)),
            SK::While(c, inv, b) => { let c = self.cond(c, ind); let i: String = inv.iter().map(|i| format!("\n{}invariant {}", pad(ind + 1), self.cond(i, ind + 1))).collect(); let sep = if i.is_empty() { " ".to_string() } else { format!("\n{}", pad(ind)) }; format!("while {}{}{}{}", c, i, sep, self.block(b, ind)) }
            SK::For(p, e, b) => format!("for {} in {} {}", self.pat(p), self.cond(e, ind), self.block(b, ind)),
        }
    }
    fn pat(&self, p: &Pat) -> String {
        let l = |v: &[Pat]| v.iter().map(|p| self.pat(p)).collect::<Vec<_>>().join(", ");
        match &p.kind { PK::Wild => "_".into(), PK::Bind(n) => n.clone(), PK::Int(i) => i.to_string(), PK::Bool(b) => b.to_string(), PK::Str(_) => self.text(p.span).trim().into(), PK::Tuple(v) => format!("({})", l(v)), PK::Ctor(q, v) => if v.is_empty() { Self::path(q) } else { format!("{}({})", Self::path(q), l(v)) },
            PK::Record(q, f, open) => { let mut v: Vec<String> = f.iter().map(|(n, p)| match p { Some(Pat { kind: PK::Bind(b), .. }) if *b == n.text => b.clone(), Some(p) => format!("{}: {}", n.text, self.pat(p)), None => n.text.clone() }).collect(); if *open { v.push("..".into()) } format!("{} {{ {} }}", Self::path(q), v.join(", ")) }
            PK::List(v, r) => { let mut v: Vec<String> = v.iter().map(|p| self.pat(p)).collect(); if let Some(r) = r { v.push(format!("..{}", r.as_ref().map_or("", |r| &r.1.text))) } format!("[{}]", v.join(", ")) } }
    }
    fn items(&mut self, open: &str, v: Vec<String>, close: &str, ind: usize) -> String {
        let sp = if open.ends_with('{') && !v.is_empty() { " " } else { "" }; let flat = format!("{}{}{}{}{}", open, sp, v.join(", "), sp, close); let n = v.len(); let first = flat.lines().next().unwrap_or("").chars().count();
        // A last argument that is a block may hang; anything else that does not fit goes one per line.
        let hang = n > 0 && v[..n - 1].iter().all(|s| !s.contains('\n')) && v[n - 1].contains('\n') && v[n - 1].ends_with('}') && open.ends_with('('); if ind * 2 + first <= WIDTH && (hang || !flat.contains('\n')) { return flat }
        let p = pad(ind + 1); format!("{}\n{}{}{}", open, v.iter().map(|s| format!("{}{},\n", p, deeper(s))).collect::<String>(), pad(ind), close)
    }
    fn args(&mut self, a: &[Arg], ind: usize) -> String { let v = a.iter().map(|a| { let e = self.expr(&a.e, ind, 0); match &a.label { Some(l) => format!("{}: {}", l.text, e), None => e } }).collect(); self.items("(", v, ")", ind) }
    /// `min` is the binding strength that the context needs; weaker expressions get parentheses.
    fn expr(&mut self, e: &Expr, ind: usize, min: u8) -> String {
        let (p, s) = match &e.kind {
            EK::Int(_) | EK::Float(_) => { let t = self.text(e.span).replace(' ', ""); (if t.starts_with('-') { 7 } else { 9 }, t.trim_matches(['(', ')']).to_string()) } EK::Str(_) => (9, self.text(e.span).trim_start_matches('(').trim_end_matches(')').trim().to_string()), EK::Bool(b) => (9, b.to_string()), EK::Unit => (9, "()".into()), EK::Var(n) => (9, n.clone()),
            EK::List(v) => { let v = v.iter().map(|x| self.expr(x, ind, 0)).collect(); (9, self.items("[", v, "]", ind)) } EK::Tuple(v) => { let v = v.iter().map(|x| self.expr(x, ind, 0)).collect(); (9, self.items("(", v, ")", ind)) }
            EK::Record(q, b, fs) => { let mut parts: Vec<(u32, String)> = vec![]; if let Some(b) = b { parts.push((b.span.start, format!("..{}", self.expr(b, ind, 0)))) } for (n, x) in fs { let short = matches!(&x.kind, EK::Var(v) if *v == n.text) && x.span == n.span; let s = if short { n.text.clone() } else { format!("{}: {}", n.text, self.expr(x, ind, 0)) }; parts.push((n.span.start, s)) } parts.sort_by_key(|p| p.0); (9, self.items(&format!("{} {{", Self::path(q)), parts.into_iter().map(|p| p.1).collect(), "}", ind)) }
            EK::Call(f, a) => { let f = self.expr(f, ind, 8); (8, f + &self.args(a, ind)) }
            EK::Method(..) | EK::Field(..) => {
                let mut links = vec![]; let mut cur = e; loop { match &cur.kind { EK::Method(r, n, a) => { links.push((n, Some(a))); cur = r } EK::Field(r, n) => { links.push((n, None)); cur = r } _ => break } } links.reverse(); let head = self.expr(cur, ind, 8);
                let parts: Vec<String> = links.into_iter().map(|(n, a)| format!(".{}{}", n.text, a.map(|a| self.args(a, ind)).unwrap_or_default())).collect(); let flat = format!("{}{}", head, parts.concat());
                let calls = parts.iter().filter(|p| p.ends_with(')')).count(); if calls > 1 && ind * 2 + flat.lines().map(|l| l.chars().count()).max().unwrap_or(0) > WIDTH { (8, format!("{}{}", head, parts.iter().map(|p| format!("\n{}{}", pad(ind + 1), deeper(p))).collect::<String>())) } else { (8, flat) } }
            EK::Index(b, i) => (8, format!("{}[{}]", self.expr(b, ind, 8), self.expr(i, ind, 0))), EK::Try(x) => (8, format!("{}?", self.expr(x, ind, 8))), EK::Neg(x) => (7, format!("-{}", self.expr(x, ind, 8))), EK::Not(x) => (7, format!("!{}", self.expr(x, ind, 7))),
            EK::Bin(o, a, b) => { let p = o.prec(); let l = self.expr(a, ind, if p == 3 { 4 } else { p }); (p, format!("{} {} {}", l, o.sym(), self.expr(b, ind, p + 1))) } EK::Range(a, b) => (4, format!("{}..{}", self.expr(a, ind, 5), self.expr(b, ind, 5))),
            EK::If(c, t, f) => { let c = self.cond(c, ind); let keep = self.next;
                let one = (|| { let a = self.inline(t)?; Some(match f { None => format!("if {} {}", c, a), Some(f) => match &f.kind { EK::Block(b) => format!("if {} {} else {}", c, a, self.inline(b)?), _ => return None } }) })().filter(|s| ind * 2 + s.chars().count() <= 80);
                (0, one.unwrap_or_else(|| { self.next = keep; let mut s = format!("if {} {}", c, self.block(t, ind)); if let Some(f) = f { s += " else "; s += &match &f.kind { EK::Block(b) => self.block(b, ind), EK::If(..) => { let mut r = self.expr(f, ind, 0); if !r.contains('\n') { if let EK::If(c, t, g) = &f.kind { r = format!("if {} {}", self.cond(c, ind), self.block(t, ind)); if let Some(g) = g { if let EK::Block(b) = &g.kind { r += &format!(" else {}", self.block(b, ind)) } } } } r } _ => self.expr(f, ind, 0) } } s })) }
            EK::Block(b) => (0, self.block(b, ind)),
            EK::Match(x, arms) => { let mut o = format!("match {} {{\n", self.cond(x, ind)); for a in arms { o += &self.lead(a.pat.span.start, ind + 1); let g = a.guard.as_ref().map(|g| format!(" if {}", self.expr(g, ind + 1, 0))).unwrap_or_default(); let b = self.expr(&a.body, ind + 1, 0); o += &format!("{}{}{} => {}", pad(ind + 1), self.pat(&a.pat), g, b); o += &self.trail(a.body.span.end); o.push('\n') } o += &self.lead(e.span.end - 1, ind + 1); (0, o + &pad(ind) + "}") }
            EK::Lambda(ps, b) => {
                let hidden = ps.iter().filter(|p| p.0.text.starts_with('$')).count(); let mut pats = vec![]; let mut bare = None;
                if let (true, EK::Block(k)) = (hidden > 0, &b.kind) { for s in &k.stmts[..hidden] { if let SK::Let(p, ..) = &s.kind { pats.push(self.pat(p)) } } bare = Some(if self.src.as_bytes()[k.span.start as usize] != b'{' || k.stmts.len() > hidden || k.last.is_none() { k.last.clone().filter(|_| k.stmts.len() == hidden).map_or_else(|| Expr { kind: EK::Block(Block { stmts: k.stmts[hidden..].to_vec(), last: k.last.clone(), span: k.span }), ..(**b).clone() }, |l| *l) } else { Expr { kind: EK::Block(Block { stmts: vec![], last: k.last.clone(), span: k.span }), ..(**b).clone() } }) }
                let b = bare.as_ref().unwrap_or(b); let mut pats = pats.into_iter();
                let ps: Vec<String> = ps.iter().map(|(n, t)| { let n = if n.text.starts_with('$') { pats.next().unwrap() } else { n.text.clone() }; match t { Some(t) => format!("{}: {}", n, self.ty(t)), None => n } }).collect(); let keep = self.next; let body = match &b.kind { EK::Block(b) => self.inline(b).filter(|s| s.len() < 60).unwrap_or_else(|| { self.next = keep; self.block(b, ind) }), _ => self.expr(b, ind, 0) }; (0, format!("|{}| {}", ps.join(", "), body)) }
            EK::Return(v) => (0, match v { Some(v) => format!("return {}", self.expr(v, ind, 0)), None => "return".into() }), EK::Break => (9, "break".into()), EK::Continue => (9, "continue".into()),
        };
        if p < min { format!("({})", s) } else { s }
    }
}
