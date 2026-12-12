/* The producer that allocates the bytes supplies the matching deallocator. */
#include "thorn.h"
#include <stdlib.h>
#include <string.h>

static void dispose(const char *s) { free((void *)s); }

ThornResult th_user_label(ThornView name) {
    static const char *const err = "car name must be 1 to 200 bytes";
    if (!name.len || name.len > 200)
        return (ThornResult){false, err, strlen(err), NULL};
    char *s = malloc(5 + name.len);
    if (!s) return (ThornResult){false, "allocation failed", 17, NULL};
    memcpy(s, "car: ", 5);
    memcpy(s + 5, name.data, name.len);
    return (ThornResult){true, s, 5 + name.len, dispose};
}
