/**
 * JavaScript Object.* compatibility runtime functions for Elysium.
 * C runtime: stub implementations that print to stderr (use JS runtime for real ops).
 * JS runtime: full implementations in npm-package/runtime/jsobject.js
 *
 * All functions use the __jsobject_* prefix to match the desugar pipeline.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* jsobject.keys(obj) — stub */
char* __jsobject_keys(const char* obj) {
    fprintf(stderr, "[jsobject] keys: use JS runtime\n");
    return strdup("[]");
}

/* jsobject.assign(target, ...sources) — stub */
char* __jsobject_assign(const char* target) {
    fprintf(stderr, "[jsobject] assign: use JS runtime\n");
    return strdup(target);
}

/* jsobject.defineProperty(obj, prop, descriptor) — stub */
char* __jsobject_defineProperty(const char* obj, const char* prop, const char* descriptor) {
    fprintf(stderr, "[jsobject] defineProperty(%s, %s): use JS runtime\n", obj, prop);
    return strdup(obj);
}

/* jsobject.defineProperties(obj, props) — stub */
char* __jsobject_defineProperties(const char* obj, const char* props) {
    fprintf(stderr, "[jsobject] defineProperties: use JS runtime\n");
    return strdup(obj);
}

/* jsobject.getPrototypeOf(obj) — stub */
char* __jsobject_getPrototypeOf(const char* obj) {
    fprintf(stderr, "[jsobject] getPrototypeOf: use JS runtime\n");
    return strdup("nil");
}

/* jsobject.getOwnPropertyDescriptor(obj, prop) — stub */
char* __jsobject_getOwnPropertyDescriptor(const char* obj, const char* prop) {
    fprintf(stderr, "[jsobject] getOwnPropertyDescriptor(%s): use JS runtime\n", prop);
    return strdup("nil");
}

/* jsobject.getOwnPropertyNames(obj) — stub */
char* __jsobject_getOwnPropertyNames(const char* obj) {
    fprintf(stderr, "[jsobject] getOwnPropertyNames: use JS runtime\n");
    return strdup("[]");
}

/* jsobject.freeze(obj) — stub (may be replaced by builtin `seal` keyword) */
char* __jsobject_freeze(const char* obj) {
    return strdup(obj);
}

/* jsobject.is(val1, val2) — stub */
char* __jsobject_is(const char* v1, const char* v2) {
    fprintf(stderr, "[jsobject] is: use JS runtime\n");
    return strdup("false");
}

/* jsobject.values(obj) — stub */
char* __jsobject_values(const char* obj) {
    fprintf(stderr, "[jsobject] values: use JS runtime\n");
    return strdup("[]");
}

/* jsobject.entries(obj) — stub */
char* __jsobject_entries(const char* obj) {
    fprintf(stderr, "[jsobject] entries: use JS runtime\n");
    return strdup("[]");
}

/* jsobject.isExtensible(obj) — stub */
char* __jsobject_isExtensible(const char* obj) {
    fprintf(stderr, "[jsobject] isExtensible: use JS runtime\n");
    return strdup("false");
}

/* jsobject.preventExtensions(obj) — stub */
char* __jsobject_preventExtensions(const char* obj) {
    fprintf(stderr, "[jsobject] preventExtensions: use JS runtime\n");
    return strdup(obj);
}

/* jsobject.hasOwn(obj, prop) — stub */
char* __jsobject_hasOwn(const char* obj, const char* prop) {
    fprintf(stderr, "[jsobject] hasOwn(%s): use JS runtime\n", prop);
    return strdup("false");
}
