#include <stdlib.h>
#include <string.h>

#include "py/binary.h"
#include "py/gc.h"
#include "py/obj.h"
#include "py/objint.h"
#include "py/objstr.h"
#include "py/runtime.h"
#include "py/smallint.h"
#include "py/stackctrl.h"

#include "nodetree_ffi.h"

#define MAX_NODETREE_TYPES 64
#define MAX_CALL_ARGS 8

typedef struct {
    mp_obj_full_type_t base;
    const NodetreeTypeDef *def;
} nodetree_mpy_type_t;

typedef struct {
    mp_obj_base_t base;
    const NodetreeTypeDef *def;
    void *handle;
} nodetree_mpy_obj_t;

typedef struct {
    mp_obj_base_t base;
    mp_obj_t self_obj;
    const NodetreeMethodDef *def;
} nodetree_mpy_bound_meth_t;

/*
 * Rust allocates nodetree's trees from the C heap (malloc), which
 * MicroPython's collector cannot see. Unreachable Documents and Elements
 * are freed only by their finalisers, when the GC runs, and the GC runs
 * only when the MicroPython heap is full. Without help, garbage can fill
 * the C heap first and the next allocation aborts.
 *
 * So before each call into Rust, collect once nodetree's C heap use has
 * grown by NODETREE_MPY_GC_THRESHOLD bytes since the last collection.
 * std builds report 0 and never collect here.
 */
#ifndef NODETREE_MPY_GC_THRESHOLD
#define NODETREE_MPY_GC_THRESHOLD (32 * 1024)
#endif

static size_t g_heap_after_gc = 0;

static void maybe_collect(void) {
    // The collector looks up `__del__` through nodetree_mpy_attr while it
    // sweeps, with the GC locked. gc_collect() does not check the lock, so
    // collecting then would re-enter the sweep and corrupt the heap.
    if (gc_is_locked()) {
        return;
    }
    #ifdef NODETREE_MPY_GC_STRESS
    // Debugging aid: collect on every call into Rust.
    gc_collect();
    return;
    #endif
    size_t used = nodetree_heap_used();
    if (used < g_heap_after_gc) {
        g_heap_after_gc = used;
    }
    if (used - g_heap_after_gc > NODETREE_MPY_GC_THRESHOLD) {
        gc_collect();
        g_heap_after_gc = nodetree_heap_used();
    }
}

static nodetree_mpy_type_t g_types[MAX_NODETREE_TYPES];
static size_t g_type_count = 0;


static const mp_obj_type_t nodetree_mpy_bound_meth_type;
static const mp_obj_type_t *get_or_register_type(const NodetreeTypeDef *def);

/* ---- Type registry ---- */

static const mp_obj_type_t *find_mp_type(const NodetreeTypeDef *def) {
    for (size_t i = 0; i < g_type_count; i++) {
        if (g_types[i].def == def) {
            return (const mp_obj_type_t *)&g_types[i].base;
        }
    }
    return NULL;
}

static bool is_nodetree_obj(mp_obj_t obj) {
    if (!mp_obj_is_obj(obj)) {
        return false;
    }
    const mp_obj_type_t *tp = mp_obj_get_type(obj);
    for (size_t i = 0; i < g_type_count; i++) {
        if ((const mp_obj_type_t *)&g_types[i].base == tp) {
            return true;
        }
    }
    return false;
}

/* ---- Error & value marshaling ---- */

static const mp_obj_type_t *exception_for(NodetreeErr err) {
    switch (err) {
        case NODETREE_ERR_TYPE:
            return &mp_type_TypeError;
        case NODETREE_ERR_VALUE:
            return &mp_type_ValueError;
        case NODETREE_ERR_KEY:
            return &mp_type_KeyError;
        case NODETREE_ERR_INDEX:
            return &mp_type_IndexError;
        case NODETREE_ERR_ATTR:
            return &mp_type_AttributeError;
        case NODETREE_ERR_MEMORY:
            return &mp_type_MemoryError;
        default:
            return &mp_type_RuntimeError;
    }
}

