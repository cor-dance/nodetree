//! nodetree: a Pythonic XML and EXI ORM.
//!
//! Python objects (`Document`, `Element`, `Comment`, `ProcessingInstruction`) bind
//! directly to an `exi::dom` tree. Parsing, serialization and grammars all come from
//! the `exi` crate through Rust; nodetree does not depend on any Python binding of
//! `exi`. The CPython and MicroPython adapters in `cpython/` and `micropython/` read
//! the `#[repr(C)]` tables in [`ffi`] to build the single `nodetree` module.

#![no_std]

extern crate alloc;

#[cfg(feature = "std")]
extern crate std;

mod __init__;
#[cfg(not(feature = "std"))]
mod allocator;
#[allow(non_snake_case)]
pub mod Comment;
#[allow(non_snake_case)]
pub mod Document;
#[allow(non_snake_case)]
pub mod Element;
#[allow(non_snake_case)]
pub mod ProcessingInstruction;
pub mod ffi;
pub mod node;

pub use __init__::{nodetree_credits, nodetree_doc, nodetree_root_module, nodetree_version};
pub use Comment::{
    nodetree_comment_doc, nodetree_comment_free, nodetree_comment_new, nodetree_comment_to_xml,
    NodetreeComment,
};
pub use Document::{
    nodetree_doc_append_doc, nodetree_doc_attr_del, nodetree_doc_attr_get, nodetree_doc_attr_has,
    nodetree_doc_attr_set, nodetree_doc_doc, nodetree_doc_end_input, nodetree_doc_feed,
    nodetree_doc_feed_doc, nodetree_doc_free, nodetree_doc_has_root, nodetree_doc_is_streaming,
    nodetree_doc_len, nodetree_doc_new, nodetree_doc_new_stream, nodetree_doc_parse_xml,
    nodetree_doc_pop_doc, nodetree_doc_root_doc, nodetree_doc_to_xml, nodetree_str_free,
    NodetreeDoc, NodetreeStr,
};
pub use Element::{
    nodetree_elem_append_doc, nodetree_elem_append_elem, nodetree_elem_append_text,
    nodetree_elem_attr_del, nodetree_elem_attr_get, nodetree_elem_attr_has, nodetree_elem_attr_set,
    nodetree_elem_doc, nodetree_elem_free, nodetree_elem_len, nodetree_elem_name_doc,
    nodetree_elem_name_get, nodetree_elem_name_set, nodetree_elem_new, nodetree_elem_pop_doc,
    nodetree_elem_to_xml, NodetreeElement,
};
pub use ProcessingInstruction::{
    nodetree_pi_content_doc, nodetree_pi_content_get, nodetree_pi_content_set, nodetree_pi_doc,
    nodetree_pi_free, nodetree_pi_name_doc, nodetree_pi_name_get, nodetree_pi_name_set,
    nodetree_pi_new, nodetree_pi_to_xml, NodetreePI,
};
pub use node::{
    nodetree_doc_append_comment, nodetree_doc_append_elem, nodetree_doc_append_pi,
    nodetree_doc_child_del, nodetree_doc_child_get, nodetree_doc_child_set_comment,
    nodetree_doc_child_set_elem, nodetree_doc_child_set_pi, nodetree_doc_has_elem,
    nodetree_doc_pop, nodetree_doc_root_get, nodetree_doc_root_set, nodetree_elem_append_comment,
    nodetree_elem_append_pi, nodetree_elem_child_del, nodetree_elem_child_get,
    nodetree_elem_child_set_comment, nodetree_elem_child_set_elem, nodetree_elem_child_set_pi,
    nodetree_elem_child_set_text, nodetree_elem_pop, NodetreeChild, NodetreeNodeKind,
};

/// Returns the bytes nodetree holds on the C heap, or 0 in `std` builds.
///
/// Only `no_std` builds count: there Rust allocates through `malloc`
/// (`src/allocator.rs`). The MicroPython adapter runs `gc_collect()` when
/// this grows, because MicroPython's collector cannot see the C heap.
#[no_mangle]
pub extern "C" fn nodetree_heap_used() -> usize {
    #[cfg(not(feature = "std"))]
    let used = allocator::used();
    #[cfg(feature = "std")]
    let used = 0;
    used
}

include!(concat!(env!("OUT_DIR"), "/compiled_schemas.rs"));

/// Without `std`, a panic calls the C library's `abort()`. On ESP-IDF that
/// prints a backtrace and resets the chip, which is easier to diagnose
/// than a core that silently spins.
#[cfg(all(not(feature = "std"), not(test)))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    extern "C" {
        fn abort() -> !;
    }
    unsafe { abort() }
}
