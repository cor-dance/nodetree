//! An XSD's own document, read as the structure it describes.
//!
//! A [`SchemaDocs`] is the `exi::dom` tree of each schema document. Nothing
//! else is stored: declarations are nodes of those trees, reading one follows
//! the references from there, and an edit changes the tree that is then
//! compiled. Schemas learned from examples and schemas written by hand are
//! the same thing here.
//!
//! | XSD 1.0 | Seen as |
//! |---|---|
//! | `ref`, `type`, `base`, `group`, `attributeGroup` | followed |
//! | `extension` | the base's content, then its own |
//! | members of a `choice` | optional |
//! | `minOccurs`, `maxOccurs` of a group | apply to everything in it |
//! | `simpleContent`, `mixed` | the element's own type |
//! | `any`, `anyAttribute` | not shown |

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use exi::dom::{Document, NodeId, NodeKind};

use crate::ffi::{type_err, value_err, NodetreeVal, NodetreeValTag, PyKind, Ret};
use crate::node::{clark, XML_NS};

pub(crate) const XS: &str = "http://www.w3.org/2001/XMLSchema";

/// References followed before giving up on a schema that refers to itself.
const MAX_DEPTH: u32 = 32;

/// A node: the schema document it is in, and its id.
pub(crate) type At = (usize, NodeId);

/// A name: its namespace and local part.
type QName = (String, String);

pub(crate) struct SchemaDocs {
    /// Each with the location the others import it by. The first is the main
    /// one.
    pub docs: Vec<(String, Document<'static>)>,
}

/// A child declared in an element's content.
#[derive(Clone, Copy)]
pub(crate) struct Child {
    /// Where the element is declared.
    pub decl: At,
    /// Where the content model names it. The same place, unless by `ref`.
    pub particle: At,
    /// What the groups around it add to its own `minOccurs` and `maxOccurs`.
    pub optional: bool,
    pub repeats: bool,
}

/// The type of an attribute's value or of an element's text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ty {
    /// No text.
    Empty,
    Kind(PyKind),
    Int {
        min: Option<i128>,
        max: Option<i128>,
    },
    /// The values allowed, integers or not.
    Enum {
        values: Vec<String>,
        ints: bool,
    },
    List(Box<Ty>),
}

const STR: Ty = Ty::Kind(PyKind::Str);

/// The integer types, with their bounds (XSD 1.0 Part 2 §3.3).
const INTEGERS: [(&str, Option<i128>, Option<i128>); 13] = [
    ("integer", None, None),
    ("nonPositiveInteger", None, Some(0)),
    ("negativeInteger", None, Some(-1)),
    ("nonNegativeInteger", Some(0), None),
    ("positiveInteger", Some(1), None),
    ("long", Some(i64::MIN as i128), Some(i64::MAX as i128)),
    ("int", Some(i32::MIN as i128), Some(i32::MAX as i128)),
    ("short", Some(i16::MIN as i128), Some(i16::MAX as i128)),
    ("byte", Some(i8::MIN as i128), Some(i8::MAX as i128)),
    ("unsignedLong", Some(0), Some(u64::MAX as i128)),
    ("unsignedInt", Some(0), Some(u32::MAX as i128)),
    ("unsignedShort", Some(0), Some(u16::MAX as i128)),
    ("unsignedByte", Some(0), Some(u8::MAX as i128)),
];

/// The other types Python has a type for. The first name of a kind is the one
/// written for it.
const KINDS: [(&str, PyKind); 11] = [
    ("string", PyKind::Str),
    ("double", PyKind::Float),
    ("float", PyKind::Float),
    ("boolean", PyKind::Bool),
    ("base64Binary", PyKind::Bytes),
    ("hexBinary", PyKind::Bytes),
    ("decimal", PyKind::Decimal),
    ("dateTime", PyKind::DateTime),
    ("dateTimeStamp", PyKind::DateTime),
    ("date", PyKind::Date),
    ("time", PyKind::Time),
];

