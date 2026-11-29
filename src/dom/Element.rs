use alloc::vec::Vec;
use core::ffi::{c_char, c_void};
use core::ptr;

use exi::dom::{NodeId, NodeKind};

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
    NodetreeValTag,
};
use crate::sax::host::str_to_val;

use super::DOMException;
use super::Node::{self, node_free, node_str};
use super::NodeList::make_node_list;
use super::inner::{dom_err_from_exi, make_exi_name, qname_of, raise_dom_err, wrap_node, DomNodeHandle};

static DOC: &[u8] = b"\
Element()\n\
\n\
Represents an element in a DOM Document.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<item id=\"1\"><name>Widget</name></item>')\n\
    >>> el = doc.documentElement\n\
    >>> el.tagName\n\
    'item'\n\
    >>> el.getAttribute('id')\n\
    '1'\n\
    >>> el.getElementsByTagName('name')[0].firstChild.data\n\
    'Widget'\n\0";

static GET_ATTR_DOC: &[u8] = b"\
getAttribute(name)\n\n\
Return the value of attribute 'name' as a string, or '' if absent.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a x=\"1\"/>')\n\
    >>> doc.documentElement.getAttribute('x')\n\
    '1'\n\
    >>> doc.documentElement.getAttribute('missing')\n\
    ''\n\0";

static SET_ATTR_DOC: &[u8] = b"\
setAttribute(name, value)\n\n\
Add a new attribute or update an existing attribute's value.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a/>')\n\
    >>> doc.documentElement.setAttribute('k', 'v')\n\
    >>> doc.toxml()\n\
    '<a k=\"v\"/>'\n\0";

static REMOVE_ATTR_DOC: &[u8] = b"\
removeAttribute(name)\n\n\
Remove the attribute with qualified name 'name'.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a k=\"v\"/>')\n\
    >>> doc.documentElement.removeAttribute('k')\n\
    >>> doc.documentElement.hasAttribute('k')\n\
    False\n\0";

static HAS_ATTR_DOC: &[u8] = b"\
hasAttribute(name)\n\n\
Return True if this element has an attribute named 'name'.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a k=\"v\"/>')\n\
    >>> doc.documentElement.hasAttribute('k')\n\
    True\n\0";

static GET_ATTR_NS_DOC: &[u8] = b"\
getAttributeNS(namespaceURI, localName)\n\n\
Return the value of the attribute with (namespaceURI, localName), or ''.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a xmlns:p=\"urn:x\" p:k=\"v\"/>')\n\
    >>> doc.documentElement.getAttributeNS('urn:x', 'k')\n\
    'v'\n\0";

static SET_ATTR_NS_DOC: &[u8] = b"\
setAttributeNS(namespaceURI, qualifiedName, value)\n\n\
Add or update a namespace-qualified attribute.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a/>')\n\
    >>> doc.documentElement.setAttributeNS('urn:x', 'p:k', 'v')\n\
    >>> doc.documentElement.getAttributeNS('urn:x', 'k')\n\
    'v'\n\0";

static REMOVE_ATTR_NS_DOC: &[u8] = b"\
removeAttributeNS(namespaceURI, localName)\n\n\
Remove the attribute with (namespaceURI, localName).\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a xmlns:p=\"urn:x\" p:k=\"v\"/>')\n\
    >>> doc.documentElement.removeAttributeNS('urn:x', 'k')\n\
    >>> doc.documentElement.hasAttributeNS('urn:x', 'k')\n\
    False\n\0";

static HAS_ATTR_NS_DOC: &[u8] = b"\
hasAttributeNS(namespaceURI, localName)\n\n\
Return True if this element has an attribute with (namespaceURI, localName).\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a xmlns:p=\"urn:x\" p:k=\"v\"/>')\n\
    >>> doc.documentElement.hasAttributeNS('urn:x', 'k')\n\
    True\n\0";

static GET_ATTR_NODE_DOC: &[u8] = b"\
getAttributeNode(name)\n\n\
Return the Attr node for attribute 'name', or None.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a x=\"1\"/>')\n\
    >>> doc.documentElement.getAttributeNode('x').value\n\
    '1'\n\0";

static SET_ATTR_NODE_DOC: &[u8] = b"\
setAttributeNode(newAttr)\n\n\
Attach an Attr node to this element.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a/>')\n\
    >>> attr = doc.createAttribute('x')\n\
    >>> attr.value = '1'\n\
    >>> _ = doc.documentElement.setAttributeNode(attr)\n\
    >>> doc.documentElement.getAttribute('x')\n\
    '1'\n\0";

