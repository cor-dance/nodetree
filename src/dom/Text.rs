use alloc::string::String;
use core::ffi::{c_char, c_void};
use core::ptr;

use exi::dom::NodeKind;

use crate::ffi::{
    NodetreeErr, NodetreeMethodDef, NodetreePropDef, NodetreeResult, NodetreeTypeDef, NodetreeVal,
    NodetreeValTag,
};
use crate::sax::host::str_to_val;

use super::DOMException;
use super::Node::{self, node_free, node_str};
use super::inner::{dom_err_from_exi, raise_dom_err, wrap_node, DomNodeHandle};

static DOC: &[u8] = b"\
Text()\n\
\n\
Represents textual content in an Element or Attr.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> t = doc.createTextNode('hello')\n\
    >>> t.data\n\
    'hello'\n\
    >>> t.appendData(' world')\n\
    >>> t.data\n\
    'hello world'\n\0";

static SUBSTRING_DOC: &[u8] = b"\
substringData(offset, count)\n\n\
Extract a range of characters from the text node.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> doc.createTextNode('abcdef').substringData(2, 3)\n\
    'cde'\n\0";

static APPEND_DOC: &[u8] = b"\
appendData(arg)\n\n\
Append a string to the end of the character data.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> t = doc.createTextNode('hi')\n\
    >>> t.appendData('!')\n\
    >>> t.data\n\
    'hi!'\n\0";

static INSERT_DOC: &[u8] = b"\
insertData(offset, arg)\n\n\
Insert a string at the specified character offset.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> t = doc.createTextNode('ac')\n\
    >>> t.insertData(1, 'b')\n\
    >>> t.data\n\
    'abc'\n\0";

static DELETE_DOC: &[u8] = b"\
deleteData(offset, count)\n\n\
Remove a range of characters from the text node.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> t = doc.createTextNode('abcd')\n\
    >>> t.deleteData(1, 2)\n\
    >>> t.data\n\
    'ad'\n\0";

static REPLACE_DOC: &[u8] = b"\
replaceData(offset, count, arg)\n\n\
Replace characters starting at offset with arg.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.Document()\n\
    >>> t = doc.createTextNode('abcd')\n\
    >>> t.replaceData(1, 2, 'XYZ')\n\
    >>> t.data\n\
    'aXYZd'\n\0";

static SPLIT_DOC: &[u8] = b"\
splitText(offset)\n\n\
Break this node into two Text nodes at offset and return the new node.\n\
\n\
    >>> import nodetree.dom\n\
    >>> doc = nodetree.dom.parseString('<a>hello</a>')\n\
    >>> t2 = doc.documentElement.firstChild.splitText(2)\n\
    >>> (doc.documentElement.firstChild.data, t2.data)\n\
    ('he', 'llo')\n\0";

unsafe extern "C" fn text_new(_argc: usize, _argv: *const NodetreeVal) -> NodetreeResult {
    NodetreeResult::err(
        NodetreeErr::TypeError,
        b"use Document.createTextNode() to create Text nodes\0",
    )
}

pub(crate) unsafe extern "C" fn chardata_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    NodetreeResult::ok(str_to_val(&inner.doc().content(h.node)))
}

pub(crate) unsafe extern "C" fn chardata_set(
    handle: *mut c_void,
    val: *const NodetreeVal,
) -> NodetreeResult {
    let Some(s) = (*val).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"data must be str\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let mut inner = h.doc.borrow_mut();
    if let Err(e) = inner.doc_mut().set_content(h.node, s) {
        return dom_err_from_exi(e);
    }
    NodetreeResult::ok_none()
}

pub(crate) unsafe extern "C" fn chardata_len(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    let len = inner.doc().content(h.node).chars().count();
    NodetreeResult::ok(NodetreeVal::int(len as isize))
}

unsafe extern "C" fn text_whole_get(handle: *const c_void) -> NodetreeResult {
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    let d = inner.doc();
    let mut first = h.node;
    while let Some(p) = d.prev_sibling(first) {
        if d.kind(p) == NodeKind::Text {
            first = p;
        } else {
            break;
        }
    }
    let mut out = String::new();
    let mut cur = Some(first);
    while let Some(n) = cur {
        if d.kind(n) != NodeKind::Text {
            break;
        }
        out.push_str(&d.content(n));
        cur = d.next_sibling(n);
    }
    NodetreeResult::ok(str_to_val(&out))
}

unsafe extern "C" fn text_substring(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(
            NodetreeErr::TypeError,
            b"substringData() takes 2 arguments\0",
        );
    }
    let args = core::slice::from_raw_parts(argv, 2);
    if args[0].tag != NodetreeValTag::Int || args[1].tag != NodetreeValTag::Int {
        return NodetreeResult::err(NodetreeErr::TypeError, b"offset and count must be ints\0");
    }
    let h = &*handle.cast::<DomNodeHandle>();
    let inner = h.doc.borrow();
    let text = inner.doc().content(h.node);
    let chars: alloc::vec::Vec<char> = text.chars().collect();
    if args[0].int_val < 0 || args[1].int_val < 0 || (args[0].int_val as usize) > chars.len() {
        return raise_dom_err(&DOMException::IndexSizeErr::TYPE_DEF, "index out of range");
    }
    let off = args[0].int_val as usize;
    let end = (off + args[1].int_val as usize).min(chars.len());
    let s: String = chars[off..end].iter().collect();
    NodetreeResult::ok(str_to_val(&s))
}

