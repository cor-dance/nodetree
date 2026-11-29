use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{c_char, c_void};

use crate::ffi::{
    NodetreeConstDef, NodetreeErr, NodetreeKwName, NodetreeMethodDef, NodetreeModuleDef,
    NodetreeModulePtr, NodetreeResult, NodetreeTypePtr, NodetreeVal, NodetreeValTag,
};

#[allow(non_snake_case)]
pub mod AttributesImpl;
#[allow(non_snake_case)]
pub mod AttributesNSImpl;
#[allow(non_snake_case)]
pub mod ContentHandler;
#[allow(non_snake_case)]
pub mod DTDHandler;
#[allow(non_snake_case)]
pub mod EntityResolver;
#[allow(non_snake_case)]
pub mod ErrorHandler;
#[allow(non_snake_case)]
pub mod IncrementalParser;
#[allow(non_snake_case)]
pub mod InputSource;
#[allow(non_snake_case)]
pub mod LexicalHandler;
#[allow(non_snake_case)]
pub mod Locator;
#[allow(non_snake_case)]
pub mod SAXException;
#[allow(non_snake_case)]
pub mod SAXNotRecognizedException;
#[allow(non_snake_case)]
pub mod SAXNotSupportedException;
#[allow(non_snake_case)]
pub mod SAXParseException;
#[allow(non_snake_case)]
pub mod SAXReaderNotAvailable;
#[allow(non_snake_case)]
pub mod XMLFilterBase;
#[allow(non_snake_case)]
pub mod XMLGenerator;
#[allow(non_snake_case)]
pub mod XMLReader;
pub mod host;

use host::{dict_foreach, str_to_val, HostRef};
use InputSource::InputSourceState;
use XMLReader::{
    XMLReaderState, FEATURE_EXTERNAL_GES, FEATURE_EXTERNAL_PES, FEATURE_NAMESPACES,
    FEATURE_NAMESPACE_PREFIXES, FEATURE_STRING_INTERNING, FEATURE_VALIDATION, PROPERTY_ENCODING,
    PROPERTY_LEXICAL_HANDLER,
};

static SAX_DOC: &[u8] = b"\
Layer 1 streaming event interface (SAX) for XML and EXI.\n\
\n\
Mirrors Python's standard library ``xml.sax`` API on top of libexi.\n\
\n\
    >>> import io, nodetree.sax\n\
    >>> buf = io.StringIO()\n\
    >>> gen = nodetree.sax.XMLGenerator(buf)\n\
    >>> nodetree.sax.parseString('<a x=\"1\">hi</a>', gen)\n\
    >>> buf.getvalue()\n\
    '<?xml version=\"1.0\" encoding=\"iso-8859-1\"?>\\n<a x=\"1\">hi</a>'\n\0";

static MAKE_PARSER_DOC: &[u8] = b"\
make_parser(parser_list=())\n\n\
Create and return a new SAX XMLReader parser.\n\
\n\
    >>> import nodetree.sax\n\
    >>> p = nodetree.sax.make_parser()\n\
    >>> isinstance(p, nodetree.sax.XMLReader)\n\
    True\n\0";

static PARSE_DOC: &[u8] = b"\
parse(source, handler, errorHandler=None)\n\n\
Parse an XML document from a filename, InputSource, or file-like object.\n\
\n\
    >>> import io, nodetree.sax\n\
    >>> buf = io.StringIO()\n\
    >>> nodetree.sax.parse(io.BytesIO(b'<root><child/></root>'), nodetree.sax.XMLGenerator(buf))\n\
    >>> buf.getvalue()\n\
    '<?xml version=\"1.0\" encoding=\"iso-8859-1\"?>\\n<root><child/></root>'\n\0";

static PARSE_STRING_DOC: &[u8] = b"\
parseString(string, handler, errorHandler=None)\n\n\
Parse an XML document from a string or bytes object.\n\
\n\
    >>> import io, nodetree.sax\n\
    >>> buf = io.StringIO()\n\
    >>> nodetree.sax.parseString('<msg>ok</msg>', nodetree.sax.XMLGenerator(buf))\n\
    >>> buf.getvalue()\n\
    '<?xml version=\"1.0\" encoding=\"iso-8859-1\"?>\\n<msg>ok</msg>'\n\0";

