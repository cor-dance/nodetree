#include <stdlib.h>
#include <string.h>

#include "py/binary.h"
#include "py/gc.h"
#include "py/obj.h"
#include "py/objint.h"
#include "py/objstr.h"
#include "py/runtime.h"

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

static void NORETURN raise_nodetree_err(NodetreeErr err, const char *msg) {
    const char *text = msg != NULL ? msg : "nodetree error";
    switch (err) {
        case NODETREE_ERR_TYPE:
            mp_raise_msg(&mp_type_TypeError, MP_ERROR_TEXT(text));
        case NODETREE_ERR_VALUE:
            mp_raise_msg(&mp_type_ValueError, MP_ERROR_TEXT(text));
        case NODETREE_ERR_KEY:
            mp_raise_msg(&mp_type_KeyError, MP_ERROR_TEXT(text));
        case NODETREE_ERR_INDEX:
            mp_raise_msg(&mp_type_IndexError, MP_ERROR_TEXT(text));
        case NODETREE_ERR_MEMORY:
            mp_raise_msg(&mp_type_MemoryError, MP_ERROR_TEXT(text));
        default:
            mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT(text));
    }
}

static mp_obj_t str_from_val(NodetreeVal val) {
    if (val.ptr == NULL) {
        return mp_obj_new_str("", 0);
    }
    mp_obj_t ret = mp_obj_new_str((const char *)val.ptr, val.len);
    NodetreeStr s = {(uint8_t *)val.ptr, val.len, val.cap};
    nodetree_str_free(s);
    return ret;
}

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
    if (mp_obj_is_int(obj)) {
        out->tag = NODETREE_VAL_INT;
        out->int_val = (ptrdiff_t)mp_obj_get_int(obj);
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
    if (mp_obj_is_type(obj, &mp_type_bytes) || mp_obj_is_type(obj, &mp_type_bytearray)) {
        mp_buffer_info_t bufinfo;
        mp_get_buffer_raise(obj, &bufinfo, MP_BUFFER_READ);
        out->tag = NODETREE_VAL_BYTES;
        out->ptr = bufinfo.buf;
        out->len = bufinfo.len;
        return;
    }
    if (is_nodetree_obj(obj)) {
        nodetree_mpy_obj_t *nobj = MP_OBJ_TO_PTR(obj);
        out->tag = NODETREE_VAL_OBJ;
        out->ptr = nobj->handle;
        out->type_def = nobj->def;
        return;
    }
    mp_raise_TypeError(MP_ERROR_TEXT("unsupported argument type"));
}

static mp_obj_t result_to_mp(NodetreeResult res) {
    if (res.err != NODETREE_OK) {
        raise_nodetree_err(res.err, res.msg);
    }
    switch (res.val.tag) {
        case NODETREE_VAL_NONE:
            return mp_const_none;
        case NODETREE_VAL_BOOL:
            return mp_obj_new_bool(res.val.int_val != 0);
        case NODETREE_VAL_INT:
            return mp_obj_new_int(res.val.int_val);
        case NODETREE_VAL_STR:
            return str_from_val(res.val);
        case NODETREE_VAL_OBJ: {
            if (res.val.type_def == NULL) {
                mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT("unregistered nodetree type"));
            }
            const mp_obj_type_t *mp_type = get_or_register_type(res.val.type_def);
            nodetree_mpy_obj_t *obj = mp_obj_malloc_with_finaliser(nodetree_mpy_obj_t, mp_type);
            obj->def = res.val.type_def;
            obj->handle = res.val.ptr;
            return MP_OBJ_FROM_PTR(obj);
        }
        default:
            mp_raise_msg(&mp_type_RuntimeError, MP_ERROR_TEXT("unsupported return value"));
    }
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

