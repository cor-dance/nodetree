use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use exi::dom::learn::{Fit, Learner};
use exi::dom::Document;
use exi::grammar::GrammarSet;
use exi::xsd::XsdCompiler;
use exi::{DeviationKind, Header, Options, Writer, WriterConfig};

use crate::ffi::{
    arity, callbacks, index_err, key_err, type_err, value_err, NodetreeKwName, NodetreeMethodDef,
    NodetreePropDef, NodetreeTypeDef, NodetreeVal, NodetreeValTag, Ret,
};
use crate::node::{copy, hash_cb, parse_name, same_cb, source, strings, with_document};
use crate::xsd::{At, SchemaDocs};
use crate::Grammar::{flag, Tidy};

static SCHEMA_TYPE_DOC: &[u8] = b"\
Schema(xsd=None, imports=None, exact=False)\n\
\n\
The structure of a kind of document. A Schema is read the way a Document\n\
is, but holds types where a Document holds values.\n\
\n\
Learn one from examples:\n\
\n\
    >>> from nodetree import Document, Schema\n\
    >>> schema = Schema()\n\
    >>> schema.learn(Document('<book id=\"1\"><title>Emma</title><tag>a</tag><tag>b</tag></book>'))\n\
    >>> schema.learn(Document('<book id=\"2\"><title>Dune</title></book>'))\n\
    >>> book = schema.root\n\
    >>> book['id'].type\n\
    range(0, 4294967296)\n\
    >>> [(d.name, d.type, d.required, d.repeats) for d in book]\n\
    [('title', <class 'str'>, True, False), ('tag', <class 'str'>, False, True)]\n\
\n\
Ask whether a document fits, and why it does not:\n\
\n\
    >>> Document('<book id=\"3\"><title>Ulysses</title></book>') in schema\n\
    True\n\
    >>> schema.errors(Document('<book id=\"x\"><title>Ulysses</title></book>'))\n\
    (\"<book>: bad value for attribute 'id'\",)\n\
\n\
Change it where the examples did not say enough:\n\
\n\
    >>> book['id'].required = True\n\
    >>> book['lang'] = ('en', 'fr')\n\
    >>> Document('<book id=\"3\" lang=\"de\"><title>Heidi</title></book>') in schema\n\
    False\n\
\n\
xsd is an XSD as str, bytes, a stream or a Document, and str(schema) is\n\
the XSD again. imports holds the schema documents it imports or includes,\n\
as {'types.xsd': source}: nothing is read from disk or the network.\n\
exact makes learn() also keep ranges of numbers and lists of values.\n\
\n\
Structure, types, enumerations and small ranges are checked. Patterns,\n\
lengths and keys are not.\n\0";

static LEARN_DOC: &[u8] = b"\
Schema.learn(example)\n\
\n\
Widen the schema to fit a Document or an Element. Only a Schema made\n\
without an XSD, and not yet changed by hand, can learn.\n\
\n\
    >>> from nodetree import Document, Schema\n\
    >>> dice = Schema(exact=True)\n\
    >>> for n in range(1, 7):\n\
    ...     dice.learn(Document(f'<roll>{n}</roll>'))\n\
    >>> dice.root.type\n\
    range(1, 7)\n\0";

static ERRORS_DOC: &[u8] = b"\
Schema.errors(doc)\n\
\n\
Return what does not fit, as a tuple of messages. It is empty when\n\
`doc in schema`.\n\
\n\
    >>> from nodetree import Document, Schema\n\
    >>> schema = Schema()\n\
    >>> schema.learn(Document('<a><b/></a>'))\n\
    >>> schema.errors(Document('<a><c/></a>'))\n\
    ('<a>: <c> does not belong here', '<a>: ends too early')\n\0";

static ROOT_DOC: &[u8] = b"\
Schema.root\n\
\n\
The Declaration of the element documents start with, or None when there\n\
is more than one candidate. schema[name] finds any other.\n\
\n\
    >>> from nodetree import Document, Schema\n\
    >>> schema = Schema()\n\
    >>> schema.learn(Document('<a><b/></a>'))\n\
    >>> schema.root.name, schema['b'].name\n\
    ('a', 'b')\n\0";

