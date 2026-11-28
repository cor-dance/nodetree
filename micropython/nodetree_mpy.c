#include "py/runtime.h"

#include "nodetree_ffi.h"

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
