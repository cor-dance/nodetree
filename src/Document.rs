use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;
use core::ffi::{c_char, c_void};
use core::mem::ManuallyDrop;
use core::ptr;
use core::slice;

use exi::dom::{Document, DocumentBuilder, NodeId};
use exi::grammar::{GrammarSet, Grammars};
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{PrefixPolicy, XmlConfig, XmlReader, XmlWriter, XmlWriterConfig};
use exi::Step;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
    NodetreeValTag,
};

use crate::Comment::NodetreeComment;
use crate::Element::NodetreeElement;
use crate::ProcessingInstruction::NodetreePI;
use crate::node::{
    child_to_result, nodetree_doc_append_comment, nodetree_doc_append_elem, nodetree_doc_append_pi,
    nodetree_doc_child_del, nodetree_doc_child_get, nodetree_doc_child_set_comment,
    nodetree_doc_child_set_elem, nodetree_doc_child_set_pi, nodetree_doc_has_elem,
    nodetree_doc_pop, nodetree_doc_root_get, nodetree_doc_root_set,
};

static DOC_TYPE_DOC: &[u8] = b"\
Document([xml_or_stream])\n\
\n\
Documents are XML/EXI trees which contain one root Element node and may\n\
contain Comment and ProcessingInstruction nodes.\n\
\n\
Parse an XML string:\n\
\n\
    >>> import nodetree\n\
    >>> d = nodetree.Document('<!-- Start --><root folder=\"foo\"></root><!-- End -->')\n\
    >>> len(d)\n\
    3\n\
    >>> d['folder']\n\
    'foo'\n\
    >>> d[1]\n\
    <root folder=\"foo\"/>\n\
\n\
Parse from a file-like object:\n\
\n\
    >>> import io, nodetree\n\
    >>> f = io.BytesIO(b'<config mode=\"fast\"><item>1</item></config>')\n\
    >>> d = nodetree.Document(f)\n\
    >>> d['mode']\n\
    'fast'\n\
    >>> d.root[0][0]\n\
    '1'\n\
\n\
Stream incrementally from an asyncio.StreamReader:\n\
\n\
    >>> import asyncio, nodetree\n\
    >>> async def demo():\n\
    ...     reader = asyncio.StreamReader()\n\
    ...     d = nodetree.Document(reader)\n\
    ...     assert len(d) == 0\n\
    ...     d.feed(b'<stream><msg id=\"1\">hi</msg>')\n\
    ...     return len(d), d.root[0]['id']\n\
    >>> asyncio.run(demo())\n\
    (1, '1')\n\0";

static DOC_APPEND_DOC: &[u8] = b"\
Document.append(node)\n\
\n\
Append an Element, Comment, or ProcessingInstruction to the document.\n\
\n\
    >>> import nodetree\n\
    >>> d = nodetree.Document()\n\
    >>> d.append(nodetree.Comment(' Before '))\n\
    >>> d.append(nodetree.Element('library'))\n\
    >>> d.append(nodetree.Comment(' After '))\n\
    >>> d\n\
    <!-- Before --><library/><!-- After -->\n\
    >>> d.append('text')\n\
    Traceback (most recent call last):\n\
        ...\n\
    TypeError: Text nodes can only be added to an Element node.\n\
    >>> d.append(nodetree.Element('extra'))\n\
    Traceback (most recent call last):\n\
        ...\n\
    ValueError: Document already contains a root Element\n\0";

static DOC_FEED_DOC: &[u8] = b"\
Document.feed([chunk])\n\
\n\
Feed a bytes/str chunk into a streaming Document, or None/empty for EOF.\n\
Returns True when the document stream is complete, False if more input is needed.\n\
\n\
    >>> import asyncio, nodetree\n\
    >>> async def feed_demo():\n\
    ...     d = nodetree.Document(asyncio.StreamReader())\n\
    ...     done1 = d.feed(b'<!-- head --><root>')\n\
    ...     n1 = len(d)\n\
    ...     done2 = d.feed(b'</root>')\n\
    ...     done3 = d.feed()\n\
    ...     return done1, n1, done2, done3, len(d)\n\
    >>> asyncio.run(feed_demo())\n\
    (False, 2, False, True, 2)\n\
    >>> d = nodetree.Document('<a/>')\n\
    >>> d.feed()\n\
    True\n\0";

