# AGENTS.md

These notes are for agents working on [nodetree](https://github.com/arcriley/nodetree).
Read the [0.9 API draft](README.md#proposed-09-api) for the proposed Python
interface. Check the Rust descriptors, docstrings and tests for what works today.
Arc is reviewing the draft. Keep proposals separate from decisions.

## The project

- nodetree is a Pythonic XML ORM. Python objects refer to nodes in an
  `exi::dom` tree. Editing a paragraph edits the document that owns it.
- Keep one flat Python module and the four types from
  [NodeTree 0.3](https://pypi.org/project/NodeTree/) that define the tree,
  `Document`, `Element`, `Comment` and `ProcessingInstruction`. Other details
  of 0.3 may change. Use `Document.feed()` for streams. Leave `Stream` retired.
- The same Rust static library supplies the API to CPython and MicroPython.
  Rust edition 2021, `#![no_std]` with `alloc`. The default `std` feature enables
  `exi/std`. Keep the device build in mind when adding dependencies.
- Licensed under `AGPL-3.0-or-later`. Commercial licensing is planned.

## Designing the Python API

> Perfection is achieved, not when there is nothing more to add, but when there is nothing left to take away.
>
> — Antoine de Saint-Exupéry

Use [PEP 20, The Zen of Python](https://peps.python.org/pep-0020/) to decide
what belongs in nodetree. Begin with the Python someone would like to write.
Before adding a public name, show the smallest real example that needs it.
Then try removing it. If the example reads as well using ordinary Python,
leave it out.

- **One obvious way.** An integer selects a child. A name selects an attribute.
  `p[1][0] = 'both'` needs no text setter. Avoid aliases, getters for properties
  and separate parsing APIs for each kind of input.
- **Explicit is better than implicit.** A string passed to `Document` is XML.
  The application opens a file, awaits a read or chooses a grammar. An
  attribute named `append` must never hide `elem.append`.
- **Readability counts.** In `<p>a<b/>c</p>`, the children are `'a'`, the
  element and `'c'`, in that order. Keep spaces in the text where the author
  put them. Avoid special properties for text before or after a child.
- **Errors should never pass silently.** Preserve the distinction between a
  missing attribute, an empty value, an invalid index and unfinished input.
  Give invalid edits a predictable exception and leave the tree intact.
- **Namespaces matter.** Write `{uri}element` in Python. Represent the name by
  its namespace URI and local name. Prefixes have scope and can change.
  Never compare just the local part or make callers split a string to find it.

Two good tests of a design are an XHTML paragraph with inline SVG and a
long-lived XMPP stream. Can a program distinguish the two vocabularies'
`title` elements? Can it take one complete stanza, release it and keep reading
when the next stanza ends halfway through a UTF-8 character?

## Where the work belongs

| Layer | Responsibility |
| --- | --- |
| `exi` readers, writers and grammars | XML and EXI events, encoding, string tables, XSD and compiled grammars |
| `exi::dom` | Document storage, node relationships, namespace bindings, tree operations |
| Planned Rust layer over `exi::dom` | XPath evaluation, XQuery and XSLT |
| `nodetree` | Python values, protocols, exceptions, docstrings and the lifetime of live node references |
| C adapters | Translate between interpreter objects and the shared Rust descriptors |

nodetree uses the [exi crate](https://github.com/arcriley/exi) directly from
Rust. Keep its Python SAX and DOM bindings independent. Avoid `nodetree.sax`,
`nodetree.dom` and `nodetree.orm` submodules.

The intermediate layer is unwritten. It may be one crate or several. Keep
the shared XPath and XQuery data model close to `exi::dom` so all three
languages can use the same node identities and namespace bindings. XSLT
and XQuery should be able to reuse XPath evaluation. Tree edits should work
with the whole layer omitted. Keep language parsers out of the Python adapters.

## Coworking with Arc

- Arc has worked with Python since 1.2 on 68k NetBSD. Use PEP 8 and PEP 20
  terms when useful. Be direct. Say what happens and why. Avoid double
  negatives and nested conditions.
- Read the files before giving advice. Distinguish changes, recommendations
  and questions. Ask when the intended behavior is unclear.
- Several agents may be working at once. Check `git status` and `git log`
  before editing. Create your own branch. Leave other people's changes alone.
- Arc reviews docstrings and doctests. Keep comment edits small and preserve
  the reasons behind rules. Put spec references beside the code they explain.
- Commit, merge or push only when Arc asks. When committing, identify the
  tool and model in a `Co-Authored-By` trailer. Highlight all test changes
  and explain what they check.

## How code is written here

Write the Python doctest first. Every public module, type, property and method
needs a Python docstring with at least one doctest. Aim for three or more
examples covering normal use, a boundary and an error. These are the unit
tests for that specific item. Put interactions between items in `tests/*.py`.

The Python docstrings are static byte strings beside the Rust implementation.
Keep examples runnable on both interpreters where possible. A README example
describing a proposal becomes a doctest when its behavior is agreed.

## Layout

| Path | What it holds |
| --- | --- |
| `src/lib.rs` | Crate docs, modules, C exports and device panic handling |
| `src/__init__.rs` | Module docstring, version, credits and public type table |
| `src/Document.rs` | Parsing, incremental input, shared document state, root and root attribute access |
| `src/Element.rs` | Element names, attribute keys and child operations |
| `src/Comment.rs`, `src/ProcessingInstruction.rs` | The remaining node types |
| `src/node.rs` | Child lookup, replacement, deletion, copying, import, append and pop |
| `src/allocator.rs` | Device allocator and C heap accounting |
| `src/ffi.rs`, `include/nodetree_ffi.h` | Rust descriptors and their hand-written C declarations |
| `cpython/nodetree_cpython.c` | CPython adapter |
| `micropython/` | MicroPython adapter, Make and CMake integration, build notes |
| `micropython/boards/NODETREE_ESP32_C6` | ESP32-C6 board with a 2.375 MiB app partition |
| `build.rs` | Writes a placeholder `compiled_schemas.rs` for `NODETREE_EXIG_PATH` |
| `tests/test_tree.py`, `tests/run_micropython.py` | Integration tests and the MicroPython test runner |
| `docs/` | Sphinx configuration and `automodule:: nodetree` |

Rust modules named after Python types keep their capitalization with
`#[allow(non_snake_case)]`.

## How the pieces fit

- `NodetreeDocInner` owns a ready document or an incremental reader and
  builder. Handles hold an `Rc<RefCell<NodetreeDocInner>>` and a `NodeId`.
  A document's string tables must outlive its tree, reader and grammars.
- Reading a child wraps an existing node. Insertion currently copies or
  imports nodes in several paths. Cross-document `Element.append(element)`
  also redirects the supplied handle. `pop()` imports a branch into a fresh
  document. Check references to descendants as well as the branch itself
  when changing this code. A live Python reference must never use a freed ID.
- Device builds use `GlobalConfig::device()` for string tables. Rust allocates
  on the C heap, invisible to MicroPython's garbage collector. The adapter
  tracks `nodetree_heap_used()` and calls `gc_collect()` as usage grows.
  Avoid collecting while the GC is locked. It calls back into the adapter
  to look up `__del__` during a sweep.

## C ABI

- Change `include/nodetree_ffi.h` together with `src/ffi.rs` and exported
  `#[no_mangle]` functions. Check both adapters.
- `nodetree_root_module()` returns a `NodetreeModuleDef`. Each type's
  `TYPE_DEF` supplies construction, cleanup, string conversion, container
  operations, methods and properties. Keep XML decisions in Rust.
- `NodetreeVal` represents none, bool, int, str, bytes, a node handle, a
  stream marker, a host object or an omitted argument. Free owned UTF-8
  results (`NodetreeStr { ptr, len, cap }`) with `nodetree_str_free`.
- `NodetreeResult` carries a value or a `NodetreeErr` with a static message.
  The adapters raise `TypeError`, `ValueError`, `KeyError`, `IndexError`,
  `AttributeError` or `MemoryError`.

## Build and test

```sh
cargo build --release                 # target/release/libnodetree.a
python3 setup.py build_ext --inplace  # also runs Cargo and links the extension
python3 -m pytest tests               # integration tests and Python doctests
```

`setup.py` relinks when the static library is newer than the extension.
`CARGO_TARGET` selects a cross-compilation target. `Cargo.toml` declares a Git
dependency on `exi`. Check Cargo configuration and `Cargo.lock` before updating
it. A local patch can select `../exi` instead. Use `cargo update -p exi` for
an intentional update to a Git dependency.

See [MicroPython build notes](micropython/README.md) for staging, linking and
flashing. Build the CPython extension first so the runner can collect doctests.
Choose the command for the target being tested.

```sh
python3 tests/run_micropython.py --unix target/micropython-src/ports/unix/build-standard/micropython
python3 tests/run_micropython.py --port /dev/ttyACM0
```

### Known MicroPython differences

- The adapter reads file objects synchronously. The two asyncio doctests and
  `test_document_asyncio_stream` also construct `asyncio.StreamReader()`
  without the argument MicroPython requires.
- `test_single_module` assumes types expose `__module__`. MicroPython resolves
  the four types on demand and omits that attribute.

## Unfinished work

### Questions for the 0.9 review

The [README](README.md#proposed-09-api) gives concrete proposals for each
of these. Today's doctests and integration tests describe the existing API.

- Should `Name` be the public value type for every element and attribute name?
  The draft accepts strings on input and compares names by value. Today
  `Element.name` returns a string and Python lacks namespace access.
- Can we drop `doc['id']` in favor of `doc.root['id']`? The shortcut is in
  today's doctests and integration tests.
- Should insertion require a detached branch? Check references held across
  `pop()`, replacement, deletion and cross-document moves. Review how
  adjacent text and CDATA should behave after edits.
- Can `Document().feed(chunk)` replace the reader argument on both Pythons?
  Today only the CPython stream constructor selects incremental parsing.
  Test partial stanzas, split characters, EOF and memory over a long stream.
- Which EXI fidelity options should the Python API select by default?
  Reading and writing EXI from Python and embedding `.exig` tables at build
  time remain unimplemented.
- Where should the query engines live? Review the callable interface, result
  types, language versions and footprint before choosing crate boundaries.

### Other work

- Emscripten builds (`wasm32-unknown-emscripten`) for both Pythons and CI
  are planned.
- Ask Arc before starting schema-bound Python classes or Lua bindings.

## Outside this repository

The sibling [exi project](https://github.com/arcriley/exi) maintains its own
`AGENTS.md`, interoperability policy, fixtures and benchmarks. It handles
XML, XSD, EXI and experimental EXI grammars (`.exig`). Grammars can come from
schemas or be inferred from example documents.

Arc calls EXI 1.0 Second Edition EXI 1.1. The [EXI 1.2 proposal](https://github.com/arcriley/exi/blob/main/EXIG.md)
aims to keep the 1.x wire format and use the SHA-256 digest of a compiled
grammar in the header field called `schemaId`, renamed `grammar` in the
proposal. Keep experimental terminology distinct from published standards.

Keep Arc's private design drafts outside the repository. Record anything
the implementation depends on here or in the relevant public documentation.
