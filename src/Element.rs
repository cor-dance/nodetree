use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use exi::dom::{Document, NodeId};
use exi::Name;

use crate::ffi::{
    arity, callbacks, key_err, type_err, value_err, NodetreeMethodDef, NodetreePropDef,
    NodetreeTypeDef, NodetreeVal, NodetreeValTag, Ret,
};
use crate::node::{
    self, clark, free, hash_cb, is_ncname, node_val, parse_name, same_cb, strings, to_xml, Node,
    Tree, TreeRef,
};
use crate::Namespace::Namespace;

static ELEM_TYPE_DOC: &[u8] = b"\
Element(name)\n\
\n\
Objects of this type represent an XML element containing zero or more\n\
child nodes (indexed by int) and attributes (indexed by str).\n\
\n\
    >>> import nodetree\n\
    >>> e = nodetree.Element('foo')\n\
    >>> e['bar'] = 'foobar'\n\
    >>> e\n\
    <foo bar=\"foobar\"/>\n\
    >>> e.append('hello ')\n\
    >>> e.append(nodetree.Element('baz'))\n\
    >>> e[0]\n\
    'hello '\n\
    >>> e[1]\n\
    <baz/>\n\
\n\
A Namespace is declared like an attribute, under the key XML spells it with:\n\
\n\
    >>> svg = nodetree.Namespace('http://www.w3.org/2000/svg')\n\
    >>> e = nodetree.Element(svg['svg'])\n\
    >>> e['xmlns:s'] = svg\n\
    >>> e\n\
    <s:svg xmlns:s=\"http://www.w3.org/2000/svg\"/>\n\
\n\
An XPath is a key too. It selects live nodes, and deletes them:\n\
\n\
    >>> e = nodetree.Document('<p>a <b>big</b> <b>dog</b></p>').root\n\
    >>> e[nodetree.XPath('b')]\n\
    (<b>big</b>, <b>dog</b>)\n\
    >>> del e[nodetree.XPath('b[1]')]\n\
    >>> e\n\
    <p>a  <b>dog</b></p>\n\0";

static ELEM_NAME_DOC: &[u8] = b"\
Element.name\n\
\n\
Get or set the element's name, '{uri}name' when it is in a namespace.\n\
\n\
    >>> import nodetree\n\
    >>> e = nodetree.Element('foo')\n\
    >>> e.name\n\
    'foo'\n\
    >>> e.name = 'bar'\n\
    >>> e\n\
    <bar/>\n\
    >>> nodetree.Document('<s:a xmlns:s=\"urn:x\"/>').root.name\n\
    '{urn:x}a'\n\0";

static ELEM_APPEND_DOC: &[u8] = b"\
Element.append(node)\n\
\n\
Append a text string, Element, Comment, or ProcessingInstruction child.\n\
The child itself moves: every reference to it stays good. A node has one\n\
parent, so pop() it from the old one first.\n\
\n\
    >>> import nodetree\n\
    >>> e = nodetree.Element('foo')\n\
    >>> e.append(nodetree.Comment(' start '))\n\
    >>> e.append('value')\n\
    >>> e\n\
    <foo><!-- start -->value</foo>\n\
    >>> e.append(123)\n\
    Traceback (most recent call last):\n\
        ...\n\
    TypeError: Unsupported XML type\n\0";

static ELEM_POP_DOC: &[u8] = b"\
Element.pop([index=-1])\n\
\n\
Remove and return a child node by index.\n\
\n\
    >>> import nodetree\n\
    >>> e = nodetree.Element('foo')\n\
    >>> e.append('a')\n\
    >>> e.append(nodetree.Element('b'))\n\
    >>> e.pop(0)\n\
    'a'\n\
    >>> e.pop()\n\
    <b/>\n\
    >>> e.pop()\n\
    Traceback (most recent call last):\n\
        ...\n\
    IndexError: pop from empty Element\n\0";

static ELEM_ITEMS_DOC: &[u8] = b"\
Element.items()\n\
\n\
Return the namespace declarations and attributes as (name, value) pairs.\n\
\n\
    >>> import nodetree\n\
    >>> e = nodetree.Document('<a xmlns:x=\"urn:x\" id=\"7\" x:k=\"v\"/>').root\n\
    >>> e.items()\n\
    (('xmlns:x', Namespace('urn:x')), ('id', '7'), ('{urn:x}k', 'v'))\n\0";