static DOC_POP_DOC: &[u8] = b"\
Document.pop([index=-1])\n\
\n\
Remove and return a child node by index.\n\
\n\
    >>> import nodetree\n\
    >>> d = nodetree.Document('<!-- a --><root/><!-- b -->')\n\
    >>> d.pop(0)\n\
    <!-- a -->\n\
    >>> d.pop()\n\
    <!-- b -->\n\
    >>> len(d)\n\
    1\n\
    >>> nodetree.Document().pop()\n\
    Traceback (most recent call last):\n\
        ...\n\
    IndexError: pop from empty Document\n\0";

static DOC_ROOT_DOC: &[u8] = b"\
Document.root\n\
\n\
Get, replace, or delete the document's root Element.\n\
\n\
    >>> import nodetree\n\
    >>> d = nodetree.Document('<!-- start --><catalog/>')\n\
    >>> d.root\n\
    <catalog/>\n\
    >>> d.root = nodetree.Element('library')\n\
    >>> d\n\
    <!-- start --><library/>\n\
    >>> del d.root\n\
    >>> d.root is None\n\
    True\n\0";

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

/// String table bounds for each document's `GlobalStrings`.
///
/// Every `Document`, and every `Element`, `Comment` or `ProcessingInstruction`
/// made on its own, has its own tables. With `std` they use the host defaults
/// (16 KiB chunks). Without `std` (MicroPython on devices) they use
/// `GlobalConfig::device()`: 1 KiB chunks, at most 64 KiB and 4096 strings per
/// table. With host defaults one `Element` costs about 40 KB of C heap, which
/// exhausts an ESP32-C6 after a handful of elements.
fn strings_config() -> GlobalConfig {
    #[cfg(feature = "std")]
    let config = GlobalConfig::new();
    #[cfg(not(feature = "std"))]
    let config = GlobalConfig::device();
    config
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
        let strings = Box::into_raw(Box::new(GlobalStrings::new(strings_config()).ok()?));
        // SAFETY: `StringsGuard` is declared after `state`, so `state` drops first.
        let doc = unsafe { Document::new(&*strings) };
        Some(Rc::new(RefCell::new(Self {
            state: DocState::Ready(doc),
            _strings: StringsGuard(strings),
        })))
    }

    pub(crate) fn new_streaming() -> Option<Rc<RefCell<Self>>> {
        let strings = Box::into_raw(Box::new(GlobalStrings::new(strings_config()).ok()?));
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
        let strings = Box::into_raw(Box::new(GlobalStrings::new(strings_config()).ok()?));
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

/// Returns a null-terminated pointer to the `Document.append` docstring.
#[no_mangle]
pub extern "C" fn nodetree_doc_append_doc() -> *const c_char {
    DOC_APPEND_DOC.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to the `Document.feed` docstring.
#[no_mangle]
pub extern "C" fn nodetree_doc_feed_doc() -> *const c_char {
    DOC_FEED_DOC.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to the `Document.pop` docstring.
#[no_mangle]
pub extern "C" fn nodetree_doc_pop_doc() -> *const c_char {
    DOC_POP_DOC.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to the `Document.root` docstring.
#[no_mangle]
pub extern "C" fn nodetree_doc_root_doc() -> *const c_char {
    DOC_ROOT_DOC.as_ptr().cast::<c_char>()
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

unsafe extern "C" fn doc_new_cb(argc: usize, argv: *const NodetreeVal) -> NodetreeResult {
    if argc > 1 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"Document() takes at most 1 argument\0",
        );
    }
    if argc == 0 || argv.is_null() || (*argv).tag == NodetreeValTag::None {
        let ptr = nodetree_doc_new();
        if ptr.is_null() {
            return NodetreeResult::err(NodetreeErr::MemoryError, b"failed to allocate Document\0");
        }
        return NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF));
    }
    let arg = &*argv;
    if arg.tag == NodetreeValTag::Stream {
        let ptr = nodetree_doc_new_stream();
        if ptr.is_null() {
            return NodetreeResult::err(NodetreeErr::MemoryError, b"failed to allocate Document\0");
        }
        return NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF));
    }
    let Some(bytes) = arg.as_bytes() else {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"Document() expects str, bytes, or a stream with read()\0",
        );
    };
    let ptr = nodetree_doc_parse_xml(bytes.as_ptr(), bytes.len());
    if ptr.is_null() {
        return NodetreeResult::err(NodetreeErr::ValueError, b"failed to parse XML document\0");
    }
    NodetreeResult::ok(NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn doc_free_cb(handle: *mut c_void) {
    nodetree_doc_free(handle.cast::<NodetreeDoc>());
}

unsafe extern "C" fn doc_str_cb(handle: *const c_void) -> NodetreeResult {
    let s = nodetree_doc_to_xml(handle.cast::<NodetreeDoc>());
    NodetreeResult::ok(NodetreeVal::from_str(s))
}

unsafe extern "C" fn doc_len_cb(handle: *const c_void) -> isize {
    nodetree_doc_len(handle.cast::<NodetreeDoc>()) as isize
}

unsafe extern "C" fn doc_contains_cb(
    handle: *const c_void,
    key: *const NodetreeVal,
) -> NodetreeResult {
    if key.is_null() {
        return NodetreeResult::ok(NodetreeVal::bool(false));
    }
    let doc = handle.cast::<NodetreeDoc>();
    let k = &*key;
    let has = match k.tag {
        NodetreeValTag::Obj if k.type_def == &super::Element::TYPE_DEF => {
            nodetree_doc_has_elem(doc, k.ptr.cast::<NodetreeElement>())
        }
        NodetreeValTag::Str | NodetreeValTag::Bytes => {
            let Some(s) = k.as_utf8() else {
                return NodetreeResult::ok(NodetreeVal::bool(false));
            };
            nodetree_doc_attr_has(doc, s.as_ptr(), s.len())
        }
        _ => false,
    };
    NodetreeResult::ok(NodetreeVal::bool(has))
}

unsafe extern "C" fn doc_getitem_cb(
    handle: *const c_void,
    key: *const NodetreeVal,
) -> NodetreeResult {
    if key.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"invalid index\0");
    }
    let doc = handle.cast::<NodetreeDoc>();
    match (*key).tag {
        NodetreeValTag::Int => child_to_result(nodetree_doc_child_get(doc, (*key).int_val)),
        NodetreeValTag::Str | NodetreeValTag::Bytes => {
            let Some(k) = (*key).as_utf8() else {
                return NodetreeResult::err(NodetreeErr::TypeError, b"attribute name must be UTF-8\0");
            };
            let val = nodetree_doc_attr_get(doc, k.as_ptr(), k.len());
            if val.ptr.is_null() {
                return NodetreeResult::err(NodetreeErr::KeyError, b"attribute not found\0");
            }
            NodetreeResult::ok(NodetreeVal::from_str(val))
        }
        _ => NodetreeResult::err(NodetreeErr::TypeError, b"Document indices must be int or str\0"),
    }
}

