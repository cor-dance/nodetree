use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;
use core::ffi::c_char;
use core::mem::ManuallyDrop;
use core::ptr;
use core::slice;

use exi::dom::{Document, DocumentBuilder, NodeId};
use exi::grammar::{GrammarSet, Grammars};
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{PrefixPolicy, XmlConfig, XmlReader, XmlWriter, XmlWriterConfig};
use exi::Step;

static DOC_TYPE_DOC: &[u8] = b"\
Document([xml_or_stream])\n\
\n\
Documents are XML/EXI streams which contain one root Element node and may\n\
contain Comment, ProcessingInstruction, and other XML node types.\0";

/// Heap-allocated UTF-8 string returned across the C FFI boundary.
#[repr(C)]
pub struct NodetreeStr {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl NodetreeStr {
    pub(crate) fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }

    pub(crate) fn from_string(s: String) -> Self {
        let mut bytes = ManuallyDrop::new(s.into_bytes());
        Self {
            ptr: bytes.as_mut_ptr(),
            len: bytes.len(),
            cap: bytes.capacity(),
        }
    }
}

/// Frees a [`NodetreeStr`] previously returned by nodetree FFI functions.
///
/// # Safety
/// `s` must have been returned by a nodetree FFI function and not yet freed.
#[no_mangle]
pub unsafe extern "C" fn nodetree_str_free(s: NodetreeStr) {
    if !s.ptr.is_null() && s.cap > 0 {
        drop(alloc::vec::Vec::from_raw_parts(s.ptr, s.len, s.cap));
    }
}

struct StringsGuard(*mut GlobalStrings);

impl Drop for StringsGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was allocated with `Box::into_raw` and is dropped
            // only after `DocState` has finished dropping.
            unsafe { drop(Box::from_raw(self.0)) };
        }
    }
}

struct StreamState {
    reader: ManuallyDrop<XmlReader<'static, 4096>>,
    builder: ManuallyDrop<DocumentBuilder<'static>>,
    grammars: *mut Grammars<'static>,
    grammar_set: *mut GrammarSet,
}

impl StreamState {
    fn new(strings: &'static GlobalStrings) -> Option<Self> {
        let grammar_set = Box::into_raw(Box::new(GrammarSet::schemaless()));
        // SAFETY: `grammar_set` and `strings` outlive `grammars` and `reader`.
        let grammars = unsafe {
            match (*grammar_set).attach(strings) {
                Ok(g) => Box::into_raw(Box::new(g)),
                Err(_) => {
                    drop(Box::from_raw(grammar_set));
                    return None;
                }
            }
        };
        let reader = unsafe { XmlReader::new(XmlConfig::new(), &*grammars) };
        let builder = DocumentBuilder::new(strings);
        Some(Self {
            reader: ManuallyDrop::new(reader),
            builder: ManuallyDrop::new(builder),
            grammars,
            grammar_set,
        })
    }

    /// Feeds `data` (or marks EOF when `eof` is true) and drains available events.
    /// Returns `0` for NeedInput, `1` for End, `-1` for error.
    fn feed(&mut self, mut data: &[u8], eof: bool) -> i32 {
        loop {
            if !data.is_empty() {
                let n = self.reader.feed(data);
                data = &data[n..];
            } else if eof {
                self.reader.end_input();
            }

            loop {
                match self.reader.next() {
                    Ok(Step::Event(ev, meta)) => {
                        if self.builder.event_at(&ev, Some(&meta)).is_err() {
                            return -1;
                        }
                    }
                    Ok(Step::NeedInput) => {
                        if data.is_empty() {
                            return 0;
                        }
                        break;
                    }
                    Ok(Step::End) => return 1,
                    Err(_) => return -1,
                }
            }
        }
    }
}

impl Drop for StreamState {
    fn drop(&mut self) {
        // SAFETY: Drop `reader` and `builder` before freeing `grammars` and `grammar_set`.
        unsafe {
            ManuallyDrop::drop(&mut self.reader);
            ManuallyDrop::drop(&mut self.builder);
            drop(Box::from_raw(self.grammars));
            drop(Box::from_raw(self.grammar_set));
        }
    }
}

