"""XPath, XQuery and XSLT over the live tree."""

from decimal import Decimal

import pytest
from nodetree import Comment, Document, Element, Namespace, XPath, XQuery, XSLT

PHRASE = "𐑓𐑳𐑒 𐑿"
SHOP = '<shop><book id="1"><t>Emma</t></book><book id="2"><t>Dune</t></book></shop>'
XSL = 'xmlns:xsl="http://www.w3.org/1999/XSL/Transform" version="3.0"'


@pytest.mark.parametrize(
    "source, expected",
    [
        ("1 + 1", (2,)),
        ("1.5", (Decimal("1.5"),)),
        ("1e0", (1.0,)),
        ("true()", (True,)),
        ("'a', 'b'", ("a", "b")),
        ("()", ()),
        ("99999999999999999999", (99999999999999999999,)),
        ("map{'a': 1, 'b': (1, 2), 'c': ()}", ({"a": 1, "b": (1, 2), "c": None},)),
        ("[1, [2]]", ([1, [2]],)),
        ("//@id", ("1", "2")),
        ("//t/text()", ("Emma", "Dune")),
    ],
)
def test_values(source, expected):
    result = Document(SHOP)[XPath(source)]
    assert result == expected
    assert [type(r) for r in result] == [type(e) for e in expected]


@pytest.mark.parametrize(
    "value", ["x", PHRASE, 7, 10**25, 1.5, True, Decimal("1E+3"), Decimal("0.10"), b"\0\xff"]
)
def test_variables_round_trip(value):
    assert Document("<a/>")[XPath("$v", v=value)] == (value,)


def test_sequences_as_variables():
    doc = Document(SHOP)
    assert doc[XPath("count($v)", v=(1, 2, 3))] == (3,)
    assert doc[XPath("empty($v)", v=None)] == (True,)
    assert len(doc[XPath("//book[@id = $ids]", ids=("1", "2"))]) == 2
    with pytest.raises(TypeError):
        XPath("$v", v=doc.root)


def test_variables_are_not_source():
    """A value cannot change the expression it is used in."""
    doc = Document(SHOP)
    assert doc[XPath("//book[t = $t]", t="' or '1'='1")] == ()


def test_result_nodes_are_live():
    doc = Document(SHOP)
    (book,) = doc[XPath("//book[2]")]
    assert book == doc.root[1]
    book.append(Comment("new"))
    assert doc[XPath("//comment()")] == (book[1],)
    assert doc[XPath("/")] == (doc,)


def test_element_is_the_context():
    doc = Document(SHOP)
    second = doc.root[1]
    assert second[XPath("t/text()")] == ("Dune",)
    assert second[XPath("count(//book)")] == (2,)
    second = doc.root.pop(1)
    assert second[XPath("string(t)")] == ("Dune",)


def test_namespaces():
    b = Namespace("urn:b")
    doc = Document('<x:a xmlns:x="urn:b"><x:c/></x:a>')
    assert doc[XPath("//q:c", q=b)] == (doc.root[0],)
    assert doc[XPath("//c", xmlns=b)] == (doc.root[0],)
    for source in ("//q:c", "//@q:c", "//q:*", "//c[q:x]"):
        with pytest.raises(ValueError, match="unbound prefix 'q'"):
            doc[XPath(source)]
        with pytest.raises(ValueError, match="unbound prefix 'q'"):
            XQuery(source)
    assert doc[XPath("'//q:c'")] == doc[XQuery("'//q:c'")] == ("//q:c",)
    (built,) = doc[XQuery("<q:o xmlns:q='urn:b'>{//q:c}</q:o>")]
    assert built.name == b["o"] and built[0].name == b["c"]


def test_call_rebinds_a_copy():
    doc = Document(SHOP)
    query = XPath("string(//book[@id = $id])", id=1)
    assert doc[query(id=2)] == ("Dune",)
    assert doc[query] == ("Emma",)
    with pytest.raises(TypeError):
        query("2")


def test_delete():
    doc = Document(f"<a k='v'>x<b><b/></b>{PHRASE}<!--c--><c l='m'/></a>")
    held = doc[XPath("//b/b")][0]
    del doc[XPath("//b | //@* | //comment()")]
    assert str(doc) == f"<a>x{PHRASE}<c/></a>"
    assert str(held) == "<b/>"
    del doc[XPath("//text()")]
    assert str(doc) == "<a><c/></a>"
    del doc[XPath("//nothing")]
    with pytest.raises(TypeError):
        del doc[XPath("count(//c)")]
    with pytest.raises(TypeError):
        del doc[XPath("/")]
    with pytest.raises(TypeError):
        doc[XPath("//c")] = "x"
    assert str(doc) == "<a><c/></a>"


def test_contains():
    doc = Document(SHOP)
    assert XPath("//book") in doc
    assert XPath("//cd") not in doc
    assert XPath("@id = 1") in doc.root[0]


