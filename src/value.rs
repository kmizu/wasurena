use std::{cmp::Ordering, fmt::Write, rc::Rc};
#[derive(Clone, Debug)]
pub enum Value { Unit, Bool(bool), Int(i64), Float(f64), Text(Rc<String>), List(Rc<Vec<Value>>), Map(Rc<crate::pmap::PMap<Value, Value>>), /** A constructor without fields */ Enum(u32), Data(Rc<Data>), Fn(Rc<Closure>) }
#[derive(Clone, Debug)]
pub struct Data { pub ctor: u32, pub fields: Vec<Value> }
#[derive(Clone, Debug)]
pub struct Closure { pub code: u32, pub caps: Vec<Value> }
pub const TUPLE: u32 = u32::MAX;
// Constructor numbers of prelude types. The prelude is always loaded first, and `ids_match_prelude` checks them.
pub const SOME: u32 = 0; pub const NONE: u32 = 1; pub const OK: u32 = 2; pub const ERR: u32 = 3; pub const JNULL: u32 = 4; pub const JBOOL: u32 = 5; pub const JINT: u32 = 6; pub const JFLOAT: u32 = 7; pub const JTEXT: u32 = 8; pub const JLIST: u32 = 9; pub const JOBJ: u32 = 10; pub const RESPONSE: u32 = 11; pub const WORLD: u32 = 12; pub const REQUEST: u32 = 13; pub const REPLY: u32 = 14;
pub const PRELUDE_CTORS: &[&str] = &["Some", "None", "Ok", "Err", "JsonNull", "JsonBool", "JsonInt", "JsonFloat", "JsonText", "JsonList", "JsonObject", "Response", "World", "Request", "Reply"];

impl Value {
    pub fn text(s: impl Into<String>) -> Value { Value::Text(Rc::new(s.into())) }
    pub fn list(v: Vec<Value>) -> Value { Value::List(Rc::new(v)) }
    pub fn data(ctor: u32, fields: Vec<Value>) -> Value { if fields.is_empty() && ctor != TUPLE { Value::Enum(ctor) } else { Value::Data(Rc::new(Data { ctor, fields })) } }
    pub fn some(v: Option<Value>) -> Value { match v { Some(v) => Value::data(SOME, vec![v]), None => Value::Enum(NONE) } }
    pub fn result(r: Result<Value, String>) -> Value { match r { Ok(v) => Value::data(OK, vec![v]), Err(e) => Value::data(ERR, vec![Value::text(e)]) } }
    #[inline(always)]
    pub fn int(&self) -> i64 { if let Value::Int(i) = self { *i } else { unreachable!("Int expected, got {:?}", self) } }
    pub fn str(&self) -> &str { if let Value::Text(s) = self { s } else { unreachable!("Text expected, got {:?}", self) } }
    pub fn ctor(&self) -> u32 { match self { Value::Enum(c) => *c, Value::Data(d) => d.ctor, _ => unreachable!("data expected, got {:?}", self) } }
    fn rank(&self) -> u8 { match self { Value::Unit => 0, Value::Bool(_) => 1, Value::Int(_) => 2, Value::Float(_) => 3, Value::Text(_) => 4, Value::List(_) => 5, Value::Map(_) => 6, Value::Enum(_) | Value::Data(_) => 7, Value::Fn(_) => 8 } }
}
/// A total order on floats in which 0.0 equals -0.0 and NaN equals itself, so that values can be map keys.
pub fn fcmp(a: f64, b: f64) -> Ordering { a.partial_cmp(&b).unwrap_or_else(|| a.is_nan().cmp(&b.is_nan())) }
impl Ord for Value {
    fn cmp(&self, o: &Value) -> Ordering {
        use Value::*;
        match (self, o) {
            (Unit, Unit) => Ordering::Equal, (Bool(a), Bool(b)) => a.cmp(b), (Int(a), Int(b)) => a.cmp(b), (Float(a), Float(b)) => fcmp(*a, *b), (Text(a), Text(b)) => a.cmp(b),
            (List(a), List(b)) => a.cmp(b), (Map(a), Map(b)) => a.cmp(b), (Fn(a), Fn(b)) => a.code.cmp(&b.code).then_with(|| a.caps.cmp(&b.caps)),
            (Data(a), Data(b)) => a.ctor.cmp(&b.ctor).then_with(|| a.fields.cmp(&b.fields)),
            (Enum(_) | Data(_), Enum(_) | Data(_)) => self.ctor().cmp(&o.ctor()), _ => self.rank().cmp(&o.rank()),
        }
    }
}
impl PartialOrd for Value { fn partial_cmp(&self, o: &Value) -> Option<Ordering> { Some(self.cmp(o)) } }
impl PartialEq for Value { fn eq(&self, o: &Value) -> bool { self.cmp(o) == Ordering::Equal } }
impl Eq for Value {}

pub trait Names { fn ctor_name(&self, c: u32) -> &str; fn record_fields(&self, c: u32) -> Option<&[String]>; }
/// Writes a value the way the source would spell it. `top` leaves the outermost text unquoted, as interpolation does.
pub fn show(v: &Value, n: &dyn Names, top: bool, o: &mut String) {
    let list = |v: &[Value], o: &mut String| for (i, x) in v.iter().enumerate() { if i > 0 { o.push_str(", ") } show(x, n, false, o) };
    match v {
        Value::Unit => o.push_str("()"), Value::Bool(b) => { let _ = write!(o, "{}", b); } Value::Int(i) => { let _ = write!(o, "{}", i); } Value::Float(f) => { let _ = write!(o, "{:?}", f); }
        Value::Text(s) => if top { o.push_str(s) } else { let mut q = String::new(); crate::json::quote(s, &mut q); o.push_str(&q.replace('{', "\\{").replace('}', "\\}")) },
        Value::List(l) => { o.push('['); list(l, o); o.push(']') }
        Value::Map(m) => { o.push_str("map_of(["); for (i, (k, v)) in m.iter().enumerate() { if i > 0 { o.push_str(", ") } o.push('('); show(k, n, false, o); o.push_str(", "); show(v, n, false, o); o.push(')') } o.push_str("])") }
        Value::Enum(c) => o.push_str(n.ctor_name(*c)),
        Value::Data(d) if d.ctor == TUPLE => { o.push('('); list(&d.fields, o); o.push(')') }
        Value::Data(d) => { o.push_str(n.ctor_name(d.ctor)); match n.record_fields(d.ctor) {
            Some(f) => { o.push_str(" { "); for (i, (k, v)) in f.iter().zip(&d.fields).enumerate() { if i > 0 { o.push_str(", ") } o.push_str(k); o.push_str(": "); show(v, n, false, o) } o.push_str(" }") }
            None => { o.push('('); list(&d.fields, o); o.push(')') } } }
        Value::Fn(_) => o.push_str("<fn>"),
    }
}
pub fn shown(v: &Value, n: &dyn Names) -> String { let mut s = String::new(); show(v, n, false, &mut s); s }
/// Like `shown`, cut to a length that fits a message.
pub fn brief(v: &Value, n: &dyn Names) -> String { let s = shown(v, n); if s.chars().count() > 200 { s.chars().take(200).collect::<String>() + "…" } else { s } }