fn builtin(local: &str) -> Ty {
    if let Some(&(_, min, max)) = INTEGERS.iter().find(|t| t.0 == local) {
        return Ty::Int { min, max };
    }
    if let "NMTOKENS" | "IDREFS" | "ENTITIES" = local {
        return Ty::List(Box::new(STR));
    }
    let kind = KINDS.iter().find(|t| t.0 == local);
    Ty::Kind(kind.map_or(PyKind::Str, |t| t.1))
}

impl Ty {
    /// The Python value that stands for the type.
    pub fn to_val(&self) -> NodetreeVal {
        match self {
            Ty::Empty => NodetreeVal::none(),
            Ty::Kind(k) => NodetreeVal::kind(*k),
            Ty::Int {
                min: Some(min),
                max: Some(max),
            } => NodetreeVal::range(*min, max + 1),
            Ty::Int { .. } => NodetreeVal::kind(PyKind::Int),
            Ty::Enum { values, ints } => NodetreeVal::tuple(
                values
                    .iter()
                    .map(|v| match ints {
                        true => NodetreeVal::digits(v.clone()),
                        false => NodetreeVal::string(v.clone()),
                    })
                    .collect(),
            ),
            Ty::List(item) => NodetreeVal::list(alloc::vec![item.to_val()]),
        }
    }

    /// The type a Python value stands for.
    pub unsafe fn from_val(val: &NodetreeVal) -> Ret<Ty> {
        const WHAT: &str =
            "a type is str, int, float, bool, bytes, Decimal, datetime, date, time, \
                            a range, a tuple of values, or a list holding one type";
        match val.tag {
            NodetreeValTag::None => Ok(Ty::Empty),
            NodetreeValTag::Type => {
                let kind = PyKind::ALL
                    .into_iter()
                    .find(|k| *k as isize == val.int_val)
                    .ok_or_else(|| type_err(WHAT))?;
                Ok(match kind {
                    PyKind::Int => Ty::Int {
                        min: None,
                        max: None,
                    },
                    k => Ty::Kind(k),
                })
            }
            NodetreeValTag::Range => {
                let ends = val.as_items().unwrap_or(&[]);
                let [start, stop] = ends else {
                    return Err(type_err(WHAT));
                };
                let int = |v: &NodetreeVal| {
                    integer(v)
                        .and_then(|s| s.parse::<i128>().ok())
                        .ok_or_else(|| value_err("the range is too large"))
                };
                let (min, max) = (int(start)?, int(stop)? - 1);
                if min > max {
                    return Err(value_err("an empty range allows no value"));
                }
                Ok(Ty::Int {
                    min: Some(min),
                    max: Some(max),
                })
            }
            NodetreeValTag::Tuple => {
                let items = val.as_items().unwrap_or(&[]);
                if items.is_empty() {
                    return Err(value_err("an empty tuple allows no value"));
                }
                if let Some(values) = items.iter().map(|v| integer(v)).collect() {
                    return Ok(Ty::Enum { values, ints: true });
                }
                let values = items
                    .iter()
                    .map(|v| match v.tag {
                        NodetreeValTag::Str => v.as_utf8().map(String::from),
                        _ => None,
                    })
                    .collect::<Option<Vec<String>>>()
                    .ok_or_else(|| type_err("the values must be all str or all int"))?;
                Ok(Ty::Enum {
                    values,
                    ints: false,
                })
            }
            NodetreeValTag::List => match val.as_items() {
                Some([item]) => match Ty::from_val(item)? {
                    Ty::Empty | Ty::List(_) => Err(type_err(WHAT)),
                    item => Ok(Ty::List(Box::new(item))),
                },
                _ => Err(type_err("a list type holds one type, as in [int]")),
            },
            _ => Err(type_err(WHAT)),
        }
    }

    /// The built-in type that is exactly this one.
    fn builtin_name(&self) -> Option<&'static str> {
        match self {
            Ty::Int { min, max } => INTEGERS
                .iter()
                .find(|t| (t.1, t.2) == (*min, *max))
                .map(|t| t.0),
            Ty::Kind(k) => KINDS.iter().find(|t| t.1 == *k).map(|t| t.0),
            _ => None,
        }
    }
}

