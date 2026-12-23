use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;

use exege::xdm::{DocId, DocSet, Node};
use exege::xslt::{CompileOptions, MemoryResolver, Stylesheet, TransformOptions};
use exi::dom::Document;

use crate::ffi::{
    arity, callbacks, type_err, value_err, NodetreeKwName, NodetreeTypeDef, NodetreeVal, Ret,
};
use crate::node::{hash_cb, same_cb, source, with_document};
use crate::value::{split, Bindings};

static XSLT_TYPE_DOC: &[u8] = b"\
XSLT(stylesheet, imports=None)\n\
\n\
A stylesheet, as a function from one Document to another. The stylesheet\n\
is XML text, a stream or a Document.\n\
\n\
    >>> from nodetree import Document, XSLT\n\
    >>> to_list = XSLT('''\n\
    ...     <xsl:stylesheet version=\"3.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n\
    ...       <xsl:param name=\"kind\" select=\"'plain'\"/>\n\
    ...       <xsl:template match=\"/shop\">\n\
    ...         <ul class=\"{$kind}\"><xsl:apply-templates/></ul>\n\
    ...       </xsl:template>\n\
    ...       <xsl:template match=\"book\"><li><xsl:value-of select=\".\"/></li></xsl:template>\n\
    ...     </xsl:stylesheet>''')\n\
    >>> shop = Document('<shop><book>Emma</book><book>Dune</book></shop>')\n\
    >>> to_list(shop)\n\
    <ul class=\"plain\"><li>Emma</li><li>Dune</li></ul>\n\
\n\
Keywords set the stylesheet's parameters:\n\
\n\
    >>> to_list(shop, kind='fancy').root['class']\n\
    'fancy'\n\
\n\
The source is not changed. An Element is transformed as a document of its\n\
own. Text, JSON and adaptive output return a serialized str.\n\
\n\
    >>> counts = XSLT('''\n\
    ...     <xsl:stylesheet version=\"3.0\" xmlns:xsl=\"http://www.w3.org/1999/XSL/Transform\">\n\
    ...       <xsl:output method=\"json\"/>\n\
    ...       <xsl:template match=\"/\"><xsl:sequence select=\"[count(shop/book)]\"/></xsl:template>\n\
    ...     </xsl:stylesheet>''')\n\
    >>> counts(shop)\n\
    '[2]'\n\
\n\
imports holds the stylesheets that xsl:import and xsl:include name, as\n\
{'common.xsl': source}. Nothing is read from disk or the network.\n\0";

/// What an `XSLT` object points to.
pub struct Xslt {
    sheet: Stylesheet,
}

unsafe fn new(args: &[NodetreeVal]) -> Ret {
    let main = args
        .first()
        .filter(|a| !a.is_none())
        .ok_or_else(|| type_err("XSLT() requires a stylesheet"))?;
    let main = source(main)?;
    let mut imports: Vec<(&str, Document<'static>)> = Vec::new();
    if let Some(arg) = args.get(1).filter(|a| !a.is_none()) {
        let pairs = arg
            .as_pairs()
            .ok_or_else(|| type_err("imports must be a dict"))?;
        for (name, val) in pairs {
            imports.push((name, source(val)?));
        }
    }
    let mut resolver = MemoryResolver::new();
    for (name, doc) in &imports {
        resolver.add(name, doc);
    }
    let options = CompileOptions::new().with_resolver(&resolver);
    let sheet = Stylesheet::compile_with(&main, &options)?;
    let x = Box::new(Xslt { sheet });
    Ok(NodetreeVal::obj(Box::into_raw(x).cast(), &TYPE_DEF))
}

unsafe fn call(x: &Xslt, args: &[NodetreeVal]) -> Ret {
    let (args, kwargs) = split(args);
    arity(args, 1, 1, "call a stylesheet with one Document or Element")?;
    let mut params = Bindings::default();
    if let Some(pairs) = kwargs.and_then(|k| k.as_pairs()) {
        for (name, val) in pairs {
            params.bind_one(name, val)?;
        }
    }
    if let Some((name, _)) = params.namespaces.first() {
        return Err(type_err(format!(
            "stylesheet parameter '{name}' cannot be a Namespace"
        )));
    }
    let mut options = TransformOptions::new();
    for (name, val) in params.vars {
        options = options.with_param(name, val);
    }
    with_document(&args[0], |doc| {
        if matches!(
            x.sheet.output_properties().method(),
            "text" | "json" | "adaptive"
        ) {
            let docs = DocSet::from_doc(doc);
            let source = Node::dom(DocId(0), doc.document_node());
            let out = x
                .sheet
                .execute_as(&docs, Some(&source), &options, Some(false))?;
            if let Some(extra) = out.get(1) {
                return Err(secondary(extra.uri.as_deref().unwrap_or_default()));
            }
            return Ok(NodetreeVal::string(out[0].serialize(&docs)?));
        }
        let out = x.sheet.transform_full(doc, &options)?;
        if let Some((uri, _)) = out.secondary.first() {
            return Err(secondary(uri));
        }
        Ok(crate::Document::wrap(out.primary))
    })
}

/// `xsl:result-document` has no place in a function with one result.
fn secondary(uri: &str) -> crate::ffi::Fail {
    value_err(format!("the stylesheet writes a second document, '{uri}'"))
}

fn repr(x: &Xslt) -> Ret {
    Ok(NodetreeVal::string(format!(
        "<XSLT {} {} templates>",
        x.sheet.version(),
        x.sheet.template_count()
    )))
}

unsafe fn free(x: *mut Xslt) {
    drop(Box::from_raw(x));
}

callbacks! { Xslt;
    new new_cb = new;
    free free_cb = free;
    method call_cb = call;
    get repr_cb = repr;
}

static KEYWORDS: &[NodetreeKwName] = &[
    NodetreeKwName::from_bytes(b"stylesheet\0"),
    NodetreeKwName::from_bytes(b"imports\0"),
    NodetreeKwName::NULL,
];

/// Type descriptor for `nodetree.XSLT`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    accepts_stream: true,
    new_fn: Some(new_cb),
    free_fn: Some(free_cb),
    call_fn: Some(call_cb),
    str_fn: Some(repr_cb),
    new_kw_names: KEYWORDS.as_ptr(),
    var_kwargs: true,
    eq_fn: Some(same_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(b"XSLT\0", b"nodetree.XSLT\0", XSLT_TYPE_DOC)
};
