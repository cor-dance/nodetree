use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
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

use super::Comment::NodetreeComment;
use super::Document::{NodetreeDocInner, NodetreeStr};
use super::ProcessingInstruction::NodetreePI;
use super::node::{
    child_to_result, nodetree_elem_append_comment, nodetree_elem_append_pi, nodetree_elem_child_del,
    nodetree_elem_child_get, nodetree_elem_child_set_comment, nodetree_elem_child_set_elem,
    nodetree_elem_child_set_pi, nodetree_elem_child_set_text, nodetree_elem_pop,
};

static ELEM_TYPE_DOC: &[u8] = b"\
Element(name)\n\
\n\
Objects of this type represent an XML element containing zero or more\n\
child nodes (indexed by int) and attributes (indexed by str).\n\
\n\
    >>> import nodetree.orm\n\
    >>> e = nodetree.orm.Element('foo')\n\
    >>> e['bar'] = 'foobar'\n\
    >>> e\n\
    <foo bar=\"foobar\"/>\n\
    >>> e.append('hello ')\n\
    >>> e.append(nodetree.orm.Element('baz'))\n\
    >>> e[0]\n\
    'hello '\n\
    >>> e[1]\n\
    <baz/>\n\0";

static ELEM_NAME_DOC: &[u8] = b"\
Element.name\n\
\n\
Get or set the element's tag name.\n\
\n\
    >>> import nodetree.orm\n\
    >>> e = nodetree.orm.Element('foo')\n\
    >>> e.name\n\
    'foo'\n\
    >>> e.name = 'bar'\n\
    >>> e\n\
    <bar/>\n\0";

static ELEM_APPEND_DOC: &[u8] = b"\
Element.append(node)\n\
\n\
Append a text string, Element, Comment, or ProcessingInstruction child.\n\
\n\
    >>> import nodetree.orm\n\
    >>> e = nodetree.orm.Element('foo')\n\
    >>> e.append(nodetree.orm.Comment(' start '))\n\
    >>> e.append('value')\n\
    >>> e\n\
    <foo><!-- start -->value</foo>\n\
    >>> e.append(123)\n\
    Traceback (most recent call last):\n\
        ...\n\
    TypeError: Unsupported XML type\n\0";

static ELEM_POP_DOC: &[u8] = b"\
Element.pop([index=-1])\n\
\n\
Remove and return a child node by index.\n\
\n\
    >>> import nodetree.orm\n\
    >>> e = nodetree.orm.Element('foo')\n\
    >>> e.append('a')\n\
    >>> e.append(nodetree.orm.Element('b'))\n\
    >>> e.pop(0)\n\
    'a'\n\
    >>> e.pop()\n\
    <b/>\n\
    >>> e.pop()\n\
    Traceback (most recent call last):\n\
        ...\n\
    IndexError: pop from empty Element\n\0";

/// Opaque element handle referencing a `NodeId` inside a shared `NodetreeDocInner`.
pub struct NodetreeElement {
    pub(crate) doc: Rc<RefCell<NodetreeDocInner>>,
    pub(crate) node: NodeId,
}

