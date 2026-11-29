use alloc::boxed::Box;
use alloc::rc::Rc;
use core::cell::RefCell;
use core::ffi::c_void;
use core::ptr;
use core::slice;
use core::str;

use exi::dom::{NodeId, NodeKind};

use crate::ffi::{NodetreeErr, NodetreeResult, NodetreeVal};

use super::Comment::NodetreeComment;
use super::Document::{NodetreeDoc, NodetreeDocInner, NodetreeStr};
use super::Element::NodetreeElement;
use super::ProcessingInstruction::NodetreePI;

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum NodetreeNodeKind {
    Missing = 0,
    Element = 1,
    Comment = 2,
    ProcessingInstruction = 3,
    Text = 4,
}

#[repr(C)]
pub struct NodetreeChild {
    pub kind: NodetreeNodeKind,
    pub ptr: *mut c_void,
    pub text: NodetreeStr,
}

impl NodetreeChild {
    fn missing() -> Self {
        Self {
            kind: NodetreeNodeKind::Missing,
            ptr: ptr::null_mut(),
            text: NodetreeStr::empty(),
        }
    }
}

fn child_at(inner: &NodetreeDocInner, parent: NodeId, index: isize) -> Option<NodeId> {
    let doc = inner.doc();
    let count = doc.children(parent).count();
    let pos = if index < 0 {
        let abs = index.checked_neg()? as usize;
        count.checked_sub(abs)?
    } else {
        let u = index as usize;
        if u >= count {
            return None;
        }
        u
    };
    doc.children(parent).nth(pos)
}

fn wrap_node(doc: &Rc<RefCell<NodetreeDocInner>>, id: NodeId) -> NodetreeChild {
    let inner = doc.borrow();
    match inner.doc().kind(id) {
        NodeKind::Element => {
            let boxed = Box::new(NodetreeElement {
                doc: Rc::clone(doc),
                node: id,
            });
            NodetreeChild {
                kind: NodetreeNodeKind::Element,
                ptr: Box::into_raw(boxed).cast::<c_void>(),
                text: NodetreeStr::empty(),
            }
        }
        NodeKind::Comment => {
            let boxed = Box::new(NodetreeComment {
                doc: Rc::clone(doc),
                node: id,
            });
            NodetreeChild {
                kind: NodetreeNodeKind::Comment,
                ptr: Box::into_raw(boxed).cast::<c_void>(),
                text: NodetreeStr::empty(),
            }
        }
        NodeKind::ProcessingInstruction => {
            let boxed = Box::new(NodetreePI {
                doc: Rc::clone(doc),
                node: id,
            });
            NodetreeChild {
                kind: NodetreeNodeKind::ProcessingInstruction,
                ptr: Box::into_raw(boxed).cast::<c_void>(),
                text: NodetreeStr::empty(),
            }
        }
        NodeKind::Text => {
            let content = inner.doc().content(id);
            NodetreeChild {
                kind: NodetreeNodeKind::Text,
                ptr: ptr::null_mut(),
                text: NodetreeStr::from_string(content),
            }
        }
        _ => NodetreeChild::missing(),
    }
}

fn get_child(doc: &Rc<RefCell<NodetreeDocInner>>, parent: NodeId, index: isize) -> NodetreeChild {
    let id = {
        let inner = doc.borrow();
        child_at(&inner, parent, index)
    };
    match id {
        Some(id) => wrap_node(doc, id),
        None => NodetreeChild::missing(),
    }
}

fn del_child(doc: &Rc<RefCell<NodetreeDocInner>>, parent: NodeId, index: isize) -> bool {
    let mut inner = doc.borrow_mut();
    let Some(id) = child_at(&inner, parent, index) else {
        return false;
    };
    inner.doc_mut().remove(id);
    true
}

fn import_or_copy(
    target_doc: &Rc<RefCell<NodetreeDocInner>>,
    src_doc: &Rc<RefCell<NodetreeDocInner>>,
    src_node: NodeId,
) -> Option<NodeId> {
    if Rc::ptr_eq(target_doc, src_doc) {
        target_doc.borrow_mut().doc_mut().copy(src_node, true).ok()
    } else {
        let mut target = target_doc.borrow_mut();
        let source = src_doc.borrow();
        target.doc_mut().import(source.doc(), src_node, true).ok()
    }
}

