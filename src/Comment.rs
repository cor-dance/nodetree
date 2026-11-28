use alloc::boxed::Box;
use alloc::rc::Rc;
use core::cell::RefCell;
use core::ffi::c_char;
use core::ptr;
use core::slice;
use core::str;

use exi::dom::NodeId;

use crate::Document::{NodetreeDocInner, NodetreeStr};

static COMMENT_TYPE_DOC: &[u8] = b"\
Comment(comment)\n\
\n\
Comment nodes contain information useful to a human reading an XML\n\
document but are not generally intended for processing.\n\
\n\
    >>> import nodetree\n\
    >>> c = nodetree.Comment(' Template by Peter ')\n\
    >>> c\n\
    <!-- Template by Peter -->\n\
    >>> str(c)\n\
    '<!-- Template by Peter -->'\n\0";

/// Opaque comment handle referencing a `NodeId` inside a shared `NodetreeDocInner`.
pub struct NodetreeComment {
    pub(crate) doc: Rc<RefCell<NodetreeDocInner>>,
    pub(crate) node: NodeId,
}

/// Returns a null-terminated pointer to the `Comment` type docstring.
#[no_mangle]
pub extern "C" fn nodetree_comment_doc() -> *const c_char {
    COMMENT_TYPE_DOC.as_ptr().cast::<c_char>()
}

/// Allocates a standalone `NodetreeComment` with the given UTF-8 text.
///
/// # Safety
/// If `len > 0`, `ptr` must point to `len` readable UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn nodetree_comment_new(
    ptr: *const u8,
    len: usize,
) -> *mut NodetreeComment {
    let text = if len == 0 {
        ""
    } else if ptr.is_null() {
        return ptr::null_mut();
    } else {
        let Ok(s) = str::from_utf8(slice::from_raw_parts(ptr, len)) else {
            return ptr::null_mut();
        };
        s
    };

    let Some(doc) = NodetreeDocInner::new_empty() else {
        return ptr::null_mut();
    };
    let node = doc.borrow_mut().doc_mut().new_comment(text);
    Box::into_raw(Box::new(NodetreeComment { doc, node }))
}

/// Frees a `NodetreeComment`.
///
/// # Safety
/// `comment` must be null or a valid pointer returned by `nodetree_comment_new`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_comment_free(comment: *mut NodetreeComment) {
    if !comment.is_null() {
        drop(Box::from_raw(comment));
    }
}

/// Serializes the comment node to XML.
///
/// # Safety
/// `comment` must be null or a valid pointer to a `NodetreeComment`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_comment_to_xml(comment: *const NodetreeComment) -> NodetreeStr {
    let Some(comment) = comment.as_ref() else {
        return NodetreeStr::empty();
    };
    NodetreeDocInner::node_to_xml(&comment.doc, comment.node)
}
