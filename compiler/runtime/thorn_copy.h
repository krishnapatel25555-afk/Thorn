/* Validate bytes before creating a Thorn string. Also used by OS primitives. */
static bool th_valid_utf8(const unsigned char *s, size_t len) {
    for (size_t i = 0; i < len;) {
        unsigned n = s[i++];
        if (n < 128) continue;
        if (n < 194 || n > 244) return false;
        unsigned more = n < 224 ? 1 : n < 240 ? 2 : 3;
        n &= (1u << (6 - more)) - 1;
        if (more > len - i) return false;
        for (unsigned j = 0; j < more; ++j) {
            unsigned next = s[i++];
            if ((next & 192) != 128) return false;
            n = (n << 6) | (next & 63);
        }
        if (n > 0x10ffff || (n >= 0xd800 && n <= 0xdfff) ||
            (more == 2 && n < 2048) || (more == 3 && n < 65536)) return false;
    }
    return true;
}
static Str th_copy_result(ThornResult *r) {
    const char *bad = "invalid text returned by native function";
    bool valid = r->len <= INT64_MAX && (!r->len || r->data) &&
                 th_valid_utf8((const unsigned char *)r->data, r->len);
    if (!valid) r->ok = false;
    Str s = valid ? str_new(r->data, (int64_t)r->len) : str_new(bad, (int64_t)strlen(bad));
    if (r->release) r->release(r->data);
    return s;
}
