"""Schema, Declaration and Grammar."""

import datetime
import io
from decimal import Decimal

import pytest
import nodetree
from nodetree import Document, Element, Grammar, Namespace, Schema

PHRASE = "𐑓𐑳𐑒 𐑿"
CODINGS = ("bit-packed", "byte-aligned", "pre-compression", "compression")
XS = 'xmlns:xs="http://www.w3.org/2001/XMLSchema"'
SHOP = f"""<xs:schema {XS}>
  <xs:simpleType name="color"><xs:restriction base="xs:string">
    <xs:enumeration value="red"/><xs:enumeration value="green"/>
  </xs:restriction></xs:simpleType>
  <xs:complexType name="base">
    <xs:sequence><xs:element name="title" type="xs:string"/></xs:sequence>
    <xs:attribute name="id" type="xs:unsignedByte" use="required"/>
  </xs:complexType>
  <xs:element name="shop"><xs:complexType>
    <xs:sequence maxOccurs="unbounded"><xs:element ref="book"/></xs:sequence>
  </xs:complexType></xs:element>
  <xs:element name="book"><xs:complexType><xs:complexContent>
    <xs:extension base="base">
      <xs:choice>
        <xs:element name="price" type="xs:decimal"/>
        <xs:element name="sizes"><xs:simpleType><xs:list itemType="xs:int"/></xs:simpleType></xs:element>
      </xs:choice>
      <xs:attribute name="color" type="color" default="red"/>
    </xs:extension>
  </xs:complexContent></xs:complexType></xs:element>
</xs:schema>"""


def learned(*examples, exact=False):
    schema = Schema(exact=exact)
    for example in examples:
        schema.learn(Document(example))
    return schema


def test_reading_an_xsd():
    schema = Schema(SHOP)
    assert schema.root.name == "shop"
    assert schema.root.type is None
    book = schema.root[0]
    assert book == schema["book"]
    assert book.repeats is True and book.required is True
    assert schema["book"].repeats is None
    assert [c.name for c in book] == ["title", "price", "sizes"]
    assert [c.required for c in book] == [True, False, False]
    assert book[1].type is Decimal
    assert book[2].type == [range(-(2**31), 2**31)]
    assert book["id"].type == range(0, 256) and book["id"].required
    assert book["color"].type == ("red", "green")
    assert book["color"].default == "red"
    assert "none" not in book and book[-1] == book[2]
    with pytest.raises(KeyError):
        book["none"]
    with pytest.raises(IndexError):
        book[3]


def test_membership():
    schema = Schema(io.StringIO(SHOP))
    good = '<shop><book id="1"><title>x</title><price>1.5</price></book></shop>'
    assert Document(good) in schema
    assert Document(good).root[0] in schema
    assert "book" in schema and "title" not in schema
    for bad in (
        good.replace('id="1"', ""),
        good.replace('"1"', '"300"'),
        good.replace('"1"', '"1" color="blue"'),
        good.replace("1.5", "cheap"),
        good.replace("<title>x</title>", ""),
        good.replace("</shop>", "<cd/></shop>"),
        "<other/>",
        "<shop/>",
    ):
        doc = Document(bad)
        assert doc not in schema, bad
        assert schema.errors(doc), bad
        assert str(doc) == str(Document(bad))
    assert Document() not in schema


def test_errors_name_the_place():
    schema = Schema(SHOP)
    doc = Document('<shop><book id="1" k="2"><title>x</title><price>1</price><z/></book></shop>')
    assert schema.errors(doc) == (
        "<book>: <z> does not belong here",
        "<book>: no attribute 'k'",
    )
    assert schema.errors(Document("<other/>")) == ("<other> is not declared",)


def test_spaces_and_comments_fit():
    schema = learned("<a><b>x</b></a>")
    doc = Document("<a>\n  <!-- c --><b> </b>\n</a>")
    assert doc in schema
    strict = Grammar(schema, strict=True)
    assert str(strict.decode(strict.encode(doc))) == "<a><b> </b></a>"
    loose = Grammar(schema)
    assert str(loose.decode(loose.encode(doc))) == str(doc)


