use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
};

use super::host::{call_method, dict_foreach, dict_set, new_dict, new_tuple2, str_to_val, HostRef};
use super::AttributesImpl::{self, attrs_free, attrs_getitem, attrs_len, AttributesState};

static DOC: &[u8] = b"\
AttributesNSImpl(attrs, qnames)\n\
\n\
Namespace-aware implementation of the SAX Attributes interface.\n\
\n\
    >>> import nodetree.sax\n\
    >>> a = nodetree.sax.AttributesNSImpl({('urn:x', 'id'): '1'}, {('urn:x', 'id'): 'x:id'})\n\
    >>> a[('urn:x', 'id')]\n\
    '1'\n\
    >>> a.getValueByQName('x:id')\n\
    '1'\n\
    >>> a.getNameByQName('x:id')\n\
    ('urn:x', 'id')\n\0";

static GET_VALUE_QNAME_DOC: &[u8] = b"\
getValueByQName(name)\n\n\
Return the value for a qualified XML name.\n\
\n\
    >>> import nodetree.sax\n\
    >>> a = nodetree.sax.AttributesNSImpl({(None, 'id'): '42'}, {(None, 'id'): 'id'})\n\
    >>> a.getValueByQName('id')\n\
    '42'\n\0";

static GET_NAME_QNAME_DOC: &[u8] = b"\
getNameByQName(name)\n\n\
Return the (namespace, localname) pair for a qualified XML name.\n\
\n\
    >>> import nodetree.sax\n\
    >>> a = nodetree.sax.AttributesNSImpl({('urn:x', 'a'): '1'}, {('urn:x', 'a'): 'x:a'})\n\
    >>> a.getNameByQName('x:a')\n\
    ('urn:x', 'a')\n\0";

static GET_QNAME_NAME_DOC: &[u8] = b"\
getQNameByName(name)\n\n\
Return the qualified XML name for a (namespace, localname) pair.\n\
\n\
    >>> import nodetree.sax\n\
    >>> a = nodetree.sax.AttributesNSImpl({('urn:x', 'a'): '1'}, {('urn:x', 'a'): 'x:a'})\n\
    >>> a.getQNameByName(('urn:x', 'a'))\n\
    'x:a'\n\0";

static GET_QNAMES_DOC: &[u8] = b"\
getQNames()\n\n\
Return the qualified names of all attributes.\n\
\n\
    >>> import nodetree.sax\n\
    >>> a = nodetree.sax.AttributesNSImpl({('urn:x', 'a'): '1'}, {('urn:x', 'a'): 'x:a'})\n\
    >>> list(a.getQNames())\n\
    ['x:a']\n\0";

static COPY_DOC: &[u8] = b"\
copy()\n\n\
Return a copy of this AttributesNSImpl.\n\
\n\
    >>> import nodetree.sax\n\
    >>> a = nodetree.sax.AttributesNSImpl({(None, 'k'): 'v'}, {(None, 'k'): 'k'})\n\
    >>> a.copy().getValueByQName('k')\n\
    'v'\n\0";

/// Helper to build an `AttributesNSImpl` from `(uri, local, qname, value)` tuples.
pub(crate) fn make_attrs_ns_impl(
    entries: &[(Option<&str>, &str, &str, &str)],
) -> Result<NodetreeVal, NodetreeResult> {
    let ad = new_dict();
    if ad.err != NodetreeErr::Ok {
        return Err(ad);
    }
    let Some(attrs_dict) = HostRef::from_val(&ad.val) else {
        return Err(NodetreeResult::err(
            NodetreeErr::RuntimeError,
            b"failed to create dict\0",
        ));
    };
    let qd = new_dict();
    if qd.err != NodetreeErr::Ok {
        return Err(qd);
    }
    let Some(qnames_dict) = HostRef::from_val(&qd.val) else {
        return Err(NodetreeResult::err(
            NodetreeErr::RuntimeError,
            b"failed to create dict\0",
        ));
    };
    for (uri, local, qname, value) in entries {
        let uri_v = match uri {
            Some(u) if !u.is_empty() => str_to_val(u),
            _ => NodetreeVal::none(),
        };
        let local_v = str_to_val(local);
        let key_res = new_tuple2(&uri_v, &local_v);
        if key_res.err != NodetreeErr::Ok {
            return Err(key_res);
        }
        let Some(key_ref) = HostRef::from_val(&key_res.val) else {
            return Err(NodetreeResult::err(
                NodetreeErr::RuntimeError,
                b"failed to create tuple\0",
            ));
        };
        let val_v = str_to_val(value);
        let qn_v = str_to_val(qname);
        let r1 = dict_set(attrs_dict.as_ptr(), &key_ref.as_val(), &val_v);
        if r1.err != NodetreeErr::Ok {
            return Err(r1);
        }
        let r2 = dict_set(qnames_dict.as_ptr(), &key_ref.as_val(), &qn_v);
        if r2.err != NodetreeErr::Ok {
            return Err(r2);
        }
    }
    let ptr = Box::into_raw(Box::new(AttributesState {
        attrs: attrs_dict,
        qnames: Some(qnames_dict),
    }));
    Ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn attrs_ns_new(argc: usize, argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"AttributesNSImpl(attrs, qnames) requires 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let Some(a_ref) = HostRef::from_val(&args[0]) else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected dict for attrs\0");
    };
    let Some(q_ref) = HostRef::from_val(&args[1]) else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected dict for qnames\0");
    };
    let ac = call_method(a_ref.as_ptr(), b"copy\0", &[]);
    if ac.err != NodetreeErr::Ok {
        return ac;
    }
    let qc = call_method(q_ref.as_ptr(), b"copy\0", &[]);
    if qc.err != NodetreeErr::Ok {
        return qc;
    }
    let Some(attrs_copied) = HostRef::from_val(&ac.val) else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"failed to copy attrs\0");
    };
    let Some(qnames_copied) = HostRef::from_val(&qc.val) else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"failed to copy qnames\0");
    };
    let ptr = Box::into_raw(Box::new(AttributesState {
        attrs: attrs_copied,
        qnames: Some(qnames_copied),
    }));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

