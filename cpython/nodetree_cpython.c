#define PY_SSIZE_T_CLEAN
#include <Python.h>

#include "nodetree_ffi.h"

typedef struct {
    PyObject_HEAD
    NodetreeDoc *doc;
    PyObject *stream;
} nodetree_Document_Object;

typedef struct {
    PyObject_HEAD
    NodetreeElement *elem;
} nodetree_Element_Object;

typedef struct {
    PyObject_HEAD
    NodetreeComment *comment;
} nodetree_Comment_Object;

typedef struct {
    PyObject_HEAD
    NodetreePI *pi;
} nodetree_PI_Object;

static PyTypeObject nodetree_Element_Type;
static PyTypeObject nodetree_Comment_Type;
static PyTypeObject nodetree_PI_Type;

/* ---- Helpers ---- */

static PyObject *str_from_nodetree(NodetreeStr s) {
    if (s.ptr == NULL) {
        return PyUnicode_FromString("");
    }
    PyObject *ret = PyUnicode_FromStringAndSize((const char *)s.ptr, (Py_ssize_t)s.len);
    nodetree_str_free(s);
    return ret;
}

static int extract_utf8(PyObject *value, const char **out_ptr, Py_ssize_t *out_len) {
    if (PyUnicode_Check(value)) {
        const char *text = PyUnicode_AsUTF8AndSize(value, out_len);
        if (text == NULL) {
            return -1;
        }
        *out_ptr = text;
        return 0;
    }
    if (PyBytes_Check(value)) {
        char *buf = NULL;
        if (PyBytes_AsStringAndSize(value, &buf, out_len) < 0) {
            return -1;
        }
        *out_ptr = buf;
        return 0;
    }
    return 1;
}

static PyObject *wrap_nodetree_child(NodetreeChild child) {
    switch (child.kind) {
        case NODETREE_NODE_ELEMENT: {
            nodetree_Element_Object *obj =
                (nodetree_Element_Object *)nodetree_Element_Type.tp_alloc(&nodetree_Element_Type, 0);
            if (obj == NULL) {
                nodetree_elem_free((NodetreeElement *)child.ptr);
                return NULL;
            }
            obj->elem = (NodetreeElement *)child.ptr;
            return (PyObject *)obj;
        }
        case NODETREE_NODE_COMMENT: {
            nodetree_Comment_Object *obj =
                (nodetree_Comment_Object *)nodetree_Comment_Type.tp_alloc(&nodetree_Comment_Type, 0);
            if (obj == NULL) {
                nodetree_comment_free((NodetreeComment *)child.ptr);
                return NULL;
            }
            obj->comment = (NodetreeComment *)child.ptr;
            return (PyObject *)obj;
        }
        case NODETREE_NODE_PI: {
            nodetree_PI_Object *obj =
                (nodetree_PI_Object *)nodetree_PI_Type.tp_alloc(&nodetree_PI_Type, 0);
            if (obj == NULL) {
                nodetree_pi_free((NodetreePI *)child.ptr);
                return NULL;
            }
            obj->pi = (NodetreePI *)child.ptr;
            return (PyObject *)obj;
        }
        case NODETREE_NODE_TEXT:
            return str_from_nodetree(child.text);
        default:
            PyErr_SetString(PyExc_IndexError, "child index out of range");
            return NULL;
    }
}

/* ---- Document ---- */

static PyObject *Document_new(PyTypeObject *type, PyObject *args, PyObject *kwds) {
    PyObject *arg = Py_None;

    if (kwds != NULL && PyDict_GET_SIZE(kwds) != 0) {
        PyErr_SetString(PyExc_TypeError, "Document() takes no keyword arguments");
        return NULL;
    }
    if (!PyArg_ParseTuple(args, "|O:Document", &arg)) {
        return NULL;
    }

    nodetree_Document_Object *self =
        (nodetree_Document_Object *)type->tp_alloc(type, 0);
    if (self == NULL) {
        return NULL;
    }
    self->stream = NULL;

    if (arg == Py_None) {
        self->doc = nodetree_doc_new();
        if (self->doc == NULL) {
            Py_DECREF(self);
            return PyErr_NoMemory();
        }
        return (PyObject *)self;
    }

    const char *data = NULL;
    Py_ssize_t size = 0;
    int rc = extract_utf8(arg, &data, &size);
    if (rc < 0) {
        Py_DECREF(self);
        return NULL;
    }
    if (rc == 0) {
        self->doc = nodetree_doc_parse_xml((const uint8_t *)data, (size_t)size);
        if (self->doc == NULL) {
            Py_DECREF(self);
            PyErr_SetString(PyExc_ValueError, "failed to parse XML document");
            return NULL;
        }
        return (PyObject *)self;
    }

    if (PyObject_HasAttrString(arg, "read")) {
        if (PyObject_HasAttrString(arg, "at_eof")) {
            self->doc = nodetree_doc_new_stream();
            if (self->doc == NULL) {
                Py_DECREF(self);
                return PyErr_NoMemory();
            }
            Py_INCREF(arg);
            self->stream = arg;
            return (PyObject *)self;
        }

        PyObject *content = PyObject_CallMethod(arg, "read", NULL);
        if (content == NULL) {
            Py_DECREF(self);
            return NULL;
        }
        const char *buf = NULL;
        Py_ssize_t buf_len = 0;
        int read_rc = extract_utf8(content, &buf, &buf_len);
        if (read_rc < 0) {
            Py_DECREF(content);
            Py_DECREF(self);
            return NULL;
        }
        if (read_rc > 0) {
            Py_DECREF(content);
            Py_DECREF(self);
            PyErr_SetString(PyExc_TypeError, "stream.read() must return str or bytes");
            return NULL;
        }
        self->doc = nodetree_doc_parse_xml((const uint8_t *)buf, (size_t)buf_len);
        Py_DECREF(content);
        if (self->doc == NULL) {
            Py_DECREF(self);
            PyErr_SetString(PyExc_ValueError, "failed to parse XML document");
            return NULL;
        }
        return (PyObject *)self;
    }

    Py_DECREF(self);
    PyErr_SetString(PyExc_TypeError, "Document() expects str, bytes, or a stream with read()");
    return NULL;
}