def test_text_in_pieces_is_one_value():
    schema = learned("<a><n>42</n><s>x</s></a>")
    doc = Document("<a><n/><s/></a>")
    for piece in ("4", "2"):
        doc.root[0].append(piece)
    for piece in ("a", " ", "", PHRASE):
        doc.root[1].append(piece)
    assert doc in schema
    for strict in (True, False):
        grammar = Grammar(schema, strict=strict)
        assert str(grammar.decode(grammar.encode(doc))) == str(doc)
    doc.root[0].append("x")
    assert schema.errors(doc) != ()


@pytest.mark.parametrize(
    "text, kind",
    [
        ("x", str),
        (PHRASE, str),
        ("1.5", Decimal),
        ("true", bool),
        ("2026-01-02", datetime.date),
        ("2026-01-02T03:04:05Z", datetime.datetime),
        ("03:04:05", datetime.time),
    ],
)
def test_learned_types(text, kind):
    schema = learned(f"<a>{text}</a>")
    assert schema.root.type is kind
    assert Document(f"<a>{text}</a>") in schema


def test_learning_widens():
    schema = learned("<a><b/></a>")
    first = schema.root
    assert first[0].required and not first[0].repeats
    schema.learn(Element("a"))
    schema.learn(Document("<a><b/><b/></a>"))
    b = schema.root[0]
    assert not b.required and b.repeats
    with pytest.raises(ValueError, match="look it up again"):
        first.name
    schema.learn(Document("<z/>"))
    assert schema.root is None
    assert {d.name for d in schema} == {"a", "b", "z"}


def test_learning_by_values():
    schema = learned('<a k="1"/>', '<a k="4"/>', exact=True)
    assert schema.root["k"].type == range(1, 5)
    assert Document('<a k="9"/>') not in schema


def test_when_learning_is_refused():
    with pytest.raises(ValueError):
        Schema(SHOP).learn(Document("<a/>"))
    schema = learned("<a/>")
    schema.root["k"] = str
    with pytest.raises(ValueError, match="undo"):
        schema.learn(Document("<a/>"))
    with pytest.raises(ValueError):
        Schema().learn(Document())
    with pytest.raises(ValueError, match="empty"):
        Document("<a/>") in Schema()


@pytest.mark.parametrize(
    "kind, good, bad",
    [
        (int, "-7", "x"),
        (float, "1.5e3", "x"),
        (bool, "true", "maybe"),
        (bytes, "AAEC", "&#33;"),
        (Decimal, "1.25", "1e3"),
        (datetime.date, "2026-01-02", "soon"),
        (range(-3, 4), "3", "4"),
        (("on", "off"), "off", "dim"),
        ((1, 2, 5), "5", "3"),
        ([int], "1 2 3", "1 b"),
        ([range(0, 10)], "1 2 3", "1 b"),
        ([("a", "b")], "a b", "a c"),
    ],
)
def test_setting_types(kind, good, bad):
    """On a new attribute, an existing one, and an element's text."""
    schema = learned('<a old="x"><b c="1">text</b><d>text</d></a>')
    a = schema.root
    a["new"] = kind
    a["old"].type = kind
    a[0].type = kind
    a[1].type = kind
    assert a["new"].type == a["old"].type == a[0].type == a[1].type == kind
    text = '<a new="{0}" old="{0}"><b c="1">{0}</b><d>{0}</d></a>'
    assert schema.errors(Document(text.format(good))) == ()
    for place in ('new="{}"', 'old="{}"', '<b c="1">{}</b>', "<d>{}</d>"):
        broken = text.replace(place.format("{0}"), place.format(bad)).format(good)
        assert Document(broken) not in schema, broken
    # The edits are in the XSD, so a schema read back from it is the same.
    assert Schema(str(schema)).root["new"].type == kind


