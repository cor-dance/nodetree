use alloc::boxed::Box;
use alloc::string::String;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeKwName, NodetreeMethodDef, NodetreePropDef, NodetreeResult,
    NodetreeTypeDef, NodetreeVal, NodetreeValTag,
};

use super::host::{str_to_val, HostRef};

static DOC: &[u8] = b"\
InputSource(system_id=None)\n\
\n\
Encapsulation of the information needed by the XMLReader to read entities.\n\
\n\
    >>> import io, nodetree.sax\n\
    >>> src = nodetree.sax.InputSource('file:///test.xml')\n\
    >>> src.getSystemId()\n\
    'file:///test.xml'\n\
    >>> src.setByteStream(io.BytesIO(b'<a/>'))\n\
    >>> src.getByteStream().read()\n\
    b'<a/>'\n\0";

static SET_PUBLIC_DOC: &[u8] = b"\
setPublicId(public_id)\n\n\
Sets the public identifier of this InputSource.\n\
\n\
    >>> import nodetree.sax\n\
    >>> s = nodetree.sax.InputSource()\n\
    >>> s.setPublicId('-//W3C//DTD')\n\
    >>> s.getPublicId()\n\
    '-//W3C//DTD'\n\0";

static GET_PUBLIC_DOC: &[u8] = b"\
getPublicId()\n\n\
Returns the public identifier of this InputSource.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.InputSource().getPublicId() is None\n\
    True\n\0";

static SET_SYSTEM_DOC: &[u8] = b"\
setSystemId(system_id)\n\n\
Sets the system identifier of this InputSource.\n\
\n\
    >>> import nodetree.sax\n\
    >>> s = nodetree.sax.InputSource()\n\
    >>> s.setSystemId('a.xml')\n\
    >>> s.getSystemId()\n\
    'a.xml'\n\0";

static GET_SYSTEM_DOC: &[u8] = b"\
getSystemId()\n\n\
Returns the system identifier of this InputSource.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.InputSource('a.xml').getSystemId()\n\
    'a.xml'\n\0";

static SET_ENCODING_DOC: &[u8] = b"\
setEncoding(encoding)\n\n\
Sets the character encoding of this InputSource.\n\
\n\
    >>> import nodetree.sax\n\
    >>> s = nodetree.sax.InputSource()\n\
    >>> s.setEncoding('utf-8')\n\
    >>> s.getEncoding()\n\
    'utf-8'\n\0";

static GET_ENCODING_DOC: &[u8] = b"\
getEncoding()\n\n\
Returns the character encoding of this InputSource.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.InputSource().getEncoding() is None\n\
    True\n\0";

static SET_BYTE_DOC: &[u8] = b"\
setByteStream(bytefile)\n\n\
Set the byte stream (a Python file-like object) for this input source.\n\
\n\
    >>> import io, nodetree.sax\n\
    >>> s = nodetree.sax.InputSource()\n\
    >>> b = io.BytesIO(b'<a/>')\n\
    >>> s.setByteStream(b)\n\
    >>> s.getByteStream() is b\n\
    True\n\0";

static GET_BYTE_DOC: &[u8] = b"\
getByteStream()\n\n\
Get the byte stream for this input source.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.InputSource().getByteStream() is None\n\
    True\n\0";

static SET_CHAR_DOC: &[u8] = b"\
setCharacterStream(charfile)\n\n\
Set the character stream for this input source.\n\
\n\
    >>> import io, nodetree.sax\n\
    >>> s = nodetree.sax.InputSource()\n\
    >>> c = io.StringIO('<a/>')\n\
    >>> s.setCharacterStream(c)\n\
    >>> s.getCharacterStream() is c\n\
    True\n\0";

static GET_CHAR_DOC: &[u8] = b"\
getCharacterStream()\n\n\
Get the character stream for this input source.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.InputSource().getCharacterStream() is None\n\
    True\n\0";

static NEW_KW_NAMES: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"system_id\0"),
    NodetreeKwName::NULL,
];

pub struct InputSourceState {
    pub public_id: Option<String>,
    pub system_id: Option<String>,
    pub encoding: Option<String>,
    pub byte_stream: Option<HostRef>,
    pub char_stream: Option<HostRef>,
}

fn opt_str_arg(v: &NodetreeVal) -> Result<Option<String>, NodetreeResult> {
    match v.tag {
        NodetreeValTag::None | NodetreeValTag::Unset => Ok(None),
        NodetreeValTag::Str | NodetreeValTag::Bytes => unsafe {
            v.as_utf8()
                .map(|s| Some(String::from(s)))
                .ok_or_else(|| NodetreeResult::err(NodetreeErr::ValueError, b"invalid UTF-8\0"))
        },
        _ => Err(NodetreeResult::err(
            NodetreeErr::TypeError,
            b"expected str or None\0",
        )),
    }
}