static void Document_dealloc(nodetree_Document_Object *self) {
    Py_CLEAR(self->stream);
    nodetree_doc_free(self->doc);
    self->doc = NULL;
    Py_TYPE(self)->tp_free((PyObject *)self);
}

static PyObject *Document_feed(nodetree_Document_Object *self, PyObject *args) {
    PyObject *chunk = Py_None;
    if (!PyArg_ParseTuple(args, "|O:feed", &chunk)) {
        return NULL;
    }

    int status;
    if (chunk == Py_None) {
        status = nodetree_doc_end_input(self->doc);
    } else {
        const char *data = NULL;
        Py_ssize_t len = 0;
        int rc = extract_utf8(chunk, &data, &len);
        if (rc < 0) {
            return NULL;
        }
        if (rc > 0) {
            PyErr_SetString(PyExc_TypeError, "feed() expects bytes, str, or None");
            return NULL;
        }
        if (len == 0) {
            status = nodetree_doc_end_input(self->doc);
        } else {
            status = nodetree_doc_feed(self->doc, (const uint8_t *)data, (size_t)len);
        }
    }

    if (status < 0) {
        PyErr_SetString(PyExc_ValueError, "XML stream parse error");
        return NULL;
    }
    return PyBool_FromLong(status > 0);
}

static PyObject *Document_str(nodetree_Document_Object *self) {
    return str_from_nodetree(nodetree_doc_to_xml(self->doc));
}

static Py_ssize_t Document_sq_length(nodetree_Document_Object *self) {
    return (Py_ssize_t)nodetree_doc_len(self->doc);
}

static int Document_sq_contains(nodetree_Document_Object *self, PyObject *key) {
    if (PyObject_TypeCheck(key, &nodetree_Element_Type)) {
        return nodetree_doc_has_elem(self->doc, ((nodetree_Element_Object *)key)->elem) ? 1 : 0;
    }
    const char *k = NULL;
    Py_ssize_t klen = 0;
    int rc = extract_utf8(key, &k, &klen);
    if (rc < 0) {
        return -1;
    }
    if (rc == 0) {
        return nodetree_doc_attr_has(self->doc, (const uint8_t *)k, (size_t)klen) ? 1 : 0;
    }
    return 0;
}

static PyObject *Document_sq_item(nodetree_Document_Object *self, Py_ssize_t index) {
    return wrap_nodetree_child(nodetree_doc_child_get(self->doc, (ptrdiff_t)index));
}

static int Document_sq_ass_item(nodetree_Document_Object *self, Py_ssize_t index, PyObject *value) {
    if (value == NULL) {
        if (!nodetree_doc_child_del(self->doc, (ptrdiff_t)index)) {
            PyErr_SetString(PyExc_IndexError, "child index out of range");
            return -1;
        }
        return 0;
    }

    if (PyUnicode_Check(value) || PyBytes_Check(value)) {
        PyErr_SetString(PyExc_TypeError, "Text nodes can only be added to an Element node.");
        return -1;
    }

    if (PyObject_TypeCheck(value, &nodetree_Element_Type)) {
        int rc = nodetree_doc_child_set_elem(
            self->doc, (ptrdiff_t)index, ((nodetree_Element_Object *)value)->elem);
        if (rc == -2) {
            PyErr_SetString(PyExc_ValueError, "Document already contains a root Element");
            return -1;
        }
        if (rc < 0) {
            PyErr_SetString(PyExc_IndexError, "child index out of range");
            return -1;
        }
        return 0;
    }

    if (PyObject_TypeCheck(value, &nodetree_Comment_Type)) {
        if (!nodetree_doc_child_set_comment(
                self->doc, (ptrdiff_t)index, ((nodetree_Comment_Object *)value)->comment)) {
            PyErr_SetString(PyExc_IndexError, "child index out of range");
            return -1;
        }
        return 0;
    }

    if (PyObject_TypeCheck(value, &nodetree_PI_Type)) {
        if (!nodetree_doc_child_set_pi(
                self->doc, (ptrdiff_t)index, ((nodetree_PI_Object *)value)->pi)) {
            PyErr_SetString(PyExc_IndexError, "child index out of range");
            return -1;
        }
        return 0;
    }

    PyErr_SetString(PyExc_TypeError, "Unsupported XML type");
    return -1;
}