static DOCUMENTS_DOC: &[u8] = b"\
Schema.documents\n\
\n\
The schema documents, by the location they import each other from. The\n\
main one is 'schema.xsd'. They are copies.\n\
\n\
    >>> from nodetree import Document, Schema\n\
    >>> schema = Schema()\n\
    >>> schema.learn(Document('<a xmlns=\"urn:a\"><b xmlns=\"urn:b\"/></a>'))\n\
    >>> documents = schema.documents\n\
    >>> len(documents)\n\
    2\n\
    >>> main = documents.pop('schema.xsd')\n\
    >>> Schema(main, imports=documents).root.name\n\
    '{urn:a}a'\n\0";

/// The location of the main schema document, as `exi::dom::learn` names it.
const MAIN: &str = "schema.xsd";

type QName = (String, String);

pub struct SchemaState {
    docs: SchemaDocs,
    learner: Option<Learner>,
    /// Examples were learned since `docs` was written.
    stale: bool,
    /// The root the examples had, while they all had the same.
    root: Option<QName>,
    /// Changed by hand, so learning would undo it.
    edited: bool,
    /// Counts the times `docs` was replaced. A `Declaration` remembers the
    /// one it belongs to.
    epoch: u32,
    compiled: Option<Rc<GrammarSet>>,
}

/// What a `Schema` object points to.
pub type SchemaRef = Rc<RefCell<SchemaState>>;
type Handle = RefCell<SchemaState>;

impl SchemaState {
    /// Writes the schema again after learning.
    pub(crate) fn docs(&mut self) -> Ret<&SchemaDocs> {
        if self.stale {
            let learner = self.learner.as_ref();
            let mut docs = Vec::new();
            for s in learner.map(Learner::schemas).unwrap_or_default() {
                let doc = Document::parse_xml(strings()?, s.text.as_bytes())?;
                docs.push((s.location, doc));
            }
            self.docs = SchemaDocs { docs };
            self.epoch += 1;
            self.compiled = None;
            self.stale = false;
        }
        Ok(&self.docs)
    }

    pub(crate) fn epoch(&self) -> u32 {
        self.epoch
    }

    /// The schema documents, to change them.
    pub(crate) fn edit(&mut self) -> &mut SchemaDocs {
        self.edited = true;
        self.compiled = None;
        &mut self.docs
    }

    fn grammars(&mut self) -> Ret<Rc<GrammarSet>> {
        self.docs()?;
        if let Some(set) = &self.compiled {
            return Ok(Rc::clone(set));
        }
        if self.docs.docs.is_empty() {
            return Err(value_err(
                "the schema is empty: learn() from an example first",
            ));
        }
        let mut texts = Vec::new();
        for (location, doc) in &self.docs.docs {
            texts.push((location, doc.to_xml()?));
        }
        let mut compiler = XsdCompiler::new();
        for (location, text) in &texts {
            compiler = compiler.document(location, text.as_bytes());
        }
        let set = Rc::new(compiler.compile(&self.docs.docs[0].0)?);
        self.compiled = Some(Rc::clone(&set));
        Ok(set)
    }

    fn root(&mut self) -> Ret<Option<At>> {
        self.docs()?;
        if self.learner.is_none() {
            return Ok(self.docs.unreferenced());
        }
        Ok(self.root.as_ref().and_then(|r| self.docs.find(r)))
    }
}

/// Another reference to the schema behind a handle.
fn schema(s: &Handle) -> SchemaRef {
    let p: *const Handle = s;
    // SAFETY: a `Schema` handle is `Rc::into_raw`, and keeps its count.
    unsafe {
        Rc::increment_strong_count(p);
        Rc::from_raw(p)
    }
}

/// The compiled grammars of a `Schema` argument, or `None` for anything else.
pub(crate) unsafe fn grammar_set(val: &NodetreeVal) -> Ret<Option<Rc<GrammarSet>>> {
    match val.as_obj::<Handle>(&TYPE_DEF) {
        Some(s) => s.borrow_mut().grammars().map(Some),
        None => Ok(None),
    }
}

unsafe fn new(args: &[NodetreeVal]) -> Ret {
    let arg = |i: usize| args.get(i).filter(|a: &&NodetreeVal| !a.is_none());
    let exact = flag(arg(2), "exact must be True or False")?;
    let mut state = SchemaState {
        docs: SchemaDocs { docs: Vec::new() },
        learner: None,
        stale: false,
        root: None,
        edited: false,
        epoch: 0,
        compiled: None,
    };
    let Some(xsd) = arg(0) else {
        if arg(1).is_some() {
            return Err(type_err("imports needs an xsd"));
        }
        let fit = if exact { Fit::Exact } else { Fit::General };
        state.learner = Some(Learner::new().fit(fit));
        return Ok(handle(state));
    };
    if exact {
        return Err(type_err("exact is for learning, without an xsd"));
    }
    state.docs.docs.push((MAIN.into(), source(xsd)?));
    if let Some(arg) = arg(1) {
        let pairs = arg
            .as_pairs()
            .ok_or_else(|| type_err("imports must be a dict"))?;
        for (location, val) in pairs {
            if location == MAIN {
                return Err(value_err("'schema.xsd' names the main schema"));
            }
            state.docs.docs.push((location.into(), source(val)?));
        }
    }
    state.grammars()?;
    Ok(handle(state))
}

