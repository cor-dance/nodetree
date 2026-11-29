use alloc::boxed::Box;
use alloc::rc::Rc;
use core::cell::RefCell;
use core::ffi::{c_char, c_void};
use core::ptr;
use core::slice;
use core::str;

use exi::dom::NodeId;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
    NodetreeValTag,
};

use super::Document::{NodetreeDocInner, NodetreeStr};

static PI_TYPE_DOC: &[u8] = b"\
ProcessingInstruction(name[, content])\n\
\n\
Processing Instructions carry instructions intended for XML applications.\n\
\n\
    >>> import nodetree.orm\n\
    >>> pi = nodetree.orm.ProcessingInstruction('target', 'content')\n\
    >>> pi\n\
    <?target content?>\n\
    >>> nodetree.orm.ProcessingInstruction('xml-stylesheet')\n\
    <?xml-stylesheet?>\n\0";

static PI_NAME_DOC: &[u8] = b"\
ProcessingInstruction.name\n\
\n\
Get or set the processing instruction's target name.\n\
\n\
    >>> import nodetree.orm\n\
    >>> pi = nodetree.orm.ProcessingInstruction('foo', 'alpha')\n\
    >>> pi.name\n\
    'foo'\n\
    >>> pi.name = 'bar'\n\
    >>> pi\n\
    <?bar alpha?>\n\0";

static PI_CONTENT_DOC: &[u8] = b"\
ProcessingInstruction.content\n\
\n\
Get, set, or delete the processing instruction's content.\n\
\n\
    >>> import nodetree.orm\n\
    >>> pi = nodetree.orm.ProcessingInstruction('xml-stylesheet')\n\
    >>> pi.content is None\n\
    True\n\
    >>> pi.content = 'href=\"style.xsl\"'\n\
    >>> pi\n\
    <?xml-stylesheet href=\"style.xsl\"?>\n\
    >>> del pi.content\n\
    >>> pi\n\
    <?xml-stylesheet?>\n\0";

/// Opaque processing instruction handle referencing a `NodeId` inside a shared `NodetreeDocInner`.
pub struct NodetreePI {
    pub(crate) doc: Rc<RefCell<NodetreeDocInner>>,
    pub(crate) node: NodeId,
}

/// Returns a null-terminated pointer to the `ProcessingInstruction` type docstring.
#[no_mangle]
pub extern "C" fn nodetree_pi_doc() -> *const c_char {
    PI_TYPE_DOC.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to `ProcessingInstruction.name` docstring.
#[no_mangle]
pub extern "C" fn nodetree_pi_name_doc() -> *const c_char {
    PI_NAME_DOC.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to `ProcessingInstruction.content` docstring.
#[no_mangle]
pub extern "C" fn nodetree_pi_content_doc() -> *const c_char {
    PI_CONTENT_DOC.as_ptr().cast::<c_char>()
}

/// Allocates a standalone `NodetreePI` with the given target name and optional content.
///
/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes.
/// If `content_len > 0`, `content_ptr` must point to `content_len` readable UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn nodetree_pi_new(
    name_ptr: *const u8,
    name_len: usize,
    content_ptr: *const u8,
    content_len: usize,
) -> *mut NodetreePI {
    if name_ptr.is_null() || name_len == 0 {
        return ptr::null_mut();
    }
    let Ok(name) = str::from_utf8(slice::from_raw_parts(name_ptr, name_len)) else {
        return ptr::null_mut();
    };
    let content = if content_len == 0 || content_ptr.is_null() {
        ""
    } else {
        let Ok(s) = str::from_utf8(slice::from_raw_parts(content_ptr, content_len)) else {
            return ptr::null_mut();
        };
        s
    };

    let Some(doc) = NodetreeDocInner::new_empty() else {
        return ptr::null_mut();
    };
    let node = doc.borrow_mut().doc_mut().new_pi(name, content);
    Box::into_raw(Box::new(NodetreePI { doc, node }))
}

/// Frees a `NodetreePI`.
///
/// # Safety
/// `pi` must be null or a valid pointer returned by `nodetree_pi_new`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_pi_free(pi: *mut NodetreePI) {
    if !pi.is_null() {
        drop(Box::from_raw(pi));
    }
}

/// Serializes the processing instruction node to XML.
///
/// # Safety
/// `pi` must be null or a valid pointer to a `NodetreePI`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_pi_to_xml(pi: *const NodetreePI) -> NodetreeStr {
    let Some(pi) = pi.as_ref() else {
        return NodetreeStr::empty();
    };
    NodetreeDocInner::node_to_xml(&pi.doc, pi.node)
}

/// Returns the processing instruction's target name.
///
/// # Safety
/// `pi` must be null or a valid pointer to a `NodetreePI`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_pi_name_get(pi: *const NodetreePI) -> NodetreeStr {
    let Some(pi) = pi.as_ref() else {
        return NodetreeStr::empty();
    };
    let inner = pi.doc.borrow();
    let name = inner.doc().node_name(pi.node);
    NodetreeStr::from_string(alloc::string::String::from(name))
}

/// Renames the processing instruction's target.
///
/// # Safety
/// `pi` must be a valid pointer to a `NodetreePI`, and `ptr` must point to
/// `len` readable UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn nodetree_pi_name_set(
    pi: *mut NodetreePI,
    ptr: *const u8,
    len: usize,
) -> bool {
    let Some(pi) = pi.as_mut() else {
        return false;
    };
    if ptr.is_null() || len == 0 {
        return false;
    }
    let Ok(name) = str::from_utf8(slice::from_raw_parts(ptr, len)) else {
        return false;
    };
    pi.doc.borrow_mut().doc_mut().rename(pi.node, name).is_ok()
}

