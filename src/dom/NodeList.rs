use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::ffi::{c_char, c_void};
use core::ptr;

use exi::dom::NodeId;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
    NodetreeValTag,
};

use super::inner::{wrap_node, DomDocInner};

static DOC: &[u8] = b"\
NodeList()\n\
\n\
Ordered collection of DOM Node objects.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a><b/><c/></a>')\n\
    >>> nl = doc.documentElement.childNodes\n\
    >>> len(nl)\n\
    2\n\
    >>> nl.length\n\
    2\n\
    >>> nl[0].tagName\n\
    'b'\n\0";

static ITEM_DOC: &[u8] = b"\
item(index)\n\n\
Return the node at 'index', or None if out of range.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a><b/></a>')\n\
    >>> doc.documentElement.childNodes.item(0).tagName\n\
    'b'\n\
    >>> doc.documentElement.childNodes.item(99) is None\n\
    True\n\0";

static LENGTH_DOC: &[u8] = b"\
Number of nodes in the list.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a><b/><c/></a>')\n\
    >>> doc.documentElement.childNodes.length\n\
    2\n\0";

pub struct NodeListState {
    pub doc: Rc<RefCell<DomDocInner>>,
    pub nodes: Vec<NodeId>,
}

pub fn make_node_list(doc: Rc<RefCell<DomDocInner>>, nodes: Vec<NodeId>) -> NodetreeVal {
    let ptr = Box::into_raw(Box::new(NodeListState { doc, nodes }));
    NodetreeVal::obj(ptr.cast::<c_void>(), &TYPE_DEF)
}

unsafe extern "C" fn nl_new(argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    if argc != 0 {
        return NodetreeResult::err(NodetreeErr::TypeError, b"NodeList() takes 0 arguments\0");
    }
    let Some(doc) = DomDocInner::new_empty() else {
        return NodetreeResult::err(NodetreeErr::MemoryError, b"failed to allocate NodeList\0");
    };
    NodetreeResult::ok(make_node_list(doc, Vec::new()))
}

unsafe extern "C" fn nl_free(handle: *mut c_void) {
    if !handle.is_null() {
        drop(Box::from_raw(handle.cast::<NodeListState>()));
    }
}

unsafe extern "C" fn nl_len(handle: *const c_void) -> isize {
    let st = &*handle.cast::<NodeListState>();
    st.nodes.len() as isize
}

unsafe extern "C" fn nl_getitem(
    handle: *const c_void,
    key: *const NodetreeVal,
) -> NodetreeResult {
    let k = &*key;
    if k.tag != NodetreeValTag::Int {
        return NodetreeResult::err(NodetreeErr::TypeError, b"NodeList indices must be integers\0");
    }
    let st = &*handle.cast::<NodeListState>();
    let len = st.nodes.len() as isize;
    let mut idx = k.int_val;
    if idx < 0 {
        idx += len;
    }
    if idx < 0 || idx >= len {
        return NodetreeResult::err(NodetreeErr::IndexError, b"NodeList index out of range\0");
    }
    NodetreeResult::ok(wrap_node(st.doc.clone(), st.nodes[idx as usize]))
}

unsafe extern "C" fn nl_item(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"item() takes 1 argument\0");
    }
    let k = &*argv;
    if k.tag != NodetreeValTag::Int {
        return NodetreeResult::err(NodetreeErr::TypeError, b"item() index must be an int\0");
    }
    let st = &*handle.cast::<NodeListState>();
    if k.int_val < 0 || (k.int_val as usize) >= st.nodes.len() {
        return NodetreeResult::ok_none();
    }
    NodetreeResult::ok(wrap_node(st.doc.clone(), st.nodes[k.int_val as usize]))
}

unsafe extern "C" fn nl_length_get(handle: *const c_void) -> NodetreeResult {
    let st = &*handle.cast::<NodeListState>();
    NodetreeResult::ok(NodetreeVal::int(st.nodes.len() as isize))
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"item\0", ITEM_DOC, nl_item),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef {
        name: b"length\0".as_ptr().cast::<c_char>(),
        doc: LENGTH_DOC.as_ptr().cast::<c_char>(),
        get: Some(nl_length_get),
        set: None,
    },
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.dom.NodeList`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"NodeList\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom.NodeList\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(nl_new),
    free_fn: Some(nl_free),
    str_fn: None,
    len_fn: Some(nl_len),
    contains_fn: None,
    getitem_fn: Some(nl_getitem),
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