/// Returns a null-terminated pointer to the `Element` type docstring.
#[no_mangle]
pub extern "C" fn nodetree_elem_doc() -> *const c_char {
    ELEM_TYPE_DOC.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to the `Element.name` property docstring.
#[no_mangle]
pub extern "C" fn nodetree_elem_name_doc() -> *const c_char {
    ELEM_NAME_DOC.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to the `Element.append` docstring.
#[no_mangle]
pub extern "C" fn nodetree_elem_append_doc() -> *const c_char {
    ELEM_APPEND_DOC.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to the `Element.pop` docstring.
#[no_mangle]
pub extern "C" fn nodetree_elem_pop_doc() -> *const c_char {
    ELEM_POP_DOC.as_ptr().cast::<c_char>()
}

/// Allocates a standalone `NodetreeElement` with the given UTF-8 tag name.
/// Returns null on invalid UTF-8, invalid name, or allocation failure.
///
/// # Safety
/// `ptr` must point to `len` readable UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_new(ptr: *const u8, len: usize) -> *mut NodetreeElement {
    if ptr.is_null() || len == 0 {
        return ptr::null_mut();
    }
    let Ok(name) = str::from_utf8(slice::from_raw_parts(ptr, len)) else {
        return ptr::null_mut();
    };
    let Some(doc) = NodetreeDocInner::new_empty() else {
        return ptr::null_mut();
    };
    let node = {
        let mut inner = doc.borrow_mut();
        match inner.doc_mut().new_element(name) {
            Ok(id) => id,
            Err(_) => return ptr::null_mut(),
        }
    };
    Box::into_raw(Box::new(NodetreeElement { doc, node }))
}

/// Frees a `NodetreeElement`.
///
/// # Safety
/// `elem` must be null or a valid pointer returned by `nodetree_elem_new`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_free(elem: *mut NodetreeElement) {
    if !elem.is_null() {
        drop(Box::from_raw(elem));
    }
}

/// Serializes the element subtree to XML. Returns an empty `NodetreeStr` on error.
///
/// # Safety
/// `elem` must be null or a valid pointer to a `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_to_xml(elem: *const NodetreeElement) -> NodetreeStr {
    let Some(elem) = elem.as_ref() else {
        return NodetreeStr::empty();
    };
    NodetreeDocInner::node_to_xml(&elem.doc, elem.node)
}

/// Returns the number of direct child nodes of the element.
///
/// # Safety
/// `elem` must be null or a valid pointer to a `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_len(elem: *const NodetreeElement) -> usize {
    let Some(elem) = elem.as_ref() else {
        return 0;
    };
    let inner = elem.doc.borrow();
    inner.doc().children(elem.node).count()
}

/// Returns the element's tag name.
///
/// # Safety
/// `elem` must be null or a valid pointer to a `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_name_get(elem: *const NodetreeElement) -> NodetreeStr {
    let Some(elem) = elem.as_ref() else {
        return NodetreeStr::empty();
    };
    let inner = elem.doc.borrow();
    let name = inner.doc().node_name(elem.node);
    NodetreeStr::from_string(String::from(name))
}

/// Renames the element. Returns `false` on invalid UTF-8 or error.
///
/// # Safety
/// `elem` must be a valid pointer to a `NodetreeElement`, and `ptr` must point
/// to `len` readable UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_name_set(
    elem: *mut NodetreeElement,
    ptr: *const u8,
    len: usize,
) -> bool {
    let Some(elem) = elem.as_mut() else {
        return false;
    };
    if ptr.is_null() || len == 0 {
        return false;
    }
    let Ok(name) = str::from_utf8(slice::from_raw_parts(ptr, len)) else {
        return false;
    };
    elem.doc.borrow_mut().doc_mut().rename(elem.node, name).is_ok()
}

/// Appends a UTF-8 text node to the element. Returns `false` on error.
///
/// # Safety
/// `elem` must be a valid pointer to a `NodetreeElement`, and if `len > 0`,
/// `ptr` must point to `len` readable UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_append_text(
    elem: *mut NodetreeElement,
    ptr: *const u8,
    len: usize,
) -> bool {
    let Some(elem) = elem.as_mut() else {
        return false;
    };
    let text = if len == 0 {
        ""
    } else if ptr.is_null() {
        return false;
    } else {
        let Ok(s) = str::from_utf8(slice::from_raw_parts(ptr, len)) else {
            return false;
        };
        s
    };
    let mut inner = elem.doc.borrow_mut();
    let text_id = inner.doc_mut().new_text(text);
    inner.doc_mut().append_child(elem.node, text_id).is_ok()
}

/// Appends a child `NodetreeElement` to this element. If the child belongs to a
/// different document, it is imported into this element's document and updated
/// to reference the imported node.
///
/// # Safety
/// `elem` and `child` must be valid pointers to `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_append_elem(
    elem: *mut NodetreeElement,
    child: *mut NodetreeElement,
) -> bool {
    let (Some(elem), Some(child)) = (elem.as_mut(), child.as_mut()) else {
        return false;
    };

    if Rc::ptr_eq(&elem.doc, &child.doc) {
        let mut inner = elem.doc.borrow_mut();
        let node = match inner.doc_mut().copy(child.node, true) {
            Ok(copied) => copied,
            Err(_) => return false,
        };
        return inner.doc_mut().append_child(elem.node, node).is_ok();
    }

    let imported = {
        let mut target = elem.doc.borrow_mut();
        let source = child.doc.borrow();
        match target.doc_mut().import(source.doc(), child.node, true) {
            Ok(id) => id,
            Err(_) => return false,
        }
    };

    if elem.doc.borrow_mut().doc_mut().append_child(elem.node, imported).is_err() {
        return false;
    }

    child.doc = Rc::clone(&elem.doc);
    child.node = imported;
    true
}

