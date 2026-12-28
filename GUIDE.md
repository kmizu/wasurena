# Wasurena on one page

This page is the whole language. It is written so that a model that has never seen Wasurena can write it correctly. Files end in `.wsr`.

```wasurena
type Account = { owner: Text, balance: Int } where balance >= 0   // every value of the type satisfies the condition
type Shape = Circle(radius: Float) | Rect(width: Float, height: Float)
const LIMIT: Int = 100

fn withdraw(account: Account, amount: Int) -> Result<Account, Text>
  requires amount > 0
{
  if amount > account.balance { return Err("only {account.balance} left") }
  Ok(Account { ..account, balance: account.balance - amount })
}

fn main() -> Result<Unit, Text> uses fs.read, console {
  var total = 0
  for line in fs.read("numbers.txt")?.lines() {
    total += line.to_int().ok_or("not a number: {line}")?
  }
  console.print("total {total}")
  Ok(())
}

test "adds the lines" with World { ..empty_world(), files: map_of([("numbers.txt", "1\n2")]) } {
  assert main() == Ok(())
  assert sim.printed() == ["total 3"]
}
```

## Rules that differ from other languages

- A block's value is its last expression. Statements end at the line break. A non-Unit value that is not used is an error; write `let _ = ...` to drop it on purpose.
- `let` cannot change, `var` can. Parameters cannot change. Values never alias: after `var b = a`, changing `b` leaves `a` alone. `xs[0].name = "x"` updates a `var` in place.
- If a function has several parameters of the same type, calls name them: `clamp(value: x, low: 0, high: 9)`. A variable or field with the parameter's name needs no label. Labels follow the parameter order. A parameter declared `_ a: Int` needs no label. The same holds for variants, but patterns are positional.
- Text is joined by interpolation, `"{a} and {b + 1}"`, never `+`. A text literal stays on one line; its escapes are `\n`, `\t`, `\"`, `\\` and `\{`.
- Operators are `+ - * / %`, `== !=` on any type, `< <= > >=` on Int, Float and Text, `&& || !`, and `+=`. `if a { x } else if b { y } else { z }` is an expression.
- Int (64 bits) and Float never mix: use `.to_float()`, `.to_int()`. `/` on Int truncates towards zero. Overflow stops the program.
- There is no null and no exception. Use `Option` and `Result`, with `?`, `match`, `.unwrap_or(d)`, `.ok_or(e)`, `.map_err(f)`. In a function that returns Result, turn an Option into a Result before `?`.
- `match` must cover every case. Arms are separated by line breaks or commas. Patterns: `Some(x)`, `Point { x, .. }`, `(a, b)`, `[]`, `[first, ..rest]`, `"text"`, `3`, `true`, `_`, with `if` guards. There is no `a | b` pattern.
- Methods exist only on built-in types. Call your own functions as `area(shape)`. Anonymous functions are `|x| x + 1`, `|x, y| { ... }`, or `|(k, v)| ...` for a tuple, and they capture copies.
- Loops: `for x in xs`, `for i in 0..n`, `while c { }`, with `break` and `continue`. A `while` may state `invariant c`.
- Type parameters: `fn first<T>(xs: List<T>) -> Option<T>`. A function type is `fn(Int) -> Text`.
- `use geometry` loads `geometry.wsr` from the same directory: `geometry.area(s)`, `geometry.Circle(1.0)`, `geometry.Shape`.

## Usual ways to write things

```wasurena
var counts: Map<Text, Int> = map_of([])
for w in words { counts = counts.insert(w, counts.get_or(w, default: 0) + 1) }
let ranked = counts.entries().sort_by(|(word, n)| (-n, word))   // most frequent first, then by name
for (i, (word, n)) in ranked.slice(0, 10).enumerate() { console.print("{i + 1}. {word} {n}") }
let clock = "{minutes / 60}:{(minutes % 60).to_text().pad_start(2, fill: "0")}"
match line.split(" ") {
  ["move", from, to] => move(from, to)
  _ => Err("bad command: {line}")
}
```

## Effects

A function that touches the world says so: `uses console, fs.read, fs.write, net, serve, clock, random, env` (`fs` means both). A caller declares what it calls. A function that receives a function does not declare that function's effects; the caller does. There is no other way to reach the world.

| Call | Result |
| --- | --- |
| `console.print(t)`, `console.read_line()` | Unit, Option<Text> |
| `fs.read(path)`, `fs.list(dir)`, `fs.exists(path)` | Result<Text, Text>, Result<List<Text>, Text>, Bool |
| `fs.write(path, text)`, `fs.append(path, text)`, `fs.remove(path)` | Result<Unit, Text> |
| `net.get(url)`, `net.post(url, body)` | Result<Response, Text>; Response has `status: Int`, `body: Text`. Redirects are not followed |
| `clock.now()`, `clock.sleep(ms)` | Int (ms since 1970), Unit |
| `random.int(low, high)` | Int, both ends included |
| `env.get(name)`, `env.args()` | Option<Text>, List<Text> |
| `serve.next()`, `serve.reply(reply)` | Option<Request>, Unit; see below |
| `sim.printed()`, `sim.replies()` | List<Text>, List<Reply>; tests only |

