use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;

use exege::xquery::Query;
use exege::ErrorCode;
use exi::dom::NodeId;

use crate::ffi::{
    arity, callbacks, type_err, NodetreeMethodDef, NodetreeTypeDef, NodetreeVal, Ret,
};
use crate::node::{hash_cb, same_cb, Node, Tree, TreeRef};
use crate::value::{self, split, Bindings};

static XQUERY_TYPE_DOC: &[u8] = b"\
XQuery(source, **bindings)\n\
\n\
An XQuery is a key for a Document or Element, like an XPath. It\n\
can also build new elements:\n\
\n\
    >>> from nodetree import Document, XQuery\n\
    >>> doc = Document('<shop><book price=\"9\">Emma</book><book price=\"5\">Dune</book></shop>')\n\
    >>> cheap = XQuery('''\n\
    ...     for $b in //book\n\
    ...     where number($b/@price) < $limit\n\
    ...     return <li>{string($b)}</li>\n\
    ... ''')\n\
    >>> doc[cheap(limit=6)]\n\
    (<li>Dune</li>,)\n\
\n\
Nodes it selects are the document's own. Nodes it builds are new, and have\n\
no parent yet:\n\
\n\
    >>> menu = Document('<ul/>')\n\
    >>> for li in doc[cheap(limit=10)]:\n\
    ...     menu.root.append(li)\n\
    >>> menu\n\
    <ul><li>Emma</li><li>Dune</li></ul>\n\
\n\
A result can mix both kinds of node with values. On an Element the query\n\
starts there:\n\
\n\
    >>> doc.root[0][XQuery('let $n := <sale/> return (., $n, string(.))')]\n\
    (<book price=\"9\">Emma</book>, <sale/>, 'Emma')\n\
\n\
Keywords bind prefixes and variables, as for XPath. Supply library modules\n\
by namespace URI in imports. No file or network lookup is needed.\n\
\n\
    >>> module = 'module namespace m = \"urn:m\"; declare function m:twice($x) { 2*$x };'\n\
    >>> q = XQuery('import module namespace m = \"urn:m\"; m:twice($n)',\n\
    ...            imports={'urn:m': module}, n=3)\n\
    >>> doc[q], doc[q(n=5)]\n\
    ((6,), (10,))\n\0";

static SERIALIZE_DOC: &[u8] = b"\
XQuery.serialize(node)\n\
\n\
Run the query on a Document or Element and return a str using its output\n\
declarations. Indexing the node still gives the Python values.\n\
\n\
    >>> from nodetree import Document, Namespace, XQuery\n\
    >>> output = Namespace('http://www.w3.org/2010/xslt-xquery-serialization')\n\
    >>> doc = Document('<items><item/><item/></items>')\n\
    >>> q = XQuery('declare option output:method \"json\"; [count(item)]', output=output)\n\
    >>> doc.root[q]\n\
    ([2],)\n\
    >>> q.serialize(doc.root)\n\
    '[2]'\n\0";

/// What an `XQuery` object points to.
pub struct XQuery {
    source: Rc<str>,
    query: exege::Result<Query>,
    names: Bindings,
}

impl XQuery {
    fn compile(source: Rc<str>, names: Bindings) -> Ret<NodetreeVal> {
        let resolver = names
            .modules
            .as_deref()
            .map(|m| m as &dyn exege::xquery::ModuleResolver);
        let query = Query::compile_with(&source, &names.statics(), resolver);
        // A caller may supply an undeclared variable later, as in cheap(limit=6).
        if let Err(e) = &query {
            if e.code() != ErrorCode::Xpst0008 {
                return Err(e.clone().into());
            }
        }
        Ok(Self {
            source,
            query,
            names,
        }
        .val())
    }

    fn val(self) -> NodetreeVal {
        NodetreeVal::obj(Box::into_raw(Box::new(self)).cast(), &TYPE_DEF)
    }

    fn run(&self, tree: &TreeRef, at: NodeId, serialize: bool) -> Ret {
        let query = self.query.as_ref().map_err(Clone::clone)?;
        self.names.with_context(tree, at, |ctx, inputs| {
            let seq = query.evaluate_in(ctx)?;
            if serialize {
                return Ok(NodetreeVal::string(query.serialize(&seq, ctx)?));
            }
            value::items(inputs, ctx.docs(), &seq).map(NodetreeVal::tuple)
        })
    }
}

/// The query's context item is the object being indexed.
pub(crate) fn select(tree: &TreeRef, at: NodeId, key: &NodetreeVal) -> Ret<Option<NodetreeVal>> {
    // SAFETY: TYPE_DEF keeps an XQuery behind its handles.
    unsafe { key.as_obj::<XQuery>(&TYPE_DEF) }
        .map(|x| x.run(tree, at, false))
        .transpose()
}

unsafe fn serialize(x: &XQuery, args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "serialize() takes 1 argument")?;
    let arg = &args[0];
    if let Some(doc) = arg.as_obj::<RefCell<Tree>>(&crate::Document::TYPE_DEF) {
        return x.run(
            &crate::Document::tree(doc),
            doc.borrow().doc().document_node(),
            true,
        );
    }
    if let Some(elem) = arg.as_obj::<Node>(&crate::Element::TYPE_DEF) {
        return x.run(&elem.tree(), elem.id(), true);
    }
    Err(type_err("serialize() expects a Document or Element"))
}

unsafe fn new(args: &[NodetreeVal]) -> Ret {
    let (args, kwargs) = split(args);
    arity(args, 1, 1, "XQuery() requires 1 string argument")?;
    let source = args[0]
        .as_utf8()
        .ok_or_else(|| type_err("XQuery() expects a str"))?;
    let mut names = Bindings::default();
    names.bind(kwargs)?;
    XQuery::compile(source.into(), names)
}

unsafe fn call(x: &XQuery, args: &[NodetreeVal]) -> Ret {
    let (args, kwargs) = split(args);
    arity(args, 0, 0, "bind names with keywords, as in xquery(id=7)")?;
    let mut names = x.names.clone();
    names.bind(kwargs)?;
    if names.same_scope(&x.names) {
        return Ok(XQuery {
            source: Rc::clone(&x.source),
            query: x.query.clone(),
            names,
        }
        .val());
    }
    XQuery::compile(Rc::clone(&x.source), names)
}

fn to_str(x: &XQuery) -> Ret {
    Ok(NodetreeVal::string(String::from(&*x.source)))
}

fn repr(x: &XQuery) -> Ret {
    Ok(value::repr("XQuery", &x.source))
}

unsafe fn free(x: *mut XQuery) {
    drop(Box::from_raw(x));
}

callbacks! { XQuery;
    new new_cb = new;
    free free_cb = free;
    method call_cb = call;
    method serialize_cb = serialize;
    get str_cb = to_str;
    get repr_cb = repr;
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"serialize\0", SERIALIZE_DOC, serialize_cb),
    NodetreeMethodDef::SENTINEL,
];

/// Type descriptor for `nodetree.XQuery`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    new_fn: Some(new_cb),
    free_fn: Some(free_cb),
    call_fn: Some(call_cb),
    methods: METHODS.as_ptr(),
    str_fn: Some(str_cb),
    repr_fn: Some(repr_cb),
    var_kwargs: true,
    eq_fn: Some(same_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(b"XQuery\0", b"nodetree.XQuery\0", XQUERY_TYPE_DOC)
};
