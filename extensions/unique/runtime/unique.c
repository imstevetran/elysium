/**
 * Unique runtime for Elysium.
 * C runtime: provides unique identifier generation (like JS Symbol).
 * JS runtime: full implementation in npm-package/runtime/unique.js
 *
 * Each Unique is identified by a string handle ("unique_1", "unique_2", ...).
 * The C runtime uses a simple incrementing counter to guarantee uniqueness.
 * Descriptions are preserved when provided.
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ---- Exported API ---- */

static int unique_next_id = 1;

/**
 * __unique_create_nil() — create an anonymous Unique (no description).
 * Returns a string handle like "unique_1".
 */
const char* __unique_create_nil(void) {
    int id = unique_next_id++;
    char* handle = (char*)malloc(32);
    if (!handle) return "";
    snprintf(handle, 32, "unique_%d", id);
    return handle;
}

/**
 * __unique_create(description) — create a Unique with a description.
 * Returns a string handle like "unique_1:desc".
 */
const char* __unique_create(const char* description) {
    int id = unique_next_id++;
    const char* desc = description ? description : "";
    size_t len = 32 + strlen(desc);
    char* handle = (char*)malloc(len);
    if (!handle) return "";
    snprintf(handle, len, "unique_%d:%s", id, desc);
    return handle;
}
