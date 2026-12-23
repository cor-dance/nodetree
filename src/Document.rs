use alloc::rc::Rc;
use core::cell::RefCell;
use core::ffi::c_void;

use exi::dom::{Document, NodeId};
use exi::header::{sniff, Sniff};

use crate::ffi::{
    arity, callbacks, key_err, type_err, value_err, NodetreeMethodDef, NodetreePropDef,
    NodetreeTypeDef, NodetreeVal, NodetreeValTag, Ret,
};
use crate::node::{self, hash_cb, node_val, same_cb, strings, DocState, Node, Tree, TreeRef};
use crate::stream::StreamState;
use crate::Element::{attr_get, attr_has, attr_set};

static DOC_TYPE_DOC: &[u8] = b"\
Document([xml_or_stream])\n\
\n\
Documents are XML/EXI trees which contain one root Element node and may\n\
contain Comment and ProcessingInstruction nodes.\n\
\n\
str(doc) is the document as XML. bytes(doc) is the document as EXI, and\n\
Document() reads both: EXI starts with a byte no XML text can start with.\n\
\n\
    >>> import nodetree\n\
    >>> d = nodetree.Document('<reading unit=\"C\">21</reading>')\n\
    >>> nodetree.Document(bytes(d))\n\
    <reading unit=\"C\">21</reading>\n\
\n\
Parse an XML string:\n\
\n\
    >>> import nodetree\n\
    >>> d = nodetree.Document('<!-- Start --><root folder=\"foo\"></root><!-- End -->')\n\
    >>> len(d)\n\
    3\n\
    >>> d['folder']\n\
    'foo'\n\
    >>> d[1]\n\
    <root folder=\"foo\"/>\n\
\n\
Parse from a file-like object:\n\
\n\
    >>> import io, nodetree\n\
    >>> f = io.BytesIO(b'<config mode=\"fast\"><item>1</item></config>')\n\
    >>> d = nodetree.Document(f)\n\
    >>> d['mode']\n\
    'fast'\n\
    >>> d.root[0][0]\n\
    '1'\n\
\n\
Stream incrementally from an asyncio.StreamReader:\n\
\n\
    >>> import asyncio, nodetree\n\
    >>> async def demo():\n\
    ...     reader = asyncio.StreamReader()\n\
    ...     d = nodetree.Document(reader)\n\
    ...     assert len(d) == 0\n\
    ...     d.feed(b'<stream><msg id=\"1\">hi</msg>')\n\
    ...     return len(d), d.root[0]['id']\n\
    >>> asyncio.run(demo())\n\
    (1, '1')\n\0";

static DOC_APPEND_DOC: &[u8] = b"\
Document.append(node)\n\
\n\
Append an Element, Comment, or ProcessingInstruction to the document.\n\
\n\
    >>> import nodetree\n\
    >>> d = nodetree.Document()\n\
    >>> d.append(nodetree.Comment(' Before '))\n\
    >>> d.append(nodetree.Element('library'))\n\
    >>> d.append(nodetree.Comment(' After '))\n\
    >>> d\n\
    <!-- Before --><library/><!-- After -->\n\
    >>> d.append('text')\n\
    Traceback (most recent call last):\n\
        ...\n\
    TypeError: Text nodes can only be added to an Element node.\n\
    >>> d.append(nodetree.Element('extra'))\n\
    Traceback (most recent call last):\n\
        ...\n\
    ValueError: Document already contains a root Element\n\0";

static DOC_FEED_DOC: &[u8] = b"\
Document.feed([chunk])\n\
\n\
Feed a bytes/str chunk into a streaming Document, or None/empty for EOF.\n\
Returns True when the document stream is complete, False if more input is needed.\n\
\n\
    >>> import asyncio, nodetree\n\
    >>> async def feed_demo():\n\
    ...     d = nodetree.Document(asyncio.StreamReader())\n\
    ...     done1 = d.feed(b'<!-- head --><root>')\n\
    ...     n1 = len(d)\n\
    ...     done2 = d.feed(b'</root>')\n\
    ...     done3 = d.feed()\n\
    ...     return done1, n1, done2, done3, len(d)\n\
    >>> asyncio.run(feed_demo())\n\
    (False, 2, False, True, 2)\n\
    >>> d = nodetree.Document('<a/>')\n\
    >>> d.feed()\n\
    True\n\0";

static DOC_POP_DOC: &[u8] = b"\
Document.pop([index=-1])\n\
\n\
Remove and return a child node by index.\n\
\n\
    >>> import nodetree\n\
    >>> d = nodetree.Document('<!-- a --><root/><!-- b -->')\n\
    >>> d.pop(0)\n\
    <!-- a -->\n\
    >>> d.pop()\n\
    <!-- b -->\n\
    >>> len(d)\n\
    1\n\
    >>> nodetree.Document().pop()\n\
    Traceback (most recent call last):\n\
        ...\n\
    IndexError: pop from empty Document\n\0";