static const mp_rom_map_elem_t nodetree_mpy_locals_dict_table[] = {
    { MP_ROM_QSTR(MP_QSTR___del__), MP_ROM_PTR(&nodetree_mpy_del_obj) },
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
    if (n_kw != 0) {
        mp_raise_TypeError(MP_ERROR_TEXT("keyword arguments are not supported"));
    }
    if (n_args > MAX_CALL_ARGS) {
        mp_raise_TypeError(MP_ERROR_TEXT("too many arguments"));
    }

    NodetreeVal argv[MAX_CALL_ARGS];
    mp_obj_t read_method[2];
    if (def->accepts_stream && n_args == 1) {
        mp_obj_t arg = args[0];
        if (arg != mp_const_none && !mp_obj_is_str(arg) &&
            !mp_obj_is_type(arg, &mp_type_bytes) &&
            !mp_obj_is_type(arg, &mp_type_bytearray)) {
            mp_load_method_maybe(arg, MP_QSTR_read, read_method);
            if (read_method[0] != MP_OBJ_NULL) {
                mp_obj_t content = mp_call_method_n_kw(0, 0, read_method);
                mp_to_val(content, &argv[0]);
                goto call_new;
            }
        }
    }

    for (size_t i = 0; i < n_args; i++) {
        mp_to_val(args[i], &argv[i]);
    }

call_new:;
    NodetreeResult res = def->new_fn(n_args, n_args > 0 ? argv : NULL);
    if (res.err != NODETREE_OK) {
        raise_nodetree_err(res.err, res.msg);
    }

    nodetree_mpy_obj_t *self = mp_obj_malloc_with_finaliser(nodetree_mpy_obj_t, type_in);
    self->def = def;
    self->handle = res.val.ptr;
    return MP_OBJ_FROM_PTR(self);
}

static void nodetree_mpy_print(const mp_print_t *print, mp_obj_t self_in, mp_print_kind_t kind) {
    (void)kind;
    nodetree_mpy_obj_t *self = MP_OBJ_TO_PTR(self_in);
    if (self->def == NULL || self->def->str_fn == NULL) {
        mp_printf(print, "<%s>", qstr_str(self->base.type->name));
        return;
    }
    NodetreeResult res = self->def->str_fn(self->handle);
    if (res.err != NODETREE_OK) {
        raise_nodetree_err(res.err, res.msg);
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
    return MP_OBJ_NULL;
}

static mp_obj_t nodetree_mpy_binary_op(mp_binary_op_t op, mp_obj_t lhs_in, mp_obj_t rhs_in) {
    nodetree_mpy_obj_t *self = MP_OBJ_TO_PTR(lhs_in);
    if (op == MP_BINARY_OP_CONTAINS && self->def != NULL && self->def->contains_fn != NULL) {
        NodetreeVal k;
        mp_to_val(rhs_in, &k);
        NodetreeResult res = self->def->contains_fn(self->handle, &k);
        if (res.err != NODETREE_OK) {
            raise_nodetree_err(res.err, res.msg);
        }
        return mp_obj_new_bool(res.val.int_val != 0);
    }
    return MP_OBJ_NULL;
}

static mp_obj_t nodetree_mpy_subscr(mp_obj_t self_in, mp_obj_t index, mp_obj_t value) {
    maybe_collect();
    nodetree_mpy_obj_t *self = MP_OBJ_TO_PTR(self_in);
    NodetreeVal k;
    mp_to_val(index, &k);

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
        raise_nodetree_err(res.err, res.msg);
    }
    return mp_const_none;
}

static mp_obj_t bound_meth_call(mp_obj_t self_in, size_t n_args, size_t n_kw, const mp_obj_t *args) {
    maybe_collect();
    if (n_kw != 0) {
        mp_raise_TypeError(MP_ERROR_TEXT("keyword arguments are not supported"));
    }
    if (n_args > MAX_CALL_ARGS) {
        mp_raise_TypeError(MP_ERROR_TEXT("too many arguments"));
    }
    nodetree_mpy_bound_meth_t *bm = MP_OBJ_TO_PTR(self_in);
    nodetree_mpy_obj_t *target = MP_OBJ_TO_PTR(bm->self_obj);
    NodetreeVal argv[MAX_CALL_ARGS];
    for (size_t i = 0; i < n_args; i++) {
        mp_to_val(args[i], &argv[i]);
    }
    return result_to_mp(bm->def->func(target->handle, n_args, n_args > 0 ? argv : NULL));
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
                    raise_nodetree_err(res.err, res.msg);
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
    if (def->len_fn != NULL) {
        MP_OBJ_TYPE_SET_SLOT(&nt->base, unary_op, nodetree_mpy_unary_op, slot);
        slot++;
    }
    if (def->contains_fn != NULL) {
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