static PyObject *Document_mp_subscript(nodetree_Document_Object *self, PyObject *key) {
    if (PyIndex_Check(key)) {
        Py_ssize_t idx = PyNumber_AsSsize_t(key, PyExc_IndexError);
        if (idx == -1 && PyErr_Occurred()) {
            return NULL;
        }
        return Document_sq_item(self, idx);
    }

    const char *k = NULL;
    Py_ssize_t klen = 0;
    int rc = extract_utf8(key, &k, &klen);
    if (rc < 0) {
        return NULL;
    }
    if (rc == 0) {
        NodetreeStr val = nodetree_doc_attr_get(self->doc, (const uint8_t *)k, (size_t)klen);
        if (val.ptr == NULL) {
            PyErr_SetObject(PyExc_KeyError, key);
            return NULL;
        }
        return str_from_nodetree(val);
    }
    PyErr_SetString(PyExc_TypeError, "Document subscript key must be an int or string");
    return NULL;
}

static int Document_mp_ass_subscript(nodetree_Document_Object *self, PyObject *key, PyObject *value) {
    if (PyIndex_Check(key)) {
        Py_ssize_t idx = PyNumber_AsSsize_t(key, PyExc_IndexError);
        if (idx == -1 && PyErr_Occurred()) {
            return -1;
        }
        return Document_sq_ass_item(self, idx, value);
    }

    const char *k = NULL;
    Py_ssize_t klen = 0;
    int rc = extract_utf8(key, &k, &klen);
    if (rc < 0) {
        return -1;
    }
    if (rc > 0) {
        PyErr_SetString(PyExc_TypeError, "Document subscript key must be an int or string");
        return -1;
    }

    if (value == NULL) {
        if (!nodetree_doc_attr_del(self->doc, (const uint8_t *)k, (size_t)klen)) {
            PyErr_SetObject(PyExc_KeyError, key);
            return -1;
        }
        return 0;
    }

    const char *v = NULL;
    Py_ssize_t vlen = 0;
    rc = extract_utf8(value, &v, &vlen);
    if (rc < 0) {
        return -1;
    }
    if (rc > 0) {
        PyErr_SetString(PyExc_TypeError, "attribute value must be a string");
        return -1;
    }

    if (!nodetree_doc_attr_set(self->doc, (const uint8_t *)k, (size_t)klen,
                               (const uint8_t *)v, (size_t)vlen)) {
        PyErr_SetString(PyExc_KeyError, "Document has no root element");
        return -1;
    }
    return 0;
}

static PySequenceMethods Document_as_sequence = {
    .sq_length = (lenfunc)Document_sq_length,
    .sq_item = (ssizeargfunc)Document_sq_item,
    .sq_ass_item = (ssizeobjargproc)Document_sq_ass_item,
    .sq_contains = (objobjproc)Document_sq_contains,
};

static PyMappingMethods Document_as_mapping = {
    .mp_length = (lenfunc)Document_sq_length,
    .mp_subscript = (binaryfunc)Document_mp_subscript,
    .mp_ass_subscript = (objobjargproc)Document_mp_ass_subscript,
};

static PyObject *Document_append(nodetree_Document_Object *self, PyObject *item) {
    if (PyUnicode_Check(item) || PyBytes_Check(item)) {
        PyErr_SetString(PyExc_TypeError, "Text nodes can only be added to an Element node.");
        return NULL;
    }

    if (PyObject_TypeCheck(item, &nodetree_Element_Type)) {
        int rc = nodetree_doc_append_elem(self->doc, ((nodetree_Element_Object *)item)->elem);
        if (rc == -2) {
            PyErr_SetString(PyExc_ValueError, "Document already contains a root Element");
            return NULL;
        }
        if (rc < 0) {
            PyErr_SetString(PyExc_ValueError, "error appending Element");
            return NULL;
        }
        Py_RETURN_NONE;
    }

    if (PyObject_TypeCheck(item, &nodetree_Comment_Type)) {
        if (!nodetree_doc_append_comment(self->doc, ((nodetree_Comment_Object *)item)->comment)) {
            PyErr_SetString(PyExc_ValueError, "error appending Comment");
            return NULL;
        }
        Py_RETURN_NONE;
    }

    if (PyObject_TypeCheck(item, &nodetree_PI_Type)) {
        if (!nodetree_doc_append_pi(self->doc, ((nodetree_PI_Object *)item)->pi)) {
            PyErr_SetString(PyExc_ValueError, "error appending ProcessingInstruction");
            return NULL;
        }
        Py_RETURN_NONE;
    }

    PyErr_SetString(PyExc_TypeError, "Unsupported XML type");
    return NULL;
}

