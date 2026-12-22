use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use crate::ffi::{
    callbacks, index_err, key_err, type_err, value_err, NodetreePropDef, NodetreeTypeDef,
    NodetreeVal, NodetreeValTag, Ret,
};
use crate::node::{clark, parse_name, subtree_xml};
use crate::xsd::{At, Child, SchemaDocs, Ty};
use crate::Schema::SchemaRef;

static DECL_TYPE_DOC: &[u8] = b"\
Declaration\n\
\n\
An element or attribute of a Schema. It is laid out as an Element is: an\n\
int finds a child, a str an attribute, and iterating gives the children.\n\
\n\
    >>> from nodetree import Document, Schema\n\
    >>> schema = Schema()\n\
    >>> schema.learn(Document('<log level=\"3\"><entry at=\"09:30:00\">up</entry></log>'))\n\
    >>> log = schema.root\n\
    >>> log[0]\n\
    <Declaration entry>\n\
    >>> log[0]['at'].type\n\
    <class 'datetime.time'>\n\
\n\
Assign a type to declare an attribute, and delete it to forget it:\n\
\n\
    >>> log['host'] = str\n\
    >>> del log['level']\n\
    >>> 'host' in log, 'level' in log\n\
    (True, False)\n\
\n\
Changes are made in the schema itself, wherever the declaration was found.\n\
str(declaration) is its XSD.\n\0";

static NAME_DOC: &[u8] = b"\
Declaration.name\n\
\n\
The name, '{uri}name' when it is in a namespace.\n\
\n\
    >>> import nodetree\n\
    >>> schema = nodetree.Schema()\n\
    >>> schema.learn(nodetree.Document('<a xmlns=\"urn:a\"/>'))\n\
    >>> schema.root.name\n\
    '{urn:a}a'\n\0";

static TYPE_DOC: &[u8] = b"\
Declaration.type\n\
\n\
The type of the attribute's value, or of the element's text:\n\
\n\
None                 no text\n\
str, int, float, bool, bytes, Decimal, datetime, date, time\n\
range(0, 256)        an integer in that range\n\
('red', 'green')     one of those values\n\
[int]                a list of values separated by spaces\n\
\n\
    >>> import nodetree\n\
    >>> schema = nodetree.Schema()\n\
    >>> schema.learn(nodetree.Document('<led pin=\"4\">red</led>'))\n\
    >>> led = schema.root\n\
    >>> led.type = ('red', 'green')\n\
    >>> led['pin'].type = range(0, 40)\n\
    >>> led.type, led['pin'].type\n\
    (('red', 'green'), range(0, 40))\n\
    >>> nodetree.Document('<led pin=\"99\">red</led>') in schema\n\
    False\n\0";

static REQUIRED_DOC: &[u8] = b"\
Declaration.required\n\
\n\
Whether it is always there. None when the declaration was found by\n\
name, since that depends on the parent.\n\
\n\
    >>> import nodetree\n\
    >>> schema = nodetree.Schema()\n\
    >>> schema.learn(nodetree.Document('<a><b/></a>'))\n\
    >>> schema.root[0].required = False\n\
    >>> nodetree.Document('<a/>') in schema\n\
    True\n\0";

static REPEATS_DOC: &[u8] = b"\
Declaration.repeats\n\
\n\
Whether the element can be there more than once. None when the declaration\n\
was found by name, since that depends on the parent.\n\
\n\
    >>> import nodetree\n\
    >>> schema = nodetree.Schema()\n\
    >>> schema.learn(nodetree.Document('<a><b/></a>'))\n\
    >>> schema.root[0].repeats = True\n\
    >>> nodetree.Document('<a><b/><b/></a>') in schema\n\
    True\n\0";

static DEFAULT_DOC: &[u8] = b"\
Declaration.default\n\
\n\
The default or fixed value the schema gives, or None. Documents are not\n\
changed to include it.\n\
\n\
    >>> import nodetree\n\
    >>> xsd = '''<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\">\n\
    ...     <xs:element name=\"a\"><xs:complexType>\n\
    ...       <xs:attribute name=\"unit\" type=\"xs:string\" default=\"mm\"/>\n\
    ...     </xs:complexType></xs:element></xs:schema>'''\n\
    >>> nodetree.Schema(xsd).root['unit'].default\n\
    'mm'\n\0";