/// What a string key names.
///
/// XML spells a namespace declaration as an attribute, `xmlns` or
/// `xmlns:prefix`. nodetree uses the same key, so a declaration cannot be
/// confused with an attribute that happens to have the prefix's name.
enum Key<'a> {
    /// A declaration, `None` for the default namespace.
    Declaration(Option<&'a str>),
    Attribute(Name<'a>),
}

unsafe fn key(val: &NodetreeVal) -> Ret<Key<'_>> {
    let s = val
        .as_utf8()
        .ok_or_else(|| type_err("attribute name must be UTF-8"))?;
    if s == "xmlns" {
        return Ok(Key::Declaration(None));
    }
    if let Some(prefix) = s.strip_prefix("xmlns:") {
        if !is_ncname(prefix) {
            return Err(value_err(format!("invalid namespace prefix '{prefix}'")));
        }
        return Ok(Key::Declaration(Some(prefix)));
    }
    parse_name(s).map(Key::Attribute)
}

fn missing(what: &str) -> crate::ffi::Fail {
    key_err(String::from(what))
}

/// `elem[name]`: an attribute's `str`, or a declaration's `Namespace`.
pub(crate) unsafe fn attr_get(tree: &TreeRef, elem: NodeId, name: &NodetreeVal) -> Ret {
    let t = tree.borrow();
    let doc = t.doc();
    let found = match key(name)? {
        Key::Declaration(prefix) => doc
            .namespaces(elem)
            .into_iter()
            .find(|(p, _)| *p == prefix)
            .map(|(_, uri)| Namespace::val(uri)),
        Key::Attribute(n) => doc.attribute(elem, n).map(NodetreeVal::string),
    };
    found.ok_or_else(|| missing(name.as_utf8().unwrap_or("")))
}

/// `elem[name] = val`, or `del elem[name]` without one.
pub(crate) unsafe fn attr_set(
    tree: &TreeRef,
    elem: NodeId,
    name: &NodetreeVal,
    val: Option<&NodetreeVal>,
) -> Ret<()> {
    let mut t = tree.borrow_mut();
    let doc = t.doc_mut();
    match (key(name)?, val) {
        (Key::Declaration(prefix), Some(val)) => {
            let ns = val
                .as_obj::<Namespace>(&crate::Namespace::TYPE_DEF)
                .ok_or_else(|| type_err("a namespace declaration must be a Namespace"))?;
            if prefix.is_none() && !ns.uri().is_empty() {
                // An element in no namespace has no prefix, so a default
                // namespace on it would rename it.
                if doc.name(elem).is_some_and(|n| n.uri().is_empty()) {
                    return Err(value_err(
                        "the element is in no namespace, so it cannot declare a default one",
                    ));
                }
            }
            doc.declare_ns(elem, prefix, ns.uri())?;
        }
        (Key::Declaration(prefix), None) => {
            let declared = doc.namespaces(elem).iter().any(|(p, _)| *p == prefix);
            return Err(if declared {
                value_err("a namespace declaration cannot be removed")
            } else {
                missing(name.as_utf8().unwrap_or(""))
            });
        }
        (Key::Attribute(n), Some(val)) => {
            if val
                .as_obj::<Namespace>(&crate::Namespace::TYPE_DEF)
                .is_some()
            {
                return Err(type_err(
                    "declare a Namespace under the key 'xmlns' or 'xmlns:prefix'",
                ));
            }
            let text = val
                .as_utf8()
                .ok_or_else(|| type_err("attribute value must be str or bytes"))?;
            doc.set_attribute(elem, n, text)?;
        }
        (Key::Attribute(n), None) => {
            if !doc.remove_attribute(elem, n) {
                return Err(missing(name.as_utf8().unwrap_or("")));
            }
        }
    }
    Ok(())
}

/// `name in elem`.
pub(crate) unsafe fn attr_has(tree: &TreeRef, elem: NodeId, name: &NodetreeVal) -> bool {
    let t = tree.borrow();
    match key(name) {
        Ok(Key::Declaration(prefix)) => t.doc().namespaces(elem).iter().any(|(p, _)| *p == prefix),
        Ok(Key::Attribute(n)) => t.doc().attribute_node(elem, n).is_some(),
        Err(_) => false,
    }
}

unsafe fn new(args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "Element() requires 1 string argument")?;
    let name = args[0]
        .as_utf8()
        .ok_or_else(|| type_err("Element() expects str or bytes"))?;
    let mut doc = Document::new(strings()?);
    let id = doc.new_element(parse_name(name)?)?;
    Ok(node_val(&Tree::from_doc(doc), id))
}

unsafe extern "C" fn len_cb(handle: *const core::ffi::c_void) -> isize {
    let n = &*handle.cast::<Node>();
    let tree = n.tree();
    let t = tree.borrow();
    t.children(n.id()).count() as isize
}