fn find_ns_by_qname(qnames: &HostRef, target: &str) -> Option<HostRef> {
    struct Ctx<'a> {
        target: &'a str,
        found: Option<HostRef>,
    }
    unsafe extern "C" fn iter_cb(
        ctx: *mut c_void,
        k: *const NodetreeVal,
        v: *const NodetreeVal,
    ) -> bool {
        let c = &mut *ctx.cast::<Ctx<'_>>();
        let vv = &*v;
        if let Some(vs) = vv.as_utf8() {
            if vs == c.target {
                c.found = HostRef::from_val(&*k);
                return false;
            }
        }
        true
    }
    let mut ctx = Ctx {
        target,
        found: None,
    };
    let _ = dict_foreach(qnames.as_ptr(), iter_cb, (&raw mut ctx).cast());
    ctx.found
}

unsafe extern "C" fn attrs_ns_get_name_by_qname(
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
    let Some(qname) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str qname\0");
    };
    let st = &*handle.cast::<AttributesState>();
    let Some(qnames) = &st.qnames else {
        return NodetreeResult::err(NodetreeErr::KeyError, b"qname not found\0");
    };
    match find_ns_by_qname(qnames, qname) {
        Some(k) => NodetreeResult::ok(k.to_owned_val()),
        None => NodetreeResult::err(NodetreeErr::KeyError, b"qname not found\0"),
    }
}

unsafe extern "C" fn attrs_ns_get_value_by_qname(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getValueByQName() takes 1 argument\0",
        );
    }
    let Some(qname) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str qname\0");
    };
    let st = &*handle.cast::<AttributesState>();
    let Some(qnames) = &st.qnames else {
        return NodetreeResult::err(NodetreeErr::KeyError, b"qname not found\0");
    };
    let Some(k) = find_ns_by_qname(qnames, qname) else {
        return NodetreeResult::err(NodetreeErr::KeyError, b"qname not found\0");
    };
    let kv = k.as_val();
    call_method(st.attrs.as_ptr(), b"__getitem__\0", &[kv])
}

unsafe extern "C" fn attrs_ns_get_qname_by_name(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getQNameByName() takes 1 argument\0",
        );
    }
    let st = &*handle.cast::<AttributesState>();
    let Some(qnames) = &st.qnames else {
        return NodetreeResult::err(NodetreeErr::KeyError, b"name not found\0");
    };
    call_method(qnames.as_ptr(), b"__getitem__\0", &[*argv])
}

unsafe extern "C" fn attrs_ns_get_qnames(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getQNames() takes 0 arguments\0");
    }
    let st = &*handle.cast::<AttributesState>();
    let Some(qnames) = &st.qnames else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"qnames missing\0");
    };
    call_method(qnames.as_ptr(), b"values\0", &[])
}

unsafe extern "C" fn attrs_ns_copy(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"copy() takes 0 arguments\0");
    }
    let st = &*handle.cast::<AttributesState>();
    let ac = call_method(st.attrs.as_ptr(), b"copy\0", &[]);
    if ac.err != NodetreeErr::Ok {
        return ac;
    }
    let Some(attrs_copied) = HostRef::from_val(&ac.val) else {
        return NodetreeResult::err(NodetreeErr::RuntimeError, b"failed to copy attrs\0");
    };
    let qnames_copied = match &st.qnames {
        Some(q) => {
            let qc = call_method(q.as_ptr(), b"copy\0", &[]);
            if qc.err != NodetreeErr::Ok {
                return qc;
            }
            HostRef::from_val(&qc.val)
        }
        None => None,
    };
    let ptr = Box::into_raw(Box::new(AttributesState {
        attrs: attrs_copied,
        qnames: qnames_copied,
    }));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(
        b"getValueByQName\0",
        GET_VALUE_QNAME_DOC,
        attrs_ns_get_value_by_qname,
    ),
    NodetreeMethodDef::new(
        b"getNameByQName\0",
        GET_NAME_QNAME_DOC,
        attrs_ns_get_name_by_qname,
    ),
    NodetreeMethodDef::new(
        b"getQNameByName\0",
        GET_QNAME_NAME_DOC,
        attrs_ns_get_qname_by_name,
    ),
    NodetreeMethodDef::new(b"getQNames\0", GET_QNAMES_DOC, attrs_ns_get_qnames),
    NodetreeMethodDef::new(b"copy\0", COPY_DOC, attrs_ns_copy),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.AttributesNSImpl`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"AttributesNSImpl\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.AttributesNSImpl\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(attrs_ns_new),
    free_fn: Some(attrs_free),
    str_fn: None,
    len_fn: Some(attrs_len),
    contains_fn: Some(AttributesImpl::attrs_contains_safe),
    getitem_fn: Some(attrs_getitem),
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &AttributesImpl::TYPE_DEF,
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
