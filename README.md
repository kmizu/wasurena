# Wasurena

A programming language for authors who forget.

An AI that writes software keeps nothing between sessions: not what it wrote, not what it ran, not why a run failed. Wasurena (勿忘草, forget-me-not) keeps those things in the language. Every contact with the outside world appears in a function's type and passes through one gate, and that gate can refuse, record, replay, resume, or simulate.

```console
$ wasurena run payments.wsr --allow fs=. --journal run.journal
paid ann
paid bob
stopped[where]: the value Payment { person: "cat", amount: 0 } breaks the `where` condition of its type
$ # fix the bug in payments.wsr, then run the same command
$ wasurena run payments.wsr --allow fs=. --journal run.journal
wasurena: continuing after 5 recorded step(s)
skipped, bad amount: cat 0
paid dan
```

Nobody was paid twice, although the program changed in between.

- `GUIDE.md` is the whole language on one page (`wasurena guide`).
- `DESIGN.ja.md` explains the design, its limits and prior work, in Japanese.
- `examples/` holds thirteen programs, among them a web service.

## Build

```console
$ cargo build --release      # target/release/wasurena
$ cargo test --release       # FUZZ_COUNT=2000 for a longer random campaign
$ web/build.sh               # the engine for web/index.html
```

## Services that keep going

```console
$ wasurena run examples/guestbook.wsr --allow serve=8080 --journal book.journal
```

An error in a request ends that request, not the service, and leaves no trace in the state. Stop the service at any moment, change the program, and run the same command: the journal holds the version that wrote it, so that version rebuilds the state and the new one takes it over.

## Editors

`wasurena lsp` is a language server on standard input and output: errors while typing, their fixes, types on hover, go to definition, outline, formatting, and marks on conditions that are not proved. For example, in Neovim 0.11 or later:

```lua
vim.filetype.add({ extension = { wsr = "wasurena" } })
vim.lsp.config("wasurena", { cmd = { "wasurena", "lsp" }, filetypes = { "wasurena" } })
vim.lsp.enable("wasurena")
```

The server is tested by its protocol messages, not yet inside an editor. There is no syntax colouring yet.

## Status

Version 0.3.1 is an early release. The language will still change. It has no packages, no database access, no TLS for its server (put a proxy in front), and no parallel computation: a server reads and writes connections side by side, but the program handles one request at a time. It is interpreted: a recursive Fibonacci runs at roughly the speed of CPython or a little slower.

A journal holds everything the program read, including file contents, environment variables, and requests with their headers. It is created readable by its owner only. Treat it like the data itself.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option. Unless you state otherwise, any contribution that you intentionally submit for inclusion in Wasurena, as defined in the Apache-2.0 license, is licensed in the same way, without any additional terms or conditions.
