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

static int is_nodetree_instance(PyObject *obj) {
    PyTypeObject *tp = Py_TYPE(obj);
    return find_type_def(tp) != NULL;
}

/* ---- Value marshaling & error mapping ---- */

static PyObject *str_from_val(NodetreeVal val) {
    if (val.ptr == NULL) {
        return PyUnicode_FromString("");
    }
    PyObject *ret = PyUnicode_FromStringAndSize((const char *)val.ptr, (Py_ssize_t)val.len);
    if (val.cap > 0) {
        NodetreeStr s = {(uint8_t *)val.ptr, val.len, val.cap};
        nodetree_str_free(s);
    }
    return ret;
}

static PyObject *exception_for(NodetreeErr err) {
    switch (err) {
        case NODETREE_ERR_TYPE:
            return PyExc_TypeError;
        case NODETREE_ERR_VALUE:
            return PyExc_ValueError;
        case NODETREE_ERR_KEY:
            return PyExc_KeyError;
        case NODETREE_ERR_INDEX:
            return PyExc_IndexError;
        case NODETREE_ERR_ATTR:
            return PyExc_AttributeError;
        case NODETREE_ERR_MEMORY:
            return PyExc_MemoryError;
        default:
            return PyExc_RuntimeError;
    }
}

/* Raises the exception of a failed result. */
static void raise_result(NodetreeResult res) {
    PyObject *text = NULL;
    if (res.msg == NULL && res.val.tag == NODETREE_VAL_STR) {
        text = str_from_val(res.val);
        if (text == NULL) {
            return;
        }
    }
    if (res.err == NODETREE_ERR_PY && PyErr_Occurred()) {
        Py_XDECREF(text);
        return;
    }
    if (text != NULL) {
        PyErr_SetObject(exception_for(res.err), text);
        Py_DECREF(text);
    } else {
        PyErr_SetString(exception_for(res.err), res.msg != NULL ? res.msg : "nodetree error");
    }
}

/* The Python type a NodetreePyKind stands for, as a borrowed reference. */
static PyObject *kind_type(int kind) {
    static PyObject *imported[NODETREE_KIND_COUNT];
    const char *module = "datetime";
    const char *name = NULL;
    switch (kind) {
        case NODETREE_KIND_STR:
            return (PyObject *)&PyUnicode_Type;
        case NODETREE_KIND_INT:
            return (PyObject *)&PyLong_Type;
        case NODETREE_KIND_FLOAT:
            return (PyObject *)&PyFloat_Type;
        case NODETREE_KIND_BOOL:
            return (PyObject *)&PyBool_Type;
        case NODETREE_KIND_BYTES:
            return (PyObject *)&PyBytes_Type;
        case NODETREE_KIND_DECIMAL:
            module = "decimal";
            name = "Decimal";
            break;
        case NODETREE_KIND_DATETIME:
            name = "datetime";
            break;
        case NODETREE_KIND_DATE:
            name = "date";
            break;
        case NODETREE_KIND_TIME:
            name = "time";
            break;
        default:
            PyErr_SetString(PyExc_RuntimeError, "unknown type");
            return NULL;
    }
    if (imported[kind] == NULL) {
        PyObject *mod = PyImport_ImportModule(module);
        if (mod == NULL) {
            return NULL;
        }
        imported[kind] = PyObject_GetAttrString(mod, name);
        Py_DECREF(mod);
    }
    return imported[kind];
}

/*
 * What an argument's conversion made, kept until the call returns: strings
 * of numbers, copies of buffers, and the arrays of tuples and dicts.
 */
typedef struct {
    PyObject *list;
} Scratch;

static void scratch_free(Scratch *scratch) {
    Py_CLEAR(scratch->list);
}

/* Takes over the reference `obj`, which may be NULL after an error. */
static int scratch_keep(Scratch *scratch, PyObject *obj) {
    if (obj == NULL) {
        return -1;
    }
    if (scratch->list == NULL && (scratch->list = PyList_New(0)) == NULL) {
        Py_DECREF(obj);
        return -1;
    }
    int err = PyList_Append(scratch->list, obj);
    Py_DECREF(obj);
    return err;
}