/* Frees the C heap copy of a returned text or bytes value. */
static void free_text(NodetreeVal val) {
    if (val.ptr != NULL && val.cap > 0) {
        NodetreeStr s = {(uint8_t *)val.ptr, val.len, val.cap};
        nodetree_str_free(s);
    }
}

static mp_obj_t str_from_val(NodetreeVal val) {
    mp_obj_t ret = mp_obj_new_str(val.ptr != NULL ? (const char *)val.ptr : "", val.len);
    free_text(val);
    return ret;
}

/* Raises the exception of a failed result. */
static void NORETURN raise_result(NodetreeResult res) {
    mp_obj_t text;
    if (res.msg == NULL && res.val.tag == NODETREE_VAL_STR) {
        text = str_from_val(res.val);
    } else {
        const char *msg = res.msg != NULL ? res.msg : "nodetree error";
        text = mp_obj_new_str(msg, strlen(msg));
    }
    nlr_raise(mp_obj_new_exception_arg1(exception_for(res.err), text));
}

/*
 * The type a NodetreePyKind stands for. MicroPython has no decimal module
 * and datetime is optional, so decimals are floats here and times are str.
 */
static const mp_obj_type_t *kind_type(ptrdiff_t kind) {
    switch (kind) {
        case NODETREE_KIND_INT:
            return &mp_type_int;
        #if MICROPY_PY_BUILTINS_FLOAT
        case NODETREE_KIND_FLOAT:
        case NODETREE_KIND_DECIMAL:
            return &mp_type_float;
        #endif
        case NODETREE_KIND_BOOL:
            return &mp_type_bool;
        case NODETREE_KIND_BYTES:
            return &mp_type_bytes;
        default:
            return &mp_type_str;
    }
}

/*
 * Converts an argument. The arrays made for tuples and dicts are on the
 * MicroPython heap: the collector finds them through the caller's stack.
 */