static REMOVE_ATTR_NODE_DOC: &[u8] = b"\
removeAttributeNode(oldAttr)\n\n\
Detach and return oldAttr from this element.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a x=\"1\"/>')\n\
    >>> attr = doc.documentElement.getAttributeNode('x')\n\
    >>> removed = doc.documentElement.removeAttributeNode(attr)\n\
    >>> removed.value\n\
    '1'\n\0";

static GET_ATTR_NODE_NS_DOC: &[u8] = b"\
getAttributeNodeNS(namespaceURI, localName)\n\n\
Return the Attr node for (namespaceURI, localName), or None.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a xmlns:p=\"urn:x\" p:k=\"v\"/>')\n\
    >>> doc.documentElement.getAttributeNodeNS('urn:x', 'k').value\n\
    'v'\n\0";

static GET_ELEMS_DOC: &[u8] = b"\
getElementsByTagName(name)\n\n\
Return a NodeList of all descendant elements with tag name 'name' (or '*').\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a><b><c/></b><b/></a>')\n\
    >>> len(doc.documentElement.getElementsByTagName('b'))\n\
    2\n\0";

static GET_ELEMS_NS_DOC: &[u8] = b"\
getElementsByTagNameNS(namespaceURI, localName)\n\n\
Return a NodeList of all descendant elements matching (namespaceURI, localName).\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a xmlns:p=\"urn:x\"><p:b/><b/></a>')\n\
    >>> len(doc.documentElement.getElementsByTagNameNS('urn:x', 'b'))\n\
    1\n\0";

static SET_ID_DOC: &[u8] = b"\
setIdAttribute(name)\n\n\
Mark attribute 'name' as an ID attribute.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a id=\"x1\"/>')\n\
    >>> doc.documentElement.setIdAttribute('id')\n\0";

static SET_ID_NS_DOC: &[u8] = b"\
setIdAttributeNS(namespaceURI, localName)\n\n\
Mark attribute (namespaceURI, localName) as an ID attribute.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a xmlns:p=\"urn:x\" p:id=\"x1\"/>')\n\
    >>> doc.documentElement.setIdAttributeNS('urn:x', 'id')\n\0";

unsafe extern "C" fn elem_new(_argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    NodetreeResult::err(
        NodetreeErr::TypeError,
        b"use Document.createElement() to create Element nodes\0",
    )
}

unsafe extern "C" fn elem_tag_name_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    NodetreeResult::ok(str_to_val(&qname_of(inner.doc(), h.node)))
}

fn find_attr_qname(doc: &exi::dom::Document<'static>, elem: NodeId, qname: &str) -> Option<NodeId> {
    doc.attributes(elem).find(|&a| qname_of(doc, a) == qname)
}

unsafe extern "C" fn elem_get_attr(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getAttribute() takes 1 argument\0",
        );
    }
    let Some(name) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str name\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    match find_attr_qname(inner.doc(), h.node, name) {
        Some(a) => NodetreeResult::ok(str_to_val(&inner.doc().content(a))),
        None => NodetreeResult::ok(NodetreeVal::static_str("")),
    }
}

unsafe extern "C" fn elem_set_attr(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"setAttribute() takes 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let Some(name) = args[0].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str name\0");
    };
    let Some(val) = args[1].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str value\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let mut inner = h.doc.borrow_mut();
    if let Err(e) = inner.doc_mut().set_attribute(h.node, name, val) {
        return dom_err_from_exi(e);
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn elem_remove_attr(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"removeAttribute() takes 1 argument\0",
        );
    }
    let Some(name) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str name\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let mut inner = h.doc.borrow_mut();
    if let Some(a) = find_attr_qname(inner.doc(), h.node, name) {
        inner.doc_mut().remove(a);
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn elem_has_attr(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"hasAttribute() takes 1 argument\0",
        );
    }
    let Some(name) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str name\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    NodetreeResult::ok(NodetreeVal::bool(
        find_attr_qname(inner.doc(), h.node, name).is_some(),
    ))
}

unsafe extern "C" fn elem_get_attr_ns(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getAttributeNS() takes 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let uri = if args[0].tag == NodetreeValTag::None {
        ""
    } else if let Some(s) = args[0].as_utf8() {
        s
    } else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str or None for uri\0");
    };
    let Some(local) = args[1].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str localName\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    match inner.doc().attribute(h.node, (uri, local)) {
        Some(v) => NodetreeResult::ok(str_to_val(&v)),
        None => NodetreeResult::ok(NodetreeVal::static_str("")),
    }
}