/// An integer argument's digits.
unsafe fn integer(v: &NodetreeVal) -> Option<String> {
    match v.tag {
        NodetreeValTag::Int => Some(v.int_val.to_string()),
        NodetreeValTag::BigInt => {
            let digits = crate::ffi::raw_slice(v.ptr.cast::<u8>(), v.len);
            core::str::from_utf8(digits).ok().map(String::from)
        }
        _ => None,
    }
}

// ----- reading -----

impl SchemaDocs {
    pub fn doc(&self, at: At) -> &Document<'static> {
        &self.docs[at.0].1
    }

    fn doc_mut(&mut self, at: At) -> &mut Document<'static> {
        &mut self.docs[at.0].1
    }

    pub fn attr(&self, at: At, name: &str) -> Option<String> {
        self.doc(at).attribute(at.1, name)
    }

    /// The local name of an XSD element, `""` for anything else.
    pub fn kind(&self, at: At) -> &str {
        match self.doc(at).name(at.1) {
            Some(n) if n.uri() == XS => self.doc(at).node_name(at.1),
            _ => "",
        }
    }

    /// The XSD elements directly inside, without annotations.
    fn kids(&self, at: At) -> Vec<At> {
        let doc = self.doc(at);
        doc.children(at.1)
            .filter(|&n| doc.kind(n) == NodeKind::Element)
            .map(|n| (at.0, n))
            .filter(|&n| !matches!(self.kind(n), "" | "annotation"))
            .collect()
    }

    fn kid(&self, at: At, kinds: &[&str]) -> Option<At> {
        self.kids(at)
            .into_iter()
            .find(|&k| kinds.contains(&self.kind(k)))
    }

    /// The `xs:schema` element of a schema document.
    fn schema_elem(&self, i: usize) -> Option<At> {
        self.docs[i].1.root().map(|r| (i, r))
    }

    /// A schema document's target namespace. One that has none takes the main
    /// document's when that includes it (XSD 1.0 Part 1 §4.2.1).
    fn target(&self, i: usize) -> String {
        let own = |i| {
            self.schema_elem(i)
                .and_then(|r| self.attr(r, "targetNamespace"))
        };
        if let Some(uri) = own(i) {
            return uri;
        }
        let included = self.schema_elem(0).is_some_and(|main| {
            self.kids(main).into_iter().any(|k| {
                self.kind(k) == "include"
                    && self.attr(k, "schemaLocation").as_deref() == Some(self.docs[i].0.as_str())
            })
        });
        match included {
            true => own(0).unwrap_or_default(),
            false => String::new(),
        }
    }

    /// Reads a QName in an attribute value, by the prefixes in scope there.
    fn qname(&self, at: At, name: &str) -> QName {
        let name = name.trim();
        let (prefix, local) = match name.split_once(':') {
            Some((p, l)) => (Some(p), l),
            None => (None, name),
        };
        let uri = match self.doc(at).search_ns(at.1, prefix) {
            Some(uri) => uri.into(),
            None => self.target(at.0),
        };
        (uri, local.into())
    }

    /// The top-level component of a kind with a name.
    fn global(&self, kind: &str, name: &QName) -> Option<At> {
        (0..self.docs.len())
            .filter(|&i| self.target(i) == name.0)
            .filter_map(|i| self.schema_elem(i))
            .flat_map(|s| self.kids(s))
            .find(|&k| self.kind(k) == kind && self.attr(k, "name").as_deref() == Some(&name.1))
    }

    /// Every element a document can start with, in order.
    pub fn elements(&self) -> Vec<At> {
        (0..self.docs.len())
            .filter_map(|i| self.schema_elem(i))
            .flat_map(|s| self.kids(s))
            .filter(|&k| self.kind(k) == "element")
            .collect()
    }

    /// The top-level declaration of an element.
    pub fn find(&self, name: &QName) -> Option<At> {
        self.global("element", name)
    }

    /// A declaration's name as `{uri}local`.
    pub fn clark(&self, at: At) -> String {
        let (uri, local) = self.name(at);
        clark(exi::Name::new(&uri, &local))
    }

    /// The only element no other refers to: what a document starts with, when
    /// the schema leaves no doubt.
    pub fn unreferenced(&self) -> Option<At> {
        let mut used: Vec<At> = Vec::new();
        for i in 0..self.docs.len() {
            let doc = &self.docs[i].1;
            let mut stack: Vec<NodeId> = doc.root().into_iter().collect();
            while let Some(n) = stack.pop() {
                stack.extend(
                    doc.children(n)
                        .filter(|&c| doc.kind(c) == NodeKind::Element),
                );
                if self.kind((i, n)) != "element" {
                    continue;
                }
                if let Some(r) = self.attr((i, n), "ref") {
                    used.extend(self.global("element", &self.qname((i, n), &r)));
                }
            }
        }
        let mut free = self.elements().into_iter().filter(|e| !used.contains(e));
        match (free.next(), free.next()) {
            (Some(root), None) => Some(root),
            _ => None,
        }
    }

    /// The name a declaration, or a reference to one, gives its nodes.
    pub fn name(&self, at: At) -> QName {
        if let Some(r) = self.attr(at, "ref") {
            return self.qname(at, &r);
        }
        let local = self.attr(at, "name").unwrap_or_default();
        let doc = self.doc(at);
        let schema = self.schema_elem(at.0);
        let global = schema.is_some_and(|s| doc.parent(at.1) == Some(s.1));
        let default = match self.kind(at) {
            "attribute" => "attributeFormDefault",
            _ => "elementFormDefault",
        };
        let form = self
            .attr(at, "form")
            .or_else(|| schema.and_then(|s| self.attr(s, default)));
        match global || form.as_deref() == Some("qualified") {
            true => (self.target(at.0), local),
            false => (String::new(), local),
        }
    }

    /// The `complexType` of an element, inline or by name.
    fn complex(&self, elem: At) -> Option<At> {
        match self.attr(elem, "type") {
            Some(t) => self.global("complexType", &self.qname(elem, &t)),
            None => self.kid(elem, &["complexType"]),
        }
    }

    /// The type of an element's text, or of an attribute.
    pub fn ty(&self, decl: At) -> Ty {
        if let Some(t) = self.attr(decl, "type") {
            return self.named_ty(&self.qname(decl, &t), 0);
        }
        match self.kid(decl, &["simpleType", "complexType"]) {
            Some(t) if self.kind(t) == "simpleType" => self.simple_ty(t, 0),
            Some(t) => self.text_ty(t, 0),
            None => STR,
        }
    }

    fn named_ty(&self, name: &QName, depth: u32) -> Ty {
        if name.0 == XS {
            return builtin(&name.1);
        }
        if depth > MAX_DEPTH {
            return STR;
        }
        if let Some(t) = self.global("simpleType", name) {
            return self.simple_ty(t, depth + 1);
        }
        match self.global("complexType", name) {
            Some(t) => self.text_ty(t, depth + 1),
            None => STR,
        }
    }

    fn simple_ty(&self, t: At, depth: u32) -> Ty {
        let Some(d) = self.kid(t, &["restriction", "list", "union"]) else {
            return STR;
        };
        match self.kind(d) {
            "restriction" => self.restricted(d, depth),
            "list" => {
                let item = match (self.attr(d, "itemType"), self.kid(d, &["simpleType"])) {
                    (Some(t), _) => self.named_ty(&self.qname(d, &t), depth + 1),
                    (None, Some(t)) if depth < MAX_DEPTH => self.simple_ty(t, depth + 1),
                    _ => STR,
                };
                Ty::List(Box::new(item))
            }
            _ => STR,
        }
    }

    /// A restriction's base, narrowed by its facets.
    fn restricted(&self, d: At, depth: u32) -> Ty {
        let mut ty = match (self.attr(d, "base"), self.kid(d, &["simpleType"])) {
            (_, Some(t)) if depth < MAX_DEPTH => self.simple_ty(t, depth + 1),
            (Some(b), _) => self.named_ty(&self.qname(d, &b), depth + 1),
            _ => STR,
        };
        let mut values = Vec::new();
        for f in self.kids(d) {
            let Some(v) = self.attr(f, "value") else {
                continue;
            };
            if self.kind(f) == "enumeration" {
                values.push(v);
                continue;
            }
            let (Ty::Int { min, max }, Ok(n)) = (&mut ty, v.trim().parse::<i128>()) else {
                continue;
            };
            match self.kind(f) {
                "minInclusive" => *min = Some(n),
                "minExclusive" => *min = Some(n + 1),
                "maxInclusive" => *max = Some(n),
                "maxExclusive" => *max = Some(n - 1),
                _ => {}
            }
        }
        if values.is_empty() {
            return ty;
        }
        Ty::Enum {
            ints: matches!(ty, Ty::Int { .. } | Ty::Enum { ints: true, .. }),
            values,
        }
    }

    /// The text of an element with a complex type.
    fn text_ty(&self, ct: At, depth: u32) -> Ty {
        let yes = |at, name| {
            matches!(
                self.attr(at, name).as_deref().map(str::trim),
                Some("true" | "1")
            )
        };
        if yes(ct, "mixed") {
            return STR;
        }
        let Some(content) = self.kid(ct, &["simpleContent", "complexContent"]) else {
            return Ty::Empty;
        };
        if yes(content, "mixed") {
            return STR;
        }
        let Some(d) = self.kid(content, &["extension", "restriction"]) else {
            return Ty::Empty;
        };
        if self.kind(content) == "simpleContent" && self.kind(d) == "restriction" {
            return self.restricted(d, depth);
        }
        match self.attr(d, "base").map(|b| self.qname(d, &b)) {
            Some((uri, local)) if uri == XS && local == "anyType" => Ty::Empty,
            Some(base) => self.named_ty(&base, depth + 1),
            None => Ty::Empty,
        }
    }

    /// The children an element may have, in schema order.
    pub fn children(&self, elem: At) -> Vec<Child> {
        let mut out = Vec::new();
        if let Some(ct) = self.complex(elem) {
            self.content(ct, 0, &mut out);
        }
        out
    }

    fn content(&self, ct: At, depth: u32, out: &mut Vec<Child>) {
        let mut holder = ct;
        if let Some(c) = self.kid(ct, &["complexContent"]) {
            let Some(d) = self.kid(c, &["extension", "restriction"]) else {
                return;
            };
            holder = d;
            let base = self
                .attr(d, "base")
                .and_then(|b| self.global("complexType", &self.qname(d, &b)));
            if let (Some(base), "extension", true) = (base, self.kind(d), depth < MAX_DEPTH) {
                self.content(base, depth + 1, out);
            }
        }
        if let Some(p) = self.kid(holder, &["sequence", "choice", "all", "group"]) {
            self.particle(p, false, false, depth, out);
        }
    }

    fn particle(&self, p: At, optional: bool, repeats: bool, depth: u32, out: &mut Vec<Child>) {
        let max = self.attr(p, "maxOccurs");
        if max.as_deref() == Some("0") || depth > MAX_DEPTH {
            return;
        }
        if self.kind(p) == "element" {
            let decl = match self.attr(p, "ref") {
                Some(r) => self.global("element", &self.qname(p, &r)),
                None => Some(p),
            };
            out.extend(decl.map(|decl| Child {
                decl,
                particle: p,
                optional,
                repeats,
            }));
            return;
        }
        let mut optional = optional || self.attr(p, "minOccurs").as_deref() == Some("0");
        let repeats = repeats || !matches!(max.as_deref(), None | Some("1"));
        let mut group = Some(p);
        if self.kind(p) == "group" {
            group = self
                .attr(p, "ref")
                .and_then(|r| self.global("group", &self.qname(p, &r)))
                .and_then(|g| self.kid(g, &["sequence", "choice", "all"]));
        }
        let Some(group) = group else {
            return;
        };
        let members = self.kids(group);
        optional |= self.kind(group) == "choice" && members.len() > 1;
        for m in members {
            if let "element" | "sequence" | "choice" | "all" | "group" = self.kind(m) {
                self.particle(m, optional, repeats, depth + 1, out);
            }
        }
    }

    /// The attributes an element may have: where its type names each.
    pub fn attributes(&self, elem: At) -> Vec<At> {
        let mut out = Vec::new();
        if let Some(ct) = self.complex(elem) {
            self.type_attrs(ct, 0, &mut out);
        }
        out.retain(|&a| self.attr(a, "use").as_deref() != Some("prohibited"));
        out
    }

    fn type_attrs(&self, holder: At, depth: u32, out: &mut Vec<At>) {
        if depth > MAX_DEPTH {
            return;
        }
        for k in self.kids(holder) {
            match self.kind(k) {
                "simpleContent" | "complexContent" => {
                    let Some(d) = self.kid(k, &["extension", "restriction"]) else {
                        continue;
                    };
                    let base = self
                        .attr(d, "base")
                        .and_then(|b| self.global("complexType", &self.qname(d, &b)));
                    if let Some(base) = base {
                        self.type_attrs(base, depth + 1, out);
                    }
                    self.type_attrs(d, depth + 1, out);
                }
                "attribute" => {
                    let name = self.name(k);
                    out.retain(|&a| self.name(a) != name);
                    out.push(k);
                }
                "attributeGroup" => {
                    let group = self
                        .attr(k, "ref")
                        .and_then(|r| self.global("attributeGroup", &self.qname(k, &r)));
                    if let Some(g) = group {
                        self.type_attrs(g, depth + 1, out);
                    }
                }
                _ => {}
            }
        }
    }

    /// The declaration an attribute's `ref` names, or the attribute itself.
    /// `xml:` attributes need no declaration.
    pub fn attr_decl(&self, a: At) -> At {
        self.attr(a, "ref")
            .map(|r| self.qname(a, &r))
            .filter(|n| n.0 != XML_NS)
            .and_then(|n| self.global("attribute", &n))
            .unwrap_or(a)
    }
}