def test_bad_xpath():
    with pytest.raises(ValueError, match="XPST0003"):
        XPath("//[")
    with pytest.raises(ValueError, match="XPST0008"):
        Document("<a/>")[XPath("$missing")]


def test_xquery_selects_live_nodes():
    doc = Document(SHOP)
    (book,) = doc[XQuery("for $b in //book where $b/@id = $id return $b", id="2")]
    assert book == doc.root[1]


def test_xquery_builds_new_nodes():
    doc = Document(SHOP)
    items = doc[XQuery("for $t in //t return <li n='{$t/../@id}'>{string($t)}</li>")]
    assert [str(i) for i in items] == ['<li n="1">Emma</li>', '<li n="2">Dune</li>']
    ul = Element("ul")
    for item in items:
        ul.append(item)
    items[0]["n"] = "one"
    assert str(ul) == '<ul><li n="one">Emma</li><li n="2">Dune</li></ul>'
    assert str(doc) == SHOP


def test_xquery_nested_constructors():
    doc = Document(SHOP)
    query = XQuery("<ul>{for $b in //book return <li>{$b/t, element n {count(//t)}}</li>}</ul>")
    (ul,) = doc[query]
    assert str(ul[1]) == "<li><t>Dune</t><n>2</n></li>"


@pytest.mark.parametrize(
    "source, expected",
    [
        ("let $n := <n/> return $n", "<n/>"),
        ("let $n := <n/> return <o>{$n}</o>", "<o><n/></o>"),
        ("declare variable $n := <n/>; $n", "<n/>"),
        ("declare function local:f() { <n/> }; local:f()", "<n/>"),
        ("comment {'x'}", "<!--x-->"),
        ("processing-instruction p {'x'}", "<?p x?>"),
        ("document {<x/>}", "<x/>"),
    ],
)
def test_xquery_constructors(source, expected):
    (node,) = Document(SHOP)[XQuery(source)]
    assert str(node) == expected


def test_mixed_results_and_identity():
    doc = Document(SHOP)
    live, made, again, child, text, attr = doc.root[0][
        XQuery("let $n := <n><c/></n> return (t, $n, [$n], $n/c, text {'x'}, attribute k {'y'})")
    ]
    assert live == doc.root[0][0]
    assert (text, attr) == ("x", "y")
    assert again == [made]
    assert child == made[0]
    live.append("!")
    doc.root.append(made)
    child.append("moved")
    assert str(doc.root[-1]) == "<n><c>moved</c></n>"
    assert doc.root[0][0][-1] == "!"


def test_query_bindings_and_imports():
    doc = Document(SHOP)
    module = 'module namespace m = "urn:m"; declare function m:add($x) { $x + 1 };'
    source = 'import module namespace m = "urn:m"; m:add($n)'
    q = XQuery(source, imports={"urn:m": module})
    assert doc[q(n=4)] == (5,)
    with pytest.raises(ValueError, match="XPST0008"):
        doc[q]
    with pytest.raises(ValueError, match="XQST0059"):
        XQuery(source)
    with pytest.raises(TypeError):
        XQuery("1", imports={"urn:m": 2})
    assert doc[XQuery("$imports", imports=3)] == (3,)


def test_xquery_output():
    doc = Document(SHOP)
    output = Namespace("http://www.w3.org/2010/xslt-xquery-serialization")
    q = XQuery('declare option output:method "json"; [count(book)]', output=output)
    assert doc.root[q] == ([2],)
    assert q.serialize(doc.root) == "[2]"
    assert q.serialize(doc) == "[0]"
    with pytest.raises(TypeError):
        q.serialize("xml")


def test_xpath_unbound_in_unused_branch():
    with pytest.raises(ValueError, match="XPST0081"):
        Document(SHOP)[XPath("if (true()) then 1 else //q:c")]


@pytest.mark.parametrize(
    "source",
    ["string('DirectElement { ')", "//t[. = 'let $n := <n/>']/text()", "'\"', \"'(\""],
)
def test_xquery_text_is_not_structure(source):
    Document(SHOP)[XQuery(source)]


def test_xquery_prolog():
    b = Namespace("urn:b&c")
    doc = Document('<a xmlns="urn:b&amp;c">x</a>')
    assert doc[XQuery("xquery version '3.1'; string(/q:a)", q=b)] == ("x",)
    assert doc[XQuery("string(/a)", xmlns=b)] == ("x",)
    query = XQuery("declare variable $v external; $v + 1")
    assert doc[query(v=1)] == (2,)
    assert doc[query(v=2)] == (3,)


