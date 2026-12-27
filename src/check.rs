//! Name resolution, type inference and effect checking.
use crate::{ast::*, diag::*, exhaust, parser, types::*};
use std::{collections::HashMap, rc::Rc};

pub const PRELUDE_SRC: &str = include_str!("prelude.wsr");
/// Loads the source of module `name`; `None` if there is no such file.
pub type Loader<'a> = &'a dyn Fn(&str) -> Option<(String, String)>;

pub struct Parsed { pub prog: Program, pub diags: Vec<Diag>, pub comments: Vec<crate::lexer::Comment>, pub items: Vec<Item> }

pub fn load(name: &str, src: &str, loader: Loader) -> Parsed {
    let mut ids = 0; let mut p = Program::default(); let mut diags = vec![]; let mut all: Vec<Vec<Item>> = vec![];
    let (items, d, _) = parser::parse(PRELUDE_SRC, 0, &mut ids, true);
    if !d.is_empty() { p.sources.files.push(("prelude.wsr".into(), PRELUDE_SRC.into())); panic!("prelude: {}", p.sources.render(&d[0])) }
    p.sources.files.push(("prelude.wsr".into(), PRELUDE_SRC.into())); p.modules.push(Module::default()); all.push(items);
    p.sources.files.push((name.into(), src.into())); p.modules.push(Module { file: 1, ..Default::default() });
    let (items, d, comments) = parser::parse(src, 1, &mut ids, false); diags.extend(d); all.push(items.clone());
    let mut i = 1;
    while i < all.len() {
        for it in all[i].clone() { if let Item::Use(n, sp) = it {
            if ["console", "fs", "net", "clock", "random", "env", "json", "sim", "serve"].contains(&n.text.as_str()) { diags.push(Diag::new("E020", sp, format!("`{}` is built in; it needs no `use`", n.text)).fix(sp, "")); continue }
            if p.modules[i].uses.contains(&n.text) { diags.push(Diag::new("E020", sp, format!("module `{}` is used twice", n.text)).fix(sp, "")); continue }
            if !p.modules.iter().skip(2).any(|m| m.name == n.text) {
                match loader(&n.text) {
                    Some((path, text)) => {
                        let file = p.sources.files.len() as u16; let (it, d, _) = parser::parse(&text, file, &mut ids, false);
                        p.sources.files.push((path, text)); diags.extend(d); p.modules.push(Module { name: n.text.clone(), file, ..Default::default() }); all.push(it);
                    }
                    None => { diags.push(Diag::new("E020", n.span, format!("there is no module file `{}.wsr` next to this file", n.text))); continue }
                }
            }
            p.modules[i].uses.push(n.text);
        } }
        i += 1;
    }
    p.ty = vec![Type::Unit; ids as usize]; p.res = vec![Res::None; ids as usize];
    let ok = diags.is_empty();
    let mut c = Checker { p, diags, vars: vec![], scopes: vec![], m: 0, generics: vec![], allowed: Effs::NONE, ret: Type::Unit, frames: vec![], loops: 0, what: "", touched: vec![], ret_seen: false, fn_sig: None };
    c.declare(all);
    if ok { c.bodies() }
    c.diags.sort_by_key(|d| (d.span.file, d.span.start)); c.diags.dedup_by_key(|d| (d.span, d.code));
    Parsed { prog: c.p, diags: c.diags, comments, items }
}

struct Frame { lambda: u32, effs: Effs, ret: Type }
struct Checker {
    p: Program, diags: Vec<Diag>, vars: Vec<Option<Type>>, scopes: Vec<HashMap<String, usize>>, m: usize, generics: Vec<String>, allowed: Effs, ret: Type,
    frames: Vec<Frame>, loops: usize, what: &'static str, touched: Vec<usize>, ret_seen: bool, fn_sig: Option<Rc<FnDecl>>,
}
const ALIASES: &[(&str, &str)] = &[("length", "len"), ("size", "len"), ("count", "len"), ("append", "push"), ("add", "push"), ("substring", "slice"), ("substr", "slice"), ("reduce", "fold"), ("to_upper", "upper"), ("to_uppercase", "upper"), ("to_lower", "lower"),
    ("to_lowercase", "lower"), ("includes", "contains"), ("contains_key", "has"), ("contains", "has"), ("set", "insert"), ("put", "insert"), ("delete", "remove"), ("index_of", "find"), ("unwrap_or_default", "unwrap_or"), ("some", "any"), ("every", "all"), ("parse_int", "to_int"), ("sorted", "sort"), ("flatMap", "flat_map"), ("head", "first"), ("items", "entries")];
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect(); let mut r: Vec<usize> = (0..=b.len()).collect();
    for (i, c) in a.chars().enumerate() { let mut prev = r[0]; r[0] = i + 1; for j in 0..b.len() { let t = r[j + 1]; r[j + 1] = (prev + (c != b[j]) as usize).min(t + 1).min(r[j] + 1); prev = t } }
    r[b.len()]
}
fn nearest<'a>(n: &str, it: impl Iterator<Item = &'a str>) -> Option<String> { it.map(|c| (distance(n, c), c)).filter(|(d, _)| *d <= 1 + n.len() / 5 && *d < n.chars().count().max(2)).min().map(|x| x.1.to_string()) }

impl Checker {
    fn err(&mut self, d: Diag) { self.diags.push(d) }