def test_type_mistakes():
    a = learned("<a><b>x</b></a>").root
    for bad in (object, (), ("a", 1), [], [int, str], range(3, 3), range(0, 9, 2), "int"):
        with pytest.raises((TypeError, ValueError)):
            a["k"] = bad
    with pytest.raises(ValueError):
        a["k"] = None
    with pytest.raises(ValueError):
        a.type = int


def test_text_between_children():
    schema = learned("<a><b>x</b></a>")
    assert Document("<a>text<b>x</b>more</a>") not in schema
    schema.root.type = str
    assert Document("<a>text<b>x</b>more</a>") in schema
    schema.root.type = None
    assert Document("<a>text<b>x</b>more</a>") not in schema


def test_first_attribute_on_simple_element():
    schema = learned("<a>5</a>")
    kind = schema.root.type
    schema.root["unit"] = str
    assert schema.root.type == kind
    assert Document('<a unit="mm">5</a>') in schema
    assert Document("<a>x</a>") not in schema


def test_attribute_and_child_edits():
    schema = learned('<a k="1"><b/><c/></a>')
    a = schema.root
    k = a["k"]
    a["k"].required = False
    assert Document("<a><b/><c/></a>") in schema
    del a["k"]
    assert Document('<a k="1"><b/><c/></a>') not in schema
    with pytest.raises(ValueError, match="no longer"):
        k.type
    del a[0]
    assert Document("<a><c/></a>") in schema
    a[0].repeats = True
    assert Document("<a><c/><c/></a>") in schema
    with pytest.raises(ValueError):
        schema["c"].required = True
    with pytest.raises(ValueError):
        Schema(SHOP)["book"][1].required = True


def test_imports():
    ns = Namespace("urn:b")
    schema = learned('<a xmlns="urn:a" xmlns:b="urn:b"><b:c b:k="1">x</b:c></a>')
    documents = schema.documents
    main = documents.pop("schema.xsd")
    again = Schema(main, imports=documents)
    assert again.root[0].name == ns["c"]
    assert ns["k"] in again.root[0]
    with pytest.raises(ValueError):
        Schema(main)


def test_namespaced_type_gets_a_name():
    schema = learned('<a xmlns="urn:a" k="1">x</a>')
    schema.root.type = range(0, 10)
    assert Document('<a xmlns="urn:a" k="1">9</a>') in schema
    assert Document('<a xmlns="urn:a" k="1">10</a>') not in schema


DOCS = [
    "<a/>",
    f'<a k="{PHRASE}">{PHRASE}<b/>x</a>',
    '<!--c--><s:a xmlns:s="urn:s" s:k="v"><?p d?><s:b>1</s:b></s:a>',
    "<a>" + "<b k='1'>text</b>" * 300 + "</a>",
]


@pytest.mark.parametrize("coding", CODINGS)
@pytest.mark.parametrize("text", DOCS)
def test_schemaless_round_trip(coding, text):
    doc = Document(text)
    grammar = Grammar(coding=coding)
    assert grammar.coding == coding
    wire = grammar.encode(doc)
    assert str(grammar.decode(wire)) == str(doc)
    # The coding is in the header, so any schema-less reader will do.
    assert str(Document(wire)) == str(doc)
    bare = Grammar(coding=coding, bare=True)
    assert len(bare.encode(doc)) < len(wire)
    assert str(bare.decode(bare.encode(doc))) == str(doc)


@pytest.mark.parametrize("coding", CODINGS)
@pytest.mark.parametrize("strict", [False, True])
@pytest.mark.parametrize("text", [DOCS[0], DOCS[1], DOCS[3]])
def test_schema_informed_round_trip(coding, strict, text):
    doc = Document(text)
    schema = learned(text)
    grammar = Grammar(schema, coding=coding, strict=strict)
    wire = grammar.encode(doc)
    assert str(grammar.decode(wire)) == str(doc)
    # An .exig does everything the schema does.
    twin = Grammar(bytes(grammar), coding=coding, strict=strict)
    assert twin.digest == grammar.digest
    assert twin.encode(doc) == wire