static void mp_to_val(mp_obj_t obj, NodetreeVal *out) {
    memset(out, 0, sizeof(*out));
    if (obj == MP_OBJ_NULL || obj == mp_const_none) {
        out->tag = NODETREE_VAL_NONE;
        return;
    }
    if (mp_obj_is_bool(obj)) {
        out->tag = NODETREE_VAL_BOOL;
        out->int_val = mp_obj_is_true(obj) ? 1 : 0;
        return;
    }
    if (mp_obj_is_small_int(obj)) {
        out->tag = NODETREE_VAL_INT;
        out->int_val = (ptrdiff_t)MP_OBJ_SMALL_INT_VALUE(obj);
        return;
    }
    if (mp_obj_is_int(obj)) {
        vstr_t digits;
        mp_print_t print;
        vstr_init_print(&digits, 24, &print);
        mp_obj_print_helper(&print, obj, PRINT_REPR);
        out->tag = NODETREE_VAL_BIGINT;
        out->len = digits.len;
        out->ptr = vstr_null_terminated_str(&digits);
        return;
    }
    if (mp_obj_is_str(obj)) {
        size_t len = 0;
        const char *ptr = mp_obj_str_get_data(obj, &len);
        out->tag = NODETREE_VAL_STR;
        out->ptr = (void *)ptr;
        out->len = len;
        return;
    }
    if (is_nodetree_obj(obj)) {
        nodetree_mpy_obj_t *nobj = MP_OBJ_TO_PTR(obj);
        out->tag = NODETREE_VAL_OBJ;
        out->ptr = nobj->handle;
        out->type_def = nobj->def;
        return;
    }
    #if MICROPY_PY_BUILTINS_FLOAT
    if (mp_obj_is_float(obj)) {
        out->tag = NODETREE_VAL_FLOAT;
        out->float_val = (double)mp_obj_get_float(obj);
        return;
    }
    #endif
    if (mp_obj_is_type(obj, &mp_type_tuple) || mp_obj_is_type(obj, &mp_type_list)) {
        size_t n = 0;
        mp_obj_t *items = NULL;
        mp_obj_get_array(obj, &n, &items);
        mp_stack_check();
        NodetreeVal *vals = m_new0(NodetreeVal, n + 1);
        for (size_t i = 0; i < n; i++) {
            mp_to_val(items[i], &vals[i]);
        }
        out->tag = mp_obj_is_type(obj, &mp_type_tuple) ? NODETREE_VAL_TUPLE : NODETREE_VAL_LIST;
        out->ptr = vals;
        out->len = n;
        return;
    }
    if (mp_obj_is_type(obj, &mp_type_dict)) {
        mp_map_t *map = mp_obj_dict_get_map(obj);
        NodetreeVal *flat = m_new0(NodetreeVal, map->used * 2 + 1);
        size_t n = 0;
        for (size_t i = 0; i < map->alloc; i++) {
            if (!mp_map_slot_is_filled(map, i)) {
                continue;
            }
            if (!mp_obj_is_str(map->table[i].key)) {
                mp_raise_TypeError(MP_ERROR_TEXT("dict keys must be str"));
            }
            mp_to_val(map->table[i].key, &flat[n * 2]);
            mp_to_val(map->table[i].value, &flat[n * 2 + 1]);
            n++;
        }
        out->tag = NODETREE_VAL_DICT;
        out->ptr = flat;
        out->len = n;
        return;
    }
    if (mp_obj_is_type(obj, &mp_type_range)) {
        if (mp_obj_get_int(mp_load_attr(obj, MP_QSTR_step)) != 1) {
            mp_raise_ValueError(MP_ERROR_TEXT("the range must have a step of 1"));
        }
        NodetreeVal *ends = m_new0(NodetreeVal, 2);
        mp_to_val(mp_load_attr(obj, MP_QSTR_start), &ends[0]);
        mp_to_val(mp_load_attr(obj, MP_QSTR_stop), &ends[1]);
        out->tag = NODETREE_VAL_RANGE;
        out->ptr = ends;
        out->len = 2;
        return;
    }
    if (mp_obj_is_type(obj, &mp_type_type)) {
        for (int kind = 0; kind < NODETREE_KIND_COUNT; kind++) {
            if (kind_type(kind) == MP_OBJ_TO_PTR(obj)) {
                out->tag = NODETREE_VAL_TYPE;
                out->int_val = kind;
                return;
            }
        }
    }
    mp_buffer_info_t bufinfo;
    if (mp_get_buffer(obj, &bufinfo, MP_BUFFER_READ)) {
        out->tag = NODETREE_VAL_BYTES;
        out->ptr = bufinfo.buf;
        out->len = bufinfo.len;
        return;
    }
    /* Rust says what it expected instead. */
    out->tag = NODETREE_VAL_PYOBJ;
    out->ptr = MP_OBJ_TO_PTR(obj);
}

static mp_obj_t val_to_mp(NodetreeVal val);

/* Converts, and so frees, every value of an array, then the array. */
static mp_obj_t array_to_mp(NodetreeVal val) {
    const NodetreeVal *vals = (const NodetreeVal *)val.ptr;
    size_t n = val.tag == NODETREE_VAL_DICT ? val.len * 2 : val.len;
    mp_obj_t *items = m_new0(mp_obj_t, n + 1);
    for (size_t i = 0; i < n; i++) {
        items[i] = val_to_mp(vals[i]);
    }
    nodetree_array_free(val);
    if (val.tag == NODETREE_VAL_LIST) {
        return mp_obj_new_list(n, items);
    }
    if (val.tag == NODETREE_VAL_RANGE) {
        return mp_call_function_n_kw(MP_OBJ_FROM_PTR(&mp_type_range), n, 0, items);
    }
    if (val.tag == NODETREE_VAL_DICT) {
        mp_obj_t dict = mp_obj_new_dict(val.len);
        for (size_t i = 0; i < n; i += 2) {
            mp_obj_dict_store(dict, items[i], items[i + 1]);
        }
        return dict;
    }
    return mp_obj_new_tuple(n, items);
}

