use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{c_char, c_void};
use core::mem::ManuallyDrop;
use core::ptr;

use exi::grammar::{GrammarSet, Grammars};
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{XmlConfig, XmlReader};
use exi::{Step, Value};

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
    NodetreeValTag,
};

use super::AttributesImpl::make_attrs_impl;
use super::AttributesNSImpl::make_attrs_ns_impl;
use super::InputSource::{self, InputSourceState};
use super::Locator::make_locator;
use super::SAXParseException;
use super::host::{
    call_method, discard_result, new_exception, new_tuple2, raise_obj, str_to_val, HostRef,
};

pub const FEATURE_NAMESPACES: &str = "http://xml.org/sax/features/namespaces";
pub const FEATURE_NAMESPACE_PREFIXES: &str = "http://xml.org/sax/features/namespace-prefixes";
pub const FEATURE_STRING_INTERNING: &str = "http://xml.org/sax/features/string-interning";
pub const FEATURE_VALIDATION: &str = "http://xml.org/sax/features/validation";
pub const FEATURE_EXTERNAL_GES: &str = "http://xml.org/sax/features/external-general-entities";
pub const FEATURE_EXTERNAL_PES: &str = "http://xml.org/sax/features/external-parameter-entities";

pub const PROPERTY_LEXICAL_HANDLER: &str = "http://xml.org/sax/properties/lexical-handler";
pub const PROPERTY_ENCODING: &str = "http://www.python.org/sax/properties/encoding";

static DOC: &[u8] = b"\
XMLReader()\n\
\n\
Interface for reading an XML document using SAX callbacks.\n\
\n\
    >>> import io, nodetree.sax\n\
    >>> class Counter(nodetree.sax.ContentHandler):\n\
    ...     def __init__(self):\n\
    ...         self.count = 0\n\
    ...     def startElement(self, name, attrs):\n\
    ...         self.count += 1\n\
    >>> reader = nodetree.sax.XMLReader()\n\
    >>> h = Counter()\n\
    >>> reader.setContentHandler(h)\n\
    >>> reader.parse(io.BytesIO(b'<a><b/><c/></a>'))\n\
    >>> h.count\n\
    3\n\0";

static PARSE_DOC: &[u8] = b"\
parse(source)\n\n\
Parse an XML document from a filename, InputSource, or file-like object.\n\
\n\
    >>> import io, nodetree.sax\n\
    >>> r = nodetree.sax.XMLReader()\n\
    >>> r.parse(io.StringIO('<root/>'))\n\0";

static GET_CH_DOC: &[u8] = b"\
getContentHandler()\n\n\
Return the current ContentHandler.\n\
\n\
    >>> import nodetree.sax\n\
    >>> r = nodetree.sax.XMLReader()\n\
    >>> r.getContentHandler() is None\n\
    True\n\0";

static SET_CH_DOC: &[u8] = b"\
setContentHandler(handler)\n\n\
Set the current ContentHandler.\n\
\n\
    >>> import nodetree.sax\n\
    >>> r = nodetree.sax.XMLReader()\n\
    >>> h = nodetree.sax.ContentHandler()\n\
    >>> r.setContentHandler(h)\n\
    >>> r.getContentHandler() is h\n\
    True\n\0";

static GET_DTD_DOC: &[u8] = b"\
getDTDHandler()\n\n\
Return the current DTDHandler.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.XMLReader().getDTDHandler() is None\n\
    True\n\0";

static SET_DTD_DOC: &[u8] = b"\
setDTDHandler(handler)\n\n\
Set the current DTDHandler.\n\
\n\
    >>> import nodetree.sax\n\
    >>> r = nodetree.sax.XMLReader()\n\
    >>> d = nodetree.sax.DTDHandler()\n\
    >>> r.setDTDHandler(d)\n\
    >>> r.getDTDHandler() is d\n\
    True\n\0";

static GET_ER_DOC: &[u8] = b"\
getEntityResolver()\n\n\
Return the current EntityResolver.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.XMLReader().getEntityResolver() is None\n\
    True\n\0";

static SET_ER_DOC: &[u8] = b"\
setEntityResolver(resolver)\n\n\
Set the current EntityResolver.\n\
\n\
    >>> import nodetree.sax\n\
    >>> r = nodetree.sax.XMLReader()\n\
    >>> er = nodetree.sax.EntityResolver()\n\
    >>> r.setEntityResolver(er)\n\
    >>> r.getEntityResolver() is er\n\
    True\n\0";

static GET_EH_DOC: &[u8] = b"\
getErrorHandler()\n\n\
Return the current ErrorHandler.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.XMLReader().getErrorHandler() is None\n\
    True\n\0";

