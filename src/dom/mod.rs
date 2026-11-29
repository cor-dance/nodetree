use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ffi::{c_char, c_void};

use exi::dom::Document as ExiDocument;
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{XmlConfig, XmlReader};
use exi::{transcode, Coding, Options, Reader, ReaderConfig, Writer, WriterConfig};

use crate::ffi::{
    NodetreeConstDef, NodetreeErr, NodetreeKwName, NodetreeMethodDef, NodetreeModuleDef,
    NodetreeModulePtr, NodetreeResult, NodetreeTypePtr, NodetreeVal, NodetreeValTag,
};
use crate::sax::host::{as_bytes_val, call_method, HostRef};

#[allow(non_snake_case)]
pub mod Attr;
#[allow(non_snake_case)]
pub mod Comment;
#[allow(non_snake_case)]
pub mod DOMException;
#[allow(non_snake_case)]
pub mod DOMImplementation;
#[allow(non_snake_case)]
pub mod Document;
#[allow(non_snake_case)]
pub mod DocumentFragment;
#[allow(non_snake_case)]
pub mod DocumentType;
#[allow(non_snake_case)]
pub mod Element;
#[allow(non_snake_case)]
pub mod NamedNodeMap;
#[allow(non_snake_case)]
pub mod Node;
#[allow(non_snake_case)]
pub mod NodeList;
#[allow(non_snake_case)]
pub mod ProcessingInstruction;
#[allow(non_snake_case)]
pub mod Text;
pub mod inner;

use Document::load_grammar_set;
use inner::{dom_err_from_exi, wrap_node, DomDocInner};

static DOM_DOC: &[u8] = b"\
Layer 2 document tree interface (DOM) for XML and EXI.\n\
\n\
Mirrors Python's ``xml.dom`` / ``xml.dom.minidom`` API on top of libexi.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<catalog><book id=\"1\">EXI</book></catalog>')\n\
    >>> doc.documentElement.tagName\n\
    'catalog'\n\
    >>> doc.getElementsByTagName('book')[0].getAttribute('id')\n\
    '1'\n\0";

static PARSE_DOC: &[u8] = b"\
parse(file, parser=None, bufsize=None, schema=None, strict=False)\n\n\
Parse an XML or EXI document from a filename or file-like object.\n\
\n\
    >>> import io, nodetree.dom\n\
    >>> doc = nodetree.dom.parse(io.BytesIO(b'<root><a/></root>'))\n\
    >>> doc.toxml()\n\
    '<root><a/></root>'\n\0";

static PARSE_STRING_DOC: &[u8] = b"\
parseString(string, parser=None, schema=None, strict=False)\n\n\
Parse an XML or EXI document from a str or bytes, optionally with an XSD/EXIG schema.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<msg>hello</msg>')\n\
    >>> doc.documentElement.firstChild.data\n\
    'hello'\n\0";

static GET_IMPL_DOC: &[u8] = b"\
getDOMImplementation(name=None, features=())\n\n\
Return a DOMImplementation object.\n\
\n\
    >>> import nodetree.dom\n\
    >>> impl = nodetree.dom.getDOMImplementation()\n\
    >>> impl.hasFeature('XML', '1.0')\n\
    True\n\0";

static KW_PARSE: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"file\0"),
    NodetreeKwName::from_bytes(b"parser\0"),
    NodetreeKwName::from_bytes(b"bufsize\0"),
    NodetreeKwName::from_bytes(b"schema\0"),
    NodetreeKwName::from_bytes(b"strict\0"),
    NodetreeKwName::NULL,
];

static KW_PARSE_STRING: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"string\0"),
    NodetreeKwName::from_bytes(b"parser\0"),
    NodetreeKwName::from_bytes(b"schema\0"),
    NodetreeKwName::from_bytes(b"strict\0"),
    NodetreeKwName::NULL,
];

static KW_GET_IMPL: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"name\0"),
    NodetreeKwName::from_bytes(b"features\0"),
    NodetreeKwName::NULL,
];

fn is_exi_bytes(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"$EXI") {
        return true;
    }
    let trimmed = bytes.trim_ascii_start();
    if trimmed.starts_with(b"<") || trimmed.starts_with(b"\xef\xbb\xbf<") {
        return false;
    }
    matches!(bytes.first(), Some(b) if (*b & 0b1100_0000) == 0b1000_0000)
}

