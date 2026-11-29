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
    for (size_t i = 0; i < g_type_count; i++) {
        if (g_types[i].py_type == py_type) {
            return g_types[i].def;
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

static int is_nodetree_instance(PyObject *obj) {
    PyTypeObject *tp = Py_TYPE(obj);
    return find_type_def(tp) != NULL;
}

/* ---- Value marshaling & error mapping ---- */

static void set_py_error(NodetreeErr err, const char *msg) {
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
        case NODETREE_ERR_MEMORY:
            PyErr_NoMemory();
            break;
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
        nodetree_Object *nobj = (nodetree_Object *)obj;
        out->tag = NODETREE_VAL_OBJ;
        out->ptr = nobj->handle;
        out->type_def = nobj->def;
        return 0;
    }
    PyErr_SetString(PyExc_TypeError, "unsupported argument type");
    return -1;
}

static PyObject *result_to_py(NodetreeResult res) {
    if (res.err != NODETREE_OK) {
        set_py_error(res.err, res.msg);
        return NULL;
    }
    switch (res.val.tag) {
        case NODETREE_VAL_NONE:
            Py_RETURN_NONE;
        case NODETREE_VAL_BOOL:
            return PyBool_FromLong(res.val.int_val != 0);
        case NODETREE_VAL_INT:
            return PyLong_FromSsize_t((Py_ssize_t)res.val.int_val);
        case NODETREE_VAL_STR:
            return str_from_val(res.val);
        case NODETREE_VAL_OBJ: {
            PyTypeObject *py_type = find_py_type(res.val.type_def);
            if (py_type == NULL) {
                if (res.val.type_def != NULL && res.val.type_def->free_fn != NULL) {
                    res.val.type_def->free_fn(res.val.ptr);
                }
                PyErr_SetString(PyExc_RuntimeError, "unregistered nodetree type");
                return NULL;
            }
            nodetree_Object *obj = (nodetree_Object *)py_type->tp_alloc(py_type, 0);
            if (obj == NULL) {
                if (res.val.type_def->free_fn != NULL) {
                    res.val.type_def->free_fn(res.val.ptr);
                }
                return NULL;
            }
            obj->def = res.val.type_def;
            obj->handle = res.val.ptr;
            obj->stream = NULL;
            return (PyObject *)obj;
        }
        default:
            PyErr_SetString(PyExc_RuntimeError, "unsupported return value");
            return NULL;
    }
}

/* ---- Generic type slots ---- */

static PyObject *generic_new(PyTypeObject *type, PyObject *args, PyObject *kwds) {
    const NodetreeTypeDef *def = find_type_def(type);
    if (def == NULL || def->new_fn == NULL) {
        PyErr_SetString(PyExc_TypeError, "cannot instantiate type");
        return NULL;
    }
    if (kwds != NULL && PyDict_GET_SIZE(kwds) != 0) {
        PyErr_Format(PyExc_TypeError, "%s() takes no keyword arguments", def->name);
        return NULL;
    }

    Py_ssize_t argc = PyTuple_GET_SIZE(args);
    if (argc > MAX_CALL_ARGS) {
        PyErr_SetString(PyExc_TypeError, "too many arguments");
        return NULL;
    }

    NodetreeVal argv[MAX_CALL_ARGS];
    PyObject *owned_content = NULL;
    PyObject *stream_ref = NULL;

    if (def->accepts_stream && argc == 1) {
        PyObject *arg = PyTuple_GET_ITEM(args, 0);
        if (arg != Py_None && !PyUnicode_Check(arg) && !PyBytes_Check(arg) &&
            PyObject_HasAttrString(arg, "read")) {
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

    for (Py_ssize_t i = 0; i < argc; i++) {
        if (py_to_val(PyTuple_GET_ITEM(args, i), &argv[i]) < 0) {
            return NULL;
        }
    }

call_new:;
    NodetreeResult res = def->new_fn((size_t)argc, argc > 0 ? argv : NULL);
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
    if (kwds != NULL && PyDict_GET_SIZE(kwds) != 0) {
        PyErr_Format(PyExc_TypeError, "%s() takes no keyword arguments", descr->def->name);
        return NULL;
    }
    Py_ssize_t total = PyTuple_GET_SIZE(args);
    if (total < 1) {
        PyErr_Format(PyExc_TypeError, "%s() missing self argument", descr->def->name);
        return NULL;
    }
    PyObject *self_obj = PyTuple_GET_ITEM(args, 0);
    if (!is_nodetree_instance(self_obj)) {
        PyErr_SetString(PyExc_TypeError, "invalid self argument");
        return NULL;
    }
    nodetree_Object *self = (nodetree_Object *)self_obj;
    Py_ssize_t argc = total - 1;
    if (argc > MAX_CALL_ARGS) {
        PyErr_SetString(PyExc_TypeError, "too many arguments");
        return NULL;
    }
    NodetreeVal argv[MAX_CALL_ARGS];
    for (Py_ssize_t i = 0; i < argc; i++) {
        if (py_to_val(PyTuple_GET_ITEM(args, i + 1), &argv[i]) < 0) {
            return NULL;
        }
    }
    return result_to_py(descr->def->func(self->handle, (size_t)argc, argc > 0 ? argv : NULL));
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
    PyType_Slot slots[16];
    size_t n = 0;

    if (def->doc != NULL) {
        slots[n++] = (PyType_Slot){Py_tp_doc, (void *)def->doc};
    }
    if (def->new_fn != NULL) {
        slots[n++] = (PyType_Slot){Py_tp_new, (void *)generic_new};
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

    PyType_Spec spec = {
        .name = def->full_name,
        .basicsize = sizeof(nodetree_Object),
        .itemsize = 0,
        .flags = Py_TPFLAGS_DEFAULT,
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

PyMODINIT_FUNC PyInit_nodetree(void) {
    if (PyType_Ready(&nodetree_MethodDescr_Type) < 0) {
        return NULL;
    }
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