    // ---- declarations
    fn declare(&mut self, all: Vec<Vec<Item>>) {
        for (m, items) in all.iter().enumerate() { for it in items { if let Item::Type(t) = it {
            let id = self.p.types.len();
            let builtin = ["Int", "Float", "Bool", "Text", "Unit", "List", "Map"].contains(&t.name.text.as_str()) || (m > 0 && self.p.modules[0].types.contains_key(&t.name.text));
            if builtin { self.err(Diag::new("E021", t.name.span, format!("`{}` is a built-in type; choose another name", t.name.text))) }
            if self.p.modules[m].types.insert(t.name.text.clone(), id).is_some() { self.err(Diag::new("E021", t.name.span, format!("type `{}` is declared twice", t.name.text))) }
            self.p.types.push(TypeInfo { name: t.name.text.clone(), module: m, generics: t.generics.iter().map(|g| g.text.clone()).collect(), record: matches!(t.body, TypeBody::Record(_)), ctors: vec![], decl: Rc::new(t.clone()) });
        } } }
        for id in 0..self.p.types.len() {
            let t = self.p.types[id].decl.clone(); self.m = self.p.types[id].module; self.generics = self.p.types[id].generics.clone();
            let vs = match &t.body { TypeBody::Record(f) => vec![Variant { name: t.name.clone(), fields: f.clone() }], TypeBody::Sum(v) => v.clone() };
            for (tag, v) in vs.into_iter().enumerate() {
                let mut fields: Vec<(String, Type)> = vec![];
                for (n, ty) in &v.fields { if fields.iter().any(|f| f.0 == n.text) { self.err(Diag::new("E021", n.span, format!("field `{}` is declared twice", n.text))) } let ty = self.conv(ty, false); fields.push((n.text.clone(), ty)) }
                let c = self.p.ctors.len(); self.p.ctors.push(CtorInfo { name: v.name.text.clone(), ty: id, tag, fields }); self.p.types[id].ctors.push(c);
                if self.m > 0 && self.p.modules[0].ctors.contains_key(&v.name.text) { self.err(Diag::new("E021", v.name.span, format!("`{}` is a built-in constructor; choose another name", v.name.text))) }
                if self.p.modules[self.m].ctors.insert(v.name.text.clone(), c).is_some() { self.err(Diag::new("E021", v.name.span, format!("`{}` is declared twice in this module", v.name.text))) }
            }
        }
        for (m, items) in all.into_iter().enumerate() { self.m = m; for it in items { match it {
            Item::Fn(f) => {
                self.generics = f.generics.iter().map(|g| g.text.clone()).collect();
                let params: Vec<Type> = f.params.iter().map(|p| self.conv(&p.ty, true)).collect();
                let ret = f.ret.as_ref().map_or(Type::Unit, |t| self.conv(t, false));
                let mut effs = self.effs(&f.uses);
                if params.iter().any(|p| matches!(p, Type::Fn(_, _, e) if e.has(Effs::POLY))) { effs = effs.or(Effs::POLY) }
                for (i, p) in f.params.iter().enumerate() { if f.params[..i].iter().any(|q| q.name.text == p.name.text) { self.err(Diag::new("E021", p.name.span, format!("parameter `{}` is declared twice", p.name.text))) } }
                let kind = if f.body.is_some() { FnKind::Normal } else { FnKind::Extern };
                self.func(FuncInfo { name: f.name.text.clone(), module: m, generics: self.generics.clone(), params, ret, effs, kind, decl: Rc::new(f) });
            }
            Item::Const(n, t, e, sp) => {
                self.generics.clear(); let ret = self.conv(&t, false); let id = self.p.ty.len() as u32; self.p.ty.push(Type::Unit); self.p.res.push(Res::None);
                let body = Block { stmts: vec![], span: e.span, last: Some(Box::new(e)) };
                let d = FnDecl { name: n.clone(), generics: vec![], params: vec![], ret: Some(t), uses: vec![], requires: vec![], ensures: vec![], result_id: id, body: Some(body), span: sp, sig: n.span };
                self.func(FuncInfo { name: n.text, module: m, generics: vec![], params: vec![], ret, effs: Effs::NONE, kind: FnKind::Const, decl: Rc::new(d) });
            }
            Item::Test(name, span, world, body, _) => { if self.p.tests.iter().any(|t| t.name == name && t.module == m) { self.err(Diag::new("E021", span, format!("test {:?} is declared twice", name))) } self.p.tests.push(TestInfo { name, module: m, world: world.map(Rc::new), body: Rc::new(body), span }) }
            _ => {}
        } } }
        if let Some(f) = self.p.modules[MAIN].names.get("main").copied() {
            let i = self.p.funcs[f].clone(); let res = Type::Named(self.p.prelude_type("Result"), vec![Type::Unit, Type::Text]);
            if !i.params.is_empty() || (i.ret != Type::Unit && i.ret != res) { self.err(Diag::new("E022", i.decl.name.span, "`main` takes no parameters and returns Unit or Result<Unit, Text>").help("read arguments with env.args()")) }
        }
    }
    fn func(&mut self, f: FuncInfo) {
        let sp = f.decl.name.span; let n = f.name.clone(); let id = self.p.funcs.len();
        if self.m > 0 && self.p.modules[0].names.contains_key(&n) { self.err(Diag::new("E021", sp, format!("`{}` is a built-in function; choose another name", n))) }
        self.p.funcs.push(f);
        if self.p.modules[self.m].names.insert(n.clone(), id).is_some() { self.err(Diag::new("E021", sp, format!("`{}` is declared twice in this module", n))) }
    }
    fn effs(&mut self, u: &[Name]) -> Effs {
        let mut e = Effs::NONE;
        for n in u { match Effs::parse(&n.text) { Some(x) if x.0 != 128 || self.m == 0 => e = e.or(x), _ => { let l: Vec<_> = EFFECTS.iter().map(|e| e.0).filter(|e| *e != "sim").collect(); self.err(Diag::new("E031", n.span, format!("unknown effect `{}`", n.text)).help(format!("the effects are {}, and `fs` for both fs effects", l.join(", ")))) } } }
        e
    }
    fn module_of(&mut self, p: &Path) -> Option<usize> {
        match &p.module { None => Some(self.m), Some(n) => {
            if self.p.modules[self.m].uses.contains(n) { return self.p.modules.iter().skip(2).position(|x| x.name == *n).map(|i| i + 2) }
            self.err(Diag::new("E020", p.span, format!("module `{}` is not in use here", n)).help(format!("add `use {}` at the top of the file", n))); None } }
    }
    fn conv(&mut self, t: &TypeExpr, top: bool) -> Type {
        match t {
            TypeExpr::Tuple(v, _) => Type::Tuple(v.iter().map(|t| self.conv(t, false)).collect()),
            TypeExpr::Fn(p, r, u, _) => { let e = self.effs(u); let e = if top && u.is_empty() { Effs::POLY } else { e }; Type::Fn(p.iter().map(|t| self.conv(t, false)).collect(), Rc::new(self.conv(r, false)), e) }
            TypeExpr::Path(p, a) => {
                let args: Vec<Type> = a.iter().map(|t| self.conv(t, false)).collect();
                if p.module.is_none() {
                    if let Some(i) = self.generics.iter().position(|g| *g == p.name) { return Type::Param(i) }
                    let (t, n) = match p.name.as_str() { "Int" => (Type::Int, 0), "Float" => (Type::Float, 0), "Bool" => (Type::Bool, 0), "Text" => (Type::Text, 0), "Unit" => (Type::Unit, 0),
                        "List" => (Type::List(Rc::new(args.first().cloned().unwrap_or(Type::Unit))), 1), "Map" => (Type::Map(Rc::new(args.first().cloned().unwrap_or(Type::Unit)), Rc::new(args.get(1).cloned().unwrap_or(Type::Unit))), 2), _ => (Type::Unit, 9) };
                    if n < 9 { if n != args.len() { self.err(Diag::new("E023", p.span, format!("`{}` takes {} type argument(s), but {} given", p.name, n, args.len()))) } return t }
                }
                let Some(m) = self.module_of(p) else { return Type::Never };
                let id = self.p.modules[m].types.get(&p.name).or_else(|| if p.module.is_none() { self.p.modules[0].types.get(&p.name) } else { None }).copied();
                let Some(id) = id else {
                    let alias = match p.name.as_str() { "String" | "str" | "Str" | "string" => Some("Text"), "int" | "i64" | "Integer" | "Number" => Some("Int"), "float" | "f64" | "Double" => Some("Float"), "bool" | "Boolean" => Some("Bool"), "Array" | "Vec" => Some("List"), "Dict" | "HashMap" => Some("Map"), "Void" | "void" => Some("Unit"), _ => None }.map(String::from)
                        .or_else(|| nearest(&p.name, self.p.modules[self.m].types.keys().chain(self.p.modules[0].types.keys()).map(|s| s.as_str())));
                    let mut d = Diag::new("E023", p.span, format!("unknown type `{}`", p.name)); if let Some(a) = alias { d = d.help(format!("did you mean `{}`?", a)).fix(p.span, a) } self.err(d); return Type::Never };
                let n = self.p.types[id].generics.len();
                if n != args.len() { self.err(Diag::new("E023", p.span, format!("`{}` takes {} type argument(s), but {} given", p.name, n, args.len()))) }
                let mut args = args; args.resize(n, Type::Never); Type::Named(id, args)
            }
        }
    }

