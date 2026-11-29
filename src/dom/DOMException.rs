use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeKwName, NodetreeMethodDef, NodetreePropDef, NodetreeResult,
    NodetreeTypeDef, NodetreeVal, NodetreeValTag,
};
use crate::sax::host::{get_attr, set_attr};

pub const INDEX_SIZE_ERR: isize = 1;
pub const DOMSTRING_SIZE_ERR: isize = 2;
pub const HIERARCHY_REQUEST_ERR: isize = 3;
pub const WRONG_DOCUMENT_ERR: isize = 4;
pub const INVALID_CHARACTER_ERR: isize = 5;
pub const NO_DATA_ALLOWED_ERR: isize = 6;
pub const NO_MODIFICATION_ALLOWED_ERR: isize = 7;
pub const NOT_FOUND_ERR: isize = 8;
pub const NOT_SUPPORTED_ERR: isize = 9;
pub const INUSE_ATTRIBUTE_ERR: isize = 10;
pub const INVALID_STATE_ERR: isize = 11;
pub const SYNTAX_ERR: isize = 12;
pub const INVALID_MODIFICATION_ERR: isize = 13;
pub const NAMESPACE_ERR: isize = 14;
pub const INVALID_ACCESS_ERR: isize = 15;
pub const VALIDATION_ERR: isize = 16;

static DOC: &[u8] = b"\
DOMException(msg='', code=0)\n\
\n\
Base class for all DOM exceptions.\n\
\n\
    >>> import nodetree.dom\n\
    >>> e = nodetree.dom.DOMException('bad node', nodetree.dom.NOT_FOUND_ERR)\n\
    >>> e.code\n\
    8\n\
    >>> str(e)\n\
    'bad node'\n\0";

static KW_NAMES: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"msg\0"),
    NodetreeKwName::from_bytes(b"code\0"),
    NodetreeKwName::NULL,
];

unsafe extern "C" fn dom_exc_init(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    let args = if argc > 0 && !argv.is_null() {
        core::slice::from_raw_parts(argv, argc)
    } else {
        &[]
    };
    let msg = if !args.is_empty() && args[0].tag != NodetreeValTag::Unset {
        args[0]
    } else {
        NodetreeVal::static_str("")
    };
    let code = if args.len() >= 2 && args[1].tag != NodetreeValTag::Unset {
        args[1]
    } else {
        NodetreeVal::int(0)
    };
    let r = set_attr(handle, b"_msg\0", &msg);
    if r.err != NodetreeErr::Ok {
        return r;
    }
    set_attr(handle, b"code\0", &code)
}

unsafe extern "C" fn dom_exc_str(handle: *const c_void) -> NodetreeResult {
    let r = get_attr(handle.cast_mut(), b"_msg\0");
    if r.err != NodetreeErr::Ok {
        return NodetreeResult::ok(NodetreeVal::static_str(""));
    }
    r
}

