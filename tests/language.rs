use wasurena::{api, check, compile, host::*, json, types::*, value::*, vm::*, builtins::Effect};
fn none(_: &str) -> Option<(String, String)> { None }
fn eval(src: &str) -> String { let (p, c) = api::build("t.wsr", src, &none).unwrap_or_else(|r| panic!("{}\n{}", r.text, src)); let m = p.prog.find_fn("main").unwrap(); let mut s = Sim::default(); let r = Vm::new(&c, &p.prog.sources, &mut s).call(m as u32, vec![]); let mut o = s.printed; if let Err(t) = r { o.push(format!("stopped {}", t.kind.code())) } o.join("\n") }
fn show(e: &str) -> String { eval(&format!("fn main() uses console {{ console.print(\"{{{}}}\") }}", e)) }
fn codes(src: &str) -> Vec<&'static str> { check::load("t.wsr", src, &none).diags.iter().map(|d| d.code).collect() }

#[test]
fn constructor_numbers_match_the_prelude() { let p = check::load("t", "", &none).prog; for (i, n) in PRELUDE_CTORS.iter().enumerate() { assert_eq!(p.ctors[i].name, *n) } }
#[test]
fn expressions() {
    for (e, v) in [("1 + 2 * 3", "7"), ("(1 + 2) * 3", "9"), ("-7 / 2", "-3"), ("-7 % 3", "-1"), ("10 - 3 - 2", "5"), ("1.5 * 2.0", "3.0"), ("1 < 2 && !(2 < 1)", "true"), ("[1, 2].concat([3])", "[1, 2, 3]"), ("(0..4).filter(|x| x % 2 == 0)", "[0, 2]"),
        ("\"aé日\".len()", "3"), ("\"aé日\".slice(1, 3)", "é日"), ("\"a,b\".split(\",\")", "[\"a\", \"b\"]"), ("\"12x\".to_int()", "None"), ("map_of([(2, \"b\"), (1, \"a\")]).keys()", "[1, 2]"), ("[3, 1, 2].sort()", "[1, 2, 3]"), ("[\"bb\", \"a\"].sort_by(|s| s.len())", "[\"a\", \"bb\"]"),
        ("if 1 > 2 { 1 } else if 2 > 3 { 2 } else { 3 }", "3"), ("compare((1, \"b\"), (1, \"a\"))", "1"), ("[1, 2, 3].fold(0, |a, b| a + b)", "6"), ("0.0 == -0.0", "true"), ("Some(1) == None", "false"), ("json.format(JsonList([JsonInt(1), JsonText(\"q\")]))", "[1,\"q\"]"), ("3.14159.to_text(2)", "3.14"), ("\"\\u{1F600}\".len()", "1")] { assert_eq!(show(e), v, "{}", e) }
}
#[test]
fn stops() { for (e, k) in [("1 / 0", "divide"), ("[1][1]", "index"), ("[1][-1]", "index"), ("9223372036854775807 + 1", "overflow"), ("(-9223372036854775807 - 1) / -1", "overflow"), ("panic(\"x\")", "panic"), ("\"a\".repeat(-1)", "requires")] { let s = if e.starts_with("panic") { eval("fn main() { panic(\"x\") }") } else { show(e) }; assert_eq!(s, format!("stopped {}", k), "{}", e) } }
#[test]
fn values_do_not_alias() { assert_eq!(eval("type P = { xs: List<Int> }\nfn main() uses console {\n  var a = P { xs: [1, 2] }\n  let b = a\n  a.xs[0] = 9\n  var c = a.xs\n  c = c.push(3)\n  let f = || c.len()\n  c = []\n  console.print(\"{a} {b} {f()}\")\n}"), "P { xs: [9, 2] } P { xs: [1, 2] } 3") }
#[test]
fn error_codes() {
    for (src, c) in [("fn f() -> Int { x }", "E024"), ("fn f() -> Int { \"a\" }", "E040"), ("fn f() { console.print(\"a\") }", "E030"), ("fn f(a: Int, b: Int) -> Int { f(1, b) }", "E048"), ("fn f(o: Option<Int>) -> Int { match o { Some(x) => x } }", "E050"), ("fn f(b: Bool) -> Int { match b { _ => 1, true => 2 } }", "E052"), ("fn f() { let x = 1\n x = 2 }", "E042"), ("fn f() uses fs { fs.write(\"a\", \"b\") \n () }", "E041"),
        ("fn f() -> Int { 1 < 2 < 3 }", "E015"), ("fn f() { break }", "E054"), ("type T = { a: Int } where a > 0\nfn f() -> T { var t = T { a: 1 }\n t.a = 0\n t }", "E043"), ("fn f(g: fn() -> Unit) -> List<fn() -> Unit> { [g] }", "E040"), ("fn f(x: Strin) {}", "E023"), ("fn f() requires console.read_line() == None {}", "E030"), ("use nothing", "E020")] { assert_eq!(codes(src).first(), Some(&c), "{}\n{:?}", src, codes(src)) }
}
#[test]
fn effects_cannot_be_hidden() {
    // Through a higher-order call, a stored function, a returned function and a record field.
    for src in ["fn f() { let _ = [1].map(|x| { console.print(\"a\")\n x }) }", "fn f() { let g = || console.print(\"a\")\n g() }", "fn mk() -> fn() -> Unit { || console.print(\"a\") }", "type H = { run: fn() -> Unit }\nfn f() -> H { H { run: || console.print(\"a\") } }", "fn keep(g: fn() -> Unit) -> fn() -> Unit { g }", "fn f() -> Option<fn() -> Unit> { Some(|| console.print(\"a\")) }", "fn id<T>(x: T) -> T { x }\nfn f() { let g = id(|| console.print(\"a\"))\n g() }"] { let c = codes(src); assert!(c.contains(&"E030") || c.contains(&"E040"), "{}\n{:?}", src, c) }
    assert!(codes("fn twice(g: fn() -> Unit) { g()\n g() }\nfn main() uses console { twice(|| console.print(\"a\")) }").is_empty());
}
#[test]
fn fixes_lead_to_a_valid_program() {
    let (t, _) = api::fix("t.wsr", "fn add(a: Int, b: Int) -> Int { a + b }\nfn half(x: Float) -> Float { x * 1 }\nfn show(xs: List<Int>) -> Text { xs.lenght().to_string() }\nfn say(s: Text) { print(\"{s} {add(1, 2)}\") }\nfn main() uses console { say(show([1])) }\n", &none); let r = api::check("t.wsr", &t, &none); assert!(r.ok, "{}\n{}", t, r.text)
}
/// Every `ensures` in the prelude is a fact that the prover trusts, so test each through a checked wrapper.
#[test]
fn prelude_promises_hold() {
    let p = check::load("t", "", &none).prog; let mut src = String::new(); let mut n = 0;
    for f in &p.funcs { let d = &f.decl; if d.ensures.is_empty() || f.params.iter().any(|t| matches!(t, Type::Fn(..))) || !f.effs.is_empty() || f.name == "is_ok" { continue } n += 1; let ps: Vec<String> = d.params.iter().zip(&f.params).map(|(q, t)| format!("_ {}: {}", q.name.text, p.show(t, &f.generics.iter().map(|_| "Int".into()).collect::<Vec<_>>()))).collect(); let args: Vec<_> = d.params.iter().map(|q| q.name.text.clone()).collect();
        let call = match f.name.split_once('.') { Some((_, m)) => format!("{}.{}({})", args[0], m, args[1..].join(", ")), None => format!("{}({})", f.name, args.join(", ")) }; let con: String = d.requires.iter().map(|e| format!("  requires {}\n", p.sources.text(e.span))).chain(d.ensures.iter().map(|e| format!("  ensures {}\n", p.sources.text(e.span)))).collect();
        src += &format!("fn w{}({}) -> {}\n{}{{ {} }}\n", n, ps.join(", "), p.show(&f.ret, &f.generics.iter().map(|_| "Int".into()).collect::<Vec<_>>()), con, call) }
    assert!(n > 15); let r = api::test("t.wsr", &src, &none, 300, 7); assert!(r.ok, "{}\n{}", src, r.text)
}
#[test]
fn examples_are_good() { let mut n = 0; for f in std::fs::read_dir("examples").unwrap() { let f = f.unwrap().path(); let s = std::fs::read_to_string(&f).unwrap(); let l = |m: &str| std::fs::read_to_string(format!("examples/{}.wsr", m)).ok().map(|t| (format!("{}.wsr", m), t)); let r = api::test("t", &s, &l, 60, 3); assert!(r.ok, "{}\n{}", f.display(), r.text); assert_eq!(api::format("t", &s).ok(), Some(s), "{}", f.display()); n += 1 } assert!(n >= 12) }
#[test]
fn diff_finds_the_edge_case() { let a = std::fs::read_to_string("examples/discount_old.wsr").unwrap(); let b = std::fs::read_to_string("examples/discount_new.wsr").unwrap(); let r = api::diff(("a", &a, &none), ("b", &b, &none), 200, 1); assert!(!r.ok && r.text.contains("total: 1000, member: true"), "{}", r.text); assert!(api::diff(("a", &a, &none), ("b", &a, &none), 200, 1).text.starts_with("the versions are equivalent")) }
#[test]
fn diff_reports_new_permissions() { let r = api::diff(("a", "fn main() uses console { console.print(\"a\") }", &none), ("b", "fn main() uses console, net { console.print(\"a\")\n let _ = net.get(\"http://x.example/\") }", &none), 50, 1); assert!(r.text.contains("PERMISSIONS  the program now also uses net") && !r.ok, "{}", r.text) }