unsafe extern "C" fn doc_setitem_cb(
    handle: *mut c_void,
    key: *const NodetreeVal,
    val: *const NodetreeVal,
) -> NodetreeResult {
    if key.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"invalid index\0");
    }
    let doc = handle.cast::<NodetreeDoc>();
    match (*key).tag {
        NodetreeValTag::Int => {
            let idx = (*key).int_val;
            if val.is_null() {
                if !nodetree_doc_child_del(doc, idx) {
                    return NodetreeResult::err(
                        NodetreeErr::IndexError,
                        b"child index out of range\0",
                    );
                }
                return NodetreeResult::ok_none();
            }
            let v = &*val;
            match v.tag {
                NodetreeValTag::Str | NodetreeValTag::Bytes => {
                    NodetreeResult::err(
                        NodetreeErr::TypeError,
                        b"Text nodes can only be added to an Element node.\0",
                    )
                }
                NodetreeValTag::Obj if v.type_def == &super::Element::TYPE_DEF => {
                    let rc = nodetree_doc_child_set_elem(doc, idx, v.ptr.cast::<NodetreeElement>());
                    if rc == -2 {
                        NodetreeResult::err(
                            NodetreeErr::ValueError,
                            b"Document already contains a root Element\0",
                        )
                    } else if rc < 0 {
                        NodetreeResult::err(NodetreeErr::IndexError, b"child index out of range\0")
                    } else {
                        NodetreeResult::ok_none()
                    }
                }
                NodetreeValTag::Obj if v.type_def == &super::Comment::TYPE_DEF => {
                    if !nodetree_doc_child_set_comment(doc, idx, v.ptr.cast::<NodetreeComment>()) {
                        return NodetreeResult::err(
                            NodetreeErr::IndexError,
                            b"child index out of range\0",
                        );
                    }
                    NodetreeResult::ok_none()
                }
                NodetreeValTag::Obj if v.type_def == &super::ProcessingInstruction::TYPE_DEF => {
                    if !nodetree_doc_child_set_pi(doc, idx, v.ptr.cast::<NodetreePI>()) {
                        return NodetreeResult::err(
                            NodetreeErr::IndexError,
                            b"child index out of range\0",
                        );
                    }
                    NodetreeResult::ok_none()
                }
                _ => NodetreeResult::err(NodetreeErr::TypeError, b"Unsupported XML type\0"),
            }
        }
        NodetreeValTag::Str | NodetreeValTag::Bytes => {
            let Some(k) = (*key).as_utf8() else {
                return NodetreeResult::err(NodetreeErr::TypeError, b"attribute name must be UTF-8\0");
            };
            if val.is_null() {
                if !nodetree_doc_attr_del(doc, k.as_ptr(), k.len()) {
                    return NodetreeResult::err(NodetreeErr::KeyError, b"attribute not found\0");
                }
                return NodetreeResult::ok_none();
            }
            let Some(v_str) = (*val).as_utf8() else {
                return NodetreeResult::err(
                    NodetreeErr::TypeError,
                    b"attribute value must be str or bytes\0",
                );
            };
            if !nodetree_doc_attr_set(doc, k.as_ptr(), k.len(), v_str.as_ptr(), v_str.len()) {
                return NodetreeResult::err(NodetreeErr::KeyError, b"Document has no root element\0");
            }
            NodetreeResult::ok_none()
        }
        _ => NodetreeResult::err(NodetreeErr::TypeError, b"Document indices must be int or str\0"),
    }
}