static PyObject *Document_pop(nodetree_Document_Object *self, PyObject *args) {
    Py_ssize_t index = -1;
    if (!PyArg_ParseTuple(args, "|n:pop", &index)) {
        return NULL;
    }
    if (nodetree_doc_len(self->doc) == 0) {
        PyErr_SetString(PyExc_IndexError, "pop from empty Document");
        return NULL;
    }
    return wrap_nodetree_child(nodetree_doc_pop(self->doc, (ptrdiff_t)index));
}

static PyObject *Document_root_get(nodetree_Document_Object *self, void *closure) {
    (void)closure;
    NodetreeElement *root = nodetree_doc_root_get(self->doc);
    if (root == NULL) {
        Py_RETURN_NONE;
    }
    nodetree_Element_Object *obj =
        (nodetree_Element_Object *)nodetree_Element_Type.tp_alloc(&nodetree_Element_Type, 0);
    if (obj == NULL) {
        nodetree_elem_free(root);
        return NULL;
    }
    obj->elem = root;
    return (PyObject *)obj;
}

static int Document_root_set(nodetree_Document_Object *self, PyObject *value, void *closure) {
    (void)closure;
    if (value == NULL || value == Py_None) {
        nodetree_doc_root_set(self->doc, NULL);
        return 0;
    }
    if (!PyObject_TypeCheck(value, &nodetree_Element_Type)) {
        PyErr_SetString(PyExc_TypeError, "root attribute must be an Element");
        return -1;
    }
    if (!nodetree_doc_root_set(self->doc, ((nodetree_Element_Object *)value)->elem)) {
        PyErr_SetString(PyExc_ValueError, "failed to set Document.root");
        return -1;
    }
    return 0;
}

static PyMethodDef Document_methods[] = {
    {"append", (PyCFunction)Document_append, METH_O, NULL},
    {"feed", (PyCFunction)Document_feed, METH_VARARGS, NULL},
    {"pop", (PyCFunction)Document_pop, METH_VARARGS, NULL},
    {NULL, NULL, 0, NULL}
};

static PyGetSetDef Document_getset[] = {
    {"root", (getter)Document_root_get, (setter)Document_root_set, NULL, NULL},
    {NULL, NULL, NULL, NULL, NULL}
};

static PyTypeObject nodetree_Document_Type = {
    PyVarObject_HEAD_INIT(NULL, 0)
    .tp_name = "nodetree.Document",
    .tp_basicsize = sizeof(nodetree_Document_Object),
    .tp_itemsize = 0,
    .tp_dealloc = (destructor)Document_dealloc,
    .tp_repr = (reprfunc)Document_str,
    .tp_as_sequence = &Document_as_sequence,
    .tp_as_mapping = &Document_as_mapping,
    .tp_str = (reprfunc)Document_str,
    .tp_flags = Py_TPFLAGS_DEFAULT | Py_TPFLAGS_BASETYPE,
    .tp_methods = Document_methods,
    .tp_getset = Document_getset,
    .tp_new = Document_new,
};

/* ---- Element ---- */

static PyObject *Element_new(PyTypeObject *type, PyObject *args, PyObject *kwds) {
    const char *name = NULL;
    Py_ssize_t name_len = 0;

    if (kwds != NULL && PyDict_GET_SIZE(kwds) != 0) {
        PyErr_SetString(PyExc_TypeError, "Element() takes no keyword arguments");
        return NULL;
    }
    if (!PyArg_ParseTuple(args, "s#:Element", &name, &name_len)) {
        return NULL;
    }

    nodetree_Element_Object *self =
        (nodetree_Element_Object *)type->tp_alloc(type, 0);
    if (self == NULL) {
        return NULL;
    }

    self->elem = nodetree_elem_new((const uint8_t *)name, (size_t)name_len);
    if (self->elem == NULL) {
        Py_DECREF(self);
        PyErr_SetString(PyExc_ValueError, "invalid element name");
        return NULL;
    }

    return (PyObject *)self;
}

static void Element_dealloc(nodetree_Element_Object *self) {
    nodetree_elem_free(self->elem);
    self->elem = NULL;
    Py_TYPE(self)->tp_free((PyObject *)self);
}

