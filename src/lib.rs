#![no_std]

extern crate alloc;

#[cfg(feature = "std")]
extern crate std;

mod __init__;
pub mod dom;
pub mod ffi;
pub mod orm;
pub mod sax;

pub use __init__::{
    nodetree_credits, nodetree_doc, nodetree_dom_doc, nodetree_orm_doc, nodetree_root_module,
    nodetree_sax_doc, nodetree_version,
};
pub use orm::*;

include!(concat!(env!("OUT_DIR"), "/compiled_schemas.rs"));

#[cfg(all(not(feature = "std"), not(test)))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
