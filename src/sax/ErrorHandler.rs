use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
    NodetreeValTag,
};

use super::host::raise_obj;

static DOC: &[u8] = b"\
ErrorHandler()\n\
\n\
Basic interface for SAX error handlers.\n\
\n\
    >>> import nodetree.sax\n\
    >>> eh = nodetree.sax.ErrorHandler()\n\
    >>> eh.warning(nodetree.sax.SAXException('minor'))\n\
    >>> eh.fatalError(nodetree.sax.SAXException('fatal'))\n\
    Traceback (most recent call last):\n\
        ...\n\
    nodetree.sax.SAXException: fatal\n\0";

static ERROR_DOC: &[u8] = b"\
error(exception)\n\n\
Handle a recoverable error by raising it.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ErrorHandler().error(nodetree.sax.SAXException('recoverable'))\n\
    Traceback (most recent call last):\n\
        ...\n\
    nodetree.sax.SAXException: recoverable\n\0";

static FATAL_DOC: &[u8] = b"\
fatalError(exception)\n\n\
Handle a non-recoverable error by raising it.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ErrorHandler().fatalError(nodetree.sax.SAXException('fatal'))\n\
    Traceback (most recent call last):\n\
        ...\n\
    nodetree.sax.SAXException: fatal\n\0";

static WARNING_DOC: &[u8] = b"\
warning(exception)\n\n\
Handle a warning (default is a no-op).\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ErrorHandler().warning(nodetree.sax.SAXException('warn'))\n\0";

struct ErrorHandlerState;

unsafe extern "C" fn eh_new(argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"ErrorHandler() takes 0 arguments\0");
    }
    let ptr = Box::into_raw(Box::new(ErrorHandlerState));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn eh_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<ErrorHandlerState>()));
    }
}

unsafe extern "C" fn eh_raise(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"method takes 1 argument\0");
    }
    let arg = &*argv;
    if arg.tag != NodetreeValTag::PyObj || arg.ptr.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected an exception instance\0");
    }
    raise_obj(arg.ptr)
}

unsafe extern "C" fn eh_warning(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"warning() takes 1 argument\0");
    }
    NodetreeResult::ok_none()
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"error\0", ERROR_DOC, eh_raise),
    NodetreeMethodDef::new(b"fatalError\0", FATAL_DOC, eh_raise),
    NodetreeMethodDef::new(b"warning\0", WARNING_DOC, eh_warning),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.ErrorHandler`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"ErrorHandler\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.ErrorHandler\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(eh_new),
    free_fn: Some(eh_free),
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