unsafe extern "C" fn elem_set_attr_ns(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 3 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"setAttributeNS() takes 3 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 3);
    let uri = if args[0].tag == NodetreeValTag::None {
        None
    } else if let Some(s) = args[0].as_utf8() {
        Some(s)
    } else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str or None for uri\0");
    };
    let Some(qname) = args[1].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str qualifiedName\0");
    };
    let Some(val) = args[2].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str value\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let name = make_exi_name(uri, qname);
    let mut inner = h.doc.borrow_mut();
    if let Err(e) = inner.doc_mut().set_attribute(h.node, name, val) {
        return dom_err_from_exi(e);
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn elem_remove_attr_ns(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"removeAttributeNS() takes 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let uri = if args[0].tag == NodetreeValTag::None {
        ""
    } else if let Some(s) = args[0].as_utf8() {
        s
    } else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str or None for uri\0");
    };
    let Some(local) = args[1].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str localName\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    h.doc.borrow_mut().doc_mut().remove_attribute(h.node, (uri, local));
    NodetreeResult::ok_none()
}

unsafe extern "C" fn elem_has_attr_ns(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"hasAttributeNS() takes 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let uri = if args[0].tag == NodetreeValTag::None {
        ""
    } else if let Some(s) = args[0].as_utf8() {
        s
    } else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str or None for uri\0");
    };
    let Some(local) = args[1].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str localName\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    NodetreeResult::ok(NodetreeVal::bool(
        inner.doc().attribute_node(h.node, (uri, local)).is_some(),
    ))
}

unsafe extern "C" fn elem_get_attr_node(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getAttributeNode() takes 1 argument\0",
        );
    }
    let Some(name) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str name\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    match find_attr_qname(inner.doc(), h.node, name) {
        Some(a) => NodetreeResult::ok(wrap_node(h.doc.clone(), a)),
        None => NodetreeResult::ok_none(),
    }
}

unsafe extern "C" fn elem_set_attr_node(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"setAttributeNode() takes 1 argument\0",
        );
    }
    let arg = &*argv;
    if arg.tag != NodetreeValTag::Obj || arg.ptr.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected Attr node\0");
    }
    let h = &*handle.cast::<DomNodeHandle>();
    let attr_h = &*arg.ptr.cast::<DomNodeHandle>();
    if !alloc::rc::Rc::ptr_eq(&h.doc, &attr_h.doc) {
        return raise_dom_err(&DOMException::WrongDocumentErr::TYPE_DEF, "wrong document");
    }
    let mut inner = h.doc.borrow_mut();
    if let Err(e) = inner.doc_mut().attach_attribute(h.node, attr_h.node) {
        return dom_err_from_exi(e);
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn elem_remove_attr_node(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"removeAttributeNode() takes 1 argument\0",
        );
    }
    let arg = &*argv;
    if arg.tag != NodetreeValTag::Obj || arg.ptr.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected Attr node\0");
    }
    let h = &*handle.cast::<DomNodeHandle>();
    let attr_h = &*arg.ptr.cast::<DomNodeHandle>();
    let mut inner = h.doc.borrow_mut();
    if inner.doc().parent(attr_h.node) != Some(h.node) {
        return raise_dom_err(&DOMException::NotFoundErr::TYPE_DEF, "attr not on element");
    }
    inner.doc_mut().unlink(attr_h.node);
    NodetreeResult::ok(*argv)
}

unsafe extern "C" fn elem_get_attr_node_ns(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getAttributeNodeNS() takes 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let uri = if args[0].tag == NodetreeValTag::None {
        ""
    } else if let Some(s) = args[0].as_utf8() {
        s
    } else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str or None for uri\0");
    };
    let Some(local) = args[1].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str localName\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    match inner.doc().attribute_node(h.node, (uri, local)) {
        Some(a) => NodetreeResult::ok(wrap_node(h.doc.clone(), a)),
        None => NodetreeResult::ok_none(),
    }
}

pub(crate) fn collect_by_tag(
    doc: &exi::dom::Document<'static>,
    root: NodeId,
    name: &str,
    out: &mut Vec<NodeId>,
) {
    for k in doc.children(root) {
        if doc.kind(k) == NodeKind::Element {
            if name == "*" || qname_of(doc, k) == name {
                out.push(k);
            }
            collect_by_tag(doc, k, name, out);
        }
    }
}