/// Gets an attribute on the element. Returns `NodetreeStr { ptr: null, .. }` if missing.
///
/// # Safety
/// `elem` must be a valid pointer to a `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_attr_get(
    elem: *const NodetreeElement,
    key_ptr: *const u8,
    key_len: usize,
) -> NodetreeStr {
    let Some(elem) = elem.as_ref() else {
        return NodetreeStr::empty();
    };
    if key_ptr.is_null() || key_len == 0 {
        return NodetreeStr::empty();
    }
    let Ok(key) = str::from_utf8(slice::from_raw_parts(key_ptr, key_len)) else {
        return NodetreeStr::empty();
    };
    elem.doc.borrow().attr_get(elem.node, key)
}

/// Sets an attribute on the element.
///
/// # Safety
/// `elem` must be a valid pointer to a `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_attr_set(
    elem: *mut NodetreeElement,
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
) -> bool {
    let Some(elem) = elem.as_mut() else {
        return false;
    };
    if key_ptr.is_null() || key_len == 0 {
        return false;
    }
    let Ok(key) = str::from_utf8(slice::from_raw_parts(key_ptr, key_len)) else {
        return false;
    };
    let val = if val_len == 0 || val_ptr.is_null() {
        ""
    } else {
        let Ok(s) = str::from_utf8(slice::from_raw_parts(val_ptr, val_len)) else {
            return false;
        };
        s
    };
    elem.doc.borrow_mut().attr_set(elem.node, key, val)
}

/// Removes an attribute from the element.
///
/// # Safety
/// `elem` must be a valid pointer to a `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_attr_del(
    elem: *mut NodetreeElement,
    key_ptr: *const u8,
    key_len: usize,
) -> bool {
    let Some(elem) = elem.as_mut() else {
        return false;
    };
    if key_ptr.is_null() || key_len == 0 {
        return false;
    }
    let Ok(key) = str::from_utf8(slice::from_raw_parts(key_ptr, key_len)) else {
        return false;
    };
    elem.doc.borrow_mut().attr_del(elem.node, key)
}

/// Returns `true` if the element has the named attribute.
///
/// # Safety
/// `elem` must be a valid pointer to a `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_attr_has(
    elem: *const NodetreeElement,
    key_ptr: *const u8,
    key_len: usize,
) -> bool {
    let Some(elem) = elem.as_ref() else {
        return false;
    };
    if key_ptr.is_null() || key_len == 0 {
        return false;
    }
    let Ok(key) = str::from_utf8(slice::from_raw_parts(key_ptr, key_len)) else {
        return false;
    };
    elem.doc.borrow().attr_has(elem.node, key)
}

unsafe extern "C" fn elem_new_cb(argc: usize, argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"Element() requires 1 string argument\0");
    }
    let Some(name) = (*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"Element() expects str or bytes\0");
    };
    let ptr = nodetree_elem_new(name.as_ptr(), name.len());
    if ptr.is_null() {
        return NodetreeResult::err(NodetreeErr::ValueError, b"invalid element name\0");
    }
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn elem_free_cb(handle: *mut c_void) {
    nodetree_elem_free(handle.cast::<NodetreeElement>());
}

unsafe extern "C" fn elem_str_cb(handle: *const c_void) -> NodetreeResult {
    let s = nodetree_elem_to_xml(handle.cast::<NodetreeElement>());
    NodetreeResult::ok(NodetreeVal::from_str(s))
}

unsafe extern "C" fn elem_len_cb(handle: *const c_void) -> isize {
    nodetree_elem_len(handle.cast::<NodetreeElement>()) as isize
}

