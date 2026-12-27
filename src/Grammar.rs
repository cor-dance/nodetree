use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use exi::dom::{Document, DocumentBuilder};
use exi::grammar::{GrammarSet, Grammars};
use exi::json::JsonWriter;
use exi::{
    Coding, ErrorKind, Event, EventSink, Header, Options, OwnedName, Preserve, Reader,
    ReaderConfig, SchemaId, Step, Value, Writer, WriterConfig,
};

use crate::ffi::{
    arity, callbacks, type_err, value_err, NodetreeKwName, NodetreeMethodDef, NodetreePropDef,
    NodetreeTypeDef, NodetreeVal, NodetreeValTag, Ret,
};
use crate::node::{hash_cb, node_arg, node_val, parse_name, same_cb, strings, with_document, Tree};

static GRAMMAR_TYPE_DOC: &[u8] = b"\
Grammar(schema=None, coding='bit-packed', strict=False, preserve=None, bare=False,\n\
        fragment=False, self_contained=())\n\
\n\
How documents are written as EXI, the binary form of XML. A Grammar is to\n\
EXI what a Schema is to XML.\n\
\n\
    >>> from nodetree import Document, Grammar, Schema\n\
    >>> doc = Document('<reading unit=\"C\">21</reading>')\n\
    >>> Grammar().decode(Grammar().encode(doc))\n\
    <reading unit=\"C\">21</reading>\n\
\n\
With a Schema both sides know the names and types, so the stream leaves\n\
them out:\n\
\n\
    >>> schema = Schema()\n\
    >>> schema.learn(doc)\n\
    >>> tiny = Grammar(schema, strict=True, bare=True)\n\
    >>> len(str(doc)), len(bytes(doc)), len(tiny.encode(doc))\n\
    (30, 23, 5)\n\
    >>> tiny.decode(tiny.encode(doc))\n\
    <reading unit=\"C\">21</reading>\n\
\n\
bytes(grammar) is the compiled grammar as an .exig file, and Grammar()\n\
reads it, so a device needs no XSD:\n\
\n\
    >>> Grammar(bytes(tiny)).digest == tiny.digest\n\
    True\n\
\n\
coding     'bit-packed', 'byte-aligned', 'pre-compression' or 'compression'\n\
strict     only what the schema declares, so no comments and no\n\
           indentation; smallest\n\
preserve   any of 'comments', 'pis', 'prefixes', 'dtd' and 'lexical' (the\n\
           spelling of typed values). By default all but 'lexical', and\n\
           nothing when strict.\n\
bare       leave the options out of the stream. The reader then needs a\n\
           Grammar made the same way, and a wrong one goes unnoticed.\n\
\n\
A fragment can hold any number of elements. Decoding returns a tuple of\n\
detached nodes in order:\n\
\n\
    >>> parts = Grammar(fragment=True)\n\
    >>> parts.decode(parts.encode((doc.root, doc.root)))\n\
    (<reading unit=\"C\">21</reading>, <reading unit=\"C\">21</reading>)\n\
    >>> parts.decode(parts.encode(()))\n\
    ()\n\
\n\
self_contained names the elements to encode with fresh tables. Use expanded\n\
names, bit-packed or byte-aligned coding and a non-strict grammar.\n\
\n\
    >>> g = Grammar(schema, self_contained=('reading',))\n\
    >>> g.decode(g.encode(doc))\n\
    <reading unit=\"C\">21</reading>\n\
\n\
'json' uses the W3C EXI for JSON grammar (schemaId='exi4json', strict by\n\
default). encode() also accepts JSON text directly, from_json() parses\n\
JSON into a Document, and to_json() writes a Document, Element, or EXI\n\
bytes as JSON text:\n\
\n\
    >>> j = Grammar('json')\n\
    >>> j.decode(j.encode('{\"a\":1}'))\n\
    <map xmlns=\"http://www.w3.org/2015/EXI/json\"><a><number>1.0E0</number></a></map>\n\
    >>> j.to_json(j.from_json('{\"a\":[1,true,null]}'))\n\
    '{\"a\":[1,true,null]}'\n\0";

static ENCODE_DOC: &[u8] = b"\
Grammar.encode(doc)\n\
\n\
Return a Document, or an Element as a document of its own, as EXI bytes.\n\
With fragment=True, a tuple or list of nodes is also accepted. With\n\
Grammar('json'), a JSON str is also accepted.\n\
\n\
    >>> from nodetree import Document, Grammar\n\
    >>> doc = Document('<log>' + '<e level=\"info\">started</e>' * 100 + '</log>')\n\
    >>> packed = Grammar(coding='compression').encode(doc)\n\
    >>> len(packed) < len(bytes(doc)) < len(str(doc))\n\
    True\n\0";

