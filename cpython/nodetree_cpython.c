#define PY_SSIZE_T_CLEAN
#include <Python.h>
#include <stdlib.h>
#include <string.h>

#include "nodetree_ffi.h"

/* ---- Type registry & generic object ---- */

#define MAX_NODETREE_TYPES 64
#define MAX_CALL_ARGS 8

typedef struct {
    const NodetreeTypeDef *def;
    PyTypeObject *py_type;
} TypeEntry;

static TypeEntry g_types[MAX_NODETREE_TYPES];
static size_t g_type_count = 0;

typedef struct {
    PyObject_HEAD
    const NodetreeTypeDef *def;
    void *handle;
    PyObject *stream;
} nodetree_Object;

static int register_type_mapping(const NodetreeTypeDef *def, PyTypeObject *py_type) {
    if (g_type_count >= MAX_NODETREE_TYPES) {
        PyErr_SetString(PyExc_RuntimeError, "too many nodetree types");
        return -1;
    }
    g_types[g_type_count].def = def;
    g_types[g_type_count].py_type = py_type;
    g_type_count++;
    return 0;
}

static const NodetreeTypeDef *find_type_def(const PyTypeObject *py_type) {
    for (const PyTypeObject *tp = py_type; tp != NULL; tp = tp->tp_base) {
        for (size_t i = 0; i < g_type_count; i++) {
            if (g_types[i].py_type == tp) {
                return g_types[i].def;
            }
        }
    }
    return NULL;
}

static PyTypeObject *find_py_type(const NodetreeTypeDef *def) {
    for (size_t i = 0; i < g_type_count; i++) {
        if (g_types[i].def == def) {
            return g_types[i].py_type;
        }
    }
    return NULL;
}

static PyTypeObject *find_py_type_by_name(const char *full_name) {
    for (size_t i = 0; i < g_type_count; i++) {
        if (g_types[i].def != NULL && strcmp(g_types[i].def->full_name, full_name) == 0) {
            return g_types[i].py_type;
        }
    }
    return NULL;
}

static int is_nodetree_instance(PyObject *obj) {
    PyTypeObject *tp = Py_TYPE(obj);
    return find_type_def(tp) != NULL;
}

/* ---- Value marshaling & error mapping ---- */

static void set_py_error(NodetreeErr err, const char *msg) {
    if (err == NODETREE_ERR_PY) {
        if (!PyErr_Occurred()) {
            PyErr_SetString(PyExc_RuntimeError, msg != NULL ? msg : "python callback error");
        }
        return;
    }
    const char *text = msg != NULL ? msg : "nodetree error";
    switch (err) {
        case NODETREE_ERR_TYPE:
            PyErr_SetString(PyExc_TypeError, text);
            break;
        case NODETREE_ERR_VALUE:
            PyErr_SetString(PyExc_ValueError, text);
            break;
        case NODETREE_ERR_KEY:
            PyErr_SetString(PyExc_KeyError, text);
            break;
        case NODETREE_ERR_INDEX:
            PyErr_SetString(PyExc_IndexError, text);
            break;
        case NODETREE_ERR_ATTR:
            PyErr_SetString(PyExc_AttributeError, text);
            break;
        case NODETREE_ERR_MEMORY:
            PyErr_NoMemory();
            break;
        case NODETREE_ERR_SAX: {
            PyTypeObject *tp = find_py_type_by_name("nodetree.sax.SAXException");
            PyErr_SetString(tp != NULL ? (PyObject *)tp : PyExc_RuntimeError, text);
            break;
        }
        case NODETREE_ERR_SAX_NOT_RECOGNIZED: {
            PyTypeObject *tp = find_py_type_by_name("nodetree.sax.SAXNotRecognizedException");
            PyErr_SetString(tp != NULL ? (PyObject *)tp : PyExc_RuntimeError, text);
            break;
        }
        case NODETREE_ERR_SAX_NOT_SUPPORTED: {
            PyTypeObject *tp = find_py_type_by_name("nodetree.sax.SAXNotSupportedException");
            PyErr_SetString(tp != NULL ? (PyObject *)tp : PyExc_RuntimeError, text);
            break;
        }
        case NODETREE_ERR_SAX_READER_NOT_AVAILABLE: {
            PyTypeObject *tp = find_py_type_by_name("nodetree.sax.SAXReaderNotAvailable");
            PyErr_SetString(tp != NULL ? (PyObject *)tp : PyExc_RuntimeError, text);
            break;
        }
        default:
            PyErr_SetString(PyExc_RuntimeError, text);
            break;
    }
}

static PyObject *str_from_val(NodetreeVal val) {
    if (val.ptr == NULL) {
        return PyUnicode_FromString("");
    }
    PyObject *ret = PyUnicode_FromStringAndSize((const char *)val.ptr, (Py_ssize_t)val.len);
    NodetreeStr s = {(uint8_t *)val.ptr, val.len, val.cap};
    nodetree_str_free(s);
    return ret;
}

