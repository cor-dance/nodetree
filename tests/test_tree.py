"""Integration tests for nodetree 1.0."""

import asyncio
import doctest
import io

import pytest
import nodetree
import nodetree.dom
import nodetree.orm
import nodetree.sax


def test_doctests():
    for mod in (nodetree, nodetree.sax, nodetree.dom, nodetree.orm):
        results = doctest.testmod(mod)
        assert results.failed == 0, f"doctest failed in {mod.__name__}"
        assert results.attempted > 0, f"no doctests found in {mod.__name__}"


def test_package_namespaces():
    from nodetree import dom, orm, sax

    assert sax is nodetree.sax
    assert dom is nodetree.dom
    assert orm is nodetree.orm
    assert nodetree.__package__ == "nodetree"
    assert not hasattr(nodetree, "Document")
    assert hasattr(nodetree.orm, "Document")
    assert hasattr(nodetree.orm, "Element")
    assert hasattr(nodetree.orm, "Comment")
    assert hasattr(nodetree.orm, "ProcessingInstruction")


def test_document_root_and_children():
    doc = nodetree.orm.Document()
    doc.append(nodetree.orm.Comment(" start "))
    root = nodetree.orm.Element("foo")
    root["bar"] = "1"
    doc.append(root)
    doc.append(nodetree.orm.ProcessingInstruction("pi", "data"))

    assert len(doc) == 3
    assert str(doc) == '<!-- start --><foo bar="1"/><?pi data?>'
    assert doc.root in doc
    assert doc["bar"] == "1"

    doc.root = nodetree.orm.Element("baz")
    assert str(doc) == "<!-- start --><baz/><?pi data?>"

    del doc.root
    assert doc.root is None
    assert str(doc) == "<!-- start --><?pi data?>"


def test_element_children_and_attributes():
    elem = nodetree.orm.Element("foo")
    elem["bar"] = "foobar"
    assert str(elem) == '<foo bar="foobar"/>'
    assert "bar" in elem

    elem.append("hello ")
    child = nodetree.orm.Element("child")
    child.append("world")
    elem.append(child)

    assert len(elem) == 2
    assert elem[0] == "hello "
    assert str(elem[1]) == "<child>world</child>"

    elem.name = "renamed"
    assert elem.name == "renamed"
    assert elem.pop(0) == "hello "
    assert len(elem) == 1


def test_document_fileio():
    buf = io.BytesIO(b'<root folder="foo"><item>42</item></root>')
    doc = nodetree.orm.Document(buf)
    assert doc["folder"] == "foo"
    assert doc.root[0][0] == "42"


def test_document_asyncio_stream():
    async def run():
        reader = asyncio.StreamReader()
        doc = nodetree.orm.Document(reader)
        assert len(doc) == 0

        assert doc.feed(b'<!-- head --><root folder="foo">') is False
        assert len(doc) == 2
        assert doc["folder"] == "foo"

        assert doc.feed(b"<item>ok</item></root>") is False
        assert doc.feed() is True
        assert str(doc) == '<!-- head --><root folder="foo"><item>ok</item></root>'

    asyncio.run(run())


def test_error_cases():
    doc = nodetree.orm.Document("<root/>")
    with pytest.raises(TypeError):
        doc.append("text")
    with pytest.raises(ValueError):
        doc.append(nodetree.orm.Element("second"))
    with pytest.raises(KeyError):
        _ = doc["missing"]
    with pytest.raises(IndexError):
        _ = doc[99]
