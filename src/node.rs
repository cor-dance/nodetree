//! Trees, and the nodes Python holds on to.
//!
//! A [`Tree`] owns one `exi::dom::Document`. Every Python operation works on
//! that document: nodetree keeps no second copy of the structure.
//!
//! | Python | `exi::dom` |
//! |---|---|
//! | `parent.append(child)`, `parent[i] = child` | `append_child`, `replace`, after `adopt` when the child comes from another document |
//! | `parent.pop(i)`, `del parent[i]` | `unlink` |
//! | the last reference to a detached branch goes away | `remove` |
//!
//! # Live references
//!
//! A [`Node`] is what `Element`, `Comment` and `ProcessingInstruction` objects
//! point to. A tree has one per node Python can reach, listed in
//! [`Tree::handles`], so two Python objects for one node share it and compare
//! equal. When a branch moves to another document `exi::dom` gives its nodes
//! new ids, and the move updates every `Node` inside it. References to the
//! branch and to its descendants follow it.
//!
//! A detached branch belongs to the document it left, and lives as long as
//! Python holds any node in it. A long stream can therefore pop a stanza,
//! drop it, and have its memory back while the stream stays open.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::rc::{Rc, Weak};
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use exi::dom::{Document, NodeId, NodeKind};
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{PrefixPolicy, XmlWriter, XmlWriterConfig};
use exi::Name;

use crate::ffi::{index_err, type_err, value_err, NodetreeVal, NodetreeValTag, Ret};
use crate::stream::StreamState;

pub(crate) const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// The string tables every document shares.
///
/// Sharing them gives a name the same ids in every document, which is what
/// lets exege match a stylesheet's names against a source document's, and
/// lets a branch move between documents without interning its names again.
/// Strings are counted, and freed with the last document that uses them.
///
/// Without `std` (MicroPython on devices) the tables use
/// `GlobalConfig::device()`: 1 KiB chunks, at most 64 KiB and 4096 strings per
/// table, for all documents together.
pub(crate) fn strings() -> Ret<&'static GlobalStrings> {
    static STRINGS: AtomicPtr<GlobalStrings> = AtomicPtr::new(core::ptr::null_mut());
    let mut p = STRINGS.load(Ordering::Acquire);
    if p.is_null() {
        #[cfg(feature = "std")]
        let config = GlobalConfig::new();
        #[cfg(not(feature = "std"))]
        let config = GlobalConfig::device();
        p = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(GlobalStrings::new(config)?));
        STRINGS.store(p, Ordering::Release);
    }
    // SAFETY: made above and never freed. The interpreter's lock keeps two
    // threads from making it at once.
    Ok(unsafe { &*p })
}

pub(crate) enum DocState {
    Ready(Document<'static>),
    Streaming(alloc::boxed::Box<StreamState>),
}

/// One document and the nodes of it Python holds.
pub struct Tree {
    pub(crate) state: DocState,
    /// Keyed by the node's address, which a move between documents keeps.
    handles: RefCell<BTreeMap<usize, Weak<Node>>>,
}

pub type TreeRef = Rc<RefCell<Tree>>;

/// A node some Python object refers to.
pub struct Node {
    tree: RefCell<TreeRef>,
    id: Cell<NodeId>,
}

pub type NodeRef = Rc<Node>;

impl Tree {
    pub(crate) fn from_state(state: DocState) -> TreeRef {
        Rc::new(RefCell::new(Tree {
            state,
            handles: RefCell::default(),
        }))
    }

    pub(crate) fn from_doc(doc: Document<'static>) -> TreeRef {
        Self::from_state(DocState::Ready(doc))
    }

    pub(crate) fn empty() -> Ret<TreeRef> {
        Ok(Self::from_doc(Document::new(strings()?)))
    }

    pub(crate) fn doc(&self) -> &Document<'static> {
        match &self.state {
            DocState::Ready(d) => d,
            DocState::Streaming(s) => s.document(),
        }
    }