static ESCAPE_DOC: &[u8] = b"\
escape(data, entities={})\n\n\
Escape '&', '<', and '>' in a string of data.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.escape('a < b & c > d')\n\
    'a &lt; b &amp; c &gt; d'\n\0";

static UNESCAPE_DOC: &[u8] = b"\
unescape(data, entities={})\n\n\
Unescape '&amp;', '&lt;', and '&gt;' in a string of data.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.unescape('a &lt; b &amp; c &gt; d')\n\
    'a < b & c > d'\n\0";

static QUOTEATTR_DOC: &[u8] = b"\
quoteattr(data, entities={})\n\n\
Escape and quote an attribute value.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.quoteattr('say \"hi\"')\n\
    '\\'say \"hi\"\\''\n\0";

static PREPARE_IS_DOC: &[u8] = b"\
prepare_input_source(source, base='')\n\n\
Turn a filename, file-like object, or InputSource into an InputSource.\n\
\n\
    >>> import nodetree.sax\n\
    >>> src = nodetree.sax.prepare_input_source('doc.xml')\n\
    >>> src.getSystemId()\n\
    'doc.xml'\n\0";

static KW_MAKE_PARSER: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"parser_list\0"),
    NodetreeKwName::NULL,
];
static KW_PARSE: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"source\0"),
    NodetreeKwName::from_bytes(b"handler\0"),
    NodetreeKwName::from_bytes(b"errorHandler\0"),
    NodetreeKwName::NULL,
];
static KW_PARSE_STRING: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"string\0"),
    NodetreeKwName::from_bytes(b"handler\0"),
    NodetreeKwName::from_bytes(b"errorHandler\0"),
    NodetreeKwName::NULL,
];
static KW_ENTITIES: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"data\0"),
    NodetreeKwName::from_bytes(b"entities\0"),
    NodetreeKwName::NULL,
];
static KW_PREPARE: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"source\0"),
    NodetreeKwName::from_bytes(b"base\0"),
    NodetreeKwName::NULL,
];

unsafe extern "C" fn fn_make_parser(
    _handle: *mut c_void,
    _argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    let ptr = Box::into_raw(Box::new(XMLReaderState::new()));
    NodetreeResult::ok(NodetreeVal::obj(
        ptr.cast::<c_void>(),
        &XMLReader::TYPE_DEF,
    ))
}

unsafe extern "C" fn fn_parse(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"parse(source, handler) requires at least 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, argc);
    if args[0].tag == NodetreeValTag::Unset || args[1].tag == NodetreeValTag::Unset {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"parse(source, handler) missing required arguments\0",
        );
    }
    let mut reader = XMLReaderState::new();
    reader.content_handler = HostRef::from_val(&args[1]);
    if args.len() >= 3 && args[2].tag != NodetreeValTag::None && args[2].tag != NodetreeValTag::Unset
    {
        reader.error_handler = HostRef::from_val(&args[2]);
    }
    reader.parse_source(&args[0])
}

unsafe extern "C" fn fn_parse_string(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"parseString(string, handler) requires at least 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, argc);
    if args[0].tag == NodetreeValTag::Unset || args[1].tag == NodetreeValTag::Unset {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"parseString(string, handler) missing required arguments\0",
        );
    }
    let Some(bytes) = args[0].as_bytes() else {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"parseString() expected str or bytes\0",
        );
    };
    let mut reader = XMLReaderState::new();
    reader.content_handler = HostRef::from_val(&args[1]);
    if args.len() >= 3 && args[2].tag != NodetreeValTag::None && args[2].tag != NodetreeValTag::Unset
    {
        reader.error_handler = HostRef::from_val(&args[2]);
    }
    reader.feed_bytes(bytes, true)
}

