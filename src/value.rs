//! Query values in Python, and Python values in queries.
//!
//! | XDM | Python |
//! |---|---|
//! | sequence | `tuple` |
//! | element, comment, processing instruction | the live node |
//! | document node | the `Document` |
//! | text, attribute | `str` |
//! | namespace node | `Namespace` |
//! | integer, decimal, double and float, boolean | `int`, `Decimal`, `float`, `bool` |
//! | binary | `bytes` |
//! | map | `dict` |
//! | array | `list` |
//! | any other atomic value | `str` |
//!
//! Inside a map or an array a sequence of one item is that item, as XDM has
//! it, and an empty one is `None`.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use exege::xdm::{Atomic, DecimalValue, DocId, DocSet, Integer, Item, Node, Sequence, TreeView};
use exege::xpath::{DynamicContext, StaticContext};
use exi::dom::{Document, NodeId, NodeKind};
use exi::OwnedName;

use crate::ffi::{raw_slice, type_err, value_err, NodetreeVal, NodetreeValTag, Ret};
use crate::node::{branch, clark, node_val, strings, Tree, TreeRef};
use crate::Namespace::Namespace;

/// The query's own document.
const HERE: DocId = DocId(0);

/// Values not yet handed to Python, freed if an error comes first.
struct Pending(Vec<NodetreeVal>);

impl Pending {
    fn finish(mut self) -> Vec<NodetreeVal> {
        core::mem::take(&mut self.0)
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        for v in self.0.drain(..) {
            v.release();
        }
    }
}

/// Input documents are indexed by their ids in the query's document set.
pub(crate) fn items(
    inputs: &[TreeRef],
    docs: &DocSet<'_, 'static>,
    seq: &Sequence,
) -> Ret<Vec<NodetreeVal>> {
    let mut values = Values {
        inputs,
        docs,
        selected: BTreeSet::new(),
        copies: BTreeMap::new(),
    };
    values.collect_nodes(seq);
    values.items(seq)
}

/// One conversion for the entire result, including nested maps and arrays.
struct Values<'a, 'd> {
    inputs: &'a [TreeRef],
    docs: &'a DocSet<'d, 'static>,
    selected: BTreeSet<(DocId, NodeId)>,
    copies: BTreeMap<(DocId, NodeId), (TreeRef, NodeId)>,
}

impl Values<'_, '_> {
    /// Find constructed ancestors even when a child precedes them in the result.
    fn collect_nodes(&mut self, seq: &Sequence) {
        for item in seq.iter() {
            match item {
                Item::Node(Node::Dom { doc, id }) if doc.0 as usize >= self.inputs.len() => {
                    self.selected.insert((*doc, *id));
                }
                Item::Map(map) => {
                    for (_, value) in map.entries() {
                        self.collect_nodes(value);
                    }
                }
                Item::Array(array) => {
                    for member in array.members() {
                        self.collect_nodes(member);
                    }
                }
                Item::JNode(j) => self.collect_nodes(j.value()),
                _ => {}
            }
        }
    }

    fn items(&mut self, seq: &Sequence) -> Ret<Vec<NodetreeVal>> {
        let mut out = Pending(Vec::new());
        for i in seq.iter() {
            out.0.push(self.item(i)?);
        }
        Ok(out.finish())
    }

    /// A sequence inside a map or an array.
    fn nested(&mut self, seq: &Sequence) -> Ret {
        let mut vals = self.items(seq)?;
        Ok(match vals.len() {
            0 => NodetreeVal::none(),
            1 => vals.remove(0),
            _ => NodetreeVal::tuple(vals),
        })
    }