static NodetreeVal *scratch_array(Scratch *scratch, Py_ssize_t n) {
    /* A bytearray's memory comes from the allocator, so it is aligned. */
    PyObject *block =
        PyByteArray_FromStringAndSize(NULL, (n > 0 ? n : 1) * (Py_ssize_t)sizeof(NodetreeVal));
    if (scratch_keep(scratch, block) < 0) {
        return NULL;
    }
    return (NodetreeVal *)PyByteArray_AS_STRING(block);
}

static int text_to_val(PyObject *text, NodetreeValTag tag, NodetreeVal *out) {
    Py_ssize_t len = 0;
    const char *ptr = PyUnicode_AsUTF8AndSize(text, &len);
    if (ptr == NULL) {
        return -1;
    }
    out->tag = tag;
    out->ptr = (void *)ptr;
    out->len = (size_t)len;
    return 0;
}

static int py_to_val(PyObject *obj, NodetreeVal *out, Scratch *scratch);

static int dict_to_val(PyObject *dict, NodetreeVal *out, Scratch *scratch) {
    memset(out, 0, sizeof(*out));
    out->tag = NODETREE_VAL_DICT;
    Py_ssize_t n = dict != NULL ? PyDict_GET_SIZE(dict) : 0;
    NodetreeVal *flat = scratch_array(scratch, n * 2);
    if (flat == NULL) {
        return -1;
    }
    PyObject *key = NULL;
    PyObject *val = NULL;
    Py_ssize_t pos = 0;
    Py_ssize_t i = 0;
    while (i < n && PyDict_Next(dict, &pos, &key, &val)) {
        if (!PyUnicode_Check(key)) {
            PyErr_SetString(PyExc_TypeError, "dict keys must be str");
            return -1;
        }
        memset(&flat[i * 2], 0, sizeof(NodetreeVal));
        if (text_to_val(key, NODETREE_VAL_STR, &flat[i * 2]) < 0 ||
            py_to_val(val, &flat[i * 2 + 1], scratch) < 0) {
            return -1;
        }
        i++;
    }
    out->ptr = flat;
    out->len = (size_t)i;
    return 0;
}

static int range_to_val(PyObject *range, NodetreeVal *out, Scratch *scratch) {
    static const char *const names[] = {"start", "stop"};
    PyObject *step = PyObject_GetAttrString(range, "step");
    if (step == NULL) {
        return -1;
    }
    int overflow = 0;
    long by = PyLong_AsLongAndOverflow(step, &overflow);
    Py_DECREF(step);
    if (overflow != 0 || by != 1) {
        PyErr_SetString(PyExc_ValueError, "the range must have a step of 1");
        return -1;
    }
    NodetreeVal *ends = scratch_array(scratch, 2);
    if (ends == NULL) {
        return -1;
    }
    for (int i = 0; i < 2; i++) {
        PyObject *end = PyObject_GetAttrString(range, names[i]);
        if (end == NULL || py_to_val(end, &ends[i], scratch) < 0) {
            Py_XDECREF(end);
            return -1;
        }
        if (scratch_keep(scratch, end) < 0) {
            return -1;
        }
    }
    out->tag = NODETREE_VAL_RANGE;
    out->ptr = ends;
    out->len = 2;
    return 0;
}