static SET_EH_DOC: &[u8] = b"\
setErrorHandler(handler)\n\n\
Set the current ErrorHandler.\n\
\n\
    >>> import nodetree.sax\n\
    >>> r = nodetree.sax.XMLReader()\n\
    >>> eh = nodetree.sax.ErrorHandler()\n\
    >>> r.setErrorHandler(eh)\n\
    >>> r.getErrorHandler() is eh\n\
    True\n\0";

static SET_LOCALE_DOC: &[u8] = b"\
setLocale(locale)\n\n\
Allow an application to set the locale for errors and warnings.\n\
\n\
    >>> import nodetree.sax\n\
    >>> nodetree.sax.XMLReader().setLocale('en_US')\n\0";

static GET_FEATURE_DOC: &[u8] = b"\
getFeature(name)\n\n\
Return the current setting for feature 'name'.\n\
\n\
    >>> import nodetree.sax\n\
    >>> r = nodetree.sax.XMLReader()\n\
    >>> r.getFeature('http://xml.org/sax/features/namespaces')\n\
    False\n\0";

static SET_FEATURE_DOC: &[u8] = b"\
setFeature(name, state)\n\n\
Set the state of feature 'name'.\n\
\n\
    >>> import nodetree.sax\n\
    >>> r = nodetree.sax.XMLReader()\n\
    >>> r.setFeature('http://xml.org/sax/features/namespaces', True)\n\
    >>> r.getFeature('http://xml.org/sax/features/namespaces')\n\
    True\n\0";

static GET_PROPERTY_DOC: &[u8] = b"\
getProperty(name)\n\n\
Return the current value for property 'name'.\n\
\n\
    >>> import nodetree.sax\n\
    >>> r = nodetree.sax.XMLReader()\n\
    >>> r.getProperty('http://xml.org/sax/properties/lexical-handler') is None\n\
    True\n\0";

static SET_PROPERTY_DOC: &[u8] = b"\
setProperty(name, value)\n\n\
Set the value of property 'name'.\n\
\n\
    >>> import nodetree.sax\n\
    >>> r = nodetree.sax.XMLReader()\n\
    >>> lh = nodetree.sax.LexicalHandler()\n\
    >>> r.setProperty('http://xml.org/sax/properties/lexical-handler', lh)\n\
    >>> r.getProperty('http://xml.org/sax/properties/lexical-handler') is lh\n\
    True\n\0";

struct PendingStartTag {
    uri: String,
    local: String,
    qname: String,
    ns_decls: Vec<(String, String)>,
    attrs: Vec<(Option<String>, String, String, String)>,
}

pub(crate) struct ParserEngine {
    strings: *mut GlobalStrings,
    grammar_set: *mut GrammarSet,
    grammars: *mut Grammars<'static>,
    reader: ManuallyDrop<XmlReader<'static, 4096>>,
    pending: Option<PendingStartTag>,
    ns_stack: Vec<Vec<String>>,
}

impl ParserEngine {
    pub fn new() -> Option<Self> {
        let strings = match GlobalStrings::new(GlobalConfig::new()) {
            Ok(s) => Box::into_raw(Box::new(s)),
            Err(_) => return None,
        };
        let grammar_set = Box::into_raw(Box::new(GrammarSet::schemaless()));
        let grammars = unsafe {
            match (*grammar_set).attach(&*strings) {
                Ok(g) => Box::into_raw(Box::new(g)),
                Err(_) => {
                    drop(Box::from_raw(grammar_set));
                    drop(Box::from_raw(strings));
                    return None;
                }
            }
        };
        let cfg = XmlConfig::new().report_doctype(true);
        let reader = unsafe { XmlReader::new(cfg, &*grammars) };
        Some(Self {
            strings,
            grammar_set,
            grammars,
            reader: ManuallyDrop::new(reader),
            pending: None,
            ns_stack: Vec::new(),
        })
    }
}

impl Drop for ParserEngine {
    fn drop(&mut self) {
        unsafe {
            ManuallyDrop::drop(&mut self.reader);
            if !self.grammars.is_null() {
                drop(Box::from_raw(self.grammars));
            }
            if !self.grammar_set.is_null() {
                drop(Box::from_raw(self.grammar_set));
            }
            if !self.strings.is_null() {
                drop(Box::from_raw(self.strings));
            }
        }
    }
}