static DECODE_DOC: &[u8] = b"\
Grammar.decode(data)\n\
\n\
Read EXI bytes into a new Document, or a tuple of detached nodes for a\n\
fragment. The options written in the stream are\n\
used, whatever coding this Grammar writes.\n\
\n\
    >>> from nodetree import Document, Grammar\n\
    >>> wire = Grammar(coding='pre-compression').encode(Document('<a>x</a>'))\n\
    >>> Grammar().decode(wire)\n\
    <a>x</a>\n\
\n\
A stream written with another schema's grammar raises ValueError.\n\0";

static FROM_JSON_DOC: &[u8] = b"\
Grammar.from_json(text)\n\
\n\
Parse JSON text into a Document using the W3C EXI for JSON mapping.\n\
Requires Grammar('json').\n\
\n\
    >>> from nodetree import Grammar\n\
    >>> g = Grammar('json')\n\
    >>> g.from_json('{\"k\":\"v\"}')\n\
    <map xmlns=\"http://www.w3.org/2015/EXI/json\"><k><string>v</string></k></map>\n\0";

static TO_JSON_DOC: &[u8] = b"\
Grammar.to_json(value)\n\
\n\
Write an EXI4JSON Document, Element, or EXI bytes as JSON text.\n\
Requires Grammar('json').\n\
\n\
    >>> from nodetree import Grammar\n\
    >>> g = Grammar('json')\n\
    >>> g.to_json(g.encode('{\"a\":[true,null]}'))\n\
    '{\"a\":[true,null]}'\n\0";

static BYTES_DOC: &[u8] = b"\
bytes(grammar)\n\
\n\
The compiled grammar as an .exig file. A schema-less Grammar has none.\n\
\n\
    >>> from nodetree import Grammar\n\
    >>> bytes(Grammar())\n\
    Traceback (most recent call last):\n\
        ...\n\
    ValueError: a schema-less grammar has no .exig form\n\0";

static CODING_DOC: &[u8] = b"\
Grammar.coding\n\
\n\
How encode() lays out the stream.\n\
\n\
    >>> import nodetree\n\
    >>> nodetree.Grammar().coding\n\
    'bit-packed'\n\0";

static DIGEST_DOC: &[u8] = b"\
Grammar.digest\n\
\n\
The SHA-256 of the .exig, which streams carry to name their grammar.\n\
None for a schema-less Grammar.\n\
\n\
    >>> import nodetree\n\
    >>> nodetree.Grammar().digest is None\n\
    True\n\0";

/// `alignment` and `compression` of EXI 1.0 §5.4, as one choice.
const CODINGS: [(&str, Coding); 4] = [
    ("bit-packed", Coding::BitPacked),
    ("byte-aligned", Coding::ByteAligned),
    ("pre-compression", Coding::PreCompression),
    ("compression", Coding::Compression),
];

const FIDELITY: [(&str, Preserve); 5] = [
    ("comments", Preserve::COMMENTS),
    ("pis", Preserve::PIS),
    ("prefixes", Preserve::PREFIXES),
    ("dtd", Preserve::DTD),
    ("lexical", Preserve::LEXICAL_VALUES),
];

/// Writes a tree with a schema's grammars, neighboring text nodes as one
/// value. `append()` makes them freely, but a typed value cannot be written
/// in two parts.
pub(crate) struct Tidy<'w, 'g> {
    writer: &'w mut Writer<'g, Vec<u8>>,
    text: Option<String>,
    self_contained: &'w [OwnedName],
    /// Leave all white space out, wherever it is.
    pub no_space: bool,
}

/// White space as XML 1.0 §2.3 has it.
fn is_space(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
}

impl<'w, 'g> Tidy<'w, 'g> {
    pub fn new(writer: &'w mut Writer<'g, Vec<u8>>) -> Self {
        Self {
            writer,
            text: None,
            self_contained: &[],
            no_space: false,
        }
    }
}

