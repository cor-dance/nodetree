#define PY_SSIZE_T_CLEAN
#include <Python.h>

#include "nodetree_ffi.h"

static PyModuleDef nodetree_module = {
    PyModuleDef_HEAD_INIT,
    .m_name = "nodetree",
    .m_doc = "Pythonic XML and EXI data binding package.",
    .m_size = -1,
};

PyMODINIT_FUNC PyInit_nodetree(void) {
    PyObject *module = PyModule_Create(&nodetree_module);
    if (module == NULL) {
        return NULL;
    }

    if (PyModule_AddStringConstant(module, "__version__", nodetree_version()) < 0) {
        Py_DECREF(module);
        return NULL;
    }

    return module;
}