unsafe extern "C" fn doc_append_cb(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"append() takes 1 argument\0");
    }
    let doc = handle.cast::<NodetreeDoc>();
    let item = &*argv;
    match item.tag {
        NodetreeValTag::Str | NodetreeValTag::Bytes => NodetreeResult::err(
            NodetreeErr::TypeError,
            b"Text nodes can only be added to an Element node.\0",
        ),
        NodetreeValTag::Obj if item.type_def == &super::Element::TYPE_DEF => {
            let rc = nodetree_doc_append_elem(doc, item.ptr.cast::<NodetreeElement>());
            if rc == -2 {
                NodetreeResult::err(
                    NodetreeErr::ValueError,
                    b"Document already contains a root Element\0",
                )
            } else if rc < 0 {
                NodetreeResult::err(NodetreeErr::ValueError, b"error appending Element\0")
            } else {
                NodetreeResult::ok_none()
            }
        }
        NodetreeValTag::Obj if item.type_def == &super::Comment::TYPE_DEF => {
            if !nodetree_doc_append_comment(doc, item.ptr.cast::<NodetreeComment>()) {
                return NodetreeResult::err(NodetreeErr::ValueError, b"error appending Comment\0");
            }
            NodetreeResult::ok_none()
        }
        NodetreeValTag::Obj if item.type_def == &super::ProcessingInstruction::TYPE_DEF => {
            if !nodetree_doc_append_pi(doc, item.ptr.cast::<NodetreePI>()) {
                return NodetreeResult::err(
                    NodetreeErr::ValueError,
                    b"error appending ProcessingInstruction\0",
                );
            }
            NodetreeResult::ok_none()
        }
        _ => NodetreeResult::err(NodetreeErr::TypeError, b"Unsupported XML type\0"),
    }
}

