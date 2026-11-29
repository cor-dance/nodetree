#include <stdlib.h>
#include <string.h>

#include "py/binary.h"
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

static nodetree_mpy_type_t g_types[MAX_NODETREE_TYPES];
static size_t g_type_count = 0;

MP_REGISTER_ROOT_POINTER(mp_obj_t nodetree_mpy_mod_cache);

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

static mp_obj_t build_submodule(const NodetreeModuleDef *def) {
    if (MP_STATE_VM(nodetree_mpy_mod_cache) == MP_OBJ_NULL) {
        MP_STATE_VM(nodetree_mpy_mod_cache) = mp_obj_new_dict(4);
    }
    mp_obj_t key = MP_OBJ_NEW_QSTR(qstr_from_strn(def->full_name, strlen(def->full_name)));
    mp_map_elem_t *cached = mp_map_lookup(
        &((mp_obj_dict_t *)MP_OBJ_TO_PTR(MP_STATE_VM(nodetree_mpy_mod_cache)))->map,
        key, MP_MAP_LOOKUP);
    if (cached != NULL) {
        return cached->value;
    }

    mp_obj_t mod = mp_obj_new_module(qstr_from_strn(def->full_name, strlen(def->full_name)));
    mp_obj_dict_t *globals = mp_obj_module_get_globals(mod);

    if (def->doc != NULL) {
        mp_obj_dict_store(globals, MP_OBJ_NEW_QSTR(MP_QSTR___doc__),
                          mp_obj_new_str(def->doc, strlen(def->doc)));
    }
    if (def->types != NULL) {
        for (size_t i = 0; def->types[i] != NULL; i++) {
            const mp_obj_type_t *tp = get_or_register_type(def->types[i]);
            qstr tname = qstr_from_strn(def->types[i]->name, strlen(def->types[i]->name));
            mp_obj_dict_store(globals, MP_OBJ_NEW_QSTR(tname), MP_OBJ_FROM_PTR(tp));
        }
    }
    if (def->submodules != NULL) {
        for (size_t i = 0; def->submodules[i] != NULL; i++) {
            mp_obj_t sub = build_submodule(def->submodules[i]);
            qstr sname = qstr_from_strn(def->submodules[i]->name, strlen(def->submodules[i]->name));
            mp_obj_dict_store(globals, MP_OBJ_NEW_QSTR(sname), sub);
        }
    }

    mp_obj_dict_store(MP_OBJ_TO_PTR(MP_STATE_VM(nodetree_mpy_mod_cache)), key, mod);
    return mod;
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
    if (root->submodules != NULL) {
        for (size_t i = 0; root->submodules[i] != NULL; i++) {
            if (strcmp(root->submodules[i]->name, name) == 0) {
                dest[0] = build_submodule(root->submodules[i]);
                return;
            }
        }
    }
}

static mp_obj_t submod_getattr(const char *mod_name, mp_obj_t attr_in) {
    const char *attr_name = mp_obj_str_get_str(attr_in);
    const NodetreeModuleDef *root = nodetree_root_module();
    const NodetreeModuleDef *sub = NULL;
    if (root->submodules != NULL) {
        for (size_t i = 0; root->submodules[i] != NULL; i++) {
            if (strcmp(root->submodules[i]->name, mod_name) == 0) {
                sub = root->submodules[i];
                break;
            }
        }
    }
    if (sub == NULL) {
        mp_raise_msg(&mp_type_AttributeError, MP_ERROR_TEXT("module not found"));
    }
    if (strcmp(attr_name, "__doc__") == 0 && sub->doc != NULL) {
        return mp_obj_new_str(sub->doc, strlen(sub->doc));
    }
    if (sub->types != NULL) {
        for (size_t i = 0; sub->types[i] != NULL; i++) {
            if (strcmp(sub->types[i]->name, attr_name) == 0) {
                return MP_OBJ_FROM_PTR(get_or_register_type(sub->types[i]));
            }
        }
    }
    mp_raise_msg_varg(&mp_type_AttributeError, MP_ERROR_TEXT("'%s' has no attribute '%s'"),
                      mod_name, attr_name);
}

static mp_obj_t sax_getattr(mp_obj_t attr) { return submod_getattr("sax", attr); }
static MP_DEFINE_CONST_FUN_OBJ_1(sax_getattr_obj, sax_getattr);

static mp_obj_t dom_getattr(mp_obj_t attr) { return submod_getattr("dom", attr); }
static MP_DEFINE_CONST_FUN_OBJ_1(dom_getattr_obj, dom_getattr);

static mp_obj_t orm_getattr(mp_obj_t attr) { return submod_getattr("orm", attr); }
static MP_DEFINE_CONST_FUN_OBJ_1(orm_getattr_obj, orm_getattr);

static const mp_rom_map_elem_t nodetree_sax_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_sax) },
    { MP_ROM_QSTR(MP_QSTR___getattr__), MP_ROM_PTR(&sax_getattr_obj) },
};
static MP_DEFINE_CONST_DICT(nodetree_sax_globals, nodetree_sax_globals_table);
static const mp_obj_module_t nodetree_sax_module = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&nodetree_sax_globals,
};

static const mp_rom_map_elem_t nodetree_dom_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_dom) },
    { MP_ROM_QSTR(MP_QSTR___getattr__), MP_ROM_PTR(&dom_getattr_obj) },
};
static MP_DEFINE_CONST_DICT(nodetree_dom_globals, nodetree_dom_globals_table);
static const mp_obj_module_t nodetree_dom_module = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&nodetree_dom_globals,
};

static const mp_rom_map_elem_t nodetree_orm_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_orm) },
    { MP_ROM_QSTR(MP_QSTR___getattr__), MP_ROM_PTR(&orm_getattr_obj) },
};
static MP_DEFINE_CONST_DICT(nodetree_orm_globals, nodetree_orm_globals_table);
static const mp_obj_module_t nodetree_orm_module = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&nodetree_orm_globals,
};

static mp_obj_t nodetree_mpy_version(void) {
    const char *ver = nodetree_version();
    return mp_obj_new_str(ver, strlen(ver));
}
static MP_DEFINE_CONST_FUN_OBJ_0(nodetree_mpy_version_obj, nodetree_mpy_version);

static const mp_rom_map_elem_t nodetree_module_globals_table[] = {
    { MP_ROM_QSTR(MP_QSTR___name__), MP_ROM_QSTR(MP_QSTR_nodetree) },
    { MP_ROM_QSTR(MP_QSTR_version), MP_ROM_PTR(&nodetree_mpy_version_obj) },
    { MP_ROM_QSTR(MP_QSTR_sax), MP_ROM_PTR(&nodetree_sax_module) },
    { MP_ROM_QSTR(MP_QSTR_dom), MP_ROM_PTR(&nodetree_dom_module) },
    { MP_ROM_QSTR(MP_QSTR_orm), MP_ROM_PTR(&nodetree_orm_module) },
};
static MP_DEFINE_CONST_DICT(nodetree_module_globals, nodetree_module_globals_table);

const mp_obj_module_t nodetree_user_cmodule = {
    .base = { &mp_type_module },
    .globals = (mp_obj_dict_t *)&nodetree_module_globals,
};

MP_REGISTER_MODULE(MP_QSTR_nodetree, nodetree_user_cmodule);
MP_REGISTER_MODULE_DELEGATION(nodetree_user_cmodule, nodetree_module_attr);
