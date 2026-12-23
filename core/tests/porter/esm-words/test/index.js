import assert from 'assert';
import words from '../index.js';

describe('words', function () {
  it('doubles and shouts the first', function () {
    assert.strictEqual(words('ab', 'X'), 'ABAB-x');
  });
  it('lowers the second', function () {
    assert.strictEqual(words('a', 'HELLO'), 'AA-hello');
  });
});
