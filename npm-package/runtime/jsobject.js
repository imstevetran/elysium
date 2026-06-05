/**
 * jsobject.js — JavaScript Object.* compatibility runtime for Elysium.
 *
 * This module implements the JS Object.* API methods as portable
 * Elysium runtime functions. Each function is called via the
 * desugar pipeline: jsobject.method(...) → __jsobject_method(...)
 *
 * The jsobject namespace explicitly marks this as a JS compatibility
 * bridge, not Elysium-native API.
 *
 * Methods that have native Elysium equivalents are thin wrappers;
 * methods unique to JS metaprogramming scenarios go through here.
 */

/**
 * Object.keys(obj) — returns array of property names as string.
 */
function jsobject_keys(obj) {
  if (typeof obj !== 'object' || obj === null) return '[]';
  const keys = Object.keys(obj);
  // Return as serialized array string recognized by Elysium
  return JSON.stringify(keys);
}

/**
 * Object.assign(target, ...sources) — copies properties.
 * Elysium users should prefer native spread {...a, ...b} syntax.
 */
function jsobject_assign(target) {
  if (typeof target !== 'object' || target === null) return '{}';
  const sources = Array.prototype.slice.call(arguments, 1);
  const result = Object.assign(target, ...sources);
  // For Elysium interop, return the target reference as string
  return String(result);
}

/**
 * Object.defineProperty(obj, prop, descriptor) — defines a property.
 * Portal for JS-specific metaprogramming (getters/setters/configurability).
 */
function jsobject_defineProperty(obj, prop, descriptor) {
  if (typeof obj !== 'object' || obj === null) return 'nil';
  try {
    const desc = descriptor ? JSON.parse(descriptor) : {};
    Object.defineProperty(obj, prop, desc);
    return String(obj);
  } catch (e) {
    // Descriptor parsing or application failed — stub behavior
    return String(obj);
  }
}

/**
 * Object.defineProperties(obj, props) — defines multiple properties.
 * Portal for JS-specific property descriptor metaprogramming.
 */
function jsobject_defineProperties(obj, props) {
  if (typeof obj !== 'object' || obj === null) return 'nil';
  try {
    const descriptors = props ? JSON.parse(props) : {};
    Object.defineProperties(obj, descriptors);
    return String(obj);
  } catch (e) {
    return String(obj);
  }
}

/**
 * Object.getPrototypeOf(obj) — returns prototype object reference.
 */
function jsobject_getPrototypeOf(obj) {
  if (typeof obj !== 'object' || obj === null) return 'nil';
  const proto = Object.getPrototypeOf(obj);
  if (proto === null) return 'nil';
  return String(proto);
}

/**
 * Object.getOwnPropertyDescriptor(obj, prop) — returns descriptor as JSON string.
 */
function jsobject_getOwnPropertyDescriptor(obj, prop) {
  if (typeof obj !== 'object' || obj === null) return 'nil';
  const desc = Object.getOwnPropertyDescriptor(obj, prop);
  if (!desc) return 'nil';
  return JSON.stringify(desc);
}

/**
 * Object.getOwnPropertyNames(obj) — returns array of own property names.
 */
function jsobject_getOwnPropertyNames(obj) {
  if (typeof obj !== 'object' || obj === null) return '[]';
  const names = Object.getOwnPropertyNames(obj);
  return JSON.stringify(names);
}

/**
 * Object.freeze(obj) — Elysium has `seal` keyword for this.
 * This is a fallback for code that explicitly calls Object.freeze().
 */
function jsobject_freeze(obj) {
  if (typeof obj !== 'object' || obj === null) return 'nil';
  Object.freeze(obj);
  return String(obj);
}

/**
 * Object.is(val1, val2) — SameValueZero equality.
 * Elysium's == handles this. Fallback for explicit Object.is() calls.
 */
function jsobject_is(v1, v2) {
  return Object.is(v1, v2) ? 'true' : 'false';
}

/**
 * Object.values(obj) — returns array of values.
 */
function jsobject_values(obj) {
  if (typeof obj !== 'object' || obj === null) return '[]';
  const vals = Object.values(obj);
  return JSON.stringify(vals);
}

/**
 * Object.entries(obj) — returns array of [key, value] pairs.
 */
function jsobject_entries(obj) {
  if (typeof obj !== 'object' || obj === null) return '[]';
  const entries = Object.entries(obj);
  return JSON.stringify(entries);
}

/**
 * Object.isExtensible(obj) — checks if object is extensible.
 */
function jsobject_isExtensible(obj) {
  if (typeof obj !== 'object' || obj === null) return 'false';
  return Object.isExtensible(obj) ? 'true' : 'false';
}

/**
 * Object.preventExtensions(obj) — prevents extension.
 */
function jsobject_preventExtensions(obj) {
  if (typeof obj !== 'object' || obj === null) return 'nil';
  Object.preventExtensions(obj);
  return String(obj);
}

/**
 * Object.hasOwn(obj, prop) — checks own property.
 */
function jsobject_hasOwn(obj, prop) {
  if (typeof obj !== 'object' || obj === null) return 'false';
  return Object.prototype.hasOwnProperty.call(obj, prop) ? 'true' : 'false';
}

// Export all functions for the runtime
module.exports = {
  __jsobject_keys: jsobject_keys,
  __jsobject_assign: jsobject_assign,
  __jsobject_defineProperty: jsobject_defineProperty,
  __jsobject_defineProperties: jsobject_defineProperties,
  __jsobject_getPrototypeOf: jsobject_getPrototypeOf,
  __jsobject_getOwnPropertyDescriptor: jsobject_getOwnPropertyDescriptor,
  __jsobject_getOwnPropertyNames: jsobject_getOwnPropertyNames,
  __jsobject_freeze: jsobject_freeze,
  __jsobject_is: jsobject_is,
  __jsobject_values: jsobject_values,
  __jsobject_entries: jsobject_entries,
  __jsobject_isExtensible: jsobject_isExtensible,
  __jsobject_preventExtensions: jsobject_preventExtensions,
  __jsobject_hasOwn: jsobject_hasOwn,
};
