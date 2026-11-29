use core::ffi::c_char;
use core::ptr;

use crate::ffi::{NodetreeMethodDef, NodetreePropDef, NodetreeTypeDef};

use super::SAXException;
use super::SAXNotSupportedException;

static DOC: &[u8] = b"\
SAXReaderNotAvailable(msg, exception=None)\n\
\n\
Exception class for a missing parser driver.\n\
\n\
    >>> import nodetree.sax\n\
    >>> e = nodetree.sax.SAXReaderNotAvailable('no parser')\n\
    >>> isinstance(e, nodetree.sax.SAXNotSupportedException)\n\
    True\n\
    >>> e.getMessage()\n\
    'no parser'\n\0";

static METHODS: &[NodetreeMethodDef] = &[NodetreeMethodDef::SENTINEL];
static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.SAXReaderNotAvailable`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"SAXReaderNotAvailable\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.SAXReaderNotAvailable\0"
        .as_ptr()
        .cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: None,
    free_fn: None,
    str_fn: None,
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &SAXNotSupportedException::TYPE_DEF,
    is_exception: true,
    basetype: true,
    init_fn: Some(SAXException::sax_exception_init),
    new_kw_names: ptr::null(),
};