unsafe extern "C" fn doc_feed_cb(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc > 1 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"feed() takes at most 1 argument\0");
    }
    let doc = handle.cast::<NodetreeDoc>();
    let status = if argc == 0 || argv.is_null() || (*argv).tag == NodetreeValTag::None {
        nodetree_doc_end_input(doc)
    } else {
        let Some(bytes) = (*argv).as_bytes() else {
            return NodetreeResult::err(
                NodetreeErr::TypeError,
                b"feed() expects bytes, str, or None\0",
            );
        };
        if bytes.is_empty() {
            nodetree_doc_end_input(doc)
        } else {
            nodetree_doc_feed(doc, bytes.as_ptr(), bytes.len())
        }
    };
    if status < 0 {
        return NodetreeResult::err(NodetreeErr::ValueError, b"XML stream parse error\0");
    }
    NodetreeResult::ok(NodetreeVal::bool(status > 0))
}

unsafe extern "C" fn doc_pop_cb(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc > 1 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"pop() takes at most 1 argument\0");
    }
    let doc = handle.cast::<NodetreeDoc>();
    if nodetree_doc_len(doc) == 0 {
        return NodetreeResult::err(NodetreeErr::IndexError, b"pop from empty Document\0");
    }
    let idx = if argc == 1 && !argv.is_null() {
        if (*argv).tag != NodetreeValTag::Int {
            return NodetreeResult::err(NodetreeErr::TypeError, b"pop() index must be int\0");
        }
        (*argv).int_val
    } else {
        -1
    };
    child_to_result(nodetree_doc_pop(doc, idx))
}

unsafe extern "C" fn doc_root_get_cb(handle: *const c_void) -> NodetreeResult {
    let root = nodetree_doc_root_get(handle.cast::<NodetreeDoc>());
    if root.is_null() {
        NodetreeResult::ok_none()
    } else {
        NodetreeResult::ok(NodetreeVal::obj(
            root.cast::<c_void>(),
            &super::Element::TYPE_DEF,
        ))
    }
}

unsafe extern "C" fn doc_root_set_cb(
    handle: *mut c_void,
    val: *const NodetreeVal,
) -> NodetreeResult {
    let doc = handle.cast::<NodetreeDoc>();
    if val.is_null() || (*val).tag == NodetreeValTag::None {
        nodetree_doc_root_set(doc, ptr::null());
        return NodetreeResult::ok_none();
    }
    let v = &*val;
    if v.tag != NodetreeValTag::Obj || v.type_def != &super::Element::TYPE_DEF {
        return NodetreeResult::err(NodetreeErr::TypeError, b"root attribute must be an Element\0");
    }
    if !nodetree_doc_root_set(doc, v.ptr.cast::<NodetreeElement>()) {
        return NodetreeResult::err(NodetreeErr::ValueError, b"failed to set Document.root\0");
    }
    NodetreeResult::ok_none()
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"append\0", DOC_APPEND_DOC, doc_append_cb),
    NodetreeMethodDef::new(b"feed\0", DOC_FEED_DOC, doc_feed_cb),
    NodetreeMethodDef::new(b"pop\0", DOC_POP_DOC, doc_pop_cb),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef {
        name: b"root\0".as_ptr().cast::<c_char>(),
        doc: DOC_ROOT_DOC.as_ptr().cast::<c_char>(),
        get: Some(doc_root_get_cb),
        set: Some(doc_root_set_cb),
    },
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.Document`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"Document\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.Document\0".as_ptr().cast::<c_char>(),
    doc: DOC_TYPE_DOC.as_ptr().cast::<c_char>(),
    accepts_stream: true,
    new_fn: Some(doc_new_cb),
    free_fn: Some(doc_free_cb),
    str_fn: Some(doc_str_cb),
    len_fn: Some(doc_len_cb),
    contains_fn: Some(doc_contains_cb),
    getitem_fn: Some(doc_getitem_cb),
    setitem_fn: Some(doc_setitem_cb),
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: false,
    basetype: false,
    init_fn: None,
    new_kw_names: ptr::null(),
};