def test_not_strict_carries_what_the_schema_lacks():
    grammar = Grammar(learned("<a><b/></a>"))
    doc = Document("<!--c--><a z='1'>t<c/></a>")
    assert str(grammar.decode(grammar.encode(doc))) == str(doc)
    with pytest.raises(ValueError):
        Grammar(learned("<a><b/></a>"), strict=True).encode(doc)


def test_wrong_grammar():
    doc = Document("<a><b/></a>")
    one, two = Grammar(learned("<a><b/></a>")), Grammar(learned("<a><c/></a>"))
    wire = one.encode(doc)
    with pytest.raises(ValueError, match="another grammar"):
        two.decode(wire)
    with pytest.raises(ValueError, match="needs a Grammar with its schema"):
        Grammar().decode(wire)
    with pytest.raises(ValueError, match="needs a Grammar with its schema"):
        Document(wire)


def test_grammar_keeps_its_schema():
    """A Grammar is the schema as it was: a later edit makes another."""
    schema = learned("<a/>")
    before = Grammar(schema)
    schema.root["k"] = int
    assert Grammar(schema).digest != before.digest
    assert str(before.decode(before.encode(Document("<a/>")))) == "<a/>"


def test_preserve():
    doc = Document("<a><!--c--><?p d?>x</a>")
    assert str(Grammar(preserve=()).decode(Grammar(preserve=()).encode(doc))) == "<a>x</a>"
    kept = Grammar(preserve=("comments",))
    assert str(kept.decode(kept.encode(doc))) == "<a><!--c-->x</a>"


def test_grammar_mistakes():
    with pytest.raises(ValueError, match="byte-aligned"):
        Grammar(coding="zip")
    with pytest.raises(ValueError, match="needs a schema"):
        Grammar(strict=True)
    with pytest.raises(TypeError):
        Grammar(SHOP)
    with pytest.raises(TypeError):
        Grammar(strict="yes")
    with pytest.raises(ValueError):
        Grammar(Schema(SHOP), strict=True, preserve=("comments",))
    with pytest.raises(ValueError):
        Grammar(b"not exig")


@pytest.mark.parametrize("coding", CODINGS)
def test_damaged_input(coding):
    """Any cut or changed byte is a value or a ValueError, never a crash."""
    doc = Document(DOCS[2])
    grammar = Grammar(coding=coding)
    wire = grammar.encode(doc)
    for i in range(len(wire)):
        with pytest.raises(ValueError):
            grammar.decode(wire[:i])
        for bit in range(8):
            broken = bytearray(wire)
            broken[i] ^= 1 << bit
            try:
                grammar.decode(bytes(broken))
            except (ValueError, MemoryError):
                pass


def test_exi_is_recognized():
    doc = Document(f"<a>{PHRASE}</a>")
    assert str(Document(bytes(doc))) == str(doc)
    assert str(Document(io.BytesIO(bytes(doc)))) == str(doc)
    assert str(Document(str(doc).encode("utf-16"))) == str(doc)


def test_all_types_are_exported():
    for name in ("Namespace", "Schema", "Declaration", "Grammar", "XPath", "XQuery", "XSLT"):
        assert getattr(nodetree, name).__module__ == "nodetree"
    with pytest.raises(TypeError):
        nodetree.Declaration()


