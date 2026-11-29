use core::ffi::c_char;

pub use crate::dom::nodetree_dom_doc;
use crate::ffi::{
    NodetreeConstDef, NodetreeMethodDef, NodetreeModuleDef, NodetreeModulePtr, NodetreeTypePtr,
};
pub use crate::orm::nodetree_orm_doc;
pub use crate::sax::nodetree_sax_doc;

static VERSION: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

static DOC: &[u8] = b"\
nodetree is an extension package for working with XML and EXI in Python.\n\
\n\
Namespaces:\n\
    nodetree.sax -- Layer 1 streaming event interface\n\
    nodetree.dom -- Layer 2 document tree interface\n\
    nodetree.orm -- Layer 3 Pythonic XML/EXI ORM\n\
\n\
    >>> import nodetree\n\
    >>> doc = nodetree.orm.Document('<article><p>Hello <b>World</b></p></article>')\n\
    >>> doc.root[0][1]\n\
    <b>World</b>\n\
    >>> e = nodetree.orm.Element('item')\n\
    >>> e['id'] = '42'\n\
    >>> e\n\
    <item id=\"42\"/>\n\0";

static CREDITS: &[u8] = b"\
Copyright (C) 2010-2026 Arc Riley\n\
\n\
This program is free software: you can redistribute it and/or modify\n\
it under the terms of the GNU Affero General Public License as published\n\
by the Free Software Foundation, either version 3 of the License, or\n\
(at your option) any later version.\n\
\n\
This program is distributed in the hope that it will be useful,\n\
but WITHOUT ANY WARRANTY; without even the implied warranty of\n\
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the\n\
GNU Affero General Public License for more details.\n\
\n\
You should have received a copy of the GNU Affero General Public License\n\
along with this program.  If not, see <https://www.gnu.org/licenses/>.\n\0";

/// Returns a null-terminated pointer to the static nodetree version string.
#[no_mangle]
pub extern "C" fn nodetree_version() -> *const c_char {
    VERSION.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to the static nodetree package docstring.
#[no_mangle]
pub extern "C" fn nodetree_doc() -> *const c_char {
    DOC.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to the static nodetree credits string.
#[no_mangle]
pub extern "C" fn nodetree_credits() -> *const c_char {
    CREDITS.as_ptr().cast::<c_char>()
}

static METHODS: &[NodetreeMethodDef] = &[NodetreeMethodDef::SENTINEL];
static TYPES: &[NodetreeTypePtr] = &[NodetreeTypePtr::NULL];
static SUBMODULES: &[NodetreeModulePtr] = &[
    NodetreeModulePtr(&crate::sax::MODULE),
    NodetreeModulePtr(&crate::dom::MODULE),
    NodetreeModulePtr(&crate::orm::MODULE),
    NodetreeModulePtr::NULL,
];
static CONSTANTS: &[NodetreeConstDef] = &[NodetreeConstDef::SENTINEL];

/// Root `nodetree` module descriptor.
pub static MODULE: NodetreeModuleDef = NodetreeModuleDef {
    name: b"nodetree\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    methods: METHODS.as_ptr(),
    types: TYPES.as_ptr(),
    submodules: SUBMODULES.as_ptr(),
    constants: CONSTANTS.as_ptr(),
};

/// Returns the root `nodetree` module descriptor.
#[no_mangle]
pub extern "C" fn nodetree_root_module() -> *const NodetreeModuleDef {
    &MODULE
}