/// Where a declaration is used.
#[derive(Clone, Copy)]
enum Use {
    /// Found by name, or the root.
    Global,
    Child(Child),
    /// The node in the element's type that names the attribute.
    Attribute(At),
}

/// What a `Declaration` object points to.
pub struct Declaration {
    schema: SchemaRef,
    decl: At,
    used: Use,
    epoch: u32,
}

/// `items[i]`, counting from the end when `i` is negative.
pub(crate) fn index<T: Copy>(items: &[T], i: isize) -> Option<T> {
    let i = match i < 0 {
        true => items.len().checked_sub(i.unsigned_abs())?,
        false => i as usize,
    };
    items.get(i).copied()
}

fn val(schema: &SchemaRef, decl: At, used: Use) -> NodetreeVal {
    let epoch = schema.borrow().epoch();
    let d = Declaration {
        schema: Rc::clone(schema),
        decl,
        used,
        epoch,
    };
    NodetreeVal::obj(Box::into_raw(Box::new(d)).cast(), &TYPE_DEF)
}

/// The declaration of an element found by name.
pub(crate) fn element(schema: &SchemaRef, decl: At) -> NodetreeVal {
    val(schema, decl, Use::Global)
}

impl Declaration {
    /// Runs `f` on the schema, if the declaration is still in it.
    fn read<R>(&self, f: impl FnOnce(&SchemaDocs) -> Ret<R>) -> Ret<R> {
        let mut s = self.schema.borrow_mut();
        s.docs()?;
        self.check(s.epoch(), s.docs()?)?;
        f(s.docs()?)
    }

    fn edit(&self, f: impl FnOnce(&mut SchemaDocs) -> Ret<()>) -> Ret<()> {
        self.read(|_| Ok(()))?;
        f(self.schema.borrow_mut().edit())
    }

    fn check(&self, epoch: u32, docs: &SchemaDocs) -> Ret<()> {
        let used = match self.used {
            Use::Global => self.decl,
            Use::Child(c) => c.particle,
            Use::Attribute(a) => a,
        };
        let live = |at: At| docs.doc(at).contains(at.1);
        if epoch != self.epoch || !live(self.decl) || !live(used) {
            return Err(value_err(
                "the declaration is no longer in the schema: look it up again",
            ));
        }
        Ok(())
    }

    fn is_attribute(&self) -> bool {
        matches!(self.used, Use::Attribute(_))
    }

    /// The attribute a key names, as `(declaration, use)`.
    unsafe fn attribute(&self, key: &NodetreeVal) -> Ret<Option<(At, At)>> {
        let name = parse_name(key.as_utf8().unwrap_or(""))?;
        let name = clark(name);
        self.read(|docs| {
            Ok(docs
                .attributes(self.decl)
                .into_iter()
                .find(|&a| docs.clark(a) == name)
                .map(|a| (docs.attr_decl(a), a)))
        })
    }

    fn children(&self) -> Ret<Vec<Child>> {
        if self.is_attribute() {
            return Ok(Vec::new());
        }
        self.read(|docs| Ok(docs.children(self.decl)))
    }
}

unsafe fn getitem(d: &Declaration, key: &NodetreeVal) -> Ret {
    match key.tag {
        NodetreeValTag::Int => {
            let child = index(&d.children()?, key.int_val)
                .ok_or_else(|| index_err("child index out of range"))?;
            Ok(val(&d.schema, child.decl, Use::Child(child)))
        }
        NodetreeValTag::Str | NodetreeValTag::Bytes => {
            let (decl, used) = d
                .attribute(key)?
                .ok_or_else(|| key_err(String::from(key.as_utf8().unwrap_or(""))))?;
            Ok(val(&d.schema, decl, Use::Attribute(used)))
        }
        _ => Err(type_err("Declaration indices must be int or str")),
    }
}