enum DocState {
    Ready(Document<'static>),
    Streaming(Box<StreamState>),
}

/// Shared inner document state owning an `exi::dom::Document` (or incremental
/// `StreamState`) and its `GlobalStrings`.
pub(crate) struct NodetreeDocInner {
    state: DocState,
    _strings: StringsGuard,
}

impl NodetreeDocInner {
    pub(crate) fn doc(&self) -> &Document<'static> {
        match &self.state {
            DocState::Ready(d) => d,
            DocState::Streaming(s) => s.builder.document(),
        }
    }

    pub(crate) fn doc_mut(&mut self) -> &mut Document<'static> {
        match &mut self.state {
            DocState::Ready(d) => d,
            DocState::Streaming(s) => s.builder.document_mut(),
        }
    }

    pub(crate) fn new_empty() -> Option<Rc<RefCell<Self>>> {
        let strings = Box::into_raw(Box::new(GlobalStrings::new(GlobalConfig::new()).ok()?));
        // SAFETY: `StringsGuard` is declared after `state`, so `state` drops first.
        let doc = unsafe { Document::new(&*strings) };
        Some(Rc::new(RefCell::new(Self {
            state: DocState::Ready(doc),
            _strings: StringsGuard(strings),
        })))
    }

    pub(crate) fn new_streaming() -> Option<Rc<RefCell<Self>>> {
        let strings = Box::into_raw(Box::new(GlobalStrings::new(GlobalConfig::new()).ok()?));
        // SAFETY: `StringsGuard` is declared after `state`, so `state` drops first.
        let Some(stream) = (unsafe { StreamState::new(&*strings) }) else {
            unsafe { drop(Box::from_raw(strings)) };
            return None;
        };
        Some(Rc::new(RefCell::new(Self {
            state: DocState::Streaming(Box::new(stream)),
            _strings: StringsGuard(strings),
        })))
    }

    pub(crate) fn node_to_xml(doc: &Rc<RefCell<Self>>, node: NodeId) -> NodetreeStr {
        let inner = doc.borrow();
        let cfg = XmlWriterConfig::new().prefixes(PrefixPolicy::FromEvents);
        let mut writer = XmlWriter::new(alloc::vec::Vec::new(), cfg);
        if inner.doc().write_subtree(node, &mut writer).is_err() {
            return NodetreeStr::empty();
        }
        match String::from_utf8(writer.into_sink()) {
            Ok(s) => NodetreeStr::from_string(s),
            Err(_) => NodetreeStr::empty(),
        }
    }

    pub(crate) fn attr_get(&self, elem: NodeId, name: &str) -> NodetreeStr {
        match self.doc().attribute(elem, name) {
            Some(val) => NodetreeStr::from_string(val),
            None => NodetreeStr::empty(),
        }
    }

    pub(crate) fn attr_set(&mut self, elem: NodeId, name: &str, val: &str) -> bool {
        self.doc_mut().set_attribute(elem, name, val).is_ok()
    }

    pub(crate) fn attr_del(&mut self, elem: NodeId, name: &str) -> bool {
        self.doc_mut().remove_attribute(elem, name)
    }

    pub(crate) fn attr_has(&self, elem: NodeId, name: &str) -> bool {
        self.doc().attribute_node(elem, name).is_some()
    }

    fn from_xml(xml: &[u8]) -> Option<Rc<RefCell<Self>>> {
        let strings = Box::into_raw(Box::new(GlobalStrings::new(GlobalConfig::new()).ok()?));
        // SAFETY: `StringsGuard` is declared after `state`, so `state` drops first.
        let doc = unsafe { Document::parse_xml(&*strings, xml) };
        match doc {
            Ok(doc) => Some(Rc::new(RefCell::new(Self {
                state: DocState::Ready(doc),
                _strings: StringsGuard(strings),
            }))),
            Err(_) => {
                // SAFETY: `doc` was not stored; reclaim `strings`.
                unsafe { drop(Box::from_raw(strings)) };
                None
            }
        }
    }
}

/// Opaque document handle passed across the C FFI boundary.
pub struct NodetreeDoc(pub(crate) Rc<RefCell<NodetreeDocInner>>);

