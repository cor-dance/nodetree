use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
};

static DOC: &[u8] = b"\
DTDHandler()\n\
\n\
Handle DTD events (notation and unparsed entity declarations).\n\
\n\
    >>> import nodetree.sax\n\
    >>> dtd = nodetree.sax.DTDHandler()\n\
    >>> dtd.notationDecl('gif', None, 'image/gif')\n\0";

static NOTATION_DOC: &[u8] = b"\
notationDecl(name, publicId, systemId)\n\n\
Handle a notation declaration event.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.DTDHandler().notationDecl('gif', None, 'image/gif')\n\0";

static UNPARSED_DOC: &[u8] = b"\
unparsedEntityDecl(name, publicId, systemId, ndata)\n\n\
Handle an unparsed entity declaration event.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.DTDHandler().unparsedEntityDecl('logo', None, 'logo.gif', 'gif')\n\0";

struct DTDHandlerState;

unsafe extern "C" fn dtd_new(argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"DTDHandler() takes 0 arguments\0");
    }
    let ptr = Box::into_raw(Box::new(DTDHandlerState));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn dtd_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<DTDHandlerState>()));
    }
}

unsafe extern "C" fn dtd_notation(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 3 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"notationDecl() takes 3 arguments\0");
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn dtd_unparsed(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 4 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"unparsedEntityDecl() takes 4 arguments\0",
        );
    }
    NodetreeResult::ok_none()
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"notationDecl\0", NOTATION_DOC, dtd_notation),
    NodetreeMethodDef::new(b"unparsedEntityDecl\0", UNPARSED_DOC, dtd_unparsed),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.DTDHandler`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"DTDHandler\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.DTDHandler\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(dtd_new),
    free_fn: Some(dtd_free),
    str_fn: None,
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