static int py_to_val(PyObject *obj, NodetreeVal *out) {
    memset(out, 0, sizeof(*out));
    if (obj == NULL || obj == Py_None) {
        out->tag = NODETREE_VAL_NONE;
        return 0;
    }
    if (PyBool_Check(obj)) {
        out->tag = NODETREE_VAL_BOOL;
        out->int_val = (obj == Py_True) ? 1 : 0;
        return 0;
    }
    if (PyLong_Check(obj)) {
        Py_ssize_t v = PyLong_AsSsize_t(obj);
        if (v == -1 && PyErr_Occurred()) {
            return -1;
        }
        out->tag = NODETREE_VAL_INT;
        out->int_val = (ptrdiff_t)v;
        return 0;
    }
    if (PyUnicode_Check(obj)) {
        Py_ssize_t len = 0;
        const char *ptr = PyUnicode_AsUTF8AndSize(obj, &len);
        if (ptr == NULL) {
            return -1;
        }
        out->tag = NODETREE_VAL_STR;
        out->ptr = (void *)ptr;
        out->len = (size_t)len;
        return 0;
    }
    if (PyBytes_Check(obj)) {
        char *ptr = NULL;
        Py_ssize_t len = 0;
        if (PyBytes_AsStringAndSize(obj, &ptr, &len) < 0) {
            return -1;
        }
        out->tag = NODETREE_VAL_BYTES;
        out->ptr = (void *)ptr;
        out->len = (size_t)len;
        return 0;
    }
    if (is_nodetree_instance(obj)) {
        const NodetreeTypeDef *def = find_type_def(Py_TYPE(obj));
        if (def != NULL && !def->is_exception) {
            nodetree_Object *nobj = (nodetree_Object *)obj;
            out->tag = NODETREE_VAL_OBJ;
            out->ptr = nobj->handle;
            out->len = (size_t)obj;
            out->type_def = nobj->def;
            return 0;
        }
    }
    out->tag = NODETREE_VAL_PYOBJ;
    out->ptr = (void *)obj;
    out->cap = 0;
    return 0;
}

static PyObject *val_to_py(NodetreeVal val) {
    switch (val.tag) {
        case NODETREE_VAL_NONE:
            Py_RETURN_NONE;
        case NODETREE_VAL_BOOL:
            return PyBool_FromLong(val.int_val != 0);
        case NODETREE_VAL_INT:
            return PyLong_FromSsize_t((Py_ssize_t)val.int_val);
        case NODETREE_VAL_STR:
            if (val.cap == 0) {
                if (val.ptr == NULL) {
                    return PyUnicode_FromString("");
                }
                return PyUnicode_FromStringAndSize((const char *)val.ptr, (Py_ssize_t)val.len);
            }
            return str_from_val(val);
        case NODETREE_VAL_BYTES: {
            if (val.ptr == NULL) {
                return PyBytes_FromStringAndSize("", 0);
            }
            PyObject *ret = PyBytes_FromStringAndSize((const char *)val.ptr, (Py_ssize_t)val.len);
            if (val.cap > 0) {
                NodetreeStr s = {(uint8_t *)val.ptr, val.len, val.cap};
                nodetree_str_free(s);
            }
            return ret;
        }
        case NODETREE_VAL_OBJ: {
            if (val.len != 0) {
                return Py_NewRef((PyObject *)val.len);
            }
            PyTypeObject *py_type = find_py_type(val.type_def);
            if (py_type == NULL) {
                if (val.type_def != NULL && val.type_def->free_fn != NULL) {
                    val.type_def->free_fn(val.ptr);
                }
                PyErr_SetString(PyExc_RuntimeError, "unregistered nodetree type");
                return NULL;
            }
            nodetree_Object *obj = (nodetree_Object *)py_type->tp_alloc(py_type, 0);
            if (obj == NULL) {
                if (val.type_def->free_fn != NULL) {
                    val.type_def->free_fn(val.ptr);
                }
                return NULL;
            }
            obj->def = val.type_def;
            obj->handle = val.ptr;
            obj->stream = NULL;
            return (PyObject *)obj;
        }
        case NODETREE_VAL_PYOBJ:
            if (val.ptr == NULL) {
                Py_RETURN_NONE;
            }
            if (val.cap != 0) {
                return (PyObject *)val.ptr;
            }
            return Py_NewRef((PyObject *)val.ptr);
        default:
            PyErr_SetString(PyExc_RuntimeError, "unsupported return value");
            return NULL;
    }
}

static PyObject *result_to_py(NodetreeResult res) {
    if (res.err != NODETREE_OK) {
        set_py_error(res.err, res.msg);
        return NULL;
    }
    return val_to_py(res.val);
}

static int marshal_call_args(PyObject *args, Py_ssize_t arg_offset, PyObject *kwds,
                             const char *const *kw_names, const char *fn_name,
                             NodetreeVal *argv, size_t *out_argc) {
    Py_ssize_t pos_argc = PyTuple_GET_SIZE(args) - arg_offset;
    if (pos_argc < 0) {
        pos_argc = 0;
    }
    if (pos_argc > MAX_CALL_ARGS) {
        PyErr_SetString(PyExc_TypeError, "too many arguments");
        return -1;
    }
    if (kw_names == NULL) {
        if (kwds != NULL && PyDict_GET_SIZE(kwds) != 0) {
            PyErr_Format(PyExc_TypeError, "%s() takes no keyword arguments", fn_name);
            return -1;
        }
        for (Py_ssize_t i = 0; i < pos_argc; i++) {
            if (py_to_val(PyTuple_GET_ITEM(args, arg_offset + i), &argv[i]) < 0) {
                return -1;
            }
        }
        *out_argc = (size_t)pos_argc;
        return 0;
    }

    size_t n_kw = 0;
    while (kw_names[n_kw] != NULL && n_kw < MAX_CALL_ARGS) {
        n_kw++;
    }
    if ((size_t)pos_argc > n_kw) {
        PyErr_Format(PyExc_TypeError, "%s() takes at most %zu arguments (%zd given)",
                     fn_name, n_kw, pos_argc);
        return -1;
    }
    for (size_t i = 0; i < n_kw; i++) {
        memset(&argv[i], 0, sizeof(argv[i]));
        argv[i].tag = NODETREE_VAL_UNSET;
    }
    for (Py_ssize_t i = 0; i < pos_argc; i++) {
        if (py_to_val(PyTuple_GET_ITEM(args, arg_offset + i), &argv[i]) < 0) {
            return -1;
        }
    }
    size_t max_argc = (size_t)pos_argc;
    if (kwds != NULL && PyDict_GET_SIZE(kwds) > 0) {
        PyObject *key = NULL;
        PyObject *val = NULL;
        Py_ssize_t pos = 0;
        while (PyDict_Next(kwds, &pos, &key, &val)) {
            const char *kname = PyUnicode_AsUTF8(key);
            if (kname == NULL) {
                return -1;
            }
            size_t found = n_kw;
            for (size_t i = 0; i < n_kw; i++) {
                if (strcmp(kw_names[i], kname) == 0) {
                    found = i;
                    break;
                }
            }
            if (found == n_kw) {
                PyErr_Format(PyExc_TypeError, "%s() got an unexpected keyword argument '%s'",
                             fn_name, kname);
                return -1;
            }
            if (argv[found].tag != NODETREE_VAL_UNSET) {
                PyErr_Format(PyExc_TypeError, "%s() got multiple values for argument '%s'",
                             fn_name, kname);
                return -1;
            }
            if (py_to_val(val, &argv[found]) < 0) {
                return -1;
            }
            if (found + 1 > max_argc) {
                max_argc = found + 1;
            }
        }
    }
    *out_argc = max_argc;
    return 0;
}