static int py_to_val(PyObject *obj, NodetreeVal *out, Scratch *scratch) {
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
            if (!PyErr_ExceptionMatches(PyExc_OverflowError)) {
                return -1;
            }
            PyErr_Clear();
            PyObject *digits = PyLong_Type.tp_repr(obj);
            if (scratch_keep(scratch, digits) < 0) {
                return -1;
            }
            return text_to_val(digits, NODETREE_VAL_BIGINT, out);
        }
        out->tag = NODETREE_VAL_INT;
        out->int_val = (ptrdiff_t)v;
        return 0;
    }
    if (PyUnicode_Check(obj)) {
        return text_to_val(obj, NODETREE_VAL_STR, out);
    }
    if (PyBytes_Check(obj)) {
        out->tag = NODETREE_VAL_BYTES;
        out->ptr = (void *)PyBytes_AS_STRING(obj);
        out->len = (size_t)PyBytes_GET_SIZE(obj);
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
    if (PyFloat_Check(obj)) {
        out->tag = NODETREE_VAL_FLOAT;
        out->float_val = PyFloat_AS_DOUBLE(obj);
        return 0;
    }
    if (PyTuple_Check(obj) || PyList_Check(obj)) {
        Py_ssize_t n = PySequence_Fast_GET_SIZE(obj);
        if (Py_EnterRecursiveCall(" while converting an argument")) {
            return -1;
        }
        NodetreeVal *items = scratch_array(scratch, n);
        int err = items == NULL ? -1 : 0;
        for (Py_ssize_t i = 0; err == 0 && i < n; i++) {
            err = py_to_val(PySequence_Fast_GET_ITEM(obj, i), &items[i], scratch);
        }
        Py_LeaveRecursiveCall();
        if (err < 0) {
            return -1;
        }
        out->tag = PyTuple_Check(obj) ? NODETREE_VAL_TUPLE : NODETREE_VAL_LIST;
        out->ptr = items;
        out->len = (size_t)n;
        return 0;
    }
    if (PyDict_Check(obj)) {
        return dict_to_val(obj, out, scratch);
    }
    if (PyRange_Check(obj)) {
        return range_to_val(obj, out, scratch);
    }
    if (PyType_Check(obj)) {
        for (int kind = 0; kind < NODETREE_KIND_COUNT; kind++) {
            PyObject *type = kind_type(kind);
            if (type == NULL) {
                return -1;
            }
            if (type == obj) {
                out->tag = NODETREE_VAL_TYPE;
                out->int_val = kind;
                return 0;
            }
        }
    }
    if (PyObject_CheckBuffer(obj)) {
        PyObject *copy = PyBytes_FromObject(obj);
        if (scratch_keep(scratch, copy) < 0) {
            return -1;
        }
        return py_to_val(copy, out, scratch);
    }
    PyObject *decimal = kind_type(NODETREE_KIND_DECIMAL);
    int is_decimal = decimal != NULL ? PyObject_IsInstance(obj, decimal) : -1;
    if (is_decimal < 0) {
        return -1;
    }
    if (is_decimal) {
        /* "f" writes no exponent, which xs:decimal does not have. */
        PyObject *spec = PyUnicode_FromString("f");
        PyObject *text = spec != NULL ? PyObject_Format(obj, spec) : NULL;
        Py_XDECREF(spec);
        if (scratch_keep(scratch, text) < 0) {
            return -1;
        }
        return text_to_val(text, NODETREE_VAL_DECIMAL, out);
    }
    out->tag = NODETREE_VAL_PYOBJ;
    out->ptr = (void *)obj;
    out->cap = 0;
    return 0;
}

static PyObject *val_to_py(NodetreeVal val);

/* Converts, and so frees, every value of an array, then the array. */
static PyObject *array_to_py(NodetreeVal val) {
    const NodetreeVal *items = (const NodetreeVal *)val.ptr;
    Py_ssize_t n = (Py_ssize_t)(val.tag == NODETREE_VAL_DICT ? val.len * 2 : val.len);
    PyObject *flat = PyTuple_New(n);
    int failed = flat == NULL;
    for (Py_ssize_t i = 0; i < n; i++) {
        PyObject *item = val_to_py(items[i]);
        if (item == NULL) {
            failed = 1;
        } else if (flat == NULL) {
            Py_DECREF(item);
        } else {
            PyTuple_SET_ITEM(flat, i, item);
        }
    }
    nodetree_array_free(val);
    if (failed) {
        Py_XDECREF(flat);
        return NULL;
    }
    if (val.tag == NODETREE_VAL_TUPLE) {
        return flat;
    }
    PyObject *ret = NULL;
    if (val.tag == NODETREE_VAL_LIST) {
        ret = PySequence_List(flat);
    } else if (val.tag == NODETREE_VAL_RANGE) {
        ret = PyObject_CallObject((PyObject *)&PyRange_Type, flat);
    } else if ((ret = PyDict_New()) != NULL) {
        for (Py_ssize_t i = 0; i < n; i += 2) {
            if (PyDict_SetItem(ret, PyTuple_GET_ITEM(flat, i), PyTuple_GET_ITEM(flat, i + 1)) < 0) {
                Py_CLEAR(ret);
                break;
            }
        }
    }
    Py_DECREF(flat);
    return ret;
}

