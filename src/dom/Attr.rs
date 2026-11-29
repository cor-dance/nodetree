use core::ffi::{c_char, c_void};
use core::ptr;

use exi::dom::NodeKind;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
};
use crate::sax::host::str_to_val;

use super::Node::{self, node_free, node_str};
use super::inner::{dom_err_from_exi, qname_of, wrap_node, DomNodeHandle};

static DOC: &[u8] = b"\
Attr()\n\
\n\
Represents an attribute of an Element.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<item id=\"42\"/>')\n\
    >>> attr = doc.documentElement.getAttributeNode('id')\n\
    >>> attr.name\n\
    'id'\n\
    >>> attr.value\n\
    '42'\n\
    >>> attr.ownerElement.tagName\n\
    'item'\n\0";

unsafe extern "C" fn attr_new(_argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    NodetreeResult::err(
        NodetreeErr::TypeError,
        b"use Document.createAttribute() to create Attr nodes\0",
    )
}

unsafe extern "C" fn attr_name_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    NodetreeResult::ok(str_to_val(&qname_of(inner.doc(), h.node)))
}

unsafe extern "C" fn attr_value_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    NodetreeResult::ok(str_to_val(&inner.doc().content(h.node)))
}

unsafe extern "C" fn attr_value_set(
    handle: *mut c_void,
    val: *const NodetreeVal,
) -> NodetreeResult {
    let Some(s) = (*val).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"Attr.value must be str\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let mut inner = h.doc.borrow_mut();
    if let Err(e) = inner.doc_mut().set_content(h.node, s) {
        return dom_err_from_exi(e);
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn attr_specified_get(_handle: *const c_void) -> NodetreeResult {
    NodetreeResult::ok(NodetreeVal::bool(true))
}

unsafe extern "C" fn attr_owner_elem_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    match inner.doc().parent(h.node) {
        Some(p) if inner.doc().kind(p) == NodeKind::Element => {
            NodetreeResult::ok(wrap_node(h.doc.clone(), p))
        }
        _ => NodetreeResult::ok_none(),
    }
}

static METHODS: &[NodetreeMethodDef] = &[NodetreeMethodDef::SENTINEL];
static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef {
        name: b"name\0".as_ptr().cast::<c_char>(),
        doc: b"Qualified name of the attribute.\0".as_ptr().cast::<c_char>(),
        get: Some(attr_name_get),
        set: None,
    },
    NodetreePropDef {
        name: b"value\0".as_ptr().cast::<c_char>(),
        doc: b"String value of the attribute.\0".as_ptr().cast::<c_char>(),
        get: Some(attr_value_get),
        set: Some(attr_value_set),
    },
    NodetreePropDef {
        name: b"specified\0".as_ptr().cast::<c_char>(),
        doc: b"True if this attribute was explicitly given a value.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(attr_specified_get),
        set: None,
    },
    NodetreePropDef {
        name: b"ownerElement\0".as_ptr().cast::<c_char>(),
        doc: b"The Element node this attribute is attached to, or None.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(attr_owner_elem_get),
        set: None,
    },
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.dom.Attr`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"Attr\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom.Attr\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(attr_new),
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
