use core::ffi::c_char;

use crate::ffi::{NodetreeMethodDef, NodetreeModuleDef, NodetreeModulePtr, NodetreeTypePtr};

static SAX_DOC: &[u8] = b"\
Layer 1 streaming event interface (SAX) for XML and EXI.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.__name__\n\
    'nodetree.sax'\n\0";

static METHODS: &[NodetreeMethodDef] = &[NodetreeMethodDef::SENTINEL];
static TYPES: &[NodetreeTypePtr] = &[NodetreeTypePtr::NULL];
static SUBMODULES: &[NodetreeModulePtr] = &[NodetreeModulePtr::NULL];

/// Descriptor for the `nodetree.sax` submodule.
pub static MODULE: NodetreeModuleDef = NodetreeModuleDef {
    name: b"sax\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax\0".as_ptr().cast::<c_char>(),
    doc: SAX_DOC.as_ptr().cast::<c_char>(),
    methods: METHODS.as_ptr(),
    types: TYPES.as_ptr(),
    submodules: SUBMODULES.as_ptr(),
};

/// Returns a null-terminated pointer to the static nodetree.sax module docstring.
#[no_mangle]
pub extern "C" fn nodetree_sax_doc() -> *const c_char {
    SAX_DOC.as_ptr().cast::<c_char>()
}