static PyObject *Element_str(nodetree_Element_Object *self) {
    return str_from_nodetree(nodetree_elem_to_xml(self->elem));
}

static Py_ssize_t Element_sq_length(nodetree_Element_Object *self) {
    return (Py_ssize_t)nodetree_elem_len(self->elem);
}

static PyObject *Element_append(nodetree_Element_Object *self, PyObject *item) {
    const char *text = NULL;
    Py_ssize_t len = 0;
    int rc = extract_utf8(item, &text, &len);
    if (rc < 0) {
        return NULL;
    }
    if (rc == 0) {
        if (!nodetree_elem_append_text(self->elem, (const uint8_t *)text, (size_t)len)) {
            PyErr_SetString(PyExc_ValueError, "error appending text node");
            return NULL;
        }
        Py_RETURN_NONE;
    }

    if (PyObject_TypeCheck(item, &nodetree_Element_Type)) {
        nodetree_Element_Object *child = (nodetree_Element_Object *)item;
        if (!nodetree_elem_append_elem(self->elem, child->elem)) {
            PyErr_SetString(PyExc_ValueError, "error appending Element");
            return NULL;
        }
        Py_RETURN_NONE;
    }

    if (PyObject_TypeCheck(item, &nodetree_Comment_Type)) {
        if (!nodetree_elem_append_comment(self->elem, ((nodetree_Comment_Object *)item)->comment)) {
            PyErr_SetString(PyExc_ValueError, "error appending Comment");
            return NULL;
        }
        Py_RETURN_NONE;
    }

    if (PyObject_TypeCheck(item, &nodetree_PI_Type)) {
        if (!nodetree_elem_append_pi(self->elem, ((nodetree_PI_Object *)item)->pi)) {
            PyErr_SetString(PyExc_ValueError, "error appending ProcessingInstruction");
            return NULL;
        }
        Py_RETURN_NONE;
    }

    PyErr_SetString(PyExc_TypeError, "Unsupported XML type");
    return NULL;
}

static PyObject *Element_pop(nodetree_Element_Object *self, PyObject *args) {
    Py_ssize_t index = -1;
    if (!PyArg_ParseTuple(args, "|n:pop", &index)) {
        return NULL;
    }
    if (nodetree_elem_len(self->elem) == 0) {
        PyErr_SetString(PyExc_IndexError, "pop from empty Element");
        return NULL;
    }
    return wrap_nodetree_child(nodetree_elem_pop(self->elem, (ptrdiff_t)index));
}

static PyObject *Element_name_get(nodetree_Element_Object *self, void *closure) {
    (void)closure;
    return str_from_nodetree(nodetree_elem_name_get(self->elem));
}

static int Element_name_set(nodetree_Element_Object *self, PyObject *value, void *closure) {
    (void)closure;
    if (value == NULL) {
        PyErr_SetString(PyExc_AttributeError, "cannot delete name attribute");
        return -1;
    }

    const char *text = NULL;
    Py_ssize_t len = 0;
    int rc = extract_utf8(value, &text, &len);
    if (rc < 0) {
        return -1;
    }
    if (rc > 0) {
        PyErr_SetString(PyExc_TypeError, "name attribute must be a string");
        return -1;
    }

    if (!nodetree_elem_name_set(self->elem, (const uint8_t *)text, (size_t)len)) {
        PyErr_SetString(PyExc_ValueError, "invalid element name");
        return -1;
    }
    return 0;
}

static int Element_sq_contains(nodetree_Element_Object *self, PyObject *key) {
    const char *k = NULL;
    Py_ssize_t klen = 0;
    int rc = extract_utf8(key, &k, &klen);
    if (rc < 0) {
        return -1;
    }
    if (rc == 0) {
        return nodetree_elem_attr_has(self->elem, (const uint8_t *)k, (size_t)klen) ? 1 : 0;
    }
    return 0;
}

static PyObject *Element_sq_item(nodetree_Element_Object *self, Py_ssize_t index) {
    return wrap_nodetree_child(nodetree_elem_child_get(self->elem, (ptrdiff_t)index));
}