pub struct XMLReaderState {
    pub content_handler: Option<HostRef>,
    pub dtd_handler: Option<HostRef>,
    pub entity_resolver: Option<HostRef>,
    pub error_handler: Option<HostRef>,
    pub lexical_handler: Option<HostRef>,
    pub feature_namespaces: bool,
    pub feature_namespace_prefixes: bool,
    pub encoding: Option<String>,
    pub system_id: Option<String>,
    pub public_id: Option<String>,
    pub(crate) engine: Option<ParserEngine>,
}

fn value_to_string(v: &exi::OwnedValue) -> String {
    match v.as_value() {
        Value::Str(s) => String::from(s),
        other => {
            let mut buf = [0u8; 256];
            match other.write_lexical(&mut buf) {
                Ok(s) => String::from(s),
                Err(_) => String::new(),
            }
        }
    }
}

impl XMLReaderState {
    pub fn new() -> Self {
        Self {
            content_handler: None,
            dtd_handler: None,
            entity_resolver: None,
            error_handler: None,
            lexical_handler: None,
            feature_namespaces: false,
            feature_namespace_prefixes: false,
            encoding: None,
            system_id: None,
            public_id: None,
            engine: None,
        }
    }

    pub(crate) fn ensure_engine(&mut self) -> Result<&mut ParserEngine, NodetreeResult> {
        if self.engine.is_none() {
            self.engine = ParserEngine::new();
        }
        self.engine
            .as_mut()
            .ok_or_else(|| NodetreeResult::err(NodetreeErr::MemoryError, b"failed to allocate parser\0"))
    }

    pub(crate) fn reset_engine(&mut self) {
        self.engine = None;
    }

    fn flush_pending(&mut self) -> NodetreeResult {
        let Some(engine) = self.engine.as_mut() else {
            return NodetreeResult::ok_none();
        };
        let Some(pending) = engine.pending.take() else {
            return NodetreeResult::ok_none();
        };
        let prefixes: Vec<String> = pending.ns_decls.iter().map(|(p, _)| p.clone()).collect();
        engine.ns_stack.push(prefixes);

        let Some(ch) = self.content_handler.as_ref() else {
            return NodetreeResult::ok_none();
        };

        if self.feature_namespaces {
            let entries: Vec<(Option<&str>, &str, &str, &str)> = pending
                .attrs
                .iter()
                .map(|(u, l, q, v)| (u.as_deref(), l.as_str(), q.as_str(), v.as_str()))
                .collect();
            let attrs_val = match make_attrs_ns_impl(&entries) {
                Ok(v) => v,
                Err(e) => return e,
            };
            let uri_v = if pending.uri.is_empty() {
                NodetreeVal::none()
            } else {
                str_to_val(&pending.uri)
            };
            let local_v = str_to_val(&pending.local);
            let name_res = new_tuple2(&uri_v, &local_v);
            if name_res.err != NodetreeErr::Ok {
                return name_res;
            }
            let Some(name_ref) = HostRef::from_val(&name_res.val) else {
                return NodetreeResult::err(NodetreeErr::RuntimeError, b"tuple alloc failed\0");
            };
            let qn_v = str_to_val(&pending.qname);
            let r = call_method(
                ch.as_ptr(),
                b"startElementNS\0",
                &[name_ref.as_val(), qn_v, attrs_val],
            );
            discard_result(r)
        } else {
            let pairs: Vec<(&str, &str)> = pending
                .attrs
                .iter()
                .map(|(_, _, q, v)| (q.as_str(), v.as_str()))
                .collect();
            let attrs_val = match make_attrs_impl(&pairs) {
                Ok(v) => v,
                Err(e) => return e,
            };
            let qn_v = str_to_val(&pending.qname);
            let r = call_method(ch.as_ptr(), b"startElement\0", &[qn_v, attrs_val]);
            discard_result(r)
        }
    }