static mp_obj_t val_to_mp(NodetreeVal val) {
    switch (val.tag) {
        case NODETREE_VAL_NONE:
            return mp_const_none;
        case NODETREE_VAL_BOOL:
            return mp_obj_new_bool(val.int_val != 0);
        case NODETREE_VAL_INT:
            return mp_obj_new_int(val.int_val);
        case NODETREE_VAL_FLOAT:
            #if MICROPY_PY_BUILTINS_FLOAT
            return mp_obj_new_float((mp_float_t)val.float_val);
            #else
            return mp_obj_new_int((mp_int_t)val.float_val);
            #endif
        case NODETREE_VAL_STR:
            return str_from_val(val);
        case NODETREE_VAL_BYTES: {
            mp_obj_t ret = mp_obj_new_bytes((const byte *)val.ptr, val.len);
            free_text(val);
            return ret;
        }
        case NODETREE_VAL_BIGINT:
        case NODETREE_VAL_DECIMAL: {
            ptrdiff_t kind =
                val.tag == NODETREE_VAL_BIGINT ? NODETREE_KIND_INT : NODETREE_KIND_DECIMAL;
            mp_obj_t text = str_from_val(val);
            return mp_call_function_1(MP_OBJ_FROM_PTR(kind_type(kind)), text);
        }
        case NODETREE_VAL_TYPE:
            return MP_OBJ_FROM_PTR(kind_type(val.int_val));
        case NODETREE_VAL_TUPLE:
        case NODETREE_VAL_LIST:
        case NODETREE_VAL_DICT:
        case NODETREE_VAL_RANGE:
            return array_to_mp(val);
        case NODETREE_VAL_OBJ: {
            if (val.type_def == NULL) {
                mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT("unregistered nodetree type"));
            }
            const mp_obj_type_t *mp_type = get_or_register_type(val.type_def);
            nodetree_mpy_obj_t *obj = mp_obj_malloc_with_finaliser(nodetree_mpy_obj_t, mp_type);
            obj->def = val.type_def;
            obj->handle = val.ptr;
            return MP_OBJ_FROM_PTR(obj);
        }
        default:
            mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT("unsupported return value"));
    }
}

static mp_obj_t result_to_mp(NodetreeResult res) {
    if (res.err != NODETREE_OK) {
        raise_result(res);
    }
    return val_to_mp(res.val);
}

/* Positional arguments, then keywords as (name, value) pairs. */
static size_t marshal_call_args(size_t n_args, size_t n_kw, const mp_obj_t *args,
                                const char *const *kw_names, bool var_kwargs,
                                NodetreeVal *argv) {
    if (n_args + (var_kwargs ? 1 : 0) > MAX_CALL_ARGS) {
        mp_raise_TypeError(MP_ERROR_TEXT("too many arguments"));
    }
    const mp_obj_t *kw = args + n_args;
    if (kw_names == NULL) {
        for (size_t i = 0; i < n_args; i++) {
            mp_to_val(args[i], &argv[i]);
        }
        if (!var_kwargs) {
            if (n_kw != 0) {
                mp_raise_TypeError(MP_ERROR_TEXT("unexpected keyword argument"));
            }
            return n_args;
        }
        NodetreeVal *flat = m_new0(NodetreeVal, n_kw * 2 + 1);
        for (size_t i = 0; i < n_kw * 2; i++) {
            mp_to_val(kw[i], &flat[i]);
        }
        memset(&argv[n_args], 0, sizeof(argv[0]));
        argv[n_args].tag = NODETREE_VAL_DICT;
        argv[n_args].ptr = flat;
        argv[n_args].len = n_kw;
        return n_args + 1;
    }
    size_t count = 0;
    while (kw_names[count] != NULL && count < MAX_CALL_ARGS) {
        memset(&argv[count], 0, sizeof(argv[0]));
        argv[count].tag = NODETREE_VAL_UNSET;
        count++;
    }
    if (n_args > count) {
        mp_raise_TypeError(MP_ERROR_TEXT("too many arguments"));
    }
    for (size_t i = 0; i < n_args; i++) {
        mp_to_val(args[i], &argv[i]);
    }
    size_t used = n_args;
    for (size_t k = 0; k < n_kw; k++) {
        const char *name = mp_obj_str_get_str(kw[k * 2]);
        size_t i = 0;
        while (i < count && strcmp(kw_names[i], name) != 0) {
            i++;
        }
        if (i == count) {
            mp_raise_TypeError(MP_ERROR_TEXT("unexpected keyword argument"));
        }
        if (argv[i].tag != NODETREE_VAL_UNSET) {
            mp_raise_TypeError(MP_ERROR_TEXT("argument given twice"));
        }
        mp_to_val(kw[k * 2 + 1], &argv[i]);
        if (i + 1 > used) {
            used = i + 1;
        }
    }
    return used;
}