    pub(crate) fn doc_mut(&mut self) -> &mut Document<'static> {
        match &mut self.state {
            DocState::Ready(d) => d,
            DocState::Streaming(s) => s.document_mut(),
        }
    }

    /// The children Python sees: all but the DOCTYPE.
    pub(crate) fn children(&self, parent: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let doc = self.doc();
        doc.children(parent)
            .filter(move |&c| doc.kind(c) != NodeKind::Doctype)
    }

    pub(crate) fn child_at(&self, parent: NodeId, index: isize) -> Option<NodeId> {
        let pos = if index < 0 {
            self.children(parent)
                .count()
                .checked_sub(index.unsigned_abs())?
        } else {
            index as usize
        };
        self.children(parent).nth(pos)
    }

    /// The node at the top of the branch `id` is in: the document node, or
    /// the root of a detached branch.
    fn top(&self, id: NodeId) -> NodeId {
        let doc = self.doc();
        let mut top = id;
        while let Some(p) = doc.parent(top) {
            top = p;
        }
        top
    }

    /// Whether the parser is still adding to the branch `id` is in.
    fn is_open(&self, id: NodeId) -> bool {
        match &self.state {
            DocState::Streaming(s) => s
                .current()
                .is_some_and(|open| self.top(open) == self.top(id)),
            DocState::Ready(_) => false,
        }
    }

    /// Frees the branch `id` is in once it is detached and Python holds
    /// nothing in it.
    pub(crate) fn reclaim(&mut self, id: NodeId) {
        let top = self.top(id);
        if top == self.doc().document_node() || self.is_open(top) {
            return;
        }
        let doc = self.doc();
        let held = {
            let handles = self.handles.borrow();
            !handles.is_empty()
                && branch(doc, top).any(|n| handles.contains_key(&(doc.raw(n) as usize)))
        };
        if !held {
            self.doc_mut().remove(top);
        }
    }
}

/// `top` and everything below it, in document order.
pub(crate) fn branch<'d>(
    doc: &'d Document<'static>,
    top: NodeId,
) -> impl Iterator<Item = NodeId> + 'd {
    let mut next = Some(top);
    core::iter::from_fn(move || {
        let n = next?;
        next = doc.first_child(n).or_else(|| {
            let mut n = n;
            loop {
                if n == top {
                    return None;
                }
                if let Some(s) = doc.next_sibling(n) {
                    return Some(s);
                }
                n = doc.parent(n)?;
            }
        });
        Some(n)
    })
}

impl Node {
    pub(crate) fn tree(&self) -> TreeRef {
        Rc::clone(&self.tree.borrow())
    }

    pub(crate) fn id(&self) -> NodeId {
        self.id.get()
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        let id = self.id.get();
        let tree = Rc::clone(self.tree.get_mut());
        let Ok(mut t) = tree.try_borrow_mut() else {
            return;
        };
        if t.doc().contains(id) {
            let key = t.doc().raw(id) as usize;
            t.handles.get_mut().remove(&key);
            t.reclaim(id);
        }
    }
}

/// The [`Node`] for `id`, made on first use.
pub(crate) fn node(tree: &TreeRef, id: NodeId) -> NodeRef {
    let t = tree.borrow();
    let key = t.doc().raw(id) as usize;
    let mut handles = t.handles.borrow_mut();
    if let Some(n) = handles.get(&key).and_then(Weak::upgrade) {
        return n;
    }
    let n = Rc::new(Node {
        tree: RefCell::new(Rc::clone(tree)),
        id: Cell::new(id),
    });
    handles.insert(key, Rc::downgrade(&n));
    n
}

/// The Python object for a node: text as `str`.
pub(crate) fn node_val(tree: &TreeRef, id: NodeId) -> NodetreeVal {
    let kind = tree.borrow().doc().kind(id);
    let def = match kind {
        NodeKind::Element => &crate::Element::TYPE_DEF,
        NodeKind::Comment => &crate::Comment::TYPE_DEF,
        NodeKind::ProcessingInstruction => &crate::ProcessingInstruction::TYPE_DEF,
        NodeKind::Document => {
            let p = Rc::into_raw(Rc::clone(tree)) as *mut c_void;
            return NodetreeVal::obj(p, &crate::Document::TYPE_DEF);
        }
        _ => return NodetreeVal::string(tree.borrow().doc().content(id)),
    };
    NodetreeVal::obj(Rc::into_raw(node(tree, id)) as *mut c_void, def)
}

/// The node behind an `Element`, `Comment` or `ProcessingInstruction`
/// argument.
pub(crate) unsafe fn node_arg(val: &NodetreeVal) -> Option<NodeRef> {
    let n: *const Node = [
        &crate::Element::TYPE_DEF,
        &crate::Comment::TYPE_DEF,
        &crate::ProcessingInstruction::TYPE_DEF,
    ]
    .into_iter()
    .find_map(|def| val.as_obj::<Node>(def))?;
    // The handle keeps its own count; this is one more.
    Rc::increment_strong_count(n);
    Some(Rc::from_raw(n))
}

/// Callback bodies the node types share.
pub(crate) unsafe fn free(handle: *mut Node) {
    drop(Rc::from_raw(handle));
}