unsafe fn setitem(d: &Declaration, key: &NodetreeVal, ty: Option<&NodetreeVal>) -> Ret<()> {
    if d.is_attribute() {
        return Err(type_err("an attribute has no attributes or children"));
    }
    if key.tag == NodetreeValTag::Int {
        if ty.is_some() {
            return Err(type_err("set the child's .type instead"));
        }
        let child = index(&d.children()?, key.int_val)
            .ok_or_else(|| index_err("child index out of range"))?;
        return d.edit(|docs| {
            docs.remove(child.particle);
            Ok(())
        });
    }
    let name = key
        .as_utf8()
        .ok_or_else(|| type_err("Declaration indices must be int or str"))?;
    let found = d.attribute(key)?;
    match (ty, found) {
        (None, None) => Err(key_err(String::from(name))),
        (None, Some((_, used))) => d.edit(|docs| {
            docs.remove(used);
            Ok(())
        }),
        (Some(ty), found) => {
            let ty = Ty::from_val(ty)?;
            match found {
                Some((decl, _)) => d.edit(|docs| docs.set_ty(decl, &ty)),
                None if parse_name(name)?.uri().is_empty() => {
                    d.edit(|docs| docs.add_attr(d.decl, name, &ty))
                }
                None => Err(value_err(
                    "a new attribute in a namespace has to be declared in the XSD",
                )),
            }
        }
    }
}

unsafe fn contains(d: &Declaration, key: &NodetreeVal) -> Ret {
    if key.as_utf8().is_none() {
        return Err(type_err("a Declaration contains attribute names"));
    }
    Ok(NodetreeVal::bool(
        !d.is_attribute() && d.attribute(key)?.is_some(),
    ))
}

unsafe extern "C" fn len_cb(handle: *const core::ffi::c_void) -> isize {
    let d = &*handle.cast::<Declaration>();
    d.children().map_or(0, |c| c.len() as isize)
}

fn name(d: &Declaration) -> Ret {
    let at = match d.used {
        Use::Attribute(a) => a,
        _ => d.decl,
    };
    d.read(|docs| Ok(NodetreeVal::string(docs.clark(at))))
}

fn ty(d: &Declaration) -> Ret {
    d.read(|docs| Ok(docs.ty(d.decl).to_val()))
}

unsafe fn set_ty(d: &Declaration, val: Option<&NodetreeVal>) -> Ret<()> {
    let val = val.ok_or_else(|| type_err("cannot delete type property"))?;
    let ty = Ty::from_val(val)?;
    d.edit(|docs| docs.set_ty(d.decl, &ty))
}

fn required(d: &Declaration) -> Ret {
    d.read(|docs| {
        Ok(match d.used {
            Use::Global => NodetreeVal::none(),
            Use::Child(c) => NodetreeVal::bool(!c.optional && docs.required(c.particle)),
            Use::Attribute(a) => NodetreeVal::bool(docs.required(a)),
        })
    })
}

fn bool_arg(val: Option<&NodetreeVal>) -> Ret<bool> {
    match val {
        Some(v) if v.tag == NodetreeValTag::Bool => Ok(v.int_val != 0),
        _ => Err(type_err("expected True or False")),
    }
}

const BY_NAME: &str = "find the declaration through its parent to change this";

fn set_required(d: &Declaration, val: Option<&NodetreeVal>) -> Ret<()> {
    let on = bool_arg(val)?;
    match d.used {
        Use::Global => Err(value_err(BY_NAME)),
        Use::Child(c) if c.optional && on => Err(value_err(
            "the element is in a group that is optional, or is one of a choice",
        )),
        Use::Child(c) => d.edit(|docs| docs.set_required(c.particle, on)),
        Use::Attribute(a) => d.edit(|docs| docs.set_required(a, on)),
    }
}

fn repeats(d: &Declaration) -> Ret {
    d.read(|docs| {
        Ok(match d.used {
            Use::Global => NodetreeVal::none(),
            Use::Child(c) => NodetreeVal::bool(c.repeats || docs.repeats(c.particle)),
            Use::Attribute(_) => NodetreeVal::bool(false),
        })
    })
}

