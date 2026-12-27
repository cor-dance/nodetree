# nodetree

nodetree binds XML to Python objects. An element is a sequence of children
and a mapping of attributes.
Use an integer to reach a child and a name to reach an attribute. Text is a
child wherever it occurs, including after another element.

```pycon
>>> from nodetree import Document, Element
>>> doc = Document('<article><p>Use <b>two</b> hands.</p></article>')
>>> p = doc.root[0]
>>> p[0], p[1], p[-1]
('Use ', <b>two</b>, ' hands.')
>>> p[1][0] = 'both'
>>> p['lang'] = 'en'
>>> print(doc)
<article><p lang="en">Use <b>both</b> hands.</p></article>
```

The paragraph has three children. Changing the word inside `<b>` edits the
original document. The spaces belong to the strings on either side of it.

## What works today

One Python module holds the tree (`Document`, `Element`, `Comment`,
`ProcessingInstruction`) and the types used with it. XML, EXI, schemas and
grammars come from the [exi Rust crate](https://github.com/cor-dance/exi), XPath,
XQuery and XSLT from [exege](https://crates.io/crates/exege), which runs on the
same tree. CPython and MicroPython share the implementation.

```pycon
>>> doc = Document()
>>> doc.root = Element('item')
>>> doc.root['id'] = '42'
>>> doc.root.append('tea & biscuits')
>>> print(doc)
<item id="42">tea &amp; biscuits</item>
>>> doc.root.pop()
'tea & biscuits'
```

`Document(source)` accepts XML as a string, bytes or an open file, and
schema-less EXI as bytes.
On CPython, `Document(reader)` also recognizes an asyncio stream reader.
Your coroutine reads the chunks and calls `doc.feed(chunk)`, then `doc.feed()`
at end of input. MicroPython currently handles file reads synchronously.

| Python | Meaning |
| --- | --- |
| `elem['xmlns:s'] = Namespace(uri)` | Declare a namespace where XML does. |
| `ns['title']`, `elem.name in ns` | Make a name in it, or test for one. |
| `doc[XPath('//b')]`, `del doc[XPath('//b')]` | Select live nodes, or delete them. |
| `node[XQuery('...')]` | Mix live nodes, new branches and values in one tuple. |
| `query.serialize(node)` | Apply the XQuery output declarations and return a string. |
| `XSLT(sheet)(doc, title='x')` | Return a new document, or a string for text, JSON or adaptive output. |
| `doc in schema`, `schema.errors(doc)` | Validate, or say what is wrong. |
| `bytes(doc)`, `Grammar(schema).encode(doc)` | Write EXI. |

An XPath is a third kind of key, after the int and the str. What it finds
is part of the document:

```pycon
>>> from nodetree import Namespace, XPath
>>> svg = Namespace('http://www.w3.org/2000/svg')
>>> page = Document('<p>Hi<svg xmlns="http://www.w3.org/2000/svg"><title>A</title></svg></p>')
>>> title, = page[XPath('//s:title', s=svg)]
>>> title.name in svg
True
>>> title[0] = 'B'
>>> print(page)
<p>Hi<svg xmlns="http://www.w3.org/2000/svg"><title>B</title></svg></p>
```

XPath and XQuery both start at the document or element being indexed.
An XQuery can return a reference into the original tree alongside a new
branch. Only the new branch is free to move.

```pycon
>>> from nodetree import XQuery
>>> shelf = Document('<shelf><book>Emma</book></shelf>')
>>> book, label = shelf.root[XQuery('let $b := book return ($b, <label>{string($b)}</label>)')]
>>> book['read'] = 'yes'
>>> shelf.root.append(label)
>>> print(shelf)
<shelf><book read="yes">Emma</book><label>Emma</label></shelf>
```

Pass `imports={'urn:books': module_text}` to supply an XQuery library by
namespace URI. Pass `collections={'urn:library': (doc1, doc2)}` to make
those documents available to `collection('urn:library')`. Both keywords
also work on XPath. The empty key supplies the default collection.
Selected nodes stay live in their original documents. XPath deletion
requires all matches to belong to the indexed tree.

Use `query.serialize(node)` when the query controls the output format.
This also handles XQuery documents with several top-level elements or
top-level text, which cannot be represented by a single nodetree document.

A `Schema` reads like the documents it describes, with types where they have
values. It comes from an XSD or from examples:

```pycon
>>> from nodetree import Grammar, Schema
>>> reading = Document('<reading unit="C">21</reading>')
>>> schema = Schema()
>>> schema.learn(reading)
>>> schema.root['unit'].type
<class 'str'>
>>> schema.root['unit'].type = ('C', 'F')
>>> schema.errors(Document('<reading unit="K">294</reading>'))
("<reading>: bad value for attribute 'unit'",)
```

A `Grammar` says how documents become EXI: `coding` is `'bit-packed'`,
`'byte-aligned'`, `'pre-compression'` or `'compression'`, with or without a
schema. `bytes(grammar)` is an `.exig` file that `Grammar()` reads back.

```pycon
>>> tiny = Grammar(schema, strict=True, bare=True)
>>> len(str(reading)), len(bytes(reading)), len(tiny.encode(reading))
(30, 23, 3)
>>> tiny.decode(tiny.encode(reading))
<reading unit="C">21</reading>
```

Use an EXI fragment to send several branches together. Encoding leaves the
originals in place. Decoding returns a tuple of detached nodes, even for
one element. With options in the header, the decoder reads the fragment
flag from the stream. For bare streams, configure both ends alike.

```pycon
>>> parts = Grammar(fragment=True)
>>> wire = parts.encode((book, label))
>>> Grammar().decode(wire)
(<book read="yes">Emma</book>, <label>Emma</label>)
```

`Grammar(schema, self_contained=('{urn:log}entry',))` starts fresh EXI
tables for each matching element. Use bit-packed or byte-aligned coding
with strict mode off. Omit the schema for schema-less EXI.

**Upgrading from exi 0.2.** The 0.3 encoder changed the header encoding
of `schemaId` and the event codes for some repeated element declarations.
Read affected streams with the old decoder and re-encode them with the
new one. Keep the original schema and options for bare streams.

To try this checkout with CPython 3.11 or later, install Rust, a C compiler,
Python development headers and setuptools. Run the following from the repository
root. The test suite also needs pytest.

```sh
python3 setup.py build_ext --inplace
python3 -m pytest tests
```

See the [MicroPython build notes](micropython/README.md) for Unix and ESP32-C6.

## Proposed 0.9 API

**Draft for review.** The following examples describe the proposed interface.

[NodeTree 0.3 on PyPI](https://pypi.org/project/NodeTree/) showed how to
edit mixed content and read an XML stream one branch at a time. The goal
for 0.9 is to do both with the same small set of Python operations, whether
the input is XML text or Efficient XML Interchange (EXI).

### The tree

| Constructor | What it represents |
| --- | --- |
| `Document()` | An empty document. Set its root or feed it input. |
| `Document(source, *, format='xml', grammar=None)` | Parse text, bytes or an open file. EXI requires binary input. |
| `Element(name)` | A detached element. Assign to `.name` to rename it. |
| `Comment(content)` | A comment. Read or edit the text between the delimiters with `.content`. |
| `ProcessingInstruction(name, content=None)` | An instruction with a string target `.name` and optional string `.content`. Deleting the content sets it to `None`. |
| `Name(spelling)` | An immutable XML name, shared by elements and attribute keys. |

A document has at most one root element. Comments and processing instructions
can occur on either side. `doc[0]` is the first top-level child, which might
be a comment. `doc.root` finds the element or returns `None`. Replacing the
root keeps its position. Deleting it leaves the other children in place.
A completed parse requires one root.

| Operation | Meaning |
| --- | --- |
| `len(parent)`, `for child in parent` | Count or visit direct children in document order. |
| `parent[i]`, `parent[i] = child`, `del parent[i]` | Read, replace or remove one child. Negative indices count from the end. |
| `parent.append(child)`, `parent.pop(i=-1)` | Add a child at the end, or remove and return one. |
| `elem[key]`, `elem[key] = value`, `del elem[key]` | Read, set or remove a named attribute. Values are strings. |
| `key in elem`, `elem.items()` | Test for an attribute or iterate over its `(Name, str)` pairs. |
| `str(node)` | Serialize XML, escaping text and attribute values as needed. |

Here `parent` is a document or an element. Only an element accepts text.
`elem['title']` always names an attribute, even when there is a `<title>`
child. To check for a text child, use `any(child == 'tea' for child in elem)`.
The draft drops today's `doc['id']` shortcut. Use `doc.root['id']` so it is
clear which element owns the attribute.

Each node has one parent at most. Take a branch out with `pop()` before
putting it somewhere else. References to the branch and its descendants
follow the move.

```python
from nodetree import Document

doc = Document('<orders><new><order id="7"/></new><sent/></orders>')
new, sent = doc.root
order = new.pop(0)
sent.append(order)
order['status'] = 'shipped'
assert sent[0]['status'] == 'shipped'
assert len(new) == 0
```

The same rule applies across documents. Inserting an attached node, creating
a cycle or adding a second root raises `ValueError` before changing either
tree. A bad position raises `IndexError`, a missing attribute raises
`KeyError`, and an unsupported type raises `TypeError`.

Text is a Python `str`. Adjacent runs join. For example, removing `<b/>`
from `<p>a<b/>c</p>` leaves one child, `'ac'`. An empty run takes no position.
CDATA contributes its text, so writing XML may replace CDATA delimiters with
escapes.

### Names and namespaces

Write an expanded name as `{uri}element`. A `Name` is an immutable value
with two fields, the namespace URI and the local name, as defined by
[Namespaces in XML](https://www.w3.org/TR/xml-names/). Code can use either
field without splitting a string.

```python
from nodetree import Document, Element, Name

doc = Document('<entry xmlns="urn:feed" xmlns:m="urn:meta" id="7" m:id="A"/>')
entry = doc.root
assert entry.name == Name('{urn:feed}entry')
assert (entry.name.uri, entry.name.local) == ('urn:feed', 'entry')
assert str(entry.name) == '{urn:feed}entry'
assert entry['id'] == '7'
assert entry[Name('{urn:meta}id')] == 'A'
assert entry['{urn:meta}id'] == 'A'

title = Element('{urn:feed}title')
title.append('First post')
entry.append(title)
assert title.name.uri == entry.name.uri
```

- `Element.name` always returns a `Name`, even for `Element('title')`, whose
  name has `uri is None` and `local == 'title'`. A processing instruction's
  target stays a string.
- `Name` compares and hashes by `(uri, local)` across documents. Two prefixes
  bound to the same URI give equal names. A `Name` and a `str` are distinct
  dictionary keys. Use `str(name)` for the spelling and `Name(str(name))`
  to recover the value.
- Element construction, renaming and attribute access accept a `Name` or its
  spelling. A bare name always requests no namespace. Invalid local names,
  malformed braces and prefix spellings such as `m:id` raise `ValueError`.
  A prefix alone depends on where it occurs in the XML.
- When reading XML, the [default namespace](https://www.w3.org/TR/xml-names/#defaulting)
  applies to unprefixed elements. Unprefixed attributes stay in no namespace.
  Namespace declarations are separate from `items()`.
- Writing a detached branch declares the inherited namespaces it uses.
  Moving it beneath a conflicting prefix may change the prefix. A bare
  `Element('title')` under `entry` above needs `xmlns=""` to keep its name.

### A stream is a document being built

An XMPP stream can stay open for hours. The useful unit is a complete child
of its root. The draft lets the first `feed(chunk)` on an empty `Document()`
start parsing. This gives both interpreters the same API and removes the
need for the CPython reader argument.

```python
from nodetree import Document, Name

doc = Document()
doc.feed(b'<s:stream xmlns:s="http://etherx.jabber.org/streams" '
         b'xmlns="jabber:client">')
doc.feed(b'<message><body>Hel')
assert len(doc.root) == 0
doc.feed(b'lo</body></message><presence')
message = doc.root.pop(0)
assert message.name == Name('{jabber:client}message')
assert message[0][0] == 'Hello'
doc.feed(b'/></s:stream>')
assert doc.feed() is True
```

The root appears when its start tag closes. Each direct child element becomes
visible at its end tag or `/>`. A partial stanza stays private, so `pop(0)`
on an empty root raises the usual `IndexError`. A popped stanza can outlive
the stream. Once the caller releases it, the parser should be able to reclaim
its storage while the stream stays open.

```python
from nodetree import Document


async def receive(reader):
    doc = Document()
    while chunk := await reader.read(4096):
        doc.feed(chunk)
        while doc.root is not None and len(doc.root):
            yield doc.root.pop(0)
    doc.feed()
```

The caller owns the reader. The generator yields all direct children,
including whitespace, comments and processing instructions. A chunk may
split a tag or even a UTF-8 character. `feed(chunk)` returns `False` while
input is open. `feed()` signals EOF and returns `True` on success. Malformed
input, EOF inside an open element or more data after EOF raises `ValueError`.
Start a fresh document after a parse error.

### EXI and queries

Both are built: see [What works today](#what-works-today) and the docstrings.
Three things differ from earlier versions of this draft:

- `bytes(doc)` writes EXI and `Document(bytes)` recognizes it, in place of
  `doc.exi()` and `format='exi'`. No XML text starts with the byte that EXI
  starts with, so byte input keeps its meaning. A `Grammar` replaces `grammar=`.
- A query is a key, `doc[XPath('//b')]`, in place of a call, `xpath(doc)`. One
  form then selects, tests and deletes. Calling a query binds its variables.
- Prefixes are bound with `Namespace` keywords, in place of a dictionary.

## Contributing

We are building this ambitious project in person in Portland, Oregon at [Upstart](http://upstartcollective.com/) as a new worker cooperative. We love meeting curious engineers, builders, and creative technologists—new contributors join us in person to collaborate with the team before coming on board as members.

Because we are focused on close, in-person collaboration, we are not currently structured for remote work or external pull requests. If you are in the Portland area—or planning a visit—reach out by email to tour the office, meet the team, and get involved!

## License

Licensed under the GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`). See [LICENSE.md](LICENSE.md) for details.

Commercial licensing is actively in development for startups and teams building proprietary products and services where `AGPL-3.0-or-later` does not fit. Whether you are building embedded devices, high-throughput messaging, or creative web and data services, `nodetree` is designed to dramatically accelerate your development—start prototyping today, with commercial licensing options on the way for your production launch.