fn collect_entities(val: &NodetreeVal) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if val.tag != NodetreeValTag::PyObj || val.ptr.is_null() {
        return out;
    }
    unsafe extern "C" fn cb(
        ctx: *mut c_void,
        k: *const NodetreeVal,
        v: *const NodetreeVal,
    ) -> bool {
        let out = &mut *ctx.cast::<Vec<(String, String)>>();
        if let (Some(ks), Some(vs)) = ((*k).as_utf8(), (*v).as_utf8()) {
            out.push((String::from(ks), String::from(vs)));
        }
        true
    }
    let _ = dict_foreach(val.ptr, cb, (&raw mut out).cast());
    out
}

fn escape_str(data: &str, entities: &[(String, String)]) -> String {
    let mut out = String::with_capacity(data.len());
    for ch in data.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    for (k, v) in entities {
        if !k.is_empty() {
            out = out.replace(k.as_str(), v.as_str());
        }
    }
    out
}

unsafe extern "C" fn fn_escape(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"escape() takes 1 or 2 arguments\0");
    }
    let args = core::slice::from_raw_parts(argv, argc);
    let Some(data) = args[0].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"escape() expected str\0");
    };
    let entities = if args.len() >= 2 && args[1].tag != NodetreeValTag::Unset {
        collect_entities(&args[1])
    } else {
        Vec::new()
    };
    NodetreeResult::ok(str_to_val(&escape_str(data, &entities)))
}

unsafe extern "C" fn fn_unescape(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"unescape() takes 1 or 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, argc);
    let Some(data) = args[0].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"unescape() expected str\0");
    };
    let entities = if args.len() >= 2 && args[1].tag != NodetreeValTag::Unset {
        collect_entities(&args[1])
    } else {
        Vec::new()
    };
    let mut out = String::from(data);
    for (k, v) in &entities {
        if !k.is_empty() {
            out = out.replace(k.as_str(), v.as_str());
        }
    }
    out = out.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
    NodetreeResult::ok(str_to_val(&out))
}

unsafe extern "C" fn fn_quoteattr(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"quoteattr() takes 1 or 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, argc);
    let Some(data) = args[0].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"quoteattr() expected str\0");
    };
    let mut entities = if args.len() >= 2 && args[1].tag != NodetreeValTag::Unset {
        collect_entities(&args[1])
    } else {
        Vec::new()
    };
    entities.push((String::from("\n"), String::from("&#10;")));
    entities.push((String::from("\r"), String::from("&#13;")));
    entities.push((String::from("\t"), String::from("&#9;")));
    let escaped = escape_str(data, &entities);
    let quoted = if escaped.contains('"') {
        if escaped.contains('\'') {
            alloc::format!("\"{}\"", escaped.replace('"', "&quot;"))
        } else {
            alloc::format!("'{}'", escaped)
        }
    } else {
        alloc::format!("\"{}\"", escaped)
    };
    NodetreeResult::ok(str_to_val(&quoted))
}

unsafe extern "C" fn fn_prepare_input_source(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"prepare_input_source() takes 1 or 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, argc);
    if args[0].tag == NodetreeValTag::Obj && args[0].type_def == &InputSource::TYPE_DEF {
        if let Some(r) = HostRef::from_val(&args[0]) {
            return NodetreeResult::ok(r.to_owned_val());
        }
    }
    let mut st = InputSourceState {
        public_id: None,
        system_id: None,
        encoding: None,
        byte_stream: None,
        char_stream: None,
    };
    if let Some(s) = args[0].as_utf8() {
        st.system_id = Some(String::from(s));
    } else if let Some(href) = HostRef::from_val(&args[0]) {
        st.byte_stream = Some(href);
    } else {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"expected InputSource, str, or file-like object\0",
        );
    }
    let ptr = Box::into_raw(Box::new(st));
    NodetreeResult::ok(NodetreeVal::obj(
        ptr.cast::<c_void>(),
        &InputSource::TYPE_DEF,
    ))
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::with_kwargs(
        b"make_parser\0",
        MAKE_PARSER_DOC,
        fn_make_parser,
        KW_MAKE_PARSER,
    ),
    NodetreeMethodDef::with_kwargs(b"parse\0", PARSE_DOC, fn_parse, KW_PARSE),
    NodetreeMethodDef::with_kwargs(
        b"parseString\0",
        PARSE_STRING_DOC,
        fn_parse_string,
        KW_PARSE_STRING,
    ),
    NodetreeMethodDef::with_kwargs(b"escape\0", ESCAPE_DOC, fn_escape, KW_ENTITIES),
    NodetreeMethodDef::with_kwargs(b"unescape\0", UNESCAPE_DOC, fn_unescape, KW_ENTITIES),
    NodetreeMethodDef::with_kwargs(b"quoteattr\0", QUOTEATTR_DOC, fn_quoteattr, KW_ENTITIES),
    NodetreeMethodDef::with_kwargs(
        b"prepare_input_source\0",
        PREPARE_IS_DOC,
        fn_prepare_input_source,
        KW_PREPARE,
    ),
    NodetreeMethodDef::SENTINEL,
];