fn parse_bytes_with_schema(
    bytes: &[u8],
    schema: Option<&[u8]>,
    strict: bool,
) -> NodetreeResult {
    let strings = match GlobalStrings::new(GlobalConfig::new()) {
        Ok(s) => Box::into_raw(Box::new(s)),
        Err(e) => return dom_err_from_exi(e),
    };

    if is_exi_bytes(bytes) {
        let set = match load_grammar_set(schema) {
            Ok(s) => s,
            Err(e) => {
                unsafe { drop(Box::from_raw(strings)) };
                return dom_err_from_exi(e);
            }
        };
        let doc_res = unsafe {
            let grammars = match set.attach(&*strings) {
                Ok(g) => g,
                Err(e) => {
                    drop(Box::from_raw(strings));
                    return dom_err_from_exi(e);
                }
            };
            let res = (|| -> exi::Result<ExiDocument<'static>> {
                let mut r: Reader = Reader::new(ReaderConfig::new(&grammars))?;
                r.feed(bytes);
                r.end_input();
                ExiDocument::read(&*strings, &mut r)
            })();
            drop(grammars);
            res
        };
        return match doc_res {
            Ok(doc) => {
                let inner = DomDocInner::from_parts(strings, doc);
                let doc_id = inner.borrow().doc().document_node();
                NodetreeResult::ok(wrap_node(inner, doc_id))
            }
            Err(e) => {
                unsafe { drop(Box::from_raw(strings)) };
                dom_err_from_exi(e)
            }
        };
    }

    if let Some(schema_bytes) = schema {
        let set = match load_grammar_set(Some(schema_bytes)) {
            Ok(s) => s,
            Err(e) => {
                unsafe { drop(Box::from_raw(strings)) };
                return dom_err_from_exi(e);
            }
        };
        let doc_res = unsafe {
            let grammars = match set.attach(&*strings) {
                Ok(g) => g,
                Err(e) => {
                    drop(Box::from_raw(strings));
                    return dom_err_from_exi(e);
                }
            };
            let res = (|| -> exi::Result<ExiDocument<'static>> {
                let mut xml_r: XmlReader = XmlReader::new(XmlConfig::new(), &grammars);
                xml_r.feed(bytes);
                xml_r.end_input();
                let mut ob = Options::builder().coding(Coding::BitPacked);
                if strict {
                    ob = ob.strict(true);
                }
                let opts = ob.build()?;
                let mut w = Writer::new(Vec::new(), WriterConfig::new(opts, &grammars))?;
                transcode(&mut xml_r, &mut w)?;
                let exi_bytes = w.into_sink();
                let mut exi_r: Reader = Reader::new(ReaderConfig::new(&grammars))?;
                exi_r.feed(&exi_bytes);
                exi_r.end_input();
                ExiDocument::read(&*strings, &mut exi_r)
            })();
            drop(grammars);
            res
        };
        return match doc_res {
            Ok(doc) => {
                let inner = DomDocInner::from_parts(strings, doc);
                let doc_id = inner.borrow().doc().document_node();
                NodetreeResult::ok(wrap_node(inner, doc_id))
            }
            Err(e) => {
                unsafe { drop(Box::from_raw(strings)) };
                dom_err_from_exi(e)
            }
        };
    }

    let doc_res = unsafe { ExiDocument::parse_xml(&*strings, bytes) };
    match doc_res {
        Ok(doc) => {
            let inner = DomDocInner::from_parts(strings, doc);
            let doc_id = inner.borrow().doc().document_node();
            NodetreeResult::ok(wrap_node(inner, doc_id))
        }
        Err(e) => {
            unsafe { drop(Box::from_raw(strings)) };
            dom_err_from_exi(e)
        }
    }
}

unsafe extern "C" fn fn_parse_string(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"parseString() missing required argument: 'string'\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, argc);
    let Some(bytes) = args[0].as_bytes() else {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"parseString() expected str or bytes\0",
        );
    };
    let schema = if args.len() >= 3
        && args[2].tag != NodetreeValTag::None
        && args[2].tag != NodetreeValTag::Unset
    {
        args[2].as_bytes()
    } else {
        None
    };
    let strict = if args.len() >= 4 && args[3].tag != NodetreeValTag::Unset {
        match args[3].tag {
            NodetreeValTag::Bool | NodetreeValTag::Int => args[3].int_val != 0,
            _ => return NodetreeResult::err(NodetreeErr::TypeError, b"strict must be bool\0"),
        }
    } else {
        false
    };
    parse_bytes_with_schema(bytes, schema, strict)
}