pub(crate) unsafe extern "C" fn same_cb(a: *const c_void, b: *const c_void) -> bool {
    core::ptr::eq(a, b)
}

pub(crate) unsafe extern "C" fn hash_cb(handle: *const c_void) -> usize {
    handle as usize >> 4
}

pub(crate) fn to_xml(n: &Node) -> Ret {
    let tree = n.tree();
    let t = tree.borrow();
    Ok(NodetreeVal::string(subtree_xml(t.doc(), n.id())?))
}

pub(crate) fn subtree_xml(doc: &Document<'static>, id: NodeId) -> Ret<String> {
    let cfg = XmlWriterConfig::new().prefixes(PrefixPolicy::FromEvents);
    let mut writer = XmlWriter::new(Vec::new(), cfg);
    doc.write_subtree(id, &mut writer)?;
    String::from_utf8(writer.into_sink()).map_err(|_| value_err("the XML is not UTF-8"))
}

/// A copy of one element as a document of its own.
pub(crate) fn snapshot(n: &Node) -> Ret<Document<'static>> {
    let tree = n.tree();
    let t = tree.borrow();
    let mut copy = Document::new(strings()?);
    let root = copy.import(t.doc(), n.id(), true)?;
    copy.set_root(root)?;
    Ok(copy)
}

/// A copy of a whole document.
pub(crate) fn copy(doc: &Document<'static>) -> Ret<Document<'static>> {
    let mut copy = Document::new(strings()?);
    let top = copy.document_node();
    for child in doc.children(doc.document_node()) {
        if doc.kind(child) != NodeKind::Doctype {
            let child = copy.import(doc, child, true)?;
            copy.append_child(top, child)?;
        }
    }
    Ok(copy)
}

/// The document of a stylesheet or schema argument: a `Document`, or text.
pub(crate) unsafe fn source(val: &NodetreeVal) -> Ret<Document<'static>> {
    match val.as_obj::<RefCell<Tree>>(&crate::Document::TYPE_DEF) {
        Some(tree) => copy(tree.borrow().doc()),
        None => crate::Document::parse(val),
    }
}

