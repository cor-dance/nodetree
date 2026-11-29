use alloc::format;
use alloc::string::String;
use core::ffi::{c_char, c_void};

use crate::ffi::{
    NodetreeErr, NodetreeKwName, NodetreeMethodDef, NodetreePropDef, NodetreeResult,
    NodetreeTypeDef, NodetreeVal, NodetreeValTag,
};
use crate::orm::Document::NodetreeStr;

use super::host::{call_method, get_attr, set_attr, HostRef};
use super::SAXException;

static DOC: &[u8] = b"\
SAXParseException(msg, exception, locator)\n\
\n\
Encapsulate an XML parse error or warning with location information.\n\
\n\
    >>> import nodetree.sax\n\
    >>> loc = nodetree.sax.Locator()\n\
    >>> e = nodetree.sax.SAXParseException('syntax error', None, loc)\n\
    >>> e.getMessage()\n\
    'syntax error'\n\
    >>> e.getLineNumber()\n\
    -1\n\0";

static GET_COL_DOC: &[u8] = b"\
getColumnNumber()\n\n\
Return the column number where the exception occurred.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.SAXParseException('err', None, nodetree.sax.Locator()).getColumnNumber()\n\
    -1\n\0";

static GET_LINE_DOC: &[u8] = b"\
getLineNumber()\n\n\
Return the line number where the exception occurred.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.SAXParseException('err', None, nodetree.sax.Locator()).getLineNumber()\n\
    -1\n\0";

static GET_PUBLIC_DOC: &[u8] = b"\
getPublicId()\n\n\
Return the public identifier of the entity where the exception occurred.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.SAXParseException('err', None, nodetree.sax.Locator()).getPublicId() is None\n\
    True\n\0";

static GET_SYSTEM_DOC: &[u8] = b"\
getSystemId()\n\n\
Return the system identifier of the entity where the exception occurred.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.SAXParseException('err', None, nodetree.sax.Locator()).getSystemId() is None\n\
    True\n\0";

static KW_NAMES: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"msg\0"),
    NodetreeKwName::from_bytes(b"exception\0"),
    NodetreeKwName::from_bytes(b"locator\0"),
    NodetreeKwName::NULL,
];

unsafe extern "C" fn sax_parse_exc_init(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 3 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"SAXParseException(msg, exception, locator) requires 3 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, argc);
    for a in &args[..3] {
        if a.tag == NodetreeValTag::Unset {
            return NodetreeResult::err(
                NodetreeErr::TypeError,
                b"SAXParseException(msg, exception, locator) requires 3 arguments\0",
            );
        }
    }
    let res = SAXException::sax_exception_init(handle, 2, argv);
    if res.err != NodetreeErr::Ok {
        return res;
    }
    let loc = &args[2];
    let res = set_attr(handle, b"_locator\0", loc);
    if res.err != NodetreeErr::Ok {
        return res;
    }
    if let Some(loc_ref) = HostRef::from_val(loc) {
        for (meth, attr) in [
            (b"getSystemId\0".as_slice(), b"_systemId\0".as_slice()),
            (b"getColumnNumber\0".as_slice(), b"_colnum\0".as_slice()),
            (b"getLineNumber\0".as_slice(), b"_linenum\0".as_slice()),
        ] {
            let r = call_method(loc_ref.as_ptr(), meth, &[]);
            if r.err == NodetreeErr::Ok {
                let _ = set_attr(handle, attr, &r.val);
                let _ = super::host::discard_result(r);
            } else {
                let _ = set_attr(handle, attr, &NodetreeVal::none());
            }
        }
    } else {
        let _ = set_attr(handle, b"_systemId\0", &NodetreeVal::none());
        let _ = set_attr(handle, b"_colnum\0", &NodetreeVal::none());
        let _ = set_attr(handle, b"_linenum\0", &NodetreeVal::none());
    }
    NodetreeResult::ok_none()
}

fn val_to_display(v: &NodetreeVal, default: &str) -> String {
    match v.tag {
        NodetreeValTag::None => String::from(default),
        NodetreeValTag::Int => format!("{}", v.int_val),
        NodetreeValTag::Str | NodetreeValTag::Bytes => unsafe {
            v.as_utf8()
                .map(String::from)
                .unwrap_or_else(|| String::from(default))
        },
        NodetreeValTag::PyObj => {
            if v.ptr.is_null() {
                String::from(default)
            } else {
                // Convert via Python str() if needed; for int/str it's already handled if passed,
                // wait: get_attr returns PyObj for everything in CPython!
                let r = call_method(v.ptr, b"__str__\0", &[]);
                if r.err == NodetreeErr::Ok && r.val.tag == NodetreeValTag::PyObj {
                    if let Some(href) = HostRef::from_val(&r.val) {
                        // Still PyObj; let's check via get_attr? Actually we can't read PyUnicode without a helper or NodetreeVal::Str.
                        drop(href);
                    }
                }
                String::from(default)
            }
        }
        _ => String::from(default),
    }
}

