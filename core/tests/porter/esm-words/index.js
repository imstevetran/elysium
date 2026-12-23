import { twice, shout as loud, quiet } from './util.js';

const join = (a, b) => {
  return a + '-' + b;
};

/**
 * Two words: the first twice and loud, the second quiet.
 */
export default function words(a, b) {
  return join(loud(twice(a)), quiet(b));
}
