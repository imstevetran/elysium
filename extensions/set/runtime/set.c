/**
 * Set runtime for Elysium.
 * C runtime: provides a mutable set of strings stored in a hash table.
 * JS runtime: full implementation in npm-package/runtime/set.js
 *
 * Each Set is identified by a string handle ("set_1", "set_2", ...).
 * The C runtime manages sets in memory using open-addressing hash tables.
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Initial capacity and load factor */
#define SET_INITIAL_CAPACITY 16
#define SET_LOAD_FACTOR 0.75

/* A Set node: key string (NULL if empty), tombstone marker */
typedef struct {
    char* key;
    int tombstone; /* 1 = deleted, 0 = active or empty */
    int occupied;  /* 1 = active entry */
} SetEntry;

typedef struct {
    SetEntry* entries;
    int capacity;
    int count;      /* number of active entries */
    int tombstone_count; /* number of tombstones */
} SetTable;

/* Global set storage */
static SetTable** set_stores = NULL;
static int set_capacity = 0;
static int set_count = 0;
static int set_next_id = 1;

/* Forward declarations */
static int set_hash(const char* key, int capacity);
static void set_rehash(SetTable* table, int new_capacity);
static SetTable* set_table_create(void);
static void set_table_free(SetTable* table);

/* ---- Internal hash table operations ---- */

static unsigned long hash_str(const char* str) {
    unsigned long hash = 5381;
    int c;
    while ((c = *str++)) {
        hash = ((hash << 5) + hash) + (unsigned char)c;
    }
    return hash;
}

static int set_hash(const char* key, int capacity) {
    return (int)(hash_str(key) % (unsigned long)capacity);
}

static SetTable* set_table_create(void) {
    SetTable* table = (SetTable*)malloc(sizeof(SetTable));
    if (!table) return NULL;
    table->entries = (SetEntry*)calloc(SET_INITIAL_CAPACITY, sizeof(SetEntry));
    if (!table->entries) {
        free(table);
        return NULL;
    }
    table->capacity = SET_INITIAL_CAPACITY;
    table->count = 0;
    table->tombstone_count = 0;
    return table;
}

static void set_table_free(SetTable* table) {
    if (!table) return;
    for (int i = 0; i < table->capacity; i++) {
        if (table->entries[i].occupied && table->entries[i].key) {
            free(table->entries[i].key);
        }
    }
    free(table->entries);
    free(table);
}

static void set_rehash(SetTable* table, int new_capacity) {
    SetEntry* old_entries = table->entries;
    int old_capacity = table->capacity;

    table->entries = (SetEntry*)calloc(new_capacity, sizeof(SetEntry));
    if (!table->entries) {
        table->entries = old_entries;
        return;
    }
    table->capacity = new_capacity;
    table->count = 0;
    table->tombstone_count = 0;

    for (int i = 0; i < old_capacity; i++) {
        if (old_entries[i].occupied && !old_entries[i].tombstone && old_entries[i].key) {
            /* Insert into new table */
            int idx = set_hash(old_entries[i].key, new_capacity);
            while (table->entries[idx].occupied) {
                idx = (idx + 1) % new_capacity;
            }
            table->entries[idx].key = old_entries[i].key;
            table->entries[idx].occupied = 1;
            table->entries[idx].tombstone = 0;
            table->count++;
            old_entries[i].key = NULL; /* Ownership transferred */
        } else if (old_entries[i].key) {
            free(old_entries[i].key);
        }
    }
    free(old_entries);
}

static int find_or_insert(SetTable* table, const char* key, int* found) {
    int idx = set_hash(key, table->capacity);
    int first_tombstone = -1;

    for (int i = 0; i < table->capacity; i++) {
        int probe = (idx + i) % table->capacity;
        if (!table->entries[probe].occupied) {
            /* Empty slot */
            if (first_tombstone >= 0) {
                probe = first_tombstone;
            }
            *found = 0;
            return probe;
        }
        if (table->entries[probe].tombstone) {
            if (first_tombstone < 0) {
                first_tombstone = probe;
            }
            continue;
        }
        if (strcmp(table->entries[probe].key, key) == 0) {
            *found = 1;
            return probe;
        }
    }

    /* Table full — use first tombstone or give up */
    if (first_tombstone >= 0) {
        *found = 0;
        return first_tombstone;
    }
    *found = 0;
    return -1; /* Will trigger rehash */
}