/// Dies at a chosen request, before or after doing it.
struct Mortal<'a> { sim: &'a mut Sim, left: usize, after: bool }
impl Host for Mortal<'_> { fn perform(&mut self, e: Effect, a: &[Value]) -> Answer { if self.left == 0 { if self.after { self.sim.perform(e, a)?; } return Err((Kind::Killed, "killed".into())) } self.left -= 1; self.sim.perform(e, a) } }
#[test]
fn a_crash_at_any_point_can_be_resumed() {
    let src = std::fs::read_to_string("examples/payments.wsr").unwrap(); let (p, c) = api::build("p", &src, &none).ok().unwrap(); let (p, m) = (&p.prog, p.prog.find_fn("main").unwrap() as u32); let start = || { let mut s = Sim::default(); s.files.insert("payments.txt".into(), "ann 5\nbob x\ncat 7\ndan 1".into()); s };
    let mut whole = start(); Vm::new(&c, &p.sources, &mut whole).call(m, vec![]).unwrap(); let steps = whole.log.len(); let (mut doubts, mut resumed) = (0, 0);
    for k in 0..steps { for after in [false, true] {
        let mut world = start(); let mut text = Journal::header(); { let mut h = Mortal { sim: &mut world, left: k, after }; let mut r = Recorder { past: vec![], pos: 0, live: Some(&mut h), sink: Some(Box::new(|l, _| { text.push_str(l); Ok(()) })), in_doubt: InDoubt::Ask, ..Default::default() }; assert!(Vm::new(&c, &p.sources, &mut r).call(m, vec![]).is_err()); }
        // The journal may also be torn in the middle of its last line.
        for cut in [0, 5] { if cut > 0 && after { continue } let t = &text[..text.len() - cut]; let j = Journal::parse(t).unwrap(); let mut w = world.clone(); let mut r = Recorder { past: j.entries.clone(), pos: 0, live: Some(&mut w), sink: None, in_doubt: InDoubt::Ask, ..Default::default() };
            let got = Vm::new(&c, &p.sources, &mut r).call(m, vec![]); drop(r); match got { Ok(_) => { resumed += 1; assert_eq!(w.files, whole.files, "killed at {} ({})", k, after) } Err(t) => { assert_eq!(t.kind, Kind::InDoubt); doubts += 1; assert_eq!(j.entries.last().unwrap().op, "fs.append");
                // The person looks at the ledger and settles it either way.
                let mut r = Recorder { past: j.entries.clone(), pos: 0, live: Some(&mut w), sink: None, in_doubt: if after { InDoubt::Done } else { InDoubt::Retry }, ..Default::default() }; Vm::new(&c, &p.sources, &mut r).call(m, vec![]).unwrap(); drop(r); assert_eq!(w.files, whole.files) } } }
    } }
    assert!(resumed > steps && doubts > 0, "{} {}", resumed, doubts);
}
#[test]
fn json_round_trips() { for s in ["null", "[1,-2.5,\"a\\n\\u0001é\",{\"k\":[]}]", "9223372036854775807", "1e300"] { let j = json::parse(s).unwrap(); assert_eq!(json::parse(&j.to_string()).unwrap(), j) } for s in ["", "01", "[1,]", "{\"a\"}", "\"\\ud800\"", "nul", "1 2", "\"\n\"", "+1"] { assert!(json::parse(s).is_err(), "{}", s) } }
#[test]
fn fused_code_keeps_error_positions() { let (p, c) = api::build("t", "fn main() {\n  let xs = [1]\n  let i = 3\n  let _ = xs[i]\n}", &none).ok().unwrap(); let _ = compile::rc(1); let e = Vm::new(&c, &p.prog.sources, &mut NoHost).call(p.prog.find_fn("main").unwrap() as u32, vec![]).unwrap_err(); assert_eq!(p.prog.sources.text(e.span), "xs[i]") }
#[test]
fn tuple_parameters() {
    let src = "fn main() uses console {\n  let xs = [(\"a\", 1), (\"b\", 2)]\n  console.print(\"{xs.map(|(k, v)| \"{k}{v}\")} {xs.fold(0, |acc, (_, v)| acc + v)} {xs.map(|(k, _)| [(1, 2)].map(|(a, b)| \"{k}{a}{b}\"))}\")\n  let ys = xs.map(|(k, v)| {\n    // doubled\n    let n = v * 2\n    (n, k)\n  })\n  console.print(\"{ys} {xs.sort_by(|(_, v)| -v)}\")\n}\n";
    assert_eq!(eval(src), "[\"a1\", \"b2\"] 3 [[\"a12\"], [\"b12\"]]\n[(2, \"a\"), (4, \"b\")] [(\"b\", 2), (\"a\", 1)]"); let f = api::format("t", src).ok().unwrap(); assert!(f.contains("|(k, v)| \"{k}{v}\"") && f.contains("|(k, v)| {\n    // doubled\n"), "{}", f); assert_eq!(api::format("t", &f).ok().unwrap(), f); assert_eq!(eval(&f), eval(src)); assert!(codes("fn main() { let _ = [1].map(|(a, b)| a) }").contains(&"E040"));
}
#[test]
fn small_helpers() { for (e, r) in [("\\\"12\\\".is_digits()", "true"), ("\\\"\\\".is_digits()", "false"), ("\\\"-1\\\".is_digits()", "false"), ("\\\"aZ\\\".is_letters()", "true"), ("\\\"a1\\\".is_letters()", "false"), ("\\\"7\\\".pad_start(3, fill: \\\"0\\\")", "007"), ("\\\"1234\\\".pad_start(3, fill: \\\"0\\\")", "1234"), ("map_of([(1, 2)]).get_or(1, default: 0)", "2"), ("map_of([(1, 2)]).get_or(5, default: 0)", "0")] { assert_eq!(show(&e.replace("\\\"", "\"")), r, "{}", e) } }