/// Runs `f` on a `Document` argument, or on a copy of an `Element`.
pub(crate) unsafe fn with_document<R>(
    val: &NodetreeVal,
    f: impl FnOnce(&Document<'static>) -> Ret<R>,
) -> Ret<R> {
    if let Some(tree) = val.as_obj::<RefCell<Tree>>(&crate::Document::TYPE_DEF) {
        return f(tree.borrow().doc());
    }
    if let Some(elem) = val.as_obj::<Node>(&crate::Element::TYPE_DEF) {
        return f(&snapshot(elem)?);
    }
    Err(type_err("expected a Document or an Element"))
}

/// Brings a detached node into `target`, with every reference to it.
fn bring(target: &TreeRef, n: &NodeRef) -> Ret<NodeId> {
    let (source, id) = (n.tree(), n.id());
    {
        let s = source.borrow();
        if s.doc().parent(id).is_some() {
            return Err(value_err("the node already has a parent: pop() it first"));
        }
        if s.is_open(id) {
            return Err(value_err("the node is still being read"));
        }
    }
    if Rc::ptr_eq(target, &source) {
        return Ok(id);
    }
    let (mut s, mut t) = (source.borrow_mut(), target.borrow_mut());
    let keys: Vec<usize> = {
        let doc = s.doc();
        branch(doc, id).map(|n| doc.raw(n) as usize).collect()
    };
    let id = t.doc_mut().adopt(s.doc_mut(), id)?;
    let ids: Vec<NodeId> = branch(t.doc(), id).collect();
    for (key, id) in keys.into_iter().zip(ids) {
        let Some(weak) = s.handles.get_mut().remove(&key) else {
            continue;
        };
        if let Some(n) = weak.upgrade() {
            n.tree.replace(Rc::clone(target));
            n.id.set(id);
            t.handles.get_mut().insert(key, weak);
        }
    }
    Ok(id)
}

/// A child to insert: a detached node, or a new text node.
unsafe fn child_arg(tree: &TreeRef, parent: NodeId, val: &NodetreeVal) -> Ret<NodeId> {
    if let NodetreeValTag::Str | NodetreeValTag::Bytes = val.tag {
        let mut t = tree.borrow_mut();
        if parent == t.doc().document_node() {
            return Err(type_err("Text nodes can only be added to an Element node."));
        }
        let text = val
            .as_utf8()
            .ok_or_else(|| type_err("text must be UTF-8"))?;
        return Ok(t.doc_mut().new_text(text));
    }
    let n = node_arg(val).ok_or_else(|| type_err("Unsupported XML type"))?;
    bring(tree, &n)
}

fn second_root(t: &Tree, parent: NodeId, child: NodeId, old: Option<NodeId>) -> Ret<()> {
    let doc = t.doc();
    if parent == doc.document_node()
        && doc.kind(child) == NodeKind::Element
        && doc.root().is_some()
        && doc.root() != old
    {
        return Err(value_err("Document already contains a root Element"));
    }
    Ok(())
}

pub(crate) unsafe fn append(tree: &TreeRef, parent: NodeId, val: &NodetreeVal) -> Ret<()> {
    let child = child_arg(tree, parent, val)?;
    let mut t = tree.borrow_mut();
    second_root(&t, parent, child, None)?;
    t.doc_mut().append_child(parent, child)?;
    Ok(())
}

pub(crate) fn get(tree: &TreeRef, parent: NodeId, index: isize) -> Ret {
    let id = tree.borrow().child_at(parent, index);
    let id = id.ok_or_else(|| index_err("child index out of range"))?;
    Ok(node_val(tree, id))
}

/// `parent[index] = val`, or `del parent[index]` without one.
pub(crate) unsafe fn set(
    tree: &TreeRef,
    parent: NodeId,
    index: isize,
    val: Option<&NodetreeVal>,
) -> Ret<()> {
    let old = tree
        .borrow()
        .child_at(parent, index)
        .ok_or_else(|| index_err("child index out of range"))?;
    let Some(val) = val else {
        detach(tree, old);
        return Ok(());
    };
    if let Some(n) = node_arg(val) {
        if n.id() == old && Rc::ptr_eq(&n.tree(), tree) {
            return Ok(());
        }
    }
    let new = child_arg(tree, parent, val)?;
    let mut t = tree.borrow_mut();
    second_root(&t, parent, new, Some(old))?;
    t.doc_mut().replace(old, new)?;
    t.reclaim(old);
    Ok(())
}

/// Takes a node out, and frees it unless Python still holds part of it.
pub(crate) fn detach(tree: &TreeRef, id: NodeId) {
    let mut t = tree.borrow_mut();
    t.doc_mut().unlink(id);
    t.reclaim(id);
}

pub(crate) fn pop(tree: &TreeRef, parent: NodeId, args: &[NodetreeVal], what: &str) -> Ret {
    let index = match args {
        [] => -1,
        [i] if i.tag == NodetreeValTag::Int => i.int_val,
        [_] => return Err(type_err("pop() index must be int")),
        _ => return Err(type_err("pop() takes at most 1 argument")),
    };
    let id = {
        let t = tree.borrow();
        if t.children(parent).next().is_none() {
            return Err(index_err(format!("pop from empty {what}")));
        }
        t.child_at(parent, index)
            .ok_or_else(|| index_err("child index out of range"))?
    };
    // Make the reference first: it is what keeps the branch alive.
    let val = node_val(tree, id);
    detach(tree, id);
    Ok(val)
}

/// Whether `s` is a name without a colon (XML Namespaces 1.0 `NCName`),
/// taking every character outside ASCII as a name character.
pub(crate) fn is_ncname(s: &str) -> bool {
    let start = |c: char| c.is_ascii_alphabetic() || c == '_' || !c.is_ascii();
    s.starts_with(start)
        && s.chars()
            .all(|c| start(c) || c.is_ascii_digit() || c == '-' || c == '.')
}

/// Reads `name` or `{uri}name`.
///
/// A prefix means nothing without the element it is written on, so
/// `svg:title` is refused. `xml:` is the exception: it is bound everywhere.
pub(crate) fn parse_name(s: &str) -> Ret<Name<'_>> {
    let (uri, local) = match s.strip_prefix('{').and_then(|r| r.split_once('}')) {
        Some(parts) => parts,
        None => match s.strip_prefix("xml:") {
            Some(local) => (XML_NS, local),
            None => ("", s),
        },
    };
    if !is_ncname(local) {
        return Err(value_err(if local.contains(':') {
            format!("invalid name '{s}': write a prefixed name as '{{uri}}name'")
        } else {
            format!("invalid name '{s}'")
        }));
    }
    Ok(Name::new(uri, local))
}

/// The name as [`parse_name`] reads it.
pub(crate) fn clark(name: Name<'_>) -> String {
    if name.uri().is_empty() {
        String::from(name.local_name())
    } else {
        format!("{{{}}}{}", name.uri(), name.local_name())
    }
}