    pub(crate) fn feed_bytes(&mut self, mut data: &[u8], eof: bool) -> NodetreeResult {
        if let Err(e) = self.ensure_engine() {
            return e;
        }
        loop {
            enum NextAction {
                Event(exi::OwnedEvent),
                NeedInput,
                End,
            }
            let step_res = {
                let engine = self.engine.as_mut().unwrap();
                if !data.is_empty() {
                    let n = engine.reader.feed(data);
                    data = &data[n..];
                } else if eof {
                    engine.reader.end_input();
                }
                match engine.reader.next() {
                    Ok(Step::Event(ev, _meta)) => Ok(NextAction::Event(ev.to_owned())),
                    Ok(Step::NeedInput) => Ok(NextAction::NeedInput),
                    Ok(Step::End) => Ok(NextAction::End),
                    Err(e) => Err(e),
                }
            };

            match step_res {
                Ok(NextAction::Event(ev)) => {
                    let r = self.dispatch_event(ev);
                    if r.err != NodetreeErr::Ok {
                        return r;
                    }
                }
                Ok(NextAction::NeedInput) => {
                    if data.is_empty() {
                        return NodetreeResult::ok_none();
                    }
                }
                Ok(NextAction::End) => {
                    let r = self.flush_pending();
                    if r.err != NodetreeErr::Ok {
                        return r;
                    }
                    return NodetreeResult::ok_none();
                }
                Err(err) => {
                    let pos = err.position();
                    let loc = make_locator(
                        pos.line as isize,
                        pos.column as isize,
                        self.public_id.clone(),
                        self.system_id.clone(),
                    );
                    let msg = format!("{}", err);
                    let exc_res = new_exception(
                        &SAXParseException::TYPE_DEF,
                        &[str_to_val(&msg), NodetreeVal::none(), loc],
                    );
                    if exc_res.err != NodetreeErr::Ok {
                        return exc_res;
                    }
                    let Some(exc_ref) = HostRef::from_val(&exc_res.val) else {
                        return NodetreeResult::err(
                            NodetreeErr::SaxError,
                            b"parse error\0",
                        );
                    };
                    if let Some(eh) = self.error_handler.as_ref() {
                        let r = call_method(eh.as_ptr(), b"fatalError\0", &[exc_ref.as_val()]);
                        if r.err != NodetreeErr::Ok {
                            return r;
                        }
                        let _ = discard_result(r);
                        return NodetreeResult::ok_none();
                    }
                    return raise_obj(exc_ref.as_ptr());
                }
            }
        }
    }

