#ifndef THORN_BRIDGE_V1
#define THORN_BRIDGE_V1
#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
/* UTF-8. Read exactly len bytes, not strlen. Views are borrowed for the call.
   A returned buffer remains valid until release(data) after copying, or must
   have static/caller lifetime if release is NULL. This applies to errors too. */
typedef struct { const char *data; size_t len; } ThornView;
typedef struct {
    bool ok;
    const char *data;
    size_t len;
    void (*release)(const char *data);
} ThornResult;
#endif
