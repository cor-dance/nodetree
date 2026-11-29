use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
};
use crate::sax::host::str_to_val;

use super::Node::{self, node_free, node_str};
use super::Text::{chardata_get, chardata_set};
use super::inner::{dom_err_from_exi, DomNodeHandle};

static DOC: &[u8] = b"\
ProcessingInstruction()\n\
\n\
Represents an XML processing instruction (PI).\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> pi = doc.createProcessingInstruction('xml-stylesheet', 'href=\"a.css\"')\n\
    >>> pi.target\n\
    'xml-stylesheet'\n\
    >>> pi.data\n\
    'href=\"a.css\"'\n\0";

unsafe extern "C" fn pi_new(_argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    NodetreeResult::err(
        NodetreeErr::TypeError,
        b"use Document.createProcessingInstruction() to create ProcessingInstruction nodes\0",
    )
}

unsafe extern "C" fn pi_target_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    NodetreeResult::ok(str_to_val(inner.doc().node_name(h.node)))
}

unsafe extern "C" fn pi_target_set(
    handle: *mut c_void,
    val: *const NodetreeVal,
) -> NodetreeResult {
    let Some(s) = (*val).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"target must be str\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let mut inner = h.doc.borrow_mut();
    if let Err(e) = inner.doc_mut().rename(h.node, s) {
        return dom_err_from_exi(e);
    }
    NodetreeResult::ok_none()
}

static METHODS: &[NodetreeMethodDef] = &[NodetreeMethodDef::SENTINEL];
static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef {
        name: b"target\0".as_ptr().cast::<c_char>(),
        doc: b"Target of the processing instruction.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(pi_target_get),
        set: Some(pi_target_set),
    },
    NodetreePropDef {
        name: b"data\0".as_ptr().cast::<c_char>(),
        doc: b"Data of the processing instruction.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(chardata_get),
        set: Some(chardata_set),
    },
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.dom.ProcessingInstruction`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"ProcessingInstruction\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom.ProcessingInstruction\0"
        .as_ptr()
        .cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(pi_new),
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