    fn dispatch_event(&mut self, ev: exi::OwnedEvent) -> NodetreeResult {
        use exi::OwnedEvent;
        match ev {
            OwnedEvent::StartDocument => {
                if let Some(ch) = self.content_handler.as_ref() {
                    let loc = make_locator(1, 0, self.public_id.clone(), self.system_id.clone());
                    let r = call_method(ch.as_ptr(), b"setDocumentLocator\0", &[loc]);
                    if r.err != NodetreeErr::Ok {
                        return r;
                    }
                    let _ = discard_result(r);
                    let r = call_method(ch.as_ptr(), b"startDocument\0", &[]);
                    return discard_result(r);
                }
                NodetreeResult::ok_none()
            }
            OwnedEvent::EndDocument => {
                let r = self.flush_pending();
                if r.err != NodetreeErr::Ok {
                    return r;
                }
                if let Some(ch) = self.content_handler.as_ref() {
                    let r = call_method(ch.as_ptr(), b"endDocument\0", &[]);
                    return discard_result(r);
                }
                NodetreeResult::ok_none()
            }
            OwnedEvent::StartElement(name) => {
                let r = self.flush_pending();
                if r.err != NodetreeErr::Ok {
                    return r;
                }
                let n = name.as_name();
                let qname = match n.prefix() {
                    Some(p) if !p.is_empty() => format!("{}:{}", p, n.local_name()),
                    _ => String::from(n.local_name()),
                };
                if let Some(engine) = self.engine.as_mut() {
                    engine.pending = Some(PendingStartTag {
                        uri: String::from(n.uri()),
                        local: String::from(n.local_name()),
                        qname,
                        ns_decls: Vec::new(),
                        attrs: Vec::new(),
                    });
                }
                NodetreeResult::ok_none()
            }
            OwnedEvent::Namespace { prefix, uri, .. } => {
                if self.feature_namespaces {
                    if let Some(ch) = self.content_handler.as_ref() {
                        let r = call_method(
                            ch.as_ptr(),
                            b"startPrefixMapping\0",
                            &[str_to_val(&prefix), str_to_val(&uri)],
                        );
                        if r.err != NodetreeErr::Ok {
                            return r;
                        }
                        let _ = discard_result(r);
                    }
                }
                let add_as_attr = !self.feature_namespaces || self.feature_namespace_prefixes;
                if let Some(engine) = self.engine.as_mut() {
                    if let Some(pending) = engine.pending.as_mut() {
                        pending
                            .ns_decls
                            .push((String::from(&*prefix), String::from(&*uri)));
                        if add_as_attr {
                            let qname = if prefix.is_empty() {
                                String::from("xmlns")
                            } else {
                                format!("xmlns:{}", prefix)
                            };
                            let local = if prefix.is_empty() {
                                String::from("xmlns")
                            } else {
                                String::from(&*prefix)
                            };
                            let ns_uri = if self.feature_namespaces {
                                Some(String::from("http://www.w3.org/2000/xmlns/"))
                            } else {
                                None
                            };
                            pending
                                .attrs
                                .push((ns_uri, local, qname, String::from(&*uri)));
                        }
                    }
                }
                NodetreeResult::ok_none()
            }
            OwnedEvent::Attribute(name, val) => {
                let s = value_to_string(&val);
                let n = name.as_name();
                let qname = match n.prefix() {
                    Some(p) if !p.is_empty() => format!("{}:{}", p, n.local_name()),
                    _ => String::from(n.local_name()),
                };
                let uri = if n.uri().is_empty() {
                    None
                } else {
                    Some(String::from(n.uri()))
                };
                if let Some(engine) = self.engine.as_mut() {
                    if let Some(pending) = engine.pending.as_mut() {
                        pending
                            .attrs
                            .push((uri, String::from(n.local_name()), qname, s));
                    }
                }
                NodetreeResult::ok_none()
            }
            OwnedEvent::EndElement(name) => {
                let r = self.flush_pending();
                if r.err != NodetreeErr::Ok {
                    return r;
                }
                let n = name.as_name();
                let qname = match n.prefix() {
                    Some(p) if !p.is_empty() => format!("{}:{}", p, n.local_name()),
                    _ => String::from(n.local_name()),
                };
                let prefixes = self
                    .engine
                    .as_mut()
                    .and_then(|e| e.ns_stack.pop())
                    .unwrap_or_default();
                if let Some(ch) = self.content_handler.as_ref() {
                    if self.feature_namespaces {
                        let uri_v = if n.uri().is_empty() {
                            NodetreeVal::none()
                        } else {
                            str_to_val(n.uri())
                        };
                        let local_v = str_to_val(n.local_name());
                        let name_res = new_tuple2(&uri_v, &local_v);
                        if name_res.err != NodetreeErr::Ok {
                            return name_res;
                        }
                        let Some(name_ref) = HostRef::from_val(&name_res.val) else {
                            return NodetreeResult::err(
                                NodetreeErr::RuntimeError,
                                b"tuple alloc failed\0",
                            );
                        };
                        let r = call_method(
                            ch.as_ptr(),
                            b"endElementNS\0",
                            &[name_ref.as_val(), str_to_val(&qname)],
                        );
                        if r.err != NodetreeErr::Ok {
                            return r;
                        }
                        let _ = discard_result(r);
                        for p in prefixes.iter().rev() {
                            let r =
                                call_method(ch.as_ptr(), b"endPrefixMapping\0", &[str_to_val(p)]);
                            if r.err != NodetreeErr::Ok {
                                return r;
                            }
                            let _ = discard_result(r);
                        }
                    } else {
                        let r = call_method(ch.as_ptr(), b"endElement\0", &[str_to_val(&qname)]);
                        return discard_result(r);
                    }
                }
                NodetreeResult::ok_none()
            }
            OwnedEvent::Characters(val) => {
                let r = self.flush_pending();
                if r.err != NodetreeErr::Ok {
                    return r;
                }
                if let Some(ch) = self.content_handler.as_ref() {
                    let s = value_to_string(&val);
                    let r = call_method(ch.as_ptr(), b"characters\0", &[str_to_val(&s)]);
                    return discard_result(r);
                }
                NodetreeResult::ok_none()
            }
            OwnedEvent::ProcessingInstruction { target, data } => {
                let r = self.flush_pending();
                if r.err != NodetreeErr::Ok {
                    return r;
                }
                if let Some(ch) = self.content_handler.as_ref() {
                    let r = call_method(
                        ch.as_ptr(),
                        b"processingInstruction\0",
                        &[str_to_val(&target), str_to_val(&data)],
                    );
                    return discard_result(r);
                }
                NodetreeResult::ok_none()
            }
            OwnedEvent::Comment(text) => {
                let r = self.flush_pending();
                if r.err != NodetreeErr::Ok {
                    return r;
                }
                if let Some(lh) = self.lexical_handler.as_ref() {
                    let r = call_method(lh.as_ptr(), b"comment\0", &[str_to_val(&text)]);
                    return discard_result(r);
                }
                NodetreeResult::ok_none()
            }
            OwnedEvent::Doctype {
                name,
                public_id,
                system_id,
                ..
            } => {
                if let Some(lh) = self.lexical_handler.as_ref() {
                    let pub_v = if public_id.is_empty() {
                        NodetreeVal::none()
                    } else {
                        str_to_val(&public_id)
                    };
                    let sys_v = if system_id.is_empty() {
                        NodetreeVal::none()
                    } else {
                        str_to_val(&system_id)
                    };
                    let r = call_method(
                        lh.as_ptr(),
                        b"startDTD\0",
                        &[str_to_val(&name), pub_v, sys_v],
                    );
                    if r.err != NodetreeErr::Ok {
                        return r;
                    }
                    let _ = discard_result(r);
                    let r = call_method(lh.as_ptr(), b"endDTD\0", &[]);
                    return discard_result(r);
                }
                NodetreeResult::ok_none()
            }
            OwnedEvent::EntityReference(name) => {
                let r = self.flush_pending();
                if r.err != NodetreeErr::Ok {
                    return r;
                }
                if let Some(ch) = self.content_handler.as_ref() {
                    let r = call_method(ch.as_ptr(), b"skippedEntity\0", &[str_to_val(&name)]);
                    return discard_result(r);
                }
                NodetreeResult::ok_none()
            }
            OwnedEvent::SelfContained => NodetreeResult::ok_none(),
        }
    }