static DOC_ROOT_DOC: &[u8] = b"\
Document.root\n\
\n\
Get, replace, or delete the document's root Element.\n\
\n\
    >>> import nodetree\n\
    >>> d = nodetree.Document('<!-- start --><catalog/>')\n\
    >>> d.root\n\
    <catalog/>\n\
    >>> d.root = nodetree.Element('library')\n\
    >>> d\n\
    <!-- start --><library/>\n\
    >>> del d.root\n\
    >>> d.root is None\n\
    True\n\0";

static DOC_BYTES_DOC: &[u8] = b"\
bytes(doc)\n\
\n\
The document as schema-less EXI. A Grammar offers the other forms of EXI.\n\
\n\
    >>> import nodetree\n\
    >>> d = nodetree.Document('<a><!-- kept -->x</a>')\n\
    >>> bytes(d) == nodetree.Grammar().encode(d)\n\
    True\n\
    >>> nodetree.Document(bytes(d))\n\
    <a><!-- kept -->x</a>\n\0";

/// What a `Document` object points to.
type Handle = RefCell<Tree>;

fn handle(tree: TreeRef) -> NodetreeVal {
    NodetreeVal::obj(Rc::into_raw(tree) as *mut c_void, &TYPE_DEF)
}

/// Another reference to the tree behind a handle.
pub(crate) fn tree(doc: &Handle) -> TreeRef {
    let p: *const Handle = doc;
    // SAFETY: a `Document` handle is `Rc::into_raw`, and keeps its count.
    unsafe {
        Rc::increment_strong_count(p);
        Rc::from_raw(p)
    }
}

/// A new `Document` around `doc`.
pub(crate) fn wrap(doc: Document<'static>) -> NodetreeVal {
    handle(Tree::from_doc(doc))
}

fn top(doc: &Handle) -> NodeId {
    doc.borrow().doc().document_node()
}

fn root(doc: &Handle) -> Option<NodeId> {
    doc.borrow().doc().root()
}

unsafe fn new(args: &[NodetreeVal]) -> Ret {
    arity(args, 0, 1, "Document() takes at most 1 argument")?;
    let Some(arg) = args.first().filter(|a| !a.is_none()) else {
        return Ok(handle(Tree::empty()?));
    };
    if arg.tag == NodetreeValTag::Stream {
        let stream = StreamState::new(strings()?)?;
        return Ok(handle(Tree::from_state(DocState::Streaming(stream.into()))));
    }
    parse(arg).map(wrap)
}

/// Reads XML text, or XML or schema-less EXI in bytes.
///
/// No XML text starts with the octets EXI starts with (EXI 1.0 §5.1, §5.2),
/// so bytes need no flag to tell them apart.
pub(crate) unsafe fn parse(arg: &NodetreeVal) -> Ret<Document<'static>> {
    let bytes = arg
        .as_bytes()
        .ok_or_else(|| type_err("expected str, bytes, or a stream with read()"))?;
    if bytes.is_empty() {
        return Ok(Document::new(strings()?));
    }
    if arg.tag == NodetreeValTag::Bytes && matches!(sniff(bytes), Sniff::Exi { .. }) {
        return crate::Grammar::decode_plain(bytes);
    }
    Ok(Document::parse_xml(strings()?, bytes)?)
}

fn to_str(doc: &Handle) -> Ret {
    Ok(NodetreeVal::string(doc.borrow().doc().to_xml()?))
}

fn to_bytes(doc: &Handle, args: &[NodetreeVal]) -> Ret {
    arity(args, 0, 0, "__bytes__() takes no arguments")?;
    crate::Grammar::encode_plain(doc.borrow().doc()).map(NodetreeVal::bytes)
}

unsafe extern "C" fn len_cb(handle: *const c_void) -> isize {
    let t = (*handle.cast::<Handle>()).borrow();
    t.children(t.doc().document_node()).count() as isize
}

unsafe fn contains(doc: &Handle, k: &NodetreeVal) -> Ret {
    let tree = tree(doc);
    #[cfg(feature = "query")]
    if let Some(found) = crate::XPath::test(&tree, top(doc), k)? {
        return Ok(NodetreeVal::bool(found));
    }
    let Some(root) = root(doc) else {
        return Ok(NodetreeVal::bool(false));
    };
    let found = match k.as_obj::<Node>(&crate::Element::TYPE_DEF) {
        Some(n) => n.id() == root && Rc::ptr_eq(&n.tree(), &tree),
        None => attr_has(&tree, root, k),
    };
    Ok(NodetreeVal::bool(found))
}

