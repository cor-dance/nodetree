use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
};

static DOC: &[u8] = b"\
LexicalHandler()\n\
\n\
Optional SAX2 extension handler for lexical events (comments, DTD, CDATA).\n\
\n\
    >>> import nodetree.sax\n\
    >>> lh = nodetree.sax.LexicalHandler()\n\
    >>> lh.comment('a note')\n\0";

static COMMENT_DOC: &[u8] = b"\
comment(content)\n\n\
Report an XML comment anywhere in the document.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.LexicalHandler().comment('hello')\n\0";

static START_DTD_DOC: &[u8] = b"\
startDTD(name, publicId, systemId)\n\n\
Report the start of DTD declarations.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.LexicalHandler().startDTD('root', None, 'root.dtd')\n\0";

static END_DTD_DOC: &[u8] = b"\
endDTD()\n\n\
Report the end of DTD declarations.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.LexicalHandler().endDTD()\n\0";

static START_ENTITY_DOC: &[u8] = b"\
startEntity(name)\n\n\
Report the beginning of an entity.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.LexicalHandler().startEntity('ext')\n\0";

static END_ENTITY_DOC: &[u8] = b"\
endEntity(name)\n\n\
Report the end of an entity.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.LexicalHandler().endEntity('ext')\n\0";

static START_CDATA_DOC: &[u8] = b"\
startCDATA()\n\n\
Report the start of a CDATA section.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.LexicalHandler().startCDATA()\n\0";

static END_CDATA_DOC: &[u8] = b"\
endCDATA()\n\n\
Report the end of a CDATA section.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.LexicalHandler().endCDATA()\n\0";

struct LexicalHandlerState;

unsafe extern "C" fn lh_new(argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"LexicalHandler() takes 0 arguments\0",
        );
    }
    let ptr = Box::into_raw(Box::new(LexicalHandlerState));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn lh_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<LexicalHandlerState>()));
    }
}

unsafe extern "C" fn lh_noop_0(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"method takes 0 arguments\0");
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn lh_noop_1(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"method takes 1 argument\0");
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn lh_noop_3(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 3 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"method takes 3 arguments\0");
    }
    NodetreeResult::ok_none()
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"comment\0", COMMENT_DOC, lh_noop_1),
    NodetreeMethodDef::new(b"startDTD\0", START_DTD_DOC, lh_noop_3),
    NodetreeMethodDef::new(b"endDTD\0", END_DTD_DOC, lh_noop_0),
    NodetreeMethodDef::new(b"startEntity\0", START_ENTITY_DOC, lh_noop_1),
    NodetreeMethodDef::new(b"endEntity\0", END_ENTITY_DOC, lh_noop_1),
    NodetreeMethodDef::new(b"startCDATA\0", START_CDATA_DOC, lh_noop_0),
    NodetreeMethodDef::new(b"endCDATA\0", END_CDATA_DOC, lh_noop_0),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.LexicalHandler`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"LexicalHandler\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.LexicalHandler\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(lh_new),
    free_fn: Some(lh_free),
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