    pub fn parse_source(&mut self, source: &NodetreeVal) -> NodetreeResult {
        self.reset_engine();
        // Resolve source: InputSource, str filename, or file-like object with .read()
        if source.tag == NodetreeValTag::Obj && source.type_def == &InputSource::TYPE_DEF {
            let is_st = unsafe { &*source.ptr.cast::<InputSourceState>() };
            self.system_id = is_st.system_id.clone();
            self.public_id = is_st.public_id.clone();
            if let Some(bs) = is_st.byte_stream.as_ref() {
                return self.parse_stream(bs.as_ptr());
            }
            if let Some(cs) = is_st.char_stream.as_ref() {
                return self.parse_stream(cs.as_ptr());
            }
            if let Some(sys_id) = is_st.system_id.as_ref() {
                return self.parse_filename(sys_id);
            }
            return NodetreeResult::err(
                NodetreeErr::ValueError,
                b"InputSource has no stream or systemId\0",
            );
        }
        if let Some(fname) = unsafe { source.as_utf8() } {
            self.system_id = Some(String::from(fname));
            return self.parse_filename(fname);
        }
        if source.tag == NodetreeValTag::PyObj && !source.ptr.is_null() {
            return self.parse_stream(source.ptr);
        }
        NodetreeResult::err(
            NodetreeErr::TypeError,
            b"parse() expected filename, InputSource, or file-like object\0",
        )
    }

    fn parse_filename(&mut self, path: &str) -> NodetreeResult {
        // Use Python's built-in open(path, 'rb') via host or io?
        // Actually we can call `open`? We don't have builtins.open in HostOps,
        // wait: if `std` is enabled we could use `std::fs::read`, or in no_std...
        // Let's check: Cargo.toml has `default = ["std"]`, `std = ["exi/std"]`.
        #[cfg(feature = "std")]
        {
            match std::fs::read(path) {
                Ok(bytes) => {
                    let r = self.feed_bytes(&bytes, true);
                    self.reset_engine();
                    r
                }
                Err(_) => NodetreeResult::err(NodetreeErr::RuntimeError, b"failed to read file\0"),
            }
        }
        #[cfg(not(feature = "std"))]
        {
            let _ = path;
            NodetreeResult::err(
                NodetreeErr::RuntimeError,
                b"file path reading requires std feature\0",
            )
        }
    }

    fn parse_stream(&mut self, stream: *mut c_void) -> NodetreeResult {
        loop {
            let r = call_method(stream, b"read\0", &[NodetreeVal::int(65536)]);
            if r.err != NodetreeErr::Ok {
                self.reset_engine();
                return r;
            }
            let Some(chunk_ref) = HostRef::from_val(&r.val) else {
                let fin = self.feed_bytes(&[], true);
                self.reset_engine();
                return fin;
            };
            let Some(bval) = super::host::as_bytes_val(chunk_ref.as_ptr()) else {
                self.reset_engine();
                return NodetreeResult::err(
                    NodetreeErr::TypeError,
                    b"stream.read() must return str or bytes\0",
                );
            };
            let bytes = unsafe { bval.as_bytes() }.unwrap_or(&[]);
            if bytes.is_empty() {
                let fin = self.feed_bytes(&[], true);
                self.reset_engine();
                return fin;
            }
            let fr = self.feed_bytes(bytes, false);
            if fr.err != NodetreeErr::Ok {
                self.reset_engine();
                return fr;
            }
        }
    }
}

unsafe extern "C" fn xmlreader_new(argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"XMLReader() takes 0 arguments\0");
    }
    let ptr = Box::into_raw(Box::new(XMLReaderState::new()));
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

