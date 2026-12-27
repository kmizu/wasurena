//! Types, effects, and the tables that the checker produces for the later stages.
use crate::{ast::*, diag::*};
use std::{collections::HashMap, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub struct Effs(pub u16);
pub const EFFECTS: &[(&str, u16)] = &[("console", 1), ("fs.read", 2), ("fs.write", 4), ("net", 8), ("clock", 16), ("random", 32), ("env", 64), ("sim", 128), ("serve", 256)];
impl Effs {
    pub const NONE: Effs = Effs(0);
    /// "Whatever the function passed in does": the effect of calling a function-typed parameter.
    pub const POLY: Effs = Effs(1 << 15);
    pub const TEST: Effs = Effs(0x1ff);
    pub fn or(self, o: Effs) -> Effs { Effs(self.0 | o.0) }
    pub fn minus(self, o: Effs) -> Effs { Effs(self.0 & !o.0) }
    pub fn within(self, o: Effs) -> bool { self.0 & !o.0 == 0 }
    pub fn has(self, o: Effs) -> bool { self.0 & o.0 != 0 }
    pub fn is_empty(self) -> bool { self.0 == 0 }
    pub fn parse(s: &str) -> Option<Effs> { if s == "fs" { return Some(Effs(6)); } EFFECTS.iter().find(|e| e.0 == s).map(|e| Effs(e.1)) }
    pub fn names(self) -> Vec<&'static str> { EFFECTS.iter().filter(|e| self.0 & e.1 != 0).map(|e| e.0).collect() }
}
impl std::fmt::Display for Effs { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(&self.names().join(", ")) } }

#[derive(Clone, Debug, PartialEq)]
pub enum Type { Int, Float, Bool, Text, Unit, Never, List(Rc<Type>), Map(Rc<Type>, Rc<Type>), Tuple(Vec<Type>), Named(usize, Vec<Type>), Fn(Vec<Type>, Rc<Type>, Effs), Param(usize), Var(usize) }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Res { None, Local(usize), Fn(usize), Ctor(usize), Const(usize), /** `module.f(...)`: a `Method` node whose receiver is a module */ QualFn(usize), QualCtor(usize), QualConst(usize) }

#[derive(Clone, Debug)]
pub struct TypeInfo { pub name: String, pub module: usize, pub generics: Vec<String>, pub record: bool, pub ctors: Vec<usize>, pub decl: Rc<TypeDecl> }
#[derive(Clone, Debug)]
pub struct CtorInfo { pub name: String, pub ty: usize, pub tag: usize, pub fields: Vec<(String, Type)> }
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FnKind { Normal, Extern, Const }
#[derive(Clone, Debug)]
pub struct FuncInfo { pub name: String, pub module: usize, pub generics: Vec<String>, pub params: Vec<Type>, pub ret: Type, pub effs: Effs, pub kind: FnKind, pub decl: Rc<FnDecl> }
#[derive(Clone, Debug)]
pub struct TestInfo { pub name: String, pub module: usize, pub world: Option<Rc<Expr>>, pub body: Rc<Block>, pub span: Span }
#[derive(Clone, Debug)]
pub struct Local { pub name: String, pub ty: Type, pub mutable: bool, pub lambda: Option<u32> }

