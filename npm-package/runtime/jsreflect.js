/**
 * jsreflect.js — JavaScript Reflect API compatibility for Elysium.
 *
 * Elysium-idiomatic reflection API: reflect.typeOf, reflect.properties,
 * reflect.methods, reflect.call, reflect.create, etc.
 *
 * This is NOT a 1:1 copy of JS Reflect — it's a smaller, AI-first
 * introspection API. JS-only patterns like Reflect.get/Set/deleteProperty
 * are NOT implemented — Elysium uses native property access instead.
 *
 * Desugaring: reflect.xxx(...) → __jsreflect_xxx(...)
 */

/**
 * reflect.typeOf(value) — runtime type inspection.
 * Returns a string like "string", "int", "float", "bool", "nil", "object", "function", etc.
 */
function jsreflect_typeOf(value) {
  if (value === null || value === undefined || value === 'nil') return 'nil';
  const t = typeof value;
  if (t === 'number') {
    // Check if it's an int or float
    if (Number.isInteger(Number(value))) return 'int';
    return 'float';
  }
  if (t === 'boolean') return 'bool';
  if (t === 'string') return 'string';
  if (t === 'function') return 'function';
  if (t === 'object') return 'object';
  return 'unknown';
}

/**
 * reflect.properties(Type) — returns array of property names as JSON string.
 * For class constructors, returns static property names.
 * For instances, returns own enumerable property names.
 */
function jsreflect_properties(typeOrObj) {
  if (typeOrObj === null || typeOrObj === undefined || typeOrObj === 'nil') return '[]';
  let target = typeOrObj;
  if (typeof target === 'string' && target.startsWith('class:')) {
    // Handle string-encoded class reference
    target = global[target.slice(6)];
  }
  if (typeof target === 'function') {
    return JSON.stringify(Object.getOwnPropertyNames(target));
  }
  if (typeof target === 'object') {
    return JSON.stringify(Object.keys(target));
  }
  return '[]';
}

/**
 * reflect.methods(Type) — returns array of method names as JSON string.
 * For classes, returns prototype methods.
 */
function jsreflect_methods(typeOrObj) {
  if (typeOrObj === null || typeOrObj === undefined || typeOrObj === 'nil') return '[]';
  let target = typeOrObj;
  if (typeof target === 'string' && target.startsWith('class:')) {
    target = global[target.slice(6)];
  }
  if (typeof target === 'function') {
    const methods = [];
    let proto = target.prototype;
    while (proto && proto !== Object.prototype) {
      const names = Object.getOwnPropertyNames(proto);
      for (const name of names) {
        if (name !== 'constructor' && typeof proto[name] === 'function') {
          methods.push(name);
        }
      }
      proto = Object.getPrototypeOf(proto);
    }
    return JSON.stringify(methods);
  }
  if (typeof target === 'object') {
    const methods = Object.keys(target).filter(k => typeof target[k] === 'function');
    return JSON.stringify(methods);
  }
  return '[]';
}

/**
 * reflect.annotations(Type) — returns annotations/metadata as JSON string.
 * In JS runtime, this inspects static properties prefixed with '__'.
 */
function jsreflect_annotations(typeOrObj) {
  if (typeOrObj === null || typeOrObj === undefined || typeOrObj === 'nil') return '{}';
  let target = typeOrObj;
  if (typeof target === 'string' && target.startsWith('class:')) {
    target = global[target.slice(6)];
  }
  const annos = {};
  if (typeof target === 'function') {
    const names = Object.getOwnPropertyNames(target);
    for (const name of names) {
      if (name.startsWith('__') && !name.startsWith('__jsobject') && !name.startsWith('__jsreflect')) {
        annos[name] = target[name];
      }
    }
  }
  return JSON.stringify(annos);
}

/**
 * reflect.docs(Type) — returns documentation string for a type.
 * In JS runtime, reads the function's toString or a __docs property.
 */
function jsreflect_docs(typeOrObj) {
  if (typeOrObj === null || typeOrObj === undefined || typeOrObj === 'nil') return '';
  let target = typeOrObj;
  if (typeof target === 'string' && target.startsWith('class:')) {
    target = global[target.slice(6)];
  }
  if (typeof target === 'function') {
    if (target.__docs) return target.__docs;
    const src = target.toString();
    return src.substring(0, 200); // Return first 200 chars as documentation
  }
  return String(target);
}

/**
 * reflect.call(obj, method, argsJson) — dynamically calls a method on an object.
 * argsJson is a JSON-serialized array of string arguments.
 * Returns the result as a string.
 */
function jsreflect_call(obj, method, argsJson) {
  if (obj === null || obj === undefined || obj === 'nil') return 'nil';
  let target = obj;
  if (typeof target === 'string') {
    // Try to find it as a global
    target = global[target] || target;
  }
  if (typeof target !== 'object' && typeof target !== 'function') return 'nil';
  const fn = target[method];
  if (typeof fn !== 'function') return 'nil';
  try {
    const args = argsJson ? JSON.parse(argsJson) : [];
    const result = fn.apply(target, args);
    return result === null || result === undefined ? 'nil' : String(result);
  } catch (e) {
    return 'nil';
  }
}

/**
 * reflect.create(Type, argsJson) — dynamically constructs an instance of Type.
 * argsJson is a JSON-serialized array of string arguments.
 * Returns the result as a string.
 */
function jsreflect_create(typeOrName, argsJson) {
  if (typeOrName === null || typeOrName === undefined || typeOrName === 'nil') return 'nil';
  let target = typeOrName;
  if (typeof target === 'string' && target.startsWith('class:')) {
    target = global[target.slice(6)];
  } else if (typeof target === 'string') {
    target = global[target] || target;
  }
  if (typeof target !== 'function') return 'nil';
  try {
    const args = argsJson ? JSON.parse(argsJson) : [];
    const instance = new target(...args);
    return String(instance);
  } catch (e) {
    return 'nil';
  }
}

/**
 * reflect.construct(fn, argsJson, newTarget) — JS Reflect.construct compat.
 * argsJson is a JSON-serialized array of string arguments.
 * This is the mainbridge from JS Reflect.construct(fn, args, newTarget).
 */
function jsreflect_construct(fn, argsJson, newTarget) {
  if (fn === null || fn === undefined || fn === 'nil') return 'nil';
  let target = fn;
  if (typeof target === 'string') {
    target = global[target] || target;
  }
  if (typeof target !== 'function') return 'nil';
  try {
    const args = argsJson ? JSON.parse(argsJson) : [];
    let nt = newTarget;
    if (typeof nt === 'string') nt = global[nt] || nt;
    if (nt && typeof nt === 'function') {
      // Set prototype manually since Reflect.construct is JS-only
      const instance = new target(...args);
      Object.setPrototypeOf(instance, nt.prototype);
      return String(instance);
    }
    const instance = new target(...args);
    return String(instance);
  } catch (e) {
    return 'nil';
  }
}

// Export all functions for the runtime
module.exports = {
  __jsreflect_typeOf: jsreflect_typeOf,
  __jsreflect_properties: jsreflect_properties,
  __jsreflect_methods: jsreflect_methods,
  __jsreflect_annotations: jsreflect_annotations,
  __jsreflect_docs: jsreflect_docs,
  __jsreflect_call: jsreflect_call,
  __jsreflect_create: jsreflect_create,
  __jsreflect_construct: jsreflect_construct,
};
