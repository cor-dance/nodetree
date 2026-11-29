use core::ffi::c_char;

use crate::ffi::{
    NodetreeConstDef, NodetreeMethodDef, NodetreeModuleDef, NodetreeModulePtr, NodetreeTypePtr,
};

static DOM_DOC: &[u8] = b"\
Layer 2 document tree interface (DOM) for XML and EXI.\n\
\n\
    >>> import nodetree.dom\n\
    >>> nodetree.dom.__name__\n\
    'nodetree.dom'\n\0";

static METHODS: &[NodetreeMethodDef] = &[NodetreeMethodDef::SENTINEL];
static TYPES: &[NodetreeTypePtr] = &[NodetreeTypePtr::NULL];
static SUBMODULES: &[NodetreeModulePtr] = &[NodetreeModulePtr::NULL];
static CONSTANTS: &[NodetreeConstDef] = &[NodetreeConstDef::SENTINEL];

/// Descriptor for the `nodetree.dom` submodule.
pub static MODULE: NodetreeModuleDef = NodetreeModuleDef {
    name: b"dom\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom\0".as_ptr().cast::<c_char>(),
    doc: DOM_DOC.as_ptr().cast::<c_char>(),
    methods: METHODS.as_ptr(),
    types: TYPES.as_ptr(),
    submodules: SUBMODULES.as_ptr(),
    constants: CONSTANTS.as_ptr(),
};

/// Returns a null-terminated pointer to the static nodetree.dom module docstring.
#[no_mangle]
pub extern "C" fn nodetree_dom_doc() -> *const c_char {
    DOM_DOC.as_ptr().cast::<c_char>()
}
