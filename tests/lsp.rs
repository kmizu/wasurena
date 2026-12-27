use wasurena::{json::{parse, Json}, lsp::Lsp};
fn send(l: &mut Lsp, m: &str) -> String { l.handle(&parse(m).unwrap()).iter().map(Json::to_string).collect::<Vec<_>>().join("\n") }
fn text(m: &str, uri: &str, src: &str) -> String { let mut q = String::new(); wasurena::json::quote(src, &mut q); if m == "didOpen" { format!("{{\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"{}\",\"text\":{}}}}}}}", uri, q) } else { format!("{{\"method\":\"textDocument/didChange\",\"params\":{{\"textDocument\":{{\"uri\":\"{}\"}},\"contentChanges\":[{{\"text\":{}}}]}}}}", uri, q) } }
#[test]
fn an_editing_session() {
    let mut l = Lsp::default(); let u = "file:///tmp/a%20b.wsr"; let ask = |l: &mut Lsp, m: &str, line: u32, ch: u32| send(l, &format!("{{\"id\":1,\"method\":\"textDocument/{}\",\"params\":{{\"textDocument\":{{\"uri\":\"{}\"}},\"position\":{{\"line\":{},\"character\":{}}},\"range\":{{\"start\":{{\"line\":0,\"character\":0}},\"end\":{{\"line\":99,\"character\":0}}}}}}}}", m, u, line, ch));
    assert!(send(&mut l, "{\"id\":0,\"method\":\"initialize\",\"params\":{}}").contains("hoverProvider"));
    // The emoji takes two UTF-16 units and four bytes, so this also checks the positions.
    let src = "fn f(x: Int) -> Int { x + 1 }\nfn main() uses console { let 花 = \"🌸\"; console.print(\"{花.lenght()} {f(2)}\") }\n"; let o = send(&mut l, &text("didOpen", u, src)); let col = src.lines().nth(1).unwrap().split("lenght").next().unwrap().encode_utf16().count();
    assert!(o.contains("E045") && o.contains(&format!("{{\"line\":1,\"character\":{}}}", col)) && o.contains(u), "{} {}", col, o);
    assert!(ask(&mut l, "codeAction", 0, 0).contains("\"newText\":\"len\""), "{}", ask(&mut l, "codeAction", 0, 0));
    let src = src.replace("lenght", "len"); assert!(send(&mut l, &text("didChange", u, &src)).contains("\"diagnostics\":[]"));
    let line = src.lines().nth(1).unwrap(); let c = line.split("f(2)").next().unwrap().encode_utf16().count() as u32; assert!(ask(&mut l, "hover", 1, c).contains("fn f(x: Int) -> Int"), "{}", ask(&mut l, "hover", 1, c));
    assert!(ask(&mut l, "definition", 1, c).contains("\"start\":{\"line\":0,\"character\":3}"), "{}", ask(&mut l, "definition", 1, c)); let c = line.split("花.len").next().unwrap().encode_utf16().count() as u32; assert!(ask(&mut l, "hover", 1, c).contains("花: Text"), "{}", ask(&mut l, "hover", 1, c));
    assert!(ask(&mut l, "documentSymbol", 0, 0).contains("\"name\":\"main\"") && ask(&mut l, "formatting", 0, 0).contains("fn f(x: Int) -> Int {\\n  x + 1\\n}"));
    assert!(send(&mut l, "{\"id\":5,\"method\":\"x/y\"}").contains("-32601") && send(&mut l, "{\"method\":\"$/whatever\"}").is_empty());
}
/// Half-typed programs are the normal case in an editor. None may crash the server.
#[test]
fn half_typed_programs_do_no_harm() {
    let mut l = Lsp::default(); for f in ["todo", "guestbook", "payments"] { let s = std::fs::read_to_string(format!("examples/{}.wsr", f)).unwrap(); let ends: Vec<usize> = s.char_indices().map(|c| c.0).collect(); for k in ends.iter().step_by(23) { let t = &s[..*k]; send(&mut l, &text("didOpen", "file:///x.wsr", t)); let n = t.matches('\n').count(); for m in ["hover", "codeAction", "documentSymbol", "formatting", "definition"] { send(&mut l, &format!("{{\"id\":1,\"method\":\"textDocument/{}\",\"params\":{{\"textDocument\":{{\"uri\":\"file:///x.wsr\"}},\"position\":{{\"line\":{},\"character\":3}},\"range\":{{\"start\":{{\"line\":0,\"character\":0}},\"end\":{{\"line\":{},\"character\":0}}}}}}}}", m, n / 2, n)); } } }
}