// ----- editing -----

impl SchemaDocs {
    /// `xs:local`, with the prefix the document uses.
    fn xs(&self, at: At, local: &str) -> String {
        match self.doc(at).search_ns_by_href(at.1, XS) {
            Some(Some(p)) => format!("{p}:{local}"),
            _ => local.into(),
        }
    }

    fn set_attr(&mut self, at: At, name: &str, val: Option<&str>) -> Ret<()> {
        let doc = self.doc_mut(at);
        match val {
            Some(v) => {
                doc.set_attribute(at.1, name, v)?;
            }
            None => {
                doc.remove_attribute(at.1, name);
            }
        }
        Ok(())
    }

    /// A new XSD element, first or last in `parent`.
    fn add(&mut self, parent: At, local: &str, first: bool) -> Ret<At> {
        let before = match first {
            true => self.kids(parent).first().copied(),
            false => None,
        };
        let doc = self.doc_mut(parent);
        let n = doc.new_element((XS, local))?;
        match before {
            Some(b) => doc.insert_before(b.1, n)?,
            None => doc.append_child(parent.1, n)?,
        }
        Ok((parent.0, n))
    }

    /// Writes `ty` as a `simpleType` in `parent`.
    fn add_simple(&mut self, parent: At, ty: &Ty) -> Ret<At> {
        let t = self.add(parent, "simpleType", true)?;
        if let Ty::List(item) = ty {
            let list = self.add(t, "list", false)?;
            match item.builtin_name() {
                Some(b) => {
                    let b = self.xs(list, b);
                    self.set_attr(list, "itemType", Some(&b))?;
                }
                None => {
                    self.add_simple(list, item)?;
                }
            }
            return Ok(t);
        }
        let r = self.add(t, "restriction", false)?;
        let mut facets: Vec<(&str, String)> = Vec::new();
        let mut base = "integer";
        match ty {
            Ty::Int { min, max } => {
                facets.extend(min.map(|n| ("minInclusive", n.to_string())));
                facets.extend(max.map(|n| ("maxInclusive", n.to_string())));
            }
            Ty::Enum { values, ints } => {
                if !ints {
                    base = "string";
                }
                facets.extend(values.iter().map(|v| ("enumeration", v.clone())));
            }
            _ => return Err(value_err("not a simple type")),
        }
        let base = self.xs(r, base);
        self.set_attr(r, "base", Some(&base))?;
        for (facet, v) in facets {
            let f = self.add(r, facet, false)?;
            self.set_attr(f, "value", Some(&v))?;
        }
        Ok(t)
    }

