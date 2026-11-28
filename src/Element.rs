use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;
use core::ffi::c_char;
use core::ptr;
use core::slice;
use core::str;

use exi::dom::NodeId;

use crate::Document::{NodetreeDocInner, NodetreeStr};

static ELEM_TYPE_DOC: &[u8] = b"\
Element(name)\n\
\n\
Objects of this type represent an XML element containing zero or more\n\
child nodes which can be managed like a Python list.\0";

static ELEM_NAME_DOC: &[u8] = b"Element tag name.\0";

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