/* ---- Generic object slots ---- */

static mp_obj_t nodetree_mpy_del(mp_obj_t self_in) {
    nodetree_mpy_obj_t *self = MP_OBJ_TO_PTR(self_in);
    if (self->handle != NULL && self->def != NULL && self->def->free_fn != NULL) {
        self->def->free_fn(self->handle);
        self->handle = NULL;
    }
    return mp_const_none;
}
static MP_DEFINE_CONST_FUN_OBJ_1(nodetree_mpy_del_obj, nodetree_mpy_del);

static mp_obj_t nodetree_mpy_subscr(mp_obj_t self_in, mp_obj_t index, mp_obj_t value);

/* `for` loops use this, up to the first IndexError. */
static mp_obj_t nodetree_mpy_getitem(mp_obj_t self_in, mp_obj_t index) {
    mp_obj_t ret = nodetree_mpy_subscr(self_in, index, MP_OBJ_SENTINEL);
    if (ret == MP_OBJ_NULL) {
        mp_raise_TypeError(MP_ERROR_TEXT("object has no items"));
    }
    return ret;
}
static MP_DEFINE_CONST_FUN_OBJ_2(nodetree_mpy_getitem_obj, nodetree_mpy_getitem);

static const mp_rom_map_elem_t nodetree_mpy_locals_dict_table[] = {
    { MP_ROM_QSTR(MP_QSTR___del__), MP_ROM_PTR(&nodetree_mpy_del_obj) },
    { MP_ROM_QSTR(MP_QSTR___getitem__), MP_ROM_PTR(&nodetree_mpy_getitem_obj) },
};
static MP_DEFINE_CONST_DICT(nodetree_mpy_locals_dict, nodetree_mpy_locals_dict_table);

static mp_obj_t nodetree_mpy_make_new(const mp_obj_type_t *type_in, size_t n_args,
                                      size_t n_kw, const mp_obj_t *args) {
    maybe_collect();
    const nodetree_mpy_type_t *ntype = (const nodetree_mpy_type_t *)type_in;
    const NodetreeTypeDef *def = ntype->def;
    if (def == NULL || def->new_fn == NULL) {
        mp_raise_TypeError(MP_ERROR_TEXT("cannot instantiate type"));
    }
    NodetreeVal argv[MAX_CALL_ARGS];
    size_t argc = marshal_call_args(n_args, n_kw, args, def->new_kw_names, def->var_kwargs, argv);
    if (def->accepts_stream && n_args > 0 && argv[0].tag == NODETREE_VAL_PYOBJ) {
        mp_obj_t read_method[2];
        mp_load_method_maybe(args[0], MP_QSTR_read, read_method);
        if (read_method[0] != MP_OBJ_NULL) {
            mp_to_val(mp_call_method_n_kw(0, 0, read_method), &argv[0]);
        }
    }

    NodetreeResult res = def->new_fn(argc, argc > 0 ? argv : NULL);
    if (res.err != NODETREE_OK) {
        raise_result(res);
    }

    nodetree_mpy_obj_t *self = mp_obj_malloc_with_finaliser(nodetree_mpy_obj_t, type_in);
    self->def = def;
    self->handle = res.val.ptr;
    return MP_OBJ_FROM_PTR(self);
}

static void nodetree_mpy_print(const mp_print_t *print, mp_obj_t self_in, mp_print_kind_t kind) {
    nodetree_mpy_obj_t *self = MP_OBJ_TO_PTR(self_in);
    if (self->def == NULL || self->def->str_fn == NULL) {
        mp_printf(print, "<%s>", qstr_str(self->base.type->name));
        return;
    }
    NodetreeStrFn text = kind == PRINT_REPR && self->def->repr_fn != NULL ? self->def->repr_fn
                                                                          : self->def->str_fn;
    NodetreeResult res = text(self->handle);
    if (res.err != NODETREE_OK) {
        raise_result(res);
    }
    if (res.val.ptr != NULL) {
        mp_print_strn(print, (const char *)res.val.ptr, res.val.len, 0, 0, 0);
        NodetreeStr s = {(uint8_t *)res.val.ptr, res.val.len, res.val.cap};
        nodetree_str_free(s);
    }
}