static int Element_sq_ass_item(nodetree_Element_Object *self, Py_ssize_t index, PyObject *value) {
    if (value == NULL) {
        if (!nodetree_elem_child_del(self->elem, (ptrdiff_t)index)) {
            PyErr_SetString(PyExc_IndexError, "child index out of range");
            return -1;
        }
        return 0;
    }

    const char *text = NULL;
    Py_ssize_t len = 0;
    int rc = extract_utf8(value, &text, &len);
    if (rc < 0) {
        return -1;
    }
    if (rc == 0) {
        if (!nodetree_elem_child_set_text(
                self->elem, (ptrdiff_t)index, (const uint8_t *)text, (size_t)len)) {
            PyErr_SetString(PyExc_IndexError, "child index out of range");
            return -1;
        }
        return 0;
    }

    if (PyObject_TypeCheck(value, &nodetree_Element_Type)) {
        if (!nodetree_elem_child_set_elem(
                self->elem, (ptrdiff_t)index, ((nodetree_Element_Object *)value)->elem)) {
            PyErr_SetString(PyExc_IndexError, "child index out of range");
            return -1;
        }
        return 0;
    }

    if (PyObject_TypeCheck(value, &nodetree_Comment_Type)) {
        if (!nodetree_elem_child_set_comment(
                self->elem, (ptrdiff_t)index, ((nodetree_Comment_Object *)value)->comment)) {
            PyErr_SetString(PyExc_IndexError, "child index out of range");
            return -1;
        }
        return 0;
    }

    if (PyObject_TypeCheck(value, &nodetree_PI_Type)) {
        if (!nodetree_elem_child_set_pi(
                self->elem, (ptrdiff_t)index, ((nodetree_PI_Object *)value)->pi)) {
            PyErr_SetString(PyExc_IndexError, "child index out of range");
            return -1;
        }
        return 0;
    }

    PyErr_SetString(PyExc_TypeError, "Unsupported XML type");
    return -1;
}

static PyObject *Element_mp_subscript(nodetree_Element_Object *self, PyObject *key) {
    if (PyIndex_Check(key)) {
        Py_ssize_t idx = PyNumber_AsSsize_t(key, PyExc_IndexError);
        if (idx == -1 && PyErr_Occurred()) {
            return NULL;
        }
        return Element_sq_item(self, idx);
    }

    const char *k = NULL;
    Py_ssize_t klen = 0;
    int rc = extract_utf8(key, &k, &klen);
    if (rc < 0) {
        return NULL;
    }
    if (rc == 0) {
        NodetreeStr val = nodetree_elem_attr_get(self->elem, (const uint8_t *)k, (size_t)klen);
        if (val.ptr == NULL) {
            PyErr_SetObject(PyExc_KeyError, key);
            return NULL;
        }
        return str_from_nodetree(val);
    }
    PyErr_SetString(PyExc_TypeError, "Element subscript key must be an int or string");
    return NULL;
}

static int Element_mp_ass_subscript(nodetree_Element_Object *self, PyObject *key, PyObject *value) {
    if (PyIndex_Check(key)) {
        Py_ssize_t idx = PyNumber_AsSsize_t(key, PyExc_IndexError);
        if (idx == -1 && PyErr_Occurred()) {
            return -1;
        }
        return Element_sq_ass_item(self, idx, value);
    }

    const char *k = NULL;
    Py_ssize_t klen = 0;
    int rc = extract_utf8(key, &k, &klen);
    if (rc < 0) {
        return -1;
    }
    if (rc > 0) {
        PyErr_SetString(PyExc_TypeError, "Element subscript key must be an int or string");
        return -1;
    }

    if (value == NULL) {
        if (!nodetree_elem_attr_del(self->elem, (const uint8_t *)k, (size_t)klen)) {
            PyErr_SetObject(PyExc_KeyError, key);
            return -1;
        }
        return 0;
    }

    const char *v = NULL;
    Py_ssize_t vlen = 0;
    rc = extract_utf8(value, &v, &vlen);
    if (rc < 0) {
        return -1;
    }
    if (rc > 0) {
        PyErr_SetString(PyExc_TypeError, "attribute value must be a string");
        return -1;
    }

    if (!nodetree_elem_attr_set(self->elem, (const uint8_t *)k, (size_t)klen,
                                (const uint8_t *)v, (size_t)vlen)) {
        PyErr_SetString(PyExc_ValueError, "invalid attribute name or value");
        return -1;
    }
    return 0;
}

static PySequenceMethods Element_as_sequence = {
    .sq_length = (lenfunc)Element_sq_length,
    .sq_item = (ssizeargfunc)Element_sq_item,
    .sq_ass_item = (ssizeobjargproc)Element_sq_ass_item,
    .sq_contains = (objobjproc)Element_sq_contains,
};

static PyMappingMethods Element_as_mapping = {
    .mp_length = (lenfunc)Element_sq_length,
    .mp_subscript = (binaryfunc)Element_mp_subscript,
    .mp_ass_subscript = (objobjargproc)Element_mp_ass_subscript,
};

static PyMethodDef Element_methods[] = {
    {"append", (PyCFunction)Element_append, METH_O, NULL},
    {"pop", (PyCFunction)Element_pop, METH_VARARGS, NULL},
    {NULL, NULL, 0, NULL}
};

static PyGetSetDef Element_getset[] = {
    {"name", (getter)Element_name_get, (setter)Element_name_set, NULL, NULL},
    {NULL, NULL, NULL, NULL, NULL}
};

