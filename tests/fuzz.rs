//! Random programs, looking for wrong proofs, layout changes and crashes in the implementation itself.
use wasurena::{api, check, compile, fuzz::{Gen, Rng, pool}, host::NoHost, prove, vm::*};
struct W { r: Rng, vars: Vec<(String, bool)>, n: usize }
impl W {
    fn pick(&mut self, v: &[&str]) -> String { v[self.r.below(v.len())].into() }
    fn var(&mut self) -> String { let k = self.r.below(self.vars.len()); self.vars[k].0.clone() }
    fn int(&mut self, d: usize) -> String {
        match self.r.below(if d == 0 { 2 } else { 13 }) { 0 => (self.r.below(9) as i64 - 3).to_string(), 1 | 2 => self.var(), 3 | 4 => format!("({} + {})", self.int(d - 1), self.int(d - 1)), 5 | 6 => format!("({} - {})", self.int(d - 1), self.int(d - 1)), 7 => format!("({} * {})", self.int(d - 1), self.int(d - 1)),
            8 => format!("({} / {})", self.int(d - 1), self.int(d - 1)), 9 => format!("({} % {})", self.int(d - 1), self.int(d - 1)), 10 => "xs.len()".into(), 11 => format!("xs[{}]", self.int(d - 1)), _ => format!("(if {} {{ {} }} else {{ {} }})", self.cond(d - 1), self.int(d - 1), self.int(d - 1)) }
    }
    fn cond(&mut self, d: usize) -> String {
        let op = self.pick(&["<", "<=", ">", ">=", "==", "!="]); match self.r.below(if d == 0 { 1 } else { 6 }) { 4 => format!("({} && {})", self.cond(d - 1), self.cond(d - 1)), 5 => format!("({} || {})", self.cond(d - 1), self.cond(d - 1)), 3 => format!("!({})", self.cond(d - 1)), _ => format!("{} {} {}", self.int(d.min(1)), op, self.int(d.min(1))) }
    }
    fn block(&mut self, depth: usize, looped: bool) -> String {
        let keep = self.vars.len(); let mut o = String::new();
        for _ in 0..1 + self.r.below(4) { let c = self.r.below(14); o += &match c {
            0 | 1 => { self.n += 1; let e = self.int(2); let v = format!("v{}", self.n); let m = self.r.below(2) == 0; self.vars.push((v.clone(), m)); format!("{} {} = {}\n", if m { "var" } else { "let" }, v, e) }
            2..=4 => { let m: Vec<String> = self.vars.iter().filter(|v| v.1).map(|v| v.0.clone()).collect(); if m.is_empty() { continue } let k = self.r.below(m.len()); let op = self.pick(&["=", "+=", "-="]); format!("{} {} {}\n", m[k], op, self.int(2)) }
            5 | 6 if depth > 0 => format!("if {} {{\n{}}} else {{\n{}}}\n", self.cond(1), self.block(depth - 1, looped), self.block(depth - 1, looped)),
            7 if depth > 0 => { self.n += 1; let v = format!("v{}", self.n); let up = self.int(1); self.vars.push((v.clone(), true)); let c = if self.r.below(2) == 0 { format!("{} < {}", v, up) } else { format!("{} <= {} && {}", v, up, self.cond(0)) }; let b = self.block(depth - 1, false); format!("var {} = {}\nwhile {} {{\n{}{} += 1\n}}\n", v, self.pick(&["0", "1", "a"]), c, b, v) }
            8 if depth > 0 => { self.n += 1; let v = format!("v{}", self.n); let (a, b) = (self.int(1), self.int(1)); self.vars.push((v.clone(), false)); let r = format!("for {} in {}..{} {{\n{}}}\n", v, a, b, self.block(depth - 1, true)); self.vars.pop(); r }
            9 => format!("assert {}\n", self.cond(1)), 10 if looped => format!("if {} {{\n{}\n}}\n", self.cond(1), self.pick(&["break", "continue"])), 11 => format!("if {} {{\nreturn {}\n}}\n", self.cond(1), self.int(1)),
            12 => format!("ys = ys.push({})\n", self.int(1)), 13 => format!("match xs.get({}) {{\nSome(q) if q > 0 => {{\nassert q >= {}\n}}\n_ => {{\nassert {}\n}}\n}}\n", self.int(1), self.r.below(3), self.cond(1)), _ => continue } }
        self.vars.truncate(keep); o
    }
    fn program(&mut self) -> String {
        self.vars = vec![("a".into(), false), ("b".into(), false)]; let hr = self.cond(1).replace("xs.len()", "a").replace("xs[", "(0 * ["); let _ = hr;
        let c = self.pick(&["a", "b", "1", "0", "-2"]); let helper = format!("fn help(_ a: Int, _ b: Int) -> Int\n  requires a >= {}\n  ensures result >= {} || b < 0\n{{ if b < 0 {{ a - b * 2 }} else {{ a + b }} }}\n", c.replace('a', "b"), c.replace('b', "0").replace('a', "0"));
        let (r, e) = (self.cond(1), self.cond(1).replacen('a', "result", 1)); let b = self.block(3, false); let end = if self.r.below(3) == 0 { format!("help({}, {})", self.int(1), self.int(1)) } else { self.int(2) };
        format!("{}fn f(_ a: Int, _ b: Int, xs: List<Int>) -> Int\n  requires {}\n  ensures {}\n{{\nvar ys: List<Int> = xs\nvar w = {}\n{}assert ys.len() >= 0\n{}\n}}\n", helper, r, e, self.int(1), b, end)
    }
}
fn seeds() -> (u64, u64) { let g = |k: &str, d| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d); (g("FUZZ_SEED", 1), g("FUZZ_COUNT", 400)) }

