use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use exege::xdm::{DocId, DocSet, Item, Node, Sequence, TreeView};
use exege::xpath::{parse, DynamicContext, Expr, StaticContext};
use exi::dom::{Document, NodeId, NodeKind};

use crate::ffi::{arity, callbacks, type_err, NodetreeTypeDef, NodetreeVal, Ret};
use crate::node::{detach, hash_cb, same_cb, TreeRef};
use crate::value::{self, split, Bindings};

static XPATH_TYPE_DOC: &[u8] = b"\
XPath(source, **bindings)\n\
\n\
An XPath 3.1 expression, compiled once. It is a key for a Document or an\n\
Element, like an int or a str is:\n\
\n\
    >>> from nodetree import Document, Namespace, XPath\n\
    >>> doc = Document('<shop><book id=\"1\">Emma</book><book id=\"2\">Dune</book></shop>')\n\
    >>> doc[XPath('//book')]\n\
    (<book id=\"1\">Emma</book>, <book id=\"2\">Dune</book>)\n\
    >>> doc[XPath('sum(//@id)')]\n\
    (3.0,)\n\
\n\
The result is always a tuple. Its nodes are the live nodes, so a change to\n\
one is a change to the document:\n\
\n\
    >>> for book in doc[XPath('//book[@id > 1]')]:\n\
    ...     book['new'] = 'yes'\n\
    >>> doc.root[1]\n\
    <book id=\"2\" new=\"yes\">Dune</book>\n\
\n\
Test with 'in', and delete every match with 'del':\n\
\n\
    >>> XPath('//book[. = \"Emma\"]') in doc\n\
    True\n\
    >>> del doc[XPath('//@new | //book[1]')]\n\
    >>> doc\n\
    <shop><book id=\"2\">Dune</book></shop>\n\
\n\
Keywords bind the names in the expression. A Namespace binds a prefix, and\n\
xmlns the names without one. Anything else is a variable, so there is no\n\
need to paste values into the source:\n\
\n\
    >>> by_id = XPath('//b:book[@id = $id]/b:title/text()', b=Namespace('urn:books'))\n\
    >>> doc = Document('<shop xmlns=\"urn:books\"><book id=\"7\"><title>Emma</title></book></shop>')\n\
    >>> doc[by_id(id=7)]\n\
    ('Emma',)\n\
    >>> doc[XPath('count(//title)', xmlns=Namespace('urn:books'))]\n\
    (1,)\n\
\n\
Calling an XPath gives a new one with more names bound. On an Element, the\n\
expression starts there:\n\
\n\
    >>> doc.root[0][XPath('string(@id)')]\n\
    ('7',)\n\0";

/// What an `XPath` object points to.
pub struct XPath {
    source: Rc<str>,
    expr: Rc<Expr>,
    prefixes: Rc<[String]>,
    names: Bindings,
}

impl XPath {
    fn from_val(val: &NodetreeVal) -> Option<&XPath> {
        // SAFETY: `TYPE_DEF` keeps an `XPath` behind its handles.
        unsafe { val.as_obj::<XPath>(&TYPE_DEF) }
    }

    /// Evaluates with the node `at` as the context item.
    fn run<R>(
        &self,
        doc: &Document<'static>,
        at: NodeId,
        f: impl FnOnce(&DocSet<'_, 'static>, &Sequence) -> Ret<R>,
    ) -> Ret<R> {
        let mut statics = StaticContext::new();
        for (prefix, uri) in &self.names.namespaces {
            match prefix.as_str() {
                "xmlns" => statics.set_default_element_namespace(uri),
                p => statics.bind_namespace(p, uri),
            }
        }
        for p in self.prefixes.iter() {
            if statics.namespace_uri(p).is_none() {
                return Err(value::unbound(p));
            }
        }
        let mut ctx = DynamicContext::from_doc(doc)
            .with_static(statics)
            .with_context_item(Item::Node(Node::dom(DocId(0), at)));
        for (name, val) in &self.names.vars {
            ctx.bind_var(name.clone(), val.clone());
        }
        let seq = self.expr.evaluate(&ctx)?;
        f(ctx.docs(), &seq)
    }
}

/// `node[xpath]`, or `None` when the key is something else.
pub(crate) fn select(tree: &TreeRef, at: NodeId, key: &NodetreeVal) -> Ret<Option<NodetreeVal>> {
    let Some(x) = XPath::from_val(key) else {
        return Ok(None);
    };
    let t = tree.borrow();
    x.run(t.doc(), at, |docs, seq| value::items(tree, docs, seq))
        .map(|v| Some(NodetreeVal::tuple(v)))
}