fn handle(state: SchemaState) -> NodetreeVal {
    let s = Rc::into_raw(Rc::new(RefCell::new(state)));
    NodetreeVal::obj(s as *mut core::ffi::c_void, &TYPE_DEF)
}

unsafe fn learn(s: &Handle, args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "learn() takes 1 argument")?;
    let mut s = s.borrow_mut();
    let s = &mut *s;
    if s.edited {
        return Err(value_err("learning would undo the changes made by hand"));
    }
    let learner = s
        .learner
        .as_mut()
        .ok_or_else(|| value_err("a Schema made from an XSD does not learn"))?;
    let root = with_document(&args[0], |doc| {
        let name = doc
            .root()
            .and_then(|r| doc.name(r))
            .ok_or_else(|| value_err("the example has no root element"))?;
        let name = (String::from(name.uri()), String::from(name.local_name()));
        learner.document(doc)?;
        Ok(name)
    })?;
    if s.epoch == 0 && !s.stale {
        s.root = Some(root);
    } else if s.root.as_ref() != Some(&root) {
        s.root = None;
    }
    s.stale = true;
    Ok(NodetreeVal::none())
}

/// `{uri}local` as a tag.
fn tag(clark: &str) -> String {
    format!("<{}>", clark.strip_prefix("{}").unwrap_or(clark))
}

/// Checks a document by writing it with the schema's grammars.
///
/// Those grammars hold what EXI needs to know about a schema, so facets that
/// do not change the encoding are not seen (EXI 1.0 §7.1, §8.5.4).
fn check(s: &mut SchemaState, doc: &Document<'static>) -> Ret<Vec<String>> {
    let Some(root) = doc.root().and_then(|r| doc.name(r)) else {
        return Ok(alloc::vec!["the document has no root element".into()]);
    };
    let set = s.grammars()?;
    // EXI writes any root (EXI 1.0 §8.5.1), but a schema only knows its own.
    let name = (String::from(root.uri()), String::from(root.local_name()));
    if s.docs.find(&name).is_none() {
        let name = tag(&crate::node::clark(root));
        return Ok(alloc::vec![format!("{name} is not declared")]);
    }
    let grammars = set.attach(strings()?)?;
    let write = |strict: bool| -> Ret<Vec<String>> {
        let options = Options::builder().strict(strict).build()?;
        let config = WriterConfig::new(options, &grammars)
            .header(Header::Bare { cookie: false })
            .count_deviations(!strict);
        let mut w = Writer::new(Vec::new(), config)?;
        let mut tidy = Tidy::new(&mut w);
        tidy.no_space = !strict;
        doc.write(&mut tidy)?;
        let mut out = Vec::new();
        for (kind, element, name, _) in w.deviations().into_iter().flat_map(|d| d.iter()) {
            let element = tag(element);
            let name = name.strip_prefix("{}").unwrap_or(name);
            out.push(match kind {
                DeviationKind::Element => format!("{element}: <{name}> does not belong here"),
                DeviationKind::Attribute => format!("{element}: no attribute '{name}'"),
                DeviationKind::UntypedValue => {
                    format!("{element}: bad value for attribute '{name}'")
                }
                DeviationKind::Text => format!("{element}: this text does not belong here"),
                DeviationKind::EarlyEnd => format!("{element}: ends too early"),
            });
        }
        Ok(out)
    };
    // Strict writing decides, but stops at the first problem. Writing again
    // without it names them all.
    let Err(crate::ffi::Fail(_, first)) = write(true) else {
        return Ok(Vec::new());
    };
    let found = write(false)?;
    Ok(match found.is_empty() {
        true => alloc::vec![first.into_owned()],
        false => found,
    })
}

unsafe fn errors(s: &Handle, args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "errors() takes 1 argument")?;
    let found = with_document(&args[0], |doc| check(&mut s.borrow_mut(), doc))?;
    Ok(NodetreeVal::tuple(
        found.into_iter().map(NodetreeVal::string).collect(),
    ))
}