@pytest.mark.parametrize("bare", [False, True])
@pytest.mark.parametrize("coding", CODINGS)
def test_schema_fragments(bare, coding):
    schema = Schema(f"""<xs:schema {XS}>
        <xs:element name="e" type="xs:int"/>
        <xs:element name="holder"><xs:complexType><xs:sequence>
          <xs:element name="e" type="xs:string"/>
        </xs:sequence></xs:complexType></xs:element>
    </xs:schema>""")
    g = Grammar(schema, fragment=True, coding=coding, strict=True, bare=bare)
    doc = Document("<holder><e>word</e><e>5</e></holder>")
    wire = g.encode(tuple(doc.root))
    result = g.decode(wire)
    assert tuple(map(str, result)) == ("<e>word</e>", "<e>5</e>")
    assert g.decode(g.encode(())) == ()
    target = Element("target")
    target.append(result[0])
    assert str(target) == "<target><e>word</e></target>"
    assert len(doc.root) == 2
    if not bare:
        assert len(Grammar(schema).decode(wire)) == 2


def test_fragment_header_and_bad_input():
    doc = Document('<a xmlns:p="urn:p"><p:b/></a>')
    g = Grammar(fragment=True)
    wire = g.encode([doc.root[0]])
    assert Grammar().decode(wire)[0].name == "{urn:p}b"
    with pytest.raises(ValueError, match="fragment"):
        Document(wire)
    with pytest.raises(TypeError):
        g.encode(("text",))
    with pytest.raises(TypeError):
        Grammar().encode((doc.root,))


@pytest.mark.parametrize("coding", ["bit-packed", "byte-aligned"])
def test_self_contained(coding):
    xml = '<log xmlns:p="urn:p"><p:e k="1">abc</p:e><p:e k="2">abc</p:e></log>'
    doc = Document(xml)
    for schema in (None, learned(xml)):
        g = Grammar(schema, coding=coding, self_contained=("{urn:p}e",))
        wire = g.encode(doc)
        assert str(Grammar(schema).decode(wire)) == xml
        other = Grammar(schema, coding=coding, self_contained=("e",))
        assert wire != other.encode(doc)
    with pytest.raises(ValueError):
        Grammar(learned(xml), strict=True, self_contained=("log",))
    with pytest.raises(ValueError):
        Grammar(coding="compression", self_contained=("log",))
    with pytest.raises(TypeError):
        Grammar(self_contained=True)


def test_fragment_preserves_miscellaneous_nodes():
    doc = Document("<!--first--><a/><?last done?>")
    parts = Grammar(fragment=True)
    result = parts.decode(parts.encode(tuple(doc)))
    assert tuple(map(str, result)) == tuple(map(str, doc))
    assert result[1] != doc.root
    assert str(parts.decode(bytes(doc))) == str(doc)


@pytest.mark.parametrize("coding", ["bit-packed", "byte-aligned"])
@pytest.mark.parametrize("bare", [False, True])
def test_json_grammar(coding, bare):
    g = Grammar("json", coding=coding, bare=bare)
    assert "json" in repr(g) and "strict" in repr(g)
    wire = g.encode('{"a": [1, true, null], "a key": "hi"}')
    doc = g.decode(wire)
    assert doc.root.name == "{http://www.w3.org/2015/EXI/json}map"
    assert str(g.decode(g.encode(doc))) == str(doc)
    if not bare:
        with pytest.raises(ValueError, match="needs a Grammar with its schema"):
            Grammar().decode(wire)
    with pytest.raises(ValueError):
        g.encode("{bad json")
    with pytest.raises(ValueError):
        g.from_json("{bad json")
    with pytest.raises(TypeError):
        g.from_json(b"{}")
    with pytest.raises(ValueError, match="Grammar\\('json'\\)"):
        Grammar().from_json("{}")
    with pytest.raises(ValueError, match="Grammar\\('json'\\)"):
        Grammar().to_json(wire)
    exact = "[9007199254740993,12345678901234567890,3.14159265358979323846]"
    assert g.to_json(g.encode(exact)) == exact
    assert g.to_json(g.from_json(exact)) == exact
    src = '{"a":[1,true,null],"a key":"hi"}'
    assert g.to_json(g.from_json(src)) == src
    assert g.to_json(g.from_json(src).root) == src
    assert g.digest is not None
    assert Grammar(bytes(g)).digest == g.digest