    // ---- bodies
    fn bodies(&mut self) {
        for t in 0..self.p.types.len() { let d = self.p.types[t].decl.clone(); if let Some(e) = &d.inv {
            self.enter(self.p.types[t].module, self.p.types[t].generics.clone(), Effs::NONE, Type::Never, "a `where` condition");
            let c = self.p.types[t].ctors[0];
            for (i, (n, ty)) in self.p.ctors[c].fields.clone().into_iter().enumerate() { self.bind(d.inv_ids[i], &n, ty, false) }
            self.check(e, &Type::Bool); self.leave();
        } }
        for f in 0..self.p.funcs.len() {
            let i = self.p.funcs[f].clone(); let d = i.decl.clone();
            self.enter(i.module, i.generics.clone(), Effs::NONE, Type::Never, "a contract");
            for (p, t) in d.params.iter().zip(&i.params) { self.bind(p.id, &p.name.text, t.clone(), false) }
            for r in &d.requires { self.check(r, &Type::Bool); }
            self.scopes.push(HashMap::new());
            if d.params.iter().any(|p| p.name.text == "result") && !d.ensures.is_empty() { self.err(Diag::new("E021", d.name.span, "a function with `ensures` cannot have a parameter named `result`")) }
            self.bind(d.result_id, "result", i.ret.clone(), false);
            for r in &d.ensures { self.check(r, &Type::Bool); }
            self.scopes.pop();
            if let Some(b) = &d.body {
                self.allowed = i.effs; self.ret = i.ret.clone(); self.what = if i.kind == FnKind::Const { "a constant" } else { "" }; self.fn_sig = Some(d.clone());
                self.scopes.push(HashMap::new());
                let t = self.block(b, Some(&i.ret)); let sp = b.last.as_ref().map_or(b.span.at_end(), |l| l.span);
                if t == Type::Unit && b.last.is_none() && i.ret != Type::Unit && !self.ends_never(b) { let r = self.show(&i.ret); self.err(Diag::new("E040", Span { start: b.span.end - 1, ..b.span }, format!("this function must end with a value of type {}", r)).help("the last expression of a block is its value")) }
                else if !self.ends_never(b) { self.coerce(&t, &i.ret, sp, "the result") }
                self.fn_sig = None;
            }
            self.leave();
        }
        for t in 0..self.p.tests.len() {
            let i = self.p.tests[t].clone();
            self.enter(i.module, vec![], Effs::NONE, Type::Never, "a test world"); let w = Type::Named(self.p.prelude_type("World"), vec![]);
            if let Some(e) = &i.world { self.check(e, &w); }
            self.allowed = Effs::TEST; self.what = "a test"; self.ret = Type::Unit;
            let t = self.block(&i.body, Some(&Type::Unit)); self.coerce(&t, &Type::Unit, i.body.last.as_ref().map_or(i.body.span, |l| l.span), "the end of the test"); self.leave();
        }
    }
    fn ends_never(&self, b: &Block) -> bool { match (&b.last, b.stmts.last()) { (Some(l), _) => self.p.ty[l.id as usize] == Type::Never, _ => false } }
    fn enter(&mut self, m: usize, g: Vec<String>, a: Effs, ret: Type, what: &'static str) { self.m = m; self.generics = g; self.allowed = a; self.ret = ret; self.what = what; self.vars.clear(); self.scopes = vec![HashMap::new()]; self.touched.clear(); self.loops = 0; self.frames.clear() }
    fn leave(&mut self) {
        for i in std::mem::take(&mut self.touched) { let t = self.p.ty[i].clone(); self.p.ty[i] = self.zonk(&t, true) }
        for i in 0..self.p.locals.len() { if has_var(&self.p.locals[i].ty) { let t = self.p.locals[i].ty.clone(); self.p.locals[i].ty = self.zonk(&t, true) } }
        self.scopes.clear();
    }
    fn bind(&mut self, id: u32, n: &str, ty: Type, mutable: bool) {
        let l = self.p.locals.len(); self.p.locals.push(Local { name: n.into(), ty, mutable, lambda: self.frames.last().map(|f| f.lambda) }); self.p.binds.insert(id, l); self.scopes.last_mut().unwrap().insert(n.into(), l);
    }
    fn fresh(&mut self) -> Type { self.vars.push(None); Type::Var(self.vars.len() - 1) }
    fn prune(&self, t: &Type) -> Type { let mut t = t.clone(); while let Type::Var(i) = t { match &self.vars[i] { Some(u) => t = u.clone(), None => break } } t }
    fn zonk(&self, t: &Type, fin: bool) -> Type {
        let z = |t: &Type| self.zonk(t, fin);
        match self.prune(t) { Type::Var(_) if fin => Type::Unit, Type::List(t) => Type::List(Rc::new(z(&t))), Type::Map(k, v) => Type::Map(Rc::new(z(&k)), Rc::new(z(&v))), Type::Tuple(v) => Type::Tuple(v.iter().map(z).collect()), Type::Named(n, v) => Type::Named(n, v.iter().map(z).collect()), Type::Fn(p, r, e) => Type::Fn(p.iter().map(z).collect(), Rc::new(z(&r)), e), t => t }
    }
    fn show(&self, t: &Type) -> String { self.p.show(&self.zonk(t, false), &self.generics) }
    fn occurs(&self, v: usize, t: &Type) -> bool { match self.prune(t) { Type::Var(i) => i == v, Type::List(t) => self.occurs(v, &t), Type::Map(a, b) => self.occurs(v, &a) || self.occurs(v, &b), Type::Tuple(x) | Type::Named(_, x) => x.iter().any(|t| self.occurs(v, t)), Type::Fn(p, r, _) => p.iter().any(|t| self.occurs(v, t)) || self.occurs(v, &r), _ => false } }
    /// `from` may be used where `to` is expected. Function effects may only grow; everything else must be equal.
    fn fits(&mut self, from: &Type, to: &Type, sub: bool) -> bool {
        let (a, b) = (self.prune(from), self.prune(to));
        match (&a, &b) {
            (Type::Var(i), Type::Var(j)) if i == j => true,
            (Type::Never, _) if sub => true, (_, Type::Never) => true,
            (Type::Var(i), t) | (t, Type::Var(i)) => { if self.occurs(*i, t) { return false } self.vars[*i] = Some(t.clone()); true }
            (Type::List(x), Type::List(y)) => self.fits(x, y, false), (Type::Map(x, v), Type::Map(y, w)) => self.fits(x, y, false) && self.fits(v, w, false),
            (Type::Tuple(x), Type::Tuple(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| self.fits(x, y, sub)),
            (Type::Named(m, x), Type::Named(n, y)) => m == n && x.iter().zip(y).all(|(x, y)| self.fits(x, y, false)),
            (Type::Fn(p, r, e), Type::Fn(q, s, f)) => p.len() == q.len() && p.iter().zip(q).all(|(x, y)| self.fits(y, x, sub)) && self.fits(r, s, sub) && (e == f || (sub && (f.has(Effs::POLY) || e.within(*f)))),
            _ => a == b,
        }
    }
    fn coerce(&mut self, from: &Type, to: &Type, sp: Span, what: &str) {
        if !self.fits(from, to, true) {
            let (a, b) = (self.prune(from), self.prune(to)); let mut d = Diag::new("E040", sp, format!("{} has type {}, but {} is expected", what, self.show(from), self.show(to)));
            let opt = self.p.prelude_type("Option"); let res = self.p.prelude_type("Result");
            if a == Type::Int && b == Type::Float { d = d.help("convert explicitly with `.to_float()`").fix(sp.at_start(), "(").fix(sp.at_end(), ").to_float()") }
            else if b == Type::Text && matches!(a, Type::Int | Type::Float | Type::Bool) && !self.p.sources.text(sp).contains('"') { d = d.help("build text with interpolation: \"{value}\"").fix(sp.at_start(), "\"{").fix(sp.at_end(), "}\"") }
            else if b == Type::Bool { d = d.help("conditions must be Bool; compare explicitly, for example `n != 0`") }
            else if matches!(&b, Type::Named(n, x) if *n == opt && self.fits(&a, &x[0], true)) { d = d.fix(sp.at_start(), "Some(").fix(sp.at_end(), ")") }
            else if matches!(&b, Type::Named(n, x) if *n == res && self.fits(&a, &x[0], true)) { d = if a == Type::Unit { d.help("end with `Ok(())`") } else { d.fix(sp.at_start(), "Ok(").fix(sp.at_end(), ")") } }
            else if matches!(a, Type::Named(n, _) if n == opt || n == res) { d = d.help("take the value out with `match`, `?` or `.unwrap_or(default)`") }
            else if let (Type::Fn(_, _, e), Type::Fn(_, _, f)) = (&a, &b) { if !e.within(*f) { d = d.help(format!("this function uses {}, which the expected type does not allow", if e.has(Effs::POLY) { "the effects of its caller".to_string() } else { e.minus(*f).to_string() })) } }
            self.err(d)
        }
    }
    fn perform(&mut self, e: Effs, sp: Span, what: &str) {
        if let Some(f) = self.frames.last_mut() { f.effs = f.effs.or(e); return }
        let miss = e.minus(self.allowed); if miss.is_empty() { return }
        let mut d = Diag::new("E030", sp, if self.what.is_empty() { format!("`{}` uses {}, but this function does not declare it", what, miss) } else { format!("{} must not have effects, but `{}` uses {}", self.what, what, miss) });
        if self.what.is_empty() { if let Some(s) = &self.fn_sig {
            let at = s.uses.last().map(|u| (u.span.at_end(), format!(", {}", miss))).unwrap_or_else(|| { let a = s.ret.as_ref().map_or(Span { start: s.requires.first().or(s.ensures.first()).map_or(s.sig.end, |r| r.span.start), ..s.sig }, |r| r.span().at_end());
                if s.ret.is_some() || (s.requires.is_empty() && s.ensures.is_empty()) { (a.at_start(), format!(" uses {}", miss)) } else { (Span::default(), String::new()) } });
            d = d.help(format!("declare it: `uses {}`. Callers will then see it too", self.allowed.or(miss).minus(Effs::POLY))); if !at.1.is_empty() { d = d.fix(at.0, at.1) }
        } }
        self.err(d)
    }
    fn block(&mut self, b: &Block, exp: Option<&Type>) -> Type {
        self.scopes.push(HashMap::new());
        for s in &b.stmts { self.stmt(s) }
        let t = b.last.as_ref().map_or(Type::Unit, |e| self.infer(e, exp));
        self.scopes.pop(); t
    }
    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            SK::Let(p, t, e) => { let t = t.as_ref().map(|t| self.conv(t, false)); let t = self.init(e, t); self.pat(p, &t); self.irrefutable(p, &t) }
            SK::Var(id, n, t, e) => { let t = t.as_ref().map(|t| self.conv(t, false)); let t = self.init(e, t); self.bind(*id, &n.text, t, true) }
            SK::Expr(e) => { let t = self.infer(e, None); let t = self.prune(&t); if !matches!(t, Type::Unit | Type::Never) {
                let s = self.show(&t); let r = matches!(t, Type::Named(n, _) if n == self.p.prelude_type("Result"));
                self.err(Diag::new("E041", e.span, format!("this value of type {} is ignored", s)).help(if r { "an error could be lost here; handle it with `?` or `match`" } else { "use the value, or write `let _ = ...` to drop it on purpose" })) } }
            SK::Assert(e) => { self.check(e, &Type::Bool); }
            SK::While(c, inv, b) => { self.check(c, &Type::Bool); let a = std::mem::replace(&mut self.allowed, Effs::NONE); let w = std::mem::replace(&mut self.what, "an invariant"); for i in inv { self.check(i, &Type::Bool); } self.allowed = a; self.what = w; self.body(b) }
            SK::For(p, e, b) => {
                let t = self.infer(e, None); let el = match self.prune(&t) { Type::List(t) => (*t).clone(), Type::Never => Type::Never,
                    o => { let s = self.show(&o); let mut d = Diag::new("E040", e.span, format!("`for` needs a List or a range, but this is {}", s)); if matches!(o, Type::Map(..)) { d = d.fix(e.span.at_end(), ".entries()") } else if o == Type::Text { d = d.fix(e.span.at_end(), ".chars()") } else if o == Type::Int { d = d.help("write a range: `for i in 0..n`") } self.err(d); Type::Never } };
                self.scopes.push(HashMap::new()); self.pat(p, &el); self.irrefutable(p, &el); self.body(b); self.scopes.pop();
            }
            SK::Assign(id, n, segs, op, v) => {
                let Some(l) = self.lookup(&n.text) else { self.unknown(n); return };
                self.p.res[*id as usize] = Res::Local(l); let i = self.p.locals[l].clone();
                if !i.mutable { self.err(Diag::new("E042", n.span, format!("`{}` cannot be changed", n.text)).help(format!("declare it with `var {} = ...`; a parameter must be copied into a `var` first", n.text))) }
                else if i.lambda != self.frames.last().map(|f| f.lambda) { self.err(Diag::new("E042", n.span, format!("an anonymous function cannot change the outer variable `{}`", n.text)).help("it captures a copy; use a `for` loop or `fold`")) }
                let mut t = i.ty;
                for s in segs { t = match s {
                    Seg::Field(f) => { if let Type::Named(k, _) = self.prune(&t) { if self.p.types[k].decl.inv.is_some() { let nm = self.p.types[k].name.clone(); self.err(Diag::new("E043", f.span, format!("fields of `{}` cannot be assigned one by one, because its `where` condition covers the whole value", nm)).help(format!("build a new value: `{} {{ ..old, {}: value }}`", nm, f.text))) } } self.field(&t, f) }
                    Seg::Index(e) => { if op.is_some() { let a = std::mem::replace(&mut self.allowed, Effs::NONE); let w = std::mem::replace(&mut self.what, "an index in a compound assignment"); self.check(e, &Type::Int); self.allowed = a; self.what = w } else { self.check(e, &Type::Int); } self.elem(&t, e.span) } } }
                self.check(v, &t);
            }
        }
    }
    fn init(&mut self, e: &Expr, t: Option<Type>) -> Type { match t { Some(t) => { self.check(e, &t); t } None => self.infer(e, None) } }
    fn body(&mut self, b: &Block) { self.loops += 1; let t = self.block(b, Some(&Type::Unit)); self.loops -= 1; let sp = b.last.as_ref().map_or(b.span, |l| l.span); if !self.fits(&t, &Type::Unit, true) { let s = self.show(&t); self.err(Diag::new("E041", sp, format!("this value of type {} is ignored", s)).help("a loop body has no value")) } }
    fn elem(&mut self, t: &Type, sp: Span) -> Type { match self.prune(t) { Type::List(t) => (*t).clone(), Type::Never => Type::Never, o => { let s = self.show(&o); let h = match o { Type::Map(..) => "use `.get(key)`, which returns an Option", Type::Text => "use `.slice(i, i + 1)` or `.chars()`", _ => "only a List can be indexed" }; self.err(Diag::new("E044", sp, format!("{} cannot be indexed with [ ]", s)).help(h)); Type::Never } } }
    fn lookup(&mut self, n: &str) -> Option<usize> { self.scopes.iter().rev().find_map(|s| s.get(n)).copied() }
    fn unknown(&mut self, n: &Name) {
        let mut c: Vec<String> = self.scopes.iter().flat_map(|s| s.keys().cloned()).collect(); c.extend(self.p.modules[self.m].names.keys().cloned()); c.extend(self.p.modules[0].names.keys().filter(|k| !k.contains('.')).cloned()); c.extend(self.p.modules[self.m].ctors.keys().cloned()); c.extend(self.p.modules[0].ctors.keys().cloned());
        let mut d = Diag::new("E024", n.span, format!("unknown name `{}`", n.text));
        let direct = match n.text.as_str() { "print" | "println" => Some("console.print"), "null" | "nil" | "undefined" => Some("None"), "len" => { d = d.help("write `xs.len()`"); None } "not" => Some("!"), _ => None }.map(String::from).or_else(|| nearest(&n.text, c.iter().map(|s| s.as_str())));
        if let Some(s) = direct { d = d.help(format!("did you mean `{}`?", s)).fix(n.span, s) } self.err(d)
    }