unsafe extern "C" fn fn_parse(
    _handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc < 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"parse() missing required argument: 'file'\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, argc);
    let schema = if args.len() >= 4
        && args[3].tag != NodetreeValTag::None
        && args[3].tag != NodetreeValTag::Unset
    {
        args[3].as_bytes()
    } else {
        None
    };
    let strict = if args.len() >= 5 && args[4].tag != NodetreeValTag::Unset {
        match args[4].tag {
            NodetreeValTag::Bool | NodetreeValTag::Int => args[4].int_val != 0,
            _ => return NodetreeResult::err(NodetreeErr::TypeError, b"strict must be bool\0"),
        }
    } else {
        false
    };

    if let Some(path) = args[0].as_utf8() {
        #[cfg(feature = "std")]
        {
            match std::fs::read(path) {
                Ok(bytes) => return parse_bytes_with_schema(&bytes, schema, strict),
                Err(_) => {
                    return NodetreeResult::err(
                        NodetreeErr::RuntimeError,
                        b"failed to read file\0",
                    );
                }
            }
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = path;
            return NodetreeResult::err(
                NodetreeErr::RuntimeError,
                b"file path reading requires std feature\0",
            );
        }
    }

    if let Some(stream) = HostRef::from_val(&args[0]) {
        let r = call_method(stream.as_ptr(), b"read\0", &[]);
        if r.err != NodetreeErr::Ok {
            return r;
        }
        let Some(data_ref) = HostRef::from_val(&r.val) else {
            return NodetreeResult::err(
                NodetreeErr::TypeError,
                b"file.read() must return str or bytes\0",
            );
        };
        let Some(bval) = as_bytes_val(data_ref.as_ptr()) else {
            return NodetreeResult::err(
                NodetreeErr::TypeError,
                b"file.read() must return str or bytes\0",
            );
        };
        let bytes = bval.as_bytes().unwrap_or(&[]);
        return parse_bytes_with_schema(bytes, schema, strict);
    }

    NodetreeResult::err(
        NodetreeErr::TypeError,
        b"parse() expected filename or file-like object\0",
    )
}

unsafe extern "C" fn fn_get_impl(
    _handle: *mut c_void,
    _argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    let ptr = Box::into_raw(Box::new(0u8));
    NodetreeResult::ok(NodetreeVal::obj(
        ptr.cast::<c_void>(),
        &DOMImplementation::TYPE_DEF,
    ))
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::with_kwargs(b"parse\0", PARSE_DOC, fn_parse, KW_PARSE),
    NodetreeMethodDef::with_kwargs(
        b"parseString\0",
        PARSE_STRING_DOC,
        fn_parse_string,
        KW_PARSE_STRING,
    ),
    NodetreeMethodDef::with_kwargs(
        b"getDOMImplementation\0",
        GET_IMPL_DOC,
        fn_get_impl,
        KW_GET_IMPL,
    ),
    NodetreeMethodDef::SENTINEL,
];

static TYPES: &[NodetreeTypePtr] = &[
    NodetreeTypePtr(&DOMException::TYPE_DEF),
    NodetreeTypePtr(&DOMException::IndexSizeErr::TYPE_DEF),
    NodetreeTypePtr(&DOMException::HierarchyRequestErr::TYPE_DEF),
    NodetreeTypePtr(&DOMException::WrongDocumentErr::TYPE_DEF),
    NodetreeTypePtr(&DOMException::InvalidCharacterErr::TYPE_DEF),
    NodetreeTypePtr(&DOMException::NotFoundErr::TYPE_DEF),
    NodetreeTypePtr(&DOMException::NotSupportedErr::TYPE_DEF),
    NodetreeTypePtr(&DOMException::InuseAttributeErr::TYPE_DEF),
    NodetreeTypePtr(&DOMException::InvalidStateErr::TYPE_DEF),
    NodetreeTypePtr(&DOMException::SyntaxErr::TYPE_DEF),
    NodetreeTypePtr(&DOMException::NamespaceErr::TYPE_DEF),
    NodetreeTypePtr(&DOMException::ValidationErr::TYPE_DEF),
    NodetreeTypePtr(&DOMImplementation::TYPE_DEF),
    NodetreeTypePtr(&NodeList::TYPE_DEF),
    NodetreeTypePtr(&NamedNodeMap::TYPE_DEF),
    NodetreeTypePtr(&Node::TYPE_DEF),
    NodetreeTypePtr(&Document::TYPE_DEF),
    NodetreeTypePtr(&Element::TYPE_DEF),
    NodetreeTypePtr(&Attr::TYPE_DEF),
    NodetreeTypePtr(&Text::TYPE_DEF),
    NodetreeTypePtr(&Comment::TYPE_DEF),
    NodetreeTypePtr(&ProcessingInstruction::TYPE_DEF),
    NodetreeTypePtr(&DocumentType::TYPE_DEF),
    NodetreeTypePtr(&DocumentFragment::TYPE_DEF),
    NodetreeTypePtr::NULL,
];