impl EventSink for Tidy<'_, '_> {
    fn event(&mut self, ev: &Event<'_>) -> exi::Result<()> {
        if let Event::Characters(Value::Str(text)) = ev {
            self.text.get_or_insert_with(String::new).push_str(text);
            return Ok(());
        }
        if let Some(text) = self.text.take() {
            let space = is_space(&text);
            if !(space && self.no_space) {
                self.writer.event(&Event::Characters(Value::Str(&text)))?;
            }
        }
        self.writer.event(ev)?;
        // The SC event goes immediately after SE, before even the namespaces.
        if let Event::StartElement(name) = ev {
            if self.self_contained.iter().any(|n| n.as_name() == *name) {
                self.writer.event(&Event::SelfContained)?;
            }
        }
        Ok(())
    }
}

/// What a `Grammar` object points to.
pub struct Grammar {
    /// Points into `set`, so it is declared, and dropped, first.
    grammars: Box<Grammars<'static>>,
    set: Rc<GrammarSet>,
    options: Options,
    header: Header,
    digest: Option<String>,
    json: bool,
    self_contained: Vec<OwnedName>,
}

impl Grammar {
    fn new(set: Rc<GrammarSet>, options: Options, bare: bool, json: bool) -> Ret<Self> {
        // SAFETY: `set` is kept in the same `Grammar`, behind an `Rc` that
        // does not move, and outlives `grammars`.
        let fixed: &'static GrammarSet = unsafe { &*Rc::as_ptr(&set) };
        let grammars = Box::new(fixed.attach(strings()?)?);
        let digest = match set.is_schema_informed() {
            true => Some(set.digest()?),
            false => None,
        };
        let id = if json {
            SchemaId::Id(exi::json::SCHEMA_ID.into())
        } else {
            match &digest {
                Some(d) => SchemaId::Id(d.as_str().into()),
                None => SchemaId::Absent,
            }
        };
        Ok(Self {
            grammars,
            set,
            options: options.to_builder().schema_id(id).build()?,
            header: match bare {
                true => Header::Bare { cookie: false },
                false => Header::WithOptions { cookie: false },
            },
            digest,
            json,
            self_contained: Vec::new(),
        })
    }

    /// The grammar of `bytes(doc)`: no schema, and everything a tree holds.
    fn plain() -> Ret<Self> {
        let options = Options::builder()
            .preserve(Preserve::all() & !Preserve::LEXICAL_VALUES)
            .build()?;
        Self::new(Rc::new(GrammarSet::schemaless()), options, false, false)
    }