static PyTypeObject nodetree_Element_Type = {
    PyVarObject_HEAD_INIT(NULL, 0)
    .tp_name = "nodetree.Element",
    .tp_basicsize = sizeof(nodetree_Element_Object),
    .tp_itemsize = 0,
    .tp_dealloc = (destructor)Element_dealloc,
    .tp_repr = (reprfunc)Element_str,
    .tp_as_sequence = &Element_as_sequence,
    .tp_as_mapping = &Element_as_mapping,
    .tp_str = (reprfunc)Element_str,
    .tp_flags = Py_TPFLAGS_DEFAULT | Py_TPFLAGS_BASETYPE,
    .tp_methods = Element_methods,
    .tp_getset = Element_getset,
    .tp_new = Element_new,
};

/* ---- Comment ---- */

static PyObject *Comment_new(PyTypeObject *type, PyObject *args, PyObject *kwds) {
    const char *content = NULL;
    Py_ssize_t len = 0;

    if (kwds != NULL && PyDict_GET_SIZE(kwds) != 0) {
        PyErr_SetString(PyExc_TypeError, "Comment() takes no keyword arguments");
        return NULL;
    }
    if (!PyArg_ParseTuple(args, "s#:Comment", &content, &len)) {
        return NULL;
    }

    nodetree_Comment_Object *self =
        (nodetree_Comment_Object *)type->tp_alloc(type, 0);
    if (self == NULL) {
        return NULL;
    }

    self->comment = nodetree_comment_new((const uint8_t *)content, (size_t)len);
    if (self->comment == NULL) {
        Py_DECREF(self);
        return PyErr_NoMemory();
    }

    return (PyObject *)self;
}

static void Comment_dealloc(nodetree_Comment_Object *self) {
    nodetree_comment_free(self->comment);
    self->comment = NULL;
    Py_TYPE(self)->tp_free((PyObject *)self);
}

static PyObject *Comment_str(nodetree_Comment_Object *self) {
    return str_from_nodetree(nodetree_comment_to_xml(self->comment));
}

static PyTypeObject nodetree_Comment_Type = {
    PyVarObject_HEAD_INIT(NULL, 0)
    .tp_name = "nodetree.Comment",
    .tp_basicsize = sizeof(nodetree_Comment_Object),
    .tp_itemsize = 0,
    .tp_dealloc = (destructor)Comment_dealloc,
    .tp_repr = (reprfunc)Comment_str,
    .tp_str = (reprfunc)Comment_str,
    .tp_flags = Py_TPFLAGS_DEFAULT | Py_TPFLAGS_BASETYPE,
    .tp_new = Comment_new,
};

/* ---- ProcessingInstruction ---- */

static PyObject *PI_new(PyTypeObject *type, PyObject *args, PyObject *kwds) {
    const char *name = NULL;
    Py_ssize_t name_len = 0;
    const char *content = NULL;
    Py_ssize_t content_len = 0;

    if (kwds != NULL && PyDict_GET_SIZE(kwds) != 0) {
        PyErr_SetString(PyExc_TypeError, "ProcessingInstruction() takes no keyword arguments");
        return NULL;
    }
    if (!PyArg_ParseTuple(args, "s#|z#:ProcessingInstruction",
                          &name, &name_len, &content, &content_len)) {
        return NULL;
    }

    nodetree_PI_Object *self =
        (nodetree_PI_Object *)type->tp_alloc(type, 0);
    if (self == NULL) {
        return NULL;
    }

    self->pi = nodetree_pi_new((const uint8_t *)name, (size_t)name_len,
                              (const uint8_t *)content, (size_t)content_len);
    if (self->pi == NULL) {
        Py_DECREF(self);
        PyErr_SetString(PyExc_ValueError, "invalid processing instruction");
        return NULL;
    }

    return (PyObject *)self;
}

static void PI_dealloc(nodetree_PI_Object *self) {
    nodetree_pi_free(self->pi);
    self->pi = NULL;
    Py_TYPE(self)->tp_free((PyObject *)self);
}

static PyObject *PI_str(nodetree_PI_Object *self) {
    return str_from_nodetree(nodetree_pi_to_xml(self->pi));
}

static PyObject *PI_name_get(nodetree_PI_Object *self, void *closure) {
    (void)closure;
    return str_from_nodetree(nodetree_pi_name_get(self->pi));
}

static int PI_name_set(nodetree_PI_Object *self, PyObject *value, void *closure) {
    (void)closure;
    if (value == NULL) {
        PyErr_SetString(PyExc_AttributeError, "cannot delete name property");
        return -1;
    }

    const char *text = NULL;
    Py_ssize_t len = 0;
    int rc = extract_utf8(value, &text, &len);
    if (rc < 0) {
        return -1;
    }
    if (rc > 0) {
        PyErr_SetString(PyExc_TypeError, "name property must be a string");
        return -1;
    }

    if (!nodetree_pi_name_set(self->pi, (const uint8_t *)text, (size_t)len)) {
        PyErr_SetString(PyExc_ValueError, "invalid processing instruction name");
        return -1;
    }
    return 0;
}