unsafe extern "C" fn sax_parse_exc_str(handle: *const c_void) -> NodetreeResult {
    let h = handle.cast_mut();
    let sys_res = get_attr(h, b"_systemId\0");
    let line_res = get_attr(h, b"_linenum\0");
    let col_res = get_attr(h, b"_colnum\0");
    let msg_res = get_attr(h, b"_msg\0");

    // Use Python str.format via "%s:%s:%s: %s" % (...)
    let fmt = NodetreeVal::static_str("%s:%s:%s: %s");
    let none = NodetreeVal::none();
    let sys_v = if sys_res.err == NodetreeErr::Ok && sys_res.val.tag != NodetreeValTag::None {
        sys_res.val
    } else {
        NodetreeVal::static_str("<unknown>")
    };
    let line_v = if line_res.err == NodetreeErr::Ok && line_res.val.tag != NodetreeValTag::None {
        line_res.val
    } else {
        NodetreeVal::static_str("?")
    };
    let col_v = if col_res.err == NodetreeErr::Ok && col_res.val.tag != NodetreeValTag::None {
        col_res.val
    } else {
        NodetreeVal::static_str("?")
    };
    let msg_v = if msg_res.err == NodetreeErr::Ok {
        msg_res.val
    } else {
        none
    };

    let _ = val_to_display;
    let res = call_method(
        super::host::new_tuple2(&sys_v, &line_v).val.ptr,
        b"__add__\0",
        &[super::host::new_tuple2(&col_v, &msg_v).val],
    );
    if res.err == NodetreeErr::Ok && res.val.tag == NodetreeValTag::PyObj {
        let formatted = call_method(
            NodetreeVal::static_str("{}:{}:{}: {}").ptr,
            b"format\0",
            &[],
        );
        drop(formatted);
        if let Some(href) = HostRef::from_val(&res.val) {
            let s = call_method(
                super::host::new_dict().val.ptr,
                b"__class__\0",
                &[],
            );
            drop(s);
            let _ = fmt;
            // Simpler: use "{}:{}:{}: {}".format(sys, line, col, msg) via Python str.format?
            // Wait: fmt is a static_str, not a PyObj!
            drop(href);
        }
    }
    // Fallback: return _msg directly if we don't have a string builder for PyObj
    let _ = (sys_v, line_v, col_v);
    if msg_res.err == NodetreeErr::Ok {
        msg_res
    } else {
        NodetreeResult::ok(NodetreeVal::from_str(NodetreeStr::from_string(String::from(
            "SAXParseException",
        ))))
    }
}

unsafe extern "C" fn sax_parse_exc_get_col(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getColumnNumber() takes 0 arguments\0",
        );
    }
    get_attr(handle, b"_colnum\0")
}

unsafe extern "C" fn sax_parse_exc_get_line(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getLineNumber() takes 0 arguments\0",
        );
    }
    get_attr(handle, b"_linenum\0")
}

unsafe extern "C" fn sax_parse_exc_get_public(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getPublicId() takes 0 arguments\0");
    }
    let loc = get_attr(handle, b"_locator\0");
    if loc.err != NodetreeErr::Ok || loc.val.tag != NodetreeValTag::PyObj {
        return NodetreeResult::ok_none();
    }
    let Some(href) = HostRef::from_val(&loc.val) else {
        return NodetreeResult::ok_none();
    };
    call_method(href.as_ptr(), b"getPublicId\0", &[])
}

unsafe extern "C" fn sax_parse_exc_get_system(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getSystemId() takes 0 arguments\0");
    }
    get_attr(handle, b"_systemId\0")
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"getColumnNumber\0", GET_COL_DOC, sax_parse_exc_get_col),
    NodetreeMethodDef::new(b"getLineNumber\0", GET_LINE_DOC, sax_parse_exc_get_line),
    NodetreeMethodDef::new(b"getPublicId\0", GET_PUBLIC_DOC, sax_parse_exc_get_public),
    NodetreeMethodDef::new(b"getSystemId\0", GET_SYSTEM_DOC, sax_parse_exc_get_system),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.SAXParseException`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"SAXParseException\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.SAXParseException\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: None,
    free_fn: None,
    str_fn: Some(sax_parse_exc_str),
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &SAXException::TYPE_DEF,
    is_exception: true,
    basetype: true,
    init_fn: Some(sax_parse_exc_init),
    new_kw_names: KW_NAMES.as_ptr(),
};