    fn item(&mut self, item: &Item) -> Ret {
        match item {
            Item::Node(n) => self.node(n),
            Item::Atomic(a) => Ok(atomic(a)),
            Item::Array(a) => {
                let mut out = Pending(Vec::new());
                for m in a.members() {
                    out.0.push(self.nested(m)?);
                }
                Ok(NodetreeVal::list(out.finish()))
            }
            Item::Map(m) => {
                let mut out = Pending(Vec::new());
                for (_, v) in m.entries() {
                    out.0.push(self.nested(v)?);
                }
                let keys = m.entries().iter().map(|(k, _)| atomic(k));
                Ok(NodetreeVal::dict(keys.zip(out.finish()).collect()))
            }
            Item::JNode(j) => self.nested(j.value()),
            Item::Function(_) => Err(type_err("a function has no Python value")),
        }
    }

    fn node(&mut self, node: &Node) -> Ret {
        let (doc_id, id) = match node {
            Node::Dom { doc, id } => (*doc, *id),
            Node::Namespace(n) => return Ok(Namespace::val(n.uri())),
        };
        let view = self
            .docs
            .get(doc_id)
            .ok_or_else(|| value_err("the query's result has no document"))?;
        match view.document().kind(id) {
            NodeKind::Document
            | NodeKind::Element
            | NodeKind::Comment
            | NodeKind::ProcessingInstruction => {
                if let Some(tree) = self.inputs.get(doc_id.0 as usize) {
                    return Ok(node_val(tree, id));
                }
                if !self.copies.contains_key(&(doc_id, id)) {
                    self.import(&view, id)?;
                }
                let (tree, new) = self
                    .copies
                    .get(&(doc_id, id))
                    .ok_or_else(|| value_err("missing node in query result"))?;
                Ok(node_val(tree, *new))
            }
            _ => Ok(NodetreeVal::string(view.string_value(id))),
        }
    }

    /// A query may return the same constructed node twice, or both a branch
    /// and its child. Import each tree once, keeping the corresponding ids.
    fn import(&mut self, view: &TreeView<'_, 'static>, mut top: NodeId) -> Ret<()> {
        let doc = view.document();
        let mut up = view.parent(top);
        while let Some(parent) = up {
            if self.selected.contains(&(view.doc_id(), parent)) {
                top = parent;
            }
            up = view.parent(parent);
        }
        let mut own = Document::new(strings()?);
        let mut ids = Vec::new();
        let document = top == view.document_node();
        let roots = if document {
            // XDM documents can have a hidden container in the DOM.
            ids.push((top, own.document_node()));
            view.children(top)
        } else {
            alloc::vec![top]
        };
        for old in roots {
            if document
                && (doc.kind(old) == NodeKind::Text
                    || (doc.kind(old) == NodeKind::Element && own.root().is_some()))
            {
                return Err(value_err(
                    "a query document with top-level text or multiple elements needs serialization",
                ));
            }
            let new = own.import(doc, old, true)?;
            if document {
                own.append_child(own.document_node(), new)?;
            }
            ids.extend(
                branch(doc, old)
                    .zip(branch(&own, new))
                    .filter(|(id, _)| self.selected.contains(&(view.doc_id(), *id))),
            );
        }
        let tree = Tree::from_doc(own);
        for (old, new) in ids {
            self.copies
                .insert((view.doc_id(), old), (tree.clone(), new));
        }
        Ok(())
    }
}

fn atomic(a: &Atomic) -> NodetreeVal {
    match a {
        Atomic::Boolean(b) => NodetreeVal::bool(*b),
        Atomic::Integer(Integer::Small(i)) => match isize::try_from(*i) {
            Ok(i) => NodetreeVal::int(i),
            Err(_) => NodetreeVal::digits(a.to_xpath_string()),
        },
        Atomic::Integer(Integer::Big(s)) => NodetreeVal::digits(String::from(&**s)),
        Atomic::Decimal(d) => NodetreeVal::decimal(d.to_xpath_string()),
        Atomic::Float(f) => NodetreeVal::float(f64::from(*f)),
        Atomic::Double(f) => NodetreeVal::float(*f),
        Atomic::Base64Binary(b) | Atomic::HexBinary(b) => NodetreeVal::bytes(b.to_vec()),
        Atomic::QName(q) => NodetreeVal::string(clark(q.as_name())),
        _ => NodetreeVal::string(a.to_xpath_string()),
    }
}