fn set_repeats(d: &Declaration, val: Option<&NodetreeVal>) -> Ret<()> {
    let on = bool_arg(val)?;
    match d.used {
        Use::Global => Err(value_err(BY_NAME)),
        Use::Child(c) if c.repeats && !on => {
            Err(value_err("the element is in a group that repeats"))
        }
        Use::Child(c) => d.edit(|docs| docs.set_repeats(c.particle, on)),
        Use::Attribute(_) => Err(value_err("an attribute is there at most once")),
    }
}

fn default(d: &Declaration) -> Ret {
    let used = match d.used {
        Use::Attribute(a) => a,
        _ => d.decl,
    };
    d.read(|docs| {
        let found = [used, d.decl]
            .into_iter()
            .flat_map(|at| ["default", "fixed"].map(|a| docs.attr(at, a)))
            .flatten()
            .next();
        Ok(found.map_or_else(NodetreeVal::none, NodetreeVal::string))
    })
}

fn to_str(d: &Declaration) -> Ret {
    d.read(|docs| {
        Ok(NodetreeVal::string(subtree_xml(
            docs.doc(d.decl),
            d.decl.1,
        )?))
    })
}

fn repr(d: &Declaration) -> Ret {
    let at = match d.used {
        Use::Attribute(a) => a,
        _ => d.decl,
    };
    let at_sign = if d.is_attribute() { "@" } else { "" };
    d.read(|docs| {
        let name = docs.clark(at);
        Ok(NodetreeVal::string(format!(
            "<Declaration {at_sign}{name}>"
        )))
    })
}

unsafe fn free(d: *mut Declaration) {
    drop(Box::from_raw(d));
}

/// Two objects are equal when they stand for the same declaration.
unsafe extern "C" fn eq_cb(a: *const core::ffi::c_void, b: *const core::ffi::c_void) -> bool {
    let (a, b) = (&*a.cast::<Declaration>(), &*b.cast::<Declaration>());
    Rc::ptr_eq(&a.schema, &b.schema) && a.decl == b.decl && a.epoch == b.epoch
}

unsafe extern "C" fn hash_cb(d: *const core::ffi::c_void) -> usize {
    let d = &*d.cast::<Declaration>();
    Rc::as_ptr(&d.schema) as usize >> 4
}

callbacks! { Declaration;
    free free_cb = free;
    get str_cb = to_str;
    get repr_cb = repr;
    item contains_cb = contains;
    item getitem_cb = getitem;
    setitem setitem_cb = setitem;
    get default_cb = default;
    get name_cb = name;
    get repeats_cb = repeats;
    set set_repeats_cb = set_repeats;
    get required_cb = required;
    set set_required_cb = set_required;
    get type_cb = ty;
    set set_type_cb = set_ty;
}

static PROPS: &[NodetreePropDef] = &[
    NodetreePropDef::new(b"default\0", DEFAULT_DOC, default_cb, None),
    NodetreePropDef::new(b"name\0", NAME_DOC, name_cb, None),
    NodetreePropDef::new(b"repeats\0", REPEATS_DOC, repeats_cb, Some(set_repeats_cb)),
    NodetreePropDef::new(
        b"required\0",
        REQUIRED_DOC,
        required_cb,
        Some(set_required_cb),
    ),
    NodetreePropDef::new(b"type\0", TYPE_DOC, type_cb, Some(set_type_cb)),
    NodetreePropDef::SENTINEL,
];

/// Type descriptor for `nodetree.Declaration`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    free_fn: Some(free_cb),
    str_fn: Some(str_cb),
    repr_fn: Some(repr_cb),
    len_fn: Some(len_cb),
    contains_fn: Some(contains_cb),
    getitem_fn: Some(getitem_cb),
    setitem_fn: Some(setitem_cb),
    props: PROPS.as_ptr(),
    eq_fn: Some(eq_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(b"Declaration\0", b"nodetree.Declaration\0", DECL_TYPE_DOC)
};
