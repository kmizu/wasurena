//! Exhaustiveness and reachability of `match`, by Maranget's usefulness algorithm.
use crate::{ast::*, types::*};
#[derive(Clone, Debug)]
pub enum P { Wild, Con(C, Vec<P>) }
#[derive(Clone, Debug, PartialEq)]
pub enum C { Ctor(usize), Int(i64), Str(String), Bool(bool), Tuple, /** exactly n */ Len(usize), /** at least n */ LenGe(usize) }
pub fn lower(p: &Program, pat: &Pat) -> P {
    let l = |v: &[Pat]| v.iter().map(|x| lower(p, x)).collect::<Vec<_>>();
    match &pat.kind {
        PK::Wild | PK::Bind(_) => P::Wild, PK::Int(i) => P::Con(C::Int(*i), vec![]), PK::Bool(b) => P::Con(C::Bool(*b), vec![]), PK::Str(s) => P::Con(C::Str(s.clone()), vec![]),
        PK::Tuple(v) => P::Con(C::Tuple, l(v)),
        PK::Ctor(_, v) => match p.res[pat.id as usize] { Res::Ctor(c) => P::Con(C::Ctor(c), l(v)), _ => P::Wild },
        PK::Record(_, fs, _) => match p.res[pat.id as usize] {
            Res::Ctor(c) => P::Con(C::Ctor(c), p.ctors[c].fields.iter().map(|(n, _)| fs.iter().find(|(m, _)| m.text == *n).and_then(|(_, q)| q.as_ref()).map_or(P::Wild, |q| lower(p, q))).collect()), _ => P::Wild },
        PK::List(v, r) => P::Con(if r.is_some() { C::LenGe(v.len()) } else { C::Len(v.len()) }, l(v)),
    }
}
fn split(r: &[P], c: &C, n: usize) -> Option<Vec<P>> {
    let rest = &r[1..];
    let mut h = match &r[0] {
        P::Wild => vec![P::Wild; n],
        P::Con(d, a) => { let ok = match (d, c) { (C::LenGe(k), C::Len(m) | C::LenGe(m)) => k <= m, _ => d == c }; if !ok { return None } let mut a = a.clone(); a.resize(n, P::Wild); a }
    };
    h.extend_from_slice(rest); Some(h)
}
/// A value (rendered as text, one entry per column) that `q` matches and no row does.
pub fn useful(p: &Program, rows: &[Vec<P>], q: &[P], tys: &[Type], fuel: &mut usize) -> Option<Vec<String>> {
    if *fuel == 0 { return None } *fuel -= 1;
    if q.is_empty() { return if rows.is_empty() { Some(vec![]) } else { None } }
    let t = &tys[0];
    let sub = |c: &C| -> Vec<Type> { match (c, t) { (C::Ctor(k), Type::Named(_, a)) => p.field_types(*k, a), (C::Tuple, Type::Tuple(v)) => v.clone(), (C::Len(n) | C::LenGe(n), Type::List(t)) => vec![(**t).clone(); *n], _ => vec![] } };
    let show = |c: &C, a: &[String]| match c {
        C::Ctor(k) => { let i = &p.ctors[*k]; if p.types[i.ty].record { format!("{} {{ {} }}", i.name, i.fields.iter().zip(a).map(|(f, v)| format!("{}: {}", f.0, v)).collect::<Vec<_>>().join(", ")) } else if a.is_empty() { i.name.clone() } else { format!("{}({})", i.name, a.join(", ")) } }
        C::Int(i) => i.to_string(), C::Str(s) => format!("{:?}", s), C::Bool(b) => b.to_string(), C::Tuple => format!("({})", a.join(", ")), C::Len(_) => format!("[{}]", a.join(", ")),
        C::LenGe(n) => if *n == 0 { "_".into() } else { format!("[{}, ..]", a.join(", ")) } };
    let mut go = |c: &C| -> Option<Vec<String>> {
        let s = sub(c); let n = s.len(); let q2 = split(q, c, n)?;
        let rs: Vec<_> = rows.iter().filter_map(|r| split(r, c, n)).collect();
        let mut ts = s; ts.extend_from_slice(&tys[1..]);
        let w = useful(p, &rs, &q2, &ts, fuel)?;
        let mut o = vec![show(c, &w[..n])]; o.extend_from_slice(&w[n..]); Some(o)
    };
    let all: Option<Vec<C>> = match t {
        Type::Named(n, _) => Some(p.types[*n].ctors.iter().map(|c| C::Ctor(*c)).collect()), Type::Bool => Some(vec![C::Bool(true), C::Bool(false)]), Type::Tuple(_) => Some(vec![C::Tuple]),
        Type::List(_) => { let m = rows.iter().map(|r| &r[0]).chain([&q[0]]).filter_map(|x| match x { P::Con(C::Len(n), _) => Some(n + 1), P::Con(C::LenGe(n), _) => Some(*n), _ => None }).max().unwrap_or(0); Some((0..m).map(C::Len).chain([C::LenGe(m)]).collect()) }
        _ => None };
    if let P::Con(c, _) = &q[0] { if !matches!(c, C::LenGe(_)) { return go(c) } }
    match all {
        Some(cs) => {
            // Without any constructor in this column, one wildcard step covers them all.
            if matches!(q[0], P::Wild) && rows.iter().all(|r| matches!(r[0], P::Wild)) { return dflt(p, rows, q, tys, "_".into(), fuel) }
            cs.iter().find_map(go)
        }
        None => {
            let seen: Vec<C> = rows.iter().filter_map(|r| if let P::Con(c, _) = &r[0] { Some(c.clone()) } else { None }).collect();
            let w = match t { Type::Int if !seen.is_empty() => (0..).map(C::Int).find(|c| !seen.contains(c)).map(|c| show(&c, &[])).unwrap(), _ => "_".into() };
            dflt(p, rows, q, tys, w, fuel)
        }
    }
}
fn dflt(p: &Program, rows: &[Vec<P>], q: &[P], tys: &[Type], w: String, fuel: &mut usize) -> Option<Vec<String>> {
    let rs: Vec<_> = rows.iter().filter(|r| matches!(r[0], P::Wild)).map(|r| r[1..].to_vec()).collect();
    let mut o = vec![w]; o.extend(useful(p, &rs, &q[1..], &tys[1..], fuel)?); Some(o)
}
