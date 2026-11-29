use alloc::vec::Vec;
use core::ffi::{c_char, c_void};
use core::ptr;

use exi::dom::{NodeId, NodeKind};
use exi::grammar::GrammarSet;
use exi::{Coding, Options, Writer, WriterConfig};

use crate::ffi::{
    NodetreeErr, NodetreeKwName, NodetreeMethodDef, NodetreePropDef, NodetreeResult,
    NodetreeTypeDef, NodetreeVal, NodetreeValTag,
};

use super::DOMImplementation;
use super::Element::{elem_get_by_tag, elem_get_by_tag_ns};
use super::Node::{self, node_free, node_str};
use super::inner::{
    dom_err_from_exi, make_exi_name, wrap_node, DomDocInner, DomNodeHandle,
};

static DOC: &[u8] = b"\
Document()\n\
\n\
Represents an entire XML or EXI document.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> root = doc.createElement('catalog')\n\
    >>> _ = doc.appendChild(root)\n\
    >>> _ = root.appendChild(doc.createElement('book'))\n\
    >>> doc.toxml()\n\
    '<catalog><book/></catalog>'\n\0";

static CREATE_ELEM_DOC: &[u8] = b"\
createElement(tagName)\n\n\
Create an Element node with the given tag name.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> doc.createElement('item').tagName\n\
    'item'\n\0";

static CREATE_ELEM_NS_DOC: &[u8] = b"\
createElementNS(namespaceURI, qualifiedName)\n\n\
Create an Element node with a namespace URI and qualified name.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> el = doc.createElementNS('urn:x', 'x:item')\n\
    >>> (el.namespaceURI, el.localName)\n\
    ('urn:x', 'item')\n\0";

static CREATE_TEXT_DOC: &[u8] = b"\
createTextNode(data)\n\n\
Create a Text node with the given string data.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> doc.createTextNode('hello').data\n\
    'hello'\n\0";

static CREATE_COMMENT_DOC: &[u8] = b"\
createComment(data)\n\n\
Create a Comment node.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> doc.createComment(' note ').data\n\
    ' note '\n\0";

static CREATE_PI_DOC: &[u8] = b"\
createProcessingInstruction(target, data)\n\n\
Create a ProcessingInstruction node.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> doc.createProcessingInstruction('pi', 'x').target\n\
    'pi'\n\0";

static CREATE_ATTR_DOC: &[u8] = b"\
createAttribute(name)\n\n\
Create a detached Attr node.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> doc.createAttribute('id').name\n\
    'id'\n\0";

static CREATE_ATTR_NS_DOC: &[u8] = b"\
createAttributeNS(namespaceURI, qualifiedName)\n\n\
Create a detached namespace-qualified Attr node.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> a = doc.createAttributeNS('urn:x', 'x:id')\n\
    >>> (a.namespaceURI, a.localName)\n\
    ('urn:x', 'id')\n\0";

static CREATE_FRAG_DOC: &[u8] = b"\
createDocumentFragment()\n\n\
Create an empty DocumentFragment node.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> doc.createDocumentFragment().nodeType == nodetree.dom.DOCUMENT_FRAGMENT_NODE\n\
    True\n\0";

static IMPORT_NODE_DOC: &[u8] = b"\
importNode(node, deep=False)\n\n\
Import a node from another document into this document.\n\
\n\
    >>> import nodetree.dom\n\
    >>> d1 = nodetree.dom.parseString('<a><b>hi</b></a>')\n\
    >>> d2 = nodetree.dom.Document()\n\
    >>> imp = d2.importNode(d1.documentElement, True)\n\
    >>> imp.toxml()\n\
    '<a><b>hi</b></a>'\n\0";

static GET_ELEMS_DOC: &[u8] = b"\
getElementsByTagName(name)\n\n\
Return a NodeList of all elements in the document with tag name 'name'.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a><b/><b/></a>')\n\
    >>> len(doc.getElementsByTagName('b'))\n\
    2\n\0";

static GET_ELEMS_NS_DOC: &[u8] = b"\
getElementsByTagNameNS(namespaceURI, localName)\n\n\
Return a NodeList of all elements matching (namespaceURI, localName).\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a xmlns=\"urn:x\"><b/></a>')\n\
    >>> len(doc.getElementsByTagNameNS('urn:x', 'b'))\n\
    1\n\0";

static GET_BY_ID_DOC: &[u8] = b"\
getElementById(elementId)\n\n\
Return the first element with an 'id' or 'xml:id' attribute matching elementId, or None.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a><b id=\"target\"/></a>')\n\
    >>> doc.getElementById('target').tagName\n\
    'b'\n\0";

