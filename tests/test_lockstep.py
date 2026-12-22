"""Changes made through Python objects are made in the exi tree itself."""

import gc

import pytest
from nodetree import Comment, Document, Element, Namespace, ProcessingInstruction

SVG = Namespace("http://www.w3.org/2000/svg")
PHRASE = "𐑓𐑳𐑒 𐑿"


def test_two_references_are_one_node():
    doc = Document("<a><b/></a>")
    first, second = doc.root[0], doc.root[0]
    first["k"] = "v"
    assert second["k"] == "v"
    assert first == second and hash(first) == hash(second)
    assert first != doc.root and first != "b"
    assert doc.root in doc
    assert doc.root[0] not in doc


def test_references_follow_a_move_between_documents():
    """The moved node, its descendants and later edits all stay live."""
    source, target = Document("<a><b><c>x</c></b></a>"), Document("<z/>")
    b, c = source.root[0], source.root[0][0]
    target.root.append(source.root.pop(0))
    assert str(source) == "<a/>"
    c.append(PHRASE)
    b["moved"] = "yes"
    assert str(target) == f'<z><b moved="yes"><c>x{PHRASE}</c></b></z>'
    assert target.root[0] == b and target.root[0][0] == c


def test_a_node_outlives_its_document():
    c = Document("<a><b><c>x</c></b></a>").root[0][0]
    gc.collect()
    c["still"] = "here"
    assert str(c) == '<c still="here">x</c>'


def test_popped_branch_lives_while_a_part_is_held():
    doc = Document("<a><b><c>x</c></b></a>")
    c = doc.root[0][0]
    doc.root.pop()
    gc.collect()
    assert str(doc) == "<a/>"
    assert str(c) == "<c>x</c>"
    c.append("y")
    assert str(c) == "<c>xy</c>"


def test_attached_node_is_not_moved_silently():
    doc = Document("<a><b/><c/></a>")
    with pytest.raises(ValueError, match="pop"):
        doc.root.append(doc.root[0])
    with pytest.raises(ValueError, match="pop"):
        Document("<z/>").root.append(doc.root[0])
    assert str(doc) == "<a><b/><c/></a>"
    doc.root[0] = doc.root[0]
    doc.root.append(doc.root.pop(0))
    assert str(doc) == "<a><c/><b/></a>"


def test_no_cycles():
    a, b = Element("a"), Element("b")
    a.append(b)
    with pytest.raises(ValueError):
        b.append(a)
    assert str(a) == "<a><b/></a>"


def test_replaced_child_stays_usable():
    doc = Document("<a><b>1</b></a>")
    old = doc.root[0]
    doc.root[0] = Comment("gone")
    old.append("2")
    assert str(doc) == "<a><!--gone--></a>"
    assert str(old) == "<b>12</b>"
    doc.root[0] = old
    assert str(doc) == "<a><b>12</b></a>"


def test_root_assignment():
    doc = Document("<!--x--><a/>")
    old = doc.root
    with pytest.raises(ValueError):
        doc.append(Element("b"))
    doc.root = Element("b")
    assert str(doc) == "<!--x--><b/>"
    doc.root = old
    assert doc.root == old
    with pytest.raises(TypeError):
        doc.root = Comment("no")


def test_every_node_type_moves():
    a, b = Element("a"), Element("b")
    comment, pi = Comment("c"), ProcessingInstruction("p", "d")
    for node in (comment, pi, PHRASE, ""):
        a.append(node)
    assert len(a) == 4
    b.append(a.pop(0))
    b.append(a.pop(0))
    pi.content = "e"
    assert str(b) == "<b><!--c--><?p e?></b>"
    assert a[1] == ""