static void set_table_add(SetTable* table, const char* key) {
    /* Check load factor */
    int effective = table->count + table->tombstone_count;
    if ((double)(effective + 1) / (double)table->capacity > SET_LOAD_FACTOR) {
        set_rehash(table, table->capacity * 2);
    }

    int found = 0;
    int idx = find_or_insert(table, key, &found);
    if (idx < 0) {
        /* Force rehash and retry */
        set_rehash(table, table->capacity * 2);
        idx = find_or_insert(table, key, &found);
        if (idx < 0) return;
    }

    if (!found) {
        if (table->entries[idx].key) free(table->entries[idx].key);
        table->entries[idx].key = strdup(key);
        if (!table->entries[idx].occupied) {
            table->entries[idx].occupied = 1;
            table->count++;
        } else if (table->entries[idx].tombstone) {
            table->entries[idx].tombstone = 0;
            table->tombstone_count--;
            table->count++;
        }
    }
}

static int set_table_has(SetTable* table, const char* key) {
    int idx = set_hash(key, table->capacity);
    for (int i = 0; i < table->capacity; i++) {
        int probe = (idx + i) % table->capacity;
        if (!table->entries[probe].occupied) {
            return 0; /* Not found */
        }
        if (!table->entries[probe].tombstone && table->entries[probe].key
            && strcmp(table->entries[probe].key, key) == 0) {
            return 1; /* Found */
        }
    }
    return 0;
}

static int set_table_delete(SetTable* table, const char* key) {
    int idx = set_hash(key, table->capacity);
    for (int i = 0; i < table->capacity; i++) {
        int probe = (idx + i) % table->capacity;
        if (!table->entries[probe].occupied) {
            return 0; /* Not found */
        }
        if (!table->entries[probe].tombstone && table->entries[probe].key
            && strcmp(table->entries[probe].key, key) == 0) {
            table->entries[probe].tombstone = 1;
            table->entries[probe].occupied = 0;
            table->count--;
            table->tombstone_count++;
            if (table->entries[probe].key) {
                free(table->entries[probe].key);
                table->entries[probe].key = NULL;
            }
            return 1;
        }
    }
    return 0;
}

static void set_table_clear(SetTable* table) {
    for (int i = 0; i < table->capacity; i++) {
        if (table->entries[i].occupied && !table->entries[i].tombstone && table->entries[i].key) {
            free(table->entries[i].key);
        }
        table->entries[i].key = NULL;
        table->entries[i].occupied = 0;
        table->entries[i].tombstone = 0;
    }
    table->count = 0;
    table->tombstone_count = 0;
}

/* Build a JSON array string of all values */
static char* set_table_values_to_json(SetTable* table) {
    /* Estimate size: each value ~32 chars + overhead */
    size_t cap = 256 + (size_t)table->count * 32;
    char* result = (char*)malloc(cap);
    if (!result) return NULL;
    result[0] = '[';
    size_t pos = 1;
    int first = 1;

    for (int i = 0; i < table->capacity; i++) {
        if (table->entries[i].occupied && !table->entries[i].tombstone && table->entries[i].key) {
            size_t needed = pos + strlen(table->entries[i].key) + 4;
            if (needed >= cap) {
                cap = needed + 64;
                char* newres = (char*)realloc(result, cap);
                if (!newres) { free(result); return NULL; }
                result = newres;
            }
            if (!first) result[pos++] = ',';
            first = 0;
            result[pos++] = '"';
            /* Simple escape */
            for (const char* p = table->entries[i].key; *p; p++) {
                if (*p == '"') {
                    if (pos + 2 >= cap) {
                        cap += 64;
                        char* newres = (char*)realloc(result, cap);
                        if (!newres) { free(result); return NULL; }
                        result = newres;
                    }
                    result[pos++] = '\\';
                }
                if (pos + 1 >= cap) {
                    cap += 64;
                    char* newres = (char*)realloc(result, cap);
                    if (!newres) { free(result); return NULL; }
                    result = newres;
                }
                result[pos++] = *p;
            }
            result[pos++] = '"';
        }
    }
    result[pos++] = ']';
    result[pos] = '\0';
    return result;
}

/* ---- Global set storage management ---- */

static int ensure_set_storage(void) {
    if (!set_stores) {
        set_capacity = 8;
        set_stores = (SetTable**)calloc(set_capacity, sizeof(SetTable*));
        if (!set_stores) return -1;
    }
    return 0;
}

