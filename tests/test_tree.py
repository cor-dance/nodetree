"""Integration tests for nodetree 1.0."""

import asyncio
import doctest
import io

import pytest
import nodetree


def test_doctests():
    results = doctest.testmod(nodetree)
    assert results.failed == 0, "doctest failed in nodetree"
    assert results.attempted > 0, "no doctests found in nodetree"


def test_single_module():
    """nodetree is one flat module: no sax, dom or orm namespaces."""
    for name in ("Document", "Element", "Comment", "ProcessingInstruction"):
        assert getattr(nodetree, name).__module__ == "nodetree"
    for name in ("sax", "dom", "orm"):
        assert not hasattr(nodetree, name)
    assert not hasattr(nodetree, "__path__")


def test_no_python_exi_dependency():
    """nodetree reaches exi through Rust only, never the Python exi module."""
    import sys

    assert "exi" not in sys.modules


def test_document_root_and_children():
    doc = nodetree.Document()
    doc.append(nodetree.Comment(" start "))
    root = nodetree.Element("foo")
    root["bar"] = "1"
    doc.append(root)
    doc.append(nodetree.ProcessingInstruction("pi", "data"))

    assert len(doc) == 3
    assert str(doc) == '<!-- start --><foo bar="1"/><?pi data?>'
    assert doc.root in doc
    assert doc["bar"] == "1"

    doc.root = nodetree.Element("baz")
    assert str(doc) == "<!-- start --><baz/><?pi data?>"

    del doc.root
    assert doc.root is None
    assert str(doc) == "<!-- start --><?pi data?>"


def test_element_children_and_attributes():
    elem = nodetree.Element("foo")
    elem["bar"] = "foobar"
    assert str(elem) == '<foo bar="foobar"/>'
    assert "bar" in elem

    elem.append("hello ")
    child = nodetree.Element("child")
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
    doc = nodetree.Document(buf)
    assert doc["folder"] == "foo"
    assert doc.root[0][0] == "42"


def test_document_asyncio_stream():
    async def run():
        reader = asyncio.StreamReader()
        doc = nodetree.Document(reader)
        assert len(doc) == 0

        assert doc.feed(b'<!-- head --><root folder="foo">') is False
        assert len(doc) == 2
        assert doc["folder"] == "foo"

        assert doc.feed(b"<item>ok</item></root>") is False
        assert doc.feed() is True
        assert str(doc) == '<!-- head --><root folder="foo"><item>ok</item></root>'

    asyncio.run(run())


def test_error_cases():
    doc = nodetree.Document("<root/>")
    with pytest.raises(TypeError):
        doc.append("text")
    with pytest.raises(ValueError):
        doc.append(nodetree.Element("second"))
    with pytest.raises(KeyError):
        _ = doc["missing"]
    with pytest.raises(IndexError):
        _ = doc[99]