def test_stream_pops_while_reading():
    """A stanza can be taken out of a stream, and used after more arrives."""

    class Stream:
        def read(self):
            raise AssertionError("fed by hand")

        def at_eof(self):
            return False

    doc = Document(Stream())
    doc.feed("<stream>")
    kept = []
    text = f"<m><body>{PHRASE}</body></m>".encode()
    for cut in range(1, len(text)):
        doc.feed(text[:cut])
        doc.feed(text[cut:])
        stanza = doc.root.pop(0)
        assert str(stanza).encode() == text
        kept.append(stanza[0])
        assert len(doc.root) == 0
    gc.collect()
    assert all(body[0] == PHRASE for body in kept)
    doc.feed("<m>open")
    held = doc.root[0]
    doc.feed(" more</m></stream>")
    assert str(held) == "<m>open more</m>"
    assert doc.feed() is True


def test_popping_the_open_element_is_safe():
    class Stream:
        def read(self):
            pass

        def at_eof(self):
            return False

    doc = Document(Stream())
    doc.feed("<s><m><n>")
    doc.root.pop(0)
    gc.collect()
    doc.feed("x</n></m><k/></s>")
    assert str(doc) == "<s><k/></s>"


def test_namespace_as_attribute():
    e = Element(SVG["svg"])
    e["xmlns:s"] = SVG
    assert e["xmlns:s"] == SVG
    assert "xmlns:s" in e and "xmlns:t" not in e
    e.append(Element(SVG["circle"]))
    assert str(e) == '<s:svg xmlns:s="http://www.w3.org/2000/svg"><s:circle/></s:svg>'
    assert e[0].name in SVG and "circle" not in SVG
    assert e.items() == (("xmlns:s", SVG),)


def test_namespaced_attribute():
    xlink = Namespace("http://www.w3.org/1999/xlink")
    e = Element("a")
    e["xmlns:xlink"] = xlink
    e[xlink["href"]] = "#x"
    e["xml:lang"] = "en"
    assert str(e).count("xlink:href") == 1
    again = Document(str(e)).root
    assert again[xlink["href"]] == "#x"
    assert again["xml:lang"] == "en"
    del again[xlink["href"]]
    assert xlink["href"] not in again


def test_namespace_mistakes_are_explained():
    e = Element("a")
    with pytest.raises(TypeError, match="Namespace"):
        e["xmlns:s"] = "urn:s"
    with pytest.raises(TypeError, match="xmlns"):
        e["s"] = SVG
    with pytest.raises(ValueError, match="no namespace"):
        e["xmlns"] = SVG
    with pytest.raises(ValueError, match="{uri}name"):
        e["s:title"] = "x"
    with pytest.raises(KeyError):
        e["xmlns:none"]
    with pytest.raises(KeyError):
        del e["xmlns:none"]
    e["xmlns:s"] = SVG
    with pytest.raises(ValueError, match="cannot be removed"):
        del e["xmlns:s"]
    with pytest.raises(ValueError):
        e["xmlns:s"] = Namespace("urn:other")


def test_namespace_is_a_value():
    assert Namespace("urn:a") == Namespace("urn:a") != Namespace("urn:b")
    assert len({Namespace("urn:a"), Namespace("urn:a")}) == 1
    assert str(SVG) == SVG.uri
    for bad in ("a b", "{x}"):
        with pytest.raises(ValueError):
            Namespace(bad)


@pytest.mark.parametrize("name", ["", "1a", "a b", "p:a", "{urn:x}", "{urn:x", "<a"])
def test_names_are_checked(name):
    with pytest.raises(ValueError):
        Element(name)
    e = Element("a")
    with pytest.raises(ValueError):
        e.name = name
    with pytest.raises(ValueError):
        e[name] = "v"


def test_rename_keeps_the_rest():
    doc = Document('<a xmlns="urn:a" k="v"><b/></a>')
    doc.root.name = "{urn:a}z"
    assert str(doc) == '<z xmlns="urn:a" k="v"><b/></z>'


def test_huge_index():
    with pytest.raises(IndexError):
        Element("a")[10**30]
