//! What the command line and the browser both offer. Each function returns text for people and JSON for tools.
use crate::{check::{self, Loader, Parsed}, compile, diag::*, fmt, fuzz::{self, Change, Verdict}, json::Json, prove, types::*, compile::Compiled};
use std::collections::BTreeSet;
pub struct Report { pub ok: bool, pub text: String, pub json: Json }
pub fn obj(v: Vec<(&str, Json)>) -> Json { Json::Obj(v.into_iter().map(|(k, v)| (k.to_string(), v)).collect()) }
pub fn s(x: impl Into<String>) -> Json { Json::Str(x.into()) }
fn strs(v: &[String]) -> Json { Json::List(v.iter().map(|x| s(x.clone())).collect()) }

/// Checks and compiles, or reports what is wrong.
pub fn build(name: &str, src: &str, l: Loader) -> Result<(Parsed, Compiled), Report> { let p = check::load(name, src, l); if !p.diags.is_empty() { return Err(errors(&p)) } let c = compile::compile(&p.prog); Ok((p, c)) }
fn errors(p: &Parsed) -> Report { let n = p.diags.len(); let src = &p.prog.sources; Report { ok: false, text: p.diags.iter().map(|d| src.render(d) + "\n").collect::<String>() + &format!("{} error(s)\n", n), json: obj(vec![("ok", Json::Bool(false)), ("errors", Json::List(p.diags.iter().map(|d| src.json(d)).collect()))]) } }
fn user_fns(p: &Program) -> impl Iterator<Item = usize> + '_ { (0..p.funcs.len()).filter(|f| p.is_user(p.funcs[*f].module) && p.funcs[*f].kind == FnKind::Normal) }

