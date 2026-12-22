use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::ffi::c_void;

use crate::ffi::{
    arity, callbacks, type_err, value_err, NodetreePropDef, NodetreeTypeDef, NodetreeVal, Ret,
};
use crate::node::is_ncname;

static NS_TYPE_DOC: &[u8] = b"\
Namespace(uri)\n\
\n\
An XML namespace. Index it to make a name in it, and use the name wherever\n\
nodetree takes one:\n\
\n\
    >>> from nodetree import Document, Element, Namespace, XPath\n\
    >>> svg = Namespace('http://www.w3.org/2000/svg')\n\
    >>> svg['circle']\n\
    '{http://www.w3.org/2000/svg}circle'\n\
    >>> Element(svg['circle'])\n\
    <circle xmlns=\"http://www.w3.org/2000/svg\"/>\n\
\n\
Ask whether a name belongs to it:\n\
\n\
    >>> doc = Document('<p><title>Hi</title><s:title xmlns:s=\"http://www.w3.org/2000/svg\"/></p>')\n\
    >>> [child.name in svg for child in doc.root]\n\
    [False, True]\n\
\n\
Declare it on an element like an attribute:\n\
\n\
    >>> doc.root['xmlns:v'] = svg\n\
    >>> doc.root['xmlns:v']\n\
    Namespace('http://www.w3.org/2000/svg')\n\
\n\
Bind a prefix with it in a query:\n\
\n\
    >>> doc[XPath('count(//g:title)', g=svg)]\n\
    (1,)\n\0";

static NS_URI_DOC: &[u8] = b"\
Namespace.uri\n\
\n\
The namespace name, as a string.\n\
\n\
    >>> import nodetree\n\
    >>> nodetree.Namespace('urn:books').uri\n\
    'urn:books'\n\0";

/// What a `Namespace` object points to.
pub struct Namespace(Box<str>);

impl Namespace {
    pub(crate) fn uri(&self) -> &str {
        &self.0
    }

    /// A new `Namespace` object.
    pub(crate) fn val(uri: &str) -> NodetreeVal {
        let ns = Box::new(Namespace(uri.into()));
        NodetreeVal::obj(Box::into_raw(ns).cast::<c_void>(), &TYPE_DEF)
    }
}

unsafe fn new(args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "Namespace() requires 1 string argument")?;
    let uri = args[0]
        .as_utf8()
        .ok_or_else(|| type_err("Namespace() expects a str"))?;
    if uri.contains(['{', '}']) || uri.contains(char::is_whitespace) {
        return Err(value_err("invalid namespace URI"));
    }
    Ok(Namespace::val(uri))
}

fn to_str(ns: &Namespace) -> Ret {
    Ok(NodetreeVal::string(String::from(ns.uri())))
}

fn repr(ns: &Namespace) -> Ret {
    Ok(NodetreeVal::string(format!("Namespace('{}')", ns.uri())))
}

unsafe fn getitem(ns: &Namespace, key: &NodetreeVal) -> Ret {
    let local = key
        .as_utf8()
        .ok_or_else(|| type_err("Namespace indices must be str"))?;
    if !is_ncname(local) {
        return Err(value_err(format!("invalid name '{local}'")));
    }
    Ok(NodetreeVal::string(if ns.uri().is_empty() {
        String::from(local)
    } else {
        format!("{{{}}}{local}", ns.uri())
    }))
}

unsafe fn contains(ns: &Namespace, key: &NodetreeVal) -> Ret {
    let uri = key.as_utf8().map(|name| {
        name.strip_prefix('{')
            .and_then(|r| r.split_once('}'))
            .map_or("", |(uri, _)| uri)
    });
    Ok(NodetreeVal::bool(uri == Some(ns.uri())))
}

unsafe fn free(ns: *mut Namespace) {
    drop(Box::from_raw(ns));
}

unsafe extern "C" fn eq_cb(a: *const c_void, b: *const c_void) -> bool {
    (*a.cast::<Namespace>()).0 == (*b.cast::<Namespace>()).0
}

unsafe extern "C" fn hash_cb(ns: *const c_void) -> usize {
    fnv1a((*ns.cast::<Namespace>()).uri())
}

fn fnv1a(s: &str) -> usize {
    s.bytes().fold(0x811c_9dc5_usize, |h, b| {
        (h ^ usize::from(b)).wrapping_mul(0x0100_0193)
    })
}

callbacks! { Namespace;
    new new_cb = new;
    free free_cb = free;
    get str_cb = to_str;
    get repr_cb = repr;
    item getitem_cb = getitem;
    item contains_cb = contains;
}

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef::new(b"uri\0", NS_URI_DOC, str_cb, None),
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.Namespace`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    new_fn: Some(new_cb),
    free_fn: Some(free_cb),
    str_fn: Some(str_cb),
    repr_fn: Some(repr_cb),
    contains_fn: Some(contains_cb),
    getitem_fn: Some(getitem_cb),
    props: PROPS.as_ptr(),
    eq_fn: Some(eq_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(b"Namespace\0", b"nodetree.Namespace\0", NS_TYPE_DOC)
};