    /// `self.grammars` as the readers and writers want it.
    ///
    /// # Safety
    ///
    /// The result must not outlive `self`.
    unsafe fn attached(&self) -> &'static Grammars<'static> {
        &*(&*self.grammars as *const Grammars<'static>)
    }

    fn write(&self, send: impl FnOnce(&mut Tidy<'_, '_>) -> Ret<()>) -> Ret<Vec<u8>> {
        // SAFETY: the writer is dropped here.
        let g = unsafe { self.attached() };
        let config = WriterConfig::new(self.options.clone(), g).header(self.header);
        let mut w = Writer::new(Vec::new(), config)?;
        let mut sink = Tidy::new(&mut w);
        sink.self_contained = &self.self_contained;
        send(&mut sink)?;
        Ok(w.into_sink())
    }

    fn encode(&self, doc: &Document<'static>) -> Ret<Vec<u8>> {
        self.write(|sink| {
            if self.digest.is_none() && self.self_contained.is_empty() {
                doc.write(sink.writer)?;
            } else {
                doc.write(sink)?;
            }
            Ok(())
        })
    }

    fn decode_into(&self, mut data: &[u8], sink: &mut impl EventSink) -> Ret<bool> {
        // SAFETY: the reader is dropped here.
        let g = unsafe { self.attached() };
        let mut config = ReaderConfig::new(g);
        if let Header::Bare { .. } = self.header {
            config = config.options(self.options.clone());
        }
        let mut r: Reader<'static> = Reader::new(config)?;
        let mut fragment = None;
        loop {
            let n = r.feed(data);
            data = &data[n..];
            if data.is_empty() {
                r.end_input();
            }
            loop {
                let step = r.next();
                let end = matches!(step, Ok(Step::End));
                let more = matches!(step, Ok(Step::NeedInput));
                // The header is read before the first event. Check it before
                // reporting an error a wrong grammar would cause.
                let failed = match step {
                    Ok(Step::Event(ev, _)) => sink.event(&ev).err(),
                    Ok(_) => None,
                    Err(e) => Some(e),
                };
                if fragment.is_none() {
                    if let Some(options) = r.options() {
                        self.check_id(options.schema_id())?;
                        fragment = Some(options.fragment());
                    }
                }
                if let Some(e) = failed {
                    if self.digest.is_none() && e.kind() == ErrorKind::Schema {
                        return Err(value_err("the EXI needs a Grammar with its schema"));
                    }
                    return Err(e.into());
                }
                if end {
                    return Ok(fragment.unwrap_or(false));
                }
                if more {
                    break;
                }
            }
        }
    }

    fn decode(&self, mut data: &[u8]) -> Ret<(Document<'static>, bool)> {
        // SAFETY: the reader is dropped here.
        let g = unsafe { self.attached() };
        let mut config = ReaderConfig::new(g);
        if let Header::Bare { .. } = self.header {
            config = config.options(self.options.clone());
        }
        let mut r: Reader<'static> = Reader::new(config)?;
        let mut builder = DocumentBuilder::new(strings()?);
        let mut fragment = None;
        loop {
            let n = r.feed(data);
            data = &data[n..];
            if data.is_empty() {
                r.end_input();
            }
            loop {
                let step = r.next();
                let end = matches!(step, Ok(Step::End));
                let more = matches!(step, Ok(Step::NeedInput));
                // The header is read before the first event. Check it before
                // reporting an error a wrong grammar would cause.
                let failed = match step {
                    Ok(Step::Event(ev, meta)) => builder.event_at(&ev, Some(&meta)).err(),
                    Ok(_) => None,
                    Err(e) => Some(e),
                };
                if fragment.is_none() {
                    if let Some(options) = r.options() {
                        self.check_id(options.schema_id())?;
                        fragment = Some(options.fragment());
                    }
                }
                if let Some(e) = failed {
                    if self.digest.is_none() && e.kind() == ErrorKind::Schema {
                        return Err(value_err("the EXI needs a Grammar with its schema"));
                    }
                    return Err(e.into());
                }
                if end {
                    return Ok((builder.finish()?, fragment.unwrap_or(false)));
                }
                if more {
                    break;
                }
            }
        }
    }

    fn check_id(&self, id: &SchemaId) -> Ret<()> {
        let SchemaId::Id(id) = id else {
            return Ok(());
        };
        if self.json && &**id == exi::json::SCHEMA_ID {
            return Ok(());
        }
        match &self.digest {
            Some(d) if **d == **id => Ok(()),
            Some(_) => Err(value_err(format!(
                "the EXI was written with another grammar, {id}"
            ))),
            None => Err(value_err("the EXI needs a Grammar with its schema")),
        }
    }
}

pub(crate) fn encode_plain(doc: &Document<'static>) -> Ret<Vec<u8>> {
    Grammar::plain()?.encode(doc)
}

pub(crate) fn decode_plain(data: &[u8]) -> Ret<Document<'static>> {
    let (doc, fragment) = Grammar::plain()?.decode(data)?;
    if fragment {
        return Err(value_err("use Grammar.decode() for an EXI fragment"));
    }
    Ok(doc)
}

/// Finds a name in one of the tables above.
fn choice<T: Copy>(table: &[(&str, T)], what: &str, name: &str) -> Ret<T> {
    table
        .iter()
        .find(|(n, _)| *n == name)
        .map(|&(_, v)| v)
        .ok_or_else(|| {
            let names: Vec<&str> = table.iter().map(|(n, _)| *n).collect();
            value_err(format!(
                "unknown {what} '{name}': expected one of {}",
                names.join(", ")
            ))
        })
}

/// A truth value, with a default.
pub(crate) fn flag(val: Option<&NodetreeVal>, what: &'static str) -> Ret<bool> {
    match val.filter(|v| !v.is_none()) {
        None => Ok(false),
        Some(v) if v.tag == NodetreeValTag::Bool => Ok(v.int_val != 0),
        Some(_) => Err(type_err(what)),
    }
}

