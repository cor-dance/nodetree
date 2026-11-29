use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeKwName, NodetreeMethodDef, NodetreePropDef, NodetreeResult,
    NodetreeTypeDef, NodetreeVal, NodetreeValTag,
};

use super::host::{call_method, discard_result, HostRef};
use super::XMLReader::{self, xmlreader_free, XMLReaderState};

static DOC: &[u8] = b"\
XMLFilterBase(parent=None)\n\
\n\
Base class for SAX2 filters that sit between an XMLReader and client handlers.\n\
\n\
    >>> import io, nodetree.sax\n\
    >>> class UpperFilter(nodetree.sax.XMLFilterBase):\n\
    ...     def characters(self, content):\n\
    ...         super().characters(content.upper())\n\
    >>> parent = nodetree.sax.make_parser()\n\
    >>> flt = UpperFilter(parent)\n\
    >>> buf = io.StringIO()\n\
    >>> flt.setContentHandler(nodetree.sax.XMLGenerator(buf))\n\
    >>> flt.parse(io.StringIO('<a>hello</a>'))\n\
    >>> 'HELLO' in buf.getvalue()\n\
    True\n\0";

static GET_PARENT_DOC: &[u8] = b"\
getParent()\n\n\
Return the parent XMLReader, or None if not set.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.XMLFilterBase().getParent() is None\n\
    True\n\0";

static SET_PARENT_DOC: &[u8] = b"\
setParent(parent)\n\n\
Set the parent XMLReader.\n\
\n\
    >>> import nodetree.sax\n\
    >>> f = nodetree.sax.XMLFilterBase()\n\
    >>> p = nodetree.sax.make_parser()\n\
    >>> f.setParent(p)\n\
    >>> f.getParent() is p\n\
    True\n\0";

static PARSE_DOC: &[u8] = b"\
parse(source)\n\n\
Parse a document through the parent XMLReader.\n\
\n\
    >>> import io, nodetree.sax\n\
    >>> f = nodetree.sax.XMLFilterBase(nodetree.sax.make_parser())\n\
    >>> f.parse(io.StringIO('<a/>'))\n\0";

static NEW_KW_NAMES: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"parent\0"),
    NodetreeKwName::NULL,
];

#[repr(C)]
struct FilterRepr {
    reader: XMLReaderState,
    parent: Option<HostRef>,
    self_ptr: *mut c_void,
}

unsafe extern "C" fn filter_new(argc: usize, argv: *const NodetreeVal) -> NodetreeResult {
    if argc > 1 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"XMLFilterBase() takes at most 1 argument\0",
        );
    }
    let parent = if argc == 1 && !argv.is_null() {
        let arg = &*argv;
        if arg.tag == NodetreeValTag::None || arg.tag == NodetreeValTag::Unset {
            None
        } else {
            HostRef::from_val(arg)
        }
    } else {
        None
    };
    let ptr = Box::into_raw(Box::new(FilterRepr {
        reader: XMLReaderState::new(),
        parent,
        self_ptr: ptr::null_mut(),
    }));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn filter_init(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc == 1 && !argv.is_null() && !handle.is_null() {
        let st = &mut *handle.cast::<FilterRepr>();
        st.self_ptr = (*argv).ptr;
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn filter_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<FilterRepr>()));
    }
    let _ = xmlreader_free;
}

unsafe extern "C" fn filter_get_parent(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getParent() takes 0 arguments\0");
    }
    let st = &*handle.cast::<FilterRepr>();
    match &st.parent {
        Some(p) => NodetreeResult::ok(p.to_owned_val()),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn filter_set_parent(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"setParent() takes 1 argument\0");
    }
    let st = &mut *handle.cast::<FilterRepr>();
    let arg = &*argv;
    st.parent = if arg.tag == NodetreeValTag::None {
        None
    } else {
        HostRef::from_val(arg)
    };
    NodetreeResult::ok_none()
}

unsafe extern "C" fn filter_parse(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"parse() takes 1 argument\0");
    }
    let st = &*handle.cast::<FilterRepr>();
    let Some(parent) = st.parent.as_ref() else {
        return NodetreeResult::err(
            NodetreeErr::RuntimeError,
            b"XMLFilterBase has no parent XMLReader\0",
        );
    };
    if !st.self_ptr.is_null() {
        let self_v = NodetreeVal::pyobj(st.self_ptr, false);
        for meth in [
            b"setContentHandler\0".as_slice(),
            b"setErrorHandler\0".as_slice(),
            b"setDTDHandler\0".as_slice(),
            b"setEntityResolver\0".as_slice(),
        ] {
            let r = call_method(parent.as_ptr(), meth, &[self_v]);
            if r.err != NodetreeErr::Ok {
                return r;
            }
            let _ = discard_result(r);
        }
    }
    let r = call_method(parent.as_ptr(), b"parse\0", &[*argv]);
    discard_result(r)
}