static mp_obj_t nodetree_mpy_unary_op(mp_unary_op_t op, mp_obj_t self_in) {
    nodetree_mpy_obj_t *self = MP_OBJ_TO_PTR(self_in);
    if (op == MP_UNARY_OP_LEN && self->def != NULL && self->def->len_fn != NULL) {
        return mp_obj_new_int(self->def->len_fn(self->handle));
    }
    if (op == MP_UNARY_OP_HASH && self->def != NULL && self->def->hash_fn != NULL) {
        return MP_OBJ_NEW_SMALL_INT(self->def->hash_fn(self->handle) & MP_SMALL_INT_MAX);
    }
    return MP_OBJ_NULL;
}

static mp_obj_t nodetree_mpy_binary_op(mp_binary_op_t op, mp_obj_t lhs_in, mp_obj_t rhs_in) {
    nodetree_mpy_obj_t *self = MP_OBJ_TO_PTR(lhs_in);
    if (op == MP_BINARY_OP_CONTAINS && self->def != NULL && self->def->contains_fn != NULL) {
        NodetreeVal k;
        mp_to_val(rhs_in, &k);
        NodetreeResult res = self->def->contains_fn(self->handle, &k);
        if (res.err != NODETREE_OK) {
            raise_result(res);
        }
        return mp_obj_new_bool(res.val.int_val != 0);
    }
    if (op == MP_BINARY_OP_EQUAL && self->def != NULL && self->def->eq_fn != NULL) {
        if (mp_obj_get_type(lhs_in) != mp_obj_get_type(rhs_in)) {
            return mp_const_false;
        }
        nodetree_mpy_obj_t *other = MP_OBJ_TO_PTR(rhs_in);
        return mp_obj_new_bool(self->def->eq_fn(self->handle, other->handle));
    }
    return MP_OBJ_NULL;
}

static mp_obj_t nodetree_mpy_call(mp_obj_t self_in, size_t n_args, size_t n_kw,
                                  const mp_obj_t *args) {
    maybe_collect();
    nodetree_mpy_obj_t *self = MP_OBJ_TO_PTR(self_in);
    NodetreeVal argv[MAX_CALL_ARGS];
    size_t argc = marshal_call_args(n_args, n_kw, args, NULL, self->def->var_kwargs, argv);
    return result_to_mp(self->def->call_fn(self->handle, argc, argc > 0 ? argv : NULL));
}

static const NodetreeMethodDef *find_bytes_method(const NodetreeTypeDef *def) {
    for (const NodetreeMethodDef *m = def->methods; m != NULL && m->name != NULL; m++) {
        if (strcmp(m->name, "__bytes__") == 0) {
            return m;
        }
    }
    return NULL;
}

/* bytes(obj): MicroPython asks for a buffer where CPython calls __bytes__. */
static mp_int_t nodetree_mpy_buffer(mp_obj_t self_in, mp_buffer_info_t *bufinfo, mp_uint_t flags) {
    if (flags != MP_BUFFER_READ) {
        return 1;
    }
    maybe_collect();
    nodetree_mpy_obj_t *self = MP_OBJ_TO_PTR(self_in);
    mp_obj_t bytes = result_to_mp(find_bytes_method(self->def)->func(self->handle, 0, NULL));
    mp_get_buffer_raise(bytes, bufinfo, MP_BUFFER_READ);
    return 0;
}

