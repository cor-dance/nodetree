# AGENTS.md

This file is for LLM agents working on this repository. It covers how Arc
works, how the code is laid out, how to build and test it, the decisions already made, 
and what is unfinished. This was added by Claude Code with advice for itself and other 
LLMs for efficiency.

## The project

- `nodetree` is a "Pythonic XML ORM"; it binds the `exi` DOM layer into Python objects
- `nodetree` *is* the ORM layer: one flat Python module, no `sax`, `dom` or `orm`
  submodules. The public API follows NodeTree 0.3 (https://pypi.org/project/NodeTree/):
  `nodetree.Document`, `nodetree.Element`, `nodetree.Comment`,
  `nodetree.ProcessingInstruction`. The rest of the API may change freely from 0.3
  as long as these four stay. NodeTree 0.3's `nodetree.Stream` is not coming back:
  streams are read with asyncio through `Document.feed()`.
- `exi` is the Rust crate for W3C Efficient XML Interchange
  (https://github.com/arcriley/exi). It has its own SAX and DOM Python bindings;
  nodetree does not use them. nodetree uses `exi` through Rust only (`exi::dom`,
  `exi::xml`, `exi::grammar`, `exi::strings`).
- `exig` is an experimental "EXI Grammar" intended to be the cornerstone of EXI 1.2
  - Goal is to maintain compatability with EXI 1.x parsers
  - We refer to "EXI 1.0 Second Edition" as EXI 1.1
  - Header field `schemaId` is renamed `grammar` and is sha256 of exig document 
- Hosted publicly at https://github.com/arcriley/nodetree
- License `AGPL-3` with future commercial licensing available
- Edition 2021 (the `exi` crate is edition 2024, `rust-version = "1.87"`).
- Rust source code compiles to a static library which is linked by C layer
- Support for both CPython and MicroPython
- Support for WebAssembly wdth Emscripten (`wasm32-unknown-emscripten`) with both Pythons
- The crate is `no_std + alloc`; `std` (default) turns on `exi/std`.
- Each layer builds on the one below:
  1. Layer 1 is events (`exi` crate, its `sax` layer)
  2. Layer 2 is the document tree (`exi` crate, `exi::dom`)
  3. Layer 3 is XML ORM libraries such as nodetree (this repo).
- exi crate can handle any form of XML Data
  - .xml and .xsd (application/xml)
  - .exi and .exig (application/exi) with or without schema or grammar
  - Grammar can be explicit by schemas or inferred by example XML


## Coworking with Arc

- Consider Arc an expert in Python with more than 30 years experience with Python (starting with Python 1.2 on 68k NetBSD) and responds well to framing by PEP-8 and PEP-20 terms
- Use direct, simple language.
- Avoid double negatives and nested conditions.
- Say what happens and why.
- Say plainly whether you are reporting what you changed, recommending a change, or
  asking a question. Keep those separate.
- Read the actual files before giving advice.
- Ask when something is unclear instead of guessing.
- Commit or push only when Arc asks.
- Keep changes to comments small and in the existing style unless asked.
- Spec rules and their reasons belong in doc comments, next to the code they explain.
- Several agents (Codex, Antigravity, Gemini, Claude) work in this repo at once.
  - Create your own branch for editing
  - When committing credit yourself as Co-Authored-By and cite the tool and models(s) used
  - Merge and push to complete a task

## How code is written here

- Test-driven, doctests first even if code is happening in the same step
- PyDoc strings are mandatory and must contain at least one DocTest unit test, goal is >2
- Unit tests focus on the module, class, property, or method being documented
- Integration tests belong in tests/ as .py files
- Highlight all test changes for correctness in commit log

## Layout

| Path | What it holds |
|---|---|
| `src/lib.rs` | Crate docs, module list, re-exports of the C functions |
| `src/__init__.rs` | The `nodetree` module descriptor: docstring, version, credits, type table |
| `src/Document.rs` | `Document`: parsing (text, file objects, streams via `feed()`), root, children, attributes of the root |
| `src/Element.rs` | `Element`: name, attributes as a mapping, children as a sequence |
| `src/Comment.rs`, `src/ProcessingInstruction.rs` | `Comment` and `ProcessingInstruction` |
| `src/node.rs` | Child access shared by `Document` and `Element` (get, set, delete, append, pop) |
| `src/allocator.rs` | `no_std` only: Rust allocates from the C heap (`malloc`, `aligned_alloc`) and counts bytes for `nodetree_heap_used()` |
| `src/ffi.rs` | Table-driven C ABI: `NodetreeVal`, `NodetreeResult`, type, method, property and module descriptors |
| `include/nodetree_ffi.h` | Hand-written C header for `src/ffi.rs` and the exported functions. Change both together |
| `cpython/nodetree_cpython.c` | Generic CPython adapter: builds the module and types from the descriptor tables |
| `micropython/` | Generic MicroPython adapter, `micropython.mk`, `micropython.cmake` and build notes (unix and ESP32-C6) |
| `micropython/boards/NODETREE_ESP32_C6` | `ESP32_GENERIC_C6` with a 2.375 MiB app partition, so MicroPython + nodetree fits |
| `build.rs` | Writes `compiled_schemas.rs` (placeholder for `.exig` files named in `NODETREE_EXIG_PATH`) |
| `tests/` | Python integration tests; `run_micropython.py` runs the doctests and `test_tree.py` on MicroPython (unix or a board) |
| `docs/` | Sphinx config (`automodule:: nodetree`) |

Rust module files are named after the Python type they implement (`Document.rs`), so
they carry `#[allow(non_snake_case)]`.

## How the pieces fit

- Each type exports a static `NodetreeTypeDef` (`TYPE_DEF`) with callbacks for `new`,
  `free`, `str`, `len`, `contains`, `getitem`, `setitem`, methods and properties.
- `nodetree_root_module()` returns one `NodetreeModuleDef` listing the four types. The
  CPython and MicroPython adapters read these tables and know nothing about XML.
- Errors return a `NodetreeErr` code and a static message; the adapters map the code to
  `TypeError`, `ValueError`, `KeyError`, `IndexError`, `AttributeError` or `MemoryError`.
- Docstrings, with their doctests, live as static byte strings next to the Rust code.
- Without `std` (MicroPython on devices), Rust uses the C heap and each document's
  string tables use `GlobalConfig::device()`. MicroPython's GC cannot see the C heap,
  so the adapter calls `gc_collect()` as `nodetree_heap_used()` grows, but never while
  the GC is locked (it looks up `__del__` through the adapter during its sweep).

## Build and test

```sh
cargo build --release                     # target/release/libnodetree.a
python3 setup.py build_ext --inplace      # runs cargo, then links the CPython extension
python3 -m pytest tests                   # integration tests and every doctest in nodetree
```

`setup.py` runs `cargo build --release` itself and relinks the extension when
`libnodetree.a` is newer. Set `CARGO_TARGET` to cross-compile. The MicroPython build is
described in `micropython/README.md`.

The `exi` dependency comes from git (`Cargo.toml`), pinned by `Cargo.lock`. Run
`cargo update -p exi` to pick up new `exi` commits.

## C ABI

- `include/nodetree_ffi.h` is written by hand. Keep it in step with `src/ffi.rs` and
  the `#[no_mangle]` functions.
- Strings returned from Rust are `NodetreeStr { ptr, len, cap }`, UTF-8, freed with
  `nodetree_str_free`.
- `NodetreeVal` carries arguments and results: none, bool, int, str, bytes, a nodetree
  object handle, a stream marker, an opaque host object, or an omitted argument.

## Unfinished work

- `build.rs` only writes a placeholder for `NODETREE_EXIG_PATH`; compiling `.exig`
  grammars into static tables is not built yet.
- No Python access to XML namespaces, no CDATA nodes, no XPath or XSLT yet.
- EXI input and output from Python (reading and writing `.exi`) is not exposed yet.
- WebAssembly (`wasm32-unknown-emscripten`) builds are planned, not set up.
- No CI yet.
- MicroPython: `Document(reader)` has no asyncio stream path (the adapter calls `read()`
  synchronously), and `asyncio.StreamReader()` cannot be made without arguments there,
  so the two asyncio doctests and `test_document_asyncio_stream` fail on MicroPython.
  `test_single_module` fails there too: MicroPython types have no `__module__`.

### Not designed yet

Ask Arc before starting any of these.

- Schema-bound classes (mapping XSD or `.exig` types to Python classes).
- Lua bindings.

## Outside this repository

- The `exi` crate, its CPython SAX and DOM bindings, and its own `AGENTS.md` live in
  https://github.com/arcriley/exi. EXI interoperability policy, fixtures and
  benchmarks are documented there.
- Arc's design drafts are never added to the repo, and nothing here depends on them.
