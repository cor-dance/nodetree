#![no_std]

#[cfg(feature = "std")]
extern crate std;

use core::ffi::c_char;

include!(concat!(env!("OUT_DIR"), "/compiled_schemas.rs"));

static VERSION: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

/// Returns a null-terminated pointer to the static nodetree version string.
#[no_mangle]
pub extern "C" fn nodetree_version() -> *const c_char {
    VERSION.as_ptr().cast::<c_char>()
}

#[cfg(all(not(feature = "std"), not(test)))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