/* ---- Generic type slots ---- */

static PyObject *generic_new(PyTypeObject *type, PyObject *args, PyObject *kwds) {
    const NodetreeTypeDef *def = find_type_def(type);
    if (def == NULL || def->new_fn == NULL) {
        PyErr_SetString(PyExc_TypeError, "cannot instantiate type");
        return NULL;
    }

    NodetreeVal argv[MAX_CALL_ARGS];
    size_t argc = 0;
    PyObject *owned_content = NULL;
    PyObject *stream_ref = NULL;

    if (def->accepts_stream && PyTuple_GET_SIZE(args) == 1 &&
        (kwds == NULL || PyDict_GET_SIZE(kwds) == 0)) {
        PyObject *arg = PyTuple_GET_ITEM(args, 0);
        if (arg != Py_None && !PyUnicode_Check(arg) && !PyBytes_Check(arg) &&
            PyObject_HasAttrString(arg, "read")) {
            argc = 1;
            if (PyObject_HasAttrString(arg, "at_eof")) {
                memset(&argv[0], 0, sizeof(argv[0]));
                argv[0].tag = NODETREE_VAL_STREAM;
                stream_ref = Py_NewRef(arg);
            } else {
                owned_content = PyObject_CallMethod(arg, "read", NULL);
                if (owned_content == NULL) {
                    return NULL;
                }
                if (!PyUnicode_Check(owned_content) && !PyBytes_Check(owned_content)) {
                    Py_DECREF(owned_content);
                    PyErr_SetString(PyExc_TypeError, "stream.read() must return str or bytes");
                    return NULL;
                }
                if (py_to_val(owned_content, &argv[0]) < 0) {
                    Py_DECREF(owned_content);
                    return NULL;
                }
            }
            goto call_new;
        }
    }

    if (marshal_call_args(args, 0, kwds, def->new_kw_names, def->name, argv, &argc) < 0) {
        return NULL;
    }

call_new:;
    NodetreeResult res = def->new_fn(argc, argc > 0 ? argv : NULL);
    Py_XDECREF(owned_content);
    if (res.err != NODETREE_OK) {
        Py_XDECREF(stream_ref);
        set_py_error(res.err, res.msg);
        return NULL;
    }

    nodetree_Object *self = (nodetree_Object *)type->tp_alloc(type, 0);
    if (self == NULL) {
        Py_XDECREF(stream_ref);
        if (def->free_fn != NULL) {
            def->free_fn(res.val.ptr);
        }
        return NULL;
    }
    self->def = def;
    self->handle = res.val.ptr;
    self->stream = stream_ref;
    return (PyObject *)self;
}

static int generic_init(PyObject *self, PyObject *args, PyObject *kwds) {
    (void)args;
    (void)kwds;
    const NodetreeTypeDef *def = find_type_def(Py_TYPE(self));
    if (def != NULL && def->init_fn != NULL) {
        NodetreeVal v;
        memset(&v, 0, sizeof(v));
        v.tag = NODETREE_VAL_PYOBJ;
        v.ptr = (void *)self;
        NodetreeResult res = def->init_fn(((nodetree_Object *)self)->handle, 1, &v);
        if (res.err != NODETREE_OK) {
            set_py_error(res.err, res.msg);
            return -1;
        }
    }
    return 0;
}

static int exception_init(PyObject *self, PyObject *args, PyObject *kwds) {
    const NodetreeTypeDef *def = find_type_def(Py_TYPE(self));
    if (def != NULL && def->init_fn != NULL) {
        NodetreeVal argv[MAX_CALL_ARGS];
        size_t argc = 0;
        if (marshal_call_args(args, 0, kwds, def->new_kw_names, def->name, argv, &argc) < 0) {
            return -1;
        }
        NodetreeResult res = def->init_fn((void *)self, argc, argc > 0 ? argv : NULL);
        if (res.err != NODETREE_OK) {
            set_py_error(res.err, res.msg);
            return -1;
        }
        return 0;
    }
    return ((PyTypeObject *)PyExc_Exception)->tp_init(self, args, kwds);
}

static PyObject *exception_str(PyObject *self) {
    const NodetreeTypeDef *def = find_type_def(Py_TYPE(self));
    if (def != NULL && def->str_fn != NULL) {
        return result_to_py(def->str_fn((const void *)self));
    }
    return ((PyTypeObject *)PyExc_Exception)->tp_str(self);
}