static TOEXI_DOC: &[u8] = b"\
toexi(schema=None, strict=False, coding='bit-packed')\n\n\
Serialize this Document to EXI bytes (optionally schema-informed).\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<root><x>1</x></root>')\n\
    >>> exi_bytes = doc.toexi()\n\
    >>> nodetree.dom.parseString(exi_bytes).toxml()\n\
    '<root><x>1</x></root>'\n\0";

static KW_IMPORT: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"node\0"),
    NodetreeKwName::from_bytes(b"deep\0"),
    NodetreeKwName::NULL,
];

static KW_TOEXI: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"schema\0"),
    NodetreeKwName::from_bytes(b"strict\0"),
    NodetreeKwName::from_bytes(b"coding\0"),
    NodetreeKwName::NULL,
];

unsafe extern "C" fn doc_new(argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"Document() takes 0 arguments\0");
    }
    let Some(doc) = DomDocInner::new_empty() else {
        return NodetreeResult::err(NodetreeErr::MemoryError, b"failed to allocate Document\0");
    };
    let doc_id = doc.borrow().doc().document_node();
    NodetreeResult::ok(wrap_node(doc, doc_id))
}

unsafe extern "C" fn doc_create_elem(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"createElement() takes 1 argument\0",
        );
    }
    let Some(tag) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"tagName must be str\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let res = h.doc.borrow_mut().doc_mut().new_element(tag);
    match res {
        Ok(id) => NodetreeResult::ok(wrap_node(h.doc.clone(), id)),
        Err(e) => dom_err_from_exi(e),
    }
}

unsafe extern "C" fn doc_create_elem_ns(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"createElementNS() takes 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let uri = if args[0].tag == NodetreeValTag::None {
        None
    } else if let Some(s) = args[0].as_utf8() {
        Some(s)
    } else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"uri must be str or None\0");
    };
    let Some(qname) = args[1].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"qualifiedName must be str\0");
    };
    let name = make_exi_name(uri, qname);
    let h = &*handle.cast::<DomNodeHandle>();
    let res = h.doc.borrow_mut().doc_mut().new_element(name);
    match res {
        Ok(id) => NodetreeResult::ok(wrap_node(h.doc.clone(), id)),
        Err(e) => dom_err_from_exi(e),
    }
}

unsafe extern "C" fn doc_create_text(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"createTextNode() takes 1 argument\0",
        );
    }
    let Some(text) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"data must be str\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let id = h.doc.borrow_mut().doc_mut().new_text(text);
    NodetreeResult::ok(wrap_node(h.doc.clone(), id))
}

unsafe extern "C" fn doc_create_comment(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"createComment() takes 1 argument\0",
        );
    }
    let Some(text) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"data must be str\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let id = h.doc.borrow_mut().doc_mut().new_comment(text);
    NodetreeResult::ok(wrap_node(h.doc.clone(), id))
}

unsafe extern "C" fn doc_create_pi(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"createProcessingInstruction() takes 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let Some(target) = args[0].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"target must be str\0");
    };
    let Some(data) = args[1].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"data must be str\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let id = h.doc.borrow_mut().doc_mut().new_pi(target, data);
    NodetreeResult::ok(wrap_node(h.doc.clone(), id))
}

unsafe extern "C" fn doc_create_attr(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"createAttribute() takes 1 argument\0",
        );
    }
    let Some(name) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"name must be str\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let res = h.doc.borrow_mut().doc_mut().new_attribute(name, "");
    match res {
        Ok(id) => NodetreeResult::ok(wrap_node(h.doc.clone(), id)),
        Err(e) => dom_err_from_exi(e),
    }
}

unsafe extern "C" fn doc_create_attr_ns(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"createAttributeNS() takes 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let uri = if args[0].tag == NodetreeValTag::None {
        None
    } else if let Some(s) = args[0].as_utf8() {
        Some(s)
    } else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"uri must be str or None\0");
    };
    let Some(qname) = args[1].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"qualifiedName must be str\0");
    };
    let name = make_exi_name(uri, qname);
    let h = &*handle.cast::<DomNodeHandle>();
    let res = h.doc.borrow_mut().doc_mut().new_attribute(name, "");
    match res {
        Ok(id) => NodetreeResult::ok(wrap_node(h.doc.clone(), id)),
        Err(e) => dom_err_from_exi(e),
    }
}