fn pop_child(doc: &Rc<RefCell<NodetreeDocInner>>, parent: NodeId, index: isize) -> NodetreeChild {
    let (id, kind) = {
        let inner = doc.borrow();
        let Some(id) = child_at(&inner, parent, index) else {
            return NodetreeChild::missing();
        };
        (id, inner.doc().kind(id))
    };

    if kind == NodeKind::Text {
        let text = {
            let mut inner = doc.borrow_mut();
            let s = inner.doc().content(id);
            inner.doc_mut().remove(id);
            s
        };
        return NodetreeChild {
            kind: NodetreeNodeKind::Text,
            ptr: ptr::null_mut(),
            text: NodetreeStr::from_string(text),
        };
    }

    let Some(detached_doc) = NodetreeDocInner::new_empty() else {
        return NodetreeChild::missing();
    };
    let imported = {
        let mut target = detached_doc.borrow_mut();
        let source = doc.borrow();
        match target.doc_mut().import(source.doc(), id, true) {
            Ok(new_id) => new_id,
            Err(_) => return NodetreeChild::missing(),
        }
    };

    doc.borrow_mut().doc_mut().remove(id);
    wrap_node(&detached_doc, imported)
}

fn replace_with_node(
    target_doc: &Rc<RefCell<NodetreeDocInner>>,
    parent: NodeId,
    index: isize,
    src_doc: &Rc<RefCell<NodetreeDocInner>>,
    src_node: NodeId,
    is_doc_root_check: bool,
) -> i32 {
    let old_id = {
        let inner = target_doc.borrow();
        let Some(id) = child_at(&inner, parent, index) else {
            return -1;
        };
        if is_doc_root_check {
            if let Some(root) = inner.doc().root() {
                if root != id {
                    return -2;
                }
            }
        }
        id
    };

    let Some(new_id) = import_or_copy(target_doc, src_doc, src_node) else {
        return -1;
    };

    if target_doc.borrow_mut().doc_mut().replace(old_id, new_id).is_err() {
        return -1;
    }
    0
}

fn append_node(
    target_doc: &Rc<RefCell<NodetreeDocInner>>,
    parent: NodeId,
    src_doc: &Rc<RefCell<NodetreeDocInner>>,
    src_node: NodeId,
) -> bool {
    let Some(new_id) = import_or_copy(target_doc, src_doc, src_node) else {
        return false;
    };
    target_doc
        .borrow_mut()
        .doc_mut()
        .append_child(parent, new_id)
        .is_ok()
}

/* ---- Document child indexing ---- */

/// Gets a child of `doc` by index (supports negative indices).
///
/// # Safety
/// `doc` must be a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_child_get(
    doc: *const NodetreeDoc,
    index: isize,
) -> NodetreeChild {
    let Some(doc) = doc.as_ref() else {
        return NodetreeChild::missing();
    };
    let parent = doc.0.borrow().doc().document_node();
    get_child(&doc.0, parent, index)
}

/// Deletes a child of `doc` by index. Returns `false` if out of range.
///
/// # Safety
/// `doc` must be a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_child_del(doc: *mut NodetreeDoc, index: isize) -> bool {
    let Some(doc) = doc.as_mut() else {
        return false;
    };
    let parent = doc.0.borrow().doc().document_node();
    del_child(&doc.0, parent, index)
}

/// Replaces a child of `doc` at `index` with an `Element`.
/// Returns `0` on success, `-1` on index error, `-2` if `doc` already has a root at another index.
///
/// # Safety
/// `doc` and `child` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_child_set_elem(
    doc: *mut NodetreeDoc,
    index: isize,
    child: *const NodetreeElement,
) -> i32 {
    let (Some(doc), Some(child)) = (doc.as_mut(), child.as_ref()) else {
        return -1;
    };
    let parent = doc.0.borrow().doc().document_node();
    replace_with_node(&doc.0, parent, index, &child.doc, child.node, true)
}

/// Replaces a child of `doc` at `index` with a `Comment`.
///
/// # Safety
/// `doc` and `child` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_child_set_comment(
    doc: *mut NodetreeDoc,
    index: isize,
    child: *const NodetreeComment,
) -> bool {
    let (Some(doc), Some(child)) = (doc.as_mut(), child.as_ref()) else {
        return false;
    };
    let parent = doc.0.borrow().doc().document_node();
    replace_with_node(&doc.0, parent, index, &child.doc, child.node, false) == 0
}

/// Replaces a child of `doc` at `index` with a `ProcessingInstruction`.
///
/// # Safety
/// `doc` and `child` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_child_set_pi(
    doc: *mut NodetreeDoc,
    index: isize,
    child: *const NodetreePI,
) -> bool {
    let (Some(doc), Some(child)) = (doc.as_mut(), child.as_ref()) else {
        return false;
    };
    let parent = doc.0.borrow().doc().document_node();
    replace_with_node(&doc.0, parent, index, &child.doc, child.node, false) == 0
}