    // ---- patterns
    fn irrefutable(&mut self, p: &Pat, t: &Type) { let l = exhaust::lower(&self.p, p); let t = self.zonk(t, true); if let Some(w) = exhaust::useful(&self.p, &[vec![l]], &[exhaust::P::Wild], &[t], &mut 10000) { self.err(Diag::new("E050", p.span, format!("this pattern does not cover {}", w[0])).help("use `match` to handle every case")) } }
    fn pat(&mut self, p: &Pat, t: &Type) {
        let t = self.prune(t);
        match &p.kind {
            PK::Wild => {}
            PK::Bind(n) => { if self.scopes.last().unwrap().contains_key(n) && self.p.binds.contains_key(&p.id) { } self.bind(p.id, n, t, false) }
            PK::Int(_) => self.coerce(&Type::Int, &t, p.span, "this pattern"), PK::Bool(_) => self.coerce(&Type::Bool, &t, p.span, "this pattern"), PK::Str(_) => self.coerce(&Type::Text, &t, p.span, "this pattern"),
            PK::Tuple(v) => { let ts: Vec<Type> = v.iter().map(|_| self.fresh()).collect(); self.coerce(&Type::Tuple(ts.clone()), &t, p.span, "this pattern"); for (x, t) in v.iter().zip(&ts) { self.pat(x, t) } }
            PK::List(v, r) => { let e = self.fresh(); let l = Type::List(Rc::new(e.clone())); self.coerce(&l, &t, p.span, "this pattern"); for x in v { self.pat(x, &e) } if let Some(Some((id, n))) = r { self.bind(*id, &n.text, l, false) } }
            PK::Ctor(q, v) => { let Some(c) = self.ctor(q) else { for x in v { self.pat(x, &Type::Never) } return };
                self.p.res[p.id as usize] = Res::Ctor(c); let i = self.p.ctors[c].clone(); let (ty, a) = self.inst_type(i.ty); self.coerce(&ty, &t, p.span, "this pattern");
                if v.len() != i.fields.len() { let h: Vec<_> = i.fields.iter().map(|f| f.0.clone()).collect(); self.err(Diag::new("E051", p.span, format!("`{}` has {} field(s), but the pattern has {}", i.name, i.fields.len(), v.len())).help(format!("write `{}({})`; use `_` for a field you do not need", i.name, h.join(", ")))) }
                let ft = self.p.field_types(c, &a); for (k, x) in v.iter().enumerate() { let t = ft.get(k).cloned().unwrap_or(Type::Never); self.pat(x, &t) } }
            PK::Record(q, fs, open) => { let Some(c) = self.ctor(q) else { return };
                self.p.res[p.id as usize] = Res::Ctor(c); let i = self.p.ctors[c].clone(); let (ty, a) = self.inst_type(i.ty); self.coerce(&ty, &t, p.span, "this pattern"); let ft = self.p.field_types(c, &a);
                for (n, x) in fs { match i.fields.iter().position(|f| f.0 == n.text) { Some(k) => { let t = ft[k].clone(); if let Some(x) = x { self.pat(x, &t) } } None => self.err(Diag::new("E051", n.span, format!("`{}` has no field `{}`", i.name, n.text))) } }
                let miss: Vec<_> = i.fields.iter().filter(|f| !fs.iter().any(|(n, _)| n.text == f.0)).map(|f| f.0.clone()).collect();
                if !open && !miss.is_empty() { self.err(Diag::new("E051", p.span, format!("the pattern leaves out {}", miss.join(", "))).help("end the pattern with `..` to ignore the other fields")) } }
        }
    }
    fn ctor(&mut self, q: &Path) -> Option<usize> {
        let m = self.module_of(q)?; let c = self.p.modules[m].ctors.get(&q.name).or_else(|| if q.module.is_none() { self.p.modules[0].ctors.get(&q.name) } else { None }).copied();
        if c.is_none() { let mut d = Diag::new("E024", q.span, format!("unknown constructor `{}`", q.name)); if let Some(s) = nearest(&q.name, self.p.modules[m].ctors.keys().chain(self.p.modules[0].ctors.keys()).map(|s| s.as_str())) { if q.module.is_none() { d = d.fix(q.span, s.clone()) } d = d.help(format!("did you mean `{}`?", s)) } self.err(d) }
        c
    }
    fn inst_type(&mut self, t: usize) -> (Type, Vec<Type>) { let a: Vec<Type> = (0..self.p.types[t].generics.len()).map(|_| self.fresh()).collect(); (Type::Named(t, a.clone()), a) }