unsafe extern "C" fn is_new(argc: usize, argv: *const NodetreeVal) -> NodetreeResult {
    let sys_id = if argc >= 1 && !argv.is_null() {
        let arg = &*argv;
        match opt_str_arg(arg) {
            Ok(v) => v,
            Err(e) => return e,
        }
    } else {
        None
    };
    let ptr = Box::into_raw(Box::new(InputSourceState {
        public_id: None,
        system_id: sys_id,
        encoding: None,
        byte_stream: None,
        char_stream: None,
    }));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn is_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<InputSourceState>()));
    }
}

unsafe extern "C" fn is_set_public(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"setPublicId() takes 1 argument\0");
    }
    let st = &mut *handle.cast::<InputSourceState>();
    match opt_str_arg(&*argv) {
        Ok(v) => st.public_id = v,
        Err(e) => return e,
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn is_get_public(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getPublicId() takes 0 arguments\0");
    }
    let st = &*handle.cast::<InputSourceState>();
    match &st.public_id {
        Some(s) => NodetreeResult::ok(str_to_val(s)),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn is_set_system(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"setSystemId() takes 1 argument\0");
    }
    let st = &mut *handle.cast::<InputSourceState>();
    match opt_str_arg(&*argv) {
        Ok(v) => st.system_id = v,
        Err(e) => return e,
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn is_get_system(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getSystemId() takes 0 arguments\0");
    }
    let st = &*handle.cast::<InputSourceState>();
    match &st.system_id {
        Some(s) => NodetreeResult::ok(str_to_val(s)),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn is_set_encoding(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"setEncoding() takes 1 argument\0");
    }
    let st = &mut *handle.cast::<InputSourceState>();
    match opt_str_arg(&*argv) {
        Ok(v) => st.encoding = v,
        Err(e) => return e,
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn is_get_encoding(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getEncoding() takes 0 arguments\0");
    }
    let st = &*handle.cast::<InputSourceState>();
    match &st.encoding {
        Some(s) => NodetreeResult::ok(str_to_val(s)),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn is_set_byte(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"setByteStream() takes 1 argument\0",
        );
    }
    let st = &mut *handle.cast::<InputSourceState>();
    let arg = &*argv;
    st.byte_stream = if arg.tag == NodetreeValTag::None {
        None
    } else {
        HostRef::from_val(arg)
    };
    NodetreeResult::ok_none()
}

unsafe extern "C" fn is_get_byte(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getByteStream() takes 0 arguments\0",
        );
    }
    let st = &*handle.cast::<InputSourceState>();
    match &st.byte_stream {
        Some(r) => NodetreeResult::ok(r.to_owned_val()),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn is_set_char(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"setCharacterStream() takes 1 argument\0",
        );
    }
    let st = &mut *handle.cast::<InputSourceState>();
    let arg = &*argv;
    st.char_stream = if arg.tag == NodetreeValTag::None {
        None
    } else {
        HostRef::from_val(arg)
    };
    NodetreeResult::ok_none()
}

unsafe extern "C" fn is_get_char(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getCharacterStream() takes 0 arguments\0",
        );
    }
    let st = &*handle.cast::<InputSourceState>();
    match &st.char_stream {
        Some(r) => NodetreeResult::ok(r.to_owned_val()),
        None => NodetreeResult::ok_none(),
    }
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"setPublicId\0", SET_PUBLIC_DOC, is_set_public),
    NodetreeMethodDef::new(b"getPublicId\0", GET_PUBLIC_DOC, is_get_public),
    NodetreeMethodDef::new(b"setSystemId\0", SET_SYSTEM_DOC, is_set_system),
    NodetreeMethodDef::new(b"getSystemId\0", GET_SYSTEM_DOC, is_get_system),
    NodetreeMethodDef::new(b"setEncoding\0", SET_ENCODING_DOC, is_set_encoding),
    NodetreeMethodDef::new(b"getEncoding\0", GET_ENCODING_DOC, is_get_encoding),
    NodetreeMethodDef::new(b"setByteStream\0", SET_BYTE_DOC, is_set_byte),
    NodetreeMethodDef::new(b"getByteStream\0", GET_BYTE_DOC, is_get_byte),
    NodetreeMethodDef::new(b"setCharacterStream\0", SET_CHAR_DOC, is_set_char),
    NodetreeMethodDef::new(b"getCharacterStream\0", GET_CHAR_DOC, is_get_char),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.InputSource`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"InputSource\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.InputSource\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(is_new),
    free_fn: Some(is_free),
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
    new_kw_names: NEW_KW_NAMES.as_ptr(),
};
