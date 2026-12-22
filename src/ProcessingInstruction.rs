use alloc::string::String;

use exi::dom::Document;

use crate::ffi::{
    arity, callbacks, type_err, value_err, NodetreePropDef, NodetreeTypeDef, NodetreeVal, Ret,
};
use crate::node::{free, hash_cb, is_ncname, node_val, same_cb, strings, to_xml, Node, Tree};

static PI_TYPE_DOC: &[u8] = b"\
ProcessingInstruction(name[, content])\n\
\n\
Processing Instructions carry instructions intended for XML applications.\n\
\n\
    >>> import nodetree\n\
    >>> pi = nodetree.ProcessingInstruction('target', 'content')\n\
    >>> pi\n\
    <?target content?>\n\
    >>> nodetree.ProcessingInstruction('xml-stylesheet')\n\
    <?xml-stylesheet?>\n\0";

static PI_NAME_DOC: &[u8] = b"\
ProcessingInstruction.name\n\
\n\
Get or set the processing instruction's target name.\n\
\n\
    >>> import nodetree\n\
    >>> pi = nodetree.ProcessingInstruction('foo', 'alpha')\n\
    >>> pi.name\n\
    'foo'\n\
    >>> pi.name = 'bar'\n\
    >>> pi\n\
    <?bar alpha?>\n\0";

static PI_CONTENT_DOC: &[u8] = b"\
ProcessingInstruction.content\n\
\n\
Get, set, or delete the processing instruction's content.\n\
\n\
    >>> import nodetree\n\
    >>> pi = nodetree.ProcessingInstruction('xml-stylesheet')\n\
    >>> pi.content is None\n\
    True\n\
    >>> pi.content = 'href=\"style.xsl\"'\n\
    >>> pi\n\
    <?xml-stylesheet href=\"style.xsl\"?>\n\
    >>> del pi.content\n\
    >>> pi\n\
    <?xml-stylesheet?>\n\0";

/// A PI target: a name, and not `xml` in any case (XML 1.0 §2.6).
unsafe fn target(val: &NodetreeVal) -> Ret<&str> {
    let name = val
        .as_utf8()
        .ok_or_else(|| type_err("name must be str or bytes"))?;
    if !is_ncname(name) || name.eq_ignore_ascii_case("xml") {
        return Err(value_err("invalid processing instruction name"));
    }
    Ok(name)
}

unsafe fn new(args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 2, "ProcessingInstruction() takes 1 or 2 arguments")?;
    let name = target(&args[0])?;
    let content = match args.get(1).filter(|c| !c.is_none()) {
        Some(c) => c
            .as_utf8()
            .ok_or_else(|| type_err("content must be str or bytes"))?,
        None => "",
    };
    let mut doc = Document::new(strings()?);
    let id = doc.new_pi(name, content);
    Ok(node_val(&Tree::from_doc(doc), id))
}

fn name(n: &Node) -> Ret {
    let tree = n.tree();
    let t = tree.borrow();
    Ok(NodetreeVal::string(String::from(t.doc().node_name(n.id()))))
}

unsafe fn set_name(n: &Node, val: Option<&NodetreeVal>) -> Ret<()> {
    let val = val.ok_or_else(|| type_err("cannot delete name property"))?;
    let name = target(val)?;
    n.tree().borrow_mut().doc_mut().rename(n.id(), name)?;
    Ok(())
}

fn content(n: &Node) -> Ret {
    let text = n.tree().borrow().doc().content(n.id());
    Ok(if text.is_empty() {
        NodetreeVal::none()
    } else {
        NodetreeVal::string(text)
    })
}

unsafe fn set_content(n: &Node, val: Option<&NodetreeVal>) -> Ret<()> {
    let text = match val.filter(|v| !v.is_none()) {
        Some(v) => v
            .as_utf8()
            .ok_or_else(|| type_err("content must be a string"))?,
        None => "",
    };
    n.tree().borrow_mut().doc_mut().set_content(n.id(), text)?;
    Ok(())
}

callbacks! { Node;
    new new_cb = new;
    free free_cb = free;
    get str_cb = to_xml;
    get name_cb = name;
    set set_name_cb = set_name;
    get content_cb = content;
    set set_content_cb = set_content;
}

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef::new(
        b"content\0",
        PI_CONTENT_DOC,
        content_cb,
        Some(set_content_cb),
    ),
    NodetreePropDef::new(b"name\0", PI_NAME_DOC, name_cb, Some(set_name_cb)),
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.ProcessingInstruction`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    new_fn: Some(new_cb),
    free_fn: Some(free_cb),
    str_fn: Some(str_cb),
    props: PROPS.as_ptr(),
    eq_fn: Some(same_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(
        b"ProcessingInstruction\0",
        b"nodetree.ProcessingInstruction\0",
        PI_TYPE_DOC,
    )
};