/// Returns a null-terminated pointer to the `Document` type docstring.
#[no_mangle]
pub extern "C" fn nodetree_doc_doc() -> *const c_char {
    DOC_TYPE_DOC.as_ptr().cast::<c_char>()
}

/// Allocates an empty `NodetreeDoc`. Returns null on allocation failure.
#[no_mangle]
pub extern "C" fn nodetree_doc_new() -> *mut NodetreeDoc {
    match NodetreeDocInner::new_empty() {
        Some(inner) => Box::into_raw(Box::new(NodetreeDoc(inner))),
        None => ptr::null_mut(),
    }
}

/// Allocates an incremental streaming `NodetreeDoc`. Returns null on allocation failure.
#[no_mangle]
pub extern "C" fn nodetree_doc_new_stream() -> *mut NodetreeDoc {
    match NodetreeDocInner::new_streaming() {
        Some(inner) => Box::into_raw(Box::new(NodetreeDoc(inner))),
        None => ptr::null_mut(),
    }
}

/// Feeds a chunk of XML bytes into a streaming `NodetreeDoc`.
/// Returns `0` if more input is needed, `1` if the document stream ended, or `-1` on error.
///
/// # Safety
/// `doc` must be a valid pointer to a `NodetreeDoc`. If `len > 0`, `ptr` must
/// point to `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_feed(
    doc: *mut NodetreeDoc,
    ptr: *const u8,
    len: usize,
) -> i32 {
    let Some(doc) = doc.as_mut() else {
        return -1;
    };
    let bytes = if len == 0 {
        &[]
    } else if ptr.is_null() {
        return -1;
    } else {
        slice::from_raw_parts(ptr, len)
    };
    let mut inner = doc.0.borrow_mut();
    match &mut inner.state {
        DocState::Streaming(stream) => stream.feed(bytes, false),
        DocState::Ready(_) => 1,
    }
}

/// Signals end-of-input on a streaming `NodetreeDoc` and drains remaining events.
/// Returns `1` on completion or `-1` on error.
///
/// # Safety
/// `doc` must be a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_end_input(doc: *mut NodetreeDoc) -> i32 {
    let Some(doc) = doc.as_mut() else {
        return -1;
    };
    let mut inner = doc.0.borrow_mut();
    match &mut inner.state {
        DocState::Streaming(stream) => stream.feed(&[], true),
        DocState::Ready(_) => 1,
    }
}

/// Returns `true` if the document is still in incremental streaming mode.
///
/// # Safety
/// `doc` must be null or a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_is_streaming(doc: *const NodetreeDoc) -> bool {
    let Some(doc) = doc.as_ref() else {
        return false;
    };
    matches!(doc.0.borrow().state, DocState::Streaming(_))
}

/// Parses UTF-8 XML bytes into a new `NodetreeDoc`. Returns null on error.
///
/// # Safety
/// If `len > 0`, `ptr` must point to `len` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_parse_xml(ptr: *const u8, len: usize) -> *mut NodetreeDoc {
    if len == 0 {
        return nodetree_doc_new();
    }
    if ptr.is_null() {
        return ptr::null_mut();
    }
    let bytes = slice::from_raw_parts(ptr, len);
    match NodetreeDocInner::from_xml(bytes) {
        Some(inner) => Box::into_raw(Box::new(NodetreeDoc(inner))),
        None => ptr::null_mut(),
    }
}

/// Frees a `NodetreeDoc` allocated by `nodetree_doc_new` or `nodetree_doc_parse_xml`.
///
/// # Safety
/// `doc` must be null or a valid pointer returned by `nodetree_doc_new` / `nodetree_doc_parse_xml`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_free(doc: *mut NodetreeDoc) {
    if !doc.is_null() {
        drop(Box::from_raw(doc));
    }
}

/// Serializes the document to XML. Returns an empty `NodetreeStr` on error.
///
/// # Safety
/// `doc` must be null or a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_to_xml(doc: *const NodetreeDoc) -> NodetreeStr {
    let Some(doc) = doc.as_ref() else {
        return NodetreeStr::empty();
    };
    match doc.0.borrow().doc().to_xml() {
        Ok(xml) => NodetreeStr::from_string(xml),
        Err(_) => NodetreeStr::empty(),
    }
}

