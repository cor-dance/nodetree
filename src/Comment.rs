use exi::dom::Document;

use crate::ffi::{arity, callbacks, type_err, NodetreeTypeDef, NodetreeVal, Ret};
use crate::node::{free, hash_cb, node_val, same_cb, strings, to_xml, Node, Tree};

static COMMENT_TYPE_DOC: &[u8] = b"\
Comment(comment)\n\
\n\
Comment nodes contain information useful to a human reading an XML\n\
document but are not generally intended for processing.\n\
\n\
    >>> import nodetree\n\
    >>> c = nodetree.Comment(' Template by Peter ')\n\
    >>> c\n\
    <!-- Template by Peter -->\n\
    >>> str(c)\n\
    '<!-- Template by Peter -->'\n\0";

unsafe fn new(args: &[NodetreeVal]) -> Ret {
    arity(args, 1, 1, "Comment() requires 1 string argument")?;
    let text = args[0]
        .as_utf8()
        .ok_or_else(|| type_err("Comment() expects str or bytes"))?;
    let mut doc = Document::new(strings()?);
    let id = doc.new_comment(text);
    Ok(node_val(&Tree::from_doc(doc), id))
}

callbacks! { Node;
    new new_cb = new;
    free free_cb = free;
    get str_cb = to_xml;
}

/// Type descriptor for `nodetree.Comment`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    new_fn: Some(new_cb),
    free_fn: Some(free_cb),
    str_fn: Some(str_cb),
    eq_fn: Some(same_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(b"Comment\0", b"nodetree.Comment\0", COMMENT_TYPE_DOC)
};
