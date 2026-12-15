# nodetree

nodetree provides a clean, Pythonic API for working with XML and EXI in Python.

A `Document` holds `Element`, `Comment` and `ProcessingInstruction` nodes. An
`Element` acts as a list of its children (text and nodes) and as a dict of its
attributes. Changes to these objects are changes to the document itself.

nodetree is one module. Parsing, serialization and grammars come from the
[`exi`](https://github.com/arcriley/exi) Rust crate, linked in as a `#![no_std]`
static library; nodetree does not use any Python binding of `exi`. The same
library is wrapped for **CPython** and **MicroPython**.

## Example

```python
>>> import nodetree
>>> d = nodetree.Document('<article><p>Pre <b>Bold</b> Post</p></article>')
>>> print(d)
<article><p>Pre <b>Bold</b> Post</p></article>
>>> d.root[0]
<p>Pre <b>Bold</b> Post</p>
>>> d.root[0].pop()
' Post'
>>> d.root[0][0] = 'Plain Text vs '
>>> print(d.root)
<article><p>Plain Text vs <b>Bold</b></p></article>
```

Elements and attributes:

```python
>>> e = nodetree.Element('item')
>>> e['id'] = '42'
>>> e.append('hello')
>>> e
<item id="42">hello</item>
```

Documents can also be read from a file object, or fed progressively from a
stream (for example XMPP) with `Document.feed()`.

## Contributing

We are building this ambitious project in person in Portland, Oregon at [Upstart](http://upstartcollective.com/) as a new worker cooperative. We love meeting curious engineers, builders, and creative technologists—new contributors join us in person to collaborate with the team before coming on board as members.

Because we are focused on close, in-person collaboration, we are not currently structured for remote work or external pull requests. If you are in the Portland area—or planning a visit—reach out by email to tour the office, meet the team, and get involved!

## License

Licensed under the GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`). See [LICENSE.md](LICENSE.md) for details.

Commercial licensing is actively in development for startups and teams building proprietary products and services where `AGPL-3.0-or-later` does not fit. Whether you are building embedded devices, high-throughput messaging, or creative web and data services, `nodetree` is designed to dramatically accelerate your development—start prototyping today, with commercial licensing options on the way for your production launch.