    /// Gives an inline `simpleType` a name at the top level, and returns the
    /// name as `at`'s document writes it.
    fn name_simple(&mut self, t: At, hint: &str) -> Ret<String> {
        let schema = self
            .schema_elem(t.0)
            .ok_or_else(|| value_err("the schema has no root"))?;
        let uri = self.target(t.0);
        let mut name = format!("{hint}Type");
        let mut n = 1;
        while ["simpleType", "complexType"]
            .iter()
            .any(|k| self.global(k, &(uri.clone(), name.clone())).is_some())
        {
            n += 1;
            name = format!("{hint}Type{n}");
        }
        let prefix = match uri.as_str() {
            "" if self.doc(schema).search_ns(schema.1, None).is_none() => None,
            "" => {
                return Err(value_err(
                    "the schema's default namespace hides its own names",
                ))
            }
            uri => match self.doc(schema).search_ns_by_href(schema.1, uri) {
                Some(p) => p.map(String::from),
                None => {
                    self.doc_mut(schema)
                        .declare_ns(schema.1, Some("tns"), uri)?;
                    Some("tns".into())
                }
            },
        };
        self.doc_mut(t).unlink(t.1);
        self.doc_mut(t).append_child(schema.1, t.1)?;
        self.set_attr(t, "name", Some(&name))?;
        Ok(match prefix {
            Some(p) => format!("{p}:{name}"),
            None => name,
        })
    }