pub(crate) fn collect_by_tag_ns(
    doc: &exi::dom::Document<'static>,
    root: NodeId,
    uri: &str,
    local: &str,
    out: &mut Vec<NodeId>,
) {
    for k in doc.children(root) {
        if doc.kind(k) == NodeKind::Element {
            if let Some(n) = doc.name(k) {
                let uri_ok = uri == "*" || n.uri() == uri;
                let local_ok = local == "*" || n.local_name() == local;
                if uri_ok && local_ok {
                    out.push(k);
                }
            }
            collect_by_tag_ns(doc, k, uri, local, out);
        }
    }
}

pub(crate) unsafe extern "C" fn elem_get_by_tag(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getElementsByTagName() takes 1 argument\0",
        );
    }
    let Some(name) = (&*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str name\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let mut out = Vec::new();
    {
        let inner = h.doc.borrow();
        collect_by_tag(inner.doc(), h.node, name, &mut out);
    }
    NodetreeResult::ok(make_node_list(h.doc.clone(), out))
}

pub(crate) unsafe extern "C" fn elem_get_by_tag_ns(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"getElementsByTagNameNS() takes 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let uri = if args[0].tag == NodetreeValTag::None {
        ""
    } else if let Some(s) = args[0].as_utf8() {
        s
    } else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str or None for uri\0");
    };
    let Some(local) = args[1].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"expected str localName\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let mut out = Vec::new();
    {
        let inner = h.doc.borrow();
        collect_by_tag_ns(inner.doc(), h.node, uri, local, &mut out);
    }
    NodetreeResult::ok(make_node_list(h.doc.clone(), out))
}

unsafe extern "C" fn elem_set_id(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"setIdAttribute() takes 1 argument\0",
        );
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn elem_set_id_ns(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"setIdAttributeNS() takes 2 arguments\0",
        );
    }
    NodetreeResult::ok_none()
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"getAttribute\0", GET_ATTR_DOC, elem_get_attr),
    NodetreeMethodDef::new(b"setAttribute\0", SET_ATTR_DOC, elem_set_attr),
    NodetreeMethodDef::new(b"removeAttribute\0", REMOVE_ATTR_DOC, elem_remove_attr),
    NodetreeMethodDef::new(b"hasAttribute\0", HAS_ATTR_DOC, elem_has_attr),
    NodetreeMethodDef::new(b"getAttributeNS\0", GET_ATTR_NS_DOC, elem_get_attr_ns),
    NodetreeMethodDef::new(b"setAttributeNS\0", SET_ATTR_NS_DOC, elem_set_attr_ns),
    NodetreeMethodDef::new(
        b"removeAttributeNS\0",
        REMOVE_ATTR_NS_DOC,
        elem_remove_attr_ns,
    ),
    NodetreeMethodDef::new(b"hasAttributeNS\0", HAS_ATTR_NS_DOC, elem_has_attr_ns),
    NodetreeMethodDef::new(b"getAttributeNode\0", GET_ATTR_NODE_DOC, elem_get_attr_node),
    NodetreeMethodDef::new(b"setAttributeNode\0", SET_ATTR_NODE_DOC, elem_set_attr_node),
    NodetreeMethodDef::new(
        b"removeAttributeNode\0",
        REMOVE_ATTR_NODE_DOC,
        elem_remove_attr_node,
    ),
    NodetreeMethodDef::new(
        b"getAttributeNodeNS\0",
        GET_ATTR_NODE_NS_DOC,
        elem_get_attr_node_ns,
    ),
    NodetreeMethodDef::new(
        b"setAttributeNodeNS\0",
        SET_ATTR_NODE_DOC,
        elem_set_attr_node,
    ),
    NodetreeMethodDef::new(b"getElementsByTagName\0", GET_ELEMS_DOC, elem_get_by_tag),
    NodetreeMethodDef::new(
        b"getElementsByTagNameNS\0",
        GET_ELEMS_NS_DOC,
        elem_get_by_tag_ns,
    ),
    NodetreeMethodDef::new(b"setIdAttribute\0", SET_ID_DOC, elem_set_id),
    NodetreeMethodDef::new(b"setIdAttributeNS\0", SET_ID_NS_DOC, elem_set_id_ns),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef {
        name: b"tagName\0".as_ptr().cast::<c_char>(),
        doc: b"Qualified tag name of the element.\0".as_ptr().cast::<c_char>(),
        get: Some(elem_tag_name_get),
        set: None,
    },
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.dom.Element`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"Element\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom.Element\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(elem_new),
    free_fn: Some(node_free),
    str_fn: Some(node_str),
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &Node::TYPE_DEF,
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
