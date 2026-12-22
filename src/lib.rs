//! nodetree: a Pythonic XML and EXI ORM.
//!
//! Python objects (`Document`, `Element`, `Comment`, `ProcessingInstruction`) bind
//! directly to an `exi::dom` tree. Parsing, serialization, schemas and grammars all
//! come from the `exi` crate through Rust, and XPath, XSLT and XQuery from `exege`,
//! which runs on the same tree; nodetree does not depend on any Python binding of
//! either. The CPython and MicroPython adapters in `cpython/` and `micropython/` read
//! the `#[repr(C)]` tables in [`ffi`] to build the single `nodetree` module.

#![no_std]

extern crate alloc;

#[cfg(feature = "std")]
extern crate std;

#[allow(non_snake_case)]
pub mod Comment;
#[allow(non_snake_case)]
pub mod Declaration;
#[allow(non_snake_case)]
pub mod Document;
#[allow(non_snake_case)]
pub mod Element;
#[allow(non_snake_case)]
pub mod Grammar;
#[allow(non_snake_case)]
pub mod Namespace;
#[allow(non_snake_case)]
pub mod ProcessingInstruction;
#[allow(non_snake_case)]
pub mod Schema;
#[cfg(feature = "query")]
#[allow(non_snake_case)]
pub mod XPath;
#[cfg(feature = "query")]
#[allow(non_snake_case)]
pub mod XQuery;
#[cfg(feature = "query")]
#[allow(non_snake_case)]
pub mod XSLT;
mod __init__;
#[cfg(not(feature = "std"))]
mod allocator;
pub mod ffi;
pub mod node;
mod stream;
#[cfg(feature = "query")]
mod value;
mod xsd;

pub use __init__::{nodetree_credits, nodetree_doc, nodetree_root_module, nodetree_version};
pub use ffi::{nodetree_array_free, nodetree_str_free};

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