/// Returns the number of direct child nodes on the document.
///
/// # Safety
/// `doc` must be null or a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_len(doc: *const NodetreeDoc) -> usize {
    let Some(doc) = doc.as_ref() else {
        return 0;
    };
    let inner = doc.0.borrow();
    inner.doc().children(inner.doc().document_node()).count()
}

/// Returns `true` if the document has a root element.
///
/// # Safety
/// `doc` must be null or a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_has_root(doc: *const NodetreeDoc) -> bool {
    let Some(doc) = doc.as_ref() else {
        return false;
    };
    doc.0.borrow().doc().root().is_some()
}

/// Gets an attribute on the document's root element.
/// Returns `NodetreeStr { ptr: null, .. }` if there is no root or attribute.
///
/// # Safety
/// `doc` must be a valid pointer to a `NodetreeDoc`, and `key_ptr` must point
/// to `key_len` readable UTF-8 bytes.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_attr_get(
    doc: *const NodetreeDoc,
    key_ptr: *const u8,
    key_len: usize,
) -> NodetreeStr {
    let Some(doc) = doc.as_ref() else {
        return NodetreeStr::empty();
    };
    if key_ptr.is_null() || key_len == 0 {
        return NodetreeStr::empty();
    }
    let Ok(key) = core::str::from_utf8(slice::from_raw_parts(key_ptr, key_len)) else {
        return NodetreeStr::empty();
    };
    let inner = doc.0.borrow();
    let Some(root) = inner.doc().root() else {
        return NodetreeStr::empty();
    };
    inner.attr_get(root, key)
}

/// Sets an attribute on the document's root element. Returns `false` if there is
/// no root element or on invalid UTF-8 / attribute error.
///
/// # Safety
/// `doc` must be a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_attr_set(
    doc: *mut NodetreeDoc,
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
) -> bool {
    let Some(doc) = doc.as_mut() else {
        return false;
    };
    if key_ptr.is_null() || key_len == 0 {
        return false;
    }
    let Ok(key) = core::str::from_utf8(slice::from_raw_parts(key_ptr, key_len)) else {
        return false;
    };
    let val = if val_len == 0 || val_ptr.is_null() {
        ""
    } else {
        let Ok(s) = core::str::from_utf8(slice::from_raw_parts(val_ptr, val_len)) else {
            return false;
        };
        s
    };
    let mut inner = doc.0.borrow_mut();
    let Some(root) = inner.doc().root() else {
        return false;
    };
    inner.attr_set(root, key, val)
}

/// Removes an attribute from the document's root element.
///
/// # Safety
/// `doc` must be a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_attr_del(
    doc: *mut NodetreeDoc,
    key_ptr: *const u8,
    key_len: usize,
) -> bool {
    let Some(doc) = doc.as_mut() else {
        return false;
    };
    if key_ptr.is_null() || key_len == 0 {
        return false;
    }
    let Ok(key) = core::str::from_utf8(slice::from_raw_parts(key_ptr, key_len)) else {
        return false;
    };
    let mut inner = doc.0.borrow_mut();
    let Some(root) = inner.doc().root() else {
        return false;
    };
    inner.attr_del(root, key)
}

/// Returns `true` if the document's root element has the named attribute.
///
/// # Safety
/// `doc` must be a valid pointer to a `NodetreeDoc`.
#[no_mangle]
pub unsafe extern "C" fn nodetree_doc_attr_has(
    doc: *const NodetreeDoc,
    key_ptr: *const u8,
    key_len: usize,
) -> bool {
    let Some(doc) = doc.as_ref() else {
        return false;
    };
    if key_ptr.is_null() || key_len == 0 {
        return false;
    }
    let Ok(key) = core::str::from_utf8(slice::from_raw_parts(key_ptr, key_len)) else {
        return false;
    };
    let inner = doc.0.borrow();
    let Some(root) = inner.doc().root() else {
        return false;
    };
    inner.attr_has(root, key)
}