#[derive(Default, Clone, Debug)]
pub struct Module { pub name: String, pub file: u16, pub uses: Vec<String>, pub names: HashMap<String, usize>, pub types: HashMap<String, usize>, pub ctors: HashMap<String, usize> }
#[derive(Default, Clone, Debug)]
pub struct Program {
    pub sources: Sources, pub modules: Vec<Module>, pub types: Vec<TypeInfo>, pub ctors: Vec<CtorInfo>, pub funcs: Vec<FuncInfo>, pub tests: Vec<TestInfo>,
    pub ty: Vec<Type>, pub res: Vec<Res>, pub locals: Vec<Local>, pub captures: HashMap<u32, Vec<usize>>,
    /// The local that each pattern, parameter or `var` id binds.
    pub binds: HashMap<u32, usize>,
}
pub const PRELUDE: usize = 0;
pub const MAIN: usize = 1;
impl Program {
    pub fn is_user(&self, module: usize) -> bool { module != PRELUDE }
    pub fn fn_name(&self, f: usize) -> String { self.qual(self.funcs[f].module, &self.funcs[f].name) }
    fn qual(&self, m: usize, n: &str) -> String { if m <= MAIN { n.into() } else { format!("{}.{}", self.modules[m].name, n) } }
    pub fn type_name(&self, t: usize) -> String { self.qual(self.types[t].module, &self.types[t].name) }
    pub fn find_fn(&self, n: &str) -> Option<usize> {
        if let Some(f) = self.modules.get(MAIN).and_then(|m| m.names.get(n)) { return Some(*f); }
        if let Some(f) = self.modules[PRELUDE].names.get(n) { return Some(*f); }
        let (m, n) = n.split_once('.')?;
        self.modules.iter().skip(2).find(|x| x.name == m).and_then(|x| x.names.get(n)).copied()
    }
    pub fn prelude_type(&self, n: &str) -> usize { self.modules[PRELUDE].types[n] }
    pub fn prelude_ctor(&self, n: &str) -> usize { self.modules[PRELUDE].ctors[n] }
    pub fn show(&self, t: &Type, g: &[String]) -> String {
        let l = |v: &[Type]| v.iter().map(|t| self.show(t, g)).collect::<Vec<_>>().join(", ");
        match t {
            Type::Int => "Int".into(), Type::Float => "Float".into(), Type::Bool => "Bool".into(), Type::Text => "Text".into(), Type::Unit => "Unit".into(), Type::Never => "Never".into(),
            Type::List(t) => format!("List<{}>", self.show(t, g)), Type::Map(k, v) => format!("Map<{}, {}>", self.show(k, g), self.show(v, g)),
            Type::Tuple(v) => format!("({})", l(v)),
            Type::Named(n, a) => if a.is_empty() { self.type_name(*n) } else { format!("{}<{}>", self.type_name(*n), l(a)) },
            Type::Fn(p, r, e) => { let u = e.minus(Effs::POLY); format!("fn({}) -> {}{}", l(p), self.show(r, g), if u.is_empty() { String::new() } else { format!(" uses {}", u) }) }
            Type::Param(i) => g.get(*i).cloned().unwrap_or_else(|| format!("T{}", i)), Type::Var(_) => "_".into(),
        }
    }
    pub fn field_types(&self, ctor: usize, args: &[Type]) -> Vec<Type> { self.ctors[ctor].fields.iter().map(|(_, t)| subst(t, args)).collect() }
    /// The one-line interface of a function: everything a caller needs to know.
    pub fn signature(&self, f: usize) -> String {
        let i = &self.funcs[f]; let d = &i.decl;
        if i.kind == FnKind::Const { return format!("const {}: {}", self.fn_name(f), self.show(&i.ret, &[])); }
        let g = if i.generics.is_empty() { String::new() } else { format!("<{}>", i.generics.join(", ")) };
        let ps: Vec<String> = d.params.iter().zip(&i.params).map(|(p, t)| format!("{}{}: {}", if p.unlabeled { "_ " } else { "" }, p.name.text, self.show(t, &i.generics))).collect();
        let mut s = format!("fn {}{}({}) -> {}", self.fn_name(f), g, ps.join(", "), self.show(&i.ret, &i.generics));
        let e = i.effs.minus(Effs::POLY); if !e.is_empty() { s += &format!(" uses {}", e) }
        for r in &d.requires { s += &format!(" requires {}", self.sources.text(r.span)) }
        for r in &d.ensures { s += &format!(" ensures {}", self.sources.text(r.span)) }
        s
    }
}
pub fn subst(t: &Type, a: &[Type]) -> Type {
    match t {
        Type::Param(i) => a.get(*i).cloned().unwrap_or(Type::Param(*i)),
        Type::List(t) => Type::List(Rc::new(subst(t, a))), Type::Map(k, v) => Type::Map(Rc::new(subst(k, a)), Rc::new(subst(v, a))),
        Type::Tuple(v) => Type::Tuple(v.iter().map(|t| subst(t, a)).collect()), Type::Named(n, v) => Type::Named(*n, v.iter().map(|t| subst(t, a)).collect()),
        Type::Fn(p, r, e) => Type::Fn(p.iter().map(|t| subst(t, a)).collect(), Rc::new(subst(r, a)), *e), t => t.clone(),
    }
}