/// The value of a query variable or a stylesheet parameter.
pub(crate) unsafe fn sequence(val: &NodetreeVal) -> Ret<Sequence> {
    let text = || {
        let bytes: &[u8] = raw_slice(val.ptr.cast::<u8>(), val.len);
        core::str::from_utf8(bytes).map_err(|_| value_err("a query value must be UTF-8"))
    };
    let a = match val.tag {
        NodetreeValTag::None => return Ok(Sequence::empty()),
        NodetreeValTag::Tuple | NodetreeValTag::List => {
            let mut all = Sequence::empty();
            for v in val.as_items().unwrap_or(&[]) {
                all = all.concat(sequence(v)?);
            }
            return Ok(all);
        }
        NodetreeValTag::Str => Atomic::string(text()?),
        NodetreeValTag::Bool => Atomic::Boolean(val.int_val != 0),
        NodetreeValTag::Int => Atomic::Integer(Integer::Small(val.int_val as i64)),
        NodetreeValTag::BigInt => Atomic::Integer(Integer::parse(text()?)?),
        NodetreeValTag::Float => Atomic::Double(val.float_val),
        NodetreeValTag::Decimal => Atomic::Decimal(DecimalValue::parse(text()?)?),
        NodetreeValTag::Bytes => Atomic::Base64Binary(val.as_bytes().unwrap_or(&[]).into()),
        _ => {
            return Err(type_err(
                "a query variable is a str, number, bool, bytes, None, or a tuple of them",
            ))
        }
    };
    Ok(Sequence::one(a.into()))
}

/// Bindings for queries. A Namespace binds a prefix, a resource dictionary
/// supplies modules or collections, and other keywords bind variables.
#[derive(Clone, Default)]
pub(crate) struct Bindings {
    collections: Vec<(String, Vec<TreeRef>)>,
    pub modules: Option<Rc<Vec<(String, String)>>>,
    pub namespaces: Vec<(String, String)>,
    pub vars: Vec<(OwnedName, Sequence)>,
}

impl Bindings {
    pub fn statics(&self) -> StaticContext {
        let mut sc = StaticContext::new();
        for (prefix, uri) in &self.namespaces {
            match prefix.as_str() {
                "xmlns" => sc.set_default_element_namespace(uri),
                p => sc.bind_namespace(p, uri),
            }
        }
        for (name, _) in &self.vars {
            sc.declare_variable(name.clone());
        }
        sc
    }

    /// Lend each document to the evaluator once, even if several collections
    /// contain it. Only the indexed tree can be changed by an XPath deletion.
    pub fn with_context<R>(
        &self,
        tree: &TreeRef,
        at: NodeId,
        run: impl FnOnce(&DynamicContext<'_, 'static>, &[TreeRef]) -> Ret<R>,
    ) -> Ret<R> {
        if self.collections.is_empty() {
            let t = tree.borrow();
            let ctx = self.context(DocSet::from_doc(t.doc()), at);
            return run(&ctx, core::slice::from_ref(tree));
        }
        let mut inputs = alloc::vec![tree.clone()];
        let mut ids = BTreeMap::new();
        ids.insert(Rc::as_ptr(tree), HERE);
        for (_, documents) in &self.collections {
            for doc in documents {
                ids.entry(Rc::as_ptr(doc)).or_insert_with(|| {
                    let id = DocId(inputs.len() as u32);
                    inputs.push(doc.clone());
                    id
                });
            }
        }
        let guards: Vec<_> = inputs.iter().map(|t| t.borrow()).collect();
        let mut docs = DocSet::new();
        for t in &guards {
            docs.add(t.doc());
        }
        let mut ctx = self.context(docs, at);
        for (uri, documents) in &self.collections {
            let seq = Sequence::from_items(documents.iter().map(|doc| {
                let id = ids[&Rc::as_ptr(doc)];
                Item::Node(Node::dom(id, guards[id.0 as usize].doc().document_node()))
            }));
            ctx = ctx.with_collection((!uri.is_empty()).then_some(uri.as_str()), seq);
        }
        run(&ctx, &inputs)
    }