/* ---- Element child indexing ---- */

/// Gets a child of `elem` by index (supports negative indices).
///
/// # Safety
/// `elem` must be a valid pointer to a `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_child_get(
    elem: *const NodetreeElement,
    index: isize,
) -> NodetreeChild {
    let Some(elem) = elem.as_ref() else {
        return NodetreeChild::missing();
    };
    get_child(&elem.doc, elem.node, index)
}

/// Deletes a child of `elem` by index. Returns `false` if out of range.
///
/// # Safety
/// `elem` must be a valid pointer to a `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_child_del(elem: *mut NodetreeElement, index: isize) -> bool {
    let Some(elem) = elem.as_mut() else {
        return false;
    };
    del_child(&elem.doc, elem.node, index)
}

/// Replaces a child of `elem` at `index` with a UTF-8 text node.
///
/// # Safety
/// `elem` must be a valid pointer to a `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_child_set_text(
    elem: *mut NodetreeElement,
    index: isize,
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
    let Some(old_id) = child_at(&inner, elem.node, index) else {
        return false;
    };
    let new_id = inner.doc_mut().new_text(text);
    inner.doc_mut().replace(old_id, new_id).is_ok()
}

/// Replaces a child of `elem` at `index` with an `Element`.
///
/// # Safety
/// `elem` and `child` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_child_set_elem(
    elem: *mut NodetreeElement,
    index: isize,
    child: *const NodetreeElement,
) -> bool {
    let (Some(elem), Some(child)) = (elem.as_mut(), child.as_ref()) else {
        return false;
    };
    replace_with_node(&elem.doc, elem.node, index, &child.doc, child.node, false) == 0
}

/// Replaces a child of `elem` at `index` with a `Comment`.
///
/// # Safety
/// `elem` and `child` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_child_set_comment(
    elem: *mut NodetreeElement,
    index: isize,
    child: *const NodetreeComment,
) -> bool {
    let (Some(elem), Some(child)) = (elem.as_mut(), child.as_ref()) else {
        return false;
    };
    replace_with_node(&elem.doc, elem.node, index, &child.doc, child.node, false) == 0
}

/// Replaces a child of `elem` at `index` with a `ProcessingInstruction`.
///
/// # Safety
/// `elem` and `child` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_child_set_pi(
    elem: *mut NodetreeElement,
    index: isize,
    child: *const NodetreePI,
) -> bool {
    let (Some(elem), Some(child)) = (elem.as_mut(), child.as_ref()) else {
        return false;
    };
    replace_with_node(&elem.doc, elem.node, index, &child.doc, child.node, false) == 0
}

/* ---- Document root, append, pop, contains ---- */

/// Returns the document's root `NodetreeElement`, or null if none.
///
/// # Safety
/// `doc` must be a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_root_get(doc: *const NodetreeDoc) -> *mut NodetreeElement {
    let Some(doc) = doc.as_ref() else {
        return ptr::null_mut();
    };
    let Some(root) = doc.0.borrow().doc().root() else {
        return ptr::null_mut();
    };
    Box::into_raw(Box::new(NodetreeElement {
        doc: Rc::clone(&doc.0),
        node: root,
    }))
}

/// Sets or clears (`elem == null`) the document's root element.
///
/// # Safety
/// `doc` must be a valid pointer to a `NodetreeDoc`, and `elem` must be null or valid.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_root_set(
    doc: *mut NodetreeDoc,
    elem: *const NodetreeElement,
) -> bool {
    let Some(doc) = doc.as_mut() else {
        return false;
    };
    let Some(elem) = elem.as_ref() else {
        let mut inner = doc.0.borrow_mut();
        if let Some(old) = inner.doc().root() {
            inner.doc_mut().remove(old);
        }
        return true;
    };

    let Some(new_root) = import_or_copy(&doc.0, &elem.doc, elem.node) else {
        return false;
    };
    let mut inner = doc.0.borrow_mut();
    match inner.doc_mut().set_root(new_root) {
        Ok(Some(old_root)) => {
            inner.doc_mut().remove(old_root);
            true
        }
        Ok(None) => true,
        Err(_) => false,
    }
}

