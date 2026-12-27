//! The state of a service as JSON, written by one version of a program and read by the next.
//! Reading is guided by the new version's types, so a value of the wrong shape is refused with its place, never let in.
use crate::{compile::*, fuzz, json::Json, types::*, value::*};
use std::rc::Rc;
#[derive(Clone)]
pub struct Codec<'a> { pub p: &'a Program, pub c: &'a Compiled, pub ty: Type }
const DEEPEST: usize = 200;
impl<'a> Codec<'a> {
    /// The codec for the state of the program's `serve.run`. None: the program does not call it.
    pub fn of(p: &'a Program, c: &'a Compiled) -> Result<Option<Codec<'a>>, String> {
        let mut at = vec![]; for f in p.funcs.iter().filter(|f| p.is_user(f.module)) { if let Some(b) = &f.decl.body { walk_block(b, &mut |e| if matches!(p.res[e.id as usize], Res::Fn(g) | Res::QualFn(g) if p.funcs[g].name == "serve.run" && !p.is_user(p.funcs[g].module)) && matches!(e.kind, crate::ast::EK::Method(..) | crate::ast::EK::Call(..)) { at.push((e.span, p.ty[e.id as usize].clone())) }) } }
        if at.len() > 1 { return Err(format!("the program calls serve.run in {} places ({}), so its journal could not tell their states apart", at.len(), at.iter().map(|a| p.sources.loc(a.0)).collect::<Vec<_>>().join(", "))) }
        let Some((sp, ty)) = at.pop() else { return Ok(None) }; storable(p, &ty, &mut vec![]).map_err(|m| format!("the state of serve.run at {} cannot be kept: {}", p.sources.loc(sp), m))?; Ok(Some(Codec { p, c, ty }))
    }
    pub fn encode(&self, v: &Value) -> Result<Json, String> { self.enc(&self.ty, v, 0) }
    /// Reads a state. A field that the outermost record gained is taken from `start`; without a `start` it only has to exist in the type.
    pub fn decode(&self, j: &Json, start: Option<&Value>) -> Result<Option<Value>, String> {
        let mut j = j.clone(); let mut whole = true;
        if let (Type::Named(n, a), Json::Obj(o)) = (&self.ty, &mut j) { if self.p.types[*n].record { let c = self.p.types[*n].ctors[0]; for (i, (name, _)) in self.p.ctors[c].fields.iter().enumerate() { if o.iter().any(|f| f.0 == *name) { continue } match start { Some(Value::Data(d)) => o.push((name.clone(), self.enc(&self.p.field_types(c, a)[i], &d.fields[i], 0)?)), _ => { whole = false; o.push((name.clone(), Json::Null)) } } } } }
        if !whole { self.dec(&self.ty, &j, "state", true)?; return Ok(None) } let v = self.dec(&self.ty, &j, "state", false)?.unwrap(); if !fuzz::well_formed(self.p, self.c, &v) { return Err("the saved state breaks a `where` condition of its type".into()) } Ok(Some(v))
    }
    fn enc(&self, t: &Type, v: &Value, d: usize) -> Result<Json, String> {
        if d > DEEPEST { return Err(format!("the state is nested more than {} levels deep", DEEPEST)) }
        Ok(match (t, v) {
            (_, Value::Unit) => Json::Null, (_, Value::Bool(b)) => Json::Bool(*b), (_, Value::Int(i)) => Json::Int(*i), (_, Value::Float(f)) => if f.is_finite() { Json::Num(*f) } else { Json::Str(format!("{}", f)) }, (_, Value::Text(s)) => Json::Str((**s).clone()),
            (Type::List(t), Value::List(l)) => Json::List(l.iter().map(|v| self.enc(t, v, d + 1)).collect::<Result<_, _>>()?), (Type::Map(k, w), Value::Map(m)) => Json::List(m.iter().map(|(a, b)| Ok(Json::List(vec![self.enc(k, a, d + 1)?, self.enc(w, b, d + 1)?]))).collect::<Result<_, String>>()?),
            (Type::Tuple(ts), Value::Data(x)) => Json::List(ts.iter().zip(&x.fields).map(|(t, v)| self.enc(t, v, d + 1)).collect::<Result<_, _>>()?),
            (Type::Named(n, a), v) => { let c = v.ctor() as usize; let none = vec![]; let fs = if let Value::Data(x) = v { &x.fields } else { &none }; let ts = self.p.field_types(c, a); let vs = ts.iter().zip(fs).map(|(t, v)| self.enc(t, v, d + 1)).collect::<Result<Vec<_>, _>>()?;
                if self.p.types[*n].record { Json::Obj(self.p.ctors[c].fields.iter().map(|f| f.0.clone()).zip(vs).collect()) } else { Json::Obj(vec![(self.p.ctors[c].name.clone(), Json::List(vs))]) } }
            _ => return Err("the state holds a function".into()),
        })
    }
    /// With `partial`, a null directly inside the outermost record stands for a field to be filled in later, and the result is None.
    fn dec(&self, t: &Type, j: &Json, at: &str, partial: bool) -> Result<Option<Value>, String> {
        let no = || { let s = j.to_string(); format!("{} should be {}, but the saved value is {}", at, self.p.show(t, &[]), if s.chars().count() > 80 { s.chars().take(80).collect::<String>() + "…" } else { s }) }; let one = |t: &Type, j: &Json, at: String| self.dec(t, j, &at, false).map(Option::unwrap);
        Ok(Some(match (t, j) {
            (Type::Unit, Json::Null) => Value::Unit, (Type::Bool, Json::Bool(b)) => Value::Bool(*b), (Type::Int, Json::Int(i)) => Value::Int(*i), (Type::Float, Json::Num(f)) => Value::Float(*f), (Type::Float, Json::Int(i)) => Value::Float(*i as f64), (Type::Text, Json::Str(s)) => Value::text(s.clone()),
            (Type::Float, Json::Str(s)) => Value::Float(match s.as_str() { "inf" => f64::INFINITY, "-inf" => f64::NEG_INFINITY, "NaN" => f64::NAN, _ => return Err(no()) }),
            (Type::List(t), Json::List(l)) => Value::list(l.iter().enumerate().map(|(i, j)| one(t, j, format!("{}[{}]", at, i))).collect::<Result<_, _>>()?),
            (Type::Map(k, v), Json::List(l)) => { let mut m = crate::pmap::PMap::new(); for (i, e) in l.iter().enumerate() { let Json::List(e) = e else { return Err(no()) }; let [a, b] = &e[..] else { return Err(no()) }; m.insert(one(k, a, format!("key {} of {}", i + 1, at))?, one(v, b, format!("{}.get({})", at, a))?); } Value::Map(Rc::new(m)) }
            (Type::Tuple(ts), Json::List(l)) if ts.len() == l.len() => Value::data(TUPLE, ts.iter().zip(l).enumerate().map(|(i, (t, j))| one(t, j, format!("part {} of {}", i + 1, at))).collect::<Result<_, _>>()?),
            (Type::Named(n, a), Json::Obj(o)) if self.p.types[*n].record => { let c = self.p.types[*n].ctors[0]; let fs = &self.p.ctors[c].fields; let ty = self.p.type_name(*n); if let Some((k, _)) = o.iter().find(|(k, _)| !fs.iter().any(|f| f.0 == *k)) { return Err(format!("{} has a saved field `{}`, which {} does not have", at, k, ty)) }
                let mut v = vec![]; for ((f, _), t) in fs.iter().zip(self.p.field_types(c, a)) { let Some(j) = o.iter().find(|(k, _)| k == f).map(|x| &x.1) else { return Err(format!("{} has no saved field `{}`, which {} needs", at, f, ty)) }; if partial && *j == Json::Null { continue } v.push(one(&t, j, format!("{}.{}", at, f))?) } if v.len() < fs.len() { return Ok(None) } Value::data(c as u32, v) }
            (Type::Named(n, a), Json::Obj(o)) if o.len() == 1 => { let (k, j) = &o[0]; let Some(c) = self.p.types[*n].ctors.iter().copied().find(|c| self.p.ctors[*c].name == *k) else { return Err(format!("{} is saved as `{}`, which {} does not have", at, k, self.p.type_name(*n))) }; let (Json::List(l), ts) = (j, self.p.field_types(c, a)) else { return Err(no()) }; if l.len() != ts.len() { return Err(no()) }
                Value::data(c as u32, ts.iter().zip(l).zip(&self.p.ctors[c].fields).map(|((t, j), f)| one(t, j, format!("{}.{}", at, f.0))).collect::<Result<_, _>>()?) }
            _ => return Err(no()),
        }))
    }
}
fn storable(p: &Program, t: &Type, seen: &mut Vec<usize>) -> Result<(), String> {
    match t { Type::Fn(..) => Err("it contains a function".into()), Type::Param(_) | Type::Var(_) | Type::Never => Err("its type is not fixed; call serve.run with a state of a known type".into()), Type::List(t) => storable(p, t, seen), Type::Map(a, b) => { storable(p, a, seen)?; storable(p, b, seen) } Type::Tuple(v) => v.iter().try_for_each(|t| storable(p, t, seen)),
        Type::Named(n, a) => { for t in a { storable(p, t, seen)? } if seen.contains(n) { return Ok(()) } seen.push(*n); for c in &p.types[*n].ctors { for t in p.field_types(*c, a) { storable(p, &t, seen)? } } Ok(()) } _ => Ok(()) }
}