static void generic_dealloc(nodetree_Object *self) {
    Py_CLEAR(self->stream);
    if (self->handle != NULL && self->def != NULL && self->def->free_fn != NULL) {
        self->def->free_fn(self->handle);
        self->handle = NULL;
    }
    PyTypeObject *tp = Py_TYPE(self);
    tp->tp_free((PyObject *)self);
}

static PyObject *generic_str(nodetree_Object *self) {
    if (self->def == NULL || self->def->str_fn == NULL) {
        return PyUnicode_FromFormat("<%s object at %p>", Py_TYPE(self)->tp_name, self);
    }
    return result_to_py(self->def->str_fn(self->handle));
}

static Py_ssize_t generic_len(nodetree_Object *self) {
    if (self->def == NULL || self->def->len_fn == NULL) {
        PyErr_SetString(PyExc_TypeError, "object has no len()");
        return -1;
    }
    return (Py_ssize_t)self->def->len_fn(self->handle);
}

static int generic_contains(nodetree_Object *self, PyObject *key) {
    if (self->def == NULL || self->def->contains_fn == NULL) {
        PyErr_SetString(PyExc_TypeError, "argument is not iterable");
        return -1;
    }
    NodetreeVal k;
    if (py_to_val(key, &k) < 0) {
        PyErr_Clear();
        return 0;
    }
    NodetreeResult res = self->def->contains_fn(self->handle, &k);
    if (res.err != NODETREE_OK) {
        set_py_error(res.err, res.msg);
        return -1;
    }
    return res.val.int_val != 0 ? 1 : 0;
}

static PyObject *generic_sq_item(nodetree_Object *self, Py_ssize_t index) {
    NodetreeVal k = {.tag = NODETREE_VAL_INT, .int_val = (ptrdiff_t)index};
    return result_to_py(self->def->getitem_fn(self->handle, &k));
}

static int generic_sq_ass_item(nodetree_Object *self, Py_ssize_t index, PyObject *value) {
    NodetreeVal k = {.tag = NODETREE_VAL_INT, .int_val = (ptrdiff_t)index};
    NodetreeVal v;
    NodetreeVal *vp = NULL;
    if (value != NULL) {
        if (py_to_val(value, &v) < 0) {
            return -1;
        }
        vp = &v;
    }
    NodetreeResult res = self->def->setitem_fn(self->handle, &k, vp);
    if (res.err != NODETREE_OK) {
        set_py_error(res.err, res.msg);
        return -1;
    }
    return 0;
}

static PyObject *generic_mp_subscript(nodetree_Object *self, PyObject *key) {
    NodetreeVal k;
    if (py_to_val(key, &k) < 0) {
        return NULL;
    }
    return result_to_py(self->def->getitem_fn(self->handle, &k));
}

static int generic_mp_ass_subscript(nodetree_Object *self, PyObject *key, PyObject *value) {
    NodetreeVal k;
    if (py_to_val(key, &k) < 0) {
        return -1;
    }
    NodetreeVal v;
    NodetreeVal *vp = NULL;
    if (value != NULL) {
        if (py_to_val(value, &v) < 0) {
            return -1;
        }
        vp = &v;
    }
    NodetreeResult res = self->def->setitem_fn(self->handle, &k, vp);
    if (res.err != NODETREE_OK) {
        set_py_error(res.err, res.msg);
        return -1;
    }
    return 0;
}

static PyObject *generic_prop_get(nodetree_Object *self, void *closure) {
    const NodetreePropDef *prop = (const NodetreePropDef *)closure;
    if (prop->get == NULL) {
        PyErr_SetString(PyExc_AttributeError, "unreadable attribute");
        return NULL;
    }
    return result_to_py(prop->get(self->handle));
}

static int generic_prop_set(nodetree_Object *self, PyObject *value, void *closure) {
    const NodetreePropDef *prop = (const NodetreePropDef *)closure;
    if (prop->set == NULL) {
        PyErr_SetString(PyExc_AttributeError, "read-only attribute");
        return -1;
    }
    NodetreeVal v;
    NodetreeVal *vp = NULL;
    if (value != NULL) {
        if (py_to_val(value, &v) < 0) {
            return -1;
        }
        vp = &v;
    }
    NodetreeResult res = prop->set(self->handle, vp);
    if (res.err != NODETREE_OK) {
        set_py_error(res.err, res.msg);
        return -1;
    }
    return 0;
}

/* ---- Generic method descriptor ---- */

typedef struct {
    PyObject_HEAD
    const NodetreeMethodDef *def;
} nodetree_MethodDescr;

static PyObject *method_descr_get(nodetree_MethodDescr *descr, PyObject *obj, PyObject *type) {
    (void)type;
    if (obj == NULL || obj == Py_None) {
        return Py_NewRef((PyObject *)descr);
    }
    return PyMethod_New((PyObject *)descr, obj);
}

static PyObject *method_descr_call(nodetree_MethodDescr *descr, PyObject *args, PyObject *kwds) {
    Py_ssize_t total = PyTuple_GET_SIZE(args);
    if (total < 1) {
        PyErr_Format(PyExc_TypeError, "%s() missing self argument", descr->def->name);
        return NULL;
    }
    PyObject *self_obj = PyTuple_GET_ITEM(args, 0);
    const NodetreeTypeDef *def = find_type_def(Py_TYPE(self_obj));
    if (def == NULL) {
        PyErr_SetString(PyExc_TypeError, "invalid self argument");
        return NULL;
    }
    void *handle = def->is_exception ? (void *)self_obj : ((nodetree_Object *)self_obj)->handle;
    NodetreeVal argv[MAX_CALL_ARGS];
    size_t argc = 0;
    if (marshal_call_args(args, 1, kwds, descr->def->kw_names, descr->def->name, argv, &argc) < 0) {
        return NULL;
    }
    return result_to_py(descr->def->func(handle, argc, argc > 0 ? argv : NULL));
}