unsafe extern "C" fn text_append_data(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"appendData() takes 1 argument\0");
    }
    let Some(s) = (*argv).as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"appendData() expected str\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let mut inner = h.doc.borrow_mut();
    if let Err(e) = inner.doc_mut().add_content(h.node, s) {
        return dom_err_from_exi(e);
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn text_replace_data(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 3 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"replaceData() takes 3 arguments\0");
    }
    let args = core::slice::from_raw_parts(argv, 3);
    if args[0].tag != NodetreeValTag::Int || args[1].tag != NodetreeValTag::Int {
        return NodetreeResult::err(NodetreeErr::TypeError, b"offset and count must be ints\0");
    }
    let Some(rep) = args[2].as_utf8() else {
        return NodetreeResult::err(NodetreeErr::TypeError, b"arg must be str\0");
    };
    let h = &*handle.cast::<DomNodeHandle>();
    let mut inner = h.doc.borrow_mut();
    let text = inner.doc().content(h.node);
    let chars: alloc::vec::Vec<char> = text.chars().collect();
    if args[0].int_val < 0 || args[1].int_val < 0 || (args[0].int_val as usize) > chars.len() {
        return raise_dom_err(&DOMException::IndexSizeErr::TYPE_DEF, "index out of range");
    }
    let off = args[0].int_val as usize;
    let end = (off + args[1].int_val as usize).min(chars.len());
    let mut out: String = chars[..off].iter().collect();
    out.push_str(rep);
    for &c in &chars[end..] {
        out.push(c);
    }
    if let Err(e) = inner.doc_mut().set_content(h.node, &out) {
        return dom_err_from_exi(e);
    }
    NodetreeResult::ok_none()
}

unsafe extern "C" fn text_insert_data(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"insertData() takes 2 arguments\0");
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let rep_args = [args[0], NodetreeVal::int(0), args[1]];
    text_replace_data(handle, 3, rep_args.as_ptr())
}

unsafe extern "C" fn text_delete_data(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 2 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"deleteData() takes 2 arguments\0");
    }
    let args = core::slice::from_raw_parts(argv, 2);
    let rep_args = [args[0], args[1], NodetreeVal::static_str("")];
    text_replace_data(handle, 3, rep_args.as_ptr())
}

unsafe extern "C" fn text_split(
    handle: *mut c_void,
    argc: usize,
    argv: *const NodetreeVal,
) -> NodetreeResult {
    if argc != 1 || argv.is_null() {
        return NodetreeResult::err(NodetreeErr::TypeError, b"splitText() takes 1 argument\0");
    }
    let k = &*argv;
    if k.tag != NodetreeValTag::Int {
        return NodetreeResult::err(NodetreeErr::TypeError, b"offset must be int\0");
    }
    let h = &*handle.cast::<DomNodeHandle>();
    let new_node = {
        let mut inner = h.doc.borrow_mut();
        let text = inner.doc().content(h.node);
        let chars: alloc::vec::Vec<char> = text.chars().collect();
        if k.int_val < 0 || (k.int_val as usize) > chars.len() {
            return raise_dom_err(&DOMException::IndexSizeErr::TYPE_DEF, "index out of range");
        }
        let off = k.int_val as usize;
        let left: String = chars[..off].iter().collect();
        let right: String = chars[off..].iter().collect();
        if let Err(e) = inner.doc_mut().set_content(h.node, &left) {
            return dom_err_from_exi(e);
        }
        let new_node = inner.doc_mut().new_text(&right);
        if inner.doc().parent(h.node).is_some() {
            if let Err(e) = inner.doc_mut().insert_after(h.node, new_node) {
                return dom_err_from_exi(e);
            }
        }
        new_node
    };
    NodetreeResult::ok(wrap_node(h.doc.clone(), new_node))
}

static METHODS: &[NodetreeMethodDef] = &[
    NodetreeMethodDef::new(b"substringData\0", SUBSTRING_DOC, text_substring),
    NodetreeMethodDef::new(b"appendData\0", APPEND_DOC, text_append_data),
    NodetreeMethodDef::new(b"insertData\0", INSERT_DOC, text_insert_data),
    NodetreeMethodDef::new(b"deleteData\0", DELETE_DOC, text_delete_data),
    NodetreeMethodDef::new(b"replaceData\0", REPLACE_DOC, text_replace_data),
    NodetreeMethodDef::new(b"splitText\0", SPLIT_DOC, text_split),
    NodetreeMethodDef::SENTINEL,
];

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef {
        name: b"data\0".as_ptr().cast::<c_char>(),
        doc: b"Character data of the Text node.\0".as_ptr().cast::<c_char>(),
        get: Some(chardata_get),
        set: Some(chardata_set),
    },
    NodetreePropDef {
        name: b"length\0".as_ptr().cast::<c_char>(),
        doc: b"Number of characters in the Text node.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(chardata_len),
        set: None,
    },
    NodetreePropDef {
        name: b"wholeText\0".as_ptr().cast::<c_char>(),
        doc: b"Concatenated text of all logically adjacent Text nodes.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(text_whole_get),
        set: None,
    },
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.dom.Text`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    name: b"Text\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.dom.Text\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(text_new),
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
