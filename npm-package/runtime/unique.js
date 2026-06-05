/**
 * Elysium Unique — runtime unique identifiers (like JS Symbol).
 *
 * Provides:
 *   createNil() — create an anonymous Unique (no description)
 *   create(description) — create a Unique with a string description
 *
 * Both C and JS runtimes return string handles like "unique_1" or "unique_1:desc".
 * This keeps the type consistent across backends.
 */

let counter = 0;

/**
 * Create an anonymous Unique value (no description).
 * Unique() → creates a unique but anonymous token.
 * @returns {string} handle like "unique_1"
 */
function createNil() {
  counter++;
  return `unique_${counter}`;
}

/**
 * Create a Unique value with an optional description.
 * Unique("id") → creates a uniquely identifiable token.
 * @param {string} description
 * @returns {string} handle like "unique_2:myKey"
 */
function create(description) {
  counter++;
  const desc = typeof description === 'string' ? description : String(description);
  return `unique_${counter}:${desc}`;
}

module.exports = {
  create,
  createNil,
};