static mp_obj_t nodetree_mpy_subscr(mp_obj_t self_in, mp_obj_t index, mp_obj_t value) {
    maybe_collect();
    nodetree_mpy_obj_t *self = MP_OBJ_TO_PTR(self_in);
    NodetreeVal k;
    mp_to_val(index, &k);
    if (k.tag == NODETREE_VAL_BIGINT) {
        mp_raise_msg(&mp_type_IndexError, MP_ERROR_TEXT("index out of range"));
    }

    if (value == MP_OBJ_SENTINEL) {
        if (self->def->getitem_fn == NULL) {
            return MP_OBJ_NULL;
        }
        return result_to_mp(self->def->getitem_fn(self->handle, &k));
    }

    if (self->def->setitem_fn == NULL) {
        return MP_OBJ_NULL;
    }

    NodetreeVal v;
    NodetreeVal *vp = NULL;
    if (value != MP_OBJ_NULL) {
        mp_to_val(value, &v);
        vp = &v;
    }
    NodetreeResult res = self->def->setitem_fn(self->handle, &k, vp);
    if (res.err != NODETREE_OK) {
        raise_result(res);
    }
    return mp_const_none;
}

static mp_obj_t bound_meth_call(mp_obj_t self_in, size_t n_args, size_t n_kw, const mp_obj_t *args) {
    maybe_collect();
    nodetree_mpy_bound_meth_t *bm = MP_OBJ_TO_PTR(self_in);
    nodetree_mpy_obj_t *target = MP_OBJ_TO_PTR(bm->self_obj);
    NodetreeVal argv[MAX_CALL_ARGS];
    size_t argc = marshal_call_args(n_args, n_kw, args, bm->def->kw_names, false, argv);
    return result_to_mp(bm->def->func(target->handle, argc, argc > 0 ? argv : NULL));
}

static MP_DEFINE_CONST_OBJ_TYPE(
    nodetree_mpy_bound_meth_type,
    MP_QSTR_bound_method,
    MP_TYPE_FLAG_NONE,
    call, bound_meth_call
);

static void nodetree_mpy_attr(mp_obj_t self_in, qstr attr, mp_obj_t *dest) {
    maybe_collect();
    nodetree_mpy_obj_t *self = MP_OBJ_TO_PTR(self_in);
    const char *name = qstr_str(attr);

    if (dest[0] == MP_OBJ_NULL) {
        if (self->def->props != NULL) {
            for (size_t i = 0; self->def->props[i].name != NULL; i++) {
                if (strcmp(self->def->props[i].name, name) == 0) {
                    if (self->def->props[i].get != NULL) {
                        dest[0] = result_to_mp(self->def->props[i].get(self->handle));
                    }
                    return;
                }
            }
        }
        if (self->def->methods != NULL) {
            for (size_t i = 0; self->def->methods[i].name != NULL; i++) {
                if (strcmp(self->def->methods[i].name, name) == 0) {
                    nodetree_mpy_bound_meth_t *bm =
                        mp_obj_malloc(nodetree_mpy_bound_meth_t, &nodetree_mpy_bound_meth_type);
                    bm->self_obj = self_in;
                    bm->def = &self->def->methods[i];
                    dest[0] = MP_OBJ_FROM_PTR(bm);
                    return;
                }
            }
        }
        dest[1] = MP_OBJ_SENTINEL;
        return;
    }

    if (self->def->props != NULL) {
        for (size_t i = 0; self->def->props[i].name != NULL; i++) {
            if (strcmp(self->def->props[i].name, name) == 0) {
                if (self->def->props[i].set == NULL) {
                    mp_raise_TypeError(MP_ERROR_TEXT("read-only attribute"));
                }
                NodetreeVal v;
                NodetreeVal *vp = NULL;
                if (dest[1] != MP_OBJ_SENTINEL) {
                    mp_to_val(dest[1], &v);
                    vp = &v;
                }
                NodetreeResult res = self->def->props[i].set(self->handle, vp);
                if (res.err != NODETREE_OK) {
                    raise_result(res);
                }
                dest[0] = MP_OBJ_NULL;
                return;
            }
        }
    }
}

/* ---- Module & type registration ---- */