static PyObject *module_func_call(PyObject *self, PyObject *args, PyObject *kwds) {
    nodetree_MethodDescr *descr = (nodetree_MethodDescr *)self;
    NodetreeVal argv[MAX_CALL_ARGS];
    size_t argc = 0;
    if (marshal_call_args(args, 0, kwds, descr->def->kw_names, descr->def->name, argv, &argc) < 0) {
        return NULL;
    }
    return result_to_py(descr->def->func(NULL, argc, argc > 0 ? argv : NULL));
}

static PyObject *method_descr_doc(nodetree_MethodDescr *descr, void *closure) {
    (void)closure;
    if (descr->def->doc == NULL) {
        Py_RETURN_NONE;
    }
    return PyUnicode_FromString(descr->def->doc);
}

static PyObject *method_descr_name(nodetree_MethodDescr *descr, void *closure) {
    (void)closure;
    return PyUnicode_FromString(descr->def->name);
}

static PyGetSetDef method_descr_getset[] = {
    {"__doc__", (getter)method_descr_doc, NULL, NULL, NULL},
    {"__name__", (getter)method_descr_name, NULL, NULL, NULL},
    {NULL, NULL, NULL, NULL, NULL}
};

static PyTypeObject nodetree_MethodDescr_Type = {
    PyVarObject_HEAD_INIT(NULL, 0)
    .tp_name = "nodetree._MethodDescriptor",
    .tp_basicsize = sizeof(nodetree_MethodDescr),
    .tp_flags = Py_TPFLAGS_DEFAULT,
    .tp_descr_get = (descrgetfunc)method_descr_get,
    .tp_call = (ternaryfunc)method_descr_call,
    .tp_getset = method_descr_getset,
};

/* ---- Type & module builders ---- */

static PyTypeObject *build_type(const NodetreeTypeDef *def) {
    if (def->is_exception) {
        PyObject *base_exc = PyExc_Exception;
        if (def->base_type != NULL) {
            PyTypeObject *bp = find_py_type(def->base_type);
            if (bp == NULL) {
                PyErr_Format(PyExc_RuntimeError, "base type not registered for %s", def->full_name);
                return NULL;
            }
            base_exc = (PyObject *)bp;
        }
        PyTypeObject *py_type =
            (PyTypeObject *)PyErr_NewExceptionWithDoc(def->full_name, def->doc, base_exc, NULL);
        if (py_type == NULL) {
            return NULL;
        }
        if (def->init_fn != NULL) {
            py_type->tp_init = exception_init;
        }
        if (def->str_fn != NULL) {
            py_type->tp_str = exception_str;
        }
        if (register_type_mapping(def, py_type) < 0) {
            Py_DECREF(py_type);
            return NULL;
        }
        if (def->methods != NULL) {
            for (size_t i = 0; def->methods[i].name != NULL; i++) {
                nodetree_MethodDescr *descr =
                    PyObject_New(nodetree_MethodDescr, &nodetree_MethodDescr_Type);
                if (descr == NULL) {
                    return NULL;
                }
                descr->def = &def->methods[i];
                if (PyDict_SetItemString(py_type->tp_dict, def->methods[i].name,
                                         (PyObject *)descr) < 0) {
                    Py_DECREF(descr);
                    return NULL;
                }
                Py_DECREF(descr);
            }
            PyType_Modified(py_type);
        }
        return py_type;
    }

    PyType_Slot slots[20];
    size_t n = 0;

    if (def->doc != NULL) {
        slots[n++] = (PyType_Slot){Py_tp_doc, (void *)def->doc};
    }
    if (def->base_type != NULL) {
        PyTypeObject *bp = find_py_type(def->base_type);
        if (bp == NULL) {
            PyErr_Format(PyExc_RuntimeError, "base type not registered for %s", def->full_name);
            return NULL;
        }
        slots[n++] = (PyType_Slot){Py_tp_base, (void *)bp};
    }
    if (def->new_fn != NULL) {
        slots[n++] = (PyType_Slot){Py_tp_new, (void *)generic_new};
    }
    if (def->basetype || def->init_fn != NULL) {
        slots[n++] = (PyType_Slot){Py_tp_init, (void *)generic_init};
    }
    slots[n++] = (PyType_Slot){Py_tp_dealloc, (void *)generic_dealloc};
    if (def->str_fn != NULL) {
        slots[n++] = (PyType_Slot){Py_tp_str, (void *)generic_str};
        slots[n++] = (PyType_Slot){Py_tp_repr, (void *)generic_str};
    }
    if (def->len_fn != NULL) {
        slots[n++] = (PyType_Slot){Py_sq_length, (void *)generic_len};
        slots[n++] = (PyType_Slot){Py_mp_length, (void *)generic_len};
    }
    if (def->contains_fn != NULL) {
        slots[n++] = (PyType_Slot){Py_sq_contains, (void *)generic_contains};
    }
    if (def->getitem_fn != NULL) {
        slots[n++] = (PyType_Slot){Py_sq_item, (void *)generic_sq_item};
        slots[n++] = (PyType_Slot){Py_mp_subscript, (void *)generic_mp_subscript};
    }
    if (def->setitem_fn != NULL) {
        slots[n++] = (PyType_Slot){Py_sq_ass_item, (void *)generic_sq_ass_item};
        slots[n++] = (PyType_Slot){Py_mp_ass_subscript, (void *)generic_mp_ass_subscript};
    }

    PyGetSetDef *getset = NULL;
    if (def->props != NULL && def->props[0].name != NULL) {
        size_t prop_count = 0;
        while (def->props[prop_count].name != NULL) {
            prop_count++;
        }
        getset = calloc(prop_count + 1, sizeof(PyGetSetDef));
        if (getset == NULL) {
            PyErr_NoMemory();
            return NULL;
        }
        for (size_t i = 0; i < prop_count; i++) {
            getset[i].name = def->props[i].name;
            getset[i].get = def->props[i].get != NULL ? (getter)generic_prop_get : NULL;
            getset[i].set = def->props[i].set != NULL ? (setter)generic_prop_set : NULL;
            getset[i].doc = def->props[i].doc;
            getset[i].closure = (void *)&def->props[i];
        }
        slots[n++] = (PyType_Slot){Py_tp_getset, getset};
    }
    slots[n++] = (PyType_Slot){0, NULL};

    unsigned int flags = Py_TPFLAGS_DEFAULT;
    if (def->basetype) {
        flags |= Py_TPFLAGS_BASETYPE;
    }

    PyType_Spec spec = {
        .name = def->full_name,
        .basicsize = sizeof(nodetree_Object),
        .itemsize = 0,
        .flags = flags,
        .slots = slots,
    };

    PyTypeObject *py_type = (PyTypeObject *)PyType_FromSpec(&spec);
    if (py_type == NULL) {
        free(getset);
        return NULL;
    }
    if (register_type_mapping(def, py_type) < 0) {
        Py_DECREF(py_type);
        return NULL;
    }

    if (def->methods != NULL) {
        for (size_t i = 0; def->methods[i].name != NULL; i++) {
            nodetree_MethodDescr *descr =
                PyObject_New(nodetree_MethodDescr, &nodetree_MethodDescr_Type);
            if (descr == NULL) {
                return NULL;
            }
            descr->def = &def->methods[i];
            if (PyDict_SetItemString(py_type->tp_dict, def->methods[i].name, (PyObject *)descr) < 0) {
                Py_DECREF(descr);
                return NULL;
            }
            Py_DECREF(descr);
        }
        PyType_Modified(py_type);
    }

    return py_type;
}

