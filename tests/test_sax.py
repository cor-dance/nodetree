"""Integration tests for nodetree.sax."""

import io
import pytest
import nodetree.sax as sax


def test_exceptions_hierarchy_and_methods():
    assert issubclass(sax.SAXParseException, sax.SAXException)
    assert issubclass(sax.SAXNotRecognizedException, sax.SAXException)
    assert issubclass(sax.SAXNotSupportedException, sax.SAXException)
    assert issubclass(sax.SAXReaderNotAvailable, sax.SAXNotSupportedException)

    inner = ValueError("bad value")
    e = sax.SAXException("wrapper", inner)
    assert e.getMessage() == "wrapper"
    assert e.getException() is inner
    assert str(e) == "wrapper"

    loc = sax.Locator()
    pe = sax.SAXParseException("syntax", None, loc)
    assert pe.getMessage() == "syntax"
    assert pe.getLineNumber() == -1
    assert pe.getColumnNumber() == -1
    assert pe.getPublicId() is None
    assert pe.getSystemId() is None


def test_parse_string_events():
    class Recorder(sax.ContentHandler):
        def __init__(self):
            self.events = []
            self.locator = None

        def setDocumentLocator(self, locator):
            self.locator = locator

        def startDocument(self):
            self.events.append("startDocument")

        def endDocument(self):
            self.events.append("endDocument")

        def startElement(self, name, attrs):
            self.events.append(("startElement", name, dict(attrs.items())))

        def endElement(self, name):
            self.events.append(("endElement", name))

        def characters(self, content):
            self.events.append(("characters", content))

        def processingInstruction(self, target, data):
            self.events.append(("pi", target, data))

    h = Recorder()
    sax.parseString('<?pi data?><doc id="1">hello <b>world</b></doc>', h)
    assert h.locator is not None
    assert h.events == [
        "startDocument",
        ("pi", "pi", "data"),
        ("startElement", "doc", {"id": "1"}),
        ("characters", "hello "),
        ("startElement", "b", {}),
        ("characters", "world"),
        ("endElement", "b"),
        ("endElement", "doc"),
        "endDocument",
    ]


def test_namespace_mode():
    class NSRecorder(sax.ContentHandler):
        def __init__(self):
            self.events = []

        def startPrefixMapping(self, prefix, uri):
            self.events.append(("startNS", prefix, uri))

        def endPrefixMapping(self, prefix):
            self.events.append(("endNS", prefix))

        def startElementNS(self, name, qname, attrs):
            self.events.append(("start", name, qname, dict(attrs.items()), list(attrs.getQNames())))

        def endElementNS(self, name, qname):
            self.events.append(("end", name, qname))

    parser = sax.make_parser()
    parser.setFeature(sax.feature_namespaces, True)
    h = NSRecorder()
    parser.setContentHandler(h)
    parser.parse(io.BytesIO(b'<p:root xmlns:p="urn:test" p:k="v"><child/></p:root>'))

    assert h.events == [
        ("startNS", "p", "urn:test"),
        ("start", ("urn:test", "root"), "p:root", {("urn:test", "k"): "v"}, ["p:k"]),
        ("start", (None, "child"), "child", {}, []),
        ("end", (None, "child"), "child"),
        ("end", ("urn:test", "root"), "p:root"),
        ("endNS", "p"),
    ]


def test_lexical_handler_comments_and_dtd():
    class Lex(sax.LexicalHandler):
        def __init__(self):
            self.items = []

        def comment(self, content):
            self.items.append(("comment", content))

        def startDTD(self, name, publicId, systemId):
            self.items.append(("startDTD", name, publicId, systemId))

        def endDTD(self):
            self.items.append("endDTD")

    parser = sax.make_parser()
    lex = Lex()
    parser.setProperty(sax.property_lexical_handler, lex)
    parser.parse(io.StringIO('<!DOCTYPE root><!-- hello --><root><!-- inner --></root>'))
    assert lex.items == [
        ("startDTD", "root", None, None),
        "endDTD",
        ("comment", " hello "),
        ("comment", " inner "),
    ]