static PyObject *PI_content_get(nodetree_PI_Object *self, void *closure) {
    (void)closure;
    NodetreeStr content = nodetree_pi_content_get(self->pi);
    if (content.ptr == NULL) {
        Py_RETURN_NONE;
    }
    return str_from_nodetree(content);
}

static int PI_content_set(nodetree_PI_Object *self, PyObject *value, void *closure) {
    (void)closure;
    if (value == NULL || value == Py_None) {
        nodetree_pi_content_set(self->pi, NULL, 0);
        return 0;
    }

    const char *text = NULL;
    Py_ssize_t len = 0;
    int rc = extract_utf8(value, &text, &len);
    if (rc < 0) {
        return -1;
    }
    if (rc > 0) {
        PyErr_SetString(PyExc_TypeError, "content must be a string");
        return -1;
    }

    if (!nodetree_pi_content_set(self->pi, (const uint8_t *)text, (size_t)len)) {
        PyErr_SetString(PyExc_ValueError, "invalid processing instruction content");
        return -1;
    }
    return 0;
}

static PyGetSetDef PI_getset[] = {
    {"content", (getter)PI_content_get, (setter)PI_content_set, NULL, NULL},
    {"name", (getter)PI_name_get, (setter)PI_name_set, NULL, NULL},
    {NULL, NULL, NULL, NULL, NULL}
};

static PyTypeObject nodetree_PI_Type = {
    PyVarObject_HEAD_INIT(NULL, 0)
    .tp_name = "nodetree.ProcessingInstruction",
    .tp_basicsize = sizeof(nodetree_PI_Object),
    .tp_itemsize = 0,
    .tp_dealloc = (destructor)PI_dealloc,
    .tp_repr = (reprfunc)PI_str,
    .tp_str = (reprfunc)PI_str,
    .tp_flags = Py_TPFLAGS_DEFAULT | Py_TPFLAGS_BASETYPE,
    .tp_getset = PI_getset,
    .tp_new = PI_new,
};

/* ---- Module ---- */

static PyMethodDef nodetree_methods[] = {
    {NULL, NULL, 0, NULL}
};

static struct PyModuleDef nodetree_module = {
    PyModuleDef_HEAD_INIT,
    .m_name = "nodetree",
    .m_doc = NULL,
    .m_size = 0,
    .m_methods = nodetree_methods,
};

PyMODINIT_FUNC PyInit_nodetree(void) {
    nodetree_Document_Type.tp_doc = nodetree_doc_doc();
    Document_methods[0].ml_doc = nodetree_doc_append_doc();
    Document_methods[1].ml_doc = nodetree_doc_feed_doc();
    Document_methods[2].ml_doc = nodetree_doc_pop_doc();
    Document_getset[0].doc = nodetree_doc_root_doc();
    if (PyType_Ready(&nodetree_Document_Type) < 0) {
        return NULL;
    }

    nodetree_Element_Type.tp_doc = nodetree_elem_doc();
    Element_methods[0].ml_doc = nodetree_elem_append_doc();
    Element_methods[1].ml_doc = nodetree_elem_pop_doc();
    Element_getset[0].doc = nodetree_elem_name_doc();
    if (PyType_Ready(&nodetree_Element_Type) < 0) {
        return NULL;
    }

    nodetree_Comment_Type.tp_doc = nodetree_comment_doc();
    if (PyType_Ready(&nodetree_Comment_Type) < 0) {
        return NULL;
    }

    nodetree_PI_Type.tp_doc = nodetree_pi_doc();
    PI_getset[0].doc = nodetree_pi_content_doc();
    PI_getset[1].doc = nodetree_pi_name_doc();
    if (PyType_Ready(&nodetree_PI_Type) < 0) {
        return NULL;
    }

    nodetree_module.m_doc = nodetree_doc();
    PyObject *module = PyModule_Create(&nodetree_module);
    if (module == NULL) {
        return NULL;
    }

    if (PyModule_AddStringConstant(module, "__credits__", nodetree_credits()) < 0 ||
        PyModule_AddStringConstant(module, "__version__", nodetree_version()) < 0 ||
        PyModule_AddType(module, &nodetree_Document_Type) < 0 ||
        PyModule_AddType(module, &nodetree_Element_Type) < 0 ||
        PyModule_AddType(module, &nodetree_Comment_Type) < 0 ||
        PyModule_AddType(module, &nodetree_PI_Type) < 0) {
        Py_DECREF(module);
        return NULL;
    }

    return module;
}
