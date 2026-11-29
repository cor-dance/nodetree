#ifndef NODETREE_FFI_H
#define NODETREE_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct NodetreeDoc NodetreeDoc;
typedef struct NodetreeElement NodetreeElement;
typedef struct NodetreeComment NodetreeComment;
typedef struct NodetreePI NodetreePI;

typedef struct {
    uint8_t *ptr;
    size_t len;
    size_t cap;
} NodetreeStr;

typedef enum {
    NODETREE_NODE_MISSING = 0,
    NODETREE_NODE_ELEMENT = 1,
    NODETREE_NODE_COMMENT = 2,
    NODETREE_NODE_PI = 3,
    NODETREE_NODE_TEXT = 4
} NodetreeNodeKind;

typedef struct {
    NodetreeNodeKind kind;
    void *ptr;
    NodetreeStr text;
} NodetreeChild;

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
 * Returns null-terminated pointers to the submodule docstrings.
 */
const char *nodetree_sax_doc(void);
const char *nodetree_dom_doc(void);
const char *nodetree_orm_doc(void);

/**
 * Document FFI
 */
const char *nodetree_doc_doc(void);
const char *nodetree_doc_append_doc(void);
const char *nodetree_doc_feed_doc(void);
const char *nodetree_doc_pop_doc(void);
const char *nodetree_doc_root_doc(void);
NodetreeDoc *nodetree_doc_new(void);
NodetreeDoc *nodetree_doc_new_stream(void);
int32_t nodetree_doc_feed(NodetreeDoc *doc, const uint8_t *ptr, size_t len);
int32_t nodetree_doc_end_input(NodetreeDoc *doc);
bool nodetree_doc_is_streaming(const NodetreeDoc *doc);
NodetreeDoc *nodetree_doc_parse_xml(const uint8_t *ptr, size_t len);
void nodetree_doc_free(NodetreeDoc *doc);
NodetreeStr nodetree_doc_to_xml(const NodetreeDoc *doc);
size_t nodetree_doc_len(const NodetreeDoc *doc);
bool nodetree_doc_has_root(const NodetreeDoc *doc);
NodetreeStr nodetree_doc_attr_get(const NodetreeDoc *doc, const uint8_t *key_ptr, size_t key_len);
bool nodetree_doc_attr_set(NodetreeDoc *doc, const uint8_t *key_ptr, size_t key_len,
                           const uint8_t *val_ptr, size_t val_len);
bool nodetree_doc_attr_del(NodetreeDoc *doc, const uint8_t *key_ptr, size_t key_len);
bool nodetree_doc_attr_has(const NodetreeDoc *doc, const uint8_t *key_ptr, size_t key_len);
NodetreeChild nodetree_doc_child_get(const NodetreeDoc *doc, ptrdiff_t index);
bool nodetree_doc_child_del(NodetreeDoc *doc, ptrdiff_t index);
int32_t nodetree_doc_child_set_elem(NodetreeDoc *doc, ptrdiff_t index, const NodetreeElement *child);
bool nodetree_doc_child_set_comment(NodetreeDoc *doc, ptrdiff_t index, const NodetreeComment *child);
bool nodetree_doc_child_set_pi(NodetreeDoc *doc, ptrdiff_t index, const NodetreePI *child);
NodetreeElement *nodetree_doc_root_get(const NodetreeDoc *doc);
bool nodetree_doc_root_set(NodetreeDoc *doc, const NodetreeElement *elem);
int32_t nodetree_doc_append_elem(NodetreeDoc *doc, const NodetreeElement *child);
bool nodetree_doc_append_comment(NodetreeDoc *doc, const NodetreeComment *child);
bool nodetree_doc_append_pi(NodetreeDoc *doc, const NodetreePI *child);
NodetreeChild nodetree_doc_pop(NodetreeDoc *doc, ptrdiff_t index);
bool nodetree_doc_has_elem(const NodetreeDoc *doc, const NodetreeElement *elem);

/**
 * Element FFI
 */
const char *nodetree_elem_doc(void);
const char *nodetree_elem_name_doc(void);
const char *nodetree_elem_append_doc(void);
const char *nodetree_elem_pop_doc(void);
NodetreeElement *nodetree_elem_new(const uint8_t *ptr, size_t len);
void nodetree_elem_free(NodetreeElement *elem);
NodetreeStr nodetree_elem_to_xml(const NodetreeElement *elem);
size_t nodetree_elem_len(const NodetreeElement *elem);
NodetreeStr nodetree_elem_name_get(const NodetreeElement *elem);
bool nodetree_elem_name_set(NodetreeElement *elem, const uint8_t *ptr, size_t len);
bool nodetree_elem_append_text(NodetreeElement *elem, const uint8_t *ptr, size_t len);
bool nodetree_elem_append_elem(NodetreeElement *elem, NodetreeElement *child);
NodetreeStr nodetree_elem_attr_get(const NodetreeElement *elem, const uint8_t *key_ptr, size_t key_len);
bool nodetree_elem_attr_set(NodetreeElement *elem, const uint8_t *key_ptr, size_t key_len,
                            const uint8_t *val_ptr, size_t val_len);
bool nodetree_elem_attr_del(NodetreeElement *elem, const uint8_t *key_ptr, size_t key_len);
bool nodetree_elem_attr_has(const NodetreeElement *elem, const uint8_t *key_ptr, size_t key_len);
NodetreeChild nodetree_elem_child_get(const NodetreeElement *elem, ptrdiff_t index);
bool nodetree_elem_child_del(NodetreeElement *elem, ptrdiff_t index);
bool nodetree_elem_child_set_text(NodetreeElement *elem, ptrdiff_t index,
                                  const uint8_t *ptr, size_t len);