static int alloc_set_id(void) {
    if (ensure_set_storage() < 0) return -1;
    if (set_count >= set_capacity) {
        int new_cap = set_capacity * 2;
        SetTable** new_stores = (SetTable**)realloc(set_stores, new_cap * sizeof(SetTable*));
        if (!new_stores) return -1;
        memset(new_stores + set_capacity, 0, (new_cap - set_capacity) * sizeof(SetTable*));
        set_stores = new_stores;
        set_capacity = new_cap;
    }
    int id = set_next_id++;
    set_stores[id] = set_table_create();
    if (!set_stores[id]) return -1;
    set_count++;
    return id;
}

static SetTable* get_set(int id) {
    if (!set_stores || id < 0 || id >= set_capacity) return NULL;
    return set_stores[id];
}

static void free_set(int id) {
    if (!set_stores || id < 0 || id >= set_capacity || !set_stores[id]) return;
    set_table_free(set_stores[id]);
    set_stores[id] = NULL;
    set_count--;
}

/* ---- Exported API ---- */

/**
 * __set_create() — create a new empty Set.
 * Returns a string handle like "set_1".
 */
const char* __set_create(void) {
    int id = alloc_set_id();
    if (id < 0) return "";
    /* Return handle as string */
    char* handle = (char*)malloc(32);
    if (!handle) return "";
    snprintf(handle, 32, "set_%d", id);
    return handle;
}

/**
 * __set_add(handle, value) — add a value to the set.
 * Returns the handle for chaining.
 */
const char* __set_add(const char* handle, const char* value) {
    if (!handle || !value) return handle ? handle : "";
    int id = 0;
    if (sscanf(handle, "set_%d", &id) != 1) return handle;
    SetTable* table = get_set(id);
    if (!table) return handle;
    set_table_add(table, value);
    return handle;
}

/**
 * __set_has(handle, value) — check if value is in the set.
 * Returns "true" or "false".
 */
const char* __set_has(const char* handle, const char* value) {
    if (!handle || !value) return "false";
    int id = 0;
    if (sscanf(handle, "set_%d", &id) != 1) return "false";
    SetTable* table = get_set(id);
    if (!table) return "false";
    return set_table_has(table, value) ? "true" : "false";
}

/**
 * __set_delete(handle, value) — remove a value from the set.
 * Returns the handle for chaining.
 */
const char* __set_delete(const char* handle, const char* value) {
    if (!handle || !value) return handle ? handle : "";
    int id = 0;
    if (sscanf(handle, "set_%d", &id) != 1) return handle;
    SetTable* table = get_set(id);
    if (!table) return handle;
    set_table_delete(table, value);
    return handle;
}

/**
 * __set_values(handle) — get all values as a JSON array string.
 */
const char* __set_values(const char* handle) {
    if (!handle) return "[]";
    int id = 0;
    if (sscanf(handle, "set_%d", &id) != 1) return "[]";
    SetTable* table = get_set(id);
    if (!table) return "[]";
    return set_table_values_to_json(table);
}

/**
 * __set_length(handle) — get the number of elements.
 * Returns count as a string.
 */
const char* __set_length(const char* handle) {
    if (!handle) return "0";
    int id = 0;
    if (sscanf(handle, "set_%d", &id) != 1) return "0";
    SetTable* table = get_set(id);
    if (!table) return "0";
    char* result = (char*)malloc(16);
    if (!result) return "0";
    snprintf(result, 16, "%d", table->count);
    return result;
}

/**
 * __set_clear(handle) — remove all elements.
 * Returns the handle for chaining.
 */
const char* __set_clear(const char* handle) {
    if (!handle) return "";
    int id = 0;
    if (sscanf(handle, "set_%d", &id) != 1) return handle;
    SetTable* table = get_set(id);
    if (!table) return handle;
    set_table_clear(table);
    return handle;
}

/**
 * __set_free(handle) — free the set's memory.
 */
void __set_free(const char* handle) {
    if (!handle) return;
    int id = 0;
    if (sscanf(handle, "set_%d", &id) != 1) return;
    free_set(id);
}

/**
 * __set_union(handle1, handle2) — return a new set containing all elements
 * from both sets.
 */
