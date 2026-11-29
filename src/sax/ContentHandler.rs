use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
};

static DOC: &[u8] = b"\
ContentHandler()\n\
\n\
Interface for receiving logical document content events.\n\
\n\
    >>> import nodetree.sax\n\
    >>> class MyHandler(nodetree.sax.ContentHandler):\n\
    ...     def __init__(self):\n\
    ...         self.events = []\n\
    ...     def startElement(self, name, attrs):\n\
    ...         self.events.append(('start', name, dict(attrs.items())))\n\
    ...     def characters(self, content):\n\
    ...         self.events.append(('text', content))\n\
    ...     def endElement(self, name):\n\
    ...         self.events.append(('end', name))\n\
    >>> h = MyHandler()\n\
    >>> nodetree.sax.parseString('<a x=\"1\">hi</a>', h)\n\
    >>> h.events\n\
    [('start', 'a', {'x': '1'}), ('text', 'hi'), ('end', 'a')]\n\0";

static SET_LOCATOR_DOC: &[u8] = b"\
setDocumentLocator(locator)\n\n\
Receive an object for locating the origin of SAX document events.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().setDocumentLocator(nodetree.sax.Locator())\n\0";

static START_DOC_DOC: &[u8] = b"\
startDocument()\n\n\
Receive notification of the beginning of a document.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().startDocument()\n\0";

static END_DOC_DOC: &[u8] = b"\
endDocument()\n\n\
Receive notification of the end of a document.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().endDocument()\n\0";

static START_PREFIX_DOC: &[u8] = b"\
startPrefixMapping(prefix, uri)\n\n\
Begin the scope of a prefix-URI Namespace mapping.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().startPrefixMapping('ns', 'urn:example')\n\0";

static END_PREFIX_DOC: &[u8] = b"\
endPrefixMapping(prefix)\n\n\
End the scope of a prefix-URI mapping.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().endPrefixMapping('ns')\n\0";

static START_ELEM_DOC: &[u8] = b"\
startElement(name, attrs)\n\n\
Receive notification of the beginning of an element.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().startElement('a', nodetree.sax.AttributesImpl({}))\n\0";

static END_ELEM_DOC: &[u8] = b"\
endElement(name)\n\n\
Receive notification of the end of an element.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().endElement('a')\n\0";

static START_ELEM_NS_DOC: &[u8] = b"\
startElementNS(name, qname, attrs)\n\n\
Receive notification of the beginning of an element in namespace mode.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().startElementNS(('urn:x', 'a'), 'x:a', nodetree.sax.AttributesImpl({}))\n\0";

static END_ELEM_NS_DOC: &[u8] = b"\
endElementNS(name, qname)\n\n\
Receive notification of the end of an element in namespace mode.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().endElementNS(('urn:x', 'a'), 'x:a')\n\0";

static CHARS_DOC: &[u8] = b"\
characters(content)\n\n\
Receive notification of character data.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().characters('hello')\n\0";

static IGNORABLE_WS_DOC: &[u8] = b"\
ignorableWhitespace(whitespace)\n\n\
Receive notification of ignorable whitespace in element content.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().ignorableWhitespace('  ')\n\0";

static PI_DOC: &[u8] = b"\
processingInstruction(target, data)\n\n\
Receive notification of a processing instruction.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().processingInstruction('pi', 'data')\n\0";

static SKIPPED_ENTITY_DOC: &[u8] = b"\
skippedEntity(name)\n\n\
Receive notification of a skipped entity.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.ContentHandler().skippedEntity('nbsp')\n\0";

struct ContentHandlerState;

unsafe extern "C" fn ch_new(argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"ContentHandler() takes 0 arguments\0",
        );
    }
    let ptr = Box::into_raw(Box::new(ContentHandlerState));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn ch_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<ContentHandlerState>()));
    }
}

unsafe extern "C" fn noop_0(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"method takes 0 arguments\0");
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn noop_1(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"method takes 1 argument\0");
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn noop_2(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"method takes 2 arguments\0");
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn noop_3(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 3 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"method takes 3 arguments\0");
    }
    NodetreeResult::ok_none()
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"setDocumentLocator\0", SET_LOCATOR_DOC, noop_1),
    NodetreeMethodDef::new(b"startDocument\0", START_DOC_DOC, noop_0),
    NodetreeMethodDef::new(b"endDocument\0", END_DOC_DOC, noop_0),
    NodetreeMethodDef::new(b"startPrefixMapping\0", START_PREFIX_DOC, noop_2),
    NodetreeMethodDef::new(b"endPrefixMapping\0", END_PREFIX_DOC, noop_1),
    NodetreeMethodDef::new(b"startElement\0", START_ELEM_DOC, noop_2),
    NodetreeMethodDef::new(b"endElement\0", END_ELEM_DOC, noop_1),
    NodetreeMethodDef::new(b"startElementNS\0", START_ELEM_NS_DOC, noop_3),
    NodetreeMethodDef::new(b"endElementNS\0", END_ELEM_NS_DOC, noop_2),
    NodetreeMethodDef::new(b"characters\0", CHARS_DOC, noop_1),
    NodetreeMethodDef::new(b"ignorableWhitespace\0", IGNORABLE_WS_DOC, noop_1),
    NodetreeMethodDef::new(b"processingInstruction\0", PI_DOC, noop_2),
    NodetreeMethodDef::new(b"skippedEntity\0", SKIPPED_ENTITY_DOC, noop_1),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.ContentHandler`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"ContentHandler\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.ContentHandler\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(ch_new),
    free_fn: Some(ch_free),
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
