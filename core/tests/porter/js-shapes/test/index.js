var assert = require('assert');
var shapes = require('..');

describe('js-shapes', function () {
  it('loops over a list', function () {
    assert.strictEqual(shapes.total([1, -2, 3]), 4);
  });
  it('loops over keys', function () {
    assert.strictEqual(shapes.keysOf({ a: 1, b: 2 }), 'a,b');
  });
  it('takes options', function () {
    assert.strictEqual(shapes.slug('Hello Big World'), 'hello-big-world');
    assert.strictEqual(shapes.slug('Hello World', { lower: false, separator: '_' }), 'Hello_World');
  });
  it('keeps regular expressions in a list', function () {
    assert.strictEqual(shapes.plural('quiz'), 'quizzes');
    assert.strictEqual(shapes.plural('bus'), 'bus');
    assert.strictEqual(shapes.plural('cat'), 'cats');
  });
  it('replaces with a function', function () {
    assert.strictEqual(shapes.camel('foo-bar_baz qux'), 'fooBarBazQux');
  });
  it('builds a regular expression', function () {
    assert.strictEqual(shapes.words('one two, three'), 3);
    assert.strictEqual(shapes.words('...'), 0);
  });
  it('pads, repeats and computes', function () {
    assert.strictEqual(shapes.pad(7), '007|abab|-6|1024');
  });
  it('asks for a key', function () {
    assert.strictEqual(shapes.has({ k: 1 }, 'k'), true);
    assert.strictEqual(shapes.has({ k: 1 }, 'j'), false);
  });
  it('runs code when it loads', function () {
    assert.strictEqual(shapes.lookup('k2'), 4);
    assert.strictEqual(shapes.lookup('y'), 'Y');
  });
  it('spreads an object', function () {
    assert.strictEqual(shapes.withDefaults({ size: 3, color: 'red' }), '3:box:red');
    assert.strictEqual(shapes.withDefaults(), '1:box:none');
  });
  it('calls a function declared inside one', function () {
    assert.strictEqual(shapes.fib(10), 55);
  });
  it('calls a function at once', function () {
    assert.strictEqual(shapes.level(), 'high');
  });
  it('splits by a pattern', function () {
    assert.strictEqual(shapes.split('a , b,c'), 'c/b/a');
  });
});