    fn context<'d>(&self, docs: DocSet<'d, 'static>, at: NodeId) -> DynamicContext<'d, 'static> {
        let focus = Item::Node(Node::dom(HERE, at));
        let mut ctx = DynamicContext::new(docs)
            .with_static(self.statics())
            .with_current_item(focus.clone())
            .with_context_item(focus);
        if let Some(modules) = &self.modules {
            ctx = ctx.with_module_resolver(modules.clone());
        }
        for (name, val) in &self.vars {
            ctx.bind_var(name.clone(), val.clone());
        }
        ctx
    }

    /// Changing variable values or collections doesn't require recompilation.
    pub fn same_scope(&self, other: &Self) -> bool {
        self.namespaces == other.namespaces
            && self.modules == other.modules
            && self.vars.len() == other.vars.len()
            && self
                .vars
                .iter()
                .all(|(n, _)| other.vars.iter().any(|(m, _)| n == m))
    }

    /// Adds the keywords in `kwargs`, replacing any with the same name.
    pub unsafe fn bind(&mut self, kwargs: Option<&NodetreeVal>) -> Ret<()> {
        let Some(pairs) = kwargs.and_then(|k| k.as_pairs()) else {
            return Ok(());
        };
        for (name, val) in pairs {
            match (name, val.as_pairs()) {
                ("collections", Some(entries)) => {
                    self.collections.clear();
                    for (uri, values) in entries {
                        let values = values
                            .as_items()
                            .ok_or_else(|| type_err("expected a sequence of Documents"))?;
                        let mut trees = Vec::new();
                        for value in values {
                            let doc = value
                                .as_obj::<RefCell<Tree>>(&crate::Document::TYPE_DEF)
                                .ok_or_else(|| type_err("a collection holds Documents"))?;
                            trees.push(crate::Document::tree(doc));
                        }
                        self.collections.push((uri.into(), trees));
                    }
                }
                ("imports", Some(entries)) => {
                    let mut modules = Vec::new();
                    for (uri, source) in entries {
                        let text = source
                            .as_utf8()
                            .ok_or_else(|| type_err("module source must be a string"))?;
                        modules.push((uri.into(), text.into()));
                    }
                    self.modules = Some(Rc::new(modules));
                }
                _ => self.bind_one(name, val)?,
            }
        }
        Ok(())
    }

    pub unsafe fn bind_one(&mut self, name: &str, val: &NodetreeVal) -> Ret<()> {
        self.namespaces.retain(|(p, _)| p != name);
        self.vars.retain(|(n, _)| n.as_name().local_name() != name);
        match val.as_obj::<Namespace>(&crate::Namespace::TYPE_DEF) {
            Some(ns) => self.namespaces.push((name.into(), ns.uri().into())),
            None => self.vars.push((OwnedName::new("", name), sequence(val)?)),
        }
        Ok(())
    }
}

/// `obj(source, **bindings)` and `obj(**bindings)`: the arguments before the
/// keywords, and the keywords.
pub(crate) fn split(args: &[NodetreeVal]) -> (&[NodetreeVal], Option<&NodetreeVal>) {
    match args.split_last() {
        Some((last, rest)) if last.tag == NodetreeValTag::Dict => (rest, Some(last)),
        _ => (args, None),
    }
}

/// The source text of a query, for `repr()`.
pub(crate) fn repr(name: &str, source: &str) -> NodetreeVal {
    NodetreeVal::string(alloc::format!("{name}({source:?})"))
}