static METHODS: &[NodetreeMethodDef] = &[NodetreeMethodDef::SENTINEL];
static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.dom.DOMException`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"DOMException\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom.DOMException\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: None,
    free_fn: None,
    str_fn: Some(dom_exc_str),
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: true,
    basetype: true,
    init_fn: Some(dom_exc_init),
    new_kw_names: KW_NAMES.as_ptr(),
};

macro_rules! dom_exc_sub {
    ($mod_name:ident, $name:expr, $full_name:expr, $doc:expr, $code:expr) => {
        pub mod $mod_name {
            use super::*;
            static SUB_DOC: &[u8] = $doc;
            unsafe extern "C" fn sub_init(
                handle: *mut c_void,
                argc: usize,
                argv: *const NodetreeVal,
            ) -> NodetreeResult {
                let args = if argc > 0 && !argv.is_null() {
                    core::slice::from_raw_parts(argv, argc)
                } else {
                    &[]
                };
                let msg = if !args.is_empty() && args[0].tag != NodetreeValTag::Unset {
                    args[0]
                } else {
                    NodetreeVal::static_str("")
                };
                let r = set_attr(handle, b"_msg\0", &msg);
                if r.err != NodetreeErr::Ok {
                    return r;
                }
                set_attr(handle, b"code\0", &NodetreeVal::int($code))
            }
            pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
                name: $name.as_ptr().cast::<c_char>(),
                full_name: $full_name.as_ptr().cast::<c_char>(),
                doc: SUB_DOC.as_ptr().cast::<c_char>(),
                accepts_stream: false,
                new_fn: None,
                free_fn: None,
                str_fn: Some(dom_exc_str),
                len_fn: None,
                contains_fn: None,
                getitem_fn: None,
                setitem_fn: None,
                methods: METHODS.as_ptr(),
                props: PROPS.as_ptr(),
                base_type: &super::TYPE_DEF,
                is_exception: true,
                basetype: true,
                init_fn: Some(sub_init),
                new_kw_names: ptr::null(),
            };
        }
    };
}

dom_exc_sub!(
    IndexSizeErr,
    b"IndexSizeErr\0",
    b"nodetree.dom.IndexSizeErr\0",
    b"DOMException raised when an index or size is negative or out of range.\n\n    >>> import nodetree.dom\n    >>> nodetree.dom.IndexSizeErr('bad index').code\n    1\n\0",
    INDEX_SIZE_ERR
);
dom_exc_sub!(
    HierarchyRequestErr,
    b"HierarchyRequestErr\0",
    b"nodetree.dom.HierarchyRequestErr\0",
    b"DOMException raised when a node is inserted somewhere it doesn't belong.\n\n    >>> import nodetree.dom\n    >>> nodetree.dom.HierarchyRequestErr('invalid child').code\n    3\n\0",
    HIERARCHY_REQUEST_ERR
);
dom_exc_sub!(
    WrongDocumentErr,
    b"WrongDocumentErr\0",
    b"nodetree.dom.WrongDocumentErr\0",
    b"DOMException raised when a node is used in a different document than its owner.\n\n    >>> import nodetree.dom\n    >>> nodetree.dom.WrongDocumentErr('wrong doc').code\n    4\n\0",
    WRONG_DOCUMENT_ERR
);
dom_exc_sub!(
    InvalidCharacterErr,
    b"InvalidCharacterErr\0",
    b"nodetree.dom.InvalidCharacterErr\0",
    b"DOMException raised when an invalid or illegal XML character is specified.\n\n    >>> import nodetree.dom\n    >>> nodetree.dom.InvalidCharacterErr('bad char').code\n    5\n\0",
    INVALID_CHARACTER_ERR
);
dom_exc_sub!(
    NotFoundErr,
    b"NotFoundErr\0",
    b"nodetree.dom.NotFoundErr\0",
    b"DOMException raised when a referenced node does not exist.\n\n    >>> import nodetree.dom\n    >>> nodetree.dom.NotFoundErr('missing').code\n    8\n\0",
    NOT_FOUND_ERR
);
dom_exc_sub!(
    NotSupportedErr,
    b"NotSupportedErr\0",
    b"nodetree.dom.NotSupportedErr\0",
    b"DOMException raised when the implementation does not support the requested operation.\n\n    >>> import nodetree.dom\n    >>> nodetree.dom.NotSupportedErr('unsupported').code\n    9\n\0",
    NOT_SUPPORTED_ERR
);
dom_exc_sub!(
    InuseAttributeErr,
    b"InuseAttributeErr\0",
    b"nodetree.dom.InuseAttributeErr\0",
    b"DOMException raised when an attribute already in use is added elsewhere.\n\n    >>> import nodetree.dom\n    >>> nodetree.dom.InuseAttributeErr('in use').code\n    10\n\0",
    INUSE_ATTRIBUTE_ERR
);
dom_exc_sub!(
    InvalidStateErr,
    b"InvalidStateErr\0",
    b"nodetree.dom.InvalidStateErr\0",
    b"DOMException raised when an object is not in a valid state.\n\n    >>> import nodetree.dom\n    >>> nodetree.dom.InvalidStateErr('bad state').code\n    11\n\0",
    INVALID_STATE_ERR
);
dom_exc_sub!(
    SyntaxErr,
    b"SyntaxErr\0",
    b"nodetree.dom.SyntaxErr\0",
    b"DOMException raised when an invalid or illegal string is specified.\n\n    >>> import nodetree.dom\n    >>> nodetree.dom.SyntaxErr('syntax').code\n    12\n\0",
    SYNTAX_ERR
);
dom_exc_sub!(
    NamespaceErr,
    b"NamespaceErr\0",
    b"nodetree.dom.NamespaceErr\0",
    b"DOMException raised when an operation violates XML namespace rules.\n\n    >>> import nodetree.dom\n    >>> nodetree.dom.NamespaceErr('bad ns').code\n    14\n\0",
    NAMESPACE_ERR
);
dom_exc_sub!(
    ValidationErr,
    b"ValidationErr\0",
    b"nodetree.dom.ValidationErr\0",
    b"DOMException raised when a schema or validation check fails.\n\n    >>> import nodetree.dom\n    >>> nodetree.dom.ValidationErr('invalid').code\n    16\n\0",
    VALIDATION_ERR
);
