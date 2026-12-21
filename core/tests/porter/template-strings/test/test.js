var assert = require('assert')
var describe_ = require('..')
describe('describeSize', function () {
  it('one', function () { assert.strictEqual(describe_(1), '1 byte — ok\n') })
  it('named', function () { assert.strictEqual(describe_(5, 'a.txt'), 'a.txt: 5 bytes — ok\n') })
  it('big', function () { assert.strictEqual(describe_(2048, 'b'), 'b: 2048 bytes (2.0 KiB) — ok\n') })
  it('values in text', function () { assert.strictEqual(`${null}|${undefined}|${true}|${[1, 2]}|${1.5}`, 'null|undefined|true|1,2|1.5') })
  it('throws', function () { assert.throws(describe_.bind(null, 'x'), /expected a number, got string/) })
})
