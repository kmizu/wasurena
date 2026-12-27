//! Functions implemented in Rust. Everything here is pure except `Effect`, which only names requests to the host.
use crate::{json::{self, Json}, types::Effs, value::*, vm::{Check, Kind}};
use crate::pmap::PMap; use std::rc::Rc;
pub type Native = fn(&mut [Value]) -> Result<Value, (Kind, String)>;

macro_rules! effects { ($($v:ident $n:literal $e:literal $m:literal;)*) => {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Effect { $($v),* }
    impl Effect {
        pub const ALL: &'static [Effect] = &[$(Effect::$v),*];
        pub fn name(self) -> &'static str { match self { $(Effect::$v => $n),* } }
        pub fn effs(self) -> Effs { Effs::parse(match self { $(Effect::$v => $e),* }).unwrap() }
        /// Whether doing it twice differs from doing it once. If a crash leaves such an effect without a recorded result, nobody can tell whether it happened.
        pub fn unsafe_to_repeat(self) -> bool { match self { $(Effect::$v => $m),* } }
    }
} }
effects! {
    Print "console.print" "console" false; ReadLine "console.read_line" "console" true;
    Read "fs.read" "fs.read" false; List "fs.list" "fs.read" false; Exists "fs.exists" "fs.read" false;
    Write "fs.write" "fs.write" false; Append "fs.append" "fs.write" true; Remove "fs.remove" "fs.write" true;
    Get "net.get" "net" false; Post "net.post" "net" true;
    Now "clock.now" "clock" false; Sleep "clock.sleep" "clock" false; Random "random.int" "random" false;
    Env "env.get" "env" false; Args "env.args" "env" false; Printed "sim.printed" "sim" false;
    Next "serve.next" "serve" false; Reply "serve.reply" "serve" false; Replies "sim.replies" "sim" false;
}
pub fn effect(n: &str) -> Option<Effect> { Effect::ALL.iter().find(|e| e.name() == n).copied() }

fn list(v: &mut Value) -> Vec<Value> { if let Value::List(l) = std::mem::replace(v, Value::Unit) { Rc::try_unwrap(l).unwrap_or_else(|l| (*l).clone()) } else { unreachable!() } }
fn items(v: &Value) -> &Vec<Value> { if let Value::List(l) = v { l } else { unreachable!() } }
fn map(v: &Value) -> &PMap<Value, Value> { if let Value::Map(m) = v { m } else { unreachable!() } }
fn mapm(v: &mut Value) -> &mut PMap<Value, Value> { if let Value::Map(m) = v { Rc::make_mut(m) } else { unreachable!() } }
fn fl(v: &Value) -> f64 { if let Value::Float(f) = v { *f } else { unreachable!() } }
fn need(ok: bool, m: &str) -> Result<(), (Kind, String)> { if ok { Ok(()) } else { Err((Kind::Contract(Check::Requires), m.into())) } }
fn clamp(a: i64, b: i64, n: usize) -> (usize, usize) { let e = b.clamp(0, n as i64) as usize; ((a.max(0) as usize).min(e), e) }
fn tuple(a: Value, b: Value) -> Value { Value::data(TUPLE, vec![a, b]) }

