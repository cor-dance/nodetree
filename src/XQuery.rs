use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;

use exege::xdm::{DocSet, Item, Node};
use exege::xquery::{Query, QueryOptions};

use crate::ffi::{arity, callbacks, type_err, value_err, NodetreeTypeDef, NodetreeVal, Ret};
use crate::node::{hash_cb, node_val, same_cb, Tree, TreeRef};
use crate::value::{self, split, Bindings};

static XQUERY_TYPE_DOC: &[u8] = b"\
XQuery(source, **bindings)\n\
\n\
An XQuery, compiled once. It is a key for a Document, as an XPath is, and\n\
can also build new elements:\n\
\n\
    >>> from nodetree import Document, XQuery\n\
    >>> doc = Document('<shop><book price=\"9\">Emma</book><book price=\"5\">Dune</book></shop>')\n\
    >>> cheap = XQuery('''\n\
    ...     for $b in //book\n\
    ...     where number($b/@price) < $limit\n\
    ...     return <li>{string($b)}</li>\n\
    ... ''')\n\
    >>> doc[cheap(limit=6)]\n\
    (<li>Dune</li>,)\n\
\n\
Nodes it selects are the document's own. Nodes it builds are new, and have\n\
no parent yet:\n\
\n\
    >>> menu = Document('<ul/>')\n\
    >>> for li in doc[cheap(limit=10)]:\n\
    ...     menu.root.append(li)\n\
    >>> menu\n\
    <ul><li>Emma</li><li>Dune</li></ul>\n\
\n\
Keywords bind prefixes and variables, as for XPath.\n\0";

/// What an `XQuery` object points to.
pub struct XQuery {
    source: Rc<str>,
    query: Query,
    constructs: bool,
    names: Bindings,
}

/// The query with its keywords declared.
///
/// `exege` 0.2 takes neither prefixes nor undeclared variables from its
/// caller, so they are written in front of the source, after a version
/// declaration (XQuery 3.1 §4.1).
fn with_prolog(source: &str, names: &Bindings) -> String {
    let start = source.trim_start();
    let at = match start.starts_with("xquery version") {
        true => source.find(';').map_or(0, |i| i + 1),
        false => 0,
    };
    let (version, rest) = source.split_at(at);
    let mut out = String::from(version);
    for (prefix, uri) in &names.namespaces {
        // `exege` 0.2 does not read `&amp;` here, so `&` is written as it is.
        let uri = uri.replace('"', "\"\"");
        out += &match prefix.as_str() {
            "xmlns" => format!("declare default element namespace \"{uri}\"; "),
            p => format!("declare namespace {p} = \"{uri}\"; "),
        };
    }
    for (name, _) in &names.vars {
        let name = name.as_name();
        let name = name.local_name();
        if !declares(rest, name) {
            out += &format!("declare variable ${name} external; ");
        }
    }
    out + rest
}

/// Whether the source declares the variable itself.
fn declares(source: &str, name: &str) -> bool {
    source.split("declare variable").skip(1).any(|d| {
        let d = d.trim_start().strip_prefix('$').unwrap_or("");
        d.strip_prefix(name).is_some_and(|after| {
            !after.starts_with(|c: char| c.is_alphanumeric() || "_-.:".contains(c))
        })
    })
}

/// Whether the query returns nodes it builds.
///
/// `exege` 0.2 gives a node a query builds the same `DocId` as the source
/// document's, so the two cannot be told apart by looking at one. A built
/// node kept in a variable, or returned from a function, is then read from
/// the source document: a query gets some other node without an error.
///
/// Until that is fixed, the compiled query is checked for those forms, and
/// they are refused. The query's structure is only published through `Debug`.
///
/// | Built node | |
/// |---|---|
/// | an element returned, or inside one that is | taken |
/// | in `let`, `for`, `declare variable`, a function, an attribute value | refused |
/// | a comment, processing instruction, text or attribute on its own | refused |
/// | returned beside selected nodes | refused |
fn constructs(text: &str) -> Ret<bool> {
    let mut chars = text.char_indices().peekable();
    // The word before each open bracket.
    let mut open: Vec<&str> = Vec::new();
    let mut word = "";
    let (mut built, mut selected) = (false, false);
    while let Some((i, c)) = chars.next() {
        match c {
            '"' | '\'' => {
                while let Some((_, q)) = chars.next() {
                    match q {
                        '\\' => drop(chars.next()),
                        q if q == c => break,
                        _ => {}
                    }
                }
                word = "";
            }
            '(' | '[' | '{' => {
                let inside = |w: &str| open.contains(&w);
                let element = matches!(word, "DirectElement" | "ComputedElement");
                let other = word.starts_with("Computed") && !element;
                if inside("XPath") {
                } else if element || other {
                    let kept = ["vars", "functions", "clauses", "attrs"]
                        .iter()
                        .any(|w| inside(w));
                    let nested = inside("DirectElement") || inside("ComputedElement");
                    if kept || (other && !nested) {
                        return Err(value_err(
                            "XQuery: a node can be built in the result or inside an element \
                             there, but not in a variable, function or attribute, or as a \
                             comment, text or attribute on its own",
                        ));
                    }
                    built = true;
                } else if word == "XPath" {
                    let in_result = !["vars", "functions", "clauses"].iter().any(|w| inside(w));
                    let nested = inside("DirectElement") || inside("ComputedElement");
                    selected |= in_result && !nested;
                }
                open.push(word);
                word = "";
            }
            ')' | ']' | '}' => {
                open.pop();
                word = "";
            }
            c if c.is_alphanumeric() || c == '_' => {
                let mut end = i + c.len_utf8();
                while let Some(&(j, n)) = chars.peek() {
                    if !(n.is_alphanumeric() || n == '_') {
                        break;
                    }
                    end = j + n.len_utf8();
                    chars.next();
                }
                word = &text[i..end];
            }
            // `field: [` and `Name {` keep the word.
            ':' | ' ' => {}
            _ => word = "",
        }
    }
    if built && selected {
        return Err(value_err(
            "XQuery: a result cannot mix built nodes with other values",
        ));
    }
    Ok(built)
}