unsafe fn contains(s: &Handle, key: &NodetreeVal) -> Ret {
    if key.as_utf8().is_some() {
        return Ok(NodetreeVal::bool(named(s, key)?.is_some()));
    }
    let found = with_document(key, |doc| check(&mut s.borrow_mut(), doc))?;
    Ok(NodetreeVal::bool(found.is_empty()))
}

unsafe fn named(s: &Handle, key: &NodetreeVal) -> Ret<Option<At>> {
    let name = parse_name(key.as_utf8().unwrap_or(""))?;
    let name = (name.uri().to_string(), name.local_name().to_string());
    Ok(s.borrow_mut().docs()?.find(&name))
}

unsafe fn getitem(s: &Handle, key: &NodetreeVal) -> Ret {
    let at = match key.tag {
        NodetreeValTag::Str | NodetreeValTag::Bytes => {
            named(s, key)?.ok_or_else(|| key_err(String::from(key.as_utf8().unwrap_or(""))))?
        }
        NodetreeValTag::Int => {
            let all = s.borrow_mut().docs()?.elements();
            crate::Declaration::index(&all, key.int_val)
                .ok_or_else(|| index_err("declaration index out of range"))?
        }
        _ => return Err(type_err("Schema indices must be int or str")),
    };
    Ok(crate::Declaration::element(&schema(s), at))
}

unsafe extern "C" fn len_cb(handle: *const core::ffi::c_void) -> isize {
    let mut s = (*handle.cast::<Handle>()).borrow_mut();
    s.docs().map_or(0, |d| d.elements().len() as isize)
}

fn root(s: &Handle) -> Ret {
    let at = s.borrow_mut().root()?;
    Ok(match at {
        Some(at) => crate::Declaration::element(&schema(s), at),
        None => NodetreeVal::none(),
    })
}

fn documents(s: &Handle) -> Ret {
    let mut s = s.borrow_mut();
    let mut out = Vec::new();
    for (location, doc) in &s.docs()?.docs {
        let doc = crate::Document::wrap(copy(doc)?);
        out.push((NodetreeVal::string(location.clone()), doc));
    }
    Ok(NodetreeVal::dict(out))
}

fn to_str(s: &Handle) -> Ret {
    let mut s = s.borrow_mut();
    Ok(NodetreeVal::string(match s.docs()?.docs.first() {
        Some((_, doc)) => doc.to_xml()?,
        None => String::new(),
    }))
}

fn repr(s: &Handle) -> Ret {
    let mut s = s.borrow_mut();
    let root = s.root()?.map(|r| s.docs.clark(r));
    let n = s.docs.elements().len();
    Ok(NodetreeVal::string(match root {
        Some(root) => format!("<Schema {root}, {n} elements>"),
        None => format!("<Schema {n} elements>"),
    }))
}

unsafe fn free(s: *mut Handle) {
    drop(Rc::from_raw(s));
}

callbacks! { Handle;
    new new_cb = new;
    free free_cb = free;
    get str_cb = to_str;
    get repr_cb = repr;
    item contains_cb = contains;
    item getitem_cb = getitem;
    method errors_cb = errors;
    method learn_cb = learn;
    get documents_cb = documents;
    get root_cb = root;
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"errors\0", ERRORS_DOC, errors_cb),
    NodetreeMethodDef::new(b"learn\0", LEARN_DOC, learn_cb),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef::new(b"documents\0", DOCUMENTS_DOC, documents_cb, None),
    NodetreePropDef::new(b"root\0", ROOT_DOC, root_cb, None),
    NodetreePropDef::SENTINEL,
];

static KEYWORDS: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"xsd\0"),
    NodetreeKwName::from_bytes(b"imports\0"),
    NodetreeKwName::from_bytes(b"exact\0"),
    NodetreeKwName::NULL,
];

/// Type descriptor for `nodetree.Schema`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    accepts_stream: true,
    new_fn: Some(new_cb),
    free_fn: Some(free_cb),
    str_fn: Some(str_cb),
    repr_fn: Some(repr_cb),
    len_fn: Some(len_cb),
    contains_fn: Some(contains_cb),
    getitem_fn: Some(getitem_cb),
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    new_kw_names: KEYWORDS.as_ptr(),
    eq_fn: Some(same_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(b"Schema\0", b"nodetree.Schema\0", SCHEMA_TYPE_DOC)
};