static const mp_obj_type_t *get_or_register_type(const NodetreeTypeDef *def) {
    const mp_obj_type_t *existing = find_mp_type(def);
    if (existing != NULL) {
        return existing;
    }
    if (g_type_count >= MAX_NODETREE_TYPES) {
        mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT("too many nodetree types"));
    }

    nodetree_mpy_type_t *nt = &g_types[g_type_count++];
    memset(nt, 0, sizeof(*nt));
    nt->def = def;
    nt->base.base.type = &mp_type_type;
    nt->base.flags = MP_TYPE_FLAG_NONE;
    nt->base.name = qstr_from_strn(def->name, strlen(def->name));

    uint8_t slot = 0;
    if (def->new_fn != NULL) {
        MP_OBJ_TYPE_SET_SLOT(&nt->base, make_new, nodetree_mpy_make_new, slot);
        slot++;
    }
    MP_OBJ_TYPE_SET_SLOT(&nt->base, print, nodetree_mpy_print, slot);
    slot++;
    MP_OBJ_TYPE_SET_SLOT(&nt->base, attr, nodetree_mpy_attr, slot);
    slot++;
    MP_OBJ_TYPE_SET_SLOT(&nt->base, locals_dict, &nodetree_mpy_locals_dict, slot);
    slot++;
    if (def->len_fn != NULL || def->hash_fn != NULL) {
        MP_OBJ_TYPE_SET_SLOT(&nt->base, unary_op, nodetree_mpy_unary_op, slot);
        slot++;
    }
    if (find_bytes_method(def) != NULL) {
        MP_OBJ_TYPE_SET_SLOT(&nt->base, buffer, nodetree_mpy_buffer, slot);
        slot++;
    }
    if (def->call_fn != NULL) {
        MP_OBJ_TYPE_SET_SLOT(&nt->base, call, nodetree_mpy_call, slot);
        slot++;
    }
    if (def->contains_fn != NULL || def->eq_fn != NULL) {
        MP_OBJ_TYPE_SET_SLOT(&nt->base, binary_op, nodetree_mpy_binary_op, slot);
        slot++;
    }
    if (def->getitem_fn != NULL || def->setitem_fn != NULL) {
        MP_OBJ_TYPE_SET_SLOT(&nt->base, subscr, nodetree_mpy_subscr, slot);
        slot++;
    }

    return (const mp_obj_type_t *)&nt->base;
}

void nodetree_module_attr(mp_obj_t self_in, qstr attr, mp_obj_t *dest) {
    (void)self_in;
    if (dest[0] != MP_OBJ_NULL) {
        return;
    }
    const char *name = qstr_str(attr);
    const NodetreeModuleDef *root = nodetree_root_module();

    if (attr == MP_QSTR___doc__ && root->doc != NULL) {
        dest[0] = mp_obj_new_str(root->doc, strlen(root->doc));
        return;
    }
    if (attr == MP_QSTR___version__) {
        const char *ver = nodetree_version();
        dest[0] = mp_obj_new_str(ver, strlen(ver));
        return;
    }
    if (attr == MP_QSTR___credits__) {
        const char *cred = nodetree_credits();
        dest[0] = mp_obj_new_str(cred, strlen(cred));
        return;
    }
    if (root->types != NULL) {
        for (size_t i = 0; root->types[i] != NULL; i++) {
            if (strcmp(root->types[i]->name, name) == 0) {
                dest[0] = MP_OBJ_FROM_PTR(get_or_register_type(root->types[i]));
                return;
            }
        }
    }
}

static mp_obj_t nodetree_mpy_version(void) {
    const char *ver = nodetree_version();
    return mp_obj_new_str(ver, strlen(ver));
}
static MP_DEFINE_CONST_FUN_OBJ_0(nodetree_mpy_version_obj, nodetree_mpy_version);

static const mp_rom_map_elem_t nodetree_module_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_nodetree) },
    { MP_ROM_QSTR(MP_QSTR_version), MP_ROM_PTR(&nodetree_mpy_version_obj) },
};
static MP_DEFINE_CONST_DICT(nodetree_module_globals, nodetree_module_globals_table);

const mp_obj_module_t nodetree_user_cmodule = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&nodetree_module_globals,
};

MP_REGISTER_MODULE(MP_QSTR_nodetree, nodetree_user_cmodule);
MP_REGISTER_MODULE_DELEGATION(nodetree_user_cmodule, nodetree_module_attr);
