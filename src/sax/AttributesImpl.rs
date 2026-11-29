use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeKwName, NodetreeMethodDef, NodetreePropDef, NodetreeResult,
    NodetreeTypeDef, NodetreeVal, NodetreeValTag,
};

use super::host::{call_method, dict_set, new_dict, str_to_val, HostRef};

static DOC: &[u8] = b"\
AttributesImpl(attrs)\n\
\n\
Interface for a list of XML attributes.\n\
\n\
    >>> import nodetree.sax\n\
    >>> a = nodetree.sax.AttributesImpl({'id': '1', 'class': 'btn'})\n\
    >>> len(a)\n\
    2\n\
    >>> a['id']\n\
    '1'\n\
    >>> 'class' in a\n\
    True\n\
    >>> a.get('missing', 'default')\n\
    'default'\n\0";

static GET_LEN_DOC: &[u8] = b"\
getLength()\n\n\
Return the number of attributes.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.AttributesImpl({'a': '1'}).getLength()\n\
    1\n\0";

static GET_TYPE_DOC: &[u8] = b"\
getType(name)\n\n\
Return the type of the attribute 'name' (always 'CDATA').\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.AttributesImpl({'a': '1'}).getType('a')\n\
    'CDATA'\n\0";

static GET_VALUE_DOC: &[u8] = b"\
getValue(name)\n\n\
Return the value of the attribute 'name'.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.AttributesImpl({'a': '1'}).getValue('a')\n\
    '1'\n\0";

static GET_VALUE_QNAME_DOC: &[u8] = b"\
getValueByQName(name)\n\n\
Return the value of the attribute with qualified name 'name'.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.AttributesImpl({'a': '1'}).getValueByQName('a')\n\
    '1'\n\0";

static GET_NAME_QNAME_DOC: &[u8] = b"\
getNameByQName(name)\n\n\
Return the namespace name for qualified name 'name'.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.AttributesImpl({'a': '1'}).getNameByQName('a')\n\
    'a'\n\0";

static GET_QNAME_NAME_DOC: &[u8] = b"\
getQNameByName(name)\n\n\
Return the qualified name for attribute 'name'.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.AttributesImpl({'a': '1'}).getQNameByName('a')\n\
    'a'\n\0";

static GET_NAMES_DOC: &[u8] = b"\
getNames()\n\n\
Return the names of the attributes.\n\
\n\
    >>> import nodetree.sax\n\
    >>> list(nodetree.sax.AttributesImpl({'a': '1'}).getNames())\n\
    ['a']\n\0";

static GET_QNAMES_DOC: &[u8] = b"\
getQNames()\n\n\
Return the qualified names of the attributes.\n\
\n\
    >>> import nodetree.sax\n\
    >>> list(nodetree.sax.AttributesImpl({'a': '1'}).getQNames())\n\
    ['a']\n\0";

static KEYS_DOC: &[u8] = b"\
keys()\n\n\
Return a view of the attribute names.\n\
\n\
    >>> import nodetree.sax\n\
    >>> list(nodetree.sax.AttributesImpl({'a': '1'}).keys())\n\
    ['a']\n\0";

static ITEMS_DOC: &[u8] = b"\
items()\n\n\
Return a view of (name, value) pairs.\n\
\n\
    >>> import nodetree.sax\n\
    >>> list(nodetree.sax.AttributesImpl({'a': '1'}).items())\n\
    [('a', '1')]\n\0";

static VALUES_DOC: &[u8] = b"\
values()\n\n\
Return a view of attribute values.\n\
\n\
    >>> import nodetree.sax\n\
    >>> list(nodetree.sax.AttributesImpl({'a': '1'}).values())\n\
    ['1']\n\0";

static GET_DOC: &[u8] = b"\
get(name, alternative=None)\n\n\
Return the value for 'name' if present, else 'alternative'.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.AttributesImpl({'a': '1'}).get('b', 'x')\n\
    'x'\n\0";

static COPY_DOC: &[u8] = b"\
copy()\n\n\
Return a copy of this AttributesImpl.\n\
\n\
    >>> import nodetree.sax\n\
    >>> a = nodetree.sax.AttributesImpl({'a': '1'})\n\
    >>> a.copy()['a']\n\
    '1'\n\0";

static GET_KW_NAMES: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"name\0"),
    NodetreeKwName::from_bytes(b"alternative\0"),
    NodetreeKwName::NULL,
];

pub struct AttributesState {
    pub attrs: HostRef,
    pub qnames: Option<HostRef>,
}