unsafe extern "C" fn elem_contains_cb(
    handle: *const c_void,
    key: *const NodetreeVal,
) -> NodetreeResult {
    if key.is_null() {
        return NodetreeResult::ok(NodetreeVal::bool(false));
    }
    let Some(k) = (*key).as_utf8() else {
        return NodetreeResult::ok(NodetreeVal::bool(false));
    };
    let has = nodetree_elem_attr_has(handle.cast::<NodetreeElement>(), k.as_ptr(), k.len());
    NodetreeResult::ok(NodetreeVal::bool(has))
}

unsafe extern "C" fn elem_getitem_cb(
    handle: *const c_void,
    key: *const NodetreeVal,
) -> NodetreeResult {
    if key.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"invalid index\0");
    }
    let elem = handle.cast::<NodetreeElement>();
    match (*key).tag {
        NodetreeValTag::Int => child_to_result(nodetree_elem_child_get(elem, (*key).int_val)),
        NodetreeValTag::Str | NodetreeValTag::Bytes => {
            let Some(k) = (*key).as_utf8() else {
                return NodetreeResult::err(NodetreeErr::TypeError, b"attribute name must be UTF-8\0");
            };
            let val = nodetree_elem_attr_get(elem, k.as_ptr(), k.len());
            if val.ptr.is_null() {
                return NodetreeResult::err(NodetreeErr::KeyError, b"attribute not found\0");
            }
            NodetreeResult::ok(NodetreeVal::from_str(val))
        }
        _ => NodetreeResult::err(NodetreeErr::TypeError, b"Element indices must be int or str\0"),
    }
}

unsafe extern "C" fn elem_setitem_cb(
    handle: *mut c_void,
    key: *const NodetreeVal,
    val: *const NodetreeVal,
) -> NodetreeResult {
    if key.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"invalid index\0");
    }
    let elem = handle.cast::<NodetreeElement>();
    match (*key).tag {
        NodetreeValTag::Int => {
            let idx = (*key).int_val;
            if val.is_null() {
                if !nodetree_elem_child_del(elem, idx) {
                    return NodetreeResult::err(
                        NodetreeErr::IndexError,
                        b"child index out of range\0",
                    );
                }
                return NodetreeResult::ok_none();
            }
            let v = &*val;
            let ok = match v.tag {
                NodetreeValTag::Str | NodetreeValTag::Bytes => {
                    let Some(s) = v.as_utf8() else {
                        return NodetreeResult::err(
                            NodetreeErr::TypeError,
                            b"child text must be UTF-8\0",
                        );
                    };
                    nodetree_elem_child_set_text(elem, idx, s.as_ptr(), s.len())
                }
                NodetreeValTag::Obj if v.type_def == &TYPE_DEF => {
                    nodetree_elem_child_set_elem(elem, idx, v.ptr.cast::<NodetreeElement>())
                }
                NodetreeValTag::Obj if v.type_def == &super::Comment::TYPE_DEF => {
                    nodetree_elem_child_set_comment(elem, idx, v.ptr.cast::<NodetreeComment>())
                }
                NodetreeValTag::Obj if v.type_def == &super::ProcessingInstruction::TYPE_DEF => {
                    nodetree_elem_child_set_pi(elem, idx, v.ptr.cast::<NodetreePI>())
                }
                _ => {
                    return NodetreeResult::err(NodetreeErr::TypeError, b"Unsupported XML type\0");
                }
            };
            if !ok {
                return NodetreeResult::err(NodetreeErr::IndexError, b"child index out of range\0");
            }
            NodetreeResult::ok_none()
        }
        NodetreeValTag::Str | NodetreeValTag::Bytes => {
            let Some(k) = (*key).as_utf8() else {
                return NodetreeResult::err(NodetreeErr::TypeError, b"attribute name must be UTF-8\0");
            };
            if val.is_null() {
                if !nodetree_elem_attr_del(elem, k.as_ptr(), k.len()) {
                    return NodetreeResult::err(NodetreeErr::KeyError, b"attribute not found\0");
                }
                return NodetreeResult::ok_none();
            }
            let Some(v_str) = (*val).as_utf8() else {
                return NodetreeResult::err(
                    NodetreeErr::TypeError,
                    b"attribute value must be str or bytes\0",
                );
            };
            if !nodetree_elem_attr_set(elem, k.as_ptr(), k.len(), v_str.as_ptr(), v_str.len()) {
                return NodetreeResult::err(NodetreeErr::ValueError, b"failed to set attribute\0");
            }
            NodetreeResult::ok_none()
        }
        _ => NodetreeResult::err(NodetreeErr::TypeError, b"Element indices must be int or str\0"),
    }
}