unsafe fn new(args: &[NodetreeVal]) -> Ret {
    let arg = |i: usize| args.get(i).filter(|a: &&NodetreeVal| !a.is_none());
    let mut json = false;
    let set = match arg(0) {
        None => Rc::new(GrammarSet::schemaless()),
        Some(a) if a.tag == NodetreeValTag::Str && a.as_utf8() == Some("json") => {
            json = true;
            Rc::new(exi::json::grammars())
        }
        Some(a) if a.tag == NodetreeValTag::Bytes => {
            Rc::new(GrammarSet::from_exig(a.as_bytes().unwrap_or(&[]))?)
        }
        Some(a) => crate::Schema::grammar_set(a)?
            .ok_or_else(|| type_err("Grammar() expects a Schema, 'json', or .exig bytes"))?,
    };
    let coding = match arg(1) {
        None => Coding::BitPacked,
        Some(a) => {
            let name = a
                .as_utf8()
                .ok_or_else(|| type_err("coding must be a str"))?;
            choice(&CODINGS, "coding", name)?
        }
    };
    #[cfg(not(feature = "std"))]
    if let Coding::PreCompression | Coding::Compression = coding {
        return Err(value_err("this build of nodetree has no compression"));
    }
    let strict = match arg(2) {
        None => json,
        Some(_) => flag(arg(2), "strict must be True or False")?,
    };
    if strict && !set.is_schema_informed() {
        return Err(value_err("strict needs a schema"));
    }
    let preserve = match arg(3) {
        None if strict => Preserve::empty(),
        None => Preserve::all() & !Preserve::LEXICAL_VALUES,
        Some(a) => {
            let names = a
                .as_items()
                .ok_or_else(|| type_err("preserve must be a tuple of str"))?;
            let mut keep = Preserve::empty();
            for n in names {
                let n = n
                    .as_utf8()
                    .ok_or_else(|| type_err("preserve must be a tuple of str"))?;
                keep |= choice(&FIDELITY, "preserve", n)?;
            }
            keep
        }
    };
    let bare = flag(arg(4), "bare must be True or False")?;
    let fragment = flag(arg(5), "fragment must be True or False")?;
    let mut self_contained = Vec::new();
    if let Some(names) = arg(6) {
        let names = names
            .as_items()
            .ok_or_else(|| type_err("self_contained must be a tuple of names"))?;
        for name in names {
            let name = name
                .as_utf8()
                .ok_or_else(|| type_err("expected an element name"))?;
            self_contained.push(parse_name(name)?.to_owned());
        }
    }
    let options = Options::builder()
        .fragment(fragment)
        .self_contained(!self_contained.is_empty())
        .coding(coding)
        .strict(strict)
        .preserve(preserve)
        .build()?;
    let mut g = Box::new(Grammar::new(set, options, bare, json)?);
    g.self_contained = self_contained;
    Ok(NodetreeVal::obj(Box::into_raw(g).cast(), &TYPE_DEF))
}

fn repr(g: &Grammar) -> Ret {
    let coding = coding_name(g);
    let schema = if g.json {
        "json"
    } else {
        match &g.digest {
            Some(d) => d.get(..12).unwrap_or(d),
            None => "schema-less",
        }
    };
    let strict = if g.options.strict() { " strict" } else { "" };
    Ok(NodetreeVal::string(format!(
        "<Grammar {schema} {coding}{strict}>"
    )))
}

fn coding_name(g: &Grammar) -> &'static str {
    let coding = g.options.coding();
    CODINGS
        .iter()
        .find(|(_, c)| *c == coding)
        .map_or("", |(n, _)| n)
}

unsafe fn encode(g: &Grammar, args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "encode() takes 1 argument")?;
    if g.json && args[0].tag == NodetreeValTag::Str {
        let text = args[0]
            .as_utf8()
            .ok_or_else(|| value_err("JSON must be UTF-8"))?;
        return g
            .write(|sink| Ok(exi::json::encode_json(text, sink)?))
            .map(NodetreeVal::bytes);
    }
    if g.options.fragment() && matches!(args[0].tag, NodetreeValTag::Tuple | NodetreeValTag::List) {
        let parts = args[0].as_items().unwrap_or_default();
        return g
            .write(|sink| {
                sink.event(&Event::StartDocument)?;
                for part in parts {
                    let node = node_arg(part).ok_or_else(|| {
                        type_err("expected an element, comment or processing instruction")
                    })?;
                    node.tree().borrow().doc().write_subtree(node.id(), sink)?;
                }
                sink.event(&Event::EndDocument)?;
                Ok(())
            })
            .map(NodetreeVal::bytes);
    }
    with_document(&args[0], |doc| g.encode(doc)).map(NodetreeVal::bytes)
}

unsafe fn decode(g: &Grammar, args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "decode() takes 1 argument")?;
    if args[0].tag != NodetreeValTag::Bytes {
        return Err(type_err("decode() expects bytes"));
    }
    let data = args[0].as_bytes().unwrap_or(&[]);
    let (mut doc, fragment) = g.decode(data)?;
    if !fragment {
        return Ok(crate::Document::wrap(doc));
    }
    let ids: Vec<_> = doc.children(doc.document_node()).collect();
    for &id in &ids {
        doc.unlink(id);
    }
    let tree = Tree::from_doc(doc);
    Ok(NodetreeVal::tuple(
        ids.into_iter().map(|id| node_val(&tree, id)).collect(),
    ))
}

