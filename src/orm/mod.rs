use core::ffi::c_char;

use crate::ffi::{
    NodetreeConstDef, NodetreeMethodDef, NodetreeModuleDef, NodetreeModulePtr, NodetreeTypePtr,
};

#[allow(non_snake_case)]
pub mod Comment;
#[allow(non_snake_case)]
pub mod Document;
#[allow(non_snake_case)]
pub mod Element;
#[allow(non_snake_case)]
pub mod ProcessingInstruction;
pub mod node;

pub use Comment::{
    nodetree_comment_doc, nodetree_comment_free, nodetree_comment_new, nodetree_comment_to_xml,
    NodetreeComment,
};
pub use Document::{
    nodetree_doc_append_doc, nodetree_doc_attr_del, nodetree_doc_attr_get, nodetree_doc_attr_has,
    nodetree_doc_attr_set, nodetree_doc_doc, nodetree_doc_end_input, nodetree_doc_feed,
    nodetree_doc_feed_doc, nodetree_doc_free, nodetree_doc_has_root, nodetree_doc_is_streaming,
    nodetree_doc_len, nodetree_doc_new, nodetree_doc_new_stream, nodetree_doc_parse_xml,
    nodetree_doc_pop_doc, nodetree_doc_root_doc, nodetree_doc_to_xml, nodetree_str_free,
    NodetreeDoc, NodetreeStr,
};
pub use Element::{
    nodetree_elem_append_doc, nodetree_elem_append_elem, nodetree_elem_append_text,
    nodetree_elem_attr_del, nodetree_elem_attr_get, nodetree_elem_attr_has, nodetree_elem_attr_set,
    nodetree_elem_doc, nodetree_elem_free, nodetree_elem_len, nodetree_elem_name_doc,
    nodetree_elem_name_get, nodetree_elem_name_set, nodetree_elem_new, nodetree_elem_pop_doc,
    nodetree_elem_to_xml, NodetreeElement,
};
pub use ProcessingInstruction::{
    nodetree_pi_content_doc, nodetree_pi_content_get, nodetree_pi_content_set, nodetree_pi_doc,
    nodetree_pi_free, nodetree_pi_name_doc, nodetree_pi_name_get, nodetree_pi_name_set,
    nodetree_pi_new, nodetree_pi_to_xml, NodetreePI,
};
pub use node::{
    nodetree_doc_append_comment, nodetree_doc_append_elem, nodetree_doc_append_pi,
    nodetree_doc_child_del, nodetree_doc_child_get, nodetree_doc_child_set_comment,
    nodetree_doc_child_set_elem, nodetree_doc_child_set_pi, nodetree_doc_has_elem,
    nodetree_doc_pop, nodetree_doc_root_get, nodetree_doc_root_set, nodetree_elem_append_comment,
    nodetree_elem_append_pi, nodetree_elem_child_del, nodetree_elem_child_get,
    nodetree_elem_child_set_comment, nodetree_elem_child_set_elem, nodetree_elem_child_set_pi,
    nodetree_elem_child_set_text, nodetree_elem_pop, NodetreeChild, NodetreeNodeKind,
};

static ORM_DOC: &[u8] = b"\
Layer 3 Pythonic XML/EXI Object-Relational Mapping (ORM).\n\
\n\
Provides Document, Element, Comment, and ProcessingInstruction types.\n\
\n\
    >>> import nodetree.orm\n\
    >>> doc = nodetree.orm.Document('<article><p>Hello <b>World</b></p></article>')\n\
    >>> doc.root[0][1]\n\
    <b>World</b>\n\
    >>> e = nodetree.orm.Element('item')\n\
    >>> e['id'] = '42'\n\
    >>> e\n\
    <item id=\"42\"/>\n\0";

/// Returns a null-terminated pointer to the static nodetree.orm module docstring.
#[no_mangle]
pub extern "C" fn nodetree_orm_doc() -> *const c_char {
    ORM_DOC.as_ptr().cast::<c_char>()
}

static METHODS: &[NodetreeMethodDef] = &[NodetreeMethodDef::SENTINEL];
static TYPES: &[NodetreeTypePtr] = &[
    NodetreeTypePtr(&Document::TYPE_DEF),
    NodetreeTypePtr(&Element::TYPE_DEF),
    NodetreeTypePtr(&Comment::TYPE_DEF),
    NodetreeTypePtr(&ProcessingInstruction::TYPE_DEF),
    NodetreeTypePtr::NULL,
];
static SUBMODULES: &[NodetreeModulePtr] = &[NodetreeModulePtr::NULL];
static CONSTANTS: &[NodetreeConstDef] = &[NodetreeConstDef::SENTINEL];

/// Descriptor for the `nodetree.orm` submodule.
pub static MODULE: NodetreeModuleDef = NodetreeModuleDef {
    name: b"orm\0".as_ptr().cast::<c_char>(),
    full_name: b"nodetree.orm\0".as_ptr().cast::<c_char>(),
    doc: ORM_DOC.as_ptr().cast::<c_char>(),
    methods: METHODS.as_ptr(),
    types: TYPES.as_ptr(),
    submodules: SUBMODULES.as_ptr(),
    constants: CONSTANTS.as_ptr(),
};