static PyObject *build_module(const NodetreeModuleDef *def) {
    PyModuleDef *mdef = calloc(1, sizeof(PyModuleDef));
    if (mdef == NULL) {
        PyErr_NoMemory();
        return NULL;
    }
    *mdef = (PyModuleDef){
        PyModuleDef_HEAD_INIT,
        .m_name = def->full_name,
        .m_doc = def->doc,
        .m_size = 0,
        .m_methods = NULL,
    };

    PyObject *mod = PyModule_Create(mdef);
    if (mod == NULL) {
        free(mdef);
        return NULL;
    }

    if (def->methods != NULL) {
        PyObject *mod_name = PyUnicode_FromString(def->full_name);
        if (mod_name == NULL) {
            Py_DECREF(mod);
            return NULL;
        }
        for (size_t i = 0; def->methods[i].name != NULL; i++) {
            PyMethodDef *ml = calloc(1, sizeof(PyMethodDef));
            if (ml == NULL) {
                Py_DECREF(mod_name);
                Py_DECREF(mod);
                PyErr_NoMemory();
                return NULL;
            }
            ml->ml_name = def->methods[i].name;
            ml->ml_meth = (PyCFunction)module_func_call;
            ml->ml_flags = METH_VARARGS | METH_KEYWORDS;
            ml->ml_doc = def->methods[i].doc;

            nodetree_MethodDescr *descr =
                PyObject_New(nodetree_MethodDescr, &nodetree_MethodDescr_Type);
            if (descr == NULL) {
                free(ml);
                Py_DECREF(mod_name);
                Py_DECREF(mod);
                return NULL;
            }
            descr->def = &def->methods[i];
            PyObject *fn = PyCFunction_NewEx(ml, (PyObject *)descr, mod_name);
            Py_DECREF(descr);
            if (fn == NULL) {
                free(ml);
                Py_DECREF(mod_name);
                Py_DECREF(mod);
                return NULL;
            }
            if (PyModule_AddObject(mod, def->methods[i].name, fn) < 0) {
                Py_DECREF(fn);
                Py_DECREF(mod_name);
                Py_DECREF(mod);
                return NULL;
            }
        }
        Py_DECREF(mod_name);
    }

    if (def->constants != NULL) {
        for (size_t i = 0; def->constants[i].name != NULL; i++) {
            PyObject *cval = val_to_py(def->constants[i].val);
            if (cval == NULL) {
                Py_DECREF(mod);
                return NULL;
            }
            if (PyModule_AddObject(mod, def->constants[i].name, cval) < 0) {
                Py_DECREF(cval);
                Py_DECREF(mod);
                return NULL;
            }
        }
    }

    if (def->types != NULL) {
        for (size_t i = 0; def->types[i] != NULL; i++) {
            PyTypeObject *py_type = build_type(def->types[i]);
            if (py_type == NULL) {
                Py_DECREF(mod);
                return NULL;
            }
            if (PyModule_AddObjectRef(mod, def->types[i]->name, (PyObject *)py_type) < 0) {
                Py_DECREF(py_type);
                Py_DECREF(mod);
                return NULL;
            }
            Py_DECREF(py_type);
        }
    }

    if (def->submodules != NULL && def->submodules[0] != NULL) {
        PyObject *path = PyList_New(0);
        if (path == NULL || PyModule_AddObject(mod, "__path__", path) < 0) {
            Py_XDECREF(path);
            Py_DECREF(mod);
            return NULL;
        }
        if (PyModule_AddStringConstant(mod, "__package__", def->full_name) < 0) {
            Py_DECREF(mod);
            return NULL;
        }

        PyObject *sys_modules = PyImport_GetModuleDict();
        if (sys_modules == NULL) {
            Py_DECREF(mod);
            return NULL;
        }
        for (size_t i = 0; def->submodules[i] != NULL; i++) {
            const NodetreeModuleDef *subdef = def->submodules[i];
            PyObject *submod = build_module(subdef);
            if (submod == NULL) {
                Py_DECREF(mod);
                return NULL;
            }
            if (PyDict_SetItemString(sys_modules, subdef->full_name, submod) < 0 ||
                PyModule_AddObjectRef(mod, subdef->name, submod) < 0) {
                Py_DECREF(submod);
                Py_DECREF(mod);
                return NULL;
            }
            Py_DECREF(submod);
        }
    }

    return mod;
}