def test_error_handler_and_parse_error():
    with pytest.raises(sax.SAXParseException) as exc_info:
        sax.parseString("<root><unclosed></root>", sax.ContentHandler())
    assert exc_info.value.getLineNumber() >= 1
    assert exc_info.value.getColumnNumber() >= 1

    captured = []

    class CustomEH(sax.ErrorHandler):
        def fatalError(self, exception):
            captured.append(exception)

    sax.parseString("<bad", sax.ContentHandler(), CustomEH())
    assert len(captured) == 1
    assert isinstance(captured[0], sax.SAXParseException)


def test_features_and_properties_errors():
    parser = sax.make_parser()
    with pytest.raises(sax.SAXNotRecognizedException):
        parser.getFeature("http://example.com/no-such-feature")
    with pytest.raises(sax.SAXNotSupportedException):
        parser.setFeature(sax.feature_validation, True)
    with pytest.raises(sax.SAXNotRecognizedException):
        parser.getProperty("http://example.com/no-such-prop")


def test_incremental_parser():
    class Collector(sax.ContentHandler):
        def __init__(self):
            self.items = []

        def startElement(self, name, attrs):
            self.items.append(("+", name))

        def characters(self, content):
            self.items.append(("=", content))

        def endElement(self, name):
            self.items.append(("-", name))

    p = sax.IncrementalParser()
    h = Collector()
    p.setContentHandler(h)
    p.feed(b"<stream><msg>")
    p.feed("héllo")
    p.feed(b"</msg></stream>")
    p.close()
    assert h.items == [("+", "stream"), ("+", "msg"), ("=", "héllo"), ("-", "msg"), ("-", "stream")]

    # Reuse after reset
    h.items.clear()
    p.reset()
    p.feed("<ok/>")
    p.close()
    assert h.items == [("+", "ok"), ("-", "ok")]


def test_xml_generator_roundtrip_and_bytes_io():
    buf = io.BytesIO()
    gen = sax.XMLGenerator(buf, encoding="utf-8", short_empty_elements=True)
    sax.parseString('<catalog><book id="1">A &amp; B</book><empty/></catalog>', gen)
    assert buf.getvalue() == (
        b'<?xml version="1.0" encoding="utf-8"?>\n'
        b'<catalog><book id="1">A &amp; B</book><empty/></catalog>'
    )


def test_xml_filter_base_pipeline():
    class RenameFilter(sax.XMLFilterBase):
        def startElement(self, name, attrs):
            super().startElement(name.upper(), attrs)

        def endElement(self, name):
            super().endElement(name.upper())

        def characters(self, content):
            super().characters(content.strip())

    out = io.StringIO()
    flt = RenameFilter(sax.make_parser())
    flt.setContentHandler(sax.XMLGenerator(out, encoding="utf-8"))
    flt.parse(io.StringIO('<doc><item id="1">  ok  </item></doc>'))
    assert out.getvalue() == '<?xml version="1.0" encoding="utf-8"?>\n<DOC><ITEM id="1">ok</ITEM></DOC>'


def test_input_source_and_saxutils():
    src = sax.prepare_input_source(io.BytesIO(b"<a/>"))
    assert isinstance(src, sax.InputSource)
    buf = io.StringIO()
    sax.parse(src, sax.XMLGenerator(buf, encoding="utf-8"))
    assert buf.getvalue() == '<?xml version="1.0" encoding="utf-8"?>\n<a/>'

    assert sax.escape("1 < 2 & 3 > 0") == "1 &lt; 2 &amp; 3 &gt; 0"
    assert sax.unescape("1 &lt; 2 &amp; 3 &gt; 0") == "1 < 2 & 3 > 0"
    assert sax.quoteattr('a "b"') == "'a \"b\"'"
