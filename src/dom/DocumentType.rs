use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
};
use crate::sax::host::str_to_val;

use super::Node::{self, node_free, node_str};
use super::inner::DomNodeHandle;

static DOC: &[u8] = b"\
DocumentType()\n\
\n\
Represents the DOCTYPE declaration of a Document.\n\
\n\
    >>> import nodetree.dom\n\
    >>> impl = nodetree.dom.getDOMImplementation()\n\
    >>> dt = impl.createDocumentType('html', '-//W3C//DTD HTML', 'http://example.com')\n\
    >>> dt.name\n\
    'html'\n\
    >>> dt.publicId\n\
    '-//W3C//DTD HTML'\n\0";

unsafe extern "C" fn dt_new(_argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    NodetreeResult::err(
        NodetreeErr::TypeError,
        b"use DOMImplementation.createDocumentType() to create DocumentType nodes\0",
    )
}

unsafe extern "C" fn dt_name_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    NodetreeResult::ok(str_to_val(inner.doc().node_name(h.node)))
}

unsafe extern "C" fn dt_public_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    let dtd = inner.doc().raw(h.node).cast::<exi::dom::raw::RawDtd>();
    let ptr = unsafe { (*dtd).ExternalID };
    if ptr.is_null() {
        return NodetreeResult::ok_none();
    }
    let cstr = unsafe { core::ffi::CStr::from_ptr(ptr.cast::<c_char>()) };
    match cstr.to_str() {
        Ok(s) if !s.is_empty() => NodetreeResult::ok(str_to_val(s)),
        _ => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn dt_system_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    let dtd = inner.doc().raw(h.node).cast::<exi::dom::raw::RawDtd>();
    let ptr = unsafe { (*dtd).SystemID };
    if ptr.is_null() {
        return NodetreeResult::ok_none();
    }
    let cstr = unsafe { core::ffi::CStr::from_ptr(ptr.cast::<c_char>()) };
    match cstr.to_str() {
        Ok(s) if !s.is_empty() => NodetreeResult::ok(str_to_val(s)),
        _ => NodetreeResult::ok_none(),
    }
}

static METHODS: &[NodetreeMethodDef] = &[NodetreeMethodDef::SENTINEL];
static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef {
        name: b"name\0".as_ptr().cast::<c_char>(),
        doc: b"Name of the DTD.\0".as_ptr().cast::<c_char>(),
        get: Some(dt_name_get),
        set: None,
    },
    NodetreePropDef {
        name: b"publicId\0".as_ptr().cast::<c_char>(),
        doc: b"Public identifier of the external subset, or None.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(dt_public_get),
        set: None,
    },
    NodetreePropDef {
        name: b"systemId\0".as_ptr().cast::<c_char>(),
        doc: b"System identifier of the external subset, or None.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(dt_system_get),
        set: None,
    },
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.dom.DocumentType`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"DocumentType\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom.DocumentType\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(dt_new),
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