unsafe extern "C" fn doc_create_frag(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"createDocumentFragment() takes 0 arguments\0",
        );
    }
    let h = &*handle.cast::<DomNodeHandle>();
    let mut inner = h.doc.borrow_mut();
    let id = match inner.doc_mut().new_element("__fragment") {
        Ok(id) => id,
        Err(e) => return dom_err_from_exi(e),
    };
    inner.mark_fragment(id);
    drop(inner);
    NodetreeResult::ok(wrap_node(h.doc.clone(), id))
}

unsafe extern "C" fn doc_import_node(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"importNode() missing required argument: 'node'\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, argc);
    if args[0].tag != NodetreeValTag::Obj || args[0].ptr.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected Node\0");
    }
    let deep = if args.len() >= 2 && args[1].tag != NodetreeValTag::Unset {
        match args[1].tag {
            NodetreeValTag::Bool | NodetreeValTag::Int => args[1].int_val != 0,
            _ => return NodetreeResult::err(NodetreeErr::TypeError, b"deep must be bool\0"),
        }
    } else {
        false
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let src_h = &*args[0].ptr.cast::<DomNodeHandle>();
    if alloc::rc::Rc::ptr_eq(&h.doc, &src_h.doc) {
        let res = h.doc.borrow_mut().doc_mut().copy(src_h.node, deep);
        return match res {
            Ok(id) => NodetreeResult::ok(wrap_node(h.doc.clone(), id)),
            Err(e) => dom_err_from_exi(e),
        };
    }
    let res = {
        let mut dst = h.doc.borrow_mut();
        let src = src_h.doc.borrow();
        dst.doc_mut().import(src.doc(), src_h.node, deep)
    };
    match res {
        Ok(id) => NodetreeResult::ok(wrap_node(h.doc.clone(), id)),
        Err(e) => dom_err_from_exi(e),
    }
}

fn find_by_id_rec(
    doc: &exi::dom::Document<'static>,
    node: NodeId,
    target: &str,
) -> Option<NodeId> {
    for k in doc.children(node) {
        if doc.kind(k) == NodeKind::Element {
            if doc.attribute(k, "id").as_deref() == Some(target)
                || doc
                    .attribute(k, ("http://www.w3.org/XML/1998/namespace", "id"))
                    .as_deref()
                    == Some(target)
            {
                return Some(k);
            }
            if let Some(found) = find_by_id_rec(doc, k, target) {
                return Some(found);
            }
        }
    }
    None
}

unsafe extern "C" fn doc_get_by_id(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getElementById() takes 1 argument\0",
        );
    }
    let Some(id_str) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"elementId must be str\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let found = {
        let inner = h.doc.borrow();
        find_by_id_rec(inner.doc(), h.node, id_str)
    };
    match found {
        Some(n) => NodetreeResult::ok(wrap_node(h.doc.clone(), n)),
        None => NodetreeResult::ok_none(),
    }
}

pub(crate) fn load_grammar_set(schema: Option<&[u8]>) -> Result<GrammarSet, exi::Error> {
    match schema {
        None => Ok(GrammarSet::schemaless()),
        Some(bytes) => {
            if bytes.starts_with(b"EXIG") || !bytes.trim_ascii_start().starts_with(b"<") {
                GrammarSet::from_exig(bytes)
            } else {
                GrammarSet::from_xsd(bytes)
            }
        }
    }
}