unsafe fn getitem(doc: &Handle, k: &NodetreeVal) -> Ret {
    let tree = tree(doc);
    match k.tag {
        NodetreeValTag::Int => return node::get(&tree, top(doc), k.int_val),
        NodetreeValTag::Str | NodetreeValTag::Bytes => {
            let root = root(doc).ok_or_else(|| key_err("Document has no root element"))?;
            return attr_get(&tree, root, k);
        }
        _ => {}
    }
    #[cfg(feature = "query")]
    if let Some(found) = crate::XPath::select(&tree, top(doc), k)? {
        return Ok(found);
    }
    #[cfg(feature = "query")]
    if let Some(found) = crate::XQuery::select(&tree, top(doc), k)? {
        return Ok(found);
    }
    Err(type_err(
        "Document indices must be int, str, XPath or XQuery",
    ))
}

unsafe fn setitem(doc: &Handle, k: &NodetreeVal, val: Option<&NodetreeVal>) -> Ret<()> {
    let tree = tree(doc);
    match k.tag {
        NodetreeValTag::Int => return node::set(&tree, top(doc), k.int_val, val),
        NodetreeValTag::Str | NodetreeValTag::Bytes => {
            let root = root(doc).ok_or_else(|| key_err("Document has no root element"))?;
            return attr_set(&tree, root, k, val);
        }
        _ => {}
    }
    #[cfg(feature = "query")]
    if crate::XPath::delete(&tree, top(doc), k, val)? {
        return Ok(());
    }
    Err(type_err("Document indices must be int, str or XPath"))
}

unsafe fn append(doc: &Handle, args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "append() takes 1 argument")?;
    node::append(&tree(doc), top(doc), &args[0])?;
    Ok(NodetreeVal::none())
}

unsafe fn pop(doc: &Handle, args: &[NodetreeVal]) -> Ret {
    node::pop(&tree(doc), top(doc), args, "Document")
}

unsafe fn feed(doc: &Handle, args: &[NodetreeVal]) -> Ret {
    arity(args, 0, 1, "feed() takes at most 1 argument")?;
    let data = match args.first().filter(|a| !a.is_none()) {
        Some(a) => a
            .as_bytes()
            .ok_or_else(|| type_err("feed() expects bytes, str, or None"))?,
        None => &[],
    };
    let done = match &mut doc.borrow_mut().state {
        DocState::Streaming(s) => s.feed(data, data.is_empty())?,
        DocState::Ready(_) => true,
    };
    Ok(NodetreeVal::bool(done))
}

fn get_root(doc: &Handle) -> Ret {
    Ok(match root(doc) {
        Some(id) => node_val(&tree(doc), id),
        None => NodetreeVal::none(),
    })
}

unsafe fn set_root(doc: &Handle, val: Option<&NodetreeVal>) -> Ret<()> {
    let tree = tree(doc);
    let old = root(doc);
    let Some(val) = val.filter(|v| !v.is_none()) else {
        if let Some(old) = old {
            node::detach(&tree, old);
        }
        return Ok(());
    };
    if val.as_obj::<Node>(&crate::Element::TYPE_DEF).is_none() {
        return Err(type_err("root attribute must be an Element"));
    }
    let Some(old) = old else {
        return node::append(&tree, top(doc), val);
    };
    let index = tree
        .borrow()
        .children(top(doc))
        .position(|c| c == old)
        .ok_or_else(|| value_err("the root is not in the document"))?;
    node::set(&tree, top(doc), index as isize, Some(val))
}

unsafe fn free(doc: *mut Handle) {
    drop(Rc::from_raw(doc));
}

callbacks! { Handle;
    new new_cb = new;
    free free_cb = free;
    get str_cb = to_str;
    item contains_cb = contains;
    item getitem_cb = getitem;
    setitem setitem_cb = setitem;
    method append_cb = append;
    method bytes_cb = to_bytes;
    method feed_cb = feed;
    method pop_cb = pop;
    get root_cb = get_root;
    set set_root_cb = set_root;
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"__bytes__\0", DOC_BYTES_DOC, bytes_cb),
    NodetreeMethodDef::new(b"append\0", DOC_APPEND_DOC, append_cb),
    NodetreeMethodDef::new(b"feed\0", DOC_FEED_DOC, feed_cb),
    NodetreeMethodDef::new(b"pop\0", DOC_POP_DOC, pop_cb),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef::new(b"root\0", DOC_ROOT_DOC, root_cb, Some(set_root_cb)),
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.Document`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    accepts_stream: true,
    new_fn: Some(new_cb),
    free_fn: Some(free_cb),
    str_fn: Some(str_cb),
    len_fn: Some(len_cb),
    contains_fn: Some(contains_cb),
    getitem_fn: Some(getitem_cb),
    setitem_fn: Some(setitem_cb),
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    eq_fn: Some(same_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(b"Document\0", b"nodetree.Document\0", DOC_TYPE_DOC)
};
