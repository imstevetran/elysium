'use strict'
module.exports = describe
function unit (n) { return n === 1 ? 'byte' : 'bytes' }
function describe (n, name) {
  if (typeof n !== 'number') throw new TypeError(`expected a number, got ${typeof n}`)
  var who = name ? `${name}: ` : ``
  return `${who}${n} ${unit(n)}${n > 1024 ? ` (${(n / 1024).toFixed(1)} KiB)` : ''} — ok\n`
}