/// Returns the processing instruction's content. Returns empty `NodetreeStr` if empty.
///
/// # Safety
/// `pi` must be null or a valid pointer to a `NodetreePI`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_pi_content_get(pi: *const NodetreePI) -> NodetreeStr {
    let Some(pi) = pi.as_ref() else {
        return NodetreeStr::empty();
    };
    let content = pi.doc.borrow().doc().content(pi.node);
    if content.is_empty() {
        NodetreeStr::empty()
    } else {
        NodetreeStr::from_string(content)
    }
}

/// Sets or clears the processing instruction's content.
///
/// # Safety
/// `pi` must be a valid pointer to a `NodetreePI`, and if `len > 0`, `ptr` must
/// point to `len` readable UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn nodetree_pi_content_set(
    pi: *mut NodetreePI,
    ptr: *const u8,
    len: usize,
) -> bool {
    let Some(pi) = pi.as_mut() else {
        return false;
    };
    let text = if len == 0 || ptr.is_null() {
        ""
    } else {
        let Ok(s) = str::from_utf8(slice::from_raw_parts(ptr, len)) else {
            return false;
        };
        s
    };
    pi.doc.borrow_mut().doc_mut().set_content(pi.node, text).is_ok()
}

unsafe extern "C" fn pi_new_cb(argc: usize, argv: *const NodetreeVal) -> NodetreeResult {
    if !(1..=2).contains(&argc) || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"ProcessingInstruction() takes 1 or 2 arguments\0",
        );
    }
    let args = slice::from_raw_parts(argv, argc);
    let Some(name) = args[0].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"name must be str or bytes\0");
    };
    let content = if argc == 2 && args[1].tag != NodetreeValTag::None {
        let Some(c) = args[1].as_utf8() else {
            return NodetreeResult::err(NodetreeErr::TypeError, b"content must be str or bytes\0");
        };
        c
    } else {
        ""
    };
    let ptr = nodetree_pi_new(
        name.as_ptr(),
        name.len(),
        content.as_ptr(),
        content.len(),
    );
    if ptr.is_null() {
        return NodetreeResult::err(
            NodetreeErr::ValueError,
            b"invalid processing instruction\0",
        );
    }
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn pi_free_cb(handle: *mut c_void) {
    nodetree_pi_free(handle.cast::<NodetreePI>());
}

unsafe extern "C" fn pi_str_cb(handle: *const c_void) -> NodetreeResult {
    let s = nodetree_pi_to_xml(handle.cast::<NodetreePI>());
    NodetreeResult::ok(NodetreeVal::from_str(s))
}

unsafe extern "C" fn pi_name_get_cb(handle: *const c_void) -> NodetreeResult {
    let s = nodetree_pi_name_get(handle.cast::<NodetreePI>());
    NodetreeResult::ok(NodetreeVal::from_str(s))
}

unsafe extern "C" fn pi_name_set_cb(handle: *mut c_void, val: *const NodetreeVal) -> NodetreeResult {
    if val.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"cannot delete name property\0");
    }
    let Some(name) = (*val).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"name property must be a string\0");
    };
    if !nodetree_pi_name_set(handle.cast::<NodetreePI>(), name.as_ptr(), name.len()) {
        return NodetreeResult::err(
            NodetreeErr::ValueError,
            b"invalid processing instruction name\0",
        );
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn pi_content_get_cb(handle: *const c_void) -> NodetreeResult {
    let s = nodetree_pi_content_get(handle.cast::<NodetreePI>());
    if s.ptr.is_null() {
        NodetreeResult::ok_none()
    } else {
        NodetreeResult::ok(NodetreeVal::from_str(s))
    }
}

unsafe extern "C" fn pi_content_set_cb(
    handle: *mut c_void,
    val: *const NodetreeVal,
) -> NodetreeResult {
    if val.is_null() || (*val).tag == NodetreeValTag::None {
        nodetree_pi_content_set(handle.cast::<NodetreePI>(), ptr::null(), 0);
        return NodetreeResult::ok_none();
    }
    let Some(text) = (*val).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"content must be a string\0");
    };
    if !nodetree_pi_content_set(handle.cast::<NodetreePI>(), text.as_ptr(), text.len()) {
        return NodetreeResult::err(
            NodetreeErr::ValueError,
            b"invalid processing instruction content\0",
        );
    }
    NodetreeResult::ok_none()
}

static METHODS: &[NodetreeMethodDef] = &[NodetreeMethodDef::SENTINEL];
static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef {
        name: b"content\0".as_ptr().cast::<c_char>(),
        doc: PI_CONTENT_DOC.as_ptr().cast::<c_char>(),
        get: Some(pi_content_get_cb),
        set: Some(pi_content_set_cb),
    },
    NodetreePropDef {
        name: b"name\0".as_ptr().cast::<c_char>(),
        doc: PI_NAME_DOC.as_ptr().cast::<c_char>(),
        get: Some(pi_name_get_cb),
        set: Some(pi_name_set_cb),
    },
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.orm.ProcessingInstruction`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"ProcessingInstruction\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.orm.ProcessingInstruction\0".as_ptr().cast::<c_char>(),
    doc: PI_TYPE_DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(pi_new_cb),
    free_fn: Some(pi_free_cb),
    str_fn: Some(pi_str_cb),
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: false,
    basetype: false,
    init_fn: None,
    new_kw_names: ptr::null(),
};
