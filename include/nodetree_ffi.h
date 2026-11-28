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

#ifdef __cplusplus
}
#endif

#endif /* NODETREE_FFI_H */
