/**
 * Elysium Set — runtime mutable set of strings backed by a hash table.
 *
 * Backend (compiled binary): uses C hash table from extensions/set/runtime/set.c
 * Client-side / Node: manages sets in memory using JavaScript objects.
 *
 * Usage:
 *   const set = require('elysium-lang/runtime/set');
 *   let s = set.create();              // "set_1"
 *   set.add(s, "apple");
 *   set.has(s, "apple");               // "true"
 *   set.has(s, "banana");              // "false"
 *   set.values(s);                     // '["apple"]'
 *   set.length(s);                     // "1"
 *   set.delete(s, "apple");
 *   set.clear(s);
 *
 * Set operations:
 *   let s1 = set.create();
 *   set.add(s1, "a"); set.add(s1, "b");
 *   let s2 = set.create();
 *   set.add(s2, "b"); set.add(s2, "c");
 *   let u = set.union(s1, s2);         // {"a", "b", "c"}
 *   let i = set.intersection(s1, s2);  // {"b"}
 *   let d = set.difference(s1, s2);    // {"a"}
 *   let sub = set.subset(s1, s2);      // "false" (s1 is not subset of s2)
 */

let counter = 0;
const stores = {};

function nextId() {
  counter++;
  return `set_${counter}`;
}

/**
 * Create a new empty Set. Returns a string handle.
 * set.create() → String
 */
function create() {
  const id = nextId();
  stores[id] = new Set();
  return id;
}

/**
 * Add a value to the set. Returns the handle for chaining.
 * set.add(handle, value) → handle
 */
function add(handle, value) {
  const store = stores[handle];
  if (!store) return handle;
  store.add(String(value));
  return handle;
}

/**
 * Check if a value is in the set.
 * set.has(handle, value) → String ("true" or "false")
 */
function has(handle, value) {
  const store = stores[handle];
  if (!store) return 'false';
  return store.has(String(value)) ? 'true' : 'false';
}

/**
 * Delete a value from the set. Returns the handle for chaining.
 * set.delete(handle, value) → handle
 */
function deleteValue(handle, value) {
  const store = stores[handle];
  if (!store) return handle;
  store.delete(String(value));
  return handle;
}

/**
 * Get all values as a JSON array string.
 * set.values(handle) → String (JSON array)
 */
function values(handle) {
  const store = stores[handle];
  if (!store) return '[]';
  return JSON.stringify([...store]);
}

/**
 * Get the number of elements in the set.
 * set.length(handle) → String (number as string for Elysium)
 */
function length(handle) {
  const store = stores[handle];
  if (!store) return '0';
  return String(store.size);
}

/**
 * Remove all elements from the set.
 * set.clear(handle) → handle
 */
function clear(handle) {
  const store = stores[handle];
  if (!store) return handle;
  store.clear();
  return handle;
}

/**
 * Free a set (JS runtime: just deletes the reference).
 * set.free(handle) → void
 */
function free(handle) {
  delete stores[handle];
}

/**
 * Return a new Set containing all elements from both sets.
 * set.union(handle1, handle2) → String (new handle)
 */
function union(handle1, handle2) {
  const s1 = stores[handle1];
  const s2 = stores[handle2];
  if (!s1 && !s2) return create();
  const result = new Set();
  if (s1) for (const v of s1) result.add(v);
  if (s2) for (const v of s2) result.add(v);
  const id = nextId();
  stores[id] = result;
  return id;
}

/**
 * Return a new Set with elements present in both sets.
 * set.intersection(handle1, handle2) → String (new handle)
 */
function intersection(handle1, handle2) {
  const s1 = stores[handle1];
  const s2 = stores[handle2];
  if (!s1 || !s2) return create();
  const result = new Set();
  // Iterate over the smaller set
  const [smaller, larger] = s1.size <= s2.size ? [s1, s2] : [s2, s1];
  for (const v of smaller) {
    if (larger.has(v)) result.add(v);
  }
  const id = nextId();
  stores[id] = result;
  return id;
}

/**
 * Return a new Set with elements in handle1 but not in handle2.
 * set.difference(handle1, handle2) → String (new handle)
 */
function difference(handle1, handle2) {
  const s1 = stores[handle1];
  const s2 = stores[handle2];
  if (!s1) return create();
  const result = new Set();
  for (const v of s1) {
    if (!s2 || !s2.has(v)) result.add(v);
  }
  const id = nextId();
  stores[id] = result;
  return id;
}

/**
 * Check if handle1 is a subset of handle2.
 * set.subset(handle1, handle2) → String ("true" or "false")
 */
function subset(handle1, handle2) {
  const s1 = stores[handle1];
  const s2 = stores[handle2];
  if (!s1) return 'true';  // empty set is subset of anything
  if (!s2) return 'false';
  for (const v of s1) {
    if (!s2.has(v)) return 'false';
  }
  return 'true';
}

module.exports = {
  create,
  add,
  has,
  delete: deleteValue,
  values,
  length,
  clear,
  free,
  union,
  intersection,
  difference,
  subset,
};