    /// A type name to use as a `base`, declaring the type when it has none.
    fn base_name(&mut self, near: At, ty: &Ty, hint: &str) -> Ret<String> {
        if let Some(b) = ty.builtin_name() {
            return Ok(self.xs(near, b));
        }
        let schema = self
            .schema_elem(near.0)
            .ok_or_else(|| value_err("the schema has no root"))?;
        let t = self.add_simple(schema, ty)?;
        self.name_simple(t, hint)
    }

    /// Gives an attribute, or an element without a complex type, a simple one.
    fn set_simple(&mut self, decl: At, ty: &Ty) -> Ret<()> {
        if let Some(old) = self.kid(decl, &["simpleType"]) {
            self.doc_mut(old).remove(old.1);
        }
        match ty.builtin_name() {
            Some(b) => {
                let b = self.xs(decl, b);
                self.set_attr(decl, "type", Some(&b))
            }
            None => {
                self.set_attr(decl, "type", None)?;
                self.add_simple(decl, ty).map(|_| ())
            }
        }
    }

    pub fn set_ty(&mut self, decl: At, ty: &Ty) -> Ret<()> {
        if self.kind(decl) == "attribute" {
            if *ty == Ty::Empty {
                return Err(value_err("an attribute always has a value"));
            }
            if self.attr(decl, "ref").is_some() {
                return Err(value_err("the attribute is declared outside this schema"));
            }
            return self.set_simple(decl, ty);
        }
        let Some(ct) = self.complex(decl) else {
            if *ty != Ty::Empty {
                return self.set_simple(decl, ty);
            }
            self.set_attr(decl, "type", None)?;
            if let Some(old) = self.kid(decl, &["simpleType"]) {
                self.doc_mut(old).remove(old.1);
            }
            return self.add(decl, "complexType", true).map(|_| ());
        };
        let hint = self.name(decl).1;
        if let Some(c) = self.kid(ct, &["simpleContent"]) {
            let Some(d) = self.kid(c, &["extension"]) else {
                return Err(value_err("the type restricts another: change that one"));
            };
            if *ty == Ty::Empty {
                return Err(value_err("an element with typed text cannot lose it"));
            }
            let base = self.base_name(d, ty, &hint)?;
            return self.set_attr(d, "base", Some(&base));
        }
        let bare = self.children(decl).is_empty() && self.kid(ct, &["complexContent"]).is_none();
        match ty {
            Ty::Empty => self.set_attr(ct, "mixed", None),
            Ty::Kind(PyKind::Str) if !bare => self.set_attr(ct, "mixed", Some("true")),
            _ if !bare => Err(value_err(
                "an element with children has text of type str or None",
            )),
            ty => {
                // Attributes only: they move into the new simple content.
                let attrs: Vec<At> = self.kids(ct);
                let base = self.base_name(ct, ty, &hint)?;
                self.set_attr(ct, "mixed", None)?;
                self.simple_content(ct, &base, attrs).map(|_| ())
            }
        }
    }