unsafe fn from_json(g: &Grammar, args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "from_json() takes 1 argument")?;
    if !g.json {
        return Err(value_err("from_json() needs Grammar('json')"));
    }
    if args[0].tag != NodetreeValTag::Str {
        return Err(type_err("from_json() expects a str"));
    }
    let text = args[0]
        .as_utf8()
        .ok_or_else(|| value_err("JSON must be UTF-8"))?;
    let mut builder = DocumentBuilder::new(strings()?);
    exi::json::encode_json(text, &mut builder)?;
    Ok(crate::Document::wrap(builder.finish()?))
}

unsafe fn to_json(g: &Grammar, args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "to_json() takes 1 argument")?;
    if !g.json {
        return Err(value_err("to_json() needs Grammar('json')"));
    }
    struct SkipNs<'a>(&'a mut JsonWriter<Vec<u8>>);
    impl EventSink for SkipNs<'_> {
        fn event(&mut self, ev: &Event<'_>) -> exi::Result<()> {
            if matches!(ev, Event::Namespace(_)) {
                return Ok(());
            }
            self.0.event(ev)
        }
    }
    let mut writer = JsonWriter::new(Vec::new());
    if args[0].tag == NodetreeValTag::Bytes {
        let data = args[0].as_bytes().unwrap_or(&[]);
        g.decode_into(data, &mut writer)?;
    } else {
        let mut sink = SkipNs(&mut writer);
        with_document(&args[0], |doc| {
            doc.write(&mut sink)?;
            Ok(())
        })?;
    }
    String::from_utf8(writer.into_sink())
        .map(NodetreeVal::string)
        .map_err(|_| value_err("invalid UTF-8 in JSON output"))
}

fn to_bytes(g: &Grammar, args: &[NodetreeVal]) -> Ret {
    arity(args, 0, 0, "__bytes__() takes no arguments")?;
    if !g.set.is_schema_informed() {
        return Err(value_err("a schema-less grammar has no .exig form"));
    }
    Ok(NodetreeVal::bytes(g.set.to_exig()?))
}

fn coding(g: &Grammar) -> Ret {
    Ok(NodetreeVal::static_str(coding_name(g)))
}

fn digest(g: &Grammar) -> Ret {
    Ok(match &g.digest {
        Some(d) => NodetreeVal::string(d.clone()),
        None => NodetreeVal::none(),
    })
}

unsafe fn free(g: *mut Grammar) {
    drop(Box::from_raw(g));
}

callbacks! { Grammar;
    new new_cb = new;
    free free_cb = free;
    get repr_cb = repr;
    method bytes_cb = to_bytes;
    method decode_cb = decode;
    method encode_cb = encode;
    method from_json_cb = from_json;
    method to_json_cb = to_json;
    get coding_cb = coding;
    get digest_cb = digest;
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"__bytes__\0", BYTES_DOC, bytes_cb),
    NodetreeMethodDef::new(b"decode\0", DECODE_DOC, decode_cb),
    NodetreeMethodDef::new(b"encode\0", ENCODE_DOC, encode_cb),
    NodetreeMethodDef::new(b"from_json\0", FROM_JSON_DOC, from_json_cb),
    NodetreeMethodDef::new(b"to_json\0", TO_JSON_DOC, to_json_cb),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef::new(b"coding\0", CODING_DOC, coding_cb, None),
    NodetreePropDef::new(b"digest\0", DIGEST_DOC, digest_cb, None),
    NodetreePropDef::SENTINEL,
];

static KEYWORDS: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"schema\0"),
    NodetreeKwName::from_bytes(b"coding\0"),
    NodetreeKwName::from_bytes(b"strict\0"),
    NodetreeKwName::from_bytes(b"preserve\0"),
    NodetreeKwName::from_bytes(b"bare\0"),
    NodetreeKwName::from_bytes(b"fragment\0"),
    NodetreeKwName::from_bytes(b"self_contained\0"),
    NodetreeKwName::NULL,
];

/// Type descriptor for `nodetree.Grammar`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    accepts_stream: true,
    new_fn: Some(new_cb),
    free_fn: Some(free_cb),
    str_fn: Some(repr_cb),
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    new_kw_names: KEYWORDS.as_ptr(),
    eq_fn: Some(same_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(b"Grammar\0", b"nodetree.Grammar\0", GRAMMAR_TYPE_DOC)
};
