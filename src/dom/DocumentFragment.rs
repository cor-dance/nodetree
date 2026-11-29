use core::ffi::c_char;
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
};

use super::Node::{self, node_free, node_str};

static DOC: &[u8] = b"\
DocumentFragment()\n\
\n\
Lightweight container for a fragment of a DOM tree.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<root/>')\n\
    >>> frag = doc.createDocumentFragment()\n\
    >>> _ = frag.appendChild(doc.createElement('a'))\n\
    >>> _ = frag.appendChild(doc.createElement('b'))\n\
    >>> _ = doc.documentElement.appendChild(frag)\n\
    >>> doc.toxml()\n\
    '<root><a/><b/></root>'\n\0";

unsafe extern "C" fn frag_new(_argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    NodetreeResult::err(
        NodetreeErr::TypeError,
        b"use Document.createDocumentFragment() to create DocumentFragment nodes\0",
    )
}

static METHODS: &[NodetreeMethodDef] = &[NodetreeMethodDef::SENTINEL];
static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.dom.DocumentFragment`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"DocumentFragment\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom.DocumentFragment\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(frag_new),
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