static TYPES: &[NodetreeTypePtr] = &[
    NodetreeTypePtr(&SAXException::TYPE_DEF),
    NodetreeTypePtr(&SAXParseException::TYPE_DEF),
    NodetreeTypePtr(&SAXNotRecognizedException::TYPE_DEF),
    NodetreeTypePtr(&SAXNotSupportedException::TYPE_DEF),
    NodetreeTypePtr(&SAXReaderNotAvailable::TYPE_DEF),
    NodetreeTypePtr(&ContentHandler::TYPE_DEF),
    NodetreeTypePtr(&ErrorHandler::TYPE_DEF),
    NodetreeTypePtr(&DTDHandler::TYPE_DEF),
    NodetreeTypePtr(&EntityResolver::TYPE_DEF),
    NodetreeTypePtr(&LexicalHandler::TYPE_DEF),
    NodetreeTypePtr(&Locator::TYPE_DEF),
    NodetreeTypePtr(&InputSource::TYPE_DEF),
    NodetreeTypePtr(&AttributesImpl::TYPE_DEF),
    NodetreeTypePtr(&AttributesNSImpl::TYPE_DEF),
    NodetreeTypePtr(&XMLReader::TYPE_DEF),
    NodetreeTypePtr(&IncrementalParser::TYPE_DEF),
    NodetreeTypePtr(&XMLFilterBase::TYPE_DEF),
    NodetreeTypePtr(&XMLGenerator::TYPE_DEF),
    NodetreeTypePtr::NULL,
];

static SUBMODULES: &[NodetreeModulePtr] = &[NodetreeModulePtr::NULL];

static CONSTANTS: &[NodetreeConstDef] = &[
    NodetreeConstDef {
        name: b"feature_namespaces\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::static_str(FEATURE_NAMESPACES),
    },
    NodetreeConstDef {
        name: b"feature_namespace_prefixes\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::static_str(FEATURE_NAMESPACE_PREFIXES),
    },
    NodetreeConstDef {
        name: b"feature_string_interning\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::static_str(FEATURE_STRING_INTERNING),
    },
    NodetreeConstDef {
        name: b"feature_validation\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::static_str(FEATURE_VALIDATION),
    },
    NodetreeConstDef {
        name: b"feature_external_ges\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::static_str(FEATURE_EXTERNAL_GES),
    },
    NodetreeConstDef {
        name: b"feature_external_pes\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::static_str(FEATURE_EXTERNAL_PES),
    },
    NodetreeConstDef {
        name: b"property_lexical_handler\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::static_str(PROPERTY_LEXICAL_HANDLER),
    },
    NodetreeConstDef {
        name: b"property_encoding\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::static_str(PROPERTY_ENCODING),
    },
    NodetreeConstDef::SENTINEL,
];

/// Descriptor for the `nodetree.sax` submodule.
pub static MODULE: NodetreeModuleDef = NodetreeModuleDef {
    name: b"sax\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax\0".as_ptr().cast::<c_char>(),
    doc: SAX_DOC.as_ptr().cast::<c_char>(),
    methods: METHODS.as_ptr(),
    types: TYPES.as_ptr(),
    submodules: SUBMODULES.as_ptr(),
    constants: CONSTANTS.as_ptr(),
};

/// Returns a null-terminated pointer to the static nodetree.sax module docstring.
#[no_mangle]
pub extern "C" fn nodetree_sax_doc() -> *const c_char {
    SAX_DOC.as_ptr().cast::<c_char>()
}