/* ---- Host runtime callbacks ---- */

static void *host_incref(void *obj) {
    if (obj == NULL) {
        return NULL;
    }
    Py_INCREF((PyObject *)obj);
    return obj;
}

static void host_decref(void *obj) {
    if (obj != NULL) {
        Py_DECREF((PyObject *)obj);
    }
}

static NodetreeResult host_call_common(PyObject *callable, size_t argc, const NodetreeVal *argv) {
    NodetreeResult res;
    memset(&res, 0, sizeof(res));
    PyObject *tuple = PyTuple_New((Py_ssize_t)argc);
    if (tuple == NULL) {
        res.err = NODETREE_ERR_PY;
        return res;
    }
    for (size_t i = 0; i < argc; i++) {
        PyObject *item = val_to_py(argv[i]);
        if (item == NULL) {
            Py_DECREF(tuple);
            res.err = NODETREE_ERR_PY;
            return res;
        }
        PyTuple_SET_ITEM(tuple, (Py_ssize_t)i, item);
    }
    PyObject *ret = PyObject_CallObject(callable, tuple);
    Py_DECREF(tuple);
    if (ret == NULL) {
        res.err = NODETREE_ERR_PY;
        return res;
    }
    if (ret == Py_None) {
        Py_DECREF(ret);
        res.err = NODETREE_OK;
        res.val.tag = NODETREE_VAL_NONE;
        return res;
    }
    res.err = NODETREE_OK;
    res.val.tag = NODETREE_VAL_PYOBJ;
    res.val.ptr = (void *)ret;
    res.val.cap = 1;
    return res;
}

static NodetreeResult host_call_method(void *obj, const char *name, size_t argc,
                                       const NodetreeVal *argv) {
    NodetreeResult res;
    memset(&res, 0, sizeof(res));
    PyObject *meth = PyObject_GetAttrString((PyObject *)obj, name);
    if (meth == NULL) {
        res.err = NODETREE_ERR_PY;
        return res;
    }
    res = host_call_common(meth, argc, argv);
    Py_DECREF(meth);
    return res;
}

static NodetreeResult host_call_obj(void *obj, size_t argc, const NodetreeVal *argv) {
    return host_call_common((PyObject *)obj, argc, argv);
}

static bool host_has_attr(void *obj, const char *name) {
    return PyObject_HasAttrString((PyObject *)obj, name) != 0;
}

static NodetreeResult host_get_attr(void *obj, const char *name) {
    NodetreeResult res;
    memset(&res, 0, sizeof(res));
    PyObject *val = PyObject_GetAttrString((PyObject *)obj, name);
    if (val == NULL) {
        res.err = NODETREE_ERR_PY;
        return res;
    }
    if (val == Py_None) {
        Py_DECREF(val);
        res.err = NODETREE_OK;
        res.val.tag = NODETREE_VAL_NONE;
        return res;
    }
    res.err = NODETREE_OK;
    res.val.tag = NODETREE_VAL_PYOBJ;
    res.val.ptr = (void *)val;
    res.val.cap = 1;
    return res;
}

static NodetreeResult host_set_attr(void *obj, const char *name, const NodetreeVal *val) {
    NodetreeResult res;
    memset(&res, 0, sizeof(res));
    PyObject *pyv = val_to_py(*val);
    if (pyv == NULL) {
        res.err = NODETREE_ERR_PY;
        return res;
    }
    int rc = PyObject_SetAttrString((PyObject *)obj, name, pyv);
    Py_DECREF(pyv);
    if (rc < 0) {
        res.err = NODETREE_ERR_PY;
        return res;
    }
    res.err = NODETREE_OK;
    res.val.tag = NODETREE_VAL_NONE;
    return res;
}

static NodetreeResult host_new_dict(void) {
    NodetreeResult res;
    memset(&res, 0, sizeof(res));
    PyObject *d = PyDict_New();
    if (d == NULL) {
        res.err = NODETREE_ERR_PY;
        return res;
    }
    res.err = NODETREE_OK;
    res.val.tag = NODETREE_VAL_PYOBJ;
    res.val.ptr = (void *)d;
    res.val.cap = 1;
    return res;
}

static NodetreeResult host_dict_set(void *dict, const NodetreeVal *key, const NodetreeVal *val) {
    NodetreeResult res;
    memset(&res, 0, sizeof(res));
    PyObject *k = val_to_py(*key);
    if (k == NULL) {
        res.err = NODETREE_ERR_PY;
        return res;
    }
    PyObject *v = val_to_py(*val);
    if (v == NULL) {
        Py_DECREF(k);
        res.err = NODETREE_ERR_PY;
        return res;
    }
    int rc = PyDict_SetItem((PyObject *)dict, k, v);
    Py_DECREF(k);
    Py_DECREF(v);
    if (rc < 0) {
        res.err = NODETREE_ERR_PY;
        return res;
    }
    res.err = NODETREE_OK;
    res.val.tag = NODETREE_VAL_NONE;
    return res;
}