unsafe fn contains(n: &Node, k: &NodetreeVal) -> Ret {
    #[cfg(feature = "query")]
    if let Some(found) = crate::XPath::test(&n.tree(), n.id(), k)? {
        return Ok(NodetreeVal::bool(found));
    }
    Ok(NodetreeVal::bool(attr_has(&n.tree(), n.id(), k)))
}

unsafe fn getitem(n: &Node, k: &NodetreeVal) -> Ret {
    match k.tag {
        NodetreeValTag::Int => return node::get(&n.tree(), n.id(), k.int_val),
        NodetreeValTag::Str | NodetreeValTag::Bytes => return attr_get(&n.tree(), n.id(), k),
        _ => {}
    }
    #[cfg(feature = "query")]
    if let Some(found) = crate::XPath::select(&n.tree(), n.id(), k)? {
        return Ok(found);
    }
    #[cfg(feature = "query")]
    if let Some(found) = crate::XQuery::select(&n.tree(), n.id(), k)? {
        return Ok(found);
    }
    Err(type_err(
        "Element indices must be int, str, XPath or XQuery",
    ))
}

unsafe fn setitem(n: &Node, k: &NodetreeVal, val: Option<&NodetreeVal>) -> Ret<()> {
    match k.tag {
        NodetreeValTag::Int => return node::set(&n.tree(), n.id(), k.int_val, val),
        NodetreeValTag::Str | NodetreeValTag::Bytes => return attr_set(&n.tree(), n.id(), k, val),
        _ => {}
    }
    #[cfg(feature = "query")]
    if crate::XPath::delete(&n.tree(), n.id(), k, val)? {
        return Ok(());
    }
    Err(type_err("Element indices must be int, str or XPath"))
}

unsafe fn append(n: &Node, args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "append() takes 1 argument")?;
    node::append(&n.tree(), n.id(), &args[0])?;
    Ok(NodetreeVal::none())
}

unsafe fn pop(n: &Node, args: &[NodetreeVal]) -> Ret {
    node::pop(&n.tree(), n.id(), args, "Element")
}

fn items(n: &Node, args: &[NodetreeVal]) -> Ret {
    arity(args, 0, 0, "items() takes no arguments")?;
    let tree = n.tree();
    let t = tree.borrow();
    let doc = t.doc();
    let mut out: Vec<NodetreeVal> = Vec::new();
    for (prefix, uri) in doc.namespaces(n.id()) {
        let key = match prefix {
            Some(p) => format!("xmlns:{p}"),
            None => String::from("xmlns"),
        };
        out.push(NodetreeVal::tuple(alloc::vec![
            NodetreeVal::string(key),
            Namespace::val(uri)
        ]));
    }
    for a in doc.attributes(n.id()) {
        let name = doc.name(a).map(clark).unwrap_or_default();
        out.push(NodetreeVal::tuple(alloc::vec![
            NodetreeVal::string(name),
            NodetreeVal::string(doc.content(a))
        ]));
    }
    Ok(NodetreeVal::tuple(out))
}

fn name(n: &Node) -> Ret {
    let tree = n.tree();
    let t = tree.borrow();
    let name = t.doc().name(n.id()).map(clark).unwrap_or_default();
    Ok(NodetreeVal::string(name))
}

unsafe fn set_name(n: &Node, val: Option<&NodetreeVal>) -> Ret<()> {
    let name = val
        .ok_or_else(|| type_err("cannot delete name property"))?
        .as_utf8()
        .ok_or_else(|| type_err("name property must be a string"))?;
    let name = parse_name(name)?;
    n.tree().borrow_mut().doc_mut().rename(n.id(), name)?;
    Ok(())
}

callbacks! { Node;
    new new_cb = new;
    free free_cb = free;
    get str_cb = to_xml;
    item contains_cb = contains;
    item getitem_cb = getitem;
    setitem setitem_cb = setitem;
    method append_cb = append;
    method items_cb = items;
    method pop_cb = pop;
    get name_cb = name;
    set set_name_cb = set_name;
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"append\0", ELEM_APPEND_DOC, append_cb),
    NodetreeMethodDef::new(b"items\0", ELEM_ITEMS_DOC, items_cb),
    NodetreeMethodDef::new(b"pop\0", ELEM_POP_DOC, pop_cb),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef::new(b"name\0", ELEM_NAME_DOC, name_cb, Some(set_name_cb)),
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.Element`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    new_fn: Some(new_cb),
    free_fn: Some(free_cb),
    str_fn: Some(str_cb),
    len_fn: Some(len_cb),
    contains_fn: Some(contains_cb),
    getitem_fn: Some(getitem_cb),
    setitem_fn: Some(setitem_cb),
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    eq_fn: Some(same_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(b"Element\0", b"nodetree.Element\0", ELEM_TYPE_DOC)
};