    fn simple_content(&mut self, ct: At, base: &str, attrs: Vec<At>) -> Ret<At> {
        let c = self.add(ct, "simpleContent", true)?;
        let d = self.add(c, "extension", false)?;
        self.set_attr(d, "base", Some(base))?;
        for a in attrs {
            match self.kind(a) {
                "attribute" | "attributeGroup" | "anyAttribute" => {
                    self.doc_mut(d).append_child(d.1, a.1)?;
                }
                _ => self.doc_mut(a).remove(a.1),
            }
        }
        Ok(d)
    }

    /// Declares an optional attribute in no namespace.
    pub fn add_attr(&mut self, elem: At, name: &str, ty: &Ty) -> Ret<()> {
        if *ty == Ty::Empty {
            return Err(value_err("an attribute always has a value"));
        }
        let holder = match self.complex(elem) {
            Some(ct) => match self.kid(ct, &["simpleContent", "complexContent"]) {
                Some(c) => self
                    .kid(c, &["extension", "restriction"])
                    .ok_or_else(|| value_err("the type has no content"))?,
                None => ct,
            },
            None => {
                // `<note>text</note>` gains its first attribute.
                let hint = self.name(elem).1;
                let base = match (self.attr(elem, "type"), self.kid(elem, &["simpleType"])) {
                    (Some(t), _) => t,
                    (None, Some(t)) => self.name_simple(t, &hint)?,
                    (None, None) => self.xs(elem, "string"),
                };
                self.set_attr(elem, "type", None)?;
                let ct = self.add(elem, "complexType", true)?;
                self.simple_content(ct, &base, Vec::new())?
            }
        };
        // `anyAttribute` stays last.
        let a = self.add(holder, "attribute", false)?;
        if let Some(any) = self.kid(holder, &["anyAttribute"]) {
            self.doc_mut(a).insert_before(any.1, a.1)?;
        }
        self.set_attr(a, "name", Some(name))?;
        self.set_simple(a, ty)
    }

    pub fn remove(&mut self, at: At) {
        self.doc_mut(at).remove(at.1);
    }

    pub fn required(&self, use_: At) -> bool {
        match self.kind(use_) {
            "attribute" => self.attr(use_, "use").as_deref() == Some("required"),
            _ => self.attr(use_, "minOccurs").as_deref() != Some("0"),
        }
    }

    pub fn set_required(&mut self, use_: At, on: bool) -> Ret<()> {
        match self.kind(use_) {
            "attribute" => self.set_attr(use_, "use", on.then_some("required")),
            _ => self.set_attr(use_, "minOccurs", (!on).then_some("0")),
        }
    }

    pub fn repeats(&self, particle: At) -> bool {
        !matches!(
            self.attr(particle, "maxOccurs").as_deref(),
            None | Some("1")
        )
    }

    pub fn set_repeats(&mut self, particle: At, on: bool) -> Ret<()> {
        self.set_attr(particle, "maxOccurs", on.then_some("unbounded"))
    }
}