static NodetreeResult host_dict_foreach(void *dict, NodetreeDictIterFn cb, void *ctx) {
    NodetreeResult res;
    memset(&res, 0, sizeof(res));
    if (!PyDict_Check((PyObject *)dict)) {
        res.err = NODETREE_ERR_TYPE;
        res.msg = "expected dict";
        return res;
    }
    PyObject *key = NULL;
    PyObject *val = NULL;
    Py_ssize_t pos = 0;
    while (PyDict_Next((PyObject *)dict, &pos, &key, &val)) {
        NodetreeVal kv, vv;
        if (py_to_val(key, &kv) < 0 || py_to_val(val, &vv) < 0) {
            res.err = NODETREE_ERR_PY;
            return res;
        }
        if (!cb(ctx, &kv, &vv)) {
            break;
        }
    }
    res.err = NODETREE_OK;
    res.val.tag = NODETREE_VAL_NONE;
    return res;
}

static NodetreeResult host_new_tuple2(const NodetreeVal *a, const NodetreeVal *b) {
    NodetreeResult res;
    memset(&res, 0, sizeof(res));
    PyObject *pa = val_to_py(*a);
    if (pa == NULL) {
        res.err = NODETREE_ERR_PY;
        return res;
    }
    PyObject *pb = val_to_py(*b);
    if (pb == NULL) {
        Py_DECREF(pa);
        res.err = NODETREE_ERR_PY;
        return res;
    }
    PyObject *t = PyTuple_Pack(2, pa, pb);
    Py_DECREF(pa);
    Py_DECREF(pb);
    if (t == NULL) {
        res.err = NODETREE_ERR_PY;
        return res;
    }
    res.err = NODETREE_OK;
    res.val.tag = NODETREE_VAL_PYOBJ;
    res.val.ptr = (void *)t;
    res.val.cap = 1;
    return res;
}

static bool host_tuple2_parts(void *obj, NodetreeVal *a, NodetreeVal *b) {
    PyObject *p = (PyObject *)obj;
    if (!PyTuple_Check(p) || PyTuple_GET_SIZE(p) != 2) {
        return false;
    }
    if (py_to_val(PyTuple_GET_ITEM(p, 0), a) < 0) {
        PyErr_Clear();
        return false;
    }
    if (py_to_val(PyTuple_GET_ITEM(p, 1), b) < 0) {
        PyErr_Clear();
        return false;
    }
    return true;
}

static bool host_is_instance(void *obj, const NodetreeTypeDef *type_def) {
    PyTypeObject *tp = find_py_type(type_def);
    if (tp == NULL || obj == NULL) {
        return false;
    }
    return PyObject_TypeCheck((PyObject *)obj, tp) != 0;
}

static NodetreeResult host_get_stdout(void) {
    NodetreeResult res;
    memset(&res, 0, sizeof(res));
    PyObject *out = PySys_GetObject("stdout");
    if (out == NULL) {
        res.err = NODETREE_ERR_RUNTIME;
        res.msg = "sys.stdout is not available";
        return res;
    }
    Py_INCREF(out);
    res.err = NODETREE_OK;
    res.val.tag = NODETREE_VAL_PYOBJ;
    res.val.ptr = (void *)out;
    res.val.cap = 1;
    return res;
}

static NodetreeResult host_raise_obj(void *obj) {
    NodetreeResult res;
    memset(&res, 0, sizeof(res));
    PyObject *exc = (PyObject *)obj;
    PyErr_SetObject((PyObject *)Py_TYPE(exc), exc);
    res.err = NODETREE_ERR_PY;
    return res;
}

static NodetreeResult host_new_exception(const NodetreeTypeDef *type_def, size_t argc,
                                         const NodetreeVal *argv) {
    NodetreeResult res;
    memset(&res, 0, sizeof(res));
    PyTypeObject *tp = find_py_type(type_def);
    if (tp == NULL) {
        res.err = NODETREE_ERR_RUNTIME;
        res.msg = "exception type not registered";
        return res;
    }
    return host_call_common((PyObject *)tp, argc, argv);
}

static bool host_as_bytes(void *obj, NodetreeVal *out) {
    PyObject *p = (PyObject *)obj;
    if (p == NULL) {
        return false;
    }
    if (PyUnicode_Check(p) || PyBytes_Check(p)) {
        return py_to_val(p, out) == 0;
    }
    return false;
}

static const NodetreeHostOps g_host_ops = {
    .incref = host_incref,
    .decref = host_decref,
    .call_method = host_call_method,
    .call_obj = host_call_obj,
    .has_attr = host_has_attr,
    .get_attr = host_get_attr,
    .set_attr = host_set_attr,
    .new_dict = host_new_dict,
    .dict_set = host_dict_set,
    .dict_foreach = host_dict_foreach,
    .new_tuple2 = host_new_tuple2,
    .tuple2_parts = host_tuple2_parts,
    .is_instance = host_is_instance,
    .get_stdout = host_get_stdout,
    .raise_obj = host_raise_obj,
    .new_exception = host_new_exception,
    .as_bytes = host_as_bytes,
};

PyMODINIT_FUNC PyInit_nodetree(void) {
    if (PyType_Ready(&nodetree_MethodDescr_Type) < 0) {
        return NULL;
    }
    nodetree_register_host_ops(&g_host_ops);
    const NodetreeModuleDef *root_def = nodetree_root_module();
    PyObject *module = build_module(root_def);
    if (module == NULL) {
        return NULL;
    }
    if (PyModule_AddStringConstant(module, "__credits__", nodetree_credits()) < 0 ||
        PyModule_AddStringConstant(module, "__version__", nodetree_version()) < 0) {
        Py_DECREF(module);
        return NULL;
    }
    return module;
}
