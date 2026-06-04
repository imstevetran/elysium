/**
 * Exception runtime for Elysium.
 * C runtime: provides Exception type with message and stackTrace.
 * JS runtime: full implementations in npm-package/runtime/exception.js
 *
 * The Exception type carries a message and an optional stackTrace string.
 * Used by try/catch blocks and promise rejections.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <execinfo.h>

/* MAX_STACK_DEPTH: maximum number of stack frames to capture */
#define MAX_STACK_DEPTH 64

/**
 * Exception struct with message and stackTrace.
 * Both fields are heap-allocated strings (NULL if not set).
 */
typedef struct {
    char* message;
    char* stackTrace;
} Exception;

/**
 * __exception_create(msg) — create a new Exception with the given message.
 * Captures a stack trace automatically.
 * Returns a heap-allocated Exception pointer (caller must free with __exception_free).
 */
Exception* __exception_create(const char* msg) {
    Exception* ex = (Exception*)malloc(sizeof(Exception));
    if (!ex) return NULL;
    ex->message = msg ? strdup(msg) : strdup("");
    ex->stackTrace = NULL;

    /* Capture stack trace */
    void* buffer[MAX_STACK_DEPTH];
    int frames = backtrace(buffer, MAX_STACK_DEPTH);
    if (frames > 0) {
        char** symbols = backtrace_symbols(buffer, frames);
        if (symbols) {
            /* Estimate total size: each frame ~128 chars */
            size_t total = 0;
            for (int i = 0; i < frames; i++) {
                total += strlen(symbols[i]) + 2; /* +2 for \n */
            }
            ex->stackTrace = (char*)malloc(total + 1);
            if (ex->stackTrace) {
                ex->stackTrace[0] = '\0';
                size_t pos = 0;
                for (int i = 0; i < frames; i++) {
                    size_t len = strlen(symbols[i]);
                    if (pos + len + 2 <= total) {
                        memcpy(ex->stackTrace + pos, symbols[i], len);
                        pos += len;
                        ex->stackTrace[pos++] = '\n';
                    }
                }
                ex->stackTrace[pos] = '\0';
            }
            free(symbols);
        }
    }

    return ex;
}

/**
 * __exception_message(ex) — get the message of an Exception.
 * Returns a const char* (string is owned by the Exception, do not free).
 */
const char* __exception_message(const Exception* ex) {
    if (!ex) return "";
    return ex->message ? ex->message : "";
}

/**
 * __exception_stackTrace(ex) — get the stack trace of an Exception.
 * Returns a const char* (string is owned by the Exception, do not free).
 */
const char* __exception_stackTrace(const Exception* ex) {
    if (!ex) return "";
    return ex->stackTrace ? ex->stackTrace : "";
}

/**
 * __exception_free(ex) — free an Exception and its strings.
 */
void __exception_free(Exception* ex) {
    if (!ex) return;
    if (ex->message) free(ex->message);
    if (ex->stackTrace) free(ex->stackTrace);
    free(ex);
}

/**
 * __exception_print(ex) — print Exception details to stderr.
 */
void __exception_print(const Exception* ex) {
    if (!ex) {
        fprintf(stderr, "Exception: nil\n");
        return;
    }
    fprintf(stderr, "Exception: %s\n", ex->message ? ex->message : "");
    if (ex->stackTrace) {
        fprintf(stderr, "Stack trace:\n%s", ex->stackTrace);
    }
}