macro_rules! forward_ch {
    ($fn_name:ident, $meth:expr, $n:expr) => {
        unsafe extern "C" fn $fn_name(
            handle: *mut c_void,
            argc: usize,
            argv: *const NodetreeVal,
        ) -> NodetreeResult {
            if argc != $n {
                return NodetreeResult::err(NodetreeErr::TypeError, b"wrong argument count\0");
            }
            let st = &*handle.cast::<FilterRepr>();
            let Some(ch) = st.reader.content_handler.as_ref() else {
                return NodetreeResult::ok_none();
            };
            let args = if $n == 0 || argv.is_null() {
                &[]
            } else {
                core::slice::from_raw_parts(argv, $n)
            };
            discard_result(call_method(ch.as_ptr(), $meth, args))
        }
    };
}

forward_ch!(flt_set_loc, b"setDocumentLocator\0", 1);
forward_ch!(flt_start_doc, b"startDocument\0", 0);
forward_ch!(flt_end_doc, b"endDocument\0", 0);
forward_ch!(flt_start_prefix, b"startPrefixMapping\0", 2);
forward_ch!(flt_end_prefix, b"endPrefixMapping\0", 1);
forward_ch!(flt_start_elem, b"startElement\0", 2);
forward_ch!(flt_end_elem, b"endElement\0", 1);
forward_ch!(flt_start_elem_ns, b"startElementNS\0", 3);
forward_ch!(flt_end_elem_ns, b"endElementNS\0", 2);
forward_ch!(flt_chars, b"characters\0", 1);
forward_ch!(flt_ws, b"ignorableWhitespace\0", 1);
forward_ch!(flt_pi, b"processingInstruction\0", 2);
forward_ch!(flt_skipped, b"skippedEntity\0", 1);

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"getParent\0", GET_PARENT_DOC, filter_get_parent),
    NodetreeMethodDef::new(b"setParent\0", SET_PARENT_DOC, filter_set_parent),
    NodetreeMethodDef::new(b"parse\0", PARSE_DOC, filter_parse),
    NodetreeMethodDef::new(b"setDocumentLocator\0", b"Forward setDocumentLocator.\0", flt_set_loc),
    NodetreeMethodDef::new(b"startDocument\0", b"Forward startDocument.\0", flt_start_doc),
    NodetreeMethodDef::new(b"endDocument\0", b"Forward endDocument.\0", flt_end_doc),
    NodetreeMethodDef::new(b"startPrefixMapping\0", b"Forward startPrefixMapping.\0", flt_start_prefix),
    NodetreeMethodDef::new(b"endPrefixMapping\0", b"Forward endPrefixMapping.\0", flt_end_prefix),
    NodetreeMethodDef::new(b"startElement\0", b"Forward startElement.\0", flt_start_elem),
    NodetreeMethodDef::new(b"endElement\0", b"Forward endElement.\0", flt_end_elem),
    NodetreeMethodDef::new(b"startElementNS\0", b"Forward startElementNS.\0", flt_start_elem_ns),
    NodetreeMethodDef::new(b"endElementNS\0", b"Forward endElementNS.\0", flt_end_elem_ns),
    NodetreeMethodDef::new(b"characters\0", b"Forward characters.\0", flt_chars),
    NodetreeMethodDef::new(b"ignorableWhitespace\0", b"Forward ignorableWhitespace.\0", flt_ws),
    NodetreeMethodDef::new(b"processingInstruction\0", b"Forward processingInstruction.\0", flt_pi),
    NodetreeMethodDef::new(b"skippedEntity\0", b"Forward skippedEntity.\0", flt_skipped),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.XMLFilterBase`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"XMLFilterBase\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.XMLFilterBase\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(filter_new),
    free_fn: Some(filter_free),
    str_fn: None,
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &XMLReader::TYPE_DEF,
    is_exception: false,
    basetype: true,
    init_fn: Some(filter_init),
    new_kw_names: NEW_KW_NAMES.as_ptr(),
};