pub fn native(n: &str) -> Option<Native> {
    use Value as V;
    Some(match n {
        "panic" => |a| Err((Kind::Panic, a[0].str().into())),
        "compare" => |a| Ok(V::Int(a[0].cmp(&a[1]) as i64)),
        "Int.to_float" => |a| Ok(V::Float(a[0].int() as f64)), "Int.to_text" => |a| Ok(V::text(a[0].int().to_string())),
        "Float.to_int" => |a| { let f = fl(&a[0]).trunc(); if (-9223372036854775808.0..9223372036854775808.0).contains(&f) { Ok(V::Int(f as i64)) } else { Err((Kind::Overflow, format!("{:?} does not fit in Int", f))) } },
        "Float.floor" => |a| Ok(V::Float(fl(&a[0]).floor())), "Float.round" => |a| Ok(V::Float(fl(&a[0]).round())), "Float.sqrt" => |a| Ok(V::Float(fl(&a[0]).sqrt())),
        "Float.to_text" => |a| { let d = a[1].int(); need((0..=17).contains(&d), "`digits` must be between 0 and 17")?; Ok(V::text(format!("{:.*}", d as usize, fl(&a[0])))) },
        "Text.len" => |a| Ok(V::Int(a[0].str().chars().count() as i64)), "Text.is_empty" => |a| Ok(V::Bool(a[0].str().is_empty())),
        "Text.to_int" => |a| Ok(V::some(a[0].str().parse().ok().map(V::Int))), "Text.to_float" => |a| Ok(V::some(a[0].str().parse::<f64>().ok().filter(|f| f.is_finite()).map(V::Float))),
        "Text.trim" => |a| Ok(V::text(a[0].str().trim())),
        "Text.split" => |a| Ok(V::list(if a[1].str().is_empty() { vec![a[0].clone()] } else { a[0].str().split(a[1].str()).map(V::text).collect() })),
        "Text.lines" => |a| Ok(V::list(a[0].str().lines().map(V::text).collect())), "Text.chars" => |a| Ok(V::list(a[0].str().chars().map(V::text).collect())),
        "Text.contains" => |a| Ok(V::Bool(a[0].str().contains(a[1].str()))), "Text.starts_with" => |a| Ok(V::Bool(a[0].str().starts_with(a[1].str()))), "Text.ends_with" => |a| Ok(V::Bool(a[0].str().ends_with(a[1].str()))),
        "Text.replace" => |a| Ok(if a[1].str().is_empty() { a[0].clone() } else { V::text(a[0].str().replace(a[1].str(), a[2].str())) }),
        "Text.slice" => |a| { let s = a[0].str(); let (x, y) = clamp(a[1].int(), a[2].int(), s.chars().count()); Ok(V::text(s.chars().skip(x).take(y - x).collect::<String>())) },
        "Text.find" => |a| { let s = a[0].str(); Ok(V::some(s.find(a[1].str()).map(|i| V::Int(s[..i].chars().count() as i64)))) },
        "Text.upper" => |a| Ok(V::text(a[0].str().to_uppercase())), "Text.lower" => |a| Ok(V::text(a[0].str().to_lowercase())),
        "Text.repeat" => |a| { let n = a[1].int(); need(n >= 0, "`times` must not be negative")?; if (a[0].str().len() as i64).saturating_mul(n) > 1 << 28 { return Err((Kind::Memory, "the repeated text is too large".into())) } Ok(V::text(a[0].str().repeat(n as usize))) },
        "Text.code" => |a| Ok(V::some(a[0].str().chars().next().map(|c| V::Int(c as i64)))),
        "Text.is_digits" => |a| Ok(V::Bool(!a[0].str().is_empty() && a[0].str().bytes().all(|b| b.is_ascii_digit()))), "Text.is_letters" => |a| Ok(V::Bool(!a[0].str().is_empty() && a[0].str().bytes().all(|b| b.is_ascii_alphabetic()))),
        "Text.pad_start" => |a| { let s = a[0].str(); let f: Vec<char> = a[2].str().chars().collect(); let n = (a[1].int().max(0) as usize).saturating_sub(s.chars().count()); if f.is_empty() || n == 0 { return Ok(a[0].clone()) } if n > 1 << 26 { return Err((Kind::Memory, "the padded text is too large".into())) } Ok(V::text((0..n).map(|i| f[i % f.len()]).chain(s.chars()).collect::<String>())) },
        "List.len" => |a| Ok(V::Int(items(&a[0]).len() as i64)), "List.is_empty" => |a| Ok(V::Bool(items(&a[0]).is_empty())),
        "List.get" => |a| Ok(V::some(usize::try_from(a[1].int()).ok().and_then(|i| items(&a[0]).get(i).cloned()))),
        "List.push" => |a| { let x = std::mem::replace(&mut a[1], V::Unit); if let V::List(l) = &mut a[0] { Rc::make_mut(l).push(x) } Ok(std::mem::replace(&mut a[0], V::Unit)) },
        "List.concat" => |a| { let mut o = list(&mut a[0]); o.extend(items(&a[1]).iter().cloned()); Ok(V::list(o)) },
        "List.slice" => |a| { let l = items(&a[0]); let (x, y) = clamp(a[1].int(), a[2].int(), l.len()); Ok(V::list(l[x..y].to_vec())) },
        "List.reverse" => |a| { let mut o = list(&mut a[0]); o.reverse(); Ok(V::list(o)) }, "List.sort" => |a| { let mut o = list(&mut a[0]); o.sort(); Ok(V::list(o)) },
        "List.contains" => |a| Ok(V::Bool(items(&a[0]).contains(&a[1]))), "List.join" => |a| Ok(V::text(items(&a[0]).iter().map(|v| v.str()).collect::<Vec<_>>().join(a[1].str()))),
        "List.sum" => |a| items(&a[0]).iter().try_fold(0i64, |s, v| s.checked_add(v.int())).map(V::Int).ok_or((Kind::Overflow, "the sum does not fit in 64 bits".into())),
        "map_of" => |a| Ok(V::Map(Rc::new(list(&mut a[0]).into_iter().map(|p| if let V::Data(d) = p { (d.fields[0].clone(), d.fields[1].clone()) } else { unreachable!() }).collect()))),
        "Map.len" => |a| Ok(V::Int(map(&a[0]).len() as i64)), "Map.get" => |a| Ok(V::some(map(&a[0]).get(&a[1]).cloned())), "Map.has" => |a| Ok(V::Bool(map(&a[0]).contains_key(&a[1]))),
        "Map.insert" => |a| { let (k, v) = (a[1].clone(), a[2].clone()); mapm(&mut a[0]).insert(k, v); Ok(std::mem::replace(&mut a[0], V::Unit)) },
        "Map.remove" => |a| { let k = a[1].clone(); mapm(&mut a[0]).remove(&k); Ok(std::mem::replace(&mut a[0], V::Unit)) },
        "Map.keys" => |a| Ok(V::list(map(&a[0]).keys().cloned().collect())), "Map.values" => |a| Ok(V::list(map(&a[0]).values().cloned().collect())), "Map.entries" => |a| Ok(V::list(map(&a[0]).iter().map(|(k, v)| tuple(k.clone(), v.clone())).collect())),
        "serve.checked" => |a| match crate::host::reply_problem(&a[0]) { Some(m) => Err((Kind::Contract(Check::Requires), m)), None => Ok(a[0].clone()) },
        "json.parse" => |a| Ok(V::result(json::parse(a[0].str()).map(from_json))), "json.format" => |a| Ok(V::text(to_json(&a[0]).to_string())),
        _ => return None,
    })
}
fn from_json(j: Json) -> Value { match j { Json::Null => Value::Enum(JNULL), Json::Bool(b) => Value::data(JBOOL, vec![Value::Bool(b)]), Json::Int(i) => Value::data(JINT, vec![Value::Int(i)]), Json::Num(f) => Value::data(JFLOAT, vec![Value::Float(f)]), Json::Str(s) => Value::data(JTEXT, vec![Value::text(s)]),
    Json::List(l) => Value::data(JLIST, vec![Value::list(l.into_iter().map(from_json).collect())]), Json::Obj(o) => Value::data(JOBJ, vec![Value::Map(Rc::new(o.into_iter().map(|(k, v)| (Value::text(k), from_json(v))).collect()))]) } }
fn to_json(v: &Value) -> Json { match v { Value::Data(d) => match (d.ctor, &d.fields[0]) { (JBOOL, Value::Bool(b)) => Json::Bool(*b), (JINT, Value::Int(i)) => Json::Int(*i), (JFLOAT, Value::Float(f)) => Json::Num(*f), (JTEXT, Value::Text(s)) => Json::Str((**s).clone()), (JLIST, Value::List(l)) => Json::List(l.iter().map(to_json).collect()),
    (JOBJ, Value::Map(m)) => Json::Obj(m.iter().map(|(k, v)| (k.str().to_string(), to_json(v))).collect()), _ => unreachable!() }, _ => Json::Null } }