static PyObject *val_to_py(NodetreeVal val) {
    switch (val.tag) {
        case NODETREE_VAL_NONE:
            Py_RETURN_NONE;
        case NODETREE_VAL_BOOL:
            return PyBool_FromLong(val.int_val != 0);
        case NODETREE_VAL_INT:
            return PyLong_FromSsize_t((Py_ssize_t)val.int_val);
        case NODETREE_VAL_FLOAT:
            return PyFloat_FromDouble(val.float_val);
        case NODETREE_VAL_STR:
            return str_from_val(val);
        case NODETREE_VAL_BIGINT:
        case NODETREE_VAL_DECIMAL: {
            PyObject *text = str_from_val(val);
            PyObject *type = kind_type(val.tag == NODETREE_VAL_BIGINT ? NODETREE_KIND_INT
                                                                      : NODETREE_KIND_DECIMAL);
            PyObject *ret = NULL;
            if (text != NULL && type != NULL) {
                ret = PyObject_CallFunctionObjArgs(type, text, NULL);
            }
            Py_XDECREF(text);
            return ret;
        }
        case NODETREE_VAL_TYPE:
            return Py_XNewRef(kind_type((int)val.int_val));
        case NODETREE_VAL_TUPLE:
        case NODETREE_VAL_LIST:
        case NODETREE_VAL_DICT:
        case NODETREE_VAL_RANGE:
            return array_to_py(val);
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
        raise_result(res);
        return NULL;
    }
    return val_to_py(res.val);
}