bool nodetree_elem_child_set_elem(NodetreeElement *elem, ptrdiff_t index, const NodetreeElement *child);
bool nodetree_elem_child_set_comment(NodetreeElement *elem, ptrdiff_t index, const NodetreeComment *child);
bool nodetree_elem_child_set_pi(NodetreeElement *elem, ptrdiff_t index, const NodetreePI *child);
bool nodetree_elem_append_comment(NodetreeElement *elem, const NodetreeComment *child);
bool nodetree_elem_append_pi(NodetreeElement *elem, const NodetreePI *child);
NodetreeChild nodetree_elem_pop(NodetreeElement *elem, ptrdiff_t index);

/**
 * Comment FFI
 */
const char *nodetree_comment_doc(void);
NodetreeComment *nodetree_comment_new(const uint8_t *ptr, size_t len);
void nodetree_comment_free(NodetreeComment *comment);
NodetreeStr nodetree_comment_to_xml(const NodetreeComment *comment);

/**
 * ProcessingInstruction FFI
 */
const char *nodetree_pi_doc(void);
const char *nodetree_pi_name_doc(void);
const char *nodetree_pi_content_doc(void);
NodetreePI *nodetree_pi_new(const uint8_t *name_ptr, size_t name_len,
                            const uint8_t *content_ptr, size_t content_len);
void nodetree_pi_free(NodetreePI *pi);
NodetreeStr nodetree_pi_to_xml(const NodetreePI *pi);
NodetreeStr nodetree_pi_name_get(const NodetreePI *pi);
bool nodetree_pi_name_set(NodetreePI *pi, const uint8_t *ptr, size_t len);
NodetreeStr nodetree_pi_content_get(const NodetreePI *pi);
bool nodetree_pi_content_set(NodetreePI *pi, const uint8_t *ptr, size_t len);

/**
 * Table-driven descriptor ABI
 */
typedef enum {
    NODETREE_OK = 0,
    NODETREE_ERR_TYPE = -1,
    NODETREE_ERR_VALUE = -2,
    NODETREE_ERR_KEY = -3,
    NODETREE_ERR_INDEX = -4,
    NODETREE_ERR_MEMORY = -5,
    NODETREE_ERR_RUNTIME = -6,
    NODETREE_ERR_ATTR = -7,
    NODETREE_ERR_PY = -8,
    NODETREE_ERR_SAX = -9,
    NODETREE_ERR_SAX_NOT_RECOGNIZED = -10,
    NODETREE_ERR_SAX_NOT_SUPPORTED = -11,
    NODETREE_ERR_SAX_READER_NOT_AVAILABLE = -12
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
    NODETREE_VAL_UNSET = 8
} NodetreeValTag;

typedef struct NodetreeTypeDef NodetreeTypeDef;
typedef struct NodetreeModuleDef NodetreeModuleDef;

typedef struct {
    NodetreeValTag tag;
    ptrdiff_t int_val;
    void *ptr;
    size_t len;
    size_t cap;
    const NodetreeTypeDef *type_def;
} NodetreeVal;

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
};

struct NodetreeModuleDef {
    const char *name;
    const char *full_name;
    const char *doc;
    const NodetreeMethodDef *methods;
    const NodetreeTypeDef *const *types;
    const NodetreeModuleDef *const *submodules;
    const NodetreeConstDef *constants;
};

typedef bool (*NodetreeDictIterFn)(void *ctx, const NodetreeVal *key, const NodetreeVal *val);

typedef struct {
    void *(*incref)(void *obj);
    void (*decref)(void *obj);
    NodetreeResult (*call_method)(void *obj, const char *name, size_t argc, const NodetreeVal *argv);
    NodetreeResult (*call_obj)(void *obj, size_t argc, const NodetreeVal *argv);
    bool (*has_attr)(void *obj, const char *name);
    NodetreeResult (*get_attr)(void *obj, const char *name);
    NodetreeResult (*set_attr)(void *obj, const char *name, const NodetreeVal *val);
    NodetreeResult (*new_dict)(void);
    NodetreeResult (*dict_set)(void *dict, const NodetreeVal *key, const NodetreeVal *val);
    NodetreeResult (*dict_foreach)(void *dict, NodetreeDictIterFn cb, void *ctx);
    NodetreeResult (*new_tuple2)(const NodetreeVal *a, const NodetreeVal *b);
    bool (*tuple2_parts)(void *obj, NodetreeVal *a, NodetreeVal *b);
    bool (*is_instance)(void *obj, const NodetreeTypeDef *type_def);
    NodetreeResult (*get_stdout)(void);
    NodetreeResult (*raise_obj)(void *obj);
    NodetreeResult (*new_exception)(const NodetreeTypeDef *type_def, size_t argc, const NodetreeVal *argv);
    bool (*as_bytes)(void *obj, NodetreeVal *out);
} NodetreeHostOps;

void nodetree_register_host_ops(const NodetreeHostOps *ops);

/**
 * Returns the root `nodetree` module descriptor.
 */
const NodetreeModuleDef *nodetree_root_module(void);

#ifdef __cplusplus
}
#endif

#endif /* NODETREE_FFI_H */
