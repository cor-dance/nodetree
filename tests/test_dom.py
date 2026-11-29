"""Integration tests for nodetree.dom."""

import io
import pytest
import nodetree.dom as dom


SAMPLE_XSD = """\
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
  <xs:element name="reading">
    <xs:complexType>
      <xs:sequence>
        <xs:element name="temp" type="xs:int"/>
      </xs:sequence>
      <xs:attribute name="unit" type="xs:string" use="required"/>
    </xs:complexType>
  </xs:element>
</xs:schema>
"""


def test_dom_constants_and_exceptions():
    assert dom.ELEMENT_NODE == 1
    assert dom.ATTRIBUTE_NODE == 2
    assert dom.TEXT_NODE == 3
    assert dom.PROCESSING_INSTRUCTION_NODE == 7
    assert dom.COMMENT_NODE == 8
    assert dom.DOCUMENT_NODE == 9
    assert dom.DOCUMENT_TYPE_NODE == 10
    assert dom.DOCUMENT_FRAGMENT_NODE == 11

    assert issubclass(dom.HierarchyRequestErr, dom.DOMException)
    assert issubclass(dom.NotFoundErr, dom.DOMException)
    assert issubclass(dom.WrongDocumentErr, dom.DOMException)
    assert issubclass(dom.ValidationErr, dom.DOMException)
    assert issubclass(dom.SyntaxErr, dom.DOMException)


def test_create_and_manipulate_document():
    doc = dom.Document()
    assert doc.documentElement is None

    root = doc.createElement("catalog")
    doc.appendChild(root)
    assert doc.documentElement.isSameNode(root)

    b1 = doc.createElement("book")
    b1.setAttribute("id", "b1")
    b1.appendChild(doc.createTextNode("EXI Guide"))
    root.appendChild(b1)

    b2 = doc.createElement("book")
    b2.setAttribute("id", "b2")
    root.insertBefore(b2, b1)

    assert len(root.childNodes) == 2
    assert root.firstChild.getAttribute("id") == "b2"
    assert root.lastChild.getAttribute("id") == "b1"
    assert doc.getElementById("b1").firstChild.data == "EXI Guide"

    # Replace and remove
    b3 = doc.createElement("book")
    b3.setAttribute("id", "b3")
    old = root.replaceChild(b3, b2)
    assert old.getAttribute("id") == "b2"
    root.removeChild(b3)
    assert len(root.childNodes) == 1
    assert doc.toxml() == '<catalog><book id="b1">EXI Guide</book></catalog>'


def test_namespaces_and_attributes():
    doc = dom.parseString('<p:root xmlns:p="urn:demo" p:id="10"><p:item k="v"/></p:root>')
    root = doc.documentElement
    assert root.namespaceURI == "urn:demo"
    assert root.prefix == "p"
    assert root.localName == "root"
    assert root.getAttributeNS("urn:demo", "id") == "10"
    assert root.hasAttributeNS("urn:demo", "id")

    items = doc.getElementsByTagNameNS("urn:demo", "item")
    assert len(items) == 1
    assert items[0].attributes["k"].value == "v"
    assert "k" in items[0].attributes


def test_text_comment_pi_fragment_and_normalize():
    doc = dom.Document()
    frag = doc.createDocumentFragment()
    t1 = doc.createTextNode("hel")
    t2 = doc.createTextNode("lo")
    c = doc.createComment(" note ")
    pi = doc.createProcessingInstruction("render", "fast")
    frag.appendChild(pi)
    frag.appendChild(c)
    frag.appendChild(t1)
    frag.appendChild(t2)

    root = doc.createElement("doc")
    doc.appendChild(root)
    root.appendChild(frag)

    assert t1.wholeText == "hello"
    t3 = t2.splitText(1)
    assert t2.data == "l"
    assert t3.data == "o"

    root.normalize()
    assert len(root.childNodes) == 3
    assert root.lastChild.data == "hello"


def test_import_and_clone_and_wrong_document():
    d1 = dom.parseString('<a><b>text</b></a>')
    d2 = dom.Document()
    with pytest.raises(dom.WrongDocumentErr):
        d2.appendChild(d1.documentElement)

    imported = d2.importNode(d1.documentElement, True)
    d2.appendChild(imported)
    assert d2.toxml() == "<a><b>text</b></a>"

    shallow = d1.documentElement.cloneNode(False)
    assert shallow.tagName == "a"
    assert not shallow.hasChildNodes()


def test_exi_roundtrip_and_schema_informed_parsing():
    doc = dom.parseString('<reading unit="C"><temp>22</temp></reading>', schema=SAMPLE_XSD, strict=True)
    assert doc.documentElement.getAttribute("unit") == "C"
    assert doc.getElementsByTagName("temp")[0].firstChild.data == "22"

    exi_bytes = doc.toexi(schema=SAMPLE_XSD, strict=True)
    assert isinstance(exi_bytes, bytes)

    doc2 = dom.parseString(exi_bytes, schema=SAMPLE_XSD, strict=True)
    assert doc2.toxml() == '<reading unit="C"><temp>22</temp></reading>'

    # Invalid against strict schema raises ValidationErr
    with pytest.raises(dom.ValidationErr):
        dom.parseString('<reading unit="C"><temp>not_an_int</temp></reading>', schema=SAMPLE_XSD, strict=True)


def test_parse_file_like_and_dom_implementation():
    doc = dom.parse(io.BytesIO(b"<root><x>1</x></root>"))
    assert doc.toxml() == "<root><x>1</x></root>"

    impl = dom.getDOMImplementation()
    dt = impl.createDocumentType("note", None, "note.dtd")
    d2 = impl.createDocument("urn:n", "n:note", dt)
    assert d2.doctype.name == "note"
    assert d2.doctype.systemId == "note.dtd"
    assert d2.documentElement.namespaceURI == "urn:n"
