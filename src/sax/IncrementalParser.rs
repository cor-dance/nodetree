use alloc::boxed::Box;
use core::ffi::{c_char, c_void};

use crate::ffi::{
    NodetreeErr, NodetreeKwName, NodetreeMethodDef, NodetreePropDef, NodetreeResult,
    NodetreeTypeDef, NodetreeVal, NodetreeValTag,
};

use super::XMLReader::{self, xmlreader_free, XMLReaderState};

static DOC: &[u8] = b"\
IncrementalParser(bufsize=65536)\n\
\n\
Incremental XML parser that processes chunks fed via feed() and close().\n\
\n\
    >>> import nodetree.sax\n\
    >>> class H(nodetree.sax.ContentHandler):\n\
    ...     def __init__(self):\n\
    ...         self.text = []\n\
    ...     def characters(self, s):\n\
    ...         self.text.append(s)\n\
    >>> p = nodetree.sax.IncrementalParser()\n\
    >>> h = H()\n\
    >>> p.setContentHandler(h)\n\
    >>> p.feed(b'<msg>hel')\n\
    >>> p.feed(b'lo</msg>')\n\
    >>> p.close()\n\
    >>> ''.join(h.text)\n\
    'hello'\n\0";

static FEED_DOC: &[u8] = b"\
feed(data)\n\n\
Feed a chunk of XML data (str or bytes) to the parser.\n\
\n\
    >>> import nodetree.sax\n\
    >>> p = nodetree.sax.IncrementalParser()\n\
    >>> p.feed('<a/>')\n\
    >>> p.close()\n\0";

static CLOSE_DOC: &[u8] = b"\
close()\n\n\
Signal end-of-input, flush remaining events, and reset the parser.\n\
\n\
    >>> import nodetree.sax\n\
    >>> p = nodetree.sax.IncrementalParser()\n\
    >>> p.feed('<root/>')\n\
    >>> p.close()\n\0";

static RESET_DOC: &[u8] = b"\
reset()\n\n\
Reset the parser so it can parse a new document.\n\
\n\
    >>> import nodetree.sax\n\
    >>> p = nodetree.sax.IncrementalParser()\n\
    >>> p.feed('<a/>')\n\
    >>> p.reset()\n\
    >>> p.feed('<b/>')\n\
    >>> p.close()\n\0";

static NEW_KW_NAMES: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"bufsize\0"),
    NodetreeKwName::NULL,
];

unsafe extern "C" fn inc_new(argc: usize, argv: *const NodetreeVal) -> NodetreeResult {
    if argc > 1 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"IncrementalParser() takes at most 1 argument\0",
        );
    }
    if argc == 1 && !argv.is_null() {
        let arg = &*argv;
        if arg.tag != NodetreeValTag::Unset && arg.tag != NodetreeValTag::Int {
            return NodetreeResult::err(NodetreeErr::TypeError, b"bufsize must be an int\0");
        }
    }
    let ptr = Box::into_raw(Box::new(XMLReaderState::new()));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn inc_feed(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"feed() takes 1 argument\0");
    }
    let Some(bytes) = (&*argv).as_bytes() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"feed() expects str or bytes\0");
    };
    let st = &mut *handle.cast::<XMLReaderState>();
    st.feed_bytes(bytes, false)
}

unsafe extern "C" fn inc_close(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"close() takes 0 arguments\0");
    }
    let st = &mut *handle.cast::<XMLReaderState>();
    let r = st.feed_bytes(&[], true);
    st.reset_engine();
    r
}

unsafe extern "C" fn inc_reset(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"reset() takes 0 arguments\0");
    }
    let st = &mut *handle.cast::<XMLReaderState>();
    st.reset_engine();
    NodetreeResult::ok_none()
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"feed\0", FEED_DOC, inc_feed),
    NodetreeMethodDef::new(b"close\0", CLOSE_DOC, inc_close),
    NodetreeMethodDef::new(b"reset\0", RESET_DOC, inc_reset),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.IncrementalParser`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"IncrementalParser\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.IncrementalParser\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(inc_new),
    free_fn: Some(xmlreader_free),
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
    init_fn: None,
    new_kw_names: NEW_KW_NAMES.as_ptr(),
};