def test_xslt():
    sheet = XSLT(
        f"""<xsl:stylesheet {XSL}>
        <xsl:param name="n" select="0"/>
        <xsl:template match="/"><o n="{{$n}}"><xsl:copy-of select="//t[1]"/></o></xsl:template>
        </xsl:stylesheet>"""
    )
    doc = Document(SHOP)
    out = sheet(doc, n=5)
    assert str(out) == '<o n="5"><t>Emma</t><t>Dune</t></o>'
    out.root.append("changed")
    assert str(doc) == SHOP
    assert str(sheet(doc.root[1])) == '<o n="0"><t>Dune</t></o>'
    with pytest.raises(TypeError):
        sheet("<a/>")
    with pytest.raises(TypeError):
        sheet(doc, n=Namespace("urn:x"))


def test_xslt_text_and_imports():
    names = f"""<xsl:stylesheet {XSL}><xsl:output method="text"/>
        <xsl:template match="book"><xsl:value-of select="t"/>;</xsl:template>
        </xsl:stylesheet>"""
    main = f'<xsl:stylesheet {XSL}><xsl:import href="names.xsl"/></xsl:stylesheet>'
    sheet = XSLT(Document(main), imports={"names.xsl": names})
    assert sheet(Document(SHOP)) == "Emma;Dune;"
    with pytest.raises(ValueError):
        XSLT(main)


def test_xslt_second_document_is_an_error():
    sheet = XSLT(
        f"""<xsl:stylesheet {XSL}><xsl:template match="/">
        <a/><xsl:result-document href="b.xml"><b/></xsl:result-document>
        </xsl:template></xsl:stylesheet>"""
    )
    with pytest.raises(ValueError, match="b.xml"):
        sheet(Document("<x/>"))


@pytest.mark.parametrize("kind", [XPath, XQuery])
def test_live_collections(kind):
    a, b = Document("<a/>"), Document("<b/>")
    q = kind("collection('urn:s') ! *", collections={"urn:s": (a, b, a)})
    assert a[q] == (a.root, b.root, a.root)
    # A path removes duplicate nodes, unlike the simple map operator.
    assert a[kind("collection()/*", collections={"": [a, b, a]})] == (a.root, b.root)
    a[q][1]["k"] = "attached"
    assert b["k"] == "attached"
    assert b[q(collections={"urn:s": [a]})] == (a.root,)
    with pytest.raises(TypeError):
        kind("collection()", collections={"": [1]})
    if kind is XPath:
        with pytest.raises(TypeError):
            del a[q]
        assert str(a) == "<a/>"


def test_xquery_document_children():
    doc = Document("<r/>")
    nodes = doc[XQuery("document {<a/>, <b/>}/*")]
    for node in nodes:
        doc.root.append(node)
    assert str(doc) == "<r><a/><b/></r>"
    whole, child = doc[XQuery("let $d := document {<a/>} return ($d, $d/a)")]
    assert whole.root == child
    with pytest.raises(ValueError, match="serialization"):
        doc[XQuery("document {<a/>, <b/>}")]


def test_xslt_serialization():
    sheet = XSLT(f"""<xsl:stylesheet {XSL}>
      <xsl:output method="text" normalization-form="NFC"/>
      <xsl:template match="/">e&#x301;</xsl:template>
    </xsl:stylesheet>""")
    assert sheet(Document("<a/>")) == "é"


def test_xslt_10_compatibility():
    sheet = XSLT("""<xsl:stylesheet version="1.0"
            xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
        <xsl:output method="text"/>
        <xsl:template match="/"><xsl:value-of select="//t"/></xsl:template>
    </xsl:stylesheet>""")
    assert sheet(Document(SHOP)) == "Emma"


def test_constructed_child_returned_before_parent():
    doc = Document("<root/>")
    child, parent = doc[XQuery("let $n := <a><b/></a> return ($n/b, $n)")]
    assert parent[0] == child
    (standalone,) = doc[XQuery("document {<a/>}/a")]
    doc.root.append(standalone)
    assert standalone == doc.root[0]


def test_xpath_dynamic_module():
    modules = {"urn:m": 'module namespace m = "urn:m"; declare variable $m:v := 3;'}
    q = XPath("load-xquery-module('urn:m')?variables?*", imports=modules)
    assert Document("<a/>")[q] == (3,)


def test_collection_delete_once():
    doc = Document("<a><b/></a>")
    both = XPath("collection() ! a/b", collections={"": (doc, doc)})
    assert doc[both] == (doc.root[0], doc.root[0])
    del doc[both]
    assert str(doc) == "<a/>"


def test_xquery_group_and_catch():
    doc = Document("<r><n>2</n><n>1</n><n>2</n></r>")
    query = XQuery("""
        for $n in /r/n
        group by $v := string($n)
        order by $v
        return <group value="{$v}">{count($n)}</group>
    """)
    assert tuple(map(str, doc[query])) == (
        '<group value="1">1</group>',
        '<group value="2">2</group>',
    )
    assert doc[XQuery("try { 1 idiv 0 } catch * { 42 }")] == (42,)
