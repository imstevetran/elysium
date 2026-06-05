/**
 * Elysium Unique — runtime unique identifiers (like JS Symbol).
 *
 * Provides:
 *   create(description) — create a Unique with a string description
 *   createNil() — create an anonymous Unique (no description)
 *
 * Unique values are guaranteed to be unique across the runtime,
 * and never equal to any other value (like JS Symbol).
 */

let counter = 0;

/**
 * Create a Unique value with an optional description.
 * Unique("id") → creates a uniquely identifiable token.
 * @param {string} description
 * @returns {object} Unique value
 */
function create(description) {
  counter++;
  const desc = typeof description === 'string' ? description : String(description);
  return {
    _type: 'Unique',
    description: desc,
    _id: `__unique_${counter}_${desc}`,
    toString() {
      return `Unique(${desc})`;
    },
  };
}

/**
 * Create an anonymous Unique value (no description).
 * Unique() → creates a unique but anonymous token.
 * @returns {object} Unique value
 */
function createNil() {
  counter++;
  return {
    _type: 'Unique',
    description: '',
    _id: `__unique_${counter}_anonymous`,
    toString() {
      return 'Unique()';
    },
  };
}

module.exports = {
  create,
  createNil,
};