#[test]
fn proofs_are_never_wrong() {
    let (s, n) = seeds(); let (mut proved, mut open, mut runs) = (0, 0, 0);
    for k in 0..n {
        let src = W { r: Rng(s * 1_000_003 + k * 7919), vars: vec![], n: 0 }.program(); let p = check::load("f.wsr", &src, &|_| None); assert!(p.diags.is_empty(), "{}\n{}", src, p.prog.sources.render(&p.diags[0])); let p = p.prog;
        let obs = prove::prove(&p); proved += obs.iter().filter(|o| o.proved).count(); open += obs.iter().filter(|o| !o.proved).count(); let c = compile::compile(&p); let f = p.find_fn("f").unwrap(); let mut g = Gen { p: &p, c: &c, pool: pool(&p), rng: Rng(k) };
        for i in 0..150 {
            let args: Vec<_> = p.funcs[f].params.iter().map(|t| g.value(t, i % 8, 0).unwrap()).collect(); let mut h = NoHost; let mut vm = Vm::new(&c, &p.sources, &mut h); vm.steps = 3000; let r = vm.call(f as u32, args.clone()); runs += 1;
            if let Err(t) = r { let own = t.calls.len() == 1 && t.msg.starts_with("the call breaks"); if own { continue }
                for o in &obs { assert!(!(o.proved && o.kind == t.kind.code() && o.span == t.span), "wrong proof of {} with {:?}\n{}\n{}", o.kind, args, src, t.render(&p.sources)) } }
        }
    }
    println!("{} programs, {} proved, {} open, {} runs", n, proved, open, runs); assert!(proved > open / 4);
}
#[test]
fn layout_is_stable_and_harmless() {
    let (s, n) = seeds(); let mut srcs: Vec<String> = (0..n).map(|k| W { r: Rng(s * 77 + k * 104729), vars: vec![], n: 0 }.program()).collect(); for f in std::fs::read_dir("examples").unwrap() { srcs.push(std::fs::read_to_string(f.unwrap().path()).unwrap()) }
    for src in srcs { let one = api::format("f", &src).ok().expect("parses"); let two = api::format("f", &one).unwrap_or_else(|r| panic!("{}\n{}", r.text, one)); assert_eq!(one, two);
        let shape = |s: &str| { let mut ids = 0; let (i, _, c) = wasurena::parser::parse(s, 0, &mut ids, false); (strip(&format!("{:?}", i)), c.len()) }; assert_eq!(shape(&src), shape(&one), "{}\n{}", src, one) }
}
/// Removes positions from a debug-printed tree.
fn strip(s: &str) -> String { let mut o = String::new(); let mut r = s; while let Some(i) = r.find("Span {") { o += &r[..i]; let e = r[i..].find('}').unwrap(); r = &r[i + e + 1..] } o += r; let mut out = String::new(); let mut it = o.split("id: "); out += it.next().unwrap(); for p in it { out += p.trim_start_matches(|c: char| c.is_ascii_digit()) } out }
#[test]
fn broken_source_never_crashes_the_tools() {
    let (s, n) = seeds(); let mut r = Rng(s); let mut srcs: Vec<String> = std::fs::read_dir("examples").unwrap().map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap()).collect(); srcs.push(check::PRELUDE_SRC.replace("extern fn", "fn")); let words: Vec<String> = srcs.iter().flat_map(|s| s.split_inclusive([' ', '(', ')', '{', '}', ',', '.', '\n']).map(String::from)).collect(); let geo = std::fs::read_to_string("examples/geometry.wsr").unwrap();
    for _ in 0..n * 8 {
        let k = r.below(srcs.len()); let mut parts: Vec<String> = srcs[k].split_inclusive([' ', '(', ')', '{', '}', ',', '.', '\n', '"', ':', '|']).map(String::from).collect();
        for _ in 0..1 + r.below(3) { let i = r.below(parts.len()); match r.below(4) { 0 => { parts.remove(i); } 1 => { let w = words[r.below(words.len())].clone(); parts.insert(i, w) } 2 => { let j = r.below(parts.len()); parts.swap(i, j) } _ => { let w = words[r.below(words.len())].clone(); parts[i] = w } } }
        let src = parts.concat(); let l = |n: &str| if n == "geometry" { Some(("geometry.wsr".to_string(), geo.clone())) } else { None };
        let ok = std::panic::catch_unwind(|| { let _ = api::check("f", &src, &l); if let Ok(t) = api::format("f", &src) { assert_eq!(api::format("f", &t).ok(), Some(t.clone()), "layout") } let _ = api::fix("f", &src, &l); }); assert!(ok.is_ok(), "crashed on:\n{}", src);
    }
}
