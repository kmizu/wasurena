use crate::diag::Span;
#[derive(Clone, Debug)]
pub struct Name { pub text: String, pub span: Span }
/// `module.name`, or just `name`.
#[derive(Clone, Debug)]
pub struct Path { pub module: Option<String>, pub name: String, pub span: Span }
#[derive(Clone, Debug)]
pub enum TypeExpr { Path(Path, Vec<TypeExpr>), Fn(Vec<TypeExpr>, Box<TypeExpr>, Vec<Name>, Span), Tuple(Vec<TypeExpr>, Span) }
impl TypeExpr { pub fn span(&self) -> Span { match self { TypeExpr::Path(p, a) => a.last().map_or(p.span, |x| p.span.to(x.span())), TypeExpr::Fn(.., s) | TypeExpr::Tuple(_, s) => *s } } }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bin { Add, Sub, Mul, Div, Rem, Eq, Ne, Lt, Le, Gt, Ge, And, Or }
impl Bin { pub fn sym(self) -> &'static str { use Bin::*; match self { Add => "+", Sub => "-", Mul => "*", Div => "/", Rem => "%", Eq => "==", Ne => "!=", Lt => "<", Le => "<=", Gt => ">", Ge => ">=", And => "&&", Or => "||" } }
    pub fn prec(self) -> u8 { use Bin::*; match self { Or => 1, And => 2, Eq | Ne | Lt | Le | Gt | Ge => 3, Add | Sub => 5, Mul | Div | Rem => 6 } } }
#[derive(Clone, Debug)]
pub struct Expr { pub id: u32, pub span: Span, pub kind: EK }
#[derive(Clone, Debug)]
pub struct Arg { pub label: Option<Name>, pub e: Expr }
#[derive(Clone, Debug)]
pub enum StrPart { Lit(String), Expr(Expr) }
#[derive(Clone, Debug)]
pub enum EK {
    Int(i64), Float(f64), Bool(bool), Str(Vec<StrPart>), Unit, Var(String),
    List(Vec<Expr>), Tuple(Vec<Expr>), Record(Path, Option<Box<Expr>>, Vec<(Name, Expr)>),
    Call(Box<Expr>, Vec<Arg>), Method(Box<Expr>, Name, Vec<Arg>), Field(Box<Expr>, Name), Index(Box<Expr>, Box<Expr>),
    Neg(Box<Expr>), Not(Box<Expr>), Bin(Bin, Box<Expr>, Box<Expr>), Range(Box<Expr>, Box<Expr>),
    If(Box<Expr>, Block, Option<Box<Expr>>), Match(Box<Expr>, Vec<Arm>), Lambda(Vec<(Name, Option<TypeExpr>)>, Box<Expr>), Block(Block),
    Try(Box<Expr>), Return(Option<Box<Expr>>), Break, Continue,
}
#[derive(Clone, Debug)]
pub struct Arm { pub pat: Pat, pub guard: Option<Expr>, pub body: Expr }
#[derive(Clone, Debug)]
pub struct Block { pub stmts: Vec<Stmt>, pub last: Option<Box<Expr>>, pub span: Span }
#[derive(Clone, Debug)]
pub struct Pat { pub id: u32, pub span: Span, pub kind: PK }
#[derive(Clone, Debug)]
pub enum PK { Wild, Bind(String), Int(i64), Bool(bool), Str(String), Tuple(Vec<Pat>), Ctor(Path, Vec<Pat>), Record(Path, Vec<(Name, Option<Pat>)>, bool), List(Vec<Pat>, Option<Option<(u32, Name)>>) }
#[derive(Clone, Debug)]
pub enum Seg { Field(Name), Index(Expr) }
#[derive(Clone, Debug)]
pub struct Stmt { pub span: Span, pub kind: SK }
#[derive(Clone, Debug)]
pub enum SK {
    Let(Pat, Option<TypeExpr>, Expr), Var(u32, Name, Option<TypeExpr>, Expr),
    /// The id carries the resolution of the assigned variable. With an operator, the value is the full `target op rhs`.
    Assign(u32, Name, Vec<Seg>, Option<Bin>, Expr),
    Expr(Expr), While(Expr, Vec<Expr>, Block), For(Pat, Expr, Block), Assert(Expr),
}
#[derive(Clone, Debug)]
pub struct Param { pub id: u32, pub name: Name, pub ty: TypeExpr, pub unlabeled: bool }
#[derive(Clone, Debug)]
pub struct FnDecl { pub name: Name, pub generics: Vec<Name>, pub params: Vec<Param>, pub ret: Option<TypeExpr>, pub uses: Vec<Name>, pub requires: Vec<Expr>, pub ensures: Vec<Expr>, pub result_id: u32, pub body: Option<Block>, pub span: Span, pub sig: Span }
#[derive(Clone, Debug)]
pub struct Variant { pub name: Name, pub fields: Vec<(Name, TypeExpr)> }
#[derive(Clone, Debug)]
pub enum TypeBody { Sum(Vec<Variant>), Record(Vec<(Name, TypeExpr)>) }
#[derive(Clone, Debug)]
pub struct TypeDecl { pub name: Name, pub generics: Vec<Name>, pub body: TypeBody, pub inv: Option<Expr>, pub inv_ids: Vec<u32>, pub span: Span }
#[derive(Clone, Debug)]
pub enum Item {
    Use(Name, Span), Type(TypeDecl), Fn(FnDecl),
    Const(Name, TypeExpr, Expr, Span), Test(String, Span, Option<Expr>, Block, Span),
}
impl Item { pub fn span(&self) -> Span { match self { Item::Use(_, s) | Item::Const(.., s) | Item::Test(.., s) => *s, Item::Type(t) => t.span, Item::Fn(f) => f.span } } }
