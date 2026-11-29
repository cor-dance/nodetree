use alloc::string::String;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeKwName, NodetreeMethodDef, NodetreePropDef, NodetreeResult,
    NodetreeTypeDef, NodetreeVal, NodetreeValTag,
};
use crate::orm::Document::NodetreeStr;

use super::host::{get_attr, set_attr};

static DOC: &[u8] = b"\
SAXException(msg, exception=None)\n\
\n\
Encapsulate an XML error or warning.\n\
\n\
    >>> import nodetree.sax\n\
    >>> e = nodetree.sax.SAXException('bad input')\n\
    >>> e.getMessage()\n\
    'bad input'\n\
    >>> str(e)\n\
    'bad input'\n\
    >>> e.getException() is None\n\
    True\n\0";

static GET_MESSAGE_DOC: &[u8] = b"\
getMessage()\n\n\
Return a message for this exception.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.SAXException('oops').getMessage()\n\
    'oops'\n\0";

static GET_EXCEPTION_DOC: &[u8] = b"\
getException()\n\n\
Return the embedded exception, or None if there was none.\n\
\n\
    >>> import nodetree.sax\n\
    >>> inner = ValueError('bad')\n\
    >>> nodetree.sax.SAXException('wrap', inner).getException() is inner\n\
    True\n\0";

static KW_NAMES: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"msg\0"),
    NodetreeKwName::from_bytes(b"exception\0"),
    NodetreeKwName::NULL,
];

pub(crate) unsafe extern "C" fn sax_exception_init(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"SAXException() missing required argument: 'msg'\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, argc);
    if args[0].tag == NodetreeValTag::Unset {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"SAXException() missing required argument: 'msg'\0",
        );
    }
    let res = set_attr(handle, b"_msg\0", &args[0]);
    if res.err != NodetreeErr::Ok {
        return res;
    }
    let exc = if argc >= 2 && args[1].tag != NodetreeValTag::Unset {
        args[1]
    } else {
        NodetreeVal::none()
    };
    let res = set_attr(handle, b"_exception\0", &exc);
    if res.err != NodetreeErr::Ok {
        return res;
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn sax_exception_str(handle: *const c_void) -> NodetreeResult {
    let res = get_attr(handle.cast_mut(), b"_msg\0");
    if res.err != NodetreeErr::Ok {
        return NodetreeResult::ok(NodetreeVal::from_str(NodetreeStr::from_string(String::new())));
    }
    res
}

unsafe extern "C" fn sax_exception_get_message(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getMessage() takes 0 arguments\0");
    }
    get_attr(handle, b"_msg\0")
}

unsafe extern "C" fn sax_exception_get_exception(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getException() takes 0 arguments\0",
        );
    }
    get_attr(handle, b"_exception\0")
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"getMessage\0", GET_MESSAGE_DOC, sax_exception_get_message),
    NodetreeMethodDef::new(
        b"getException\0",
        GET_EXCEPTION_DOC,
        sax_exception_get_exception,
    ),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.SAXException`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"SAXException\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.SAXException\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: None,
    free_fn: None,
    str_fn: Some(sax_exception_str),
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: true,
    basetype: true,
    init_fn: Some(sax_exception_init),
    new_kw_names: KW_NAMES.as_ptr(),
};