/// Appends an `Element` to `doc`. Returns `0` on success, `-2` if `doc` already
/// has a root element, or `-1` on error.
///
/// # Safety
/// `doc` and `child` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_append_elem(
    doc: *mut NodetreeDoc,
    child: *const NodetreeElement,
) -> i32 {
    let (Some(doc), Some(child)) = (doc.as_mut(), child.as_ref()) else {
        return -1;
    };
    if doc.0.borrow().doc().root().is_some() {
        return -2;
    }
    if nodetree_doc_root_set(doc, child) {
        0
    } else {
        -1
    }
}

/// Appends a `Comment` to `doc`.
///
/// # Safety
/// `doc` and `child` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_append_comment(
    doc: *mut NodetreeDoc,
    child: *const NodetreeComment,
) -> bool {
    let (Some(doc), Some(child)) = (doc.as_mut(), child.as_ref()) else {
        return false;
    };
    let parent = doc.0.borrow().doc().document_node();
    append_node(&doc.0, parent, &child.doc, child.node)
}

/// Appends a `ProcessingInstruction` to `doc`.
///
/// # Safety
/// `doc` and `child` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_append_pi(
    doc: *mut NodetreeDoc,
    child: *const NodetreePI,
) -> bool {
    let (Some(doc), Some(child)) = (doc.as_mut(), child.as_ref()) else {
        return false;
    };
    let parent = doc.0.borrow().doc().document_node();
    append_node(&doc.0, parent, &child.doc, child.node)
}

/// Pops a child of `doc` by index.
///
/// # Safety
/// `doc` must be a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_pop(doc: *mut NodetreeDoc, index: isize) -> NodetreeChild {
    let Some(doc) = doc.as_mut() else {
        return NodetreeChild::missing();
    };
    let parent = doc.0.borrow().doc().document_node();
    pop_child(&doc.0, parent, index)
}

/// Returns `true` if `elem` is the root element of `doc`.
///
/// # Safety
/// `doc` and `elem` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_has_elem(
    doc: *const NodetreeDoc,
    elem: *const NodetreeElement,
) -> bool {
    let (Some(doc), Some(elem)) = (doc.as_ref(), elem.as_ref()) else {
        return false;
    };
    if !Rc::ptr_eq(&doc.0, &elem.doc) {
        return false;
    }
    doc.0.borrow().doc().root() == Some(elem.node)
}

/* ---- Element append Comment/PI and pop ---- */

/// Appends a `Comment` to `elem`.
///
/// # Safety
/// `elem` and `child` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_append_comment(
    elem: *mut NodetreeElement,
    child: *const NodetreeComment,
) -> bool {
    let (Some(elem), Some(child)) = (elem.as_mut(), child.as_ref()) else {
        return false;
    };
    append_node(&elem.doc, elem.node, &child.doc, child.node)
}

/// Appends a `ProcessingInstruction` to `elem`.
///
/// # Safety
/// `elem` and `child` must be valid pointers.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_append_pi(
    elem: *mut NodetreeElement,
    child: *const NodetreePI,
) -> bool {
    let (Some(elem), Some(child)) = (elem.as_mut(), child.as_ref()) else {
        return false;
    };
    append_node(&elem.doc, elem.node, &child.doc, child.node)
}

/// Pops a child of `elem` by index.
///
/// # Safety
/// `elem` must be a valid pointer to a `NodetreeElement`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_elem_pop(
    elem: *mut NodetreeElement,
    index: isize,
) -> NodetreeChild {
    let Some(elem) = elem.as_mut() else {
        return NodetreeChild::missing();
    };
    pop_child(&elem.doc, elem.node, index)
}

/// Converts a [`NodetreeChild`] into a [`NodetreeResult`] for descriptor callbacks.
pub(crate) fn child_to_result(child: NodetreeChild) -> NodetreeResult {
    match child.kind {
        NodetreeNodeKind::Element => {
            NodetreeResult::ok(NodetreeVal::obj(child.ptr, &super::Element::TYPE_DEF))
        }
        NodetreeNodeKind::Comment => {
            NodetreeResult::ok(NodetreeVal::obj(child.ptr, &super::Comment::TYPE_DEF))
        }
        NodetreeNodeKind::ProcessingInstruction => NodetreeResult::ok(NodetreeVal::obj(
            child.ptr,
            &super::ProcessingInstruction::TYPE_DEF,
        )),
        NodetreeNodeKind::Text => NodetreeResult::ok(NodetreeVal::from_str(child.text)),
        NodetreeNodeKind::Missing => {
            NodetreeResult::err(NodetreeErr::IndexError, b"child index out of range\0")
        }
    }
}
