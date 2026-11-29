use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::ffi::c_void;
use core::mem::ManuallyDrop;

use exi::dom::{Document as ExiDocument, NodeId, NodeKind};
use exi::strings::{GlobalConfig, GlobalStrings};

use crate::ffi::{NodetreeErr, NodetreeResult, NodetreeTypeDef, NodetreeVal};
use crate::sax::host::{new_exception, raise_obj, str_to_val, HostRef};

use super::{
    Attr, Comment, DOMException, Document, DocumentFragment, DocumentType, Element,
    ProcessingInstruction, Text,
};

pub struct DomDocInner {
    strings: *mut GlobalStrings,
    doc: ManuallyDrop<ExiDocument<'static>>,
    fragments: Vec<NodeId>,
}

impl DomDocInner {
    pub fn new_empty() -> Option<Rc<RefCell<Self>>> {
        let strings = match GlobalStrings::new(GlobalConfig::new()) {
            Ok(s) => Box::into_raw(Box::new(s)),
            Err(_) => return None,
        };
        let doc = unsafe { ExiDocument::new(&*strings) };
        Some(Rc::new(RefCell::new(Self {
            strings,
            doc: ManuallyDrop::new(doc),
            fragments: Vec::new(),
        })))
    }

    pub fn from_parts(strings: *mut GlobalStrings, doc: ExiDocument<'static>) -> Rc<RefCell<Self>> {
        Rc::new(RefCell::new(Self {
            strings,
            doc: ManuallyDrop::new(doc),
            fragments: Vec::new(),
        }))
    }

    pub fn doc(&self) -> &ExiDocument<'static> {
        &self.doc
    }

    pub fn doc_mut(&mut self) -> &mut ExiDocument<'static> {
        &mut self.doc
    }

    pub fn mark_fragment(&mut self, id: NodeId) {
        if !self.fragments.contains(&id) {
            self.fragments.push(id);
        }
    }

    pub fn is_fragment(&self, id: NodeId) -> bool {
        self.fragments.contains(&id)
    }
}

impl Drop for DomDocInner {
    fn drop(&mut self) {
        unsafe {
            ManuallyDrop::drop(&mut self.doc);
            if !self.strings.is_null() {
                drop(Box::from_raw(self.strings));
            }
        }
    }
}

#[repr(C)]
pub struct DomNodeHandle {
    pub doc: Rc<RefCell<DomDocInner>>,
    pub node: NodeId,
}

pub fn wrap_node(doc: Rc<RefCell<DomDocInner>>, node: NodeId) -> NodetreeVal {
    let type_def = {
        let inner = doc.borrow();
        if inner.is_fragment(node) {
            &DocumentFragment::TYPE_DEF
        } else {
            match inner.doc().kind(node) {
                NodeKind::Document => &Document::TYPE_DEF,
                NodeKind::Element => &Element::TYPE_DEF,
                NodeKind::Attribute => &Attr::TYPE_DEF,
                NodeKind::Text => &Text::TYPE_DEF,
                NodeKind::Comment => &Comment::TYPE_DEF,
                NodeKind::ProcessingInstruction => &ProcessingInstruction::TYPE_DEF,
                NodeKind::Doctype => &DocumentType::TYPE_DEF,
                NodeKind::EntityReference => &super::Node::TYPE_DEF,
            }
        }
    };
    let ptr = Box::into_raw(Box::new(DomNodeHandle { doc, node }));
    NodetreeVal::obj(ptr.cast::<c_void>(), type_def)
}

pub fn raise_dom_err(type_def: &'static NodetreeTypeDef, msg: &str) -> NodetreeResult {
    let r = new_exception(type_def, &[str_to_val(msg)]);
    if r.err != NodetreeErr::Ok {
        return r;
    }
    if let Some(href) = HostRef::from_val(&r.val) {
        return raise_obj(href.as_ptr());
    }
    NodetreeResult::err(NodetreeErr::RuntimeError, b"DOM error\0")
}

pub fn qname_of(doc: &ExiDocument<'static>, id: NodeId) -> String {
    if let Some(name) = doc.name(id) {
        if let Some(prefix) = name.prefix() {
            if !prefix.is_empty() {
                return format!("{}:{}", prefix, name.local_name());
            }
        }
        return String::from(name.local_name());
    }
    String::from(doc.node_name(id))
}

pub fn split_qname(qname: &str) -> (Option<&str>, &str) {
    match qname.split_once(':') {
        Some((p, l)) => (Some(p), l),
        None => (None, qname),
    }
}

pub fn make_exi_name<'a>(uri: Option<&'a str>, qname: &'a str) -> exi::Name<'a> {
    let (prefix, local) = split_qname(qname);
    let mut name = match uri {
        Some(u) if !u.is_empty() => exi::Name::new(u, local),
        _ => exi::Name::local(local),
    };
    if let Some(p) = prefix {
        if !p.is_empty() {
            name = name.with_prefix(p);
        }
    }
    name
}

pub fn dom_err_from_exi(e: exi::Error) -> NodetreeResult {
    use exi::ErrorKind;
    let msg = format!("{}", e);
    match e.kind() {
        ErrorKind::Xml => raise_dom_err(&DOMException::SyntaxErr::TYPE_DEF, &msg),
        ErrorKind::Schema | ErrorKind::Unencodable => {
            raise_dom_err(&DOMException::ValidationErr::TYPE_DEF, &msg)
        }
        ErrorKind::Arg => raise_dom_err(&DOMException::InvalidCharacterErr::TYPE_DEF, &msg),
        ErrorKind::State => raise_dom_err(&DOMException::HierarchyRequestErr::TYPE_DEF, &msg),
        _ => raise_dom_err(&DOMException::TYPE_DEF, &msg),
    }
}
