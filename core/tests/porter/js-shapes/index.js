/* A UMD wrapper, as many packages ship. */
(function (root, factory) {
  if (typeof define === 'function' && define.amd) {
    define([], factory);
  } else if (typeof module === 'object' && module.exports) {
    module.exports = factory();
  } else {
    root.shapes = factory();
  }
})(this, function () {
  'use strict';
  var hasOwn = Object.prototype.hasOwnProperty;
  var replace = String.prototype.replace;
  var rules = [[/(quiz)$/i, '$1zes'], [/s$/i, 's'], [/$/, 's']];

  function total(xs) {
    var sum = 0;
    for (const x of xs) {
      if (x < 0) continue;
      sum += x;
    }
    return sum;
  }

  function keysOf(o) {
    var out = [];
    for (var k in o) {
      if (hasOwn.call(o, k)) out.push(k);
    }
    return out.join(',');
  }

  function slug(text, { separator = '-', lower = true } = {}) {
    var t = replace.call(text, /\s+/g, separator);
    return lower ? t.toLowerCase() : t;
  }

  function plural(word) {
    for (const [rule, by] of rules) {
      if (rule.test(word)) return word.replace(rule, by);
    }
    return word;
  }

  function camel(text) {
    return text.replace(/[-_\s]+(.)?/g, function (_, c) {
      return c ? c.toUpperCase() : '';
    });
  }

  function words(text) {
    var re = new RegExp('[a-z]+', 'gi');
    return (text.match(re) || []).length;
  }

  function pad(n) {
    return String(n).padStart(3, '0') + '|' + 'ab'.repeat(2) + '|' + ~5 + '|' + 2 ** 10;
  }

  function has(o, k) {
    return k in o;
  }

  // Code that runs when the module loads.
  var table = {};
  for (var i = 0; i < 3; i++) {
    table['k' + i] = i * i;
  }
  ['x', 'y'].forEach(function (n) {
    table[n] = n.toUpperCase();
  });

  function lookup(k) {
    return table[k];
  }

  function withDefaults(options) {
    var merged = { size: 1, ...options, kind: 'box' };
    return merged.size + ':' + merged.kind + ':' + (merged.color || 'none');
  }

  function fib(n) {
    return go(n);
    function go(k) {
      return k < 2 ? k : go(k - 1) + go(k - 2);
    }
  }

  var Level = (function (L) {
    L.LOW = 'low';
    L.HIGH = 'high';
    return L;
  })({});

  return {
    total: total,
    keysOf: keysOf,
    slug: slug,
    plural: plural,
    camel: camel,
    words: words,
    pad: pad,
    has: has,
    lookup: lookup,
    withDefaults: withDefaults,
    fib: fib,
    level: function () { return Level.HIGH; },
    split: function (text) { return text.split(/\s*,\s*/).reverse().join('/'); },
  };
});