/// `xpath in node`: the effective boolean value.
pub(crate) fn test(tree: &TreeRef, at: NodeId, key: &NodetreeVal) -> Ret<Option<bool>> {
    let Some(x) = XPath::from_val(key) else {
        return Ok(None);
    };
    let t = tree.borrow();
    x.run(t.doc(), at, |_, seq| Ok(seq.effective_boolean_value()?))
        .map(Some)
}

/// `del node[xpath]`. Returns whether the key is an `XPath`.
pub(crate) fn delete(
    tree: &TreeRef,
    at: NodeId,
    key: &NodetreeVal,
    val: Option<&NodetreeVal>,
) -> Ret<bool> {
    let Some(x) = XPath::from_val(key) else {
        return Ok(false);
    };
    if val.is_some() {
        return Err(type_err("an XPath selects nodes: change those instead"));
    }
    let mut found: Vec<NodeId> = {
        let t = tree.borrow();
        x.run(t.doc(), at, |_, seq| {
            seq.iter()
                .map(|item| match item {
                    Item::Node(Node::Dom { doc, id })
                        if *doc == DocId(0) && t.doc().kind(*id) != NodeKind::Document =>
                    {
                        Ok(*id)
                    }
                    _ => Err(type_err("only nodes inside the document can be deleted")),
                })
                .collect()
        })?
    };
    {
        // A match inside another goes with it, and stays inside it.
        let t = tree.borrow();
        let all = found.clone();
        let mut set = all;
        set.sort_unstable();
        found.retain(|&id| {
            let mut up = t.doc().parent(id);
            while let Some(p) = up {
                if set.binary_search(&p).is_ok() {
                    return false;
                }
                up = t.doc().parent(p);
            }
            true
        });
        // XPath sees neighboring text nodes as one.
        let view = TreeView::new(t.doc());
        for id in set {
            if t.doc().kind(id) != NodeKind::Text || !found.contains(&id) {
                continue;
            }
            let mut next = t.doc().next_sibling(id);
            while let Some(n) = next.filter(|&n| view.canonical_text(n) == Some(id)) {
                found.push(n);
                next = t.doc().next_sibling(n);
            }
        }
    }
    for id in found {
        let attribute = tree.borrow().doc().kind(id) == NodeKind::Attribute;
        match attribute {
            true => tree.borrow_mut().doc_mut().remove(id),
            false => detach(tree, id),
        }
    }
    Ok(true)
}

fn val(x: XPath) -> NodetreeVal {
    NodetreeVal::obj(Box::into_raw(Box::new(x)).cast(), &TYPE_DEF)
}

unsafe fn new(args: &[NodetreeVal]) -> Ret {
    let (args, kwargs) = split(args);
    arity(args, 1, 1, "XPath() requires 1 string argument")?;
    let source = args[0]
        .as_utf8()
        .ok_or_else(|| type_err("XPath() expects a str"))?;
    let mut names = Bindings::default();
    names.bind(kwargs)?;
    let expr = parse(source)?;
    Ok(val(XPath {
        source: source.into(),
        prefixes: value::prefixes(&format!("{expr:?}")).into(),
        expr: Rc::new(expr),
        names,
    }))
}

unsafe fn call(x: &XPath, args: &[NodetreeVal]) -> Ret {
    let (args, kwargs) = split(args);
    arity(args, 0, 0, "bind names with keywords, as in xpath(id=7)")?;
    let mut names = x.names.clone();
    names.bind(kwargs)?;
    Ok(val(XPath {
        source: Rc::clone(&x.source),
        expr: Rc::clone(&x.expr),
        prefixes: Rc::clone(&x.prefixes),
        names,
    }))
}

fn to_str(x: &XPath) -> Ret {
    Ok(NodetreeVal::string(String::from(&*x.source)))
}

fn repr(x: &XPath) -> Ret {
    Ok(value::repr("XPath", &x.source))
}

unsafe fn free(x: *mut XPath) {
    drop(Box::from_raw(x));
}

callbacks! { XPath;
    new new_cb = new;
    free free_cb = free;
    method call_cb = call;
    get str_cb = to_str;
    get repr_cb = repr;
}

/// Type descriptor for `nodetree.XPath`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    new_fn: Some(new_cb),
    free_fn: Some(free_cb),
    call_fn: Some(call_cb),
    str_fn: Some(str_cb),
    repr_fn: Some(repr_cb),
    var_kwargs: true,
    eq_fn: Some(same_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(b"XPath\0", b"nodetree.XPath\0", XPATH_TYPE_DOC)
};