/// Helper to build an `AttributesImpl` from `(name, value)` pairs.
pub(crate) fn make_attrs_impl(pairs: &[(&str, &str)]) -> Result<NodetreeVal, NodetreeResult> {
    let dres = new_dict();
    if dres.err != NodetreeErr::Ok {
        return Err(dres);
    }
    let Some(dict) = HostRef::from_val(&dres.val) else {
        return Err(NodetreeResult::err(
            NodetreeErr::RuntimeError,
            b"failed to create dict\0",
        ));
    };
    for (k, v) in pairs {
        let kv = str_to_val(k);
        let vv = str_to_val(v);
        let r = dict_set(dict.as_ptr(), &kv, &vv);
        if r.err != NodetreeErr::Ok {
            return Err(r);
        }
    }
    let ptr = Box::into_raw(Box::new(AttributesState {
        attrs: dict,
        qnames: None,
    }));
    Ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn attrs_new(argc: usize, argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"AttributesImpl(attrs) requires 1 argument\0",
        );
    }
    let arg = &*argv;
    let Some(href) = HostRef::from_val(arg) else {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"AttributesImpl() expected a dict\0",
        );
    };
    let copy_res = call_method(href.as_ptr(), b"copy\0", &[]);
    if copy_res.err != NodetreeErr::Ok {
        return copy_res;
    }
    let Some(copied) = HostRef::from_val(&copy_res.val) else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"failed to copy attrs\0");
    };
    let ptr = Box::into_raw(Box::new(AttributesState {
        attrs: copied,
        qnames: None,
    }));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

pub(crate) unsafe extern "C" fn attrs_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<AttributesState>()));
    }
}

pub(crate) unsafe extern "C" fn attrs_len(handle: *const c_void) -> isize {
    let st = &*handle.cast::<AttributesState>();
    let r = call_method(st.attrs.as_ptr(), b"__len__\0", &[]);
    if r.err != NodetreeErr::Ok {
        return -1;
    }
    // call_method returns PyObj(PyLong); wait: let's read __len__ via NodetreeHostOps or return?
    // Wait: host_call_common returns PyObj for int! We can check dict_foreach or convert!
    // Even simpler: count via dict_foreach!
    let mut count: isize = 0;
    unsafe extern "C" fn count_cb(
        ctx: *mut c_void,
        _k: *const NodetreeVal,
        _v: *const NodetreeVal,
    ) -> bool {
        let c = &mut *ctx.cast::<isize>();
        *c += 1;
        true
    }
    drop(r);
    let _ = super::host::dict_foreach(st.attrs.as_ptr(), count_cb, (&raw mut count).cast());
    count
}

pub(crate) unsafe extern "C" fn attrs_contains_safe(
    handle: *const c_void,
    key: *const NodetreeVal,
) -> NodetreeResult {
    let st = &*handle.cast::<AttributesState>();
    let target = &*key;
    struct Ctx<'a> {
        target: &'a NodetreeVal,
        found: bool,
    }
    unsafe extern "C" fn cmp_cb(
        ctx: *mut c_void,
        k: *const NodetreeVal,
        _v: *const NodetreeVal,
    ) -> bool {
        let c = &mut *ctx.cast::<Ctx<'_>>();
        let kv = &*k;
        if let (Some(ts), Some(ks)) = (c.target.as_utf8(), kv.as_utf8()) {
            if ts == ks {
                c.found = true;
                return false;
            }
        } else if c.target.tag == NodetreeValTag::PyObj && kv.tag == NodetreeValTag::PyObj {
            if let (Some((ta, tb)), Some((ka, kb))) = (
                super::host::tuple2_parts(c.target.ptr),
                super::host::tuple2_parts(kv.ptr),
            ) {
                let a_eq = match (ta.tag, ka.tag) {
                    (NodetreeValTag::None, NodetreeValTag::None) => true,
                    _ => ta.as_utf8().is_some() && ta.as_utf8() == ka.as_utf8(),
                };
                let b_eq = tb.as_utf8().is_some() && tb.as_utf8() == kb.as_utf8();
                if a_eq && b_eq {
                    c.found = true;
                    return false;
                }
            }
        }
        true
    }
    let mut ctx = Ctx {
        target,
        found: false,
    };
    let r = super::host::dict_foreach(st.attrs.as_ptr(), cmp_cb, (&raw mut ctx).cast());
    if r.err != NodetreeErr::Ok {
        return r;
    }
    NodetreeResult::ok(NodetreeVal::bool(ctx.found))
}