unsafe extern "C" fn elem_append_cb(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"append() takes 1 argument\0");
    }
    let elem = handle.cast::<NodetreeElement>();
    let item = &*argv;
    let ok = match item.tag {
        NodetreeValTag::Str | NodetreeValTag::Bytes => {
            let Some(s) = item.as_utf8() else {
                return NodetreeResult::err(NodetreeErr::TypeError, b"text must be UTF-8\0");
            };
            nodetree_elem_append_text(elem, s.as_ptr(), s.len())
        }
        NodetreeValTag::Obj if item.type_def == &TYPE_DEF => {
            nodetree_elem_append_elem(elem, item.ptr.cast::<NodetreeElement>())
        }
        NodetreeValTag::Obj if item.type_def == &super::Comment::TYPE_DEF => {
            nodetree_elem_append_comment(elem, item.ptr.cast::<NodetreeComment>())
        }
        NodetreeValTag::Obj if item.type_def == &super::ProcessingInstruction::TYPE_DEF => {
            nodetree_elem_append_pi(elem, item.ptr.cast::<NodetreePI>())
        }
        _ => return NodetreeResult::err(NodetreeErr::TypeError, b"Unsupported XML type\0"),
    };
    if !ok {
        return NodetreeResult::err(NodetreeErr::ValueError, b"failed to append child\0");
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn elem_pop_cb(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc > 1 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"pop() takes at most 1 argument\0");
    }
    let elem = handle.cast::<NodetreeElement>();
    if nodetree_elem_len(elem) == 0 {
        return NodetreeResult::err(NodetreeErr::IndexError, b"pop from empty Element\0");
    }
    let idx = if argc == 1 && !argv.is_null() {
        if (*argv).tag != NodetreeValTag::Int {
            return NodetreeResult::err(NodetreeErr::TypeError, b"pop() index must be int\0");
        }
        (*argv).int_val
    } else {
        -1
    };
    child_to_result(nodetree_elem_pop(elem, idx))
}

unsafe extern "C" fn elem_name_get_cb(handle: *const c_void) -> NodetreeResult {
    let s = nodetree_elem_name_get(handle.cast::<NodetreeElement>());
    NodetreeResult::ok(NodetreeVal::from_str(s))
}

unsafe extern "C" fn elem_name_set_cb(
    handle: *mut c_void,
    val: *const NodetreeVal,
) -> NodetreeResult {
    if val.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"cannot delete name property\0");
    }
    let Some(name) = (*val).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"name property must be a string\0");
    };
    if !nodetree_elem_name_set(handle.cast::<NodetreeElement>(), name.as_ptr(), name.len()) {
        return NodetreeResult::err(NodetreeErr::ValueError, b"invalid element name\0");
    }
    NodetreeResult::ok_none()
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef {
        name: b"append\0".as_ptr().cast::<c_char>(),
        doc: ELEM_APPEND_DOC.as_ptr().cast::<c_char>(),
        func: Some(elem_append_cb),
    },
    NodetreeMethodDef {
        name: b"pop\0".as_ptr().cast::<c_char>(),
        doc: ELEM_POP_DOC.as_ptr().cast::<c_char>(),
        func: Some(elem_pop_cb),
    },
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef {
        name: b"name\0".as_ptr().cast::<c_char>(),
        doc: ELEM_NAME_DOC.as_ptr().cast::<c_char>(),
        get: Some(elem_name_get_cb),
        set: Some(elem_name_set_cb),
    },
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.orm.Element`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"Element\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.orm.Element\0".as_ptr().cast::<c_char>(),
    doc: ELEM_TYPE_DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(elem_new_cb),
    free_fn: Some(elem_free_cb),
    str_fn: Some(elem_str_cb),
    len_fn: Some(elem_len_cb),
    contains_fn: Some(elem_contains_cb),
    getitem_fn: Some(elem_getitem_cb),
    setitem_fn: Some(elem_setitem_cb),
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
};
