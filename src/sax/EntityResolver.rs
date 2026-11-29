use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
};

static DOC: &[u8] = b"\
EntityResolver()\n\
\n\
Basic interface for resolving external entities.\n\
\n\
    >>> import nodetree.sax\n\
    >>> r = nodetree.sax.EntityResolver()\n\
    >>> r.resolveEntity(None, 'http://example.com/a.dtd')\n\
    'http://example.com/a.dtd'\n\0";

static RESOLVE_DOC: &[u8] = b"\
resolveEntity(publicId, systemId)\n\n\
Resolve the system identifier of an entity.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.EntityResolver().resolveEntity('-//test', 'test.dtd')\n\
    'test.dtd'\n\0";

struct EntityResolverState;

unsafe extern "C" fn er_new(argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"EntityResolver() takes 0 arguments\0",
        );
    }
    let ptr = Box::into_raw(Box::new(EntityResolverState));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn er_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<EntityResolverState>()));
    }
}

unsafe extern "C" fn er_resolve(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"resolveEntity() takes 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    NodetreeResult::ok(args[1])
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"resolveEntity\0", RESOLVE_DOC, er_resolve),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.EntityResolver`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"EntityResolver\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.EntityResolver\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(er_new),
    free_fn: Some(er_free),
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
