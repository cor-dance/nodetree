use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
    NodetreeValTag,
};

use super::inner::{dom_err_from_exi, make_exi_name, wrap_node, DomDocInner, DomNodeHandle};

static DOC: &[u8] = b"\
DOMImplementation()\n\
\n\
Provides methods for creating Document and DocumentType objects.\n\
\n\
    >>> import nodetree.dom\n\
    >>> impl = nodetree.dom.DOMImplementation()\n\
    >>> impl.hasFeature('XML', '1.0')\n\
    True\n\
    >>> doc = impl.createDocument(None, 'root', None)\n\
    >>> doc.toxml()\n\
    '<root/>'\n\0";

static HAS_FEATURE_DOC: &[u8] = b"\
hasFeature(feature, version)\n\n\
Test whether the DOM implementation implements a specific feature.\n\
\n\
    >>> import nodetree.dom\n\
    >>> nodetree.dom.DOMImplementation().hasFeature('XML', '2.0')\n\
    True\n\0";

static CREATE_DOC_DOC: &[u8] = b"\
createDocument(namespaceURI, qualifiedName, doctype)\n\n\
Create a new Document with an optional root element and DocumentType.\n\
\n\
    >>> import nodetree.dom\n\
    >>> impl = nodetree.dom.DOMImplementation()\n\
    >>> d = impl.createDocument('urn:x', 'x:root', None)\n\
    >>> d.documentElement.namespaceURI\n\
    'urn:x'\n\0";

static CREATE_DT_DOC: &[u8] = b"\
createDocumentType(qualifiedName, publicId, systemId)\n\n\
Create an empty DocumentType node.\n\
\n\
    >>> import nodetree.dom\n\
    >>> impl = nodetree.dom.DOMImplementation()\n\
    >>> dt = impl.createDocumentType('note', None, 'note.dtd')\n\
    >>> dt.systemId\n\
    'note.dtd'\n\0";

struct DOMImplState;

unsafe extern "C" fn impl_new(argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"DOMImplementation() takes 0 arguments\0",
        );
    }
    let ptr = Box::into_raw(Box::new(DOMImplState));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn impl_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<DOMImplState>()));
    }
}

unsafe extern "C" fn impl_has_feature(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"hasFeature() takes 2 arguments\0");
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let feat = args[0].as_utf8().unwrap_or("");
    let ok = feat.eq_ignore_ascii_case("xml") || feat.eq_ignore_ascii_case("core");
    NodetreeResult::ok(NodetreeVal::bool(ok))
}

unsafe extern "C" fn impl_create_doc(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 3 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"createDocument() takes 3 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 3);
    let uri = if args[0].tag == NodetreeValTag::None {
        None
    } else {
        args[0].as_utf8()
    };
    let qname = if args[1].tag == NodetreeValTag::None {
        None
    } else {
        args[1].as_utf8()
    };

    let Some(doc) = DomDocInner::new_empty() else {
        return NodetreeResult::err(NodetreeErr::MemoryError, b"failed to allocate Document\0");
    };
    let doc_id = {
        let mut inner = doc.borrow_mut();
        if args[2].tag == NodetreeValTag::Obj && !args[2].ptr.is_null() {
            let dt_h = &*args[2].ptr.cast::<DomNodeHandle>();
            let dt_name = dt_h.doc.borrow().doc().node_name(dt_h.node).into();
            let dtd_ptr = dt_h
                .doc
                .borrow()
                .doc()
                .raw(dt_h.node)
                .cast::<exi::dom::raw::RawDtd>();
            let pub_id = unsafe {
                let p = (*dtd_ptr).ExternalID;
                if p.is_null() {
                    ""
                } else {
                    core::ffi::CStr::from_ptr(p.cast::<c_char>())
                        .to_str()
                        .unwrap_or("")
                }
            };
            let sys_id = unsafe {
                let p = (*dtd_ptr).SystemID;
                if p.is_null() {
                    ""
                } else {
                    core::ffi::CStr::from_ptr(p.cast::<c_char>())
                        .to_str()
                        .unwrap_or("")
                }
            };
            let name_s: alloc::string::String = dt_name;
            inner.doc_mut().set_doctype(exi::Doctype {
                name: &name_s,
                public_id: pub_id,
                system_id: sys_id,
                text: "",
            });
        }
        if let Some(qn) = qname {
            let name = make_exi_name(uri, qn);
            match inner.doc_mut().new_element(name) {
                Ok(root) => {
                    if let Err(e) = inner.doc_mut().set_root(root) {
                        return dom_err_from_exi(e);
                    }
                }
                Err(e) => return dom_err_from_exi(e),
            }
        }
        inner.doc().document_node()
    };
    NodetreeResult::ok(wrap_node(doc, doc_id))
}

unsafe extern "C" fn impl_create_dt(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 3 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"createDocumentType() takes 3 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 3);
    let Some(qname) = args[0].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"qualifiedName must be str\0");
    };
    let pub_id = if args[1].tag == NodetreeValTag::None {
        ""
    } else {
        args[1].as_utf8().unwrap_or("")
    };
    let sys_id = if args[2].tag == NodetreeValTag::None {
        ""
    } else {
        args[2].as_utf8().unwrap_or("")
    };
    let Some(doc) = DomDocInner::new_empty() else {
        return NodetreeResult::err(
            NodetreeErr::MemoryError,
            b"failed to allocate DocumentType\0",
        );
    };
    let dt_id = doc.borrow_mut().doc_mut().set_doctype(exi::Doctype {
        name: qname,
        public_id: pub_id,
        system_id: sys_id,
        text: "",
    });
    NodetreeResult::ok(wrap_node(doc, dt_id))
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"hasFeature\0", HAS_FEATURE_DOC, impl_has_feature),
    NodetreeMethodDef::new(b"createDocument\0", CREATE_DOC_DOC, impl_create_doc),
    NodetreeMethodDef::new(b"createDocumentType\0", CREATE_DT_DOC, impl_create_dt),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.dom.DOMImplementation`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"DOMImplementation\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom.DOMImplementation\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(impl_new),
    free_fn: Some(impl_free),
    str_fn: None,
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
