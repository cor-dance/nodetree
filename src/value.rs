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

use alloc::string::String;
use alloc::vec::Vec;

use exege::xdm::{Atomic, DecimalValue, DocId, DocSet, Integer, Item, Node, Sequence, TreeView};
use exi::dom::{Document, NodeKind};
use exi::OwnedName;

use crate::ffi::{raw_slice, type_err, value_err, NodetreeVal, NodetreeValTag, Ret};
use crate::node::{clark, copy, node_val, strings, Tree, TreeRef};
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

/// The items of a query's result. `tree` holds the document the query ran on.
pub(crate) fn items(
    tree: &TreeRef,
    docs: &DocSet<'_, 'static>,
    seq: &Sequence,
) -> Ret<Vec<NodetreeVal>> {
    let mut out = Pending(Vec::new());
    for i in seq.iter() {
        out.0.push(item(tree, docs, i)?);
    }
    Ok(out.finish())
}

/// A sequence inside a map or an array.
fn nested(tree: &TreeRef, docs: &DocSet<'_, 'static>, seq: &Sequence) -> Ret {
    let mut vals = items(tree, docs, seq)?;
    Ok(match vals.len() {
        0 => NodetreeVal::none(),
        1 => vals.remove(0),
        _ => NodetreeVal::tuple(vals),
    })
}

fn item(tree: &TreeRef, docs: &DocSet<'_, 'static>, item: &Item) -> Ret {
    match item {
        Item::Node(n) => node(tree, docs, n),
        Item::Atomic(a) => Ok(atomic(a)),
        Item::Array(a) => {
            let mut out = Pending(Vec::new());
            for m in a.members() {
                out.0.push(nested(tree, docs, m)?);
            }
            Ok(NodetreeVal::list(out.finish()))
        }
        Item::Map(m) => {
            let mut out = Pending(Vec::new());
            for (_, v) in m.entries() {
                out.0.push(nested(tree, docs, v)?);
            }
            let keys = m.entries().iter().map(|(k, _)| atomic(k));
            Ok(NodetreeVal::dict(keys.zip(out.finish()).collect()))
        }
        Item::Function(_) => Err(type_err("a function has no Python value")),
    }
}

fn node(tree: &TreeRef, docs: &DocSet<'_, 'static>, node: &Node) -> Ret {
    let (doc_id, id) = match node {
        Node::Dom { doc, id } => (*doc, *id),
        Node::Namespace(n) => return Ok(Namespace::val(n.uri())),
    };
    let doc: &Document<'static> = docs
        .get_doc(doc_id)
        .ok_or_else(|| value_err("the query's result has no document"))?;
    match doc.kind(id) {
        NodeKind::Element | NodeKind::Comment | NodeKind::ProcessingInstruction => {
            if doc_id == HERE {
                return Ok(node_val(tree, id));
            }
            // A document the query made, as `parse-xml()` does.
            let mut own = Document::new(strings()?);
            let id = own.import(doc, id, true)?;
            Ok(node_val(&Tree::from_doc(own), id))
        }
        NodeKind::Document if doc_id == HERE => Ok(node_val(tree, id)),
        NodeKind::Document => Ok(crate::Document::wrap(copy(doc)?)),
        // One XPath text node can be several in the tree.
        _ => Ok(NodetreeVal::string(
            TreeView::with_doc_id(doc, doc_id).string_value(id),
        )),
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

/// Names given to a query: `Namespace` keywords are prefixes, any other is a
/// variable. `xmlns` is the default namespace of element names.
#[derive(Clone, Default)]
pub(crate) struct Bindings {
    pub namespaces: Vec<(String, String)>,
    pub vars: Vec<(OwnedName, Sequence)>,
}

impl Bindings {
    /// Adds the keywords in `kwargs`, replacing any with the same name.
    pub unsafe fn bind(&mut self, kwargs: Option<&NodetreeVal>) -> Ret<()> {
        let Some(pairs) = kwargs.and_then(|k| k.as_pairs()) else {
            return Ok(());
        };
        for (name, val) in pairs {
            self.namespaces.retain(|(p, _)| p != name);
            self.vars.retain(|(n, _)| n.as_name().local_name() != name);
            match val.as_obj::<Namespace>(&crate::Namespace::TYPE_DEF) {
                Some(ns) => self.namespaces.push((name.into(), ns.uri().into())),
                None => self.vars.push((OwnedName::new("", name), sequence(val)?)),
            }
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

/// The namespace prefixes a compiled query uses, from its `Debug` form.
///
/// `exege` 0.2 matches nothing when a prefix in a path is not bound, where
/// XPath 3.1 §2.2.1 asks for the error XPST0081. nodetree raises it. Quotes in the
/// query's own strings are escaped there, so they cannot look like these.
pub(crate) fn prefixes(debug: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for mark in ["prefix: Some(\"", "PrefixWildcard(\""] {
        for rest in debug.split(mark).skip(1) {
            let prefix = rest.split('"').next().unwrap_or("");
            if !found.iter().any(|f| f == prefix) {
                found.push(prefix.into());
            }
        }
    }
    found
}

/// The error for a prefix that is not bound.
pub(crate) fn unbound(prefix: &str) -> crate::ffi::Fail {
    value_err(alloc::format!(
        "XPST0081: unbound prefix '{prefix}': pass {prefix}=Namespace(...)"
    ))
}