static SUBMODULES: &[NodetreeModulePtr] = &[NodetreeModulePtr::NULL];

static CONSTANTS: &[NodetreeConstDef] = &[
    NodetreeConstDef {
        name: b"ELEMENT_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::ELEMENT_NODE),
    },
    NodetreeConstDef {
        name: b"ATTRIBUTE_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::ATTRIBUTE_NODE),
    },
    NodetreeConstDef {
        name: b"TEXT_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::TEXT_NODE),
    },
    NodetreeConstDef {
        name: b"CDATA_SECTION_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::CDATA_SECTION_NODE),
    },
    NodetreeConstDef {
        name: b"ENTITY_REFERENCE_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::ENTITY_REFERENCE_NODE),
    },
    NodetreeConstDef {
        name: b"ENTITY_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::ENTITY_NODE),
    },
    NodetreeConstDef {
        name: b"PROCESSING_INSTRUCTION_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::PROCESSING_INSTRUCTION_NODE),
    },
    NodetreeConstDef {
        name: b"COMMENT_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::COMMENT_NODE),
    },
    NodetreeConstDef {
        name: b"DOCUMENT_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::DOCUMENT_NODE),
    },
    NodetreeConstDef {
        name: b"DOCUMENT_TYPE_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::DOCUMENT_TYPE_NODE),
    },
    NodetreeConstDef {
        name: b"DOCUMENT_FRAGMENT_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::DOCUMENT_FRAGMENT_NODE),
    },
    NodetreeConstDef {
        name: b"NOTATION_NODE\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(Node::NOTATION_NODE),
    },
    NodetreeConstDef {
        name: b"INDEX_SIZE_ERR\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(DOMException::INDEX_SIZE_ERR),
    },
    NodetreeConstDef {
        name: b"HIERARCHY_REQUEST_ERR\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(DOMException::HIERARCHY_REQUEST_ERR),
    },
    NodetreeConstDef {
        name: b"WRONG_DOCUMENT_ERR\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(DOMException::WRONG_DOCUMENT_ERR),
    },
    NodetreeConstDef {
        name: b"INVALID_CHARACTER_ERR\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(DOMException::INVALID_CHARACTER_ERR),
    },
    NodetreeConstDef {
        name: b"NOT_FOUND_ERR\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(DOMException::NOT_FOUND_ERR),
    },
    NodetreeConstDef {
        name: b"NOT_SUPPORTED_ERR\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(DOMException::NOT_SUPPORTED_ERR),
    },
    NodetreeConstDef {
        name: b"INUSE_ATTRIBUTE_ERR\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(DOMException::INUSE_ATTRIBUTE_ERR),
    },
    NodetreeConstDef {
        name: b"INVALID_STATE_ERR\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(DOMException::INVALID_STATE_ERR),
    },
    NodetreeConstDef {
        name: b"SYNTAX_ERR\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(DOMException::SYNTAX_ERR),
    },
    NodetreeConstDef {
        name: b"NAMESPACE_ERR\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(DOMException::NAMESPACE_ERR),
    },
    NodetreeConstDef {
        name: b"VALIDATION_ERR\0".as_ptr().cast::<c_char>(),
        val: NodetreeVal::int(DOMException::VALIDATION_ERR),
    },
    NodetreeConstDef::SENTINEL,
];

/// Descriptor for the `nodetree.dom` submodule.
pub static MODULE: NodetreeModuleDef = NodetreeModuleDef {
    name: b"dom\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom\0".as_ptr().cast::<c_char>(),
    doc: DOM_DOC.as_ptr().cast::<c_char>(),
    methods: METHODS.as_ptr(),
    types: TYPES.as_ptr(),
    submodules: SUBMODULES.as_ptr(),
    constants: CONSTANTS.as_ptr(),
};

/// Returns a null-terminated pointer to the static nodetree.dom module docstring.
#[no_mangle]
pub extern "C" fn nodetree_dom_doc() -> *const c_char {
    DOM_DOC.as_ptr().cast::<c_char>()
}