pub fn check(name: &str, src: &str, l: Loader) -> Report {
    let p = check::load(name, src, l); if !p.diags.is_empty() { return errors(&p) } let p = p.prog; let obs = prove::prove(&p); let open: Vec<_> = obs.iter().filter(|o| !o.proved).collect(); let main = p.find_fn("main").filter(|f| p.funcs[*f].module == MAIN).map(|f| p.funcs[f].effs.minus(Effs::POLY));
    let mut t = format!("ok: {} function(s), no errors\n", user_fns(&p).count()); if let Some(e) = main { t += &format!("main uses: {}\n", if e.is_empty() { "nothing".into() } else { e.to_string() }) }
    if !obs.is_empty() { t += &format!("conditions: {} proved, {} checked at run time\n", obs.len() - open.len(), open.len()) } for o in &open { t += &format!("  not proved: {} at {}  ({})\n", o.kind, p.sources.loc(o.span), p.sources.text(o.span).lines().next().unwrap_or("")) }
    Report { ok: true, text: t, json: obj(vec![("ok", Json::Bool(true)), ("main_uses", main.map_or(Json::Null, |e| Json::List(e.names().iter().map(|n| s(*n)).collect()))), ("conditions", Json::List(obs.iter().map(|o| { let mut v = vec![("kind".to_string(), s(o.kind)), ("function".into(), s(p.fn_name(o.func))), ("proved".into(), Json::Bool(o.proved))]; v.extend(p.sources.loc_json(o.span)); Json::Obj(v) }).collect()))]) }
}
pub fn test(name: &str, src: &str, l: Loader, runs: usize, seed: u64) -> Report {
    let (p, c) = match build(name, src, l) { Ok(x) => x, Err(r) => return r }; let p = p.prog; let mut t = String::new(); let mut bad = 0; let (mut jt, mut jf) = (vec![], vec![]);
    for k in 0..p.tests.len() { let r = fuzz::run_test(&p, &c, k); let mut o = vec![("name", s(&r.name)), ("passed", Json::Bool(r.trap.is_none())), ("faults_injected", Json::Int(r.injected as i64))];
        match &r.trap { None => t += &format!("pass  {}{}\n", r.name, if r.injected > 0 { format!("  ({} simulated failure(s) tried)", r.injected) } else { String::new() }), Some(x) => { bad += 1; t += &format!("FAIL  {}\n{}", r.name, x.render(&p.sources)); o.push(("stopped", x.json(&p.sources))) } }
        for (w, x) in &r.faults { bad += 1; t += &format!("FAIL  {}: the program stops when {} fails\n{}", r.name, w, x.render(&p.sources)) } o.push(("faults", Json::List(r.faults.iter().map(|(w, x)| obj(vec![("request", s(w)), ("stopped", x.json(&p.sources))])).collect()))); jt.push(obj(o)) }
    for f in user_fns(&p) { let n = p.fn_name(f); match fuzz::explore(&p, &c, f, runs, seed) { Verdict::Held(k) => { t += &format!("held  {}  ({} generated input(s))\n", n, k); jf.push(obj(vec![("function", s(n)), ("held", Json::Int(k as i64))])) } Verdict::Untested(w) => { t += &format!("skip  {}: {}\n", n, w); jf.push(obj(vec![("function", s(n)), ("untested", s(w))])) }
        Verdict::Broken { args, trap } => { bad += 1; t += &format!("FAIL  {}({})\n{}", n, args.join(", "), trap.render(&p.sources)); jf.push(obj(vec![("function", s(n)), ("counterexample", strs(&args)), ("stopped", trap.json(&p.sources))])) } } }
    t += &if bad == 0 { "all good\n".to_string() } else { format!("{} problem(s)\n", bad) }; Report { ok: bad == 0, text: t, json: obj(vec![("ok", Json::Bool(bad == 0)), ("tests", Json::List(jt)), ("functions", Json::List(jf))]) }
}
pub fn diff(a: (&str, &str, Loader), b: (&str, &str, Loader), runs: usize, seed: u64) -> Report {
    let (p, c) = match build(a.0, a.1, a.2) { Ok(x) => x, Err(mut r) => { r.text = format!("the old version does not pass the checks\n{}", r.text); return r } }; let (q, d) = match build(b.0, b.1, b.2) { Ok(x) => x, Err(mut r) => { r.text = format!("the new version does not pass the checks\n{}", r.text); return r } };
    let (p, q) = (p.prog, q.prog); let m = |p: &Program| p.find_fn("main").filter(|f| p.funcs[*f].module == MAIN).map_or(Effs::NONE, |f| p.funcs[f].effs.minus(Effs::POLY)); let (gain, lost) = (m(&q).minus(m(&p)), m(&p).minus(m(&q)));
    let cs = fuzz::diff(fuzz::Side { p: &p, c: &c }, fuzz::Side { p: &q, c: &d }, runs, seed); let mut t = String::new(); let mut j = vec![]; if !gain.is_empty() { t += &format!("PERMISSIONS  the program now also uses {}\n", gain) } if !lost.is_empty() { t += &format!("permissions  the program no longer uses {}\n", lost) }
    for (n, x) in &cs { let (l, v) = match x {
        Change::Added(e) => (format!("added        {}{}\n", n, if e.is_empty() { String::new() } else { format!("  (uses {})", e) }), vec![("change", s("added"))]), Change::Removed => (format!("removed      {}\n", n), vec![("change", s("removed"))]),
        Change::Signature(a, b) => (format!("interface    {}\n  old: {}\n  new: {}\n", n, a, b), vec![("change", s("interface")), ("old", s(a)), ("new", s(b))]),
        Change::Differs { args, old, new } => (format!("BEHAVIOUR    {}({})\n  old: {}\n  new: {}\n", n, args.join(", "), old, new), vec![("change", s("behaviour")), ("input", strs(args)), ("old", s(old)), ("new", s(new))]),
        Change::Same(k) => (format!("no change    {}  (edited; {} generated input(s) behave the same)\n", n, k), vec![("change", s("none_found")), ("inputs", Json::Int(*k as i64))]), Change::Unknown(w) => (format!("not compared {}: {}\n", n, w), vec![("change", s("not_compared")), ("reason", s(w))]) }; t += &l; let mut v = v; v.insert(0, ("function", s(n))); j.push(obj(v)) }
    if t.is_empty() { t = "the versions are equivalent: every function has the same code\n".into() } let same = gain.is_empty() && !cs.iter().any(|c| matches!(c.1, Change::Differs { .. })); Report { ok: same, text: t, json: obj(vec![("ok", Json::Bool(same)), ("permissions_added", Json::List(gain.names().iter().map(|n| s(*n)).collect())), ("changes", Json::List(j))]) }
}
pub fn format(name: &str, src: &str) -> Result<String, Report> {
    let mut ids = 0; let (items, d, cs) = crate::parser::parse(src, 0, &mut ids, false); if !d.is_empty() { let mut p = check::load(name, src, &|_| None); p.diags.retain(|d| d.code < "E020"); return Err(errors(&p)) } Ok(fmt::format(src, &items, &cs))
}
/// Applies the fixes that come with the errors, checking again after each round.
pub fn fix(name: &str, src: &str, l: Loader) -> (String, usize) {
    let mut cur = src.to_string(); let mut n = 0;
    for _ in 0..12 {
        let p = check::load(name, &cur, l); let mut edits: Vec<Edit> = vec![];
        for d in &p.diags { if d.fix.is_empty() || d.fix.iter().any(|e| e.span.file != 1) || d.fix.iter().any(|e| edits.iter().any(|f| e.span.start < f.span.end && f.span.start < e.span.end || (e.span.start == f.span.start && e.span.end == f.span.end))) { continue } edits.extend(d.fix.iter().cloned()); n += 1 }
        if edits.is_empty() { break } edits.sort_by_key(|e| (e.span.start, e.span.end)); for e in edits.iter().rev() { cur.replace_range(e.span.start as usize..e.span.end as usize, &e.text) }
    }
    (cur, n)
}
/// Everything needed to change one function without reading the rest of the program.
pub fn context(name: &str, src: &str, l: Loader, f: &str) -> Report {
    let p = check::load(name, src, l); if !p.diags.is_empty() { return errors(&p) } let p = p.prog; let Some(f) = p.find_fn(f).filter(|f| p.is_user(p.funcs[*f].module)) else { let m = format!("there is no function `{}`", f); return Report { ok: false, text: m.clone() + "\n", json: obj(vec![("ok", Json::Bool(false)), ("message", s(m))]) } };
    let mut types = BTreeSet::new(); fn ty(p: &Program, t: &Type, o: &mut BTreeSet<usize>) { match t { Type::Named(n, a) => { for t in a { ty(p, t, o) } if p.is_user(p.types[*n].module) && o.insert(*n) { for c in &p.types[*n].ctors { for f in &p.ctors[*c].fields { ty(p, &f.1, o) } } } } Type::List(t) => ty(p, t, o), Type::Map(a, b) => { ty(p, a, o); ty(p, b, o) } Type::Tuple(v) => for t in v { ty(p, t, o) }, Type::Fn(a, r, _) => { for t in a { ty(p, t, o) } ty(p, r, o) } _ => {} } }
    let refs = |f: usize| -> BTreeSet<usize> { let mut o = BTreeSet::new(); let d = &p.funcs[f].decl; let mut see = |e: &crate::ast::Expr| if let Res::Fn(g) | Res::QualFn(g) | Res::Const(g) | Res::QualConst(g) = p.res[e.id as usize] { o.insert(g); }; for e in d.requires.iter().chain(&d.ensures) { compile::walk(e, &mut see) } if let Some(b) = &d.body { compile::walk_block(b, &mut see) } o };
    let i = &p.funcs[f]; for t in i.params.iter().chain([&i.ret]) { ty(&p, t, &mut types) } if let Some(b) = &i.decl.body { compile::walk_block(b, &mut |e| ty(&p, &p.ty[e.id as usize], &mut types)) }
    let sig = |v: &[usize]| v.iter().map(|f| p.signature(*f)).collect::<Vec<_>>(); let calls: Vec<usize> = refs(f).into_iter().filter(|g| *g != f).collect(); let callers: Vec<usize> = (0..p.funcs.len()).filter(|g| *g != f && p.is_user(p.funcs[*g].module) && refs(*g).contains(&f)).collect();
    let tests: Vec<String> = p.tests.iter().filter(|t| { let mut u = false; compile::walk_block(&t.body, &mut |e| if matches!(p.res[e.id as usize], Res::Fn(g) | Res::QualFn(g) if g == f) { u = true }); u }).map(|t| t.name.clone()).collect();
    let ts: Vec<String> = types.iter().map(|t| fmt::type_decl(&p.sources, &p.types[*t].decl).trim_end().to_string()).collect(); let code = fmt::function(&p.sources, &i.decl); let obs: Vec<String> = prove::prove(&p).into_iter().filter(|o| o.func == f && !o.proved).map(|o| format!("{} at {}", o.kind, p.sources.loc(o.span))).collect();
    let sec = |h: &str, v: &[String]| if v.is_empty() { String::new() } else { format!("// {}\n{}\n\n", h, v.join("\n")) };
    Report { ok: true, text: format!("// {}\n{}\n{}{}{}{}{}", p.sources.loc(i.decl.span), code, sec("types", &ts), sec("calls", &sig(&calls)), sec("called by", &sig(&callers)), sec("tests", &tests), sec("not proved", &obs)).trim_end().to_string() + "\n", json: obj(vec![("ok", Json::Bool(true)), ("code", s(code)), ("types", strs(&ts)), ("calls", strs(&sig(&calls))), ("called_by", strs(&sig(&callers))), ("tests", strs(&tests)), ("not_proved", strs(&obs))]) }
}
/// The interface of every function: the shortest text that says what a program consists of.
pub fn outline(name: &str, src: &str, l: Loader) -> Report { let p = check::load(name, src, l); if !p.diags.is_empty() { return errors(&p) } let p = p.prog; let ts: Vec<String> = p.types.iter().filter(|t| p.is_user(t.module)).map(|t| fmt::type_decl(&p.sources, &t.decl).trim_end().to_string()).collect(); let fs: Vec<String> = (0..p.funcs.len()).filter(|f| p.is_user(p.funcs[*f].module)).map(|f| p.signature(f)).collect(); Report { ok: true, text: ts.iter().chain(&fs).map(|x| x.clone() + "\n").collect(), json: obj(vec![("ok", Json::Bool(true)), ("types", strs(&ts)), ("functions", strs(&fs))]) } }
