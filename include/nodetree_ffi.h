#ifndef NODETREE_FFI_H
#define NODETREE_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    uint8_t *ptr;
    size_t len;
    size_t cap;
} NodetreeStr;

/**
 * Frees a NodetreeStr returned by nodetree FFI functions.
 */
void nodetree_str_free(NodetreeStr s);

/**
 * Returns a null-terminated pointer to the static nodetree version string.
 */
const char *nodetree_version(void);

/**
 * Returns a null-terminated pointer to the static nodetree module docstring.
 */
const char *nodetree_doc(void);

/**
 * Returns a null-terminated pointer to the static nodetree credits string.
 */
const char *nodetree_credits(void);

/**
 * Returns the bytes nodetree holds on the C heap, or 0 in `std` builds.
 * The MicroPython adapter collects garbage when this grows.
 */
size_t nodetree_heap_used(void);

typedef enum {
    NODETREE_OK = 0,
    NODETREE_ERR_TYPE = -1,
    NODETREE_ERR_VALUE = -2,
    NODETREE_ERR_KEY = -3,
    NODETREE_ERR_INDEX = -4,
    NODETREE_ERR_MEMORY = -5,
    NODETREE_ERR_RUNTIME = -6,
    NODETREE_ERR_ATTR = -7,
    NODETREE_ERR_PY = -8
} NodetreeErr;

typedef enum {
    NODETREE_VAL_NONE = 0,
    NODETREE_VAL_BOOL = 1,
    NODETREE_VAL_INT = 2,
    NODETREE_VAL_STR = 3,
    NODETREE_VAL_BYTES = 4,
    NODETREE_VAL_OBJ = 5,
    NODETREE_VAL_STREAM = 6,
    NODETREE_VAL_PYOBJ = 7,
    NODETREE_VAL_UNSET = 8,
    /* `float_val`. */
    NODETREE_VAL_FLOAT = 9,
    /* An int too large for `int_val`, as decimal digits. */
    NODETREE_VAL_BIGINT = 10,
    /* decimal.Decimal, as text. */
    NODETREE_VAL_DECIMAL = 11,
    /* `ptr` holds `len` values. */
    NODETREE_VAL_TUPLE = 12,
    NODETREE_VAL_LIST = 13,
    /* `ptr` holds `len` keys, each followed by its value. */
    NODETREE_VAL_DICT = 14,
    /* `ptr` holds start and stop. */
    NODETREE_VAL_RANGE = 15,
    /* A Python type: `int_val` is a NodetreePyKind. */
    NODETREE_VAL_TYPE = 16
} NodetreeValTag;

typedef enum {
    NODETREE_KIND_STR = 0,
    NODETREE_KIND_INT = 1,
    NODETREE_KIND_FLOAT = 2,
    NODETREE_KIND_BOOL = 3,
    NODETREE_KIND_BYTES = 4,
    NODETREE_KIND_DECIMAL = 5,
    NODETREE_KIND_DATETIME = 6,
    NODETREE_KIND_DATE = 7,
    NODETREE_KIND_TIME = 8
} NodetreePyKind;
#define NODETREE_KIND_COUNT 9

typedef struct NodetreeTypeDef NodetreeTypeDef;
typedef struct NodetreeModuleDef NodetreeModuleDef;

typedef struct {
    NodetreeValTag tag;
    ptrdiff_t int_val;
    void *ptr;
    size_t len;
    size_t cap;
    const NodetreeTypeDef *type_def;
    double float_val;
} NodetreeVal;

/**
 * Frees the array of a returned tuple, list, dict or range, after the values
 * in it were converted.
 */
void nodetree_array_free(NodetreeVal val);

/**
 * An error's message is `msg`, or the owned text in `val` when `msg` is NULL.
 */
typedef struct {
    NodetreeErr err;
    const char *msg;
    NodetreeVal val;
} NodetreeResult;

typedef NodetreeResult (*NodetreeNewFn)(size_t argc, const NodetreeVal *argv);
typedef void (*NodetreeFreeFn)(void *handle);
typedef NodetreeResult (*NodetreeStrFn)(const void *handle);
typedef ptrdiff_t (*NodetreeLenFn)(const void *handle);
typedef NodetreeResult (*NodetreeContainsFn)(const void *handle, const NodetreeVal *key);
typedef NodetreeResult (*NodetreeGetItemFn)(const void *handle, const NodetreeVal *key);
typedef NodetreeResult (*NodetreeSetItemFn)(void *handle, const NodetreeVal *key, const NodetreeVal *val);
typedef NodetreeResult (*NodetreeMethodFn)(void *handle, size_t argc, const NodetreeVal *argv);
typedef bool (*NodetreeEqFn)(const void *a, const void *b);
typedef size_t (*NodetreeHashFn)(const void *handle);
typedef NodetreeResult (*NodetreeGetPropFn)(const void *handle);
typedef NodetreeResult (*NodetreeSetPropFn)(void *handle, const NodetreeVal *val);

typedef struct {
    const char *name;
    const char *doc;
    NodetreeMethodFn func;
    const char *const *kw_names;
} NodetreeMethodDef;

typedef struct {
    const char *name;
    const char *doc;
    NodetreeGetPropFn get;
    NodetreeSetPropFn set;
} NodetreePropDef;

typedef struct {
    const char *name;
    NodetreeVal val;
} NodetreeConstDef;

struct NodetreeTypeDef {
    const char *name;
    const char *full_name;
    const char *doc;
    bool accepts_stream;
    NodetreeNewFn new_fn;
    NodetreeFreeFn free_fn;
    NodetreeStrFn str_fn;
    NodetreeLenFn len_fn;
    NodetreeContainsFn contains_fn;
    NodetreeGetItemFn getitem_fn;
    NodetreeSetItemFn setitem_fn;
    const NodetreeMethodDef *methods;
    const NodetreePropDef *props;
    const NodetreeTypeDef *base_type;
    bool is_exception;
    bool basetype;
    NodetreeMethodFn init_fn;
    const char *const *new_kw_names;
    /* repr(), when it differs from str(). */
    NodetreeStrFn repr_fn;
    /* obj(...) */
    NodetreeMethodFn call_fn;
    /* ==, for two objects of this type, and the hash that goes with it. */
    NodetreeEqFn eq_fn;
    NodetreeHashFn hash_fn;
    /* Calls take any keywords, as does construction without new_kw_names:
     * the last argument is always a dict of them. */
    bool var_kwargs;
};

struct NodetreeModuleDef {
    const char *name;
    const char *full_name;
    const char *doc;
    const NodetreeMethodDef *methods;
    const NodetreeTypeDef *const *types;
    const NodetreeConstDef *constants;
};

/**
 * Returns the `nodetree` module descriptor.
 */
const NodetreeModuleDef *nodetree_root_module(void);

#ifdef __cplusplus
}
#endif

#endif /* NODETREE_FFI_H */