unsafe extern "C" fn doc_toexi(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    let args = if argc > 0 && !argv.is_null() {
        core::slice::from_raw_parts(argv, argc)
    } else {
        &[]
    };
    let schema = if !args.is_empty()
        && args[0].tag != NodetreeValTag::None
        && args[0].tag != NodetreeValTag::Unset
    {
        args[0].as_bytes()
    } else {
        None
    };
    let strict = if args.len() >= 2 && args[1].tag != NodetreeValTag::Unset {
        match args[1].tag {
            NodetreeValTag::Bool | NodetreeValTag::Int => args[1].int_val != 0,
            _ => return NodetreeResult::err(NodetreeErr::TypeError, b"strict must be bool\0"),
        }
    } else {
        false
    };
    let coding_str = if args.len() >= 3 && args[2].tag != NodetreeValTag::Unset {
        args[2].as_utf8().unwrap_or("bit-packed")
    } else {
        "bit-packed"
    };
    let coding = match coding_str {
        "bit-packed" | "bit_packed" => Coding::BitPacked,
        "byte-aligned" | "byte_aligned" => Coding::ByteAligned,
        _ => {
            return NodetreeResult::err(
                NodetreeErr::ValueError,
                b"coding must be 'bit-packed' or 'byte-aligned'\0",
            );
        }
    };

    let set = match load_grammar_set(schema) {
        Ok(s) => s,
        Err(e) => return dom_err_from_exi(e),
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    let grammars = match set.attach(inner.doc().strings()) {
        Ok(g) => g,
        Err(e) => return dom_err_from_exi(e),
    };
    let mut ob = Options::builder().coding(coding);
    if strict {
        ob = ob.strict(true);
    }
    let opts = match ob.build() {
        Ok(o) => o,
        Err(e) => return dom_err_from_exi(e),
    };
    let mut w = match Writer::new(Vec::new(), WriterConfig::new(opts, &grammars)) {
        Ok(w) => w,
        Err(e) => return dom_err_from_exi(e),
    };
    if let Err(e) = inner.doc().write(&mut w) {
        return dom_err_from_exi(e);
    }
    let out = w.into_sink();
    let mut manual = core::mem::ManuallyDrop::new(out);
    NodetreeResult::ok(NodetreeVal {
        tag: NodetreeValTag::Bytes,
        int_val: 0,
        ptr: manual.as_mut_ptr().cast::<c_void>(),
        len: manual.len(),
        cap: manual.capacity(),
        type_def: ptr::null(),
    })
}

unsafe extern "C" fn doc_elem_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    match h.doc.borrow().doc().root() {
        Some(id) => NodetreeResult::ok(wrap_node(h.doc.clone(), id)),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn doc_doctype_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let found = {
        let inner = h.doc.borrow();
        let d = inner.doc();
        d.children(h.node).find(|&k| d.kind(k) == NodeKind::Doctype)
    };
    match found {
        Some(id) => NodetreeResult::ok(wrap_node(h.doc.clone(), id)),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn doc_impl_get(_handle: *const c_void) -> NodetreeResult {
    let ptr = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(0u8));
    NodetreeResult::ok(NodetreeVal::obj(
        ptr.cast::<c_void>(),
        &DOMImplementation::TYPE_DEF,
    ))
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"createElement\0", CREATE_ELEM_DOC, doc_create_elem),
    NodetreeMethodDef::new(b"createElementNS\0", CREATE_ELEM_NS_DOC, doc_create_elem_ns),
    NodetreeMethodDef::new(b"createTextNode\0", CREATE_TEXT_DOC, doc_create_text),
    NodetreeMethodDef::new(b"createComment\0", CREATE_COMMENT_DOC, doc_create_comment),
    NodetreeMethodDef::new(
        b"createProcessingInstruction\0",
        CREATE_PI_DOC,
        doc_create_pi,
    ),
    NodetreeMethodDef::new(b"createAttribute\0", CREATE_ATTR_DOC, doc_create_attr),
    NodetreeMethodDef::new(
        b"createAttributeNS\0",
        CREATE_ATTR_NS_DOC,
        doc_create_attr_ns,
    ),
    NodetreeMethodDef::new(
        b"createDocumentFragment\0",
        CREATE_FRAG_DOC,
        doc_create_frag,
    ),
    NodetreeMethodDef::with_kwargs(b"importNode\0", IMPORT_NODE_DOC, doc_import_node, KW_IMPORT),
    NodetreeMethodDef::new(b"getElementsByTagName\0", GET_ELEMS_DOC, elem_get_by_tag),
    NodetreeMethodDef::new(
        b"getElementsByTagNameNS\0",
        GET_ELEMS_NS_DOC,
        elem_get_by_tag_ns,
    ),
    NodetreeMethodDef::new(b"getElementById\0", GET_BY_ID_DOC, doc_get_by_id),
    NodetreeMethodDef::with_kwargs(b"toexi\0", TOEXI_DOC, doc_toexi, KW_TOEXI),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef {
        name: b"documentElement\0".as_ptr().cast::<c_char>(),
        doc: b"The root Element of the document, or None.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(doc_elem_get),
        set: None,
    },
    NodetreePropDef {
        name: b"doctype\0".as_ptr().cast::<c_char>(),
        doc: b"The DocumentType node, or None.\0".as_ptr().cast::<c_char>(),
        get: Some(doc_doctype_get),
        set: None,
    },
    NodetreePropDef {
        name: b"implementation\0".as_ptr().cast::<c_char>(),
        doc: b"The DOMImplementation object for this document.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(doc_impl_get),
        set: None,
    },
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.dom.Document`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"Document\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom.Document\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(doc_new),
    free_fn: Some(node_free),
    str_fn: Some(node_str),
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &Node::TYPE_DEF,
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
