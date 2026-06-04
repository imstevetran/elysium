/**
 * JavaScript Object.* runtime functions for Elysium.
 * C runtime: stub implementations that print to stderr (use JS runtime for real ops).
 * JS runtime: full implementations in npm-package/runtime/object.js
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Object.keys(obj) — stub */
char* __object_keys(const char* obj) {
    fprintf(stderr, "[jsobject] Object.keys: use JS runtime\n");
    return strdup("[]");
}

/* Object.assign(target, ...sources) — stub */
char* __object_assign(const char* target) {
    fprintf(stderr, "[jsobject] Object.assign: use JS runtime\n");
    return strdup(target);
}

/* Object.defineProperty(obj, prop, descriptor) — stub */
char* __object_defineProperty(const char* obj, const char* prop, const char* descriptor) {
    fprintf(stderr, "[jsobject] Object.defineProperty(%s, %s): use JS runtime\n", obj, prop);
    return strdup(obj);
}

/* Object.defineProperties(obj, props) — stub */
char* __object_defineProperties(const char* obj, const char* props) {
    fprintf(stderr, "[jsobject] Object.defineProperties: use JS runtime\n");
    return strdup(obj);
}

/* Object.getPrototypeOf(obj) — stub */
char* __object_getPrototypeOf(const char* obj) {
    fprintf(stderr, "[jsobject] Object.getPrototypeOf: use JS runtime\n");
    return strdup("nil");
}

/* Object.getOwnPropertyDescriptor(obj, prop) — stub */
char* __object_getOwnPropertyDescriptor(const char* obj, const char* prop) {
    fprintf(stderr, "[jsobject] Object.getOwnPropertyDescriptor(%s): use JS runtime\n", prop);
    return strdup("nil");
}

/* Object.getOwnPropertyNames(obj) — stub */
char* __object_getOwnPropertyNames(const char* obj) {
    fprintf(stderr, "[jsobject] Object.getOwnPropertyNames: use JS runtime\n");
    return strdup("[]");
}

/* Object.freeze(obj) — stub */
char* __object_freeze(const char* obj) {
    return strdup(obj);
}

/* Object.freeze(obj) — stub (ported to built-in keyword `seal`) */
char* __object_seal(const char* obj) {
    return strdup(obj);
}

/* Object.is(val1, val2) — stub */
char* __object_is(const char* v1, const char* v2) {
    fprintf(stderr, "[jsobject] Object.is: use JS runtime\n");
    return strdup("false");
}

/* Object.values(obj) — stub */
char* __object_values(const char* obj) {
    fprintf(stderr, "[jsobject] Object.values: use JS runtime\n");
    return strdup("[]");
}

/* Object.entries(obj) — stub */
char* __object_entries(const char* obj) {
    fprintf(stderr, "[jsobject] Object.entries: use JS runtime\n");
    return strdup("[]");
}

/* Object.isExtensible(obj) — stub */
char* __object_isExtensible(const char* obj) {
    fprintf(stderr, "[jsobject] Object.isExtensible: use JS runtime\n");
    return strdup("false");
}

/* Object.preventExtensions(obj) — stub */
char* __object_preventExtensions(const char* obj) {
    fprintf(stderr, "[jsobject] Object.preventExtensions: use JS runtime\n");
    return strdup(obj);
}

/* Object.hasOwn(obj, prop) — stub */
char* __object_hasOwn(const char* obj, const char* prop) {
    fprintf(stderr, "[jsobject] Object.hasOwn: use JS runtime\n");
    return strdup("false");
}