## Web services

`serve.run(start, handle)` runs a service with a state. For each request it calls `handle(state, request)`, which gives the next state and the reply.

```wasurena
type State = { hits: Int }

fn handle(s: State, r: Request) -> (State, Reply) {
  match (r.method, r.path.split("/")) {
    ("GET", ["", "hello", name]) => (State { ..s, hits: s.hits + 1 }, serve.text(200, "hello {name}, visitor {s.hits + 1}"))
    _ => (s, serve.text(404, "nothing here"))
  }
}

fn main() uses serve {
  let _ = serve.run(State { hits: 0 }, handle)
}

test "counts" with World { ..empty_world(), requests: [serve.request("GET", "/hello/ann", "")] } {
  main()
  assert sim.replies() == [serve.text(200, "hello ann, visitor 1")]
}
```

- A Request has `method`, `path` (without the query, decoded), `query`, `headers` (lower-case names), both `Map<Text, Text>`, and `body`. A Reply is `serve.text(200, body)`, `serve.html(200, body)`, `serve.json(200, value)`, or `Reply { status, headers, body }`.
- Run it with `wasurena run FILE --allow serve=8080 --journal J`. Connections are handled side by side, but the program sees one request at a time.
- If `handle` stops on an error or runs for too long, the client gets status 500, the state stays as it was before the request, and the service goes on. Files that `handle` already wrote stay written, so check first and write last. `wasurena test` still reports such errors.
- With a journal the state survives a crash. After a change of the program, run the same command: the recorded version finishes its work, and the new one takes over the state. If the outermost record gained a field, it begins with the value in `start`. Any other change of shape is refused; `wasurena state J` prints the state as JSON, and `wasurena state J FILE` sets it. The code of `main` before `serve.run` runs again for a new version.
- `serve.next()` (Option<Request>) and `serve.reply(reply)` are there for loops of your own. An error then stops the program.

## Conditions

`requires` (the caller's duty), `ensures` (the function's promise, about `result`), `where` on record types, `invariant`, and `assert`. All are checked at run time, always. `wasurena check` also tries to prove them for all inputs, together with every index and division, and lists what it could not prove. `wasurena test` looks for counterexamples in the whole program, so give a function a `requires` when it does not accept every input.

## Built-in functions

All methods are called with parentheses: `xs.len()`. None changes its receiver; `insert`, `remove` and `push` return the new value.

- Any: `min(a, b)`, `max(a, b)`, `abs(n)` on Int; `compare(a, b)` gives -1, 0 or 1 for any type; `panic(message)`; `map_of([(k, v)])`.
- Int: `to_float`, `to_text`. Float: `to_int`, `floor`, `round`, `sqrt`, `to_text(digits)`.
- Text: `len`, `is_empty`, `to_int` and `to_float` (Option), `trim`, `split(sep)`, `lines`, `chars` (List<Text>), `contains`, `starts_with`, `ends_with`, `replace(from, to)`, `slice(start, end)`, `find` (Option<Int>), `upper`, `lower`, `repeat(n)`, `code` (Option<Int>), `is_digits`, `is_letters` (ASCII, not empty), `pad_start(width, fill)`.
- List: `len`, `is_empty`, `get(i)`, `first`, `last` (Option), `xs[i]`, `push(x)`, `concat(ys)`, `slice(start, end)`, `reverse`, `contains`, `join(sep)`, `sort`, `sort_by(key)` (ascending by `key(x)`, which may be a tuple), `sum`, `map`, `filter`, `fold(start, f)`, `flat_map`, `any`, `all`, `find(f)`, `enumerate`, `zip`. These return new lists: write `xs = xs.push(1)`.
- Map (ordered by key): `len`, `get(k)` (Option), `get_or(k, default)`, `has(k)`, `insert(k, v)`, `remove(k)`, `keys`, `values`, `entries`.
- Option: `map`, `and_then`, `unwrap_or`, `ok_or`, `is_some`, `is_none`. Result: `map`, `map_err`, `and_then`, `unwrap_or`, `ok`, `is_ok`, `is_err`.
- `json.parse(t)` gives Result<Json, Text>, `json.format(j)` gives Text. `Json` is `JsonNull | JsonBool(value) | JsonInt(value) | JsonFloat(value) | JsonText(value) | JsonList(items) | JsonObject(fields: Map<Text, Json>)`.

## Working with the tools

1. `wasurena outline FILE` shows all interfaces. `wasurena context FILE FUNCTION` shows what you need to edit one function.
2. After an edit: `wasurena fix FILE`, then `wasurena check FILE`, then `wasurena test FILE`.
3. Before you hand over a change: `wasurena diff OLD NEW` shows inputs whose result changed, and permissions that were added.
4. For work that must not be done twice, run with `--journal J`. If it stops, fix the program and run the same command again: finished effects are not repeated, their recorded results are used, so the steps up to there must stay the same. If the run was killed during an effect, the next run asks: find out whether it happened, then add `--in-doubt retry`, `--in-doubt done`, or for `net.post` `--in-doubt answer=TEXT` with the body that got lost. `wasurena replay FILE J` repeats the recorded run without touching anything.

Every command takes `--json`.