pub(crate) unsafe extern "C" fn attrs_getitem(
    handle: *const c_void,
    key: *const NodetreeVal,
) -> NodetreeResult {
    let st = &*handle.cast::<AttributesState>();
    call_method(st.attrs.as_ptr(), b"__getitem__\0", &[*key])
}

unsafe extern "C" fn attrs_get_length(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getLength() takes 0 arguments\0");
    }
    NodetreeResult::ok(NodetreeVal::int(attrs_len(handle)))
}

unsafe extern "C" fn attrs_get_type(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getType() takes 1 argument\0");
    }
    let _ = handle;
    NodetreeResult::ok(NodetreeVal::static_str("CDATA"))
}

unsafe extern "C" fn attrs_get_value(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getValue() takes 1 argument\0");
    }
    attrs_getitem(handle, argv)
}

unsafe extern "C" fn attrs_get_name_by_qname(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getNameByQName() takes 1 argument\0",
        );
    }
    let r = attrs_getitem(handle, argv);
    if r.err != NodetreeErr::Ok {
        return r;
    }
    let _ = super::host::discard_result(r);
    NodetreeResult::ok(*argv)
}

unsafe extern "C" fn attrs_get_names(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getNames() takes 0 arguments\0");
    }
    let st = &*handle.cast::<AttributesState>();
    call_method(st.attrs.as_ptr(), b"keys\0", &[])
}

unsafe extern "C" fn attrs_items(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"items() takes 0 arguments\0");
    }
    let st = &*handle.cast::<AttributesState>();
    call_method(st.attrs.as_ptr(), b"items\0", &[])
}

unsafe extern "C" fn attrs_values(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"values() takes 0 arguments\0");
    }
    let st = &*handle.cast::<AttributesState>();
    call_method(st.attrs.as_ptr(), b"values\0", &[])
}

unsafe extern "C" fn attrs_get(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"get() missing required argument: 'name'\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, argc);
    if args[0].tag == NodetreeValTag::Unset {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"get() missing required argument: 'name'\0",
        );
    }
    let alt = if argc >= 2 && args[1].tag != NodetreeValTag::Unset {
        args[1]
    } else {
        NodetreeVal::none()
    };
    let st = &*handle.cast::<AttributesState>();
    call_method(st.attrs.as_ptr(), b"get\0", &[args[0], alt])
}

unsafe extern "C" fn attrs_copy(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"copy() takes 0 arguments\0");
    }
    let st = &*handle.cast::<AttributesState>();
    let copy_res = call_method(st.attrs.as_ptr(), b"copy\0", &[]);
    if copy_res.err != NodetreeErr::Ok {
        return copy_res;
    }
    let Some(copied) = HostRef::from_val(&copy_res.val) else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"failed to copy attrs\0");
    };
    let ptr = Box::into_raw(Box::new(AttributesState {
        attrs: copied,
        qnames: None,
    }));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"getLength\0", GET_LEN_DOC, attrs_get_length),
    NodetreeMethodDef::new(b"getType\0", GET_TYPE_DOC, attrs_get_type),
    NodetreeMethodDef::new(b"getValue\0", GET_VALUE_DOC, attrs_get_value),
    NodetreeMethodDef::new(b"getValueByQName\0", GET_VALUE_QNAME_DOC, attrs_get_value),
    NodetreeMethodDef::new(
        b"getNameByQName\0",
        GET_NAME_QNAME_DOC,
        attrs_get_name_by_qname,
    ),
    NodetreeMethodDef::new(
        b"getQNameByName\0",
        GET_QNAME_NAME_DOC,
        attrs_get_name_by_qname,
    ),
    NodetreeMethodDef::new(b"getNames\0", GET_NAMES_DOC, attrs_get_names),
    NodetreeMethodDef::new(b"getQNames\0", GET_QNAMES_DOC, attrs_get_names),
    NodetreeMethodDef::new(b"keys\0", KEYS_DOC, attrs_get_names),
    NodetreeMethodDef::new(b"items\0", ITEMS_DOC, attrs_items),
    NodetreeMethodDef::new(b"values\0", VALUES_DOC, attrs_values),
    NodetreeMethodDef::with_kwargs(b"get\0", GET_DOC, attrs_get, GET_KW_NAMES),
    NodetreeMethodDef::new(b"copy\0", COPY_DOC, attrs_copy),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.AttributesImpl`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"AttributesImpl\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.AttributesImpl\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(attrs_new),
    free_fn: Some(attrs_free),
    str_fn: None,
    len_fn: Some(attrs_len),
    contains_fn: Some(attrs_contains_safe),
    getitem_fn: Some(attrs_getitem),
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
