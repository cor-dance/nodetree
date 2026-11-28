use core::ffi::c_char;

static VERSION: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

static DOC: &[u8] = b"\
nodetree provides a clean, modern API for working with XML and EXI in Python.\n\
\n\
    >>> import nodetree\n\
    >>> doc = nodetree.Document('<article><p>Hello <b>World</b></p></article>')\n\
    >>> doc.root[0][1]\n\
    <b>World</b>\n\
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

/// Returns a null-terminated pointer to the static nodetree module docstring.
#[no_mangle]
pub extern "C" fn nodetree_doc() -> *const c_char {
    DOC.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to the static nodetree credits string.
#[no_mangle]
pub extern "C" fn nodetree_credits() -> *const c_char {
    CREDITS.as_ptr().cast::<c_char>()
}