static int marshal_call_args(PyObject *args, Py_ssize_t arg_offset, PyObject *kwds,
                             const char *const *kw_names, bool var_kwargs, const char *fn_name,
                             NodetreeVal *argv, size_t *out_argc, Scratch *scratch) {
    Py_ssize_t pos_argc = PyTuple_GET_SIZE(args) - arg_offset;
    if (pos_argc < 0) {
        pos_argc = 0;
    }
    if (pos_argc + (var_kwargs ? 1 : 0) > MAX_CALL_ARGS) {
        PyErr_SetString(PyExc_TypeError, "too many arguments");
        return -1;
    }
    if (kw_names == NULL) {
        if (!var_kwargs && kwds != NULL && PyDict_GET_SIZE(kwds) != 0) {
            PyErr_Format(PyExc_TypeError, "%s() takes no keyword arguments", fn_name);
            return -1;
        }
        for (Py_ssize_t i = 0; i < pos_argc; i++) {
            if (py_to_val(PyTuple_GET_ITEM(args, arg_offset + i), &argv[i], scratch) < 0) {
                return -1;
            }
        }
        *out_argc = (size_t)pos_argc;
        if (var_kwargs) {
            if (dict_to_val(kwds, &argv[pos_argc], scratch) < 0) {
                return -1;
            }
            *out_argc += 1;
        }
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
        if (py_to_val(PyTuple_GET_ITEM(args, arg_offset + i), &argv[i], scratch) < 0) {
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
            if (py_to_val(val, &argv[found], scratch) < 0) {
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

/*
 * Reads a file-like argument. Returns the content, NULL with an exception
 * set, or NULL without one when `arg` is no such object, or is an asyncio
 * stream: that is fed as it arrives.
 */
static PyObject *read_stream(PyObject *arg, bool *is_async) {
    *is_async = false;
    if (arg == Py_None || PyUnicode_Check(arg) || PyObject_CheckBuffer(arg) ||
        is_nodetree_instance(arg) || !PyObject_HasAttrString(arg, "read")) {
        return NULL;
    }
    if (PyObject_HasAttrString(arg, "at_eof")) {
        *is_async = true;
        return NULL;
    }
    PyObject *content = PyObject_CallMethod(arg, "read", NULL);
    if (content != NULL && !PyUnicode_Check(content) && !PyBytes_Check(content)) {
        Py_DECREF(content);
        PyErr_SetString(PyExc_TypeError, "stream.read() must return str or bytes");
        return NULL;
    }
    return content;
}

static PyObject *generic_new(PyTypeObject *type, PyObject *args, PyObject *kwds) {
    const NodetreeTypeDef *def = find_type_def(type);
    if (def == NULL || def->new_fn == NULL) {
        PyErr_SetString(PyExc_TypeError, "cannot instantiate type");
        return NULL;
    }

    NodetreeVal argv[MAX_CALL_ARGS];
    size_t argc = 0;
    Scratch scratch = {NULL};
    PyObject *stream_ref = NULL;
    PyObject *self_obj = NULL;
    bool is_async = false;

    if (marshal_call_args(args, 0, kwds, def->new_kw_names, def->var_kwargs, def->name, argv,
                          &argc, &scratch) < 0) {
        goto done;
    }
    if (def->accepts_stream && argc > 0 && argv[0].tag == NODETREE_VAL_PYOBJ) {
        PyObject *arg = (PyObject *)argv[0].ptr;
        PyObject *content = read_stream(arg, &is_async);
        if (content != NULL) {
            if (scratch_keep(&scratch, content) < 0 ||
                py_to_val(content, &argv[0], &scratch) < 0) {
                goto done;
            }
        } else if (PyErr_Occurred()) {
            goto done;
        } else if (is_async) {
            memset(&argv[0], 0, sizeof(argv[0]));
            argv[0].tag = NODETREE_VAL_STREAM;
            stream_ref = Py_NewRef(arg);
        }
    }

    NodetreeResult res = def->new_fn(argc, argc > 0 ? argv : NULL);
    if (res.err != NODETREE_OK) {
        raise_result(res);
        goto done;
    }

    nodetree_Object *self = (nodetree_Object *)type->tp_alloc(type, 0);
    if (self == NULL) {
        if (def->free_fn != NULL) {
            def->free_fn(res.val.ptr);
        }
        goto done;
    }
    self->def = def;
    self->handle = res.val.ptr;
    self->stream = Py_XNewRef(stream_ref);
    self_obj = (PyObject *)self;

done:
    Py_XDECREF(stream_ref);
    scratch_free(&scratch);
    return self_obj;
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
            raise_result(res);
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
        Scratch scratch = {NULL};
        if (marshal_call_args(args, 0, kwds, def->new_kw_names, false, def->name, argv, &argc,
                              &scratch) < 0) {
            scratch_free(&scratch);
            return -1;
        }
        NodetreeResult res = def->init_fn((void *)self, argc, argc > 0 ? argv : NULL);
        scratch_free(&scratch);
        if (res.err != NODETREE_OK) {
            raise_result(res);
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

static PyObject *generic_repr(nodetree_Object *self) {
    return result_to_py(self->def->repr_fn(self->handle));
}

static PyObject *generic_call(nodetree_Object *self, PyObject *args, PyObject *kwds) {
    NodetreeVal argv[MAX_CALL_ARGS];
    size_t argc = 0;
    Scratch scratch = {NULL};
    PyObject *ret = NULL;
    if (marshal_call_args(args, 0, kwds, NULL, self->def->var_kwargs, self->def->name, argv,
                          &argc, &scratch) == 0) {
        ret = result_to_py(self->def->call_fn(self->handle, argc, argc > 0 ? argv : NULL));
    }
    scratch_free(&scratch);
    return ret;
}

static PyObject *generic_richcompare(nodetree_Object *self, PyObject *other, int op) {
    if ((op != Py_EQ && op != Py_NE) || Py_TYPE(self) != Py_TYPE(other)) {
        Py_RETURN_NOTIMPLEMENTED;
    }
    bool same = self->def->eq_fn(self->handle, ((nodetree_Object *)other)->handle);
    return PyBool_FromLong(same == (op == Py_EQ));
}

static Py_hash_t generic_hash(nodetree_Object *self) {
    Py_hash_t h = (Py_hash_t)self->def->hash_fn(self->handle);
    return h == -1 ? -2 : h;
}

static Py_ssize_t generic_len(nodetree_Object *self) {
    if (self->def == NULL || self->def->len_fn == NULL) {
        PyErr_SetString(PyExc_TypeError, "object has no len()");
        return -1;
    }
    return (Py_ssize_t)self->def->len_fn(self->handle);
}

static int generic_contains(nodetree_Object *self, PyObject *key) {
    NodetreeVal k;
    Scratch scratch = {NULL};
    if (py_to_val(key, &k, &scratch) < 0) {
        scratch_free(&scratch);
        PyErr_Clear();
        return 0;
    }
    NodetreeResult res = self->def->contains_fn(self->handle, &k);
    scratch_free(&scratch);
    if (res.err != NODETREE_OK) {
        raise_result(res);
        return -1;
    }
    return res.val.int_val != 0 ? 1 : 0;
}

static PyObject *generic_mp_subscript(nodetree_Object *self, PyObject *key) {
    NodetreeVal k;
    Scratch scratch = {NULL};
    PyObject *ret = NULL;
    if (py_to_val(key, &k, &scratch) == 0) {
        if (k.tag == NODETREE_VAL_BIGINT) {
            PyErr_SetString(PyExc_IndexError, "index out of range");
        } else {
            ret = result_to_py(self->def->getitem_fn(self->handle, &k));
        }
    }
    scratch_free(&scratch);
    return ret;
}

static int generic_mp_ass_subscript(nodetree_Object *self, PyObject *key, PyObject *value) {
    NodetreeVal k;
    NodetreeVal v;
    Scratch scratch = {NULL};
    int err = -1;
    if (py_to_val(key, &k, &scratch) == 0 &&
        (value == NULL || py_to_val(value, &v, &scratch) == 0)) {
        if (k.tag == NODETREE_VAL_BIGINT) {
            PyErr_SetString(PyExc_IndexError, "index out of range");
        } else {
            NodetreeResult res = self->def->setitem_fn(self->handle, &k, value != NULL ? &v : NULL);
            if (res.err != NODETREE_OK) {
                raise_result(res);
            } else {
                err = 0;
            }
        }
    }
    scratch_free(&scratch);
    return err;
}

static PyObject *generic_sq_item(nodetree_Object *self, Py_ssize_t index) {
    NodetreeVal k = {.tag = NODETREE_VAL_INT, .int_val = (ptrdiff_t)index};
    return result_to_py(self->def->getitem_fn(self->handle, &k));
}

static int generic_sq_ass_item(nodetree_Object *self, Py_ssize_t index, PyObject *value) {
    PyObject *key = PyLong_FromSsize_t(index);
    if (key == NULL) {
        return -1;
    }
    int err = generic_mp_ass_subscript(self, key, value);
    Py_DECREF(key);
    return err;
}

static PyObject *generic_prop_get(nodetree_Object *self, void *closure) {
    const NodetreePropDef *prop = (const NodetreePropDef *)closure;
    return result_to_py(prop->get(self->handle));
}

static int generic_prop_set(nodetree_Object *self, PyObject *value, void *closure) {
    const NodetreePropDef *prop = (const NodetreePropDef *)closure;
    NodetreeVal v;
    Scratch scratch = {NULL};
    if (value != NULL && py_to_val(value, &v, &scratch) < 0) {
        scratch_free(&scratch);
        return -1;
    }
    NodetreeResult res = prop->set(self->handle, value != NULL ? &v : NULL);
    scratch_free(&scratch);
    if (res.err != NODETREE_OK) {
        raise_result(res);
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
    Scratch scratch = {NULL};
    PyObject *ret = NULL;
    if (marshal_call_args(args, 1, kwds, descr->def->kw_names, false, descr->def->name, argv,
                          &argc, &scratch) == 0) {
        ret = result_to_py(descr->def->func(handle, argc, argc > 0 ? argv : NULL));
    }
    scratch_free(&scratch);
    return ret;
}

static PyObject *module_func_call(PyObject *self, PyObject *args, PyObject *kwds) {
    nodetree_MethodDescr *descr = (nodetree_MethodDescr *)self;
    NodetreeVal argv[MAX_CALL_ARGS];
    size_t argc = 0;
    Scratch scratch = {NULL};
    PyObject *ret = NULL;
    if (marshal_call_args(args, 0, kwds, descr->def->kw_names, false, descr->def->name, argv,
                          &argc, &scratch) == 0) {
        ret = result_to_py(descr->def->func(NULL, argc, argc > 0 ? argv : NULL));
    }
    scratch_free(&scratch);
    return ret;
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

    PyType_Slot slots[32];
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
        slots[n++] = (PyType_Slot){
            Py_tp_repr, def->repr_fn != NULL ? (void *)generic_repr : (void *)generic_str};
    }
    if (def->call_fn != NULL) {
        slots[n++] = (PyType_Slot){Py_tp_call, (void *)generic_call};
    }
    if (def->eq_fn != NULL && def->hash_fn != NULL) {
        slots[n++] = (PyType_Slot){Py_tp_richcompare, (void *)generic_richcompare};
        slots[n++] = (PyType_Slot){Py_tp_hash, (void *)generic_hash};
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
    if (def->new_fn == NULL) {
        flags |= Py_TPFLAGS_DISALLOW_INSTANTIATION;
    }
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