    // ---- expressions
    fn check(&mut self, e: &Expr, t: &Type) { let a = self.infer(e, Some(t)); self.coerce(&a, t, tail(e).span, "this") }
    fn infer(&mut self, e: &Expr, exp: Option<&Type>) -> Type { let t = self.infer_(e, exp); self.p.ty[e.id as usize] = t.clone(); self.touched.push(e.id as usize); t }
    fn field(&mut self, t: &Type, n: &Name) -> Type {
        match self.prune(t) {
            Type::Never => Type::Never,
            Type::Named(k, a) if self.p.types[k].record => { let c = self.p.types[k].ctors[0]; match self.p.ctors[c].fields.iter().position(|f| f.0 == n.text) { Some(i) => self.p.field_types(c, &a)[i].clone(),
                None => { let fs: Vec<String> = self.p.ctors[c].fields.iter().map(|f| f.0.clone()).collect(); let mut d = Diag::new("E045", n.span, format!("`{}` has no field `{}`", self.p.types[k].name, n.text)).help(format!("its fields are {}", fs.join(", "))); if let Some(s) = nearest(&n.text, fs.iter().map(|s| s.as_str())) { d = d.fix(n.span, s) } self.err(d); Type::Never } } }
            Type::Var(_) => { self.err(Diag::new("E046", n.span, "the type of this value is not known yet").help("add a type annotation where the value is introduced")); Type::Never }
            o => { let s = self.show(&o); let ns = namespace(&self.p, &o); let mut d = Diag::new("E045", n.span, format!("{} has no field `{}`", s, n.text)); if ns.is_some_and(|x| self.p.modules[0].names.contains_key(&format!("{}.{}", x, n.text))) { d = d.fix(n.span.at_end(), "()").help("this is a method; call it with ()") } else if matches!(o, Type::Named(..)) { d = d.help("use `match` to look inside a value with several variants") } self.err(d); Type::Never }
        }
    }
    fn same_label(e: &Expr, n: &str) -> bool { match &e.kind { EK::Var(v) => v == n, EK::Field(_, f) => f.text == n, _ => false } }
    /// Checks arguments. Returns the effects of the functions passed to effect-polymorphic parameters.
    fn args(&mut self, name: &str, ps: &[(String, Type, bool)], inst: &[Type], args: &[Arg], sp: Span, user: bool) -> Effs {
        if ps.len() != args.len() { let l: Vec<_> = ps.iter().map(|p| format!("{}: {}", p.0, self.p.show(&p.1, &[]))).collect(); self.err(Diag::new("E047", sp, format!("`{}` takes {} argument(s), but {} given", name, ps.len(), args.len())).help(format!("its parameters are ({})", l.join(", ")))) }
        let mut eff = Effs::NONE; let mut done = vec![false; args.len()];
        // Check anonymous functions last, so that the other arguments have fixed their parameter types.
        for pass in 0..2 { for (i, a) in args.iter().enumerate() {
            let lam = matches!(a.e.kind, EK::Lambda(..)); if done[i] || (pass == 0 && lam) { continue } done[i] = true;
            let Some((pn, pt, un)) = ps.get(i) else { self.infer(&a.e, None); continue };
            let t = subst(pt, inst); let at = self.infer(&a.e, Some(&t)); self.coerce(&at, &t, tail(&a.e).span, &format!("argument `{}`", pn));
            if let (Type::Fn(_, _, pe), Type::Fn(_, _, ae)) = (pt, self.prune(&at)) { if pe.has(Effs::POLY) { eff = eff.or(ae) } }
            match &a.label {
                Some(l) if l.text != *pn => { let o = ps.iter().any(|p| p.0 == l.text); self.err(Diag::new("E048", l.span, format!("argument {} of `{}` is `{}`, not `{}`", i + 1, name, pn, l.text)).help(if o { "arguments are written in the order of the parameters" } else { "use the parameter's name" })) }
                None if user && !un && !Self::same_label(&a.e, pn) && ps.iter().filter(|p| p.1 == *pt).count() > 1 => { let s = self.p.show(pt, &[]); self.err(Diag::new("E048", a.e.span, format!("`{}` has several {} parameters, so this argument needs its name", name, s)).help(format!("write `{}: ...`", pn)).fix(a.e.span.at_start(), format!("{}: ", pn))) }
                _ => {}
            }
        } }
        eff
    }
    fn call_fn(&mut self, f: usize, recv: Option<&Expr>, args: &[Arg], sp: Span) -> Type {
        if self.m != PRELUDE && ["serve.begin", "serve.keep", "serve.attempt", "serve.checked"].contains(&self.p.funcs[f].name.as_str()) { self.err(Diag::new("E045", sp, format!("`{}` is internal", self.p.funcs[f].name)).help("use `serve.run`")) }
        let i = self.p.funcs[f].clone(); let inst: Vec<Type> = i.generics.iter().map(|_| self.fresh()).collect();
        let mut ps: Vec<(String, Type, bool)> = i.decl.params.iter().zip(&i.params).map(|(p, t)| (p.name.text.clone(), t.clone(), p.unlabeled)).collect();
        if let Some(r) = recv { let p = ps.remove(0); let t = self.p.ty[r.id as usize].clone(); self.coerce(&t, &subst(&p.1, &inst), r.span, "this") }
        let e = self.args(&i.name, &ps, &inst, args, sp, self.p.is_user(i.module));
        let nm = self.p.fn_name(f); self.perform(i.effs.minus(Effs::POLY).or(e), sp, &nm);
        subst(&i.ret, &inst)
    }
    fn call_ctor(&mut self, c: usize, args: &[Arg], sp: Span, exp: Option<&Type>) -> Type {
        let i = self.p.ctors[c].clone(); let (t, a) = self.inst_type(i.ty);
        if let Some(x) = exp { if let (Type::Named(n, xs), true) = (self.prune(x), true) { if n == i.ty { for (v, x) in a.iter().zip(&xs) { self.fits(v, x, false); } } } }
        if self.p.types[i.ty].record { self.err(Diag::new("E047", sp, format!("`{}` is a record; build it with `{} {{ field: value }}`", i.name, i.name))) }
        let ps: Vec<_> = i.fields.iter().map(|(n, t)| (n.clone(), t.clone(), false)).collect(); let u = self.p.is_user(self.p.types[i.ty].module);
        self.args(&i.name, &ps, &a, args, sp, u); t
    }
    fn is_module(&mut self, e: &Expr) -> Option<String> { if let EK::Var(n) = &e.kind { if self.lookup(n).is_none() && (self.p.modules[self.m].uses.contains(n) || ["console", "fs", "net", "clock", "random", "env", "json", "sim", "serve"].contains(&n.as_str())) { return Some(n.clone()) } } None }
    fn member(&mut self, m: &str, n: &Name) -> Option<Res> {
        if self.p.modules[self.m].uses.iter().any(|u| u == m) {
            let k = self.p.modules.iter().skip(2).position(|x| x.name == m).unwrap() + 2; let md = &self.p.modules[k];
            if let Some(f) = md.names.get(&n.text) { return Some(if self.p.funcs[*f].kind == FnKind::Const { Res::QualConst(*f) } else { Res::QualFn(*f) }) }
            if let Some(c) = md.ctors.get(&n.text) { return Some(Res::QualCtor(*c)) }
            let s = nearest(&n.text, md.names.keys().chain(md.ctors.keys()).map(|s| s.as_str())); let mut d = Diag::new("E024", n.span, format!("module `{}` has no `{}`", m, n.text)); if let Some(s) = s { d = d.fix(n.span, s) } self.err(d); return None
        }
        if let Some(f) = self.p.modules[0].names.get(&format!("{}.{}", m, n.text)) { return Some(Res::QualFn(*f)) }
        let pre = format!("{}.", m); let c: Vec<String> = self.p.modules[0].names.keys().filter_map(|k| k.strip_prefix(&pre)).map(String::from).collect(); let mut l = c.clone(); l.sort();
        let mut d = Diag::new("E024", n.span, format!("`{}` has no function `{}`", m, n.text)).help(format!("it has {}", l.join(", "))); if let Some(s) = nearest(&n.text, c.iter().map(|s| s.as_str())) { d = d.fix(n.span, s) } self.err(d); None
    }
    fn var(&mut self, e: &Expr, n: &str, exp: Option<&Type>) -> Type {
        if let Some(l) = self.lookup(n) {
            self.p.res[e.id as usize] = Res::Local(l); let i = self.p.locals[l].clone();
            for k in (0..self.frames.len()).rev() { if i.lambda == Some(self.frames[k].lambda) { break } let c = self.p.captures.entry(self.frames[k].lambda).or_default(); if !c.contains(&l) { c.push(l) } }
            return i.ty
        }
        if let Some(f) = self.p.modules[self.m].names.get(n).or_else(|| self.p.modules[0].names.get(n)).copied() {
            let i = self.p.funcs[f].clone();
            if i.kind == FnKind::Const { self.p.res[e.id as usize] = Res::Const(f); return i.ret }
            self.p.res[e.id as usize] = Res::Fn(f); let inst: Vec<Type> = i.generics.iter().map(|_| self.fresh()).collect();
            if i.effs.has(Effs::POLY) { self.err(Diag::new("E049", e.span, format!("`{}` takes a function, so it cannot be used as a value itself", n)).help("wrap the call in an anonymous function")) }
            return Type::Fn(i.params.iter().map(|t| subst(t, &inst)).collect(), Rc::new(subst(&i.ret, &inst)), i.effs)
        }
        if let Some(c) = self.p.modules[self.m].ctors.get(n).or_else(|| self.p.modules[0].ctors.get(n)).copied() { self.p.res[e.id as usize] = Res::Ctor(c); return self.ctor_value(c, e.span, exp) }
        if self.is_module(e).is_some() { self.err(Diag::new("E024", e.span, format!("`{}` is a module, not a value", n))) } else { self.unknown(&Name { text: n.into(), span: e.span }) }
        Type::Never
    }
    fn ctor_value(&mut self, c: usize, sp: Span, exp: Option<&Type>) -> Type {
        let i = self.p.ctors[c].clone(); let (t, a) = self.inst_type(i.ty); if let Some(x) = exp { if matches!(self.prune(x), Type::Named(n, _) if n == i.ty) { self.fits(&t, x, true); } }
        if self.p.types[i.ty].record { self.err(Diag::new("E047", sp, format!("`{}` is a record; build it with `{} {{ field: value }}`", i.name, i.name))); return t }
        if i.fields.is_empty() { t } else { Type::Fn(self.p.field_types(c, &a), Rc::new(t), Effs::NONE) }
    }
    fn join(&mut self, a: Type, b: &Expr, exp: Option<&Type>) -> Type {
        let hint = if self.prune(&a) == Type::Never { exp.cloned() } else { Some(a.clone()) };
        let t = self.infer(b, hint.as_ref()); if self.prune(&a) == Type::Never { return t } self.coerce(&t, &a, tail(b).span, "this branch"); a
    }
    fn infer_(&mut self, e: &Expr, exp: Option<&Type>) -> Type {
        match &e.kind {
            EK::Int(_) => Type::Int, EK::Float(_) => Type::Float, EK::Bool(_) => Type::Bool, EK::Unit => Type::Unit,
            EK::Str(ps) => { for p in ps { if let StrPart::Expr(x) = p { let t = self.infer(x, None); if matches!(self.prune(&t), Type::Fn(..)) { self.err(Diag::new("E040", x.span, "a function cannot be shown as text")) } } } Type::Text }
            EK::Var(n) => self.var(e, n, exp),
            EK::List(v) => { let t = match exp.map(|t| self.prune(t)) { Some(Type::List(t)) => (*t).clone(), _ => self.fresh() }; for x in v { let a = self.infer(x, Some(&t)); self.coerce(&a, &t, x.span, "this element") } Type::List(Rc::new(t)) }
            EK::Tuple(v) => { let h = match exp.map(|t| self.prune(t)) { Some(Type::Tuple(t)) if t.len() == v.len() => t, _ => vec![] }; Type::Tuple(v.iter().enumerate().map(|(i, x)| self.infer(x, h.get(i))).collect()) }
            EK::Range(a, b) => { self.check(a, &Type::Int); self.check(b, &Type::Int); Type::List(Rc::new(Type::Int)) }
            EK::Neg(a) => { let t = self.infer(a, exp); match self.prune(&t) { Type::Float => Type::Float, _ => { self.coerce(&t, &Type::Int, a.span, "this"); Type::Int } } }
            EK::Not(a) => { self.check(a, &Type::Bool); Type::Bool }
            EK::Bin(op, a, b) => self.bin(*op, a, b, e.span),
            EK::If(c, t, f) => {
                self.check(c, &Type::Bool);
                match f { None => { let x = self.block(t, Some(&Type::Unit)); let sp = t.last.as_ref().map_or(t.span, |l| tail(l).span); if !self.fits(&x, &Type::Unit, true) { let s = self.show(&x); self.err(Diag::new("E040", sp, format!("an `if` without `else` has no value, but this is {}", s)).help("add an `else` branch, or write `return` in front of the value")) } Type::Unit }
                    Some(f) => { let a = self.block(t, exp); self.join(a, f, exp) } }
            }
            EK::Block(b) => self.block(b, exp),
            EK::Match(s, arms) => {
                let st = self.infer(s, None); let mut t = Type::Never; let mut rows: Vec<Vec<exhaust::P>> = vec![];
                if arms.is_empty() { self.err(Diag::new("E050", e.span, "this match has no arms")) }
                for a in arms {
                    let n = self.diags.len(); self.scopes.push(HashMap::new()); self.pat(&a.pat, &st);
                    if n == self.diags.len() { let l = vec![exhaust::lower(&self.p, &a.pat)]; let z = self.zonk(&st, true);
                        let mut fuel = 20000; if exhaust::useful(&self.p, &rows, &l, &[z], &mut fuel).is_none() && fuel > 0 { self.err(Diag::new("E052", a.pat.span, "this arm can never be reached")) } if a.guard.is_none() { rows.push(l) } } else { rows.push(vec![exhaust::P::Wild]) }
                    if let Some(g) = &a.guard { self.check(g, &Type::Bool); }
                    t = self.join(t, &a.body, exp); self.scopes.pop();
                }
                let z = self.zonk(&st, true); let mut fuel = 50000;
                if z != Type::Never && !arms.is_empty() { if let Some(w) = exhaust::useful(&self.p, &rows, &[exhaust::P::Wild], &[z], &mut fuel) { self.err(Diag::new("E050", s.span, format!("this match does not handle {}", w[0])).help(format!("add an arm: `{} => ...`", w[0]))) } else if fuel == 0 { self.err(Diag::new("E050", s.span, "this match is too complex to check; add a `_` arm")) } }
                t
            }
            EK::Lambda(ps, b) => {
                let (hp, hr) = match exp.map(|t| self.prune(t)) { Some(Type::Fn(p, r, _)) => (p, Some((*r).clone())), _ => (vec![], None) };
                let r = hr.clone().unwrap_or_else(|| self.fresh());
                self.frames.push(Frame { lambda: e.id, effs: Effs::NONE, ret: r.clone() }); self.scopes.push(HashMap::new()); let lo = std::mem::replace(&mut self.loops, 0); self.p.captures.entry(e.id).or_default();
                let mut pt = vec![]; for (i, (n, t)) in ps.iter().enumerate() { let t = match t { Some(t) => self.conv(t, false), None => hp.get(i).cloned().unwrap_or_else(|| self.fresh()) }; self.bind(e.id + 1 + i as u32, &n.text, t.clone(), false); pt.push(t) }
                let t = self.infer(b, Some(&r)); self.coerce(&t, &r, tail(b).span, "the result of this function");
                self.scopes.pop(); self.loops = lo; let f = self.frames.pop().unwrap(); Type::Fn(pt, Rc::new(r), f.effs)
            }
            EK::Record(q, base, fs) => {
                let Some(c) = self.ctor(q) else { for f in fs { self.infer(&f.1, None); } return Type::Never };
                self.p.res[e.id as usize] = Res::Ctor(c); let i = self.p.ctors[c].clone(); let (t, a) = self.inst_type(i.ty); if let Some(x) = exp { if matches!(self.prune(x), Type::Named(n, _) if n == i.ty) { self.fits(&t, x, true); } }
                if !self.p.types[i.ty].record { self.err(Diag::new("E047", q.span, format!("`{}` is a variant; write `{}(...)`", i.name, i.name))) }
                if let Some(b) = base { self.check(b, &t) }
                let ft = self.p.field_types(c, &a);
                for (k, (n, x)) in fs.iter().enumerate() { if fs[..k].iter().any(|f| f.0.text == n.text) { self.err(Diag::new("E021", n.span, format!("field `{}` is given twice", n.text))) }
                    match i.fields.iter().position(|f| f.0 == n.text) { Some(k) => { let at = self.infer(x, Some(&ft[k])); self.coerce(&at, &ft[k], tail(x).span, &format!("field `{}`", n.text)) } None => { self.infer(x, None); self.field(&t, n); } } }
                let miss: Vec<_> = i.fields.iter().filter(|f| !fs.iter().any(|(n, _)| n.text == f.0)).map(|f| f.0.clone()).collect();
                if base.is_none() && !miss.is_empty() { self.err(Diag::new("E047", q.span, format!("`{}` also needs {}", i.name, miss.join(", ")))) }
                t
            }
            EK::Field(b, n) => {
                if let Some(m) = self.is_module(b) { return match self.member(&m, n) { Some(r @ Res::QualConst(f)) => { self.p.res[e.id as usize] = r; self.p.funcs[f].ret.clone() } Some(r @ Res::QualCtor(c)) => { self.p.res[e.id as usize] = r; self.ctor_value(c, e.span, exp) }
                    Some(r @ Res::QualFn(f)) => { self.p.res[e.id as usize] = r; let i = self.p.funcs[f].clone(); if i.effs.has(Effs::POLY) { self.err(Diag::new("E049", e.span, "a function that takes a function cannot be used as a value itself")) } let inst: Vec<Type> = i.generics.iter().map(|_| self.fresh()).collect(); Type::Fn(i.params.iter().map(|t| subst(t, &inst)).collect(), Rc::new(subst(&i.ret, &inst)), i.effs) } _ => Type::Never } }
                let t = self.infer(b, None); self.field(&t, n)
            }
            EK::Index(b, i) => { let t = self.infer(b, None); let r = self.elem(&t, e.span); if r != Type::Never { self.check(i, &Type::Int) } else { self.infer(i, None); } r }
            EK::Call(f, args) => {
                if let EK::Var(n) = &f.kind { if self.lookup(n).is_none() {
                    if let Some(g) = self.p.modules[self.m].names.get(n).or_else(|| self.p.modules[0].names.get(n)).copied() { if self.p.funcs[g].kind != FnKind::Const { self.p.res[f.id as usize] = Res::Fn(g); return self.call_fn(g, None, args, e.span) } }
                    else if let Some(c) = self.p.modules[self.m].ctors.get(n).or_else(|| self.p.modules[0].ctors.get(n)).copied() { self.p.res[f.id as usize] = Res::Ctor(c); return self.call_ctor(c, args, e.span, exp) }
                } }
                let t = self.infer(f, None);
                match self.prune(&t) {
                    Type::Fn(p, r, eff) => { let ps: Vec<_> = p.iter().enumerate().map(|(i, t)| (format!("#{}", i + 1), t.clone(), true)).collect(); for a in args { if let Some(l) = &a.label { self.err(Diag::new("E048", l.span, "a function value has no parameter names").fix(Span { end: a.e.span.start, ..l.span }, "")) } }
                        let plain: Vec<Arg> = args.iter().map(|a| Arg { label: None, e: a.e.clone() }).collect(); self.args("this function", &ps, &[], &plain, e.span, false); let n = self.p.sources.text(f.span).to_string(); self.perform(eff, e.span, &n); (*r).clone() }
                    Type::Never => { for a in args { self.infer(&a.e, None); } Type::Never }
                    o => { let s = self.show(&o); for a in args { self.infer(&a.e, None); } self.err(Diag::new("E047", f.span, format!("this is {}, not a function", s))); Type::Never }
                }
            }
            EK::Method(r, n, args) => {
                if let Some(m) = self.is_module(r) { return match self.member(&m, n) {
                    Some(q @ Res::QualFn(f)) => { self.p.res[e.id as usize] = q; self.call_fn(f, None, args, e.span) } Some(q @ Res::QualCtor(c)) => { self.p.res[e.id as usize] = q; self.call_ctor(c, args, e.span, exp) }
                    x => { if x.is_some() { self.err(Diag::new("E047", n.span, "a constant cannot be called")) } for a in args { self.infer(&a.e, None); } Type::Never } } }
                let t = self.infer(r, None); let t = self.prune(&t);
                if t == Type::Never { for a in args { self.infer(&a.e, None); } return Type::Never }
                if let Some(ns) = namespace(&self.p, &t) { if let Some(f) = self.p.modules[0].names.get(&format!("{}.{}", ns, n.text)).copied() { self.p.res[e.id as usize] = Res::Fn(f); return self.call_fn(f, Some(r), args, e.span) } }
                for a in args { self.infer(&a.e, None); }
                let s = self.show(&t); let mut d;
                if matches!(t, Type::Var(_)) { d = Diag::new("E046", r.span, "the type of this value is not known yet").help("add a type annotation where the value is introduced") }
                else {
                    d = Diag::new("E045", n.span, format!("{} has no method `{}`", s, n.text)); let ns = namespace(&self.p, &t).unwrap_or(""); let pre = format!("{}.", ns); let mut c: Vec<String> = self.p.modules[0].names.keys().filter_map(|k| k.strip_prefix(&pre)).map(String::from).collect(); c.sort();
                    let user = self.p.modules[self.m].names.contains_key(&n.text);
                    if user { d = d.help(format!("methods are built in only; call your function as `{}({}{})`", n.text, self.p.sources.text(r.span), if args.is_empty() { "" } else { ", ..." })) }
                    else if matches!(n.text.as_str(), "to_string" | "toString" | "str") { let x = self.p.sources.text(r.span).to_string(); d = d.help("show any value with interpolation: \"{value}\""); if !x.contains('"') { d = d.fix(e.span, format!("\"{{{}}}\"", x)) } }
                    else if matches!(n.text.as_str(), "unwrap" | "expect") { d = d.help("handle the missing case with `match`, `?` or `.unwrap_or(default)`") }
                    else if self.p.modules[self.m].uses.iter().any(|_| false) {}
                    else if let Some(a) = ALIASES.iter().filter(|a| distance(a.0, &n.text) <= n.text.len() / 3 && (a.0.len() > 4 || a.0 == n.text)).find(|a| c.iter().any(|x| x == a.1)).map(|a| a.1.to_string()).or_else(|| nearest(&n.text, c.iter().map(|s| s.as_str()))) { d = d.help(format!("did you mean `{}`?", a)).fix(n.span, a) }
                    else if let (Type::Named(k, _), true) = (&t, c.is_empty()) { if self.p.types[*k].record { d = d.help("this record has no methods; read a field without ()") } else { d = d.help("use `match`") } }
                    else { d = d.help(format!("its methods are {}", c.join(", "))) }
                }
                self.err(d); Type::Never
            }
            EK::Try(x) => {
                let t = self.infer(x, None); let ret = self.frames.last().map_or(self.ret.clone(), |f| f.ret.clone()); let (opt, res) = (self.p.prelude_type("Option"), self.p.prelude_type("Result"));
                match self.prune(&t) {
                    Type::Named(n, a) if n == res => { let v = self.fresh(); let want = Type::Named(res, vec![v, a[1].clone()]);
                        if !self.fits(&want, &ret, true) { let (s, w) = (self.show(&ret), self.show(&a[1])); self.err(Diag::new("E053", e.span, format!("`?` returns an error of type {}, but the enclosing function returns {}", w, s)).help("make the function return a Result with this error type, or convert the error with `.map_err(...)`")) } a[0].clone() }
                    Type::Named(n, a) if n == opt => { let v = self.fresh(); if !self.fits(&Type::Named(opt, vec![v]), &ret, true) { let s = self.show(&ret); self.err(Diag::new("E053", e.span, format!("`?` returns None, but the enclosing function returns {}", s)).help("turn it into a Result with `.ok_or(\"what is missing\")?`")) } a[0].clone() }
                    Type::Never => Type::Never,
                    o => { let s = self.show(&o); self.err(Diag::new("E053", e.span, format!("`?` needs an Option or a Result, but this is {}", s)).fix(Span { start: e.span.end - 1, ..e.span }, "")); o }
                }
            }
            EK::Return(v) => {
                let ret = self.frames.last().map_or(self.ret.clone(), |f| f.ret.clone()); self.ret_seen = true;
                if self.what == "a test" && self.frames.is_empty() && v.is_some() { self.err(Diag::new("E040", e.span, "a test returns no value")) }
                match v { Some(v) => self.check(v, &ret), None => self.coerce(&Type::Unit, &ret, e.span, "this `return`") } Type::Never
            }
            EK::Break | EK::Continue => { if self.loops == 0 { self.err(Diag::new("E054", e.span, "this is not inside a loop")) } Type::Never }
        }
    }
    fn bin(&mut self, op: Bin, a: &Expr, b: &Expr, sp: Span) -> Type {
        use Bin::*;
        if matches!(op, And | Or) { self.check(a, &Type::Bool); self.check(b, &Type::Bool); return Type::Bool }
        let ta = self.infer(a, None); let ta = self.prune(&ta); let tb = self.infer(b, Some(&ta)); let tb = self.prune(&tb);
        let cmp = matches!(op, Eq | Ne | Lt | Le | Gt | Ge);
        if matches!((&ta, &tb), (Type::Int, Type::Float) | (Type::Float, Type::Int)) {
            let x = if ta == Type::Int { a } else { b }; let mut d = Diag::new("E040", sp, format!("`{}` needs two values of the same type, but got {} and {}", op.sym(), self.show(&ta), self.show(&tb))).help("convert explicitly with `.to_float()`");
            d = if let EK::Int(i) = x.kind { d.fix(x.span, format!("{:?}", i as f64)) } else { d.fix(x.span.at_start(), "(").fix(x.span.at_end(), ").to_float()") }; self.err(d); return if cmp { Type::Bool } else { Type::Float }
        }
        if op == Add && (ta == Type::Text || tb == Type::Text) { let mut d = Diag::new("E040", sp, "text is not joined with `+`").help("use interpolation: \"{a}{b}\"");
            if let (EK::Var(x), EK::Var(y)) = (&a.kind, &b.kind) { d = d.fix(sp, format!("\"{{{}}}{{{}}}\"", x, y)) } self.err(d); return Type::Text }
        if op == Add && matches!(ta, Type::List(_)) { self.err(Diag::new("E040", sp, "lists are not joined with `+`").help("use `.concat(other)` or `.push(item)`")); return ta }
        self.coerce(&tb, &ta, b.span, "the right side"); let t = self.prune(&ta); let t = if t == Type::Never { self.prune(&tb) } else { t };
        match op {
            Eq | Ne => { if matches!(t, Type::Fn(..)) { self.err(Diag::new("E040", sp, "functions cannot be compared")) } Type::Bool }
            Lt | Le | Gt | Ge => { if !matches!(t, Type::Int | Type::Float | Type::Text | Type::Never) { let s = self.show(&t); self.err(Diag::new("E040", sp, format!("`{}` compares Int, Float or Text, not {}", op.sym(), s)).help("order other values with `compare(a, b)`")) } Type::Bool }
            _ => { if !matches!(t, Type::Int | Type::Float | Type::Never) { let s = self.show(&t); self.err(Diag::new("E040", sp, format!("`{}` works on Int or Float, not {}", op.sym(), s))); return Type::Never } t }
        }
    }
}
fn has_var(t: &Type) -> bool { match t { Type::Var(_) => true, Type::List(t) => has_var(t), Type::Map(a, b) => has_var(a) || has_var(b), Type::Tuple(v) | Type::Named(_, v) => v.iter().any(has_var), Type::Fn(p, r, _) => p.iter().any(has_var) || has_var(r), _ => false } }
/// The expression whose value becomes the value of `e`; errors point there rather than at a whole block.
fn tail(e: &Expr) -> &Expr { match &e.kind { EK::Block(b) => b.last.as_ref().map_or(e, |l| tail(l)), _ => e } }
pub fn namespace(p: &Program, t: &Type) -> Option<&'static str> {
    Some(match t { Type::Int => "Int", Type::Float => "Float", Type::Text => "Text", Type::List(_) => "List", Type::Map(..) => "Map", Type::Named(n, _) if *n == p.prelude_type("Option") => "Option", Type::Named(n, _) if *n == p.prelude_type("Result") => "Result", _ => return None })
}
