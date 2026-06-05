/**
 * JavaScript Reflect API compatibility runtime functions for Elysium.
 * C runtime: stub implementations that print to stderr (use JS runtime for real ops).
 * JS runtime: full implementations in npm-package/runtime/jsreflect.js
 *
 * All functions use the __jsreflect_* prefix to match the desugar pipeline.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* jsreflect.typeOf(value) — stub */
char* __jsreflect_typeOf(const char* value) {
    fprintf(stderr, "[jsreflect] typeOf: use JS runtime\n");
    return strdup("string");
}

/* jsreflect.properties(Type) — stub */
char* __jsreflect_properties(const char* typeOrObj) {
    fprintf(stderr, "[jsreflect] properties: use JS runtime\n");
    return strdup("[]");
}

/* jsreflect.methods(Type) — stub */
char* __jsreflect_methods(const char* typeOrObj) {
    fprintf(stderr, "[jsreflect] methods: use JS runtime\n");
    return strdup("[]");
}

/* jsreflect.annotations(Type) — stub */
char* __jsreflect_annotations(const char* typeOrObj) {
    fprintf(stderr, "[jsreflect] annotations: use JS runtime\n");
    return strdup("{}");
}

/* jsreflect.docs(Type) — stub */
char* __jsreflect_docs(const char* typeOrObj) {
    fprintf(stderr, "[jsreflect] docs: use JS runtime\n");
    return strdup("");
}

/* jsreflect.call(obj, method, args) — stub */
char* __jsreflect_call(const char* obj, const char* method, const char* args) {
    fprintf(stderr, "[jsreflect] call(%s): use JS runtime\n", method);
    return strdup("nil");
}

/* jsreflect.create(Type, args) — stub */
char* __jsreflect_create(const char* typeOrName, const char* args) {
    fprintf(stderr, "[jsreflect] create: use JS runtime\n");
    return strdup("nil");
}

/* jsreflect.construct(fn, args, newTarget) — stub */
char* __jsreflect_construct(const char* fn, const char* args, const char* newTarget) {
    fprintf(stderr, "[jsreflect] construct: use JS runtime\n");
    return strdup("nil");
}