pub(crate) unsafe extern "C" fn xmlreader_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<XMLReaderState>()));
    }
}

unsafe extern "C" fn xmlreader_parse(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"parse() takes 1 argument\0");
    }
    let st = &mut *handle.cast::<XMLReaderState>();
    st.parse_source(&*argv)
}

unsafe extern "C" fn xmlreader_get_ch(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getContentHandler() takes 0 arguments\0",
        );
    }
    let st = &*handle.cast::<XMLReaderState>();
    match &st.content_handler {
        Some(h) => NodetreeResult::ok(h.to_owned_val()),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn xmlreader_set_ch(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"setContentHandler() takes 1 argument\0",
        );
    }
    let st = &mut *handle.cast::<XMLReaderState>();
    let arg = &*argv;
    st.content_handler = if arg.tag == NodetreeValTag::None {
        None
    } else {
        HostRef::from_val(arg)
    };
    NodetreeResult::ok_none()
}

unsafe extern "C" fn xmlreader_get_dtd(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getDTDHandler() takes 0 arguments\0",
        );
    }
    let st = &*handle.cast::<XMLReaderState>();
    match &st.dtd_handler {
        Some(h) => NodetreeResult::ok(h.to_owned_val()),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn xmlreader_set_dtd(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"setDTDHandler() takes 1 argument\0",
        );
    }
    let st = &mut *handle.cast::<XMLReaderState>();
    let arg = &*argv;
    st.dtd_handler = if arg.tag == NodetreeValTag::None {
        None
    } else {
        HostRef::from_val(arg)
    };
    NodetreeResult::ok_none()
}

unsafe extern "C" fn xmlreader_get_er(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getEntityResolver() takes 0 arguments\0",
        );
    }
    let st = &*handle.cast::<XMLReaderState>();
    match &st.entity_resolver {
        Some(h) => NodetreeResult::ok(h.to_owned_val()),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn xmlreader_set_er(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"setEntityResolver() takes 1 argument\0",
        );
    }
    let st = &mut *handle.cast::<XMLReaderState>();
    let arg = &*argv;
    st.entity_resolver = if arg.tag == NodetreeValTag::None {
        None
    } else {
        HostRef::from_val(arg)
    };
    NodetreeResult::ok_none()
}

unsafe extern "C" fn xmlreader_get_eh(
    handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getErrorHandler() takes 0 arguments\0",
        );
    }
    let st = &*handle.cast::<XMLReaderState>();
    match &st.error_handler {
        Some(h) => NodetreeResult::ok(h.to_owned_val()),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn xmlreader_set_eh(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"setErrorHandler() takes 1 argument\0",
        );
    }
    let st = &mut *handle.cast::<XMLReaderState>();
    let arg = &*argv;
    st.error_handler = if arg.tag == NodetreeValTag::None {
        None
    } else {
        HostRef::from_val(arg)
    };
    NodetreeResult::ok_none()
}

unsafe extern "C" fn xmlreader_set_locale(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"setLocale() takes 1 argument\0");
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn xmlreader_get_feature(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getFeature() takes 1 argument\0");
    }
    let Some(name) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str feature name\0");
    };
    let st = &*handle.cast::<XMLReaderState>();
    match name {
        FEATURE_NAMESPACES => NodetreeResult::ok(NodetreeVal::bool(st.feature_namespaces)),
        FEATURE_NAMESPACE_PREFIXES => {
            NodetreeResult::ok(NodetreeVal::bool(st.feature_namespace_prefixes))
        }
        FEATURE_STRING_INTERNING => NodetreeResult::ok(NodetreeVal::bool(true)),
        FEATURE_VALIDATION | FEATURE_EXTERNAL_GES | FEATURE_EXTERNAL_PES => {
            NodetreeResult::ok(NodetreeVal::bool(false))
        }
        _ => NodetreeResult::err(
            NodetreeErr::SaxNotRecognized,
            b"feature not recognized\0",
        ),
    }
}