impl XQuery {
    fn compile(source: Rc<str>, names: Bindings) -> Ret<NodetreeVal> {
        let query = Query::compile(&with_prolog(&source, &names))?;
        let debug = format!("{query:?}");
        // The prefixes in scope come first there. `exege` 0.2 does not add
        // those an element constructor declares.
        let (scope, _) = debug
            .split_once("], default_element_ns")
            .unwrap_or((&debug, ""));
        for p in value::prefixes(&debug) {
            if !scope.contains(&format!("(\"{p}\", \"")) {
                return Err(value::unbound(&p));
            }
        }
        let x = Box::new(XQuery {
            constructs: constructs(&debug)?,
            source,
            query,
            names,
        });
        Ok(NodetreeVal::obj(Box::into_raw(x).cast(), &TYPE_DEF))
    }
}

/// `doc[xquery]`, or `None` when the key is something else.
pub(crate) fn select(tree: &TreeRef, key: &NodetreeVal) -> Ret<Option<NodetreeVal>> {
    // SAFETY: `TYPE_DEF` keeps an `XQuery` behind its handles.
    let Some(x) = (unsafe { key.as_obj::<XQuery>(&TYPE_DEF) }) else {
        return Ok(None);
    };
    let t = tree.borrow();
    let mut options = QueryOptions::new();
    for (name, val) in &x.names.vars {
        options = options.with_var(name.clone(), val.clone());
    }
    let seq = x.query.evaluate_with(t.doc(), &options)?;
    if !x.constructs {
        let docs = DocSet::from_doc(t.doc());
        return value::items(tree, &docs, &seq).map(|v| Some(NodetreeVal::tuple(v)));
    }
    // The ids are those of the output document, which only the second
    // evaluation returns. Queries have no side effects, so both are equal.
    let mut built = x.query.evaluate_to_doc(t.doc(), &options)?;
    let ids: Vec<_> = seq
        .iter()
        .map(|item| match item {
            Item::Node(Node::Dom { id, .. }) if built.contains(*id) => Ok(*id),
            _ => Err(value_err("XQuery: the result is not a built node")),
        })
        .collect::<Ret<_>>()?;
    for &id in &ids {
        built.unlink(id);
    }
    let built = Tree::from_doc(built);
    let vals = ids.into_iter().map(|id| node_val(&built, id)).collect();
    Ok(Some(NodetreeVal::tuple(vals)))
}

unsafe fn new(args: &[NodetreeVal]) -> Ret {
    let (args, kwargs) = split(args);
    arity(args, 1, 1, "XQuery() requires 1 string argument")?;
    let source = args[0]
        .as_utf8()
        .ok_or_else(|| type_err("XQuery() expects a str"))?;
    let mut names = Bindings::default();
    names.bind(kwargs)?;
    XQuery::compile(source.into(), names)
}

unsafe fn call(x: &XQuery, args: &[NodetreeVal]) -> Ret {
    let (args, kwargs) = split(args);
    arity(args, 0, 0, "bind names with keywords, as in xquery(id=7)")?;
    let mut names = x.names.clone();
    names.bind(kwargs)?;
    XQuery::compile(Rc::clone(&x.source), names)
}

fn to_str(x: &XQuery) -> Ret {
    Ok(NodetreeVal::string(String::from(&*x.source)))
}

fn repr(x: &XQuery) -> Ret {
    Ok(value::repr("XQuery", &x.source))
}

unsafe fn free(x: *mut XQuery) {
    drop(Box::from_raw(x));
}

callbacks! { XQuery;
    new new_cb = new;
    free free_cb = free;
    method call_cb = call;
    get str_cb = to_str;
    get repr_cb = repr;
}

/// Type descriptor for `nodetree.XQuery`.
pub static TYPE_DEF: NodetreeTypeDef = NodetreeTypeDef {
    new_fn: Some(new_cb),
    free_fn: Some(free_cb),
    call_fn: Some(call_cb),
    str_fn: Some(str_cb),
    repr_fn: Some(repr_cb),
    var_kwargs: true,
    eq_fn: Some(same_cb),
    hash_fn: Some(hash_cb),
    ..NodetreeTypeDef::new(b"XQuery\0", b"nodetree.XQuery\0", XQUERY_TYPE_DOC)
};
