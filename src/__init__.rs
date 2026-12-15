use core::ffi::c_char;

use crate::ffi::{NodetreeConstDef, NodetreeMethodDef, NodetreeModuleDef, NodetreeTypePtr};

static VERSION: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

static DOC: &[u8] = b"\
Pythonic XML and EXI data binding.\n\
\n\
nodetree maps an XML document onto Python objects. A Document holds\n\
Elements, Comments and ProcessingInstructions; an Element acts as a\n\
list of its children and a dict of its attributes.\n\
\n\
    >>> import nodetree\n\
    >>> d = nodetree.Document('<article><p>Pre <b>Bold</b> Post</p></article>')\n\
    >>> d.root[0]\n\
    <p>Pre <b>Bold</b> Post</p>\n\
    >>> d.root[0].pop()\n\
    ' Post'\n\
    >>> d.root[0][0] = 'Plain Text vs '\n\
    >>> print(d.root)\n\
    <article><p>Plain Text vs <b>Bold</b></p></article>\n\
\n\
    >>> e = nodetree.Element('item')\n\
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
static TYPES: &[NodetreeTypePtr] = &[
    NodetreeTypePtr(&crate::Document::TYPE_DEF),
    NodetreeTypePtr(&crate::Element::TYPE_DEF),
    NodetreeTypePtr(&crate::Comment::TYPE_DEF),
    NodetreeTypePtr(&crate::ProcessingInstruction::TYPE_DEF),
    NodetreeTypePtr::NULL,
];
static CONSTANTS: &[NodetreeConstDef] = &[NodetreeConstDef::SENTINEL];

/// The `nodetree` module descriptor.
pub static MODULE: NodetreeModuleDef = NodetreeModuleDef {
    name: b"nodetree\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    methods: METHODS.as_ptr(),
    types: TYPES.as_ptr(),
    constants: CONSTANTS.as_ptr(),
};

/// Returns the `nodetree` module descriptor.
#[no_mangle]
pub extern "C" fn nodetree_root_module() -> *const NodetreeModuleDef {
    &MODULE
}
