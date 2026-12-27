use crate::{ast::*, diag::*, lexer::*};
pub struct Parser<'a> { t: Vec<Token>, i: usize, pub diags: Vec<Diag>, ids: &'a mut u32, no_rec: bool, depth: u32, prelude: bool }
type R<T> = Result<T, ()>;

pub fn parse(src: &str, file: u16, ids: &mut u32, prelude: bool) -> (Vec<Item>, Vec<Diag>, Vec<Comment>) {
    let mut lx = Lexer::new(src, file);
    let t = lx.lex();
    let mut p = Parser { t, i: 0, diags: std::mem::take(&mut lx.diags), ids, no_rec: false, depth: 0, prelude };
    let mut items = vec![];
    while !p.eof() {
        let start = p.i;
        match p.item() { Ok(i) => items.push(i), Err(()) => {
            if p.i == start { p.i += 1 }
            // Recover at the next declaration that starts a line at brace depth zero, as far as we can tell.
            while !p.eof() && !(p.t[p.i].nl && p.col0(src) && ["fn", "type", "const", "test", "use"].iter().any(|k| p.is(k))) { p.i += 1 }
        } }
    }
    (items, p.diags, lx.comments)
}
impl Parser<'_> {
    fn col0(&self, src: &str) -> bool { let s = self.sp().start as usize; s == 0 || src.as_bytes()[s - 1] == b'\n' }
    fn id(&mut self) -> u32 { *self.ids += 1; *self.ids - 1 }
    fn eof(&self) -> bool { self.t[self.i].tok == Tok::Eof }
    fn sp(&self) -> Span { self.t[self.i].span }
    fn prev(&self) -> Span { self.t[self.i.saturating_sub(1)].span }
    fn is(&self, s: &str) -> bool { self.is_at(0, s) }
    fn is_at(&self, k: usize, s: &str) -> bool { match self.t.get(self.i + k).map(|t| &t.tok) { Some(Tok::Sym(x)) => *x == s, Some(Tok::Ident(x)) => x == s && KEYWORDS.contains(&s), _ => false } }
    fn eat(&mut self, s: &str) -> bool { if self.is(s) { self.i += 1; true } else { false } }
    fn describe(&self) -> String { match &self.t[self.i].tok { Tok::Eof => "the end".into(), Tok::Ident(s) => format!("`{}`", s), Tok::Sym(s) => format!("`{}`", s), Tok::Int(i) => format!("`{}`", i), Tok::Float(f) => format!("`{}`", f), Tok::Str(_) => "a text literal".into() } }
    fn fail<T>(&mut self, m: String) -> R<T> { let s = self.sp(); self.diags.push(Diag::new("E010", s, m)); Err(()) }
    fn need(&mut self, s: &str, ctx: &str) -> R<Span> { if self.is(s) { self.i += 1; Ok(self.prev()) } else { let d = self.describe(); self.fail(format!("expected `{}` {}, found {}", s, ctx, d)) } }
    fn name(&mut self, what: &str) -> R<Name> {
        if let Tok::Ident(s) = &self.t[self.i].tok { if !KEYWORDS.contains(&s.as_str()) { let n = Name { text: s.clone(), span: self.sp() }; self.i += 1; return Ok(n); }
            let s = s.clone(); return self.fail(format!("`{}` is a keyword and cannot be used as {}", s, what)); }
        let d = self.describe(); self.fail(format!("expected {}, found {}", what, d))
    }
    fn cased(&mut self, what: &str, upper: bool) -> R<Name> {
        let n = self.name(what)?;
        if n.text.starts_with(|c: char| c.is_uppercase()) != upper && !self.prelude {
            self.diags.push(Diag::new("E011", n.span, format!("{} must start with {} letter", what, if upper { "an uppercase" } else { "a lowercase" })));
        }
        Ok(n)
    }
    fn list<T>(&mut self, close: &str, mut f: impl FnMut(&mut Self) -> R<T>) -> R<Vec<T>> {
        let mut v = vec![]; let nr = std::mem::replace(&mut self.no_rec, false);
        while !self.is(close) { v.push(f(self)?); if !self.eat(",") { break } }
        self.no_rec = nr;
        self.need(close, "to close the list")?; Ok(v)
    }
    fn deeper(&mut self) -> R<()> { self.depth += 1; if self.depth > 150 { self.fail("this code is nested too deeply".into()) } else { Ok(()) } }

    // ---- declarations
    fn item(&mut self) -> R<Item> {
        let s = self.sp();
        if self.eat("use") { let n = self.cased("a module name", false)?; return Ok(Item::Use(n, s.to(self.prev()))); }
        if self.eat("type") { return self.type_decl(s).map(Item::Type); }
        if self.eat("const") {
            let n = self.name("a constant name")?; self.need(":", "after the constant name")?; let t = self.ty()?; self.need("=", "in the constant")?; let e = self.expr()?;
            return Ok(Item::Const(n, t, e, s.to(self.prev())));
        }
        if self.eat("test") {
            let ns = self.sp();
            let n = match &self.t[self.i].tok { Tok::Str(p) if matches!(p.as_slice(), [StrTok::Lit(_)]) => { let StrTok::Lit(l) = &p[0] else { unreachable!() }; l.clone() } _ => return self.fail("expected a plain text literal as the test name".into()) };
            self.i += 1;
            let w = if self.eat("with") { Some(self.expr()?) } else { None };
            let b = self.block()?; return Ok(Item::Test(n, ns, w, b, s.to(self.prev())));
        }
        if self.is("fn") || (self.prelude && self.is("extern")) { return self.fn_decl(s).map(Item::Fn); }
        let d = self.describe();
        self.fail(format!("expected a declaration (`fn`, `type`, `const`, `test` or `use`), found {}", d))
    }
    fn generics(&mut self) -> R<Vec<Name>> { if self.eat("<") { self.list(">", |p| p.cased("a type parameter", true)) } else { Ok(vec![]) } }
    fn typed(&mut self) -> R<(Name, TypeExpr)> { let n = self.cased("a field name", false)?; self.need(":", "after the field name")?; Ok((n, self.ty()?)) }
    fn type_decl(&mut self, s: Span) -> R<TypeDecl> {
        let name = self.cased("a type name", true)?; let generics = self.generics()?; self.need("=", "in the type declaration")?;
        let body = if self.eat("{") { TypeBody::Record(self.list("}", |p| p.typed())?) } else {
            let mut vs = vec![]; self.eat("|");
            loop { let n = self.cased("a variant name", true)?; let f = if self.is("(") { self.i += 1; self.list(")", |p| p.typed())? } else { vec![] }; vs.push(Variant { name: n, fields: f }); if !self.eat("|") { break } }
            TypeBody::Sum(vs) };
        let inv = if self.eat("where") { Some(self.expr()?) } else { None };
        if let (Some(e), TypeBody::Sum(_)) = (&inv, &body) { self.diags.push(Diag::new("E012", e.span, "`where` is only allowed on record types").help("wrap the value in a record type with one field")) }
        let n = match &body { TypeBody::Record(f) => f.len(), _ => 0 };
        let inv_ids = (0..n).map(|_| self.id()).collect();
        Ok(TypeDecl { name, generics, body, inv, inv_ids, span: s.to(self.prev()) })
    }
    fn effects(&mut self) -> R<Vec<Name>> {
        let mut v = vec![];
        loop { let mut n = self.name("an effect name")?; if self.eat(".") { let m = self.name("an effect name")?; n = Name { text: format!("{}.{}", n.text, m.text), span: n.span.to(m.span) } } v.push(n); if !self.eat(",") { return Ok(v) } }
    }
    fn fn_decl(&mut self, s: Span) -> R<FnDecl> {
        let ext = self.eat("extern"); self.need("fn", "here")?;
        let mut name = self.cased("a function name", false)?;
        if self.prelude && self.eat(".") { let m = self.name("a name")?; name = Name { text: format!("{}.{}", name.text, m.text), span: name.span.to(m.span) } }
        let generics = self.generics()?; self.need("(", "to start the parameters")?;
        let params = self.list(")", |p| { let unlabeled = p.eat("_"); let name = p.cased("a parameter name", false)?; p.need(":", "after the parameter name; every parameter needs a type")?; let ty = p.ty()?; Ok(Param { id: p.id(), name, ty, unlabeled }) })?;
        let ret = if self.eat("->") { Some(self.ty()?) } else { None };
        let (mut uses, mut requires, mut ensures) = (vec![], vec![], vec![]);
        loop {
            if self.eat("uses") { uses.extend(self.effects()?) } else if self.eat("requires") { requires.push(self.cond()?) } else if self.eat("ensures") { ensures.push(self.cond()?) } else { break }
        }
        let sig = s.to(self.prev()); let result_id = self.id();
        let body = if ext { None } else { Some(self.block()?) };
        Ok(FnDecl { name, generics, params, ret, uses, requires, ensures, result_id, body, span: s.to(self.prev()), sig })
    }
    fn ty(&mut self) -> R<TypeExpr> {
        self.deeper()?; let r = self.ty_(); self.depth -= 1; r
    }
    fn ty_(&mut self) -> R<TypeExpr> {
        let s = self.sp();
        if self.eat("fn") {
            self.need("(", "in the function type")?; let a = self.list(")", |p| p.ty())?;
            let r = if self.eat("->") { self.ty()? } else { TypeExpr::Path(Path { module: None, name: "Unit".into(), span: self.prev() }, vec![]) };
            let u = if self.eat("uses") { self.effects()? } else { vec![] };
            return Ok(TypeExpr::Fn(a, Box::new(r), u, s.to(self.prev())));
        }
        if self.eat("(") { let a = self.list(")", |p| p.ty())?; let sp = s.to(self.prev());
            return match a.len() { 0 => Ok(TypeExpr::Path(Path { module: None, name: "Unit".into(), span: sp }, vec![])), 1 => Ok(a.into_iter().next().unwrap()), _ => Ok(TypeExpr::Tuple(a, sp)) }; }
        if self.is("[") { let sp = self.sp(); self.diags.push(Diag::new("E010", sp, "a list type is written `List<T>`")); return Err(()); }
        let p = self.path("a type")?;
        let a = if self.eat("<") { self.list(">", |p| p.ty())? } else { vec![] };
        Ok(TypeExpr::Path(p, a))
    }
    fn path(&mut self, what: &str) -> R<Path> {
        let n = self.name(what)?;
        if self.is(".") { self.i += 1; let m = self.name(what)?; return Ok(Path { module: Some(n.text), name: m.text, span: n.span.to(m.span) }); }
        Ok(Path { module: None, name: n.text, span: n.span })
    }

    // ---- statements
    fn block(&mut self) -> R<Block> {
        let s = self.need("{", "to start a block")?; self.deeper()?;
        let nr = std::mem::replace(&mut self.no_rec, false);
        let mut stmts: Vec<Stmt> = vec![]; let mut semi = false;
        while !self.is("}") {
            if self.eof() { return self.fail("expected `}` to close this block".into()); }
            if !stmts.is_empty() && !semi && !self.t[self.i].nl && !matches!(stmts.last().unwrap().kind, SK::While(..) | SK::For(..)) { let d = self.describe(); return self.fail(format!("expected a new line before {}", d)); }
            stmts.push(self.stmt()?); semi = false;
            while self.eat(";") { semi = true }
        }
        self.i += 1; self.no_rec = nr; self.depth -= 1;
        let last = if matches!(stmts.last(), Some(Stmt { kind: SK::Expr(_), .. })) { let Some(Stmt { kind: SK::Expr(e), .. }) = stmts.pop() else { unreachable!() }; Some(Box::new(e)) } else { None };
        Ok(Block { stmts, last, span: s.to(self.prev()) })
    }
    fn stmt(&mut self) -> R<Stmt> {
        let s = self.sp();
        let kind = if self.eat("let") {
            let p = self.pat()?; let t = if self.eat(":") { Some(self.ty()?) } else { None }; self.need("=", "in `let`")?; SK::Let(p, t, self.expr()?)
        } else if self.eat("var") {
            let n = self.cased("a variable name", false)?; let t = if self.eat(":") { Some(self.ty()?) } else { None }; self.need("=", "in `var`; every variable needs a value")?; SK::Var(self.id(), n, t, self.expr()?)
        } else if self.eat("while") {
            let c = self.cond()?; let mut inv = vec![]; while self.eat("invariant") { inv.push(self.cond()?) } SK::While(c, inv, self.block()?)
        } else if self.eat("for") {
            let p = self.pat()?; self.need("in", "in `for`")?; let e = self.cond()?; SK::For(p, e, self.block()?)
        } else if self.eat("assert") { SK::Assert(self.expr()?) } else {
            let e = self.expr()?;
            let op = [("=", None), ("+=", Some(Bin::Add)), ("-=", Some(Bin::Sub)), ("*=", Some(Bin::Mul)), ("/=", Some(Bin::Div)), ("%=", Some(Bin::Rem))].into_iter().find(|(s, _)| self.is(s));
            if let Some((_, op)) = op {
                self.i += 1; let mut v = self.expr()?;
                if let Some(o) = op { let mut l = e.clone(); self.reid(&mut l); let sp = s.to(v.span); v = Expr { id: self.id(), span: sp, kind: EK::Bin(o, Box::new(l), Box::new(v)) } }
                let mut segs = vec![]; let mut cur = e;
                let root = loop { match cur.kind {
                    EK::Var(n) => break Name { text: n, span: cur.span },
                    EK::Field(b, n) => { segs.push(Seg::Field(n)); cur = *b }
                    EK::Index(b, i) => { segs.push(Seg::Index(*i)); cur = *b }
                    _ => { self.diags.push(Diag::new("E013", cur.span, "only a variable, a field or an element can be assigned")); return Err(()) } } };
                segs.reverse(); SK::Assign(self.id(), root, segs, op, v)
            } else { SK::Expr(e) }
        };
        Ok(Stmt { span: s.to(self.prev()), kind })
    }
    fn reid(&mut self, e: &mut Expr) { e.id = self.id(); match &mut e.kind { EK::Field(b, _) => self.reid(b), EK::Index(b, i) => { self.reid(b); self.reid(i) } EK::Bin(_, a, b) => { self.reid(a); self.reid(b) } EK::Neg(a) => self.reid(a),
        EK::Method(r, _, a) => { self.reid(r); for x in a { self.reid(&mut x.e) } } EK::Call(r, a) => { self.reid(r); for x in a { self.reid(&mut x.e) } } _ => {} } }

    // ---- patterns
    fn pat(&mut self) -> R<Pat> { self.deeper()?; let r = self.pat_(); self.depth -= 1; r }
    fn pat_(&mut self) -> R<Pat> {
        let s = self.sp(); let id = self.id(); let t = self.t[self.i].tok.clone();
        let kind = match t {
            Tok::Sym("_") => { self.i += 1; PK::Wild }
            Tok::Int(i) => { self.i += 1; PK::Int(i) }
            Tok::Sym("-") => { self.i += 1; if let Tok::Int(i) = self.t[self.i].tok { self.i += 1; PK::Int(-i) } else { return self.fail("expected an integer after `-` in this pattern".into()) } }
            Tok::Str(p) => { self.i += 1; match p.as_slice() { [StrTok::Lit(l)] => PK::Str(l.clone()), _ => { self.diags.push(Diag::new("E014", s, "a pattern cannot contain interpolation")); return Err(()) } } }
            Tok::Sym("(") => { self.i += 1; let mut v = self.list(")", |p| p.pat())?; if v.len() == 1 { return Ok(v.pop().unwrap()) } PK::Tuple(v) }
            Tok::Sym("[") => { self.i += 1; let mut v = vec![]; let mut rest = None;
                while !self.is("]") {
                    if self.eat("..") { rest = Some(if self.is("]") || self.is(",") { None } else { let id = self.id(); Some((id, self.name("a name for the rest")?)) }); self.eat(","); break }
                    v.push(self.pat()?); if !self.eat(",") { break }
                }
                self.need("]", "to close the list pattern (`..rest` must come last)")?; PK::List(v, rest) }
            Tok::Ident(x) if x == "true" || x == "false" => { self.i += 1; PK::Bool(x == "true") }
            Tok::Ident(x) => {
                if x.starts_with(|c: char| c.is_uppercase()) || self.is_at(1, ".") {
                    let p = self.path("a pattern")?;
                    if self.eat("(") { PK::Ctor(p, self.list(")", |p| p.pat())?) }
                    else if self.eat("{") { let mut open = false; let mut v = vec![];
                        while !self.is("}") { if self.eat("..") { open = true; break } let n = self.name("a field name")?; let q = if self.eat(":") { Some(self.pat()?) } else { None };
                            let q = match q { None => Some(Pat { id: self.id(), span: n.span, kind: PK::Bind(n.text.clone()) }), q => q }; v.push((n, q)); if !self.eat(",") { break } }
                        self.need("}", "to close the record pattern")?; PK::Record(p, v, open) }
                    else { PK::Ctor(p, vec![]) }
                } else { PK::Bind(self.name("a pattern")?.text) }
            }
            _ => { let d = self.describe(); return self.fail(format!("expected a pattern, found {}", d)) }
        };
        Ok(Pat { id, span: s.to(self.prev()), kind })
    }

    // ---- expressions
    fn cond(&mut self) -> R<Expr> { let o = std::mem::replace(&mut self.no_rec, true); let r = self.expr(); self.no_rec = o; r }
    pub fn expr(&mut self) -> R<Expr> { self.deeper()?; let r = self.binary(0); self.depth -= 1; r }
    fn mk(&mut self, s: Span, kind: EK) -> Expr { Expr { id: self.id(), span: s.to(self.prev()), kind } }
    fn binop(&self) -> Option<(Bin, u8)> {
        let Tok::Sym(s) = self.t[self.i].tok else { return None };
        if s == "-" && self.t[self.i].nl { return None; }
        use Bin::*;
        let b = match s { "||" => Or, "&&" => And, "==" => Eq, "!=" => Ne, "<" => Lt, "<=" => Le, ">" => Gt, ">=" => Ge, "+" => Add, "-" => Sub, "*" => Mul, "/" => Div, "%" => Rem, _ => return None };
        Some((b, b.prec()))
    }
    fn binary(&mut self, min: u8) -> R<Expr> {
        let mut l = self.unary()?;
        loop {
            if min <= 4 && self.is("..") { self.i += 1; let r = self.binary(5)?; l = Expr { id: self.id(), span: l.span.to(r.span), kind: EK::Range(Box::new(l), Box::new(r)) }; continue }
            let Some((op, p)) = self.binop() else { return Ok(l) };
            if p < min { return Ok(l) }
            self.i += 1;
            let r = self.binary(p + 1)?;
            if p == 3 { if let Some((o2, 3)) = self.binop() { let s = self.sp(); self.diags.push(Diag::new("E015", s, format!("comparisons cannot be chained: `a {} b {} c`", op.sym(), o2.sym())).help("write `a < b && b < c`")); return Err(()) } }
            l = Expr { id: self.id(), span: l.span.to(r.span), kind: EK::Bin(op, Box::new(l), Box::new(r)) };
        }
    }
    fn unary(&mut self) -> R<Expr> {
        let s = self.sp();
        if self.eat("-") { self.deeper()?; let e = self.unary()?; self.depth -= 1; return Ok(match e.kind { EK::Int(i) => self.mk(s, EK::Int(-i)), EK::Float(i) => self.mk(s, EK::Float(-i)), _ => self.mk(s, EK::Neg(Box::new(e))) }); }
        if self.eat("!") { self.deeper()?; let e = self.unary()?; self.depth -= 1; return Ok(self.mk(s, EK::Not(Box::new(e)))); }
        self.postfix()
    }
    fn args(&mut self) -> R<Vec<Arg>> {
        self.list(")", |p| {
            let label = if matches!(p.t[p.i].tok, Tok::Ident(_)) && p.is_at(1, ":") { let n = p.name("an argument label")?; p.i += 1; Some(n) } else { None };
            Ok(Arg { label, e: p.expr()? })
        })
    }
    fn postfix(&mut self) -> R<Expr> {
        let mut e = self.atom()?; let s = e.span;
        loop {
            let nl = self.t[self.i].nl;
            if !nl && self.eat("(") { let a = self.args()?; e = self.mk(s, EK::Call(Box::new(e), a)) }
            else if !nl && self.eat("[") { let nr = std::mem::replace(&mut self.no_rec, false); let i = self.expr()?; self.no_rec = nr; self.need("]", "after the index")?; e = self.mk(s, EK::Index(Box::new(e), Box::new(i))) }
            else if !nl && self.eat("?") { e = self.mk(s, EK::Try(Box::new(e))) }
            else if self.is(".") {
                self.i += 1; let n = self.name("a field or method name")?;
                // `module.Type { ... }`
                if let EK::Var(m) = &e.kind { if n.text.starts_with(|c: char| c.is_uppercase()) && self.is("{") && !self.no_rec { let p = Path { module: Some(m.clone()), name: n.text, span: s.to(n.span) }; e = self.record(p)?; continue } }
                if !self.t[self.i].nl && self.eat("(") { let a = self.args()?; e = self.mk(s, EK::Method(Box::new(e), n, a)) } else { e = self.mk(s, EK::Field(Box::new(e), n)) }
            } else { return Ok(e) }
        }
    }
    fn record(&mut self, p: Path) -> R<Expr> {
        let s = p.span; self.need("{", "")?; let mut base = None; let mut fs = vec![];
        while !self.is("}") {
            if self.eat("..") { if base.is_some() { return self.fail("only one `..base` is allowed".into()) } base = Some(Box::new(self.expr()?)) }
            else { let n = self.name("a field name")?; let e = if self.eat(":") { self.expr()? } else { Expr { id: self.id(), span: n.span, kind: EK::Var(n.text.clone()) } }; fs.push((n, e)) }
            if !self.eat(",") { break }
        }
        self.need("}", "to close the record")?; Ok(self.mk(s, EK::Record(p, base, fs)))
    }
    fn block_expr(&mut self) -> R<Expr> { let s = self.sp(); let b = self.block()?; Ok(self.mk(s, EK::Block(b))) }
    fn atom(&mut self) -> R<Expr> {
        let s = self.sp(); let t = self.t[self.i].tok.clone();
        match t {
            Tok::Int(i) => { self.i += 1; Ok(self.mk(s, EK::Int(i))) }
            Tok::Float(i) => { self.i += 1; Ok(self.mk(s, EK::Float(i))) }
            Tok::Str(parts) => {
                self.i += 1; let mut o = vec![];
                for p in parts { match p { StrTok::Lit(l) => o.push(StrPart::Lit(l)), StrTok::Toks(t) => {
                    let (ot, oi) = (std::mem::replace(&mut self.t, t), std::mem::replace(&mut self.i, 0)); let nr = std::mem::replace(&mut self.no_rec, false);
                    let r = self.expr().and_then(|e| if self.eof() { Ok(e) } else { let d = self.describe(); self.fail(format!("unexpected {} in the interpolation", d)) });
                    self.t = ot; self.i = oi; self.no_rec = nr; o.push(StrPart::Expr(r?)) } } }
                Ok(self.mk(s, EK::Str(o)))
            }
            Tok::Sym("(") => { self.i += 1; let mut v = self.list(")", |p| p.expr())?; Ok(match v.len() { 0 => self.mk(s, EK::Unit), 1 => { let mut e = v.pop().unwrap(); e.span = s.to(self.prev()); e } _ => self.mk(s, EK::Tuple(v)) }) }
            Tok::Sym("[") => { self.i += 1; let v = self.list("]", |p| p.expr())?; Ok(self.mk(s, EK::List(v))) }
            Tok::Sym("{") => self.block_expr(),
            Tok::Sym(x @ ("|" | "||")) => {
                self.i += 1; let mut ps = vec![];
                let mut lets = vec![];
                // `|(a, b)| e` is `|p| { let (a, b) = p; e }`. The hidden name starts with `$`, so no program can use it and the formatter can undo this.
                if x == "|" { ps = self.list("|", |p| { if p.is("(") { let q = p.pat()?; let n = Name { text: format!("${}", lets.len()), span: q.span }; let v = Expr { id: p.id(), span: q.span, kind: EK::Var(n.text.clone()) }; lets.push(Stmt { span: q.span, kind: SK::Let(q, None, v) }); let t = if p.eat(":") { Some(p.ty()?) } else { None }; return Ok((n, t)) } let n = if p.is("_") { p.i += 1; Name { text: "_".into(), span: p.prev() } } else { p.cased("a parameter name", false)? }; let t = if p.eat(":") { Some(p.ty()?) } else { None }; Ok((n, t)) })? }
                // Reserve one id per parameter directly after the lambda's own id.
                let id = self.id(); for _ in &ps { self.id(); }
                let mut b = self.expr()?;
                if !lets.is_empty() { b = match b.kind { EK::Block(mut k) => { lets.append(&mut k.stmts); k.stmts = lets; Expr { kind: EK::Block(k), ..b } } _ => { let sp = b.span; Expr { id: self.id(), span: sp, kind: EK::Block(Block { stmts: lets, last: Some(Box::new(b)), span: sp }) } } } }
                Ok(Expr { id, span: s.to(self.prev()), kind: EK::Lambda(ps, Box::new(b)) })
            }
            Tok::Ident(k) => match k.as_str() {
                "true" | "false" => { self.i += 1; Ok(self.mk(s, EK::Bool(k == "true"))) }
                "if" => {
                    self.i += 1; let c = self.cond()?; let b = self.block()?;
                    let e = if self.eat("else") { Some(Box::new(if self.is("if") { self.deeper()?; let r = self.atom()?; self.depth -= 1; r } else { self.block_expr()? })) } else { None };
                    Ok(self.mk(s, EK::If(Box::new(c), b, e)))
                }
                "match" => {
                    self.i += 1; let c = self.cond()?; self.need("{", "to start the match arms")?; let nr = std::mem::replace(&mut self.no_rec, false); let mut arms = vec![];
                    while !self.is("}") {
                        if self.eof() { return self.fail("expected `}` to close this match".into()) }
                        let mut pats = vec![]; self.eat("|");
                        loop { pats.push(self.pat()?); if !self.eat("|") { break } }
                        let g = if self.eat("if") { Some(self.expr()?) } else { None };
                        self.need("=>", "after the pattern")?; let b = self.expr()?;
                        if pats.len() > 1 { let sp = pats[1].span; self.diags.push(Diag::new("E016", sp, "a match arm takes one pattern").help("repeat the arm for each pattern")) }
                        arms.push(Arm { pat: pats.swap_remove(0), guard: g, body: b });
                        if !self.eat(",") && !self.is("}") && !self.t[self.i].nl { let d = self.describe(); return self.fail(format!("expected `,` or a new line between match arms, found {}", d)) }
                    }
                    self.i += 1; self.no_rec = nr; Ok(self.mk(s, EK::Match(Box::new(c), arms)))
                }
                "return" => { self.i += 1; let v = if self.t[self.i].nl || self.is("}") || self.is(",") || self.is(";") { None } else { Some(Box::new(self.expr()?)) }; Ok(self.mk(s, EK::Return(v))) }
                "break" => { self.i += 1; Ok(self.mk(s, EK::Break)) }
                "continue" => { self.i += 1; Ok(self.mk(s, EK::Continue)) }
                "fn" => { self.diags.push(Diag::new("E010", s, "an anonymous function is written `|x| x + 1`")); Err(()) }
                _ => {
                    let n = self.name("an expression")?;
                    if n.text.starts_with(|c: char| c.is_uppercase()) && self.is("{") && !self.no_rec { return self.record(Path { module: None, name: n.text, span: n.span }) }
                    Ok(self.mk(s, EK::Var(n.text)))
                }
            },
            _ => { let d = self.describe(); self.fail(format!("expected an expression, found {}", d)) }
        }
    }
}