const char* __set_union(const char* handle1, const char* handle2) {
    if (!handle1 || !handle2) return "";
    int id1 = 0, id2 = 0;
    if (sscanf(handle1, "set_%d", &id1) != 1) return "";
    if (sscanf(handle2, "set_%d", &id2) != 1) return "";
    SetTable* t1 = get_set(id1);
    SetTable* t2 = get_set(id2);
    if (!t1 || !t2) return "";

    int new_id = alloc_set_id();
    if (new_id < 0) return "";
    SetTable* result = get_set(new_id);
    if (!result) return "";

    /* Add all from t1 */
    for (int i = 0; i < t1->capacity; i++) {
        if (t1->entries[i].occupied && !t1->entries[i].tombstone && t1->entries[i].key) {
            set_table_add(result, t1->entries[i].key);
        }
    }
    /* Add all from t2 */
    for (int i = 0; i < t2->capacity; i++) {
        if (t2->entries[i].occupied && !t2->entries[i].tombstone && t2->entries[i].key) {
            set_table_add(result, t2->entries[i].key);
        }
    }

    char* handle = (char*)malloc(32);
    if (!handle) return "";
    snprintf(handle, 32, "set_%d", new_id);
    return handle;
}

/**
 * __set_intersection(handle1, handle2) — return a new set containing only
 * elements present in both sets.
 */
const char* __set_intersection(const char* handle1, const char* handle2) {
    if (!handle1 || !handle2) return "";
    int id1 = 0, id2 = 0;
    if (sscanf(handle1, "set_%d", &id1) != 1) return "";
    if (sscanf(handle2, "set_%d", &id2) != 1) return "";
    SetTable* t1 = get_set(id1);
    SetTable* t2 = get_set(id2);
    if (!t1 || !t2) return "";

    int new_id = alloc_set_id();
    if (new_id < 0) return "";
    SetTable* result = get_set(new_id);
    if (!result) return "";

    /* Iterate over smaller set for efficiency */
    SetTable* smaller = t1->count <= t2->count ? t1 : t2;
    SetTable* larger = t1->count <= t2->count ? t2 : t1;

    for (int i = 0; i < smaller->capacity; i++) {
        if (smaller->entries[i].occupied && !smaller->entries[i].tombstone && smaller->entries[i].key) {
            if (set_table_has(larger, smaller->entries[i].key)) {
                set_table_add(result, smaller->entries[i].key);
            }
        }
    }

    char* handle = (char*)malloc(32);
    if (!handle) return "";
    snprintf(handle, 32, "set_%d", new_id);
    return handle;
}

/**
 * __set_difference(handle1, handle2) — return a new set with elements
 * in handle1 but not in handle2.
 */
const char* __set_difference(const char* handle1, const char* handle2) {
    if (!handle1 || !handle2) return "";
    int id1 = 0, id2 = 0;
    if (sscanf(handle1, "set_%d", &id1) != 1) return "";
    if (sscanf(handle2, "set_%d", &id2) != 1) return "";
    SetTable* t1 = get_set(id1);
    SetTable* t2 = get_set(id2);
    if (!t1 || !t2) return "";

    int new_id = alloc_set_id();
    if (new_id < 0) return "";
    SetTable* result = get_set(new_id);
    if (!result) return "";

    for (int i = 0; i < t1->capacity; i++) {
        if (t1->entries[i].occupied && !t1->entries[i].tombstone && t1->entries[i].key) {
            if (!set_table_has(t2, t1->entries[i].key)) {
                set_table_add(result, t1->entries[i].key);
            }
        }
    }

    char* handle = (char*)malloc(32);
    if (!handle) return "";
    snprintf(handle, 32, "set_%d", new_id);
    return handle;
}

/**
 * __set_subset(handle1, handle2) — check if handle1 is a subset of handle2.
 * Returns "true" or "false".
 */
const char* __set_subset(const char* handle1, const char* handle2) {
    if (!handle1 || !handle2) return "false";
    int id1 = 0, id2 = 0;
    if (sscanf(handle1, "set_%d", &id1) != 1) return "false";
    if (sscanf(handle2, "set_%d", &id2) != 1) return "false";
    SetTable* t1 = get_set(id1);
    SetTable* t2 = get_set(id2);
    if (!t1 || !t2) return "false";

    for (int i = 0; i < t1->capacity; i++) {
        if (t1->entries[i].occupied && !t1->entries[i].tombstone && t1->entries[i].key) {
            if (!set_table_has(t2, t1->entries[i].key)) {
                return "false";
            }
        }
    }
    return "true";
}