unsafe extern "C" fn xmlreader_set_feature(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"setFeature() takes 2 arguments\0");
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let Some(name) = args[0].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str feature name\0");
    };
    let state = match args[1].tag {
        NodetreeValTag::Bool | NodetreeValTag::Int => args[1].int_val != 0,
        _ => {
            return NodetreeResult::err(NodetreeErr::TypeError, b"expected bool state\0");
        }
    };
    let st = &mut *handle.cast::<XMLReaderState>();
    match name {
        FEATURE_NAMESPACES => {
            st.feature_namespaces = state;
            NodetreeResult::ok_none()
        }
        FEATURE_NAMESPACE_PREFIXES => {
            st.feature_namespace_prefixes = state;
            NodetreeResult::ok_none()
        }
        FEATURE_STRING_INTERNING => {
            if state {
                NodetreeResult::ok_none()
            } else {
                NodetreeResult::err(
                    NodetreeErr::SaxNotSupported,
                    b"string-interning cannot be disabled\0",
                )
            }
        }
        FEATURE_VALIDATION | FEATURE_EXTERNAL_GES | FEATURE_EXTERNAL_PES => {
            if !state {
                NodetreeResult::ok_none()
            } else {
                NodetreeResult::err(
                    NodetreeErr::SaxNotSupported,
                    b"feature is not supported\0",
                )
            }
        }
        _ => NodetreeResult::err(
            NodetreeErr::SaxNotRecognized,
            b"feature not recognized\0",
        ),
    }
}

unsafe extern "C" fn xmlreader_get_property(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"getProperty() takes 1 argument\0");
    }
    let Some(name) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str property name\0");
    };
    let st = &*handle.cast::<XMLReaderState>();
    match name {
        PROPERTY_LEXICAL_HANDLER => match &st.lexical_handler {
            Some(h) => NodetreeResult::ok(h.to_owned_val()),
            None => NodetreeResult::ok_none(),
        },
        PROPERTY_ENCODING => match &st.encoding {
            Some(e) => NodetreeResult::ok(str_to_val(e)),
            None => NodetreeResult::ok_none(),
        },
        _ => NodetreeResult::err(
            NodetreeErr::SaxNotRecognized,
            b"property not recognized\0",
        ),
    }
}

unsafe extern "C" fn xmlreader_set_property(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"setProperty() takes 2 arguments\0");
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let Some(name) = args[0].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str property name\0");
    };
    let st = &mut *handle.cast::<XMLReaderState>();
    match name {
        PROPERTY_LEXICAL_HANDLER => {
            st.lexical_handler = if args[1].tag == NodetreeValTag::None {
                None
            } else {
                HostRef::from_val(&args[1])
            };
            NodetreeResult::ok_none()
        }
        PROPERTY_ENCODING => {
            st.encoding = match args[1].tag {
                NodetreeValTag::None => None,
                NodetreeValTag::Str | NodetreeValTag::Bytes => {
                    args[1].as_utf8().map(String::from)
                }
                _ => {
                    return NodetreeResult::err(
                        NodetreeErr::TypeError,
                        b"expected str or None for encoding\0",
                    );
                }
            };
            NodetreeResult::ok_none()
        }
        _ => NodetreeResult::err(
            NodetreeErr::SaxNotRecognized,
            b"property not recognized\0",
        ),
    }
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"parse\0", PARSE_DOC, xmlreader_parse),
    NodetreeMethodDef::new(b"getContentHandler\0", GET_CH_DOC, xmlreader_get_ch),
    NodetreeMethodDef::new(b"setContentHandler\0", SET_CH_DOC, xmlreader_set_ch),
    NodetreeMethodDef::new(b"getDTDHandler\0", GET_DTD_DOC, xmlreader_get_dtd),
    NodetreeMethodDef::new(b"setDTDHandler\0", SET_DTD_DOC, xmlreader_set_dtd),
    NodetreeMethodDef::new(b"getEntityResolver\0", GET_ER_DOC, xmlreader_get_er),
    NodetreeMethodDef::new(b"setEntityResolver\0", SET_ER_DOC, xmlreader_set_er),
    NodetreeMethodDef::new(b"getErrorHandler\0", GET_EH_DOC, xmlreader_get_eh),
    NodetreeMethodDef::new(b"setErrorHandler\0", SET_EH_DOC, xmlreader_set_eh),
    NodetreeMethodDef::new(b"setLocale\0", SET_LOCALE_DOC, xmlreader_set_locale),
    NodetreeMethodDef::new(b"getFeature\0", GET_FEATURE_DOC, xmlreader_get_feature),
    NodetreeMethodDef::new(b"setFeature\0", SET_FEATURE_DOC, xmlreader_set_feature),
    NodetreeMethodDef::new(b"getProperty\0", GET_PROPERTY_DOC, xmlreader_get_property),
    NodetreeMethodDef::new(b"setProperty\0", SET_PROPERTY_DOC, xmlreader_set_property),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[NodetreePropDef::SENTINEL];

/// Type descriptor for `nodetree.sax.XMLReader`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"XMLReader\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.sax.XMLReader\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(xmlreader_new),
    free_fn: Some(xmlreader_free),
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
