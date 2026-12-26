// ==== Elysium runtime for Dart (the command line and Flutter) ====
// Generated programs import this file as `$ely`. Values are plain Dart
// values: int, double, String, bool, null, List, Map (records), Set,
// functions, and the classes below.
// ignore_for_file: non_constant_identifier_names, prefer_function_declarations_over_variables
library;

import 'dart:async';
import 'dart:convert' as cv;
import 'dart:ffi' as ffi;
import 'dart:io' as io;
import 'dart:isolate';
import 'dart:math' as math_;
import 'dart:typed_data';

// ---------- output ----------
// Flutter replaces these to show output in its console.
void Function(String) writer = (s) => io.stdout.write(s);
void Function(String) errWriter = (s) => io.stderr.write(s);
// On the command line the program ends when `main` is done, even with
// scheduled functions waiting.
bool exitWhenDone = true;
bool _failed = false;

void write(String s) => writer(s);
void writeErr(String s) => errWriter(s);

// ---------- errors ----------
/// A bug found while running (a failed check, a position outside a list).
/// `catch` doesn't catch it: the program stops.
class Panic implements Exception {
  final String message;
  Panic(this.message);
  @override
  String toString() => message;
}

/// An Elysium `throw` of any value.
class Thrown implements Exception {
  final dynamic value;
  Thrown(this.value);
  @override
  String toString() => messageOf(value);
}

/// `x?` on an `err` / `nil`: returns it from the enclosing function.
class Propagate {
  final dynamic result;
  Propagate(this.result);
}

class ExpectFailed implements Exception {
  final String message;
  ExpectFailed(this.message);
  @override
  String toString() => message;
}

Never panic(dynamic msg) => throw Panic('$msg');

/// Dart `Error`s (a wrong type, a missing method) are bugs too.
bool isPanic(Object e) => e is Panic || e is ExpectFailed || e is Error;

String messageOf(dynamic v) {
  if (v is Exc) return v.message;
  if (v is Thrown) return messageOf(v.value);
  if (v is Panic) return v.message;
  if (v is Exception || v is Error) return v.toString();
  return show(v);
}

// ---------- Elysium values ----------
/// An instance of an Elysium class.
abstract class Obj {
  String get $type;
  Map<String, dynamic> $fields();

  /// A deep copy, for time-travel snapshots. `seen` keeps shared values shared.
  Obj $copy(Map<Object, Object> seen);

  /// Sets every field from `f`, for a recorded session read back.
  void $load(Map<String, dynamic> f);
}

/// A deep copy of a value: lists, records and objects are copied, and a value
/// reachable twice is copied once, so the copy has the same shape.
dynamic copy(dynamic v, [Map<Object, Object>? seen]) {
  seen ??= Map<Object, Object>.identity();
  if (v == null || v is num || v is String || v is bool || v is Function || v is Variant) return v;
  final done = seen[v];
  if (done != null) return done;
  if (v is List) {
    final out = <dynamic>[];
    seen[v] = out;
    for (final x in v) {
      out.add(copy(x, seen));
    }
    return out;
  }
  if (v is Map) {
    final out = <String, dynamic>{};
    seen[v] = out;
    v.forEach((k, x) => out[k as String] = copy(x, seen));
    return out;
  }
  if (v is Obj) return v.$copy(seen);
  return v;
}

/// An enum value: `Circle(2.0)`, `Red`.
class Variant {
  final String enumName;
  final String tag;
  final List<dynamic> values;
  final List<String> names;
  const Variant(this.enumName, this.tag, this.values, this.names);
}

class Result {
  final bool ok;
  final dynamic value;
  final dynamic error;
  const Result(this.ok, this.value, this.error);
}

/// An exception value (`exception.create`, or a caught error).
class Exc {
  final String message;
  final String stack;
  Exc(this.message, this.stack);
}

class Unique {
  final int id;
  final dynamic description;
  Unique(this.id, this.description);
}

// ---------- showing values ----------
String showFloat(double n) {
  if (n.isFinite && n == n.truncateToDouble()) return n.toStringAsFixed(1);
  return n.toString();
}

String show(dynamic v, [bool nested = false]) {
  if (v == null) return 'nil';
  if (v is int) return v.toString();
  if (v is double) return showFloat(v);
  if (v is String) return nested ? cv.jsonEncode(v) : v;
  if (v is bool) return v.toString();
  if (v is Function) return '<function>';
  if (v is List) return '[${v.map((x) => show(x, true)).join(', ')}]';
  if (v is Result) return v.ok ? 'ok(${show(v.value, true)})' : 'err(${show(v.error, true)})';
  if (v is Variant) return v.values.isEmpty ? v.tag : '${v.tag}(${v.values.map((x) => show(x, true)).join(', ')})';
  if (v is Exc) return 'Exception: ${v.message}';
  if (v is Set) return '{${v.map((x) => show(x, true)).join(', ')}}';
  if (v is Unique) return 'unique(${v.description ?? ''})';
  if (v is Obj) {
    final f = v.$fields();
    return '${v.$type}(${f.keys.map((k) => '$k: ${show(f[k], true)}').join(', ')})';
  }
  // Records print like JSON, as on the other targets.
  if (v is Map) return '{${v.keys.map((k) => '${cv.jsonEncode('$k')}: ${show(v[k], true)}').join(', ')}}';
  return v.toString();
}

/// `print` writes one line; `console.write` writes without the line break.
dynamic print(List<dynamic> args) {
  write('${args.map((a) => show(a)).join()}\n');
  return null;
}

dynamic writeOut(List<dynamic> args) {
  write(args.map((a) => show(a)).join());
  return null;
}

// ---------- numbers ----------
// Whole numbers are 64-bit; going past that is a panic, not a wrong answer.
int iadd(dynamic a, dynamic b) {
  final int r = a + b;
  if (((a ^ r) & (b ^ r)) < 0) panic('whole number too big: $a + $b');
  return r;
}

int isub(dynamic a, dynamic b) {
  final int r = a - b;
  if (((a ^ b) & (a ^ r)) < 0) panic('whole number too big: $a - $b');
  return r;
}

int imul(dynamic a, dynamic b) {
  final int r = a * b;
  if (a != 0 && (r ~/ a != b || (a == -1 && b == -9223372036854775808))) panic('whole number too big: $a * $b');
  return r;
}

int idiv(dynamic a, dynamic b) {
  if (b == 0) panic('division by zero');
  return a ~/ b;
}

int imod(dynamic a, dynamic b) {
  if (b == 0) panic('division by zero');
  return (a as int).remainder(b as int);
}

dynamic div(dynamic a, dynamic b) {
  if (a is int && b is int) return idiv(a, b);
  return a / b;
}

dynamic mod(dynamic a, dynamic b) {
  if (a is int && b is int) return imod(a, b);
  return (a as num).remainder(b);
}

dynamic add(dynamic a, dynamic b) {
  if (a is String || b is String) return (a is String ? a : show(a)) + (b is String ? b : show(b));
  if (a is List && b is List) return <dynamic>[...a, ...b];
  return a + b;
}

int _cmp(dynamic a, dynamic b) {
  if (a is num && b is num) return a.compareTo(b);
  if (a is String && b is String) return a.compareTo(b);
  panic("can't compare ${typeName(a)} with ${typeName(b)}");
}

bool lt(dynamic a, dynamic b) => _cmp(a, b) < 0;
bool gt(dynamic a, dynamic b) => _cmp(a, b) > 0;
bool le(dynamic a, dynamic b) => _cmp(a, b) <= 0;
bool ge(dynamic a, dynamic b) => _cmp(a, b) >= 0;

/// Values from Elysium's Float functions are doubles even when whole (`math.pow(2, 3)` is 8.0).
dynamic toD(dynamic v) => v is int ? v.toDouble() : v;

// ---------- equality and types ----------
bool eq(dynamic a, dynamic b) {
  if (identical(a, b)) return true;
  if (a == null || b == null) return false;
  if (a is num && b is num) return a == b;
  if (a is List) return b is List && a.length == b.length && List.generate(a.length, (i) => eq(a[i], b[i])).every((x) => x);
  if (a is Map) return b is Map && a.length == b.length && a.keys.every((k) => b.containsKey(k) && eq(a[k], b[k]));
  if (a is Variant) return b is Variant && a.tag == b.tag && eq(a.values, b.values);
  if (a is Result) return b is Result && a.ok == b.ok && eq(a.value, b.value) && eq(a.error, b.error);
  if (a is Unique || b is Unique) return false;
  if (a is Obj) return b is Obj && a.$type == b.$type && eq(a.$fields(), b.$fields());
  if (a is Set) return b is Set && a.length == b.length && a.every(b.contains);
  return a == b;
}

String typeName(dynamic v) {
  if (v == null) return 'Nil';
  if (v is int) return 'Int';
  if (v is double) return 'Float';
  if (v is String) return 'String';
  if (v is bool) return 'Bool';
  if (v is Function) return 'Function';
  if (v is List) return 'Array';
  if (v is Result) return 'Result';
  if (v is Variant) return v.enumName;
  if (v is Exc) return 'exception';
  if (v is Obj) return v.$type;
  if (v is Task) return 'Task';
  return 'Record';
}

bool isType(dynamic v, String t) {
  switch (t) {
    case 'Int':
      return v is int;
    case 'Float':
    case 'Number':
      return v is num;
    case 'String':
      return v is String;
    case 'Bool':
      return v is bool;
    case 'Nil':
      return v == null;
    case 'Array':
      return v is List;
    case 'Function':
      return v is Function;
    case 'Record':
    case 'Object':
      return v is Map || v is Obj;
    case 'exception':
    case 'Exception':
      return v is Exc;
  }
  if (v is Variant) return v.enumName == t || v.tag == t;
  if (v is Obj) return v.$type == t;
  return false;
}

// ---------- collections ----------
int length(dynamic x) {
  if (x == null) panic("can't take the length of nil");
  if (x is String) return x.length;
  if (x is List) return x.length;
  if (x is Set) return x.length;
  if (x is Map) return x.length;
  if (x is Obj) return x.$fields().length;
  panic("a ${typeName(x)} has no length");
}

dynamic at(dynamic t, dynamic i) {
  if (t == null) panic("can't read [${show(i, true)}] of nil");
  if (t is List || t is String) {
    if (i is! int) panic('a position must be a whole number, not ${show(i, true)}');
    final n = t is String ? t.length : (t as List).length;
    if (i < 0 || i >= n) {
      panic(t is String
          ? 'position $i is outside the text (it has $n characters)'
          : 'position $i is outside the list (it has $n items)');
    }
    return t[i];
  }
  if (t is Map) return t[i];
  if (t is Obj) return t.$fields()['$i'];
  panic("can't read [${show(i, true)}] of a ${typeName(t)}");
}

final Expando<bool> _sealed = Expando<bool>();

dynamic seal(dynamic v) {
  if (v is List || v is Map || v is Set || v is Obj) _sealed[v as Object] = true;
  return v;
}

void _checkNotSealed(dynamic t) {
  if (t is Object && !(t is num || t is String || t is bool) && _sealed[t] == true) panic("this value is sealed, so it can't be changed");
}

dynamic setAt(dynamic t, dynamic i, dynamic v) {
  if (t == null) panic("can't set [${show(i, true)}] of nil");
  _checkNotSealed(t);
  if (t is List) {
    if (i is! int || i < 0 || i >= t.length) panic('position $i is outside the list (it has ${t.length} items)');
    t[i] = v;
  } else if (t is Map) {
    t[i] = v;
  } else {
    panic("can't set [${show(i, true)}] of a ${typeName(t)}");
  }
  return v;
}

/// `x.f`: records are maps; class instances go through `get`, which reads the field.
dynamic member(dynamic t, String f, dynamic Function(dynamic) get) {
  if (t == null) panic("can't read `$f` of nil");
  if (t is Map) return t[f];
  if (f == 'length' && (t is String || t is List || t is Set)) return length(t);
  if (t is Exc) {
    if (f == 'message') return t.message;
    if (f == 'stack') return t.stack;
  }
  if (t is Variant) {
    final i = t.names.indexOf(f);
    if (i >= 0) return t.values[i];
  }
  if (t is Result) {
    if (f == 'value') return t.value;
    if (f == 'error') return t.error;
  }
  if (t is Unique && f == 'description') return t.description;
  if (t is Obj) return get(t);
  panic("a ${typeName(t)} has no `$f`");
}

List<dynamic> range(dynamic a, dynamic b, bool inclusive) {
  final out = <dynamic>[];
  for (var i = a as int; inclusive ? i <= b : i < b; i++) {
    out.add(i);
  }
  return out;
}

Iterable<dynamic> iter(dynamic x) {
  if (x == null) panic("can't loop over nil");
  if (x is List) return x;
  if (x is String) return x.split('');
  if (x is Set) return x.toList();
  if (x is Map) return x.keys.toList();
  if (x is int) return range(0, x, false);
  if (x is Obj) return x.$fields().keys.toList();
  panic("can't loop over a ${typeName(x)}");
}

List<dynamic> enumerate(dynamic x) {
  var i = 0;
  return iter(x).map((v) => <dynamic>[i++, v]).toList();
}

dynamic destruct(dynamic v, int i, String name) {
  if (v is List) return at(v, i);
  return member(v, name, (o) => (o as Obj).$fields()[name]);
}

int _jsCompare(dynamic x, dynamic y) {
  if (x is num && y is num) return x.compareTo(y);
  return show(x).compareTo(show(y));
}

dynamic _arg(List a, int i) => i < a.length ? a[i] : null;

String _replaceAll(String s, String a, String b) => a.isEmpty ? s : s.split(a).join(b);

String _jsSlice(String s, dynamic a, dynamic b) {
  final n = s.length;
  int norm(dynamic x, int d) {
    if (x == null) return d;
    var v = x as int;
    if (v < 0) v += n;
    return v.clamp(0, n);
  }

  final start = norm(a, 0), end = norm(b, n);
  return start < end ? s.substring(start, end) : '';
}

List<dynamic> _listSlice(List l, dynamic a, dynamic b) {
  final n = l.length;
  int norm(dynamic x, int d) {
    if (x == null) return d;
    var v = x as int;
    if (v < 0) v += n;
    return v.clamp(0, n);
  }

  final start = norm(a, 0), end = norm(b, n);
  return start < end ? l.sublist(start, end) : <dynamic>[];
}

// Methods on built-in values: "abc".length(), list.push(4), ...
final Map<String, dynamic Function(String, List)> stringMethods = {
  'length': (s, a) => s.length,
  'isEmpty': (s, a) => s.isEmpty,
  'startsWith': (s, a) => s.startsWith(a[0]),
  'endsWith': (s, a) => s.endsWith(a[0]),
  'contains': (s, a) => s.contains(a[0]),
  'includes': (s, a) => s.contains(a[0]),
  'toUpper': (s, a) => s.toUpperCase(),
  'toLower': (s, a) => _lower(s),
  'toUpperCase': (s, a) => s.toUpperCase(),
  'toLowerCase': (s, a) => _lower(s),
  'trim': (s, a) => s.trim(),
  'trimStart': (s, a) => s.trimLeft(),
  'trimEnd': (s, a) => s.trimRight(),
  'charAt': (s, a) => (a[0] >= 0 && a[0] < s.length) ? s[a[0]] : '',
  'charCodeAt': (s, a) => s.codeUnitAt(a[0]),
  'indexOf': (s, a) => s.indexOf(a[0]),
  'lastIndexOf': (s, a) => s.lastIndexOf(a[0]),
  'slice': (s, a) => _jsSlice(s, _arg(a, 0), _arg(a, 1)),
  'substring': (s, a) {
    int c(dynamic x, int d) => x == null ? d : (x as int).clamp(0, s.length);
    var x = c(_arg(a, 0), 0), y = c(_arg(a, 1), s.length);
    if (x > y) {
      final t = x;
      x = y;
      y = t;
    }
    return s.substring(x, y);
  },
  'replace': (s, a) => _replaceAll(s, a[0], a[1]),
  'replaceAll': (s, a) => _replaceAll(s, a[0], a[1]),
  'split': (s, a) => <dynamic>[...s.split(a[0])],
  'padStart': (s, a) => s.padLeft(a[0], _arg(a, 1) ?? ' '),
  'padEnd': (s, a) => s.padRight(a[0], _arg(a, 1) ?? ' '),
  'repeat': (s, a) => s * (a[0] as int),
  'concat': (s, a) => s + a.map((x) => show(x)).join(),
  'search': (s, a) => s.indexOf(RegExp(a[0])),
  'toString': (s, a) => s,
  'toInt': (s, a) => toInt(s),
  'toFloat': (s, a) => toFloat(s),
};

final Map<String, dynamic Function(List, List)> arrayMethods = {
  'length': (l, a) => l.length,
  'count': (l, a) => l.length,
  'isEmpty': (l, a) => l.isEmpty,
  'push': (l, a) {
    _checkNotSealed(l);
    l.addAll(a);
    return null;
  },
  'append': (l, a) {
    _checkNotSealed(l);
    l.addAll(a);
    return null;
  },
  'pop': (l, a) {
    _checkNotSealed(l);
    return l.isEmpty ? null : l.removeLast();
  },
  'first': (l, a) => l.isEmpty ? null : l.first,
  'last': (l, a) => l.isEmpty ? null : l.last,
  'contains': (l, a) => l.any((y) => eq(a[0], y)),
  'includes': (l, a) => l.any((y) => eq(a[0], y)),
  'indexOf': (l, a) => l.indexWhere((y) => eq(a[0], y)),
  'map': (l, a) => l.map((x) => a[0](x)).toList(),
  'filter': (l, a) => l.where((x) => a[0](x) == true).toList(),
  'reduce': (l, a) => l.fold(a[1], (acc, x) => a[0](acc, x)),
  'forEach': (l, a) {
    for (final x in l) {
      a[0](x);
    }
    return null;
  },
  'find': (l, a) {
    for (final x in l) {
      if (a[0](x) == true) return x;
    }
    return null;
  },
  'any': (l, a) => l.any((x) => a[0](x) == true),
  'all': (l, a) => l.every((x) => a[0](x) == true),
  'join': (l, a) => l.map((x) => show(x)).join(_arg(a, 0) ?? ','),
  'reversed': (l, a) => l.reversed.toList(),
  'reverse': (l, a) {
    final r = l.reversed.toList();
    l.setAll(0, r);
    return l;
  },
  'sorted': (l, a) {
    final c = <dynamic>[...l];
    c.sort(a.isNotEmpty && a[0] != null ? (x, y) => (a[0](x, y) as num).sign.toInt() : _jsCompare);
    return c;
  },
  'sort': (l, a) {
    l.sort(a.isNotEmpty && a[0] != null ? (x, y) => (a[0](x, y) as num).sign.toInt() : _jsCompare);
    return l;
  },
  'slice': (l, a) => _listSlice(l, _arg(a, 0), _arg(a, 1)),
  'concat': (l, a) => <dynamic>[...l, for (final x in a) ...(x is List ? x : [x])],
  'insert': (l, a) {
    l.insert(a[0], a[1]);
    return null;
  },
  'remove': (l, a) {
    at(l, a[0]);
    return l.removeAt(a[0]);
  },
  'toString': (l, a) => show(l),
};

/// A decimal as a whole number: it has to be one that fits.
int _whole(double x) {
  if (!x.isFinite || x.abs() >= 9.223372036854775e18) panic("can't make a whole number of ${show(x)}");
  return x.toInt();
}

/// Methods on numbers: `n.toFloat()`, `x.round()`, `a.max(b)`, ...
final Map<String, dynamic Function(num, List)> numberMethods = {
  'toFloat': (n, a) => n.toDouble(),
  'abs': (n, a) => n.abs(),
  'toInt': (x, a) => _whole(x.toDouble().truncateToDouble()),
  // Halves away from zero, as on the other targets.
  'round': (x, a) => _whole(x.toDouble().roundToDouble()),
  'floor': (x, a) => _whole(x.toDouble().floorToDouble()),
  'ceil': (x, a) => _whole(x.toDouble().ceilToDouble()),
  'isNaN': (x, a) => x.isNaN,
  'min': (x, a) => (a[0] < x ? a[0] : x),
  'max': (x, a) => (a[0] > x ? a[0] : x),
};

/// `o.name(args)`: built-in values by name; class instances through `invoke`.
dynamic method(dynamic o, String name, List<dynamic> args, dynamic Function(dynamic, List) invoke) {
  if (o == null) panic("can't call `$name` on nil");
  if (o is num && numberMethods.containsKey(name)) return numberMethods[name]!(o, args);
  if (o is String && stringMethods.containsKey(name)) return stringMethods[name]!(o, args);
  // "hello".sha256(), "a".base64Encode(): the `string` module's functions.
  if (o is String && modules['string']!.containsKey(name)) return modules['string']![name]!(<dynamic>[o, ...args]);
  if (o is List && arrayMethods.containsKey(name)) return arrayMethods[name]!(o, args);
  if (o is Map) {
    final f = o[name];
    if (f is Function) return Function.apply(f, args);
  }
  if (o is Obj) return invoke(o, args);
  if (o is Task) {
    if (name == 'send' && args.length == 1) return o.send(args[0]);
    if (args.isNotEmpty) panic('`$name` on a Task takes no arguments');
    if (name == 'done') return o.done();
    if (name == 'result') return o.result();
    if (name == 'tryReceive') return o.tryReceive();
    panic('a Task has `done()`, `result()`, `send(x)` and `tryReceive()`, not `$name`');
  }
  if (name == 'toString') return show(o);
  if (name == 'length' || name == 'count') return length(o);
  if (o is Set) return call('set', name, <dynamic>[o, ...args]);
  panic("a ${typeName(o)} has no `$name`");
}

// ---------- Result and Option ----------
Result ok(dynamic value) => Result(true, value, null);
Result err(dynamic error) => Result(false, null, error);
bool isOk(dynamic r) => r is Result && r.ok;
bool isErr(dynamic r) => r is Result && !r.ok;
bool tagIs(dynamic v, String tag) => v is Variant && v.tag == tag;
dynamic field(dynamic v, int i) => (v as Variant).values[i];

dynamic propagate(dynamic r) {
  if (r == null) throw Propagate(null);
  if (r is Result) {
    if (!r.ok) throw Propagate(r);
    return r.value;
  }
  return r;
}

// ---------- exceptions ----------
Exc createException(dynamic message) => Exc('${message ?? ''}', StackTrace.current.toString());
Object toThrow(dynamic v) => v is Exception || v is Error ? v as Object : Thrown(v);

dynamic caught(Object e) {
  if (e is Thrown) return e.value;
  return Exc(messageOf(e), '');
}

Never checkFailed(String message) => panic('check failed: $message');
Never noMatch(dynamic v) => panic('no case matched ${show(v, true)}');

// ---------- tests ----------
dynamic expect(dynamic cond) {
  if (cond != true) throw ExpectFailed('expected true, got ${show(cond, true)}');
  return null;
}

dynamic todo(dynamic msg) {
  writeErr('TODO${msg != null ? ': $msg' : ''}\n');
  return null;
}

dynamic question(dynamic msg) {
  writeErr('QUESTION${msg != null ? ': $msg' : ''}\n');
  return null;
}

Future<void> runSpecs(List<List<dynamic>> specs) async {
  var passed = 0, failed = 0;
  for (final s in specs) {
    write('${s[0]}\n');
    for (final f in s[1] as List) {
      try {
        final r = (f[1] as Function)();
        if (r is Future) await r;
        passed++;
        write('  ✓ ${f[0]}\n');
      } catch (e) {
        failed++;
        final why = e is Thrown ? 'threw ${messageOf(e.value)}' : (e is Panic || e is ExpectFailed ? e.toString() : messageOf(e));
        write('  ✗ ${f[0]}: $why\n');
      }
    }
  }
  write('$passed passed, $failed failed\n');
  if (failed > 0) _failed = true;
  await _finish();
}

// ---------- time ----------
dynamic sleep(dynamic ms) {
  io.sleep(Duration(milliseconds: (ms as num).toInt()));
  return null;
}

Future<dynamic> sleepAsync(dynamic ms) => Future.delayed(Duration(milliseconds: (ms as num).toInt()));

Stopwatch benchStart() => Stopwatch()..start();

dynamic benchEnd(Stopwatch t) {
  write('bench: ${(t.elapsedMicroseconds / 1e6).toStringAsFixed(6)} s\n');
  return null;
}

int _intervalMs(String spec) {
  final s = spec.trim().toLowerCase();
  const units = {
    'second': 1000, 'seconds': 1000, 'minute': 60000, 'minutes': 60000, 'hour': 3600000, 'hours': 3600000,
    'day': 86400000, 'days': 86400000, 'week': 604800000, 'weeks': 604800000,
  };
  var m = RegExp(r'^every\s+(\d+)?\s*(second|seconds|minute|minutes|hour|hours|day|days|week|weeks)$').firstMatch(s);
  if (m != null) return (m.group(1) != null ? int.parse(m.group(1)!) : 1) * units[m.group(2)]!;
  const aliases = {'minutely': 60000, 'hourly': 3600000, 'daily': 86400000, 'weekly': 604800000, 'monthly': 2592000000, 'every month': 2592000000};
  if (aliases.containsKey(s)) return aliases[s]!;
  m = RegExp(r'^\*/(\d+) \* \* \* \*$').firstMatch(s);
  if (m != null) return int.parse(m.group(1)!) * 60000;
  if (s == '* * * * *') return 60000;
  m = RegExp(r'^0 \*/(\d+) \* \* \*$').firstMatch(s);
  if (m != null) return int.parse(m.group(1)!) * 3600000;
  return 86400000; // time-of-day and weekday schedules: check daily
}

const _days = {'sunday': 0, 'monday': 1, 'tuesday': 2, 'wednesday': 3, 'thursday': 4, 'friday': 5, 'saturday': 6};

/// A clock schedule as cron ("m h dom mon dow"), or null for an interval.
String? _cronOf(String spec) {
  var s = spec.trim().toLowerCase().replaceAll(RegExp(r'\s+'), ' ');
  // "at 17:30", "at 08:00 every day", "at 10:30 on monday": the time first.
  final at = RegExp(r'^at (\d{1,2}(?::\d{2})? ?(?:am|pm)?)(?: (?:every|on) (.+))?$').firstMatch(s);
  if (at != null) s = '${at.group(2) ?? 'daily'} at ${at.group(1)}';
  // "every monday": at midnight.
  if (RegExp(r'^(?:every )?(sunday|monday|tuesday|wednesday|thursday|friday|saturday|weekday|weekend)s?$').hasMatch(s)) s = '$s at 0:00';
  if (RegExp(r'^\S+ \S+ \S+ \S+ \S+$').hasMatch(s) && RegExp(r'^[\d*,/-]+$').hasMatch(s.replaceAll(' ', ''))) return s;
  final m = RegExp(r'^(?:every )?(day|daily|weekday|weekdays|weekend|weekends|sunday|monday|tuesday|wednesday|thursday|friday|saturday)s? at (\d{1,2})(?::(\d{2}))? ?(am|pm)?$').firstMatch(s);
  if (m == null) return null;
  var h = int.parse(m.group(2)!);
  final min = m.group(3) != null ? int.parse(m.group(3)!) : 0;
  if (m.group(4) == 'pm' && h < 12) h += 12;
  if (m.group(4) == 'am' && h == 12) h = 0;
  if (h > 23 || min > 59) return null;
  final d = m.group(1)!;
  final dow = d == 'day' || d == 'daily' ? '*' : d.startsWith('weekday') ? '1-5' : d.startsWith('weekend') ? '0,6' : '${_days[d]}';
  return '$min $h * * $dow';
}

/// Which values a cron field allows, from lo to hi.
Set<int>? _cronField(String f, int lo, int hi) {
  final ok = <int>{};
  for (final part in f.split(',')) {
    final bits = part.split('/');
    final step = bits.length > 1 ? int.tryParse(bits[1]) : 1;
    if (step == null || step <= 0) return null;
    var a = lo, b = hi;
    if (bits[0] != '*') {
      final r = bits[0].split('-');
      final x = int.tryParse(r[0]);
      final y = r.length > 1 ? int.tryParse(r[1]) : (bits.length > 1 ? hi : x);
      if (x == null || y == null) return null;
      a = x;
      b = y;
    }
    for (var v = a; v <= b; v += step) {
      if (v >= lo && v <= hi) ok.add(v);
    }
  }
  return ok;
}

/// The first minute after `from` (seconds since 1970) a clock schedule runs,
/// in local time; null for an interval, or none within a year.
int? nextRun(String spec, int from) {
  final cron = _cronOf(spec);
  if (cron == null) return null;
  final f = cron.split(' ');
  final mi = _cronField(f[0], 0, 59), ho = _cronField(f[1], 0, 23), dm = _cronField(f[2], 1, 31), mo = _cronField(f[3], 1, 12), dw = _cronField(f[4], 0, 7);
  if (mi == null || ho == null || dm == null || mo == null || dw == null) return null;
  if (dw.contains(7)) dw.add(0);
  final anyDay = f[2] == '*', anyWeek = f[4] == '*';
  var t = (from ~/ 60) * 60 + 60;
  for (var i = 0; i < 527040; i++, t += 60) {
    final d = DateTime.fromMillisecondsSinceEpoch(t * 1000);
    final week = d.weekday % 7;
    final dayOk = anyDay && anyWeek ? true : anyDay ? dw.contains(week) : anyWeek ? dm.contains(d.day) : dm.contains(d.day) || dw.contains(week);
    if (mo.contains(d.month) && dayOk && ho.contains(d.hour) && mi.contains(d.minute)) return t;
  }
  return null;
}

bool _intervalKnown(String spec) {
  final s = spec.trim().toLowerCase();
  return RegExp(r'^every\s+(\d+)?\s*(second|seconds|minute|minutes|hour|hours|day|days|week|weeks)$').hasMatch(s) ||
      const ['minutely', 'hourly', 'daily', 'weekly', 'monthly', 'every month'].contains(s);
}

/// `datetime.nextRun(spec, from)`: an interval from then, a clock schedule
/// at its next local time; null for a schedule it doesn't understand.
int? nextRunAny(String spec, int from) =>
    _cronOf(spec) != null ? nextRun(spec, from) : _intervalKnown(spec) ? from + _intervalMs(spec) ~/ 1000 : null;

dynamic schedule(String spec, Function fn) {
  void run() {
    try {
      fn();
    } catch (e) {
      report(e);
    }
  }

  if (_cronOf(spec) == null) {
    Timer.periodic(Duration(milliseconds: _intervalMs(spec)), (_) => run());
    return null;
  }
  // A clock schedule ("daily at 08:00", cron): wait for its next time.
  void wait() {
    final next = nextRun(spec, DateTime.now().millisecondsSinceEpoch ~/ 1000);
    if (next == null) return;
    final ms = next * 1000 - DateTime.now().millisecondsSinceEpoch;
    Timer(Duration(milliseconds: ms < 0 ? 0 : ms), () {
      run();
      wait();
    });
  }

  wait();
  return null;
}

// ---------- conversions ----------
dynamic toInt(dynamic v) {
  if (v is int) return v;
  if (v is double) return v.isFinite ? v.truncate() : null;
  final m = RegExp(r'^\s*([+-]?\d+)').firstMatch('$v');
  return m == null ? null : int.tryParse(m.group(1)!);
}

dynamic toFloat(dynamic v) {
  if (v is num) return v.toDouble();
  final m = RegExp(r'^\s*([+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?)').firstMatch('$v');
  return m == null ? null : double.tryParse(m.group(1)!);
}

String str(dynamic v) => show(v);

// ---------- global functions ----------
dynamic builtin(String name, List<dynamic> a) {
  switch (name) {
    case 'len':
    case 'length':
      return length(a[0]);
    case 'sum':
      return (a.length == 1 && a[0] is List ? a[0] as List : a).fold<num>(0, (p, x) => p + x);
    case 'sqrt':
      return math_.sqrt(a[0]);
    case 'abs':
      return (a[0] as num).abs();
    case 'min':
      return a.reduce((x, y) => x < y ? x : y);
    case 'max':
      return a.reduce((x, y) => x > y ? x : y);
    case 'floor':
      return (a[0] as num).floor();
    case 'ceil':
      return (a[0] as num).ceil();
    case 'round':
      return (a[0] as num).round();
    case 'toString':
    case 'str':
      return show(a[0]);
    case 'toInt':
    case 'int':
    case 'parseInt':
      return toInt(a[0]);
    case 'toFloat':
    case 'float':
    case 'parseFloat':
      return toFloat(a[0]);
    case 'typeOf':
    case 'typeof':
      return typeName(a[0]);
    case 'assert':
      if (a[0] != true) panic('assertion failed${a.length > 1 && a[1] != null ? ': ${a[1]}' : ''}');
      return null;
    case 'panic':
      panic(a.isEmpty ? 'panic' : show(a[0]));
  }
  panic('no function `$name`');
}

// ---------- running ----------
// Which source line each line of main.dart is (the compiler adds the table
// and main() hands it here): runs of (line here, file, line there).
List<String> _placeFiles = const [];
List<int> _placeRuns = const [];
void places(List<String> files, List<int> runs) {
  _placeFiles = files;
  _placeRuns = runs;
}

/// `file.ely:N` for line [at] of main.dart, if it has a place.
String? placeOf(int at) {
  String? found;
  for (var i = 0; i + 2 < _placeRuns.length; i += 3) {
    if (_placeRuns[i] > at) break;
    final f = _placeRuns[i + 1];
    found = f < 0 ? null : '${_placeFiles[f]}:${_placeRuns[i + 2]}';
  }
  return found;
}

/// The program's frames of [st], at their source lines.
String where(StackTrace? st) {
  if (st == null || _placeRuns.isEmpty) return '';
  final frame = RegExp(r'^#\d+\s+(.+?) \((?:file://|package:)?(.*?main\.dart):(\d+)(?::\d+)?\)$');
  final out = StringBuffer();
  var n = 0;
  for (final l in st.toString().split('\n')) {
    final m = frame.firstMatch(l.trim());
    if (m == null) continue;
    var fn = m.group(1)!;
    // The program's own start-up and closures without a name.
    if (fn.contains('<anonymous closure>') || fn == 'main' || fn.startsWith('runMain')) continue;
    if (fn.endsWith(r'$')) fn = fn.substring(0, fn.length - 1);
    final place = placeOf(int.parse(m.group(3)!));
    if (place == null) continue;
    out.write('  at $fn ($place)\n');
    if (++n == 8) break;
  }
  return out.toString();
}

void report(Object e, [StackTrace? st]) {
  if (e is Panic) {
    writeErr('error: ${e.message}\n');
  } else if (e is Thrown) {
    writeErr('Uncaught: ${messageOf(e.value)}\n');
  } else if (e is StackOverflowError) {
    writeErr('error: too many nested calls (stack overflow)\n');
  } else if (e is ExpectFailed) {
    writeErr('error: ${e.message}\n');
  } else {
    writeErr('Uncaught: ${messageOf(e)}\n');
  }
  writeErr(where(st));
  _failed = true;
}

// ---------- background tasks (decision 29) ----------
// `spawn work(a, b)` runs `work` in an isolate: it sets up its own top-level
// values, gets copies of the arguments, and hands back plain data. The
// answer comes back as a file (written, then renamed into place), so `done()`
// sees it even when the program waits in a loop and the event loop gets no
// turn.

Object? _plainOut(dynamic v) {
  if (v == null || v is bool || v is String || v is int) return v;
  if (v is double) return v.isFinite ? v : <String, dynamic>{r'$f': v.toString()};
  if (v is List) return v.map(_plainOut).toList();
  if (v is Set) return <String, dynamic>{r'$set': v.map(_plainOut).toList()};
  if (v is Map) {
    return <String, dynamic>{r'$rec': <String, dynamic>{for (final e in v.entries) '${e.key}': _plainOut(e.value)}};
  }
  panic('a background task takes and gives plain data (numbers, strings, lists, records), not a ${typeName(v)}');
}

dynamic _plainIn(Object? v) {
  if (v is List) return v.map(_plainIn).toList();
  if (v is Map) {
    if (v.containsKey(r'$f')) return double.parse(v[r'$f'] as String);
    if (v.containsKey(r'$set')) return (v[r'$set'] as List).map(_plainIn).toSet();
    return <String, dynamic>{for (final e in (v[r'$rec'] as Map).entries) e.key as String: _plainIn(e.value)};
  }
  return v;
}

String _errorText(Object e) {
  if (e is Panic) return e.message;
  if (e is Thrown) return messageOf(e.value);
  return e.toString();
}

// Messages between a task and its starter: numbered files in a folder for
// each way (written, then renamed into place), read in order.
class TaskMailbox {
  final String dir;
  var _sent = 0;
  var _read = 0;
  TaskMailbox(this.dir);

  void send(dynamic v) {
    final Object? plain;
    try {
      plain = _plainOut(v);
    } on Panic {
      panic('a message to or from a background task is plain data (numbers, strings, lists, records), not a ${typeName(v)}');
    }
    final path = '$dir/${++_sent}.json';
    io.File('$path.part').writeAsStringSync(cv.jsonEncode(plain));
    io.File('$path.part').renameSync(path);
  }

  dynamic tryReceive() {
    final f = io.File('$dir/${_read + 1}.json');
    if (!f.existsSync()) return null;
    _read++;
    final v = _plainIn(cv.jsonDecode(f.readAsStringSync()));
    f.deleteSync();
    return v;
  }
}

// In a task: its mailboxes from and to the program that started it.
TaskMailbox? _fromParent;
TaskMailbox? _toParent;

dynamic _parentCall(String name, List<dynamic> a) {
  if (_fromParent == null) panic('`parent` is for a background task, to talk to the program that started it');
  if (name == 'send') {
    _toParent!.send(_arg(a, 0));
    return null;
  }
  return _fromParent!.tryReceive();
}

class Task {
  final String path;
  Map<String, dynamic>? _outcome;
  final TaskMailbox? _toTask;
  final TaskMailbox? _fromTask;
  Task(this.path, [this._toTask, this._fromTask]);

  // `job.send(x)`: a copy of x for the task's `parent.tryReceive()`.
  dynamic send(dynamic v) {
    final to = _toTask;
    if (to == null) {
      _plainOut(v);
      return null;
    }
    if (!done()) to.send(v);
    return null;
  }

  // `job.tryReceive()`: the task's next `parent.send(x)`, or nil.
  dynamic tryReceive() => _fromTask?.tryReceive();

  bool done() {
    if (_outcome == null && path.isNotEmpty) {
      final f = io.File(path);
      if (f.existsSync()) {
        _outcome = cv.jsonDecode(f.readAsStringSync()) as Map<String, dynamic>;
        f.deleteSync();
      }
    }
    return _outcome != null;
  }

  dynamic result() {
    if (!done()) panic("the task isn't finished yet: check `done()` before `result()`");
    if (_outcome!.containsKey('error')) panic('the background task stopped: ${_outcome!['error']}');
    return _plainIn(_outcome!['value']);
  }
}

io.Directory? _taskDir;
var _taskCount = 0;
// True while a task's isolate sets up its own top-level values: a `spawn`
// there starts nothing (or every task would start another), and its Task
// never finishes.
var _settingUp = false;

Task spawnTask(Function f, List<dynamic> args, Function init) {
  for (final a in args) {
    _plainOut(a);
  }
  if (_settingUp) return Task('');
  final dir = _taskDir ??= io.Directory.systemTemp.createTempSync('elysium-tasks');
  final path = '${dir.path}/${++_taskCount}.json';
  final toTask = io.Directory('${dir.path}/$_taskCount.in')..createSync();
  final fromTask = io.Directory('${dir.path}/$_taskCount.out')..createSync();
  final given = List<dynamic>.of(args);
  Isolate.run(() async {
    String text;
    _fromParent = TaskMailbox(toTask.path);
    _toParent = TaskMailbox(fromTask.path);
    try {
      _settingUp = true;
      try {
        init();
      } finally {
        _settingUp = false;
      }
      var v = Function.apply(f, given);
      if (v is Future) v = await v;
      text = cv.jsonEncode(<String, dynamic>{'value': _plainOut(v)});
    } catch (e) {
      text = cv.jsonEncode(<String, dynamic>{'error': _errorText(e)});
    }
    io.File('$path.part').writeAsStringSync(text);
    io.File('$path.part').renameSync(path);
  });
  return Task(path, TaskMailbox(toTask.path), TaskMailbox(fromTask.path));
}

Future<void> _finish() async {
  if (!exitWhenDone) return;
  // The program waits for its timers (timer.after), as Node does.
  while (_timers.isNotEmpty) {
    await Future<void>.delayed(const Duration(milliseconds: 2));
  }
  try {
    await io.stdout.flush();
    await io.stderr.flush();
  } catch (_) {}
  io.exit(_failed ? 1 : 0);
}

void runMain(dynamic Function() main) {
  try {
    final r = main();
    if (r is Future) {
      r.then((_) => _finish(), onError: (Object e, StackTrace st) {
        report(e, st);
        _finish();
      });
    } else {
      _finish();
    }
  } catch (e, st) {
    report(e, st);
    _finish();
  }
}

// ---------- modules ----------
typedef Fn = dynamic Function(List<dynamic>);

final Map<String, Map<String, Fn>> modules = {
  'console': {
    'print': print,
    'write': writeOut,
    'log': print,
    'info': print,
    'debug': print,
    'warn': (a) => writeErr('${a.map((x) => show(x)).join()}\n'),
    'error': (a) => writeErr('${a.map((x) => show(x)).join()}\n'),
    'readLine': (a) {
      try {
        return io.stdin.readLineSync(encoding: cv.utf8);
      } catch (_) {
        return null;
      }
    },
    'readAll': (a) {
      final bytes = <int>[];
      try {
        for (var b = io.stdin.readByteSync(); b >= 0; b = io.stdin.readByteSync()) {
          bytes.add(b);
        }
      } catch (_) {}
      return cv.utf8.decode(bytes, allowMalformed: true);
    },
  },
  'fs': {
    'readFile': (a) {
      try {
        return io.File('${a[0]}').readAsStringSync();
      } catch (_) {
        return null;
      }
    },
    'writeFile': (a) {
      io.File('${a[0]}').writeAsStringSync(show(a[1]));
      return true;
    },
    // Bytes as numbers from 0 to 255 (a number past that keeps its lowest 8 bits).
    'readBytes': (a) {
      try {
        return <dynamic>[...io.File('${a[0]}').readAsBytesSync()];
      } catch (_) {
        return null;
      }
    },
    'writeBytes': (a) => _tryBool(() => io.File('${a[0]}').writeAsBytesSync([for (final x in a[1] as List) (x as num).toInt() & 255])),
    'appendFile': (a) {
      io.File('${a[0]}').writeAsStringSync(show(a[1]), mode: io.FileMode.append);
      return true;
    },
    'exists': (a) => io.FileSystemEntity.typeSync('${a[0]}') != io.FileSystemEntityType.notFound,
    'remove': (a) => _tryBool(() => io.FileSystemEntity.typeSync('${a[0]}') == io.FileSystemEntityType.directory
        ? io.Directory('${a[0]}').deleteSync(recursive: true)
        : io.File('${a[0]}').deleteSync()),
    'removeFile': (a) => _tryBool(() => io.File('${a[0]}').deleteSync()),
    'createDir': (a) {
      io.Directory('${a[0]}').createSync(recursive: true);
      return true;
    },
    'removeDir': (a) => _tryBool(() => io.Directory('${a[0]}').deleteSync(recursive: true)),
    'rename': (a) => _tryBool(() => io.File('${a[0]}').renameSync('${a[1]}')),
    'copyFile': (a) => _tryBool(() => io.File('${a[0]}').copySync('${a[1]}')),
    'listDir': (a) => <dynamic>[...io.Directory('${a[0]}').listSync().map((e) => e.uri.pathSegments.where((s) => s.isNotEmpty).last)],
  },
  'string': {
    for (final e in stringMethods.entries) e.key: (a) => e.value(show(a[0]), a.sublist(1)),
    'sha256': (a) => _hex(sha256(bytesOf(a[0]))),
    'md5': (a) => _hex(md5(bytesOf(a[0]))),
    'hmac': (a) {
      final enc = _arg(a, 2) ?? 'hex';
      if (enc != 'hex' && enc != 'base64' && enc != 'base64url') panic('string.hmac gives hex, base64 or base64url, not ${show(enc, true)}');
      return _encode(hmacSha256(bytesOf(a[1]), bytesOf(a[0])), enc);
    },
    'hexEncode': (a) => _hex(bytesOf(a[0])),
    'hexDecode': (a) {
      final s = '${a[0]}';
      if (!RegExp(r'^([0-9a-fA-F]{2})*$').hasMatch(s)) return null;
      return fromBytes(Uint8List.fromList([for (var i = 0; i < s.length; i += 2) int.parse(s.substring(i, i + 2), radix: 16)]));
    },
    'base64Encode': (a) => cv.base64Encode(bytesOf(a[0])),
    'base64Decode': (a) {
      final b = _fromB64(a[0]);
      return b == null ? null : fromBytes(b);
    },
    'base64urlEncode': (a) => _encode(bytesOf(a[0]), 'base64url'),
    'base64urlDecode': (a) {
      final b = _fromB64(a[0]);
      return b == null ? null : fromBytes(b);
    },
    'pbkdf2': (a) => _hex(pbkdf2(bytesOf(a[0]), bytesOf(a[1]), _arg(a, 2) ?? 100000, 32)),
    'uuid': (a) => uuid(),
    'toBytes': (a) => <dynamic>[...bytesOf(a[0])],
    'fromBytes': (a) {
      try {
        return cv.utf8.decode([for (final x in a[0] as List) (x as num).toInt() & 255]);
      } catch (_) {
        return null;
      }
    },
  },
  'regex': {
    'test': (a) => RegExp(a[0]).hasMatch('${a[1]}'),
    'match': (a) => RegExp(a[0]).firstMatch('${a[1]}')?.group(0),
    'matchAll': (a) => <dynamic>[...RegExp(a[0]).allMatches('${a[1]}').map((m) => m.group(0))],
    'search': (a) => RegExp(a[0]).firstMatch('${a[1]}')?.start ?? -1,
    'replace': (a) => '${a[1]}'.replaceAll(RegExp(a[0]), '${a[2]}'),
    'split': (a) => <dynamic>['${a[1]}'.split(RegExp(a[0]))].expand((x) => x).toList(),
  },
  'datetime': {
    'now': (a) => DateTime.now().millisecondsSinceEpoch ~/ 1000,
    'nowMs': (a) => DateTime.now().millisecondsSinceEpoch,
    'parse': (a) {
      final d = DateTime.tryParse('${a[0]}');
      return d == null ? null : d.millisecondsSinceEpoch ~/ 1000;
    },
    'fromTimestamp': (a) => _iso(a[0]),
    'toString': (a) => _iso(a[0]),
    'addMinutes': (a) => a[0] + a[1] * 60,
    'addSeconds': (a) => a[0] + a[1],
    'addHours': (a) => a[0] + a[1] * 3600,
    'addDays': (a) => a[0] + a[1] * 86400,
    'diffSeconds': (a) => a[0] - a[1],
    'timestamp': (a) => a[0],
    'year': (a) => _d(a[0]).year,
    'month': (a) => _d(a[0]).month,
    'day': (a) => _d(a[0]).day,
    'hour': (a) => _d(a[0]).hour,
    'minute': (a) => _d(a[0]).minute,
    'second': (a) => _d(a[0]).second,
    'weekday': (a) => _d(a[0]).weekday % 7,
    'nextRun': (a) => nextRunAny('${a[0]}', (a[1] as num).toInt()),
    'format': (a) {
      final d = _d(a[0]);
      String p(int n) => n.toString().padLeft(2, '0');
      final map = {'%Y': '${d.year}', '%m': p(d.month), '%d': p(d.day), '%H': p(d.hour), '%M': p(d.minute), '%S': p(d.second)};
      return '${_arg(a, 1) ?? '%Y-%m-%d %H:%M:%S'}'.replaceAllMapped(RegExp('%[YmdHMS]'), (m) => map[m.group(0)]!);
    },
  },
  'math': {
    'sqrt': (a) => math_.sqrt(a[0]),
    'abs': (a) => (a[0] as num).abs(),
    'floor': (a) => (a[0] as num).floor(),
    'ceil': (a) => (a[0] as num).ceil(),
    'round': (a) => (a[0] as num).round(),
    'pow': (a) => math_.pow(a[0], a[1]).toDouble(),
    'min': (a) => a.reduce((x, y) => x < y ? x : y),
    'max': (a) => a.reduce((x, y) => x > y ? x : y),
    'sin': (a) => math_.sin(a[0]),
    'cos': (a) => math_.cos(a[0]),
    'tan': (a) => math_.tan(a[0]),
    'asin': (a) => math_.asin(a[0]),
    'acos': (a) => math_.acos(a[0]),
    'atan': (a) => math_.atan(a[0]),
    'atan2': (a) => math_.atan2(a[0], a[1]),
    'hypot': (a) => math_.sqrt(a[0] * a[0] + a[1] * a[1]),
    'log': (a) => math_.log(a[0]),
    'log2': (a) => math_.log(a[0]) / math_.ln2,
    'log10': (a) => math_.log(a[0]) / math_.ln10,
    'exp': (a) => math_.exp(a[0]),
    'random': (a) => _random.nextDouble(),
    'square': (a) => a[0] * a[0],
    'double': (a) => a[0] + a[0],
    'mean': (a) {
      final l = _asList(a[0]);
      return l.isEmpty ? 0.0 : l.fold<num>(0, (p, b) => p + b) / l.length;
    },
    'sum': (a) => _asList(a[0]).fold<num>(0, (p, b) => p + b),
    'dot': (a) {
      final x = _asList(a[0]), y = _asList(a[1]);
      num d = 0;
      for (var i = 0; i < math_.min(x.length, y.length); i++) {
        d += x[i] * y[i];
      }
      return d.toDouble();
    },
    'euclidean': (a) {
      final x = _asList(a[0]), y = _asList(a[1]);
      num d = 0;
      for (var i = 0; i < math_.min(x.length, y.length); i++) {
        d += (x[i] - y[i]) * (x[i] - y[i]);
      }
      return math_.sqrt(d);
    },
    'cosineSimilarity': (a) {
      final x = _asList(a[0]), y = _asList(a[1]);
      num dot = 0, na = 0, nb = 0;
      for (var i = 0; i < math_.min(x.length, y.length); i++) {
        dot += x[i] * y[i];
        na += x[i] * x[i];
        nb += y[i] * y[i];
      }
      return na != 0 && nb != 0 ? dot / math_.sqrt(na * nb) : 0.0;
    },
  },
  // `js`: JavaScript's own meaning, for code ported from JavaScript (the
  // native and JavaScript runtimes give the same results).
  'js': {
    'typeof': (a) => _jsTypeof(_arg(a, 0)),
    'truthy': (a) => _jsTruthy(_arg(a, 0)),
    'nullValue': (a) => <String, dynamic>{'__js': 'null'},
    'get': (a) => _jsGet(_arg(a, 0), _arg(a, 1)),
    'set': (a) => _jsSet(_arg(a, 0), _arg(a, 1), _arg(a, 2)),
    'isArray': (a) => _arg(a, 0) is List,
    'array': (a) => List<dynamic>.filled(_jsNum(_arg(a, 0)).toInt(), null, growable: true),
    'setLength': (a) {
      final xs = _arg(a, 0) as List;
      final n = _jsNum(_arg(a, 1)).toInt();
      if (n < xs.length) {
        xs.removeRange(n, xs.length);
      } else {
        while (xs.length < n) {
          xs.add(null);
        }
      }
      return _arg(a, 1);
    },
    'keys': (a) {
      final o = _arg(a, 0);
      if (o is Map) return <dynamic>[for (final k in o.keys) if (k != '__class') k.toString()];
      if (o is List) return <dynamic>[for (var i = 0; i < o.length; i++) '$i'];
      if (o is String) return <dynamic>[for (var i = 0; i < o.length; i++) '$i'];
      throw Exception('Object.keys needs an object');
    },
    'filter': (a) => _jsEach('filter', _arg(a, 0) as List, _arg(a, 1) as Function),
    'every': (a) => _jsEach('every', _arg(a, 0) as List, _arg(a, 1) as Function),
    'some': (a) => _jsEach('some', _arg(a, 0) as List, _arg(a, 1) as Function),
    'forEach': (a) => _jsEach('forEach', _arg(a, 0) as List, _arg(a, 1) as Function),
    'sort': (a) => _jsSort(_arg(a, 0) as List, _arg(a, 1)),
    'push': (a) {
      final xs = _arg(a, 0) as List;
      xs.addAll(a.skip(1));
      return xs.length.toDouble();
    },
    'indexOf': (a) => _jsIndexOf(_arg(a, 0), _arg(a, 1), _arg(a, 2)),
    'merge': (a) {
      final out = <String, dynamic>{};
      for (final p in (_arg(a, 0) as List?) ?? const []) {
        if (p == null || _isJsNull(p)) continue;
        if (p is Map) {
          p.forEach((k, v) {
            if (k != '__class') out['$k'] = v;
          });
        } else if (p is List) {
          for (var i = 0; i < p.length; i++) {
            out['$i'] = p[i];
          }
        } else if (p is String) {
          for (var i = 0; i < p.length; i++) {
            out['$i'] = p[i];
          }
        }
      }
      return out;
    },
    'hasKey': (a) {
      final o = _arg(a, 0);
      final k = _jsStr(_arg(a, 1));
      if (o is Map && !_isJsNull(o)) return k != '__class' && o.containsKey(k);
      if (o is List) return k == 'length' || (int.tryParse(k) != null && '${int.parse(k)}' == k && int.parse(k) >= 0 && int.parse(k) < o.length);
      throw Exception("TypeError: Cannot use 'in' operator to search for '$k' in ${_jsStr(o)}");
    },
    'iterate': (a) {
      final v = _arg(a, 0);
      if (v is List) return <dynamic>[...v];
      if (v is String) return <dynamic>[for (final r in v.runes) String.fromCharCode(r)];
      if (v is _JsCollection) return _jsCollectionList(v);
      throw Exception('TypeError: ${_jsStr(v)} is not iterable');
    },
    'collection': (a) => _jsCollection(_jsStr(_arg(a, 0)), _arg(a, 1)),
    'fromCharCode': (a) => String.fromCharCodes([for (final c in (_arg(a, 0) as List)) _jsNum(c).isFinite ? _jsNum(c).toInt() & 0xFFFF : 0]),
    'typedArray': (a) {
      final x = _arg(a, 0);
      if (x is num) return List<dynamic>.filled(x < 0 ? 0 : x.toInt(), 0.0, growable: true);
      if (x is List) return <dynamic>[for (final v in x) _jsNum(v)];
      return <dynamic>[];
    },
    'arrayFrom': (a) {
      final x = _arg(a, 0);
      final f = _arg(a, 1);
      final List<dynamic> items = x is List
          ? <dynamic>[...x]
          : x is String
              ? <dynamic>[for (final r in x.runes) String.fromCharCode(r)]
              : x is _JsCollection
                  ? _jsCollectionList(x)
                  : x is Map
                      ? List<dynamic>.generate(_jsNum(x['length']).isNaN ? 0 : _jsNum(x['length']).toInt(), (i) => x['$i'] ?? x[i.toDouble()])
                      : <dynamic>[];
      if (f == null) return items;
      return <dynamic>[for (var i = 0; i < items.length; i++) _jsInvoke(f, [items[i], i.toDouble()])];
    },
    'regex': (a) => <String, dynamic>{'__re': true, 'source': _jsStr(_arg(a, 0)), 'flags': _arg(a, 1) == null ? '' : _jsStr(_arg(a, 1)), 'lastIndex': 0.0, 'index': 0.0},
    'method': (a) => _jsMethod(_arg(a, 0), _jsStr(_arg(a, 1)), (_arg(a, 2) as List?) ?? const []),
    'lastIndexOf': (a) => _jsLastIndexOf(_arg(a, 0), _arg(a, 1), _arg(a, 2)),
    'extname': (a) {
      final s = _jsStr(_arg(a, 0)).replaceAll(RegExp(r'/+$'), '');
      final base = s.substring(s.lastIndexOf('/') + 1);
      final i = base.lastIndexOf('.');
      return i > 0 && base != '..' ? base.substring(i) : '';
    },
    'substr': (a) {
      final t = _jsStr(_arg(a, 0));
      final n = t.length;
      var s = _jsInt(_arg(a, 1));
      s = s < 0 ? (n + s).clamp(0, n) : s.clamp(0, n);
      final len = _arg(a, 2) == null ? n : _jsInt(_arg(a, 2)).clamp(0, n);
      final e = (s + len).clamp(0, n);
      return e <= s ? '' : t.substring(s, e);
    },
    'slice': (a) {
      final t = _arg(a, 0);
      final n = t is List ? t.length : _jsStr(t).length;
      int at(dynamic x, int d) {
        if (x == null) return d;
        final i = _jsInt(x);
        return i < 0 ? (n + i).clamp(0, n) : i.clamp(0, n);
      }
      final s = at(_arg(a, 1), 0);
      final e = at(_arg(a, 2), n);
      if (t is List) return <dynamic>[...t.sublist(s, e < s ? s : e)];
      return _jsStr(t).substring(s, e < s ? s : e);
    },
    'instanceOf': (a) => _arg(a, 0) is Map && (_arg(a, 0) as Map)['__class'] == _jsStr(_arg(a, 1)),
    'bit': (a) {
      final x = _jsInt32(_arg(a, 0));
      final y = _jsInt32(_arg(a, 2));
      switch (_jsStr(_arg(a, 1))) {
        case '|': return (x | y).toSigned(32).toDouble();
        case '&': return (x & y).toSigned(32).toDouble();
        case '^': return (x ^ y).toSigned(32).toDouble();
        case '<<': return (x << (y & 31)).toSigned(32).toDouble();
        case '>>': return (x.toSigned(32) >> (y & 31)).toDouble();
        case '>>>': return ((x & 0xFFFFFFFF) >> (y & 31)).toDouble();
      }
      throw Exception('no bit operator');
    },
    'nullish': (a) => _jsEmpty(_arg(a, 0)),
    'str': (a) => _jsStr(_arg(a, 0)),
    'toString': (a) {
      final v = _arg(a, 0);
      if (v is Map && !_isJsNull(v) && v['toString'] is Function) return _jsInvoke(v['toString'], const []);
      return _jsStr(v);
    },
    'number': (a) => _jsNum(_arg(a, 0)),
    'add': (a) {
      final (x, y) = (_arg(a, 0), _arg(a, 1));
      bool texty(dynamic v) => v is String || v is List || (v is Map && !_isJsNull(v));
      if (texty(x) || texty(y)) return _jsStr(x) + _jsStr(y);
      if (x is int && y is int) return x + y;
      return _jsNum(x) + _jsNum(y);
    },
    'div': (a) => _jsNum(_arg(a, 0)) / _jsNum(_arg(a, 1)),
    'sub': (a) => _jsNum(_arg(a, 0)) - _jsNum(_arg(a, 1)),
    'mul': (a) => _jsNum(_arg(a, 0)) * _jsNum(_arg(a, 1)),
    'compare': (a) {
      final (x, op, y) = (_arg(a, 0), _jsStr(_arg(a, 1)), _arg(a, 2));
      int? order;
      if (x is String && y is String) {
        order = _compareUnits(x, y);
      } else {
        final (p, q) = (_jsNum(x), _jsNum(y));
        order = (p.isNaN || q.isNaN) ? null : (p < q ? -1 : (p > q ? 1 : 0));
      }
      if (order == null) return false;
      switch (op) {
        case '<': return order < 0;
        case '>': return order > 0;
        case '<=': return order <= 0;
        case '>=': return order >= 0;
      }
      throw Exception('no comparison');
    },
    'mod': (a) => _jsNum(_arg(a, 0)).remainder(_jsNum(_arg(a, 1))),
    'parseFloat': (a) => _jsParseFloat(_jsStr(_arg(a, 0))),
    'isFinite': (a) => _jsNum(_arg(a, 0)).isFinite,
    'isNaN': (a) => _jsNum(_arg(a, 0)).isNaN,
    'round': (a) => (_jsNum(_arg(a, 0)) + 0.5).floorToDouble(),
    'exec': (a) {
      final flags = _jsStr(_arg(a, 1));
      final re = RegExp(_jsStr(_arg(a, 0)), caseSensitive: !flags.contains('i'), multiLine: flags.contains('m'), dotAll: flags.contains('s'), unicode: flags.contains('u') || flags.contains('v'));
      final m = re.firstMatch(_jsStr(_arg(a, 2)));
      if (m == null) return null;
      return <dynamic>[for (var i = 0; i <= m.groupCount; i++) m.group(i)];
    },
    'invoke': (a) => _jsInvoke(_arg(a, 0), (_arg(a, 1) as List?) ?? const []),
    'regexState': (a) => <String, dynamic>{'lastIndex': 0.0, 'index': 0.0},
    'execFrom': (a) {
      final state = _arg(a, 0) as Map;
      final flags = _jsStr(_arg(a, 2));
      final text = _jsStr(_arg(a, 3));
      final re = RegExp(_jsStr(_arg(a, 1)), caseSensitive: !flags.contains('i'), multiLine: flags.contains('m'), dotAll: flags.contains('s'), unicode: flags.contains('u') || flags.contains('v'));
      final last = _jsInt(state['lastIndex']);
      RegExpMatch? m;
      if (last >= 0 && last <= text.length) {
        if (flags.contains('y')) {
          final p = re.matchAsPrefix(text, last);
          m = p is RegExpMatch ? p : null;
        } else {
          final all = re.allMatches(text, last);
          m = all.isEmpty ? null : all.first;
        }
      }
      if (m == null) {
        state['lastIndex'] = 0.0;
        return null;
      }
      state['lastIndex'] = m.end.toDouble();
      state['index'] = m.start.toDouble();
      return <dynamic>[for (var i = 0; i <= m.groupCount; i++) m.group(i)];
    },
    'replace': (a) => _jsReplace(_jsStr(_arg(a, 0)), _jsStr(_arg(a, 1)), _jsStr(_arg(a, 2)), _jsStr(_arg(a, 3))),
    'toFixed': (a) {
      final x = _jsNum(_arg(a, 0));
      final d = _jsNum(_arg(a, 1));
      if (!x.isFinite || x.abs() >= 1e21) return _jsNumber(x);
      return (x == 0 ? 0.0 : x).toStringAsFixed(d.isNaN ? 0 : d.toInt());
    },
    'parseInt': (a) => _jsParseInt(_jsStr(_arg(a, 0)), _arg(a, 1)),
    'numberIsFinite': (a) => _arg(a, 0) is num && (_arg(a, 0) as num).isFinite,
    'numberIsNaN': (a) => _arg(a, 0) is num && (_arg(a, 0) as num).isNaN,
    'numberIsInteger': (a) => _arg(a, 0) is num && (_arg(a, 0) as num).isFinite && (_arg(a, 0) as num) == (_arg(a, 0) as num).truncateToDouble(),
    'trunc': (a) {
      final n = _jsNum(_arg(a, 0));
      return n.isFinite ? n.truncateToDouble() : n;
    },
    'sign': (a) {
      final n = _jsNum(_arg(a, 0));
      return n.isNaN ? n : (n > 0 ? 1.0 : (n < 0 ? -1.0 : n));
    },
    'builtInstanceOf': (a) {
      final v = _arg(a, 0);
      final name = _jsStr(_arg(a, 1));
      if (v == null || _isJsNull(v)) return false;
      switch (name) {
        case 'Array':
          return v is List;
        case 'Object':
          return v is Map || v is List || v is Function || v is _JsCollection || v is Exc;
        case 'Function':
          return v is Function;
        case 'Error':
          return v is Exc;
        case 'TypeError':
        case 'RangeError':
        case 'SyntaxError':
          return v is Exc && v.message.startsWith('$name:');
        case 'RegExp':
          return v is Map && v['__re'] == true;
        case 'Map':
          return v is _JsCollection && !v.isSet;
        case 'Set':
          return v is _JsCollection && v.isSet;
        default:
          return false;
      }
    },
    'ownFunction': (a) {
      final o = _arg(a, 0);
      return o is Map && !_isJsNull(o) && o[_jsStr(_arg(a, 1))] is Function;
    },
    'assign': (a) {
      final target = _arg(a, 0);
      for (final s in (_arg(a, 1) as List)) {
        if (s is Map && !_isJsNull(s)) {
          for (final e in s.entries) {
            if (e.key != '__class') _jsSet(target, e.key, e.value);
          }
        } else if (s is List) {
          for (var i = 0; i < s.length; i++) {
            _jsSet(target, '$i', s[i]);
          }
        }
      }
      return target;
    },
    'typeTag': (a) {
      final v = _arg(a, 0);
      final t = v == null
          ? 'Null'
          : v is bool
              ? 'Boolean'
              : v is num
                  ? 'Number'
                  : v is String
                      ? 'String'
                      : v is List
                          ? 'Array'
                          : v is Function
                              ? 'Function'
                              : v is _JsCollection
                                  ? (v.isSet ? 'Set' : 'Map')
                                  : v is Map && v['__re'] == true
                                      ? 'RegExp'
                                      : 'Object';
      return '[object $t]';
    },
    'reduce': (a) {
      final xs = _arg(a, 0);
      if (xs is! List) throw Exception('TypeError: ${_jsStr(xs)}.reduce is not a function');
      final f = _arg(a, 1) as Function;
      final start = _arg(a, 2) as List;
      final right = _arg(a, 3) == true;
      final items = List<dynamic>.of(xs);
      final order = [for (var i = 0; i < items.length; i++) right ? items.length - 1 - i : i];
      var k = 0;
      dynamic acc;
      if (start.isNotEmpty) {
        acc = start[0];
      } else {
        if (items.isEmpty) throw Exception('TypeError: Reduce of empty array with no initial value');
        acc = items[order[0]];
        k = 1;
      }
      for (; k < order.length; k++) {
        acc = f(acc, items[order[k]], order[k].toDouble(), xs);
      }
      return acc;
    },
    'join': (a) => (_arg(a, 0) as List).map((x) => _jsEmpty(x) ? '' : _jsStr(x)).join(_arg(a, 1) == null ? ',' : _jsStr(_arg(a, 1))),
    'split': (a) {
      final (t, sep) = (_jsStr(_arg(a, 0)), _jsStr(_arg(a, 1)));
      return <dynamic>[...(sep.isEmpty ? t.split('') : t.split(sep))];
    },
    'charCodeAt': (a) {
      final t = _jsStr(_arg(a, 0));
      final n = _jsNum(_arg(a, 1));
      final i = n.isNaN ? 0 : n.truncate();
      return i < 0 || i >= t.length ? double.nan : t.codeUnitAt(i).toDouble();
    },
    'substring': (a) {
      final t = _jsStr(_arg(a, 0));
      int clamp(dynamic x, int d) {
        if (x == null) return d;
        final n = _jsNum(x);
        return n.isNaN ? 0 : n.truncate().clamp(0, t.length).toInt();
      }
      var (s, e) = (clamp(_arg(a, 1), 0), clamp(_arg(a, 2), t.length));
      if (s > e) (s, e) = (e, s);
      return t.substring(s, e);
    },
    'search': (a) {
      final f = _jsStr(_arg(a, 2));
      final re = RegExp(_jsStr(_arg(a, 1)), caseSensitive: !f.contains('i'), multiLine: f.contains('m'), dotAll: f.contains('s'), unicode: f.contains('u') || f.contains('v'));
      return (re.firstMatch(_jsStr(_arg(a, 0)))?.start ?? -1).toDouble();
    },
    'map': (a) {
      final xs = _arg(a, 0) as List;
      final f = _arg(a, 1) as Function;
      return <dynamic>[for (var i = 0; i < xs.length; i++) f(xs[i], i, xs)];
    },
  },
  'json': {
    'buildArray': (a) => <dynamic>[...a],
    'free': (a) => null,
    'parse': (a) => jsonParse(a[0]),
    'stringify': (a) => jsonStringify(a[0]),
    'get': (a) {
      dynamic o = a[0] is String ? jsonParse(a[0]) : a[0];
      final k = a[1];
      final path = k is String && k.contains('.') ? k.split('.') : [k];
      for (final p in path) {
        if (o is Map && o.containsKey(p)) {
          o = o[p];
        } else if (o is List && int.tryParse('$p') != null && int.parse('$p') < o.length) {
          o = o[int.parse('$p')];
        } else {
          return null;
        }
      }
      return o;
    },
    'buildObject': (a) => <String, dynamic>{for (var i = 0; i + 1 < a.length; i += 2) '${a[i]}': a[i + 1]},
    'buildMessage': (a) => <String, dynamic>{'role': a[0], 'content': a[1]},
  },
  'set': {
    'create': (a) => <dynamic>{},
    'add': (a) {
      (a[0] as Set).add(a[1]);
      return null;
    },
    'has': (a) => (a[0] as Set).contains(a[1]),
    'delete': (a) => (a[0] as Set).remove(a[1]),
    'values': (a) => <dynamic>[...(a[0] as Set)],
    'length': (a) => (a[0] as Set).length,
    'clear': (a) {
      (a[0] as Set).clear();
      return null;
    },
    'free': (a) => null,
    'union': (a) => <dynamic>{...(a[0] as Set), ...(a[1] as Set)},
    'intersection': (a) => (a[0] as Set).intersection(a[1] as Set),
    'difference': (a) => (a[0] as Set).difference(a[1] as Set),
    'subset': (a) => (a[0] as Set).every((x) => (a[1] as Set).contains(x)),
  },
  // dict: values are handles (strings), as on the other targets.
  'dict': {
    'create': (a) {
      final h = 'dict_${++_dictCount}';
      _dicts[h] = <dynamic, dynamic>{};
      return h;
    },
    'set': (a) {
      _dictOf(a[0])[a[1]] = a[2];
      return null;
    },
    'get': (a) => _dictOf(a[0])[a[1]],
    'has': (a) => _dictOf(a[0]).containsKey(a[1]),
    'delete': (a) {
      final d = _dictOf(a[0]);
      final had = d.containsKey(a[1]);
      d.remove(a[1]);
      return had;
    },
    'keys': (a) => <dynamic>[..._dictOf(a[0]).keys],
    'values': (a) => <dynamic>[..._dictOf(a[0]).values],
    'length': (a) => _dictOf(a[0]).length,
    'clear': (a) {
      _dictOf(a[0]).clear();
      return null;
    },
    'free': (a) {
      _dicts.remove(a[0]);
      return null;
    },
  },
  'share': {
    'file': (a) {
      var n = '${a[0]}'.split(RegExp(r'[/\\]')).last.trim().replaceFirst(RegExp(r'^\.+'), '');
      if (n.isEmpty) n = 'file';
      return shareFile(n, _bytesOf(a[1]));
    },
  },
  'clipboard': {
    'copy': (a) => copyText(show(a[0])),
    'copyPicture': (a) {
      final png = _bytesOf(a[0]);
      if (png.length < 8 || png[0] != 0x89 || png[1] != 0x50) return false;
      return copyPicture(png);
    },
  },
  'storage': {
    'get': (a) => _store['${a[0]}'],
    'set': (a) {
      final k = '${a[0]}', v = show(a[1]);
      _store[k] = v;
      storagePut(k, v, _store);
      return null;
    },
    'remove': (a) {
      final k = '${a[0]}';
      if (_store.remove(k) != null) storagePut(k, null, _store);
      return null;
    },
    'has': (a) => _store.containsKey('${a[0]}'),
    'keys': (a) => _store.keys.toList()..sort(),
    'clear': (a) {
      for (final k in _store.keys.toList()) {
        _store.remove(k);
        storagePut(k, null, _store);
      }
      return null;
    },
  },
  // Run another program: {code, out, err}; code -1 when it couldn't start
  // or took longer than its time limit (seconds).
  'process': {
    'run': (a) {
      final cmd = '${a[0]}';
      final args = [for (final x in (a.length > 1 && a[1] is List ? a[1] as List : const [])) x is String ? x : show(x)];
      final input = a.length > 2 && a[2] is String ? a[2] as String : null;
      final secs = a.length > 3 && a[3] is num && (a[3] as num) > 0 ? a[3] as num : 0;
      return _runProgram(cmd, args, input, secs);
    },
  },
  'env': {
    'get': (a) => _env.containsKey(a[0]) ? _env[a[0]] : io.Platform.environment[a[0]],
    'has': (a) => _env.containsKey(a[0]) || io.Platform.environment.containsKey(a[0]),
    'set': (a) {
      _env['${a[0]}'] = show(a[1]);
      return null;
    },
    // `elysium run file -- a b` passes them in ELYSIUM_ARGS.
    'args': (a) => _envArgs(),
    'flags': (a) => envFlags([for (final x in _envArgs()) '$x'], [for (final x in (_arg(a, 0) as List?) ?? const []) '$x']),
  },
  'exception': {
    'create': (a) => createException(_arg(a, 0)),
    'message': (a) => a[0] is Exc ? (a[0] as Exc).message : messageOf(a[0]),
    'stackTrace': (a) => a[0] is Exc ? (a[0] as Exc).stack : '',
    'print': (a) {
      writeErr('Exception: ${a[0] == null ? 'nil' : (a[0] is Exc ? (a[0] as Exc).message : messageOf(a[0]))}\n');
      return null;
    },
  },
  'unique': {
    'create': (a) => Unique(++_uniqueCount, _arg(a, 0)),
    'create_nil': (a) => Unique(++_uniqueCount, null),
    'description': (a) => (a[0] as Unique).description,
    'toString': (a) => show(a[0]),
    'equals': (a) => identical(a[0], a[1]),
  },
  'auth': _auth,
  'transport': {
    'get': (a) => _httpSync('GET', a[0], null, _arg(a, 1)),
    'post': (a) => _httpSync('POST', a[0], _arg(a, 1), _arg(a, 2)),
    'put': (a) => _httpSync('PUT', a[0], _arg(a, 1), _arg(a, 2)),
    'delete': (a) => _httpSync('DELETE', a[0], null, _arg(a, 1)),
    'patch': (a) => _httpSync('PATCH', a[0], _arg(a, 1), _arg(a, 2)),
  },
  'http': {
    'request': (a) => _httpSync('${a[0]}'.toUpperCase(), a[1], _arg(a, 2), _arg(a, 3)),
    'get': (a) => _httpSync('GET', a[0], null, _arg(a, 1)),
    'post': (a) => _httpSync('POST', a[0], _arg(a, 1), _arg(a, 2)),
  },
  'server': _server,
  'gpio': _gpio,
  'i2c': _i2c,
  'mqtt': _mqtt,
  'tcp': _tcp,
  'timer': _timer,
  'nav': _nav,
  'sqlite': _sqliteMod,
  'spi': _spi,
  'bits': _bits,
  // A computer is on its own network already; an ESP32 joins one (--target arduino).
  'wifi': {'connect': (a) => true, 'connected': (a) => true},
  'worker': _worker,
  'webworker': _worker,
  'game': _headlessGame,
  'screen': {
    'width': (a) => screenSize().$1,
    // Flutter draws the 3D a triangle at a time: no per-pixel effects.
    'gpu': (a) => false,
    'height': (a) => screenSize().$2,
    'size': (a) {
      final w = screenSize().$1;
      return w <= 0 ? 'none' : w < 600 ? 'phone' : w < 1024 ? 'tablet' : 'desktop';
    },
    'orientation': (a) {
      final (w, h) = screenSize();
      return w <= 0 ? 'none' : w > h ? 'landscape' : 'portrait';
    },
    'safeArea': (a) {
      final s = screenShape()['safe'] as Map? ?? const {};
      double side(String k) => (s[k] as num?)?.toDouble() ?? 0.0;
      return {'top': side('top'), 'bottom': side('bottom'), 'left': side('left'), 'right': side('right')};
    },
    'keyboardHeight': (a) => (screenShape()['keyboard'] as num?)?.toDouble() ?? 0.0,
    // A Flutter app is an installed app.
    'installed': (a) => true,
    'fold': (a) {
      final f = screenShape()['fold'] as Map? ?? const {};
      final hinges = [
        for (final h in (f['hinges'] as List? ?? const []))
          {for (final k in const ['x', 'y', 'w', 'h']) k: ((h as Map)[k] as num?)?.toDouble() ?? 0.0}
      ];
      final state = f['state'];
      return {
        'state': const ['flat', 'half', 'closed'].contains(state) ? state : 'none',
        'angle': (f['angle'] as num?)?.toDouble(),
        'panels': f['panels'] is int && (f['panels'] as int) > 0 ? f['panels'] : hinges.length + 1,
        'hinges': hinges,
      };
    },
    'flat': (a) => [for (final x in _list(a[0])) ...(x is List ? x : x == null ? const [] : [x])],
    'each': (a) => [
          for (final x in _list(a[0]))
            ...(() {
              final r = (a[1] as Function)(x);
              return r is List ? r : [r];
            })()
        ],
  },
  'parent': {
    'send': (a) => _parentCall('send', a),
    'tryReceive': (a) => _parentCall('tryReceive', a),
  },
};

// `game` (decision 26) without a screen: input reads as idle and drawing does
// nothing, so game logic is tested with specs. Flutter apps put the real one
// in place (`dart_ui.dart`).
final Map<String, dynamic Function(List<dynamic>)> _headlessGame = {
  'run': (a) => panic('a game needs a screen: run it with --target ios, android or flutter'),
  for (final n in ['clear', 'rect', 'circle', 'line', 'text', 'tone', 'image', 'sprite', 'sound', 'video', 'inspect']) n: (a) => null,
  'videoDone': (a) => false,
  for (final n in ['keyDown', 'keyPressed', 'mouseDown', 'mousePressed', 'mouseButton', 'mouseButtonPressed', 'padPressed']) n: (a) => false,
  for (final n in ['keysDown', 'keysPressed', 'drops']) n: (a) => <dynamic>[],
  'filesOver': (a) => 0,
  'loaded': (a) => false,
  'preload': (a) => null,
  for (final n in ['frame', 'pads']) n: (a) => 0,
  'padName': (a) => '',
  for (final n in ['padButton', 'padAxis']) n: (a) => 0.0,
  for (final n in ['mouseX', 'mouseY', 'wheel', 'touchX', 'touchY', 'width', 'height', 'time', 'videoTime']) n: (a) => 0.0,
  'touches': (a) => 0,
  'gpu': (a) => false,
  'cursor': (a) => null,
  'minSize': (a) => null,
  'font': (a) => null,
  // Without a screen there's no picture to give.
  'snapshot': (a) => null,
  // Without a screen: 0.6 of the size a letter (Flutter measures the font).
  'textWidth': (a) => show(a[0]).runes.length * (a[1] as num).toDouble() * 0.6,
  'scale': (a) => 1.0,
  for (final n in scene3dNames) n: (a) => null,
  ...gameUi,
};

// ---------- 3D (decision 35) ----------
// The same sums as the native runtime (elysium-rt/src/game3d.rs): each shape
// is lit flat and put through the camera here. Flutter's canvas has no depth
// buffer, so a frame's triangles are drawn far to near.

const scene3dNames = ['viewport', 'camera', 'light', 'addLight', 'lamp', 'spot', 'shadows', 'shadowArea', 'fog', 'occlusion', 'bounce', 'skyLight', 'antialias', 'decal', 'filtering', 'grade', 'volumetric', 'probe', 'sky', 'bloom', 'tonemap', 'exposure', 'pose', 'animations', 'material', 'cube', 'box', 'sphere', 'plane', 'model', 'mesh', 'push', 'pop', 'translate', 'rotate', 'scaleBy'];

/// A triangle on the screen: its corners (x, y, x, y, x, y), how far it is
/// (0 near to 1 far), its lit colour (0–1; twelve numbers, a colour for each
/// corner, on a rounded shape), and the picture on it with each corner's
/// place there (u, v, u, v, u, v from 0 to 1), if it has one.
class Tri3 {
  final List<double> pts;
  final double depth;
  final List<double> rgba;
  final String? image;
  final List<double> uv;
  Tri3(this.pts, this.depth, this.rgba, [this.image, this.uv = const []]);
}

/// A point in 3D: x, y, z.
typedef P3 = List<double>;

/// A triangle in 3D: its corners and where each is on the picture.
class Face3 {
  final List<P3> p;
  final List<List<double>> uv;

  /// The surface's direction at each corner, on a rounded shape.
  final List<P3>? n;
  const Face3(this.p, this.uv, [this.n]);
}

/// One part of a model: its triangles, its own colour (0–1), and its
/// picture: a file in the assets, or `key` for bytes inside the model.
class Part3 {
  final List<Face3> tris;
  final List<double> rgba;
  final String? file;
  final String? key;
  final Uint8List? bytes;
  const Part3(this.tris, this.rgba, {this.file, this.key, this.bytes});
}

/// A model's buffer or picture file that hasn't loaded yet.
class _Pending implements Exception {}

const _ident = [
  [1.0, 0.0, 0.0, 0.0],
  [0.0, 1.0, 0.0, 0.0],
  [0.0, 0.0, 1.0, 0.0],
  [0.0, 0.0, 0.0, 1.0],
];

List<List<double>> _mul4(List<List<double>> a, List<List<double>> b) => [
      for (var r = 0; r < 4; r++) [for (var c = 0; c < 4; c++) a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c] + a[r][3] * b[3][c]]
    ];

/// glTF as read, posed by GltfModel.pose (the same sums as gltf.rs).
class GltfNode {
  final List<List<double>>? matrix;
  final List<double> t, r, s;
  final List<int> children;
  final int? mesh, skin;
  /// Its morph targets' weights, over the mesh's own.
  final List<double>? weights;
  const GltfNode(this.matrix, this.t, this.r, this.s, this.children, this.mesh, this.skin, [this.weights]);
}

class GltfPrim {
  final List<double> pos;
  final List<double>? normals, uv, joints, weights;
  final List<int> order;
  final List<double> rgba;
  final String? file, key;
  final Uint8List? bytes;
  /// Morph targets: how far each corner moves (and its direction turns) at weight 1.
  final List<(List<double>, List<double>?)> targets;
  const GltfPrim(this.pos, this.normals, this.uv, this.joints, this.weights, this.order, this.rgba, this.file, this.key, this.bytes, [this.targets = const []]);
}

class GltfSkin {
  final List<int> joints;
  final List<List<List<double>>> inverse;
  const GltfSkin(this.joints, this.inverse);
}

class GltfChannel {
  final int node;
  final String path, interp;
  final List<double> times, values;
  const GltfChannel(this.node, this.path, this.times, this.values, this.interp);

  /// The value at t seconds: w numbers (4 for a rotation).
  List<double>? sample(double t, int w) {
    final n = times.length, cubic = interp == 'CUBICSPLINE', per = cubic ? 3 * w : w;
    if (n == 0 || values.length < n * per) return null;
    List<double> value(int k) => values.sublist(k * per + (cubic ? w : 0), k * per + (cubic ? w : 0) + w);
    if (t <= times[0]) return value(0);
    if (t >= times[n - 1]) return value(n - 1);
    var k = 0;
    while (k < n - 2 && times[k + 1] <= t) {
      k++;
    }
    final t0 = times[k], dt = math_.max(1e-6, times[k + 1] - t0), u = ((t - t0) / dt).clamp(0.0, 1.0);
    final a = value(k);
    var b = value(k + 1);
    List<double> out;
    if (interp == 'STEP') {
      out = a;
    } else if (cubic) {
      final ot = values.sublist(k * per + 2 * w, k * per + 3 * w), it = values.sublist((k + 1) * per, (k + 1) * per + w), u2 = u * u, u3 = u2 * u;
      out = [for (var i = 0; i < w; i++) (2 * u3 - 3 * u2 + 1) * a[i] + (u3 - 2 * u2 + u) * dt * ot[i] + (-2 * u3 + 3 * u2) * b[i] + (u3 - u2) * dt * it[i]];
    } else if (path == 'rotation') {
      // Rotations: the shorter way round, at an even speed.
      var d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
      if (d < 0) {
        d = -d;
        b = [for (final x in b) -x];
      }
      if (d > 0.9995) {
        out = [for (var i = 0; i < 4; i++) a[i] + (b[i] - a[i]) * u];
      } else {
        final th = math_.acos(d), sa = math_.sin((1 - u) * th) / math_.sin(th), sb = math_.sin(u * th) / math_.sin(th);
        out = [for (var i = 0; i < 4; i++) a[i] * sa + b[i] * sb];
      }
    } else {
      out = [for (var i = 0; i < w; i++) a[i] + (b[i] - a[i]) * u];
    }
    if (path == 'rotation') {
      final l = math_.sqrt(out.fold(0.0, (s, x) => s + x * x));
      if (l > 0) out = [for (final x in out) x / l];
    }
    return out;
  }
}

class GltfAnimation {
  final String name;
  final List<GltfChannel> channels;
  final double length;
  const GltfAnimation(this.name, this.channels, this.length);
}

class GltfModel {
  final List<GltfNode> nodes;
  final List<int> roots;
  final List<List<GltfPrim>> meshes;
  final List<GltfSkin> skins;
  final List<GltfAnimation> animations;
  /// Each mesh's morph target weights.
  final List<List<double>> meshWeights;
  const GltfModel(this.nodes, this.roots, this.meshes, this.skins, this.animations, [this.meshWeights = const []]);

  /// The number of the animation `which` names (its name, or its number).
  int? animation(String which) {
    final k = animations.indexWhere((a) => a.name == which);
    if (k >= 0) return k;
    final i = int.tryParse(which);
    return i != null && i >= 0 && i < animations.length ? i : null;
  }

  /// Its parts: at rest, or `seconds` into animation `which` (round and round).
  List<Part3> pose([int? which, double seconds = 0]) {
    final ms = [for (final n in nodes) n.matrix];
    final ts = [for (final n in nodes) n.t], rs = [for (final n in nodes) n.r], ss = [for (final n in nodes) n.s];
    // Each node's morph target weights: animated, its own, or its mesh's.
    final morph = [for (final n in nodes) n.weights ?? (n.mesh != null && n.mesh! < meshWeights.length ? meshWeights[n.mesh!] : const <double>[])];
    if (which != null && which < animations.length) {
      final anim = animations[which];
      final t = anim.length > 0 ? seconds % anim.length : 0.0;
      for (final ch in anim.channels) {
        if (ch.node >= nodes.length) continue;
        if (ch.path == 'weights') {
          final m = nodes[ch.node].mesh;
          final w = m != null && m < meshes.length ? meshes[m].fold(0, (int most, p) => math_.max(most, p.targets.length)) : 0;
          final v = w > 0 ? ch.sample(t, w) : null;
          if (v != null) morph[ch.node] = v;
          continue;
        }
        // An animated node is moved by its parts, not a matrix.
        ms[ch.node] = null;
        final v = ch.sample(t, ch.path == 'rotation' ? 4 : 3);
        if (v == null) continue;
        if (ch.path == 'translation') ts[ch.node] = v;
        if (ch.path == 'rotation') rs[ch.node] = v;
        if (ch.path == 'scale') ss[ch.node] = v;
      }
    }
    List<List<double>> trs(int i) {
      final t = ts[i], r = rs[i], s = ss[i], x = r[0], y = r[1], z = r[2], w = r[3];
      final rot = [
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
      ];
      return [
        for (var k = 0; k < 3; k++) [rot[k][0] * s[0], rot[k][1] * s[1], rot[k][2] * s[2], t[k]],
        [0.0, 0.0, 0.0, 1.0],
      ];
    }

    final world = List<List<List<double>>?>.filled(nodes.length, null);
    final order = <int>[];
    final walk = <(int, List<List<double>>)>[for (final r in roots) (r, _ident)];
    for (var seen = 0; walk.isNotEmpty && seen < 100000; seen++) {
      final (ni, parent) = walk.removeLast();
      if (ni >= nodes.length) break;
      final here = _mul4(parent, ms[ni] ?? trs(ni));
      world[ni] = here;
      order.add(ni);
      for (final c in nodes[ni].children) {
        walk.add((c, here));
      }
    }
    final parts = <Part3>[];
    for (final ni in order) {
      final node = nodes[ni];
      if (node.mesh == null || node.mesh! >= meshes.length) continue;
      final place = world[ni] ?? _ident;
      final sk = node.skin != null && node.skin! < skins.length ? skins[node.skin!] : null;
      // A skinned mesh follows its joints (its own node's place doesn't count).
      final js = sk == null ? null : [for (var k = 0; k < sk.joints.length; k++) _mul4((sk.joints[k] < world.length ? world[sk.joints[k]] : null) ?? _ident, sk.inverse[k])];
      for (final base in meshes[node.mesh!]) {
        // The corners (and directions) moved by the morph targets.
        var prim = base;
        if (base.targets.isNotEmpty) {
          final pos = [...base.pos], nrm = base.normals == null ? null : [...base.normals!];
          for (var k = 0; k < base.targets.length && k < morph[ni].length; k++) {
            final w = morph[ni][k];
            if (w == 0) continue;
            final (moves, turns) = base.targets[k];
            for (var i = 0; i < pos.length; i++) {
              pos[i] += w * moves[i];
            }
            if (nrm != null && turns != null) {
              for (var i = 0; i < nrm.length; i++) {
                nrm[i] += w * turns[i];
              }
            }
          }
          prim = GltfPrim(pos, nrm, base.uv, base.joints, base.weights, base.order, base.rgba, base.file, base.key, base.bytes);
        }
        final corners = prim.pos.length ~/ 3;
        final mats = <List<List<double>>>[];
        for (var i = 0; i < corners; i++) {
          if (js == null || prim.joints == null || prim.weights == null) {
            mats.add(place);
            continue;
          }
          final m = [for (var r = 0; r < 4; r++) [0.0, 0.0, 0.0, 0.0]];
          var total = 0.0;
          for (var k = 0; k < 4; k++) {
            final w = prim.weights![i * 4 + k], j = prim.joints![i * 4 + k].toInt();
            if (w == 0 || j >= js.length) continue;
            total += w;
            for (var r = 0; r < 4; r++) {
              for (var c = 0; c < 4; c++) {
                m[r][c] += js[j][r][c] * w;
              }
            }
          }
          mats.add(total == 0 ? place : m);
        }
        P3 p(int i) {
          final m = mats[i], q = [prim.pos[i * 3], prim.pos[i * 3 + 1], prim.pos[i * 3 + 2]];
          return [for (var r = 0; r < 3; r++) m[r][0] * q[0] + m[r][1] * q[1] + m[r][2] * q[2] + m[r][3]];
        }

        // A direction turns with its corner, but doesn't move.
        P3 d(int i) {
          final m = mats[i], ns = prim.normals!;
          return Scene3D._norm([for (var r = 0; r < 3; r++) m[r][0] * ns[i * 3] + m[r][1] * ns[i * 3 + 1] + m[r][2] * ns[i * 3 + 2]]);
        }

        List<double> q(int i) => prim.uv != null && prim.uv!.length >= i * 2 + 2 ? [prim.uv![i * 2], prim.uv![i * 2 + 1]] : const [0.0, 0.0];
        final tris = <Face3>[];
        for (var k = 0; k + 2 < prim.order.length; k += 3) {
          final t = [prim.order[k], prim.order[k + 1], prim.order[k + 2]];
          if (t.any((i) => i >= corners)) continue;
          tris.add(Face3([for (final i in t) p(i)], [for (final i in t) q(i)], prim.normals != null ? [for (final i in t) d(i)] : null));
        }
        parts.add(Part3(tris, prim.rgba, file: prim.file, key: prim.key, bytes: prim.bytes));
      }
    }
    return parts;
  }
}

/// Whether `name` is a glTF model.
bool isGltf(String name) => RegExp(r'\.(gltf|glb)$', caseSensitive: false).hasMatch(name);

/// Whether a colour argument names a picture (`"crate.png"`).
bool isPicture(dynamic c) => c is String && RegExp(r'\.(png|jpe?g|bmp|gif|webp)$', caseSensitive: false).hasMatch(c);

class _Plane3 {
  final P3 at;
  final List<double> half, c;
  final String? image;
  final int g;
  // How many times its picture goes across and along it, and its surface.
  final List<double> rk;
  final (double, double) surface;
  _Plane3(this.at, this.half, this.c, this.image, this.g, this.rk, this.surface);
}

/// A material (game.material): a colour (0–1) or a picture, how often the
/// picture repeats in metres (0: once), roughness and metalness.
class Mat3 {
  final List<double> rgba;
  final String? picture;
  final double repeat, roughness, metalness;
  // Light of its own, in red, green and blue (a share of full light).
  final List<double> emissive;
  Mat3(this.rgba, this.picture, this.repeat, this.roughness, this.metalness, this.emissive);
}

/// How many times a picture goes across `len` metres (game3d.rs's times).
double _times(double len, double repeat) => repeat > 0 ? len / repeat : 1.0;

/// One shape's triangles, and a ball around them (game3d.rs's Blocker).
class _Blocker {
  final List<List<P3>> tris;
  late final P3 centre;
  late final double radius;
  _Blocker(this.tris) {
    final pts = [for (final t in tris) ...t];
    centre = [for (var k = 0; k < 3; k++) (pts.map((p) => p[k]).reduce(math_.min) + pts.map((p) => p[k]).reduce(math_.max)) / 2];
    radius = math_.sqrt(pts.map((p) => Scene3D._dot(Scene3D._sub(p, centre), Scene3D._sub(p, centre))).reduce(math_.max)) + 1e-3;
  }
}

/// How much of a lamp's light goes towards `l` (the way to it): all for a
/// lamp (no aim); for a spot, all in its cone, fading over its outer part.
double _cone(List<double>? aim, P3 l) {
  if (aim == null) return 1.0;
  final t = ((-(aim[0] * l[0] + aim[1] * l[1] + aim[2] * l[2]) - aim[3]) / math_.max(1e-4, (1 - aim[3]) * 0.3)).clamp(0.0, 1.0);
  return t * t * (3 - 2 * t);
}

/// Which of the other lights, then the lamps, reach each corner of a
/// plane's pieces (game3d.rs's Vis).
class Vis3 {
  final double left, near, w, d;
  final int g;
  final List<double> seen;
  Vis3(this.left, this.near, this.w, this.d, this.g, this.seen);

  /// How much of light `k` reaches `at`: its piece's corners, blended.
  double at(P3 at, int k) {
    final corner = (g + 1) * (g + 1);
    if (seen.length < (k + 1) * corner) return 1;
    final u = ((at[0] - left) / w * g).clamp(0.0, g.toDouble()), v = ((near - at[2]) / d * g).clamp(0.0, g.toDouble());
    final i = math_.min(g - 1, u.floor()), j = math_.min(g - 1, v.floor()), fu = u - i, fv = v - j;
    double c(int a, int b) => seen[k * corner + a * (g + 1) + b];
    return c(i, j) * (1 - fu) * (1 - fv) + c(i + 1, j) * fu * (1 - fv) + c(i + 1, j + 1) * fu * fv + c(i, j + 1) * (1 - fu) * fv;
  }
}

/// How the ground is lit where shadows fall (game3d.rs's Ground).
class Ground3 {
  final bool main;
  final Vis3? vis;
  const Ground3(this.main, this.vis);
}

/// The pieces a side a plane's shadows are worked out in (game3d.rs's shadow_grid).
int _shadowGrid(int g) => g.clamp(1, 8);

class Scene3D {
  P3 eye = [0, 2, 6], look = [0, 0, 0], light = _norm([0.5, 1, 0.3]);
  double fov = 60, ambient = 0.35;
  // More lights (game.addLight): a direction and a strength; soft shadows.
  List<(P3, double, P3)> lights = [];
  // The main light's colour (white unless game.light gives one).
  P3 tint = [1, 1, 1];
  // Lamps (game.lamp): a point, how far it reaches, a colour; soft shadows.
  // A spot's aim and the cosine of half its cone (a lamp has none).
  List<(P3, double, P3, List<double>?)> lamps = [];
  // Materials by name, and the sky (the clear colour) smooth surfaces reflect.
  final Map<String, Mat3> materials = {};
  P3 sky = [0.6, 0.75, 0.9];
  // The surface of what emit draws: roughness and metalness.
  (double, double) _surface = (1, 0);
  // Its light of its own (a material's "emissive").
  List<double> _glow = const [0, 0, 0];
  List<Tri3> pending = [];
  // Shadows (game.shadows), the same sums as game3d.rs: this frame's planes
  // and the triangles that face the light, cast at the end of the frame.
  bool shadows = false;
  // Fog (game.fog): its colour (0-1), and where it starts and ends.
  (List<double>, double, double)? fog;
  // The sky's and the ground's light (game.skyLight), and its strength.
  (List<double>, List<double>, double)? skyLight;
  List<_Plane3> _planes = [];
  List<List<P3>> _casters = [];
  // Every triangle, to block the other lights and lamps (when there are any).
  List<_Blocker> _blockers = [];
  double _w = 0, _h = 0;
  /// Where 3D goes (`game.viewport`): x, y, w, h in game pixels, or null for all of the game.
  List<double>? viewport;

  static P3 _norm(P3 a) {
    final l = math_.sqrt(a[0] * a[0] + a[1] * a[1] + a[2] * a[2]);
    return l == 0 ? [0, 1, 0] : [a[0] / l, a[1] / l, a[2] / l];
  }

  static P3 _sub(P3 a, P3 b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
  static P3 _cross(P3 a, P3 b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  static double _dot(P3 a, P3 b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];

  List<List<double>> _matrix(double w, double h) {
    final f = _norm(_sub(look, eye));
    final P3 up = f[0].abs() < 1e-4 && f[2].abs() < 1e-4 ? [0, 0, -1] : [0, 1, 0];
    final s = _norm(_cross(f, up)), u = _cross(s, f);
    final view = [
      [s[0], s[1], s[2], -_dot(s, eye)],
      [u[0], u[1], u[2], -_dot(u, eye)],
      [-f[0], -f[1], -f[2], _dot(f, eye)],
      [0.0, 0.0, 0.0, 1.0],
    ];
    const near = 0.1, far = 1000.0;
    final vp = viewport;
    final t = 1 / math_.tan(fov * math_.pi / 180 / 2), aspect = vp != null ? vp[2] / vp[3] : h > 0 ? w / h : 1.0;
    final proj = [
      [t / aspect, 0.0, 0.0, 0.0],
      [0.0, t, 0.0, 0.0],
      [0.0, 0.0, far / (near - far), near * far / (near - far)],
      [0.0, 0.0, -1.0, 0.0],
    ];
    final m = [
      for (var r = 0; r < 4; r++) [for (var c = 0; c < 4; c++) proj[r][0] * view[0][c] + proj[r][1] * view[1][c] + proj[r][2] * view[2][c] + proj[r][3] * view[3][c]]
    ];
    // In a viewport: clip space moved and scaled onto that part of the screen (as game3d.rs).
    if (vp != null && w > 0 && h > 0) {
      final sx = vp[2] / w, tx = (2 * vp[0] + vp[2]) / w - 1, sy = vp[3] / h, ty = 1 - (2 * vp[1] + vp[3]) / h;
      final r0 = [for (var k = 0; k < 4; k++) sx * m[0][k] + tx * m[3][k]];
      final r1 = [for (var k = 0; k < 4; k++) sy * m[1][k] + ty * m[3][k]];
      m[0] = r0;
      m[1] = r1;
    }
    return m;
  }

  /// A closed shape gives its middle: faces turned away from the eye are left out.
  /// `ground`: lit as the ground under shadows (see shine); `key`: where the
  /// triangles go in the far-to-near order (a shadow's, just after its
  /// piece of the plane).
  void emit(List<Face3> tris, List<double> c, String? image, double w, double h, [P3? mid, Ground3? ground, double? key]) {
    _w = w;
    _h = h;
    final m = _matrix(w, h);
    // Faces are drawn far to near, whole (there's no depth buffer here): a
    // closed shape's big faces are cut into pieces under a metre and a half,
    // so a roof drawn over a wall's top sorts in front of it everywhere.
    if (mid != null) tris = _pieces(tris);
    for (final face in tris) {
      final t = face.p;
      final n = _norm(_cross(_sub(t[1], t[0]), _sub(t[2], t[0])));
      // A closed shape's face: which way is out of it (lit only from outside).
      P3? outward;
      if (mid != null) {
        final centre = [for (var k = 0; k < 3; k++) (t[0][k] + t[1][k] + t[2][k]) / 3];
        outward = _dot(n, _sub(centre, mid)) < 0 ? [-n[0], -n[1], -n[2]] : n;
        if (_dot(outward, _sub(eye, centre)) <= 0) continue;
      }
      // Each light in its colour by how squarely it falls, up to full, in
      // red, green and blue (game3d.rs's sums).
      // A lamp's light at `at` fades with the square of the way to its reach.
      // On the ground: without the main light inside its shadow, and only
      // as much of each other light (and lamp) as reaches the corner.
      List<double> shine(P3 d, bool flat, P3 at) {
        double by(P3 l) => flat ? _dot(d, l).abs() : math_.max(0.0, _dot(d, l));
        double reaches(int k) => ground?.vis?.at(at, k) ?? 1.0;
        final main = ground != null && !ground.main ? 0.0 : by(light);
        final near = [
          for (var k = 0; k < lamps.length; k++)
            (() {
              final (p, reach, c, aim) = lamps[k];
              final to = _sub(p, at);
              final fade = math_.max(0.0, 1 - math_.sqrt(_dot(to, to)) / reach);
              final l = _norm(to);
              return (fade > 0 ? fade * fade * by(l) * _cone(aim, l) * reaches(lights.length + k) : 0.0, c);
            })()
        ];
        final through = [for (var k = 0; k < lights.length; k++) by(lights[k].$1) * reaches(k)];
        double others(int ch) {
          var sum = 0.0;
          for (var k = 0; k < lights.length; k++) {
            sum += lights[k].$2 * lights[k].$3[ch] * through[k];
          }
          return sum;
        }

        // The light from all around: even, or the sky's from above and the
        // ground's from below (game.skyLight).
        final sl = skyLight;
        final a = sl?.$3 ?? ambient;
        double around(int ch) => sl == null ? a : a * (sl.$2[ch] + (sl.$1[ch] - sl.$2[ch]) * (d[1] * 0.5 + 0.5));
        return [
          for (var ch = 0; ch < 3; ch++) around(ch) + (1 - a) * math_.min(1.0, main * tint[ch] + others(ch) + near.fold(0.0, (sum, x) => sum + x.$1 * x.$2[ch]) + _glow[ch])
        ];
      }
      // Each corner is lit where it is (it matters for lamps and shadows), a
      // flat face by its own direction and a rounded one by its corner's.
      final middle = [for (var k = 0; k < 3; k++) (t[0][k] + t[1][k] + t[2][k]) / 3];
      final out = outward;
      List<double> flatAt(P3 p) => out != null && ground == null ? shine(out, false, p) : shine(n, true, p);
      final flat = flatAt(middle);
      List<double> lit(int k) => face.n == null || ground != null ? flatAt(t[k]) : shine(face.n![k], false, t[k]);
      final clip = [for (final p in t) [for (final row in m) row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3]]];
      // A triangle partly behind the eye is cut at the near plane (so the
      // floor and walls beside you stay); one wholly behind it is left out.
      if (clip.every((q) => q[3] < _near)) continue;
      final glossy = _surface.$1 < 1 || _surface.$2 > 0;
      // A smooth or metal surface: the shine of each light and the sky in it,
      // for the whole triangle (natively the shader works it per pixel).
      final add = glossy ? _gloss(face, n, t, c, ground) : null;
      List<double> paint(List<double> l) => add == null ? [c[0] * l[0], c[1] * l[1], c[2] * l[2], c[3]] : [for (var k = 0; k < 3; k++) c[k] * l[k] * (1 - _surface.$2) + add[k], c[3]];
      var rgba = face.n == null && lamps.isEmpty && ground == null ? paint(flat) : [for (var k = 0; k < 3; k++) ...paint(lit(k))];
      // Fog over a plain colour, by each corner's distance from the eye.
      final f = fog;
      if (f != null && image == null) {
        double far(P3 p) => ((math_.sqrt(_dot(_sub(eye, p), _sub(eye, p))) - f.$2) / (f.$3 - f.$2)).clamp(0.0, 1.0);
        final ks = rgba.length >= 12 ? [far(t[0]), far(t[1]), far(t[2])] : [far([for (var k = 0; k < 3; k++) (t[0][k] + t[1][k] + t[2][k]) / 3])];
        rgba = [
          for (var q = 0; q < ks.length; q++)
            for (var ch = 0; ch < 4; ch++) ch == 3 ? rgba[q * 4 + 3] : rgba[q * 4 + ch] + (f.$1[ch] - rgba[q * 4 + ch]) * ks[q]
        ];
      }
      final each = rgba.length >= 12;
      final corners = [for (var k = 0; k < 3; k++) (clip[k], k < face.uv.length ? face.uv[k] : const <double>[], each ? rgba.sublist(k * 4, k * 4 + 4) : rgba)];
      final pieces = clip.every((q) => q[3] >= _near) ? [corners] : _nearCut(corners);
      // The pieces of a cut triangle keep its place in the far-to-near order.
      final depth = key ?? pieces.expand((p) => p).map((c) => c.$1[2] / c.$1[3]).reduce(math_.max);
      for (final piece in pieces) {
        final pts = <double>[for (final c in piece) ...[(c.$1[0] / c.$1[3] + 1) / 2 * w, (1 - c.$1[1] / c.$1[3]) / 2 * h]];
        pending.add(Tri3(pts, depth, each ? [for (final c in piece) ...c.$3] : rgba, image, [for (final c in piece) ...c.$2]));
      }
    }
  }

  /// The shine a smooth or metal triangle adds (red, green, blue, 0–1):
  /// each light's highlight and the sky's reflection (game_window.rs's shader).
  List<double> _gloss(Face3 face, P3 n, List<P3> t, List<double> c, Ground3? ground) {
    final (rough, metal) = _surface;
    final centre = [for (var k = 0; k < 3; k++) (t[0][k] + t[1][k] + t[2][k]) / 3];
    final v = _norm(_sub(eye, centre));
    var d = face.n != null && ground == null ? _norm([for (var k = 0; k < 3; k++) face.n![0][k] + face.n![1][k] + face.n![2][k]]) : n;
    if (_dot(d, v) < 0) d = [-d[0], -d[1], -d[2]];
    // Physically based, after Bevy's bevy_pbr (MIT or Apache-2.0): GGX,
    // Smith visibility, Schlick's Fresnel, and Karis's fit for the sky.
    final f0 = [for (var k = 0; k < 3; k++) 0.04 + (c[k] - 0.04) * metal];
    final a = math_.pow(math_.max(rough, 0.089), 2).toDouble(), nv = math_.max(1e-4, _dot(d, v));
    final f90 = ((f0[0] + f0[1] + f0[2]) * 16.5).clamp(0.0, 1.0);
    final spec = [0.0, 0.0, 0.0];
    void add(P3 l, double k, P3 col) {
      final h = _norm([l[0] + v[0], l[1] + v[1], l[2] + v[2]]);
      final nl = math_.max(0.0, _dot(d, l)), nh = math_.max(0.0, _dot(d, h)), lh = math_.max(0.0, _dot(l, h));
      final q = a / (1 - nh * nh + nh * nh * a * a), dd = q * q / math_.pi;
      final a2 = a * a, both = nl * math_.sqrt((nv - a2 * nv) * nv + a2) + nv * math_.sqrt((nl - a2 * nl) * nl + a2);
      final vis = 0.5 / (both > 0 ? both : 1e-6), p5 = math_.pow(1 - lh, 5).toDouble();
      for (var ch = 0; ch < 3; ch++) {
        spec[ch] += k * math_.pi * dd * vis * (f0[ch] + (f90 - f0[ch]) * p5) * nl * col[ch];
      }
    }

    if (!(ground != null && !ground.main)) add(light, 1, tint);
    for (final (l, s, col) in lights) {
      add(l, s, col);
    }
    for (final (p, reach, col, aim) in lamps) {
      final to = _sub(p, centre), fade = math_.max(0.0, 1 - math_.sqrt(_dot(to, to)) / reach);
      if (fade > 0) add(_norm(to), fade * fade * _cone(aim, _norm(to)), col);
    }
    final rv = [for (var k = 0; k < 3; k++) 2 * _dot(d, v) * d[k] - v[k]];
    final grey = sky[0] * 0.3 + sky[1] * 0.59 + sky[2] * 0.11;
    final up = ((rv[1] + 0.25) / 0.6).clamp(0.0, 1.0);
    final r = [-rough + 1, -0.0275 * rough + 0.0425, -0.572 * rough + 1.04, 0.022 * rough - 0.04];
    final a004 = math_.min(r[0] * r[0], math_.pow(2, -9.28 * nv).toDouble()) * r[0] + r[1];
    final bx = math_.max(0.00005, -1.04 * a004 + r[2]), by = math_.max(0.00005, 1.04 * a004 + r[3]);
    return [
      for (var ch = 0; ch < 3; ch++)
        () {
          final s = (grey + (sky[ch] - grey) * 0.45) * 1.15, sharp = s * (0.33 + 0.67 * up);
          return spec[ch] + (sharp + (s * 0.7 - sharp) * rough * rough) * (f0[ch] * bx + by);
        }()
    ];
  }

  /// Where triangles are cut, in front of the eye (clip space's w).
  static const _near = 0.1;

  /// The part of a triangle (corners in clip space, with their picture
  /// places and colours) in front of the near plane, as one or two triangles.
  static List<List<(List<double>, List<double>, List<double>)>> _nearCut(List<(List<double>, List<double>, List<double>)> q) {
    List<double> mix(List<double> a, List<double> b, double t) => [for (var k = 0; k < a.length; k++) a[k] + (b[k] - a[k]) * t];
    final poly = <(List<double>, List<double>, List<double>)>[];
    for (var i = 0; i < 3; i++) {
      final a = q[i], b = q[(i + 1) % 3];
      final ia = a.$1[3] >= _near, ib = b.$1[3] >= _near;
      if (ia) poly.add(a);
      if (ia != ib) {
        final t = (_near - a.$1[3]) / (b.$1[3] - a.$1[3]);
        poly.add((mix(a.$1, b.$1, t), mix(a.$2, b.$2, t), a.$3.length == b.$3.length ? mix(a.$3, b.$3, t) : a.$3));
      }
    }
    return [for (var k = 1; k + 1 < poly.length; k++) [poly[0], poly[k], poly[k + 1]]];
  }

  /// With shadows on, keep the triangles that face the light (for a closed
  /// shape; every one of an open model) to cast this frame.
  void cast(List<Face3> tris, [P3? mid]) {
    if (!shadows) return;
    // Other lights and lamps shade the ground through any face, so with
    // them every triangle blocks them.
    if ((lights.isNotEmpty || lamps.isNotEmpty) && tris.isNotEmpty) _blockers.add(_Blocker([for (final f in tris) f.p]));
    for (final face in tris) {
      final t = face.p;
      if (mid != null) {
        final n = _norm(_cross(_sub(t[1], t[0]), _sub(t[2], t[0])));
        final centre = [for (var k = 0; k < 3; k++) (t[0][k] + t[1][k] + t[2][k]) / 3];
        final out = _dot(n, _sub(centre, mid)) < 0 ? [-n[0], -n[1], -n[2]] : n;
        if (_dot(out, light) <= 0) continue;
      }
      _casters.add(t);
    }
  }

  static List<List<double>> _clipRect(List<List<double>> poly, double x0, double x1, double z0, double z1) {
    var out = poly;
    for (final (axis, at, low) in [(0, x0, true), (0, x1, false), (1, z0, true), (1, z1, false)]) {
      if (out.isEmpty) break;
      bool inside(List<double> p) => low ? p[axis] >= at : p[axis] <= at;
      final next = <List<double>>[];
      for (var i = 0; i < out.length; i++) {
        final a = out[i], b = out[(i + 1) % out.length];
        final ia = inside(a), ib = inside(b);
        if (ia) next.add(a);
        if (ia != ib) {
          final t = (at - a[axis]) / (b[axis] - a[axis]);
          next.add([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
      }
      out = next;
    }
    return out;
  }

  /// Whether a triangle of `blockers` is in the way from `at` along `to`,
  /// up to `upto` times `to` (game3d.rs's blocked).
  static bool _blocked(P3 at, P3 to, double upto, List<_Blocker> blockers) {
    for (final b in blockers) {
      final oc = _sub(b.centre, at), k = math_.max(0.0, _dot(oc, to) / math_.max(1e-12, _dot(to, to)));
      final near = [oc[0] - to[0] * k, oc[1] - to[1] * k, oc[2] - to[2] * k];
      if (_dot(near, near) > b.radius * b.radius) continue;
      for (final t in b.tris) {
        final e1 = _sub(t[1], t[0]), e2 = _sub(t[2], t[0]), p = _cross(to, e2), det = _dot(e1, p);
        if (det.abs() < 1e-9) continue;
        final s = _sub(at, t[0]), u = _dot(s, p) / det;
        if (u < 0 || u > 1) continue;
        final q = _cross(s, e1), v = _dot(to, q) / det;
        if (v < 0 || u + v > 1) continue;
        final r = _dot(e2, q) / det;
        if (r > 1e-4 && r < upto) return true;
      }
    }
    return false;
  }

  // game.push, game.translate, game.rotate, game.scaleBy and game.pop: where
  // the shapes drawn next go. A 3-by-4 matrix (rows x, y, z; the last column
  // is the move), and the ones game.push kept.
  static const _same3 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
  List<double> _xf = _same3;
  List<List<double>> _xfKept = [];

  static List<double> _then3(List<double> m, List<double> by) => [
        for (var r = 0; r < 3; r++)
          for (var c = 0; c < 4; c++)
            (c == 3 ? m[r * 4 + 3] : 0.0) + m[r * 4] * by[c] + m[r * 4 + 1] * by[4 + c] + m[r * 4 + 2] * by[8 + c],
      ];

  bool get _turned3 {
    for (var i = 0; i < 12; i++) {
      if (_xf[i] != _same3[i]) return true;
    }
    return false;
  }

  P3 _at3(P3 p) => [for (var r = 0; r < 3; r++) _xf[r * 4] * p[0] + _xf[r * 4 + 1] * p[1] + _xf[r * 4 + 2] * p[2] + _xf[r * 4 + 3]];

  /// Triangles where the transform puts them; normals turn by the inverse
  /// transpose, and a mirror keeps the faces' order outward.
  List<Face3> _placed3(List<Face3> tris) {
    if (!_turned3) return tris;
    double e(int r, int c) => _xf[r * 4 + c];
    final co = [
      [e(1, 1) * e(2, 2) - e(1, 2) * e(2, 1), e(1, 2) * e(2, 0) - e(1, 0) * e(2, 2), e(1, 0) * e(2, 1) - e(1, 1) * e(2, 0)],
      [e(0, 2) * e(2, 1) - e(0, 1) * e(2, 2), e(0, 0) * e(2, 2) - e(0, 2) * e(2, 0), e(0, 1) * e(2, 0) - e(0, 0) * e(2, 1)],
      [e(0, 1) * e(1, 2) - e(0, 2) * e(1, 1), e(0, 2) * e(1, 0) - e(0, 0) * e(1, 2), e(0, 0) * e(1, 1) - e(0, 1) * e(1, 0)],
    ];
    final det = e(0, 0) * co[0][0] + e(0, 1) * co[0][1] + e(0, 2) * co[0][2];
    final sg = det < 0 ? -1.0 : 1.0;
    P3 turn(P3 v) => _norm([for (var r = 0; r < 3; r++) (co[r][0] * v[0] + co[r][1] * v[1] + co[r][2] * v[2]) * sg]);
    List<T> flip<T>(List<T> xs) => det < 0 ? [xs[0], xs[2], xs[1]] : xs;
    return [for (final t in tris) Face3(flip([for (final p in t.p) _at3(p)]), flip(t.uv), t.n == null ? null : flip([for (final v in t.n!) turn(v)]))];
  }

  static List<Face3> _pieces(List<Face3> tris) {
    double len(P3 a, P3 b) => math_.sqrt(math_.pow(a[0] - b[0], 2) + math_.pow(a[1] - b[1], 2) + math_.pow(a[2] - b[2], 2));
    List<double> half(List<double> a, List<double> b) => [for (var k = 0; k < a.length; k++) (a[k] + b[k]) / 2];
    final out = <Face3>[];
    void cut(Face3 f, int depth) {
      final p = f.p;
      if (depth == 0 || math_.max(len(p[0], p[1]), math_.max(len(p[1], p[2]), len(p[2], p[0]))) <= 1.5) {
        out.add(f);
        return;
      }
      final n = f.n;
      final pm = [half(p[0], p[1]), half(p[1], p[2]), half(p[2], p[0])];
      final um = [half(f.uv[0], f.uv[1]), half(f.uv[1], f.uv[2]), half(f.uv[2], f.uv[0])];
      final nm = n == null ? null : [_norm(half(n[0], n[1])), _norm(half(n[1], n[2])), _norm(half(n[2], n[0]))];
      Face3 part(List<int> ks) => Face3(
            [for (final k in ks) k < 3 ? p[k] : pm[k - 3]],
            [for (final k in ks) k < 3 ? f.uv[k] : um[k - 3]],
            n == null ? null : [for (final k in ks) k < 3 ? n[k] : nm![k - 3]],
          );
      for (final ks in const [[0, 3, 5], [3, 1, 4], [5, 4, 2], [3, 4, 5]]) {
        cut(part(ks), depth - 1);
      }
    }
    for (final f in tris) {
      cut(f, 3);
    }
    return out;
  }

  void _transform3(String name, List a) {
    double n(int i, double d) => i < a.length && a[i] != null ? (a[i] as num).toDouble() : d;
    switch (name) {
      case 'push':
        _xfKept.add(_xf);
        return;
      case 'pop':
        _xf = _xfKept.isEmpty ? _same3 : _xfKept.removeLast();
        return;
      case 'translate':
        _xf = _then3(_xf, [1, 0, 0, n(0, 0), 0, 1, 0, n(1, 0), 0, 0, 1, n(2, 0)]);
      case 'scaleBy':
        final x = n(0, 1), y = a.length > 1 ? n(1, 1) : x, z = a.length > 2 ? n(2, 1) : x;
        _xf = _then3(_xf, [x, 0, 0, 0, 0, y, 0, 0, 0, 0, z, 0]);
      case 'rotate':
        // About x, then y, then z (radians); y turns it as a shape's spin does.
        final sx = math_.sin(n(0, 0)), cx = math_.cos(n(0, 0)), sy = math_.sin(n(1, 0)), cy = math_.cos(n(1, 0)), sz = math_.sin(n(2, 0)), cz = math_.cos(n(2, 0));
        _xf = _then3(_xf, _then3([cz, -sz, 0, 0, sz, cz, 0, 0, 0, 0, 1, 0], _then3([cy, 0, sy, 0, 0, 1, 0, 0, -sy, 0, cy, 0], [1, 0, 0, 0, 0, cx, -sx, 0, 0, sx, cx, 0])));
    }
  }

  void _shadows() {
    final ps = _planes, cs = _casters, bs = _blockers;
    _planes = [];
    _casters = [];
    _blockers = [];
    if (ps.isEmpty || (cs.isEmpty && bs.isEmpty)) return;
    final m = _matrix(_w, _h);
    double depthOf(P3 p) {
      final q = [for (final row in m) row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3]];
      return q[2] / q[3];
    }

    // Just after a plane's piece in the far-to-near order; a shadow cell
    // can hold several of the plane's (finer) pieces: after all of them.
    double pieceKey(double x0, double x1, double z0, double z1, double h) {
      final c00 = depthOf([x0, h, z1]), c10 = depthOf([x1, h, z1]), c11 = depthOf([x1, h, z0]), c01 = depthOf([x0, h, z0]);
      return math_.min(math_.max(c00, math_.max(c10, c11)), math_.max(c00, math_.max(c11, c01)));
    }

    double cellKey(_Plane3 pl, double x0, double x1, double z0, double z1) {
      final r = math_.max(1, (pl.g / _shadowGrid(pl.g)).round());
      var key = double.infinity;
      for (var a = 0; a < r; a++) {
        for (var b = 0; b < r; b++) {
          key = math_.min(key, pieceKey(x0 + (x1 - x0) * a / r, x0 + (x1 - x0) * (a + 1) / r, z0 + (z1 - z0) * b / r, z0 + (z1 - z0) * (b + 1) / r, pl.at[1]));
        }
      }
      return key;
    }

    // Other lights and lamps: soft shadows (as game3d.rs's finish_frame).
    final vis = <Vis3?>[];
    for (final pl in ps) {
      if (bs.isEmpty) {
        vis.add(null);
        continue;
      }
      final g = _shadowGrid(pl.g), w = pl.half[0] * 2, d = pl.half[1] * 2, left = pl.at[0] - pl.half[0], near = pl.at[2] + pl.half[1], h = pl.at[1] + 0.005;
      // A light's direction goes on and on; the way to a lamp stops at it.
      final ways = <(P3, double) Function(P3)>[for (final l in lights) (_) => (l.$1, double.infinity), for (final l in lamps) (at) => (_sub(l.$1, at), 1.0)];
      final seen = <double>[];
      for (final way in ways) {
        for (var i = 0; i <= g; i++) {
          for (var j = 0; j <= g; j++) {
            final P3 at = [left + w * i / g, h, near - d * j / g];
            final (to, upto) = way(at);
            seen.add(_blocked(at, to, upto, bs) ? 0 : 1);
          }
        }
      }
      final v = Vis3(left, near, w, d, g, seen);
      vis.add(v);
      // Drawn in the plane's own pieces (a lamp's are finer than the grid
      // the shadows are worked out in), so the lamp's light matches.
      final fg = math_.max(1, pl.g);
      (P3, List<double>) point(int i, int j) {
        final x = left + w * i / fg, z = near - d * j / fg;
        return ([x, h, z], [(x - left) / w * pl.rk[0], (1 - (near - z) / d) * pl.rk[1]]);
      }

      bool dark(int i, int j) {
        final at = point(i, j).$1;
        for (var k = 0; k < ways.length; k++) {
          if (v.at(at, k) < 1) return true;
        }
        return false;
      }

      for (var i = 0; i < fg; i++) {
        for (var j = 0; j < fg; j++) {
          if (!(dark(i, j) || dark(i + 1, j) || dark(i + 1, j + 1) || dark(i, j + 1))) continue;
          final (p00, p10, p11, p01) = (point(i, j), point(i + 1, j), point(i + 1, j + 1), point(i, j + 1));
          final tris = [Face3([p00.$1, p10.$1, p11.$1], [p00.$2, p10.$2, p11.$2]), Face3([p00.$1, p11.$1, p01.$1], [p00.$2, p11.$2, p01.$2])];
          final key = pieceKey(left + w * i / fg, left + w * (i + 1) / fg, near - d * (j + 1) / fg, near - d * j / fg, pl.at[1]) - 1e-7;
          _surface = pl.surface;
          emit(tris, pl.c, pl.image, _w, _h, null, Ground3(true, v), key);
          _surface = (1, 0);
        }
      }
    }
    if (light[1] < 0.05) return;
    for (var pk = 0; pk < ps.length; pk++) {
      final pl = ps[pk];
      final h = pl.at[1], w = pl.half[0] * 2, d = pl.half[1] * 2, left = pl.at[0] - pl.half[0], near = pl.at[2] + pl.half[1];
      final flat = <(List<List<double>>, List<double>)>[];
      for (final t in cs) {
        if (!t.any((p) => p[1] > h + 1e-4)) continue;
        final pts = [
          for (final p in t) [p[0] - light[0] * math_.max(0.0, (p[1] - h) / light[1]), p[2] - light[2] * math_.max(0.0, (p[1] - h) / light[1])]
        ];
        flat.add((pts, [pts.map((p) => p[0]).reduce(math_.min), pts.map((p) => p[0]).reduce(math_.max), pts.map((p) => p[1]).reduce(math_.min), pts.map((p) => p[1]).reduce(math_.max)]));
      }
      final g = _shadowGrid(pl.g);
      for (var i = 0; i < g; i++) {
        for (var j = 0; j < g; j++) {
          final x0 = left + w * i / g, x1 = left + w * (i + 1) / g, z1 = near - d * j / g, z0 = near - d * (j + 1) / g;
          final tris = <Face3>[];
          for (final (pts, b) in flat) {
            if (b[1] < x0 || b[0] > x1 || b[3] < z0 || b[2] > z1) continue;
            final poly = _clipRect(pts, x0, x1, z0, z1);
            // One that only touches the piece's edge leaves nothing to draw.
            var area = 0.0;
            for (var i = 0; i < poly.length; i++) {
              area += poly[i][0] * poly[(i + 1) % poly.length][1] - poly[(i + 1) % poly.length][0] * poly[i][1];
            }
            if (area.abs() < 1e-9) continue;
            P3 at(List<double> q) => [q[0], h + 0.01, q[1]];
            List<double> uv(List<double> q) => [(q[0] - left) / w * pl.rk[0], (1 - (near - q[1]) / d) * pl.rk[1]];
            for (var k = 1; k + 1 < poly.length; k++) {
              tris.add(Face3([at(poly[0]), at(poly[k]), at(poly[k + 1])], [uv(poly[0]), uv(poly[k]), uv(poly[k + 1])]));
            }
          }
          if (tris.isEmpty) continue;
          // Just after the piece of the plane it lies on (and its soft shadow).
          _surface = pl.surface;
          emit(tris, pl.c, pl.image, _w, _h, null, Ground3(false, vis[pk]), cellKey(pl, x0, x1, z0, z1) - 2e-7);
          _surface = (1, 0);
        }
      }
    }
  }

  /// The frame's triangles so far, far to near; none are left.
  List<Tri3> take() {
    _shadows();
    // Each frame starts where nothing is moved.
    _xf = _same3;
    _xfKept = [];
    final out = pending..sort((a, b) => b.depth.compareTo(a.depth));
    pending = [];
    return out;
  }

  /// A four-cornered face (a, b along the bottom, then c, d along the top),
  /// cut into g by g pieces; the picture's top is along d to c.
  /// A picture that repeats every `repeat` metres goes across it that many times.
  static void quad(P3 a, P3 b, P3 c, P3 d, int g, List<Face3> out, [double repeat = 0]) {
    P3 at(double u, double v) => [
          for (var k = 0; k < 3; k++) a[k] * (1 - u) * (1 - v) + b[k] * u * (1 - v) + c[k] * u * v + d[k] * (1 - u) * v
        ];
    double len(P3 p, P3 q) => math_.sqrt(_dot(_sub(q, p), _sub(q, p)));
    final su = _times(len(a, b), repeat), sv = _times(len(a, d), repeat);
    for (var i = 0; i < g; i++) {
      for (var j = 0; j < g; j++) {
        final u0 = i / g, u1 = (i + 1) / g, v0 = j / g, v1 = (j + 1) / g;
        final p00 = at(u0, v0), p10 = at(u1, v0), p11 = at(u1, v1), p01 = at(u0, v1);
        final t00 = [u0 * su, (1 - v0) * sv], t10 = [u1 * su, (1 - v0) * sv], t11 = [u1 * su, (1 - v1) * sv], t01 = [u0 * su, (1 - v1) * sv];
        out
          ..add(Face3([p00, p10, p11], [t00, t10, t11]))
          ..add(Face3([p00, p11, p01], [t00, t11, t01]));
      }
    }
  }

  static List<Face3> boxTris(P3 at, P3 size, double spin, [int g = 1, double repeat = 0]) {
    final hx = size[0] / 2, hy = size[1] / 2, hz = size[2] / 2, sn = math_.sin(spin), cs = math_.cos(spin);
    P3 p(double x, double y, double z) => [at[0] + x * cs + z * sn, at[1] + y, at[2] - x * sn + z * cs];
    final c = [p(-hx, -hy, -hz), p(hx, -hy, -hz), p(hx, hy, -hz), p(-hx, hy, -hz), p(-hx, -hy, hz), p(hx, -hy, hz), p(hx, hy, hz), p(-hx, hy, hz)];
    final out = <Face3>[];
    for (final f in const [[4, 5, 6, 7], [1, 0, 3, 2], [5, 1, 2, 6], [0, 4, 7, 3], [7, 6, 2, 3], [0, 1, 5, 4]]) {
      quad(c[f[0]], c[f[1]], c[f[2]], c[f[3]], g, out, repeat);
    }
    return out;
  }

  static List<Face3> sphereTris(P3 at, double r) {
    const rings = 12, segs = 24;
    P3 p(int i, int j) {
      final th = i / rings * math_.pi, ph = j / segs * math_.pi * 2;
      return [at[0] + r * math_.sin(th) * math_.cos(ph), at[1] + r * math_.cos(th), at[2] + r * math_.sin(th) * math_.sin(ph)];
    }

    List<double> uv(int i, int j) => [1 - j / segs, i / rings];
    final out = <Face3>[];
    for (var i = 0; i < rings; i++) {
      for (var j = 0; j < segs; j++) {
        final a = p(i, j), b = p(i + 1, j), c = p(i + 1, j + 1), d = p(i, j + 1);
        // On a sphere the surface faces straight out from the middle.
        P3 o(P3 q) => _norm(_sub(q, at));
        if (i > 0) out.add(Face3([a, b, d], [uv(i, j), uv(i + 1, j), uv(i, j + 1)], [o(a), o(b), o(d)]));
        if (i < rings - 1) out.add(Face3([b, c, d], [uv(i + 1, j), uv(i + 1, j + 1), uv(i, j + 1)], [o(b), o(c), o(d)]));
      }
    }
    return out;
  }

  /// A Wavefront OBJ file's faces, as triangles (fans for bigger faces), with
  /// their texture coordinates (`vt`, the picture's bottom at 0) where given.
  static List<Face3> parseObj(String text) {
    final vs = <P3>[], ts = <List<double>>[], ns = <P3>[], out = <Face3>[];
    int index(String x, int len) {
      final i = int.tryParse(x);
      if (i == null) return -1;
      final k = i < 0 ? len + i : i - 1;
      return k >= 0 && k < len ? k : -1;
    }

    for (final line in text.split('\n')) {
      final w = line.trim().split(RegExp(r'\s+'));
      if (w[0] == 'v' && w.length >= 4) {
        vs.add([for (final x in w.sublist(1, 4)) double.tryParse(x) ?? 0]);
      } else if (w[0] == 'vt' && w.length >= 2) {
        ts.add([double.tryParse(w[1]) ?? 0, 1 - (w.length > 2 ? double.tryParse(w[2]) ?? 0 : 0)]);
      } else if (w[0] == 'vn' && w.length >= 4) {
        ns.add(_norm([for (final x in w.sublist(1, 4)) double.tryParse(x) ?? 0]));
      } else if (w[0] == 'f') {
        final corners = <(P3, List<double>, P3?)>[];
        for (final x in w.skip(1)) {
          final parts = x.split('/');
          final v = index(parts[0], vs.length);
          if (v < 0) continue;
          final t = parts.length > 1 ? index(parts[1], ts.length) : -1;
          final nn = parts.length > 2 ? index(parts[2], ns.length) : -1;
          corners.add((vs[v], t >= 0 ? ts[t] : const [0.0, 0.0], nn >= 0 ? ns[nn] : null));
        }
        for (var k = 1; k + 1 < corners.length; k++) {
          final c3 = [corners[0], corners[k], corners[k + 1]];
          final smooth = c3.every((c) => c.$3 != null);
          out.add(Face3([for (final c in c3) c.$1], [for (final c in c3) c.$2], smooth ? [for (final c in c3) c.$3!] : null));
        }
      }
    }
    return out;
  }

  /// A glTF model (.gltf or .glb) in parts: the same reading as
  /// elysium-rt/src/gltf.rs. `beside` gives a file next to it (null while it
  /// loads).
  static GltfModel loadGltf(String name, Uint8List bytes, Uint8List? Function(String) beside) {
    String json;
    Uint8List? glbBin;
    if (bytes.length >= 4 && bytes[0] == 0x67 && bytes[1] == 0x6c && bytes[2] == 0x54 && bytes[3] == 0x46) {
      final bd = ByteData.sublistView(bytes);
      json = '{}';
      for (var at = 12; at + 8 <= bytes.length;) {
        final len = bd.getUint32(at, Endian.little), kind = bd.getUint32(at + 4, Endian.little);
        final body = Uint8List.sublistView(bytes, at + 8, at + 8 + len);
        if (kind == 0x4e4f534a) json = cv.utf8.decode(body);
        if (kind == 0x004e4942) glbBin = body;
        at += 8 + len;
      }
    } else {
      json = cv.utf8.decode(bytes);
    }
    final doc = cv.jsonDecode(json) as Map;
    final dir = name.contains('/') ? name.substring(0, name.lastIndexOf('/') + 1) : '';
    Uint8List dataUri(String u) => cv.base64Decode(u.substring(u.indexOf(';base64,') + 8));
    List l(dynamic v) => v is List ? v : const [];
    final buffers = <Uint8List?>[];
    final bs = l(doc['buffers']);
    for (var i = 0; i < bs.length; i++) {
      final uri = bs[i]['uri'] as String?;
      if (uri == null) {
        buffers.add(i == 0 ? glbBin : null);
      } else if (uri.startsWith('data:')) {
        buffers.add(dataUri(uri));
      } else {
        final b = beside(dir + Uri.decodeComponent(uri));
        if (b == null) throw _Pending();
        buffers.add(b);
      }
    }
    final views = l(doc['bufferViews']), accs = l(doc['accessors']);
    (Uint8List, int)? viewBytes(dynamic vi) {
      if (vi is! int || vi >= views.length) return null;
      final v = views[vi] as Map;
      final buf = buffers[v['buffer'] as int];
      if (buf == null) return null;
      final off = (v['byteOffset'] as num?)?.toInt() ?? 0;
      return (Uint8List.sublistView(buf, off, off + (v['byteLength'] as num).toInt()), (v['byteStride'] as num?)?.toInt() ?? 0);
    }

    (List<double>, int)? read(dynamic ai) {
      if (ai is! int || ai >= accs.length) return null;
      final a = accs[ai] as Map;
      final width = const {'SCALAR': 1, 'VEC2': 2, 'VEC3': 3, 'VEC4': 4, 'MAT4': 16}[a['type']];
      final t = a['componentType'] as int;
      final size = const {5120: 1, 5121: 1, 5122: 2, 5123: 2, 5125: 4, 5126: 4}[t];
      final vb = viewBytes(a['bufferView']);
      if (width == null || size == null || vb == null) return null;
      final (b, st) = vb;
      final stride = st == 0 ? size * width : st, bd = ByteData.sublistView(b), nz = a['normalized'] == true;
      final off = (a['byteOffset'] as num?)?.toInt() ?? 0, out = <double>[];
      for (var e = 0; e < (a['count'] as num).toInt(); e++) {
        for (var k = 0; k < width; k++) {
          final i = off + e * stride + k * size;
          out.add(switch (t) {
            5126 => bd.getFloat32(i, Endian.little),
            5125 => bd.getUint32(i, Endian.little).toDouble(),
            5123 => nz ? bd.getUint16(i, Endian.little) / 65535 : bd.getUint16(i, Endian.little).toDouble(),
            5122 => nz ? math_.max(-1.0, bd.getInt16(i, Endian.little) / 32767) : bd.getInt16(i, Endian.little).toDouble(),
            5121 => nz ? bd.getUint8(i) / 255 : bd.getUint8(i).toDouble(),
            _ => nz ? math_.max(-1.0, bd.getInt8(i) / 127) : bd.getInt8(i).toDouble(),
          });
        }
      }
      return (out, width);
    }

    final textures = l(doc['textures']), imgs = l(doc['images']), materials = l(doc['materials']);
    List<double> nums(dynamic v, List<double> d) => v is List ? [for (final x in v) (x as num).toDouble()] : d;
    List<List<double>> cols(List<double> m) => [for (var r = 0; r < 4; r++) [for (var c = 0; c < 4; c++) m[c * 4 + r]]];
    final nodes = [
      for (final n in l(doc['nodes']))
        GltfNode(
          (n as Map)['matrix'] is List && (n['matrix'] as List).length == 16 ? cols(nums(n['matrix'], const [])) : null,
          nums(n['translation'], [0, 0, 0]),
          nums(n['rotation'], [0, 0, 0, 1]),
          nums(n['scale'], [1, 1, 1]),
          [for (final c in l(n['children'])) c as int],
          n['mesh'] as int?,
          n['skin'] as int?,
          n['weights'] is List && (n['weights'] as List).isNotEmpty ? nums(n['weights'], const []) : null,
        )
    ];
    final scenes = l(doc['scenes']);
    final scene = scenes.isEmpty ? null : scenes[(doc['scene'] as int?) ?? 0] as Map;
    final kids = {for (final n in nodes) ...n.children};
    final roots = [for (final n in scene != null ? l(scene['nodes']) : [for (var i = 0; i < nodes.length; i++) if (!kids.contains(i)) i]) n as int];
    List<double>? attr(Map attrs, String k, int w, [int? len]) {
      final r = read(attrs[k]);
      return r != null && r.$2 == w && (len == null || r.$1.length == len) ? r.$1 : null;
    }

    final meshes = <List<GltfPrim>>[];
    for (final mesh in l(doc['meshes'])) {
      final prims = <GltfPrim>[];
      for (final prim in l((mesh as Map)['primitives'])) {
        if (((prim as Map)['mode'] ?? 4) != 4) continue;
        final attrs = prim['attributes'] as Map;
        final pos = read(attrs['POSITION']);
        if (pos == null || pos.$2 != 3) continue;
        final corners = pos.$1.length ~/ 3;
        final ix = read(prim['indices']);
        final order = ix != null && ix.$2 == 1 ? [for (final i in ix.$1) i.toInt()] : [for (var i = 0; i < corners; i++) i];
        final mat = prim['material'] is int && (prim['material'] as int) < materials.length ? materials[prim['material'] as int] as Map : const {};
        final pbr = (mat['pbrMetallicRoughness'] as Map?) ?? const {};
        final f = pbr['baseColorFactor'] is List ? [for (final x in pbr['baseColorFactor'] as List) (x as num).toDouble()] : [1.0, 1.0, 1.0, 1.0];
        String? file, key;
        Uint8List? data;
        final ti = (pbr['baseColorTexture'] as Map?)?['index'];
        if (ti is int && ti < textures.length) {
          final ii = (textures[ti] as Map)['source'];
          if (ii is int && ii < imgs.length) {
            final img = imgs[ii] as Map, uri = img['uri'] as String?;
            if (uri != null && !uri.startsWith('data:')) {
              file = dir + Uri.decodeComponent(uri);
            } else {
              key = '$name#image$ii';
              data = uri != null ? dataUri(uri) : viewBytes(img['bufferView'])?.$1;
            }
          }
        }
        prims.add(GltfPrim(pos.$1, attr(attrs, 'NORMAL', 3, pos.$1.length), attr(attrs, 'TEXCOORD_0', 2), attr(attrs, 'JOINTS_0', 4, corners * 4), attr(attrs, 'WEIGHTS_0', 4, corners * 4), order, f, file, data != null ? key : null, data, [
          for (final t in l(prim['targets'])) (attr(t as Map, 'POSITION', 3, pos.$1.length) ?? List.filled(pos.$1.length, 0.0), attr(t, 'NORMAL', 3, pos.$1.length))
        ]));
      }
      meshes.add(prims);
    }
    final skins = [
      for (final sk in l(doc['skins']))
        () {
          final joints = [for (final j in l((sk as Map)['joints'])) j as int];
          final inv = read(sk['inverseBindMatrices']);
          return GltfSkin(joints, [for (var k = 0; k < joints.length; k++) inv != null && inv.$2 == 16 && inv.$1.length >= k * 16 + 16 ? cols(inv.$1.sublist(k * 16, k * 16 + 16)) : _ident]);
        }()
    ];
    final animations = <GltfAnimation>[];
    final anims = l(doc['animations']);
    for (var i = 0; i < anims.length; i++) {
      final an = anims[i] as Map, samplers = l(an['samplers']), channels = <GltfChannel>[];
      var length = 0.0;
      for (final c in l(an['channels'])) {
        final tg = ((c as Map)['target'] as Map?) ?? const {}, path = tg['path'];
        final si = c['sampler'];
        if (tg['node'] is! int || !['translation', 'rotation', 'scale', 'weights'].contains(path) || si is! int || si >= samplers.length) continue;
        final sm = samplers[si] as Map;
        final times = read(sm['input']), values = read(sm['output']);
        if (times == null || times.$2 != 1 || values == null || times.$1.isEmpty) continue;
        length = math_.max(length, times.$1.last);
        channels.add(GltfChannel(tg['node'] as int, path as String, times.$1, values.$1, (sm['interpolation'] as String?) ?? 'LINEAR'));
      }
      final nm = an['name'];
      animations.add(GltfAnimation(nm is String && nm.isNotEmpty ? nm : '$i', channels, length));
    }
    return GltfModel(nodes, roots, meshes, skins, animations, [for (final mesh in l(doc['meshes'])) nums((mesh as Map)['weights'], const [])]);
  }

  /// Pictures inside models, by key, for the screen to decode.
  final Map<String, Uint8List> embedded = {};

  /// `game.<name>(...)` for the 3D names; `rgba` reads a colour (0–1) and
  /// `model` gives a model's file once it has loaded: an OBJ's text, or a
  /// glTF model's (and its buffers') bytes.
  dynamic call(String name, List a, double w, double h, List<double> Function(dynamic) rgba, Object? Function(String) model) {
    double n(int i, double d) => i < a.length && a[i] != null ? (a[i] as num).toDouble() : d;
    // A picture's name in place of a colour covers the shape with it, a
    // textured face cut into a 4 by 4 grid (as natively).
    // A light's colour: white unless one is given.
    P3 lightColor(int i) => i < a.length && a[i] is String ? rgba(a[i]).sublist(0, 3) : [1.0, 1.0, 1.0];
    // A material's name paints with its colour or picture, repeat and surface.
    Mat3? mat(int i) => i < a.length && a[i] is String ? materials[a[i]] : null;
    List<double> col(int i) => mat(i)?.rgba ?? (i < a.length && a[i] != null && !isPicture(a[i]) ? rgba(a[i]) : (i < a.length && isPicture(a[i]) ? const [1.0, 1.0, 1.0, 1.0] : const [0.8, 0.8, 0.8, 1.0]));
    String? pic(int i) => mat(i) != null ? mat(i)!.picture : i < a.length && isPicture(a[i]) ? '${a[i]}' : null;
    double rep(int i) => mat(i)?.repeat ?? 0;
    (double, double) surf(int i) {
      _glow = mat(i)?.emissive ?? const [0, 0, 0];
      return mat(i) == null ? (1.0, 0.0) : (mat(i)!.roughness, mat(i)!.metalness);
    }
    // A lamp's pool of light needs a plane in small pieces to show.
    // (And soft shadows from other lights: 8 pieces a side.)
    int g(int i) => lamps.isNotEmpty ? 16 : shadows && lights.isNotEmpty ? 8 : pic(i) != null ? 4 : 1;
    switch (name) {
      case 'push' || 'pop' || 'translate' || 'rotate' || 'scaleBy':
        _transform3(name, a);
      case 'mesh':
        // game.mesh(points, triangles, colour): points are x, y, z after each
        // other; each three of triangles are one's points, counter-clockwise
        // from the side it faces. A picture is laid on it from above.
        final ps = a.isNotEmpty && a[0] is List ? [for (final v in a[0] as List) (v as num).toDouble()] : <double>[];
        final ix = a.length > 1 && a[1] is List ? [for (final v in a[1] as List) (v as num).toInt()] : <int>[];
        P3? corner(int i) => i >= 0 && i * 3 + 2 < ps.length ? [ps[i * 3], ps[i * 3 + 1], ps[i * 3 + 2]] : null;
        final t = <Face3>[];
        for (var k = 0; k + 2 < ix.length; k += 3) {
          final p = [corner(ix[k]), corner(ix[k + 1]), corner(ix[k + 2])];
          if (p.contains(null)) continue;
          final q = p.cast<P3>();
          // Lit from the side it faces (its winding), as a box's faces are.
          final n = _norm(_cross(_sub(q[1], q[0]), _sub(q[2], q[0])));
          t.add(Face3(q, [for (final c in q) [_times(c[0], rep(2)), _times(c[2], rep(2))]], [n, n, n]));
        }
        // (Cut in pieces, as a closed shape's faces are, to sort among them.)
        final moved = _pieces(_placed3(t));
        cast(moved);
        _surface = surf(2);
        emit(moved, col(2), pic(2), w, h);
      case 'viewport':
        viewport = n(2, 0) > 0 && n(3, 0) > 0 ? [n(0, 0), n(1, 0), n(2, 0), n(3, 0)] : null;
      case 'camera':
        eye = [n(0, 0), n(1, 2), n(2, 6)];
        look = [n(3, 0), n(4, 0), n(5, 0)];
        fov = n(6, 60).clamp(1, 170).toDouble();
      case 'light':
        light = _norm([n(0, 0.5), n(1, 1), n(2, 0.3)]);
        ambient = n(3, 0.35).clamp(0, 1).toDouble();
        tint = lightColor(4);
        lights = [];
        lamps = [];
      case 'lamp':
        if (lamps.length < 8) lamps.add(([n(0, 0), n(1, 1), n(2, 0)], math_.max(0.01, n(3, 5)).toDouble(), lightColor(4), null));
      case 'spot':
        final at = [n(0, 0).toDouble(), n(1, 3).toDouble(), n(2, 0).toDouble()];
        final d = _sub([n(3, 0).toDouble(), n(4, 0).toDouble(), n(5, 0).toDouble()], at);
        final aim = _dot(d, d) < 1e-8 ? [0.0, -1.0, 0.0] : _norm(d);
        final half = n(6, 45).clamp(1, 179).toDouble() * math_.pi / 360;
        if (lamps.length < 8) lamps.add((at, math_.max(0.01, n(7, 8)).toDouble(), lightColor(8), [...aim, math_.cos(half)]));
      case 'addLight':
        if (lights.length < 8) lights.add((_norm([n(0, 0), n(1, 1), n(2, 0)]), n(3, 0.5).clamp(0, 1).toDouble(), lightColor(4)));
      // Bloom, tonemapping and exposure are the GPU's (native, WebGPU): Flutter leaves them out.
      case 'fog':
        final s = math_.max(0.0, a.length > 1 && a[1] is num ? (a[1] as num).toDouble() : 0.0), e = a.length > 2 && a[2] is num ? (a[2] as num).toDouble() : 0.0;
        fog = a.isNotEmpty && a[0] is String && a[0] != 'none' && e > s ? (rgba(a[0]).sublist(0, 3), s, e) : null;
        return null;
      case 'skyLight':
        skyLight = a.isNotEmpty && a[0] is String && a[0] != 'none' && a.length > 1 && a[1] is String ? (rgba(a[0]).sublist(0, 3), rgba(a[1]).sublist(0, 3), (a.length > 2 && a[2] is num ? (a[2] as num).toDouble() : 0.35).clamp(0.0, 1.0)) : null;
        return null;
      case 'occlusion':
      case 'bounce':
      case 'shadowArea':
      case 'antialias':
      case 'decal':
      case 'filtering':
      case 'volumetric':
      case 'probe':
      case 'grade':
      case 'sky':
      case 'bloom':
      case 'tonemap':
      case 'exposure':
        return null;
      case 'shadows':
        shadows = a.isNotEmpty && a[0] != null && a[0] != false;
        if (!shadows) {
          _planes = [];
          _casters = [];
          _blockers = [];
        }
      case 'material':
        final f = a.length > 1 && a[1] is Map ? a[1] as Map : const {};
        final picture = f['picture'] is String && (f['picture'] as String).isNotEmpty ? f['picture'] as String : null;
        double num_(String k, double d) => f[k] is num ? (f[k] as num).toDouble() : d;
        final c = f['color'] is String ? [...rgba(f['color'])] : picture != null ? [1.0, 1.0, 1.0, 1.0] : [0.8, 0.8, 0.8, 1.0];
        c[3] *= num_('opacity', 1).clamp(0.0, 1.0);
        // "transmission" (glass that bends what's behind it, natively and on
        // WebGPU) is see-through here, unbent.
        c[3] *= 1.0 - 0.6 * num_('transmission', 0).clamp(0.0, 1.0);
        // "emissive": a strength (its own colour glows that much), or the colour it glows.
        final glow = f['emissive'] is String
            ? [for (var k = 0; k < 3; k++) c[k] > 0.02 ? math_.min(4.0, rgba(f['emissive'])[k] / c[k]) : rgba(f['emissive'])[k]]
            : [for (var k = 0; k < 3; k++) math_.max(0.0, num_('emissive', 0))];
        materials['${a[0]}'] = Mat3(c, picture, math_.max(0.0, num_('repeat', 0)), num_('roughness', 0.5).clamp(0.0, 1.0), num_('metalness', 0).clamp(0.0, 1.0), glow);
      case 'cube':
        final s = n(3, 1);
        final mid = [n(0, 0), n(1, 0), n(2, 0)];
        final t = _placed3(boxTris(mid, [s, s, s], n(5, 0), g(4), rep(4))), at = _at3(mid);
        cast(t, at);
        _surface = surf(4);
        emit(t, col(4), pic(4), w, h, at);
      case 'box':
        final mid = [n(0, 0), n(1, 0), n(2, 0)];
        final t = _placed3(boxTris(mid, [n(3, 1), n(4, 1), n(5, 1)], n(7, 0), g(6), rep(6))), at = _at3(mid);
        cast(t, at);
        _surface = surf(6);
        emit(t, col(6), pic(6), w, h, at);
      case 'sphere':
        final mid = [n(0, 0), n(1, 0), n(2, 0)];
        final r = n(3, 1);
        var t = sphereTris(mid, r);
        // A repeating picture goes round it by its circumference, and over it by half that.
        if (rep(4) > 0) {
          final su = _times(2 * math_.pi * r, rep(4)), sv = _times(math_.pi * r, rep(4));
          t = [for (final f in t) Face3(f.p, [for (final q in f.uv) [q[0] * su, q[1] * sv]], f.n)];
        }
        t = _placed3(t);
        final at = _at3(mid);
        cast(t, at);
        _surface = surf(4);
        emit(t, col(4), pic(4), w, h, at);
      case 'plane':
        final x = n(0, 0), y = n(1, 0), z = n(2, 0), hw = n(3, 10) / 2, hd = n(4, 10) / 2;
        // The picture's top is the far side (towards -z).
        final out = <Face3>[];
        // A plane under fog is cut into pieces about a third of the fog's band
        // across (at most 8): smooth fog without many more triangles.
        final f = fog;
        final gp = math_.max(g(5), f == null ? 1 : (2 * math_.max(hw, hd) / ((f.$3 - f.$2) / 3)).ceil().clamp(1, 8));
        quad([x - hw, y, z + hd], [x + hw, y, z + hd], [x + hw, y, z - hd], [x - hw, y, z - hd], gp, out, rep(5));
        _surface = surf(5);
        // Tilted or moved by game.rotate and the rest: a flat shape like any
        // other (it casts a shadow; the ground's shadows don't fall on it).
        if (_turned3) {
          final t = _pieces(_placed3(out));
          cast(t);
          emit(t, col(5), pic(5), w, h);
          break;
        }
        emit(out, col(5), pic(5), w, h);
        if (shadows && hw > 0 && hd > 0) _planes.add(_Plane3([x, y, z], [hw, hd], col(5), pic(5), gp, [_times(2 * hw, rep(5)), _times(2 * hd, rep(5))], surf(5)));
      case 'pose':
        final file = '${a[0]}';
        if (a.length < 2 || a[1] == null) {
          _poses.remove(file);
        } else {
          _poses[file] = (show(a[1]), n(2, 0));
        }
      case 'animations':
        final loaded = _load(file: '${a[0]}', model: model);
        return [for (final an in loaded?.$2?.animations ?? const <GltfAnimation>[]) an.name];
      case 'model':
        final file = '${a[0]}';
        final loaded = _load(file: file, model: model);
        if (loaded == null) return null;
        final parts = _posed(file, loaded);
        final x = n(1, 0), y = n(2, 0), z = n(3, 0), k = n(4, 1), sn = math_.sin(n(5, 0)), cs = math_.cos(n(5, 0));
        P3 place(P3 p) => [x + p[0] * k * cs + p[2] * k * sn, y + p[1] * k, z - p[0] * k * sn + p[2] * k * cs];
        // A colour (or picture) in the call is the whole model's.
        final given = a.length > 6 && a[6] != null;
        for (final part in parts) {
          P3 turn(P3 v) => [v[0] * cs + v[2] * sn, v[1], -v[0] * sn + v[2] * cs];
          final moved = _placed3([for (final t in part.tris) Face3([for (final p in t.p) place(p)], t.uv, t.n == null ? null : [for (final v in t.n!) turn(v)])]);
          cast(moved);
          if (given) {
            _surface = surf(6);
            emit(moved, col(6), pic(6), w, h);
          } else {
            _surface = (1, 0);
            emit(moved, part.rgba, part.file ?? part.key, w, h);
          }
        }
    }
    _surface = (1, 0);
    _glow = const [0, 0, 0];
    return null;
  }

  /// Models loaded so far: at rest, and a glTF model as read, to pose.
  final Map<String, (List<Part3>, GltfModel?)> _models = {};

  /// Each model's animation (as the program named it) and time: game.pose.
  final Map<String, (String, double)> _poses = {};

  (List<Part3>, GltfModel?)? _load({required String file, required Object? Function(String) model}) {
    final have = _models[file];
    if (have != null) return have;
    final src = model(file);
    if (src == null) return null;
    final (List<Part3>, GltfModel?) loaded;
    try {
      if (isGltf(file)) {
        final m = loadGltf(file, src as Uint8List, (f) => model(f) as Uint8List?);
        loaded = (m.pose(), m);
      } else {
        loaded = ([Part3(parseObj(src as String), const [0.8, 0.8, 0.8, 1.0])], null);
      }
    } on _Pending {
      return null;
    }
    _models[file] = loaded;
    for (final m in loaded.$2?.meshes ?? const <List<GltfPrim>>[]) {
      for (final p in m) {
        if (p.key != null && p.bytes != null) embedded[p.key!] = p.bytes!;
      }
    }
    return loaded;
  }

  /// Whether the model `file` has loaded (asking starts loading it).
  bool loadedModel(String file, Object? Function(String) model) => _load(file: file, model: model) != null;

  List<Part3> _posed(String file, (List<Part3>, GltfModel?) loaded) {
    final p = _poses[file];
    if (p == null) return loaded.$1;
    final m = loaded.$2;
    if (m == null) panic("the model $file has no animations (a glTF model can have them; an OBJ file can't)");
    final k = m.animation(p.$1);
    if (k == null) {
      final names = [for (final a in m.animations) a.name];
      panic(names.isEmpty ? 'the model $file has no animations' : 'the model $file has no animation `${p.$1}` (it has ${names.join(', ')})');
    }
    return m.pose(k, p.$2);
  }
}

List<dynamic> _list(dynamic v) => v is List ? v : v is Iterable ? v.toList() : (v is Map ? v.keys.toList() : [v]);

// ---------- a game's components (game.ui) ----------
// The same rules as the native runtime (elysium-rt/src/game_ui.rs, laid out
// there by Taffy) and the JavaScript one: Column stacks and stretches, Row
// lines up and centres, spacing is the gap; padding, width and height
// (outer) on any view; Text is `size` tall and 0.6 of it wide per letter; a
// Button is its label at 16 plus 16 on each side and 10 above and below; a
// Spacer takes its size, or an equal share of what's left; nothing shrinks.
// The program registers each component with three closures (its own file
// can call `__set_props`, which Dart keeps private to it).

class _UiView {
  final String name;
  final Map a;
  final List values;
  final List<_UiView> children;
  final Map on;
  _UiView(this.name, this.a, this.values, this.children, this.on);
}

final Map<String, List<Function>> _uiMakers = {};
final Map<String, (String, dynamic)> _uiInstances = {};

dynamic _uiRender(String cls, dynamic props, String place, Map<String, (String, dynamic)> seen) {
  final m = _uiMakers[cls];
  if (m == null) panic('there is no component `$cls`');
  final old = _uiInstances[place];
  dynamic obj;
  if (old != null && old.$1 == cls) {
    obj = old.$2;
    m[1](obj, props);
  } else {
    obj = m[0](props);
  }
  seen[place] = (cls, obj);
  return m[2](obj);
}

_UiView? _uiResolve(dynamic v, String place, Map<String, (String, dynamic)> seen) {
  if (v == null) return null;
  final t = v['t'];
  if (t == 'comp') return _uiResolve(_uiRender('${v['cls']}', v['props'], place, seen), '$place.${v['cls']}', seen);
  if (t != 'el') panic('a view must be a view or a component, not `$t`');
  final children = <_UiView>[];
  final keys = <String>{};
  final cs = _list(v['children']);
  for (var i = 0; i < cs.length; i++) {
    final c = cs[i];
    var at = '$place/$i';
    if (c is Map && c['key'] != null) {
      final k = '$place/#${show(c['key'])}';
      if (keys.add(k)) at = k;
    }
    final r = _uiResolve(c, at, seen);
    if (r != null) children.add(r);
  }
  return _UiView('${v['name']}', (v['a'] as Map?) ?? {}, _list(v['values'] ?? []), children, (v['on'] as Map?) ?? {});
}

_UiView? _uiTree(String cls, dynamic props) {
  final seen = <String, (String, dynamic)>{};
  final place = '.$cls';
  final view = _uiResolve(_uiRender(cls, props, place, seen), '$place.$cls', seen);
  _uiInstances.removeWhere((p, _) => p == place || p.startsWith('$place.') || p.startsWith('$place/'));
  _uiInstances.addAll(seen);
  return view;
}

/// The Slider being dragged and the TextField typed into: component and
/// place in the walk (`Menu#3`).
String? _uiGrabbed, _uiFocused;

/// Whether a game menu's TextField has the typing (the keyboard is wanted).
bool get uiTyping => _uiFocused != null;

const _uiContainers = {'Column', 'Row', 'Card', 'ListView', 'Screen', 'ScrollView', 'Stack'};
String _uiText(dynamic v) => v is String ? v : show(v);
double? _uiNum(dynamic v) => v is num ? v.toDouble() : null;
String _uiLabel(_UiView v) => v.a['label'] != null ? _uiText(v.a['label']) : (v.values.isNotEmpty ? _uiText(v.values[0]) : '');
String _uiSrc(_UiView v) => v.a['src'] != null ? _uiText(v.a['src']) : (v.values.isNotEmpty ? _uiText(v.values[0]) : '');
double _uiSize(_UiView v) => _uiNum(v.a['size']) ?? 16;
double _uiPad(_UiView v) => _uiNum(v.a['padding']) ?? (v.name == 'Card' ? 12 : 0);
bool _uiGrows(_UiView v) => v.name == 'Spacer' && _uiNum(v.a['size']) == null;

/// The size of a picture in the game's assets, where it's loaded (a Flutter app sets this).
(double, double)? Function(String name)? gameImageSize;

/// The window's size in logical pixels: (0, 0) without one (a program on
/// the command line). The Flutter app sets it.
(double, double) Function() screenSize = () => (0.0, 0.0);

/// The rest of the window's shape, as the Flutter app reads it: `safe`
/// ({top, bottom, left, right}), `keyboard` (its height) and `fold`
/// ({state, angle, panels, hinges}), all in logical pixels.
Map<String, dynamic> Function() screenShape = () => const {};

/// A Text's lines: with a `width` it wraps at spaces to fit inside it (a
/// word longer than a line is cut).
/// How wide text is at a size, in the font the game draws with (game.font).
double _uiWidth(String s, double size) => (modules['game']!['textWidth']!([s, size]) as num).toDouble();

List<String> _uiLines(_UiView v) {
  final t = v.values.map(_uiText).join();
  final w = _uiNum(v.a['width']);
  if (w == null) return [t];
  final s = _uiSize(v);
  // As wide as the font draws it, with a hair to spare.
  final room = w - 2 * _uiPad(v) + s * 0.6e-6;
  bool fits(String x) => _uiWidth(x, s) <= room;
  final out = <String>[];
  for (final para in t.split('\n')) {
    var line = '';
    for (final w0 in para.split(' ')) {
      var word = w0.runes.toList();
      while (!fits(String.fromCharCodes(word)) && word.length > 1) {
        if (line.isNotEmpty) {
          out.add(line);
          line = '';
        }
        var n = 1;
        while (n < word.length && fits(String.fromCharCodes(word.sublist(0, n + 1)))) {
          n++;
        }
        out.add(String.fromCharCodes(word.sublist(0, n)));
        word = word.sublist(n);
      }
      final ws = String.fromCharCodes(word);
      final next = line.isEmpty ? ws : '$line $ws';
      if (fits(next) || line.isEmpty) {
        line = next;
      } else {
        out.add(line);
        line = ws;
      }
    }
    out.add(line);
  }
  return out;
}

double _uiLineGap(double s) => s * 1.25;

(double, double) _uiContent(_UiView v) {
  switch (v.name) {
    case 'Text':
      final s = _uiSize(v), ls = _uiLines(v);
      final widest = ls.map((l) => _uiWidth(l, s)).fold(0.0, (a, b) => a > b ? a : b);
      return (widest, s + (ls.length - 1) * _uiLineGap(s));
    case 'Button':
      return (_uiWidth(_uiLabel(v), 16) + 32, 36);
    case 'Slider':
      return (160, 20);
    case 'Switch':
      return (44, 24);
    case 'TextField':
      return (160, 32);
    case 'Image':
      return gameImageSize?.call(_uiSrc(v)) ?? (0, 0);
  }
  return (0, 0);
}

(double, double) _uiMeasure(_UiView v, bool inColumn) {
  final p = _uiPad(v);
  double w, h;
  if (_uiContainers.contains(v.name)) {
    final row = v.name == 'Row' || (v.name == 'ScrollView' && v.a['horizontal'] == true);
    final gap = _uiNum(v.a['spacing']) ?? 0;
    double main = 0, cross = 0;
    for (var i = 0; i < v.children.length; i++) {
      final c = v.children[i];
      final (cw, ch) = _uiMeasure(c, !row);
      final (m, x) = row ? (cw, ch) : (ch, cw);
      main += (_uiGrows(c) ? 0 : m) + (i > 0 ? gap : 0);
      if (x > cross) cross = x;
    }
    (w, h) = row ? (main, cross) : (cross, main);
  } else if (v.name == 'Spacer') {
    final s = _uiNum(v.a['size']);
    (w, h) = s == null ? (0.0, 0.0) : (inColumn ? (0.0, s) : (s, 0.0));
  } else {
    (w, h) = _uiContent(v);
  }
  return (_uiNum(v.a['width']) ?? w + 2 * p, _uiNum(v.a['height']) ?? h + 2 * p);
}

void _uiPlace(_UiView v, double x, double y, double w, double h, List<(_UiView, double, double, double, double)> out) {
  out.add((v, x, y, w, h));
  if (!_uiContainers.contains(v.name)) return;
  final p = _uiPad(v), row = v.name == 'Row' || (v.name == 'ScrollView' && v.a['horizontal'] == true), gap = _uiNum(v.a['spacing']) ?? 0;
  final (ix, iy, iw, ih) = (x + p, y + p, w - 2 * p, h - 2 * p);
  final sizes = [for (final c in v.children) _uiMeasure(c, !row)];
  var used = gap * (v.children.isEmpty ? 0 : v.children.length - 1);
  var growers = 0;
  for (var i = 0; i < v.children.length; i++) {
    if (_uiGrows(v.children[i])) {
      growers++;
    } else {
      used += row ? sizes[i].$1 : sizes[i].$2;
    }
  }
  final room = (row ? iw : ih) - used;
  final share = growers > 0 ? (room > 0 ? room : 0) / growers : 0.0;
  var at = row ? ix : iy;
  for (var i = 0; i < v.children.length; i++) {
    final c = v.children[i];
    final (cw, ch) = sizes[i];
    if (row) {
      final w2 = _uiGrows(c) ? share : cw;
      _uiPlace(c, at, iy + (ih - ch) / 2, w2, ch, out);
      at += w2 + gap;
    } else {
      final h2 = _uiGrows(c) ? share : ch;
      _uiPlace(c, ix, at, _uiNum(c.a['width']) ?? iw, h2, out);
      at += h2 + gap;
    }
  }
}

List<(_UiView, double, double, double, double)> _uiLayout(_UiView view, double x, double y, double? w, double? h) {
  final (mw, mh) = _uiMeasure(view, true);
  final out = <(_UiView, double, double, double, double)>[];
  _uiPlace(view, x, y, w ?? mw, h ?? mh, out);
  return out;
}

dynamic _uiArg(List a, int i) => a.length > i ? a[i] : null;
// A width or height: 0 (or none) means the view's own size.
double? _uiSizeArg(List a, int i) {
  final n = _uiNum(_uiArg(a, i));
  return n != null && n > 0 ? n : null;
}

/// `game.ui`, `game.uiLayout` and the registry, on every Dart target. It
/// draws and reads the pointer through `modules['game']`, so a Flutter app's
/// game module (which spreads these in) is the one it draws on.
/// A colour lighter (k > 0, toward white) or darker (k < 0, toward black),
/// as hex; names as the game draws them.
/// A key of the app's theme in the mode the system shows (set by the UI
/// runtime's `theme`): a game's roles and `game.ui`'s colours.
dynamic Function(String key)? uiThemeValue;

/// A colour role's colour (`"primary"` → `"#1f3a5f"`), when the theme has it.
String? _uiRole(dynamic c) {
  if (c is! String || c.startsWith('#') || uiThemeValue == null) return null;
  final v = uiThemeValue!(c);
  return v is String ? v : null;
}

/// The role when the theme has it, else the colour views have without one.
String _uiThemed(String role, String fallback) => _uiRole(role) != null ? role : fallback;

String _uiVariant(_UiView v) => v.a['variant'] is String && (v.a['variant'] as String).isNotEmpty ? v.a['variant'] as String : 'primary';

String _uiOn(String role) => 'on${role[0].toUpperCase()}${role.substring(1)}';

double _uiThemeRadius(_UiView v) => (v.a['radius'] as num?)?.toDouble() ?? (uiThemeValue?.call('radius') as num?)?.toDouble() ?? 0.0;

String _uiShade(dynamic c, double k) {
  c = _uiRole(c) ?? c;
  const named = {
    'red': 'e53935', 'green': '43a047', 'blue': '1e88e5', 'black': '000000', 'white': 'ffffff',
    'grey': '9e9e9e', 'gray': '9e9e9e', 'orange': 'fb8c00', 'yellow': 'fdd835', 'purple': '8e24aa',
    'pink': 'd81b60', 'teal': '00897b', 'transparent': '00000000',
  };
  final s = '$c';
  var h = named[s.toLowerCase()] ?? (s.startsWith('#') ? s.substring(1) : s);
  if (h.length == 3 || h.length == 4) h = h.split('').map((x) => x + x).join();
  if (h.length < 6 || int.tryParse(h.substring(0, 6), radix: 16) == null) return s;
  final t = k > 0 ? 255 : 0, a = k.abs();
  String part(int i) {
    final v = int.parse(h.substring(i, i + 2), radix: 16);
    return (v + (t - v) * a).round().toRadixString(16).padLeft(2, '0');
  }
  return '#${part(0)}${part(2)}${part(4)}${h.substring(6)}';
}

final Map<String, dynamic Function(List<dynamic>)> gameUi = {
  'component': (a) {
    _uiMakers['${a[0]}'] = [a[1] as Function, a[2] as Function, a[3] as Function];
    return null;
  },
  'ui': (a) {
    final props = _uiArg(a, 5);
    final view = _uiTree('${a[0]}', props is Map ? props : <String, dynamic>{});
    if (view == null) return null;
    final g = modules['game']!;
    final name = '${a[0]}';
    final mx = _uiNum(g['mouseX']!([])) ?? 0, my = _uiNum(g['mouseY']!([])) ?? 0;
    final pressed = g['mousePressed']!([]) == true;
    if (g['mouseDown']!([]) != true) _uiGrabbed = null;
    final mine = (String? id) => id != null && id.startsWith('$name#');
    final typed = mine(_uiFocused) ? '${g['_typed']?.call([]) ?? ''}' : '';
    Function? clicked;
    var used = false, focusHere = false;
    final calls = <(Function, dynamic)>[];
    final boxes = _uiLayout(view, _uiNum(_uiArg(a, 1)) ?? 0, _uiNum(_uiArg(a, 2)) ?? 0, _uiSizeArg(a, 3), _uiSizeArg(a, 4));
    for (var i = 0; i < boxes.length; i++) {
      final (v, bx, by, bw, bh) = boxes[i];
      final id = '$name#$i', on = v.a['enabled'] != false;
      final answers = v.on['onClick'] is Function && on;
      final over = mx >= bx && mx < bx + bw && my >= by && my < by + bh;
      if (answers && over) clicked = v.on['onClick'] as Function;
      // The pointer over what answers (the innermost wins); a text cursor over a text field.
      if (on && over) {
        final want = v.name == 'TextField' ? 'text' : (v.name == 'Slider' || v.name == 'Switch' || v.name == 'Checkbox' || answers) ? 'pointer' : '';
        if (want.isNotEmpty) g['_wantCursor']?.call([want]);
      }
      final change = v.on['onChange'];
      if ((v.name == 'Slider' || v.name == 'Switch' || v.name == 'TextField') && on && pressed && over) {
        used = true;
        if (v.name == 'Slider') _uiGrabbed = id;
        if (v.name == 'Switch' && change is Function) calls.add((change, v.a['on'] != true));
        if (v.name == 'TextField') {
          _uiFocused = id;
          focusHere = true;
        }
      }
      if (v.name == 'Slider') {
        final lo = _uiNum(v.a['min']) ?? 0, hi = _uiNum(v.a['max']) ?? 1;
        final val = (_uiNum(v.a['value']) ?? lo).clamp(lo, hi).toDouble();
        if (_uiGrabbed == id && change is Function) {
          final next = (lo + (mx - bx - 8) / (bw - 16 < 1 ? 1 : bw - 16) * (hi - lo)).clamp(lo, hi).toDouble();
          if (next != val) calls.add((change, next));
        }
        final at = bx + 8 + (hi > lo ? (val - lo) / (hi - lo) : 0) * (bw - 16), cy = by + bh / 2;
        g['rect']!([bx + 8, cy - 2, bw - 16, 4.0, '#4b5563']);
        g['rect']!([bx + 8, cy - 2, at - bx - 8, 4.0, v.a['color'] ?? _uiThemed('primary', '#3b82f6')]);
        g['circle']!([at, cy, 8.0, _uiGrabbed == id ? '#bfdbfe' : '#ffffff']);
        continue;
      }
      if (v.name == 'Switch') {
        final lit = v.a['on'] == true;
        g['rect']!([bx, by, bw, bh, lit ? (v.a['color'] ?? _uiThemed('primary', '#3b82f6')) : '#4b5563']);
        g['circle']!([lit ? bx + bw - bh / 2 : bx + bh / 2, by + bh / 2, bh / 2 - 3, '#ffffff']);
        continue;
      }
      if (v.name == 'TextField') {
        final old = v.a['value'] == null ? '' : _uiText(v.a['value']);
        final focused = _uiFocused == id;
        var value = old;
        if (focused && on && typed.isNotEmpty) {
          for (final r in typed.runes) {
            final ch = String.fromCharCode(r);
            if (ch == '\b') {
              final rs = value.runes.toList();
              if (rs.isNotEmpty) value = String.fromCharCodes(rs.sublist(0, rs.length - 1));
            } else if (ch == '\n') {
              final submit = v.on['onSubmit'];
              if (submit is Function) calls.add((submit, value));
            } else {
              value += ch;
            }
          }
          if (value != old && change is Function) calls.add((change, value));
        }
        g['rect']!([bx, by, bw, bh, v.a['background'] ?? _uiThemed('surface', '#1f2230')]);
        g['rect']!([bx, by + bh - 2, bw, 2.0, focused ? _uiThemed('primary', '#3b82f6') : _uiThemed('border', '#4b5563')]);
        // What fits: the end of the text, so the caret's side shows.
        // (One letter's room is kept for the caret.)
        final room = bw - 16 - _uiWidth('M', 16) + 16 * 0.6e-6;
        final chars = value.runes.toList();
        var from = chars.length;
        while (from > 0 && _uiWidth(String.fromCharCodes(chars.sublist(from - 1)), 16) <= room) {
          from--;
        }
        final shown = String.fromCharCodes(chars.sublist(from));
        if (shown.isNotEmpty) {
          g['text']!([shown, bx + 8, by + 8, 16.0, v.a['color'] ?? _uiThemed('text', '#e8e6f0')]);
        } else if (v.a['placeholder'] != null) {
          final all = _uiText(v.a['placeholder']).runes.toList();
          var n = 0;
          while (n < all.length && _uiWidth(String.fromCharCodes(all.sublist(0, n + 1)), 16) <= bw - 16 + 16 * 0.6e-6) {
            n++;
          }
          g['text']!([String.fromCharCodes(all.sublist(0, n)), bx + 8, by + 8, 16.0, '#6b7280']);
        }
        if (focused) g['rect']!([bx + 8 + _uiWidth(shown, 16), by + 7, 2.0, 18.0, '#e8e6f0']);
        continue;
      }
      var bg = v.a['background'] ??
          (v.name == 'Card' ? _uiThemed('surface', '#24273a') : v.name == 'Button' ? (v.a['enabled'] == false ? '#4b5563' : _uiThemed(_uiVariant(v), '#3b82f6')) : null);
      // Anything that answers a click lightens under the pointer and darkens while pressed, whatever its colour.
      if (bg != null && answers && over) bg = _uiShade(bg, g['mouseDown']!([]) == true ? -0.12 : 0.18);
      // Rounded corners, a shadow under it, a line around it.
      final r0 = v.name == 'Card' || v.name == 'Button' ? _uiThemeRadius(v) : (v.a['radius'] as num?)?.toDouble() ?? 0.0;
      final radius = math_.min(math_.max(0.0, r0), math_.min(bw, bh) / 2);
      final lift = ((v.a['shadow'] as num?)?.toDouble() ?? 0.0).clamp(0.0, 4.0).toDouble();
      final line = v.a['border'] is String ? (v.a['border'] as String).trim().split(RegExp(r'\s+')) : const <String>[];
      final lw = line.isEmpty || line[0].isEmpty ? null : (double.tryParse(line[0]) ?? 1.0);
      final lc = lw == null ? null : (double.tryParse(line[0]) == null ? line[0] : (line.length > 1 ? line[1] : '#000000'));
      if (radius > 0 || lift > 0 || lw != null) {
        if (lift > 0) g['_rrect']?.call([bx, by + lift, bw, bh, radius, '#000000${((0.08 + lift * 0.03) * 255).round().toRadixString(16).padLeft(2, '0')}', null, null]);
        g['_rrect']?.call([bx, by, bw, bh, radius, bg, lw, lc]);
      } else if (bg != null) {
        g['rect']!([bx, by, bw, bh, bg]);
      }
      final p = _uiPad(v);
      if (v.name == 'Text') {
        final ls = _uiLines(v);
        for (var k = 0; k < ls.length; k++) {
          g['text']!([ls[k], bx + p, by + p + k * _uiLineGap(_uiSize(v)), _uiSize(v), v.a['color'] ?? _uiThemed('text', '#e8e6f0')]);
        }
      }
      if (v.name == 'Button') {
        final t = _uiLabel(v);
        g['text']!([t, bx + (bw - _uiWidth(t, 16)) / 2, by + (bh - 16) / 2, 16, v.a['color'] ?? _uiThemed(_uiOn(_uiVariant(v)), '#ffffff')]);
      }
      if (v.name == 'Image') g['image']!([_uiSrc(v), bx + p, by + p, bw - 2 * p, bh - 2 * p]);
    }
    // A press outside this component's TextField takes the typing away from it.
    if (pressed && !focusHere && mine(_uiFocused)) _uiFocused = null;
    for (final (f, value) in calls) {
      f(value);
    }
    if (pressed && !used && clicked != null) {
      clicked(null);
      used = true;
    }
    if (used) g['_used']?.call([]);
    return null;
  },
  'uiLayout': (a) {
    final props = _uiArg(a, 3);
    final view = _uiTree('${a[0]}', props is Map ? props : <String, dynamic>{});
    if (view == null) return <dynamic>[];
    double r(double n) => (n * 1000).roundToDouble() / 1000;
    return [
      for (final (v, x, y, w, h) in _uiLayout(view, 0, 0, _uiSizeArg(a, 1), _uiSizeArg(a, 2)))
        <String, dynamic>{'view': v.name, 'x': r(x), 'y': r(y), 'w': r(w), 'h': r(h)}
    ];
  },
};

/// `fs.readFile(p)` → `call("fs", "readFile", [p])`.
dynamic call(String module, String name, List<dynamic> args) {
  final m = modules[module];
  final f = m == null ? null : m[name];
  if (f == null) panic('$module.$name isn\'t available on the Dart target yet');
  return f(args);
}

/// `math.pi`: module values.
dynamic modValue(String module, String name) {
  if (module == 'math') {
    if (name == 'pi' || name == 'PI') return math_.pi;
    if (name == 'e' || name == 'E') return math_.e;
  }
  final f = modules[module]?[name];
  if (f != null) return (List<dynamic> a) => f(a);
  panic('$module has no `$name`');
}

bool _tryBool(void Function() f) {
  try {
    f();
    return true;
  } catch (_) {
    return false;
  }
}

final _random = math_.Random();
final Map<String, String> _env = {};
final Map<String, Map<dynamic, dynamic>> _dicts = {};
var _dictCount = 0;
var _uniqueCount = 0;

Map<dynamic, dynamic> _dictOf(dynamic h) {
  final d = _dicts[h];
  if (d == null) panic('no dict ${show(h, true)} (it was freed or never created)');
  return d;
}

List<dynamic> _asList(dynamic v) => v is String ? ((jsonParse(v) ?? <dynamic>[]) as List) : (v is List ? v : <dynamic>[]);

DateTime _d(dynamic t) => DateTime.fromMillisecondsSinceEpoch((t as int) * 1000);
String _iso(dynamic t) => DateTime.fromMillisecondsSinceEpoch((t as int) * 1000, isUtc: true).toIso8601String();

// ---------- JSON ----------
dynamic jsonParse(dynamic s) {
  try {
    return _fromJson(cv.jsonDecode('$s'));
  } catch (_) {
    return null;
  }
}

dynamic _fromJson(dynamic v) {
  if (v is List) return <dynamic>[...v.map(_fromJson)];
  if (v is Map) return <String, dynamic>{for (final e in v.entries) '${e.key}': _fromJson(e.value)};
  return v;
}

String jsonStringify(dynamic v) {
  if (v == null) return 'null';
  if (v is bool) return '$v';
  if (v is int) return '$v';
  if (v is double) {
    if (!v.isFinite) return 'null';
    return v == v.truncateToDouble() && v.abs() < 1e21 ? v.toInt().toString() : v.toString();
  }
  if (v is String) return cv.jsonEncode(v);
  if (v is List) return '[${v.map(jsonStringify).join(',')}]';
  if (v is Set) return '[${v.map(jsonStringify).join(',')}]';
  if (v is Map) return '{${v.entries.map((e) => '${cv.jsonEncode('${e.key}')}:${jsonStringify(e.value)}').join(',')}}';
  if (v is Obj) return jsonStringify(v.$fields());
  if (v is Result) return v.ok ? '{"\$result":"ok","value":${jsonStringify(v.value)}}' : '{"\$result":"err","error":${jsonStringify(v.error)}}';
  if (v is Variant) return '{"\$enum":${cv.jsonEncode(v.enumName)},"\$tag":${cv.jsonEncode(v.tag)}}';
  if (v is Exc) return '{"\$exception":true,"message":${cv.jsonEncode(v.message)}}';
  return 'null';
}

// ---------- bytes ----------
// Strings are text (UTF-8 when encoded). Decoding bytes that aren't text
// gives a string of byte values, which the encoders write back as those bytes.
final Set<String> _binary = {};

Uint8List bytesOf(dynamic v) {
  final s = '$v';
  if (_binary.contains(s)) return Uint8List.fromList(s.codeUnits);
  return Uint8List.fromList(cv.utf8.encode(s));
}

String fromBytes(List<int> b) {
  try {
    return cv.utf8.decode(b);
  } catch (_) {
    final s = String.fromCharCodes(b);
    if (_binary.length > 10000) _binary.clear();
    _binary.add(s);
    return s;
  }
}

String _hex(List<int> b) => b.map((x) => x.toRadixString(16).padLeft(2, '0')).join();

String _encode(List<int> b, String enc) {
  if (enc == 'hex') return _hex(b);
  final s = cv.base64Encode(b);
  return enc == 'base64url' ? s.replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '') : s;
}

Uint8List? _fromB64(dynamic v) {
  var s = '$v'.replaceAll('-', '+').replaceAll('_', '/');
  if (!RegExp(r'^[A-Za-z0-9+/]*={0,2}$').hasMatch(s)) return null;
  s = s.replaceAll('=', '');
  s = s.padRight((s.length + 3) ~/ 4 * 4, '=');
  try {
    return cv.base64Decode(s);
  } catch (_) {
    return null;
  }
}

String uuid() {
  final r = math_.Random.secure();
  final b = List<int>.generate(16, (_) => r.nextInt(256));
  b[6] = (b[6] & 0x0f) | 0x40;
  b[8] = (b[8] & 0x3f) | 0x80;
  final h = _hex(b);
  return '${h.substring(0, 8)}-${h.substring(8, 12)}-${h.substring(12, 16)}-${h.substring(16, 20)}-${h.substring(20)}';
}

// ---------- hashing (no packages needed) ----------
const List<int> _k256 = [
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
  0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
  0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
  0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
  0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
  0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
  0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

int _rotr(int x, int n) => ((x >> n) | (x << (32 - n))) & 0xffffffff;

Uint8List sha256(List<int> msg) {
  final h = <int>[0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
  final bitLen = msg.length * 8;
  final data = <int>[...msg, 0x80];
  while (data.length % 64 != 56) {
    data.add(0);
  }
  for (var i = 7; i >= 0; i--) {
    data.add((bitLen >> (i * 8)) & 0xff);
  }
  final w = List<int>.filled(64, 0);
  for (var off = 0; off < data.length; off += 64) {
    for (var i = 0; i < 16; i++) {
      w[i] = (data[off + 4 * i] << 24) | (data[off + 4 * i + 1] << 16) | (data[off + 4 * i + 2] << 8) | data[off + 4 * i + 3];
    }
    for (var i = 16; i < 64; i++) {
      final s0 = _rotr(w[i - 15], 7) ^ _rotr(w[i - 15], 18) ^ (w[i - 15] >> 3);
      final s1 = _rotr(w[i - 2], 17) ^ _rotr(w[i - 2], 19) ^ (w[i - 2] >> 10);
      w[i] = (w[i - 16] + s0 + w[i - 7] + s1) & 0xffffffff;
    }
    var a = h[0], b = h[1], c = h[2], d = h[3], e = h[4], f = h[5], g = h[6], hh = h[7];
    for (var i = 0; i < 64; i++) {
      final s1 = _rotr(e, 6) ^ _rotr(e, 11) ^ _rotr(e, 25);
      final ch = (e & f) ^ ((~e & 0xffffffff) & g);
      final t1 = (hh + s1 + ch + _k256[i] + w[i]) & 0xffffffff;
      final s0 = _rotr(a, 2) ^ _rotr(a, 13) ^ _rotr(a, 22);
      final maj = (a & b) ^ (a & c) ^ (b & c);
      final t2 = (s0 + maj) & 0xffffffff;
      hh = g;
      g = f;
      f = e;
      e = (d + t1) & 0xffffffff;
      d = c;
      c = b;
      b = a;
      a = (t1 + t2) & 0xffffffff;
    }
    h[0] = (h[0] + a) & 0xffffffff;
    h[1] = (h[1] + b) & 0xffffffff;
    h[2] = (h[2] + c) & 0xffffffff;
    h[3] = (h[3] + d) & 0xffffffff;
    h[4] = (h[4] + e) & 0xffffffff;
    h[5] = (h[5] + f) & 0xffffffff;
    h[6] = (h[6] + g) & 0xffffffff;
    h[7] = (h[7] + hh) & 0xffffffff;
  }
  final out = Uint8List(32);
  for (var i = 0; i < 8; i++) {
    out[4 * i] = (h[i] >> 24) & 0xff;
    out[4 * i + 1] = (h[i] >> 16) & 0xff;
    out[4 * i + 2] = (h[i] >> 8) & 0xff;
    out[4 * i + 3] = h[i] & 0xff;
  }
  return out;
}

Uint8List hmacSha256(List<int> key, List<int> msg) {
  var k = key.length > 64 ? sha256(key) : key;
  final kk = List<int>.filled(64, 0)..setRange(0, k.length, k);
  final inner = sha256([...kk.map((x) => x ^ 0x36), ...msg]);
  return sha256([...kk.map((x) => x ^ 0x5c), ...inner]);
}

Uint8List pbkdf2(List<int> password, List<int> salt, int iterations, int length) {
  final out = <int>[];
  var block = 1;
  while (out.length < length) {
    var u = hmacSha256(password, [...salt, (block >> 24) & 0xff, (block >> 16) & 0xff, (block >> 8) & 0xff, block & 0xff]);
    final t = Uint8List.fromList(u);
    for (var i = 1; i < iterations; i++) {
      u = hmacSha256(password, u);
      for (var j = 0; j < t.length; j++) {
        t[j] ^= u[j];
      }
    }
    out.addAll(t);
    block++;
  }
  return Uint8List.fromList(out.sublist(0, length));
}

Uint8List md5(List<int> msg) {
  const s = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
    4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
  ];
  final k = List<int>.generate(64, (i) => ((math_.sin(i + 1.0)).abs() * 4294967296.0).floor() & 0xffffffff);
  var a0 = 0x67452301, b0 = 0xefcdab89, c0 = 0x98badcfe, d0 = 0x10325476;
  final bitLen = msg.length * 8;
  final data = <int>[...msg, 0x80];
  while (data.length % 64 != 56) {
    data.add(0);
  }
  for (var i = 0; i < 8; i++) {
    data.add((bitLen >> (i * 8)) & 0xff);
  }
  int rotl(int x, int c) => ((x << c) | (x >> (32 - c))) & 0xffffffff;
  for (var off = 0; off < data.length; off += 64) {
    final m = List<int>.generate(16, (i) => data[off + 4 * i] | (data[off + 4 * i + 1] << 8) | (data[off + 4 * i + 2] << 16) | (data[off + 4 * i + 3] << 24));
    var a = a0, b = b0, c = c0, d = d0;
    for (var i = 0; i < 64; i++) {
      int f, g;
      if (i < 16) {
        f = (b & c) | ((~b & 0xffffffff) & d);
        g = i;
      } else if (i < 32) {
        f = (d & b) | ((~d & 0xffffffff) & c);
        g = (5 * i + 1) % 16;
      } else if (i < 48) {
        f = b ^ c ^ d;
        g = (3 * i + 5) % 16;
      } else {
        f = c ^ (b | (~d & 0xffffffff));
        g = (7 * i) % 16;
      }
      f = (f + a + k[i] + m[g]) & 0xffffffff;
      a = d;
      d = c;
      c = b;
      b = (b + rotl(f, s[i])) & 0xffffffff;
    }
    a0 = (a0 + a) & 0xffffffff;
    b0 = (b0 + b) & 0xffffffff;
    c0 = (c0 + c) & 0xffffffff;
    d0 = (d0 + d) & 0xffffffff;
  }
  final out = Uint8List(16);
  for (final (i, v) in [a0, b0, c0, d0].indexed) {
    for (var j = 0; j < 4; j++) {
      out[4 * i + j] = (v >> (8 * j)) & 0xff;
    }
  }
  return out;
}

// ---------- auth (everything lives in memory for the run) ----------
final Map<String, dynamic> _sessions = {}, _apiKeys = {}, _tenants = {};
final Map<dynamic, Set<dynamic>> _roles = {}, _perms = {};
var _idCount = 0;
String _newId(String p) => '${p}_${(++_idCount).toRadixString(36)}${_random.nextInt(1 << 30).toRadixString(36)}';
Set<dynamic> _setOf(Map<dynamic, Set<dynamic>> m, dynamic k) => m.putIfAbsent(k, () => <dynamic>{});
String _b64url(String s) => _encode(cv.utf8.encode(s), 'base64url');

final Map<String, Fn> _auth = {
  'sha256': (a) => _hex(sha256(bytesOf(a[0]))),
  'md5': (a) => _hex(md5(bytesOf(a[0]))),
  'hashPassword': (a) => _hex(sha256(bytesOf(a[0]))),
  'verifyPassword': (a) => _hex(sha256(bytesOf(a[0]))) == a[1],
  'jwtSign': (a) {
    final head = _b64url('{"alg":"HS256","typ":"JWT"}');
    final body = _b64url(a[1] is String ? a[1] : jsonStringify(a[1]));
    return '$head.$body.${_encode(hmacSha256(bytesOf(a[0]), bytesOf('$head.$body')), 'base64url')}';
  },
  'jwtVerify': (a) {
    final p = '${a[1]}'.split('.');
    return p.length == 3 && _encode(hmacSha256(bytesOf(a[0]), bytesOf('${p[0]}.${p[1]}')), 'base64url') == p[2];
  },
  'jwtDecode': (a) {
    final p = '${a[0]}'.split('.');
    if (p.length < 2) return null;
    final b = _fromB64(p[1]);
    return b == null ? null : fromBytes(b);
  },
  'createSession': (a) {
    final id = _newId('session');
    _sessions[id] = a[0];
    return id;
  },
  'getSession': (a) => _sessions[a[0]],
  'destroySession': (a) => _sessions.remove(a[0]) != null,
  'grantRole': (a) => _setOf(_roles, a[0]).add(a[1]) || true,
  'revokeRole': (a) => _setOf(_roles, a[0]).remove(a[1]),
  'hasRole': (a) => _setOf(_roles, a[0]).contains(a[1]),
  'setRoles': (a) {
    _roles[a[0]] = {for (final x in a.sublist(1)) ...(x is List ? x : [x])};
    return true;
  },
  'grantPermission': (a) => _setOf(_perms, a[0]).add(a[1]) || true,
  'revokePermission': (a) => _setOf(_perms, a[0]).remove(a[1]),
  'checkPermission': (a) => _setOf(_perms, a[0]).contains(a[1]),
  'checkAccess': (a) => _setOf(_perms, a[0]).contains(a[1]) || _setOf(_roles, a[0]).any((r) => _setOf(_perms, r).contains(a[1])),
  'setPermissions': (a) {
    _perms[a[0]] = {for (final x in a.sublist(1)) ...(x is List ? x : [x])};
    return true;
  },
  'hasScope': (a) => '${a[0]}'.split(RegExp(r'[ ,]+')).contains(a[1]),
  'generateApiKey': (a) {
    final k = _newId('key');
    _apiKeys[k] = _arg(a, 0);
    return k;
  },
  'validateApiKey': (a) => _apiKeys.containsKey(a[0]),
  'createTenant': (a) {
    final id = _newId('tenant');
    _tenants[id] = a[0];
    return id;
  },
  'getTenant': (a) => _tenants[a[0]],
  'listTenants': (a) => <dynamic>[..._tenants.keys],
  'tenantContext': (a) => _tenants.containsKey(a[0]) ? a[0] : null,
};

// ---------- http ----------
// Synchronous, like the other targets: on desktops it runs `curl`. Phones
// can't block on the network, so there it is a clear error.
// `storage`: texts an app keeps between runs. A Flutter app keeps them in
// shared_preferences (elysium_storage.dart sets these); a program on a
// computer in a JSON file in the app's data folder (ELYSIUM_DATA_DIR names
// another), the same file the native target uses.
Map<String, String>? _kept;
Map<String, String> Function() storageLoad = _fileLoad;
void Function(String key, String? value, Map<String, String> all) storagePut = _filePut;

String _storageFolder() {
  final env = io.Platform.environment;
  final given = env['ELYSIUM_DATA_DIR'];
  if (given != null && given.isNotEmpty) return given;
  final script = io.Platform.script.pathSegments.isEmpty ? 'app' : io.Platform.script.pathSegments.last;
  final dot = script.lastIndexOf('.');
  // `elysium run` names it after the source file; a built program goes by
  // its own file's name.
  final app = (env['ELYSIUM_APP'] ?? '').isNotEmpty ? env['ELYSIUM_APP']! : (dot > 0 ? script.substring(0, dot) : script);
  final home = env['HOME'] ?? env['USERPROFILE'] ?? '.';
  final sep = io.Platform.pathSeparator;
  final xdg = env['XDG_DATA_HOME'];
  final base = io.Platform.isWindows
      ? (env['APPDATA'] ?? home)
      : io.Platform.isMacOS
          ? '$home/Library/Application Support'
          : (xdg != null && xdg.startsWith('/') ? xdg : '$home/.local/share');
  return '$base${sep}Elysium$sep$app';
}

String _storageFile() => '${_storageFolder()}${io.Platform.pathSeparator}storage.json';

Map<String, String> _fileLoad() {
  try {
    final o = cv.jsonDecode(io.File(_storageFile()).readAsStringSync());
    if (o is Map) return {for (final e in o.entries) if (e.value is String) '${e.key}': e.value as String};
  } catch (_) {}
  return {};
}

void _filePut(String key, String? value, Map<String, String> all) {
  final f = io.File(_storageFile());
  f.parent.createSync(recursive: true);
  final keys = all.keys.toList()..sort();
  // A new file put in place, so a crash mid-write keeps the old values.
  final fresh = io.File('${f.path}.new')..writeAsStringSync(const cv.JsonEncoder.withIndent('  ').convert({for (final k in keys) k: all[k]}));
  fresh.renameSync(f.path);
}

Map<String, String> get _store => _kept ??= storageLoad();

/// Runs `cmd args` and waits for it. Dart can't wait on a program with a
/// time limit, so on macOS and Linux a shell watchdog stops it once the time
/// is up (and leaves a mark to say so); on Windows it has no limit yet.
/// Input goes through a file, as runSync has no stdin.
Map<String, dynamic> _runProgram(String cmd, List<String> args, String? input, num secs) {
  final stamp = '${io.Directory.systemTemp.path}/elysium-run-${io.pid}-${DateTime.now().microsecondsSinceEpoch}';
  final inFile = input == null ? null : (io.File('$stamp.in')..writeAsStringSync(input));
  final late = io.File('$stamp.late');
  try {
    io.ProcessResult r;
    if (io.Platform.isWindows) {
      r = inFile == null ? io.Process.runSync(cmd, args) : io.Process.runSync('cmd', ['/c', '$cmd ${args.join(' ')} < "${inFile.path}"']);
    } else if (secs > 0 || inFile != null) {
      final script = secs > 0
          ? '"\$0" "\$@" < "\$ELY_IN" & p=\$!; ( sleep "\$ELY_SECS"; kill -9 \$p 2>/dev/null && : > "\$ELY_LATE" ) >/dev/null 2>&1 & w=\$!; wait \$p; c=\$?; kill \$w 2>/dev/null; exit \$c'
          : 'exec "\$0" "\$@" < "\$ELY_IN"';
      r = io.Process.runSync('/bin/sh', ['-c', script, cmd, ...args],
          environment: {'ELY_IN': inFile?.path ?? '/dev/null', 'ELY_SECS': '$secs', 'ELY_LATE': late.path});
      // The shell found no such program: as if it couldn't start.
      if (r.exitCode == 127 && '${r.stderr}'.contains(cmd)) {
        throw io.ProcessException(cmd, args, 'No such file or directory', 127);
      }
    } else {
      r = io.Process.runSync(cmd, args);
    }
    if (late.existsSync()) {
      return <String, dynamic>{'code': -1, 'out': '${r.stdout}', 'err': '$cmd took longer than $secs seconds and was stopped'};
    }
    return <String, dynamic>{'code': r.exitCode, 'out': '${r.stdout}', 'err': '${r.stderr}'};
  } on io.ProcessException catch (e) {
    return <String, dynamic>{'code': -1, 'out': '', 'err': "couldn't run $cmd: ${e.message}"};
  } finally {
    if (inFile != null && inFile.existsSync()) inFile.deleteSync();
    if (late.existsSync()) late.deleteSync();
  }
}

dynamic _httpSync(String method, dynamic url, dynamic body, dynamic headers) {
  final dev = RegExp(r'^__([a-z]+)__/').firstMatch('$url');
  if (dev != null) panic("${dev.group(1)!.toUpperCase()} devices can't be reached from the Dart target yet");
  if (io.Platform.isIOS || io.Platform.isAndroid) {
    panic("http calls that wait for the answer aren't available on phones yet (use the native target)");
  }
  final args = ['-sS', '-X', method, '$url'];
  if (headers is Map) {
    for (final e in headers.entries) {
      args.addAll(['-H', '${e.key}: ${e.value}']);
    }
  }
  if (body != null) args.addAll(['--data-binary', '$body']);
  try {
    final r = io.Process.runSync('curl', args);
    if (r.exitCode != 0) {
      writeErr('http $method $url failed: ${'${r.stderr}'.trim()}\n');
      return null;
    }
    return '${r.stdout}';
  } catch (e) {
    writeErr('http $method $url failed: $e\n');
    return null;
  }
}

/// `http.*` in an async func: the request runs while other work goes on (on
/// phones too). The same replies as _httpSync: nil and a note when it fails.
Future<dynamic> httpAsync(String name, List<dynamic> a) async {
  final (String method, dynamic url, dynamic body, dynamic headers) = name == 'request'
      ? ('${a[0]}'.toUpperCase(), a[1], _arg(a, 2), _arg(a, 3))
      : name == 'get' || name == 'delete'
          ? (name.toUpperCase(), a[0], null, _arg(a, 1))
          : (name.toUpperCase(), a[0], _arg(a, 1), _arg(a, 2));
  final client = io.HttpClient();
  try {
    final req = await client.openUrl(method, Uri.parse('$url'));
    if (headers is Map) {
      for (final e in headers.entries) {
        req.headers.set('${e.key}', '${e.value}');
      }
    }
    if (body != null) req.add(cv.utf8.encode('$body'));
    final res = await req.close();
    final bytes = await res.fold<List<int>>(<int>[], (x, y) => x..addAll(y));
    return cv.utf8.decode(bytes, allowMalformed: true);
  } catch (e) {
    writeErr('http $method $url failed: $e\n');
    return null;
  } finally {
    client.close();
  }
}

// ---------- workers: each worker echoes what it's sent ----------
final Map<String, List<dynamic>> _workers = {};
var _workerCount = 0;

List<dynamic> _workerOf(dynamic id) {
  final w = _workers[id];
  if (w == null) panic('no running worker ${show(id, true)}');
  return w;
}

final Map<String, Fn> _worker = {
  'create': (a) {
    final id = 'worker_${++_workerCount}';
    _workers[id] = <dynamic>[];
    return id;
  },
  'isRunning': (a) => _workers.containsKey(a[0]),
  'post': (a) {
    _workerOf(a[0]).add(a[1]);
    return true;
  },
  'receive': (a) {
    final q = _workerOf(a[0]);
    return q.isEmpty ? '' : q.removeAt(0);
  },
  'send': (a) {
    _workerOf(a[0]);
    return a[1];
  },
  'wait': (a) {
    final q = _workerOf(a[0]);
    return q.isEmpty ? '' : q.removeAt(0);
  },
  'activeCount': (a) => _workers.length,
  'terminate': (a) {
    _workers.remove(a[0]);
    return null;
  },
  'terminateAll': (a) {
    _workers.clear();
    return null;
  },
};
// ==== end of Elysium runtime ====

// ---------- `js`: JavaScript's meaning for ported code ----------

/// JavaScript's `null` is the record {"__js": "null"}; nil is `undefined`.
bool _isJsNull(dynamic v) => v is Map && v.length == 1 && v['__js'] == 'null';
bool _jsEmpty(dynamic v) => v == null || _isJsNull(v);

String _jsTypeof(dynamic v) {
  if (v == null) return 'undefined';
  if (v is bool) return 'boolean';
  if (v is num) return 'number';
  if (v is String) return 'string';
  if (v is Function) return 'function';
  return 'object';
}

bool _jsTruthy(dynamic v) {
  if (_jsEmpty(v)) return false;
  if (v is bool) return v;
  if (v is num) return v != 0 && !v.isNaN;
  if (v is String) return v.isNotEmpty;
  return true;
}

/// A number as JavaScript writes it: `100`, `1.5`, `1e+21`, `NaN`.
String _jsNumber(num x) {
  if (x is int) return x.toString();
  if (x.isNaN) return 'NaN';
  if (x.isInfinite) return x > 0 ? 'Infinity' : '-Infinity';
  if (x == 0) return '0';
  final t = x.toString();
  return t.endsWith('.0') ? t.substring(0, t.length - 2) : t;
}

String _jsStr(dynamic v) {
  if (_isJsNull(v)) return 'null';
  if (v == null) return 'undefined';
  if (v is num) return _jsNumber(v);
  if (v is List) return v.map((x) => _jsEmpty(x) ? '' : _jsStr(x)).join(',');
  if (v is Map) return '[object Object]';
  return v.toString();
}

double _jsNum(dynamic v) {
  if (_isJsNull(v)) return 0.0;
  if (v == null) return double.nan;
  if (v is num) return v.toDouble();
  if (v is bool) return v ? 1.0 : 0.0;
  if (v is String) {
    final t = v.trim();
    if (t.isEmpty) return 0.0;
    if (t == 'Infinity' || t == '+Infinity') return double.infinity;
    if (t == '-Infinity') return double.negativeInfinity;
    // `0xff`, `0o17`, `0b101` (no sign, as JavaScript reads them).
    final radix = RegExp(r'^0([xXoObB])(.+)$').firstMatch(t);
    if (radix != null) {
      final base = 'xX'.contains(radix[1]!) ? 16 : 'oO'.contains(radix[1]!) ? 8 : 2;
      final n = BigInt.tryParse(radix[2]!, radix: base);
      return n == null || radix[2]!.startsWith('-') || radix[2]!.startsWith('+') ? double.nan : n.toDouble();
    }
    if (RegExp(r'[a-df-zA-DF-Z]').hasMatch(t)) return double.nan;
    return double.tryParse(t) ?? double.nan;
  }
  if (v is List) {
    if (v.isEmpty) return 0.0;
    if (v.length == 1) return _jsNum(_jsStr(v[0]));
  }
  return double.nan;
}

double _jsParseFloat(String text) {
  final m = RegExp(r'^[+-]?(Infinity|(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?)').firstMatch(text.trimLeft());
  if (m == null) return double.nan;
  var t = m.group(0)!;
  if (t.endsWith('Infinity')) return t.startsWith('-') ? double.negativeInfinity : double.infinity;
  if (t.endsWith('.')) t = '${t}0';
  return double.parse(t.replaceFirst('.e', '.0e').replaceFirst('.E', '.0E'));
}

/// `text.replace(/pattern/flags, replacement)` with JavaScript's `$1`, `$&`, `$$`.
String _jsReplace(String text, String pattern, String flags, String replacement) {
  final re = RegExp(pattern, caseSensitive: !flags.contains('i'), multiLine: flags.contains('m'), dotAll: flags.contains('s'), unicode: flags.contains('u') || flags.contains('v'));
  String expand(RegExpMatch m) {
    final out = StringBuffer();
    var i = 0;
    while (i < replacement.length) {
      final c = replacement[i];
      if (c != r'$' || i + 1 == replacement.length) {
        out.write(c);
        i++;
        continue;
      }
      final n = replacement[i + 1];
      if (n == r'$') {
        out.write(r'$');
      } else if (n == '&') {
        out.write(m.group(0));
      } else if (n == '`') {
        out.write(text.substring(0, m.start));
      } else if (n == "'") {
        out.write(text.substring(m.end));
      } else if (RegExp(r'\d').hasMatch(n)) {
        final one = int.parse(n);
        final two = i + 2 < replacement.length && RegExp(r'\d').hasMatch(replacement[i + 2]) ? one * 10 + int.parse(replacement[i + 2]) : -1;
        if (two >= 1 && two <= m.groupCount) {
          out.write(m.group(two) ?? '');
          i += 3;
          continue;
        }
        if (one >= 1 && one <= m.groupCount) {
          out.write(m.group(one) ?? '');
        } else {
          out.write(r'$' + n);
        }
      } else {
        out.write(r'$' + n);
      }
      i += 2;
    }
    return out.toString();
  }
  if (flags.contains('g')) return text.replaceAllMapped(re, (m) => expand(m as RegExpMatch));
  final m = re.firstMatch(text);
  return m == null ? text : text.substring(0, m.start) + expand(m) + text.substring(m.end);
}

double _jsParseInt(String text, dynamic radix) {
  var t = text.trimLeft();
  var neg = false;
  if (t.startsWith('-') || t.startsWith('+')) {
    neg = t.startsWith('-');
    t = t.substring(1);
  }
  var r = radix == null ? 0 : _jsNum(radix).toInt();
  if ((r == 0 || r == 16) && (t.startsWith('0x') || t.startsWith('0X'))) {
    t = t.substring(2);
    r = 16;
  }
  if (r == 0) r = 10;
  if (r < 2 || r > 36) return double.nan;
  var value = 0.0;
  var any = false;
  for (final c in t.toLowerCase().codeUnits) {
    final d = c >= 48 && c <= 57 ? c - 48 : (c >= 97 && c <= 122 ? c - 87 : 99);
    if (d >= r) break;
    value = value * r + d;
    any = true;
  }
  if (!any) return double.nan;
  return neg ? -value : value;
}

int _jsInt(dynamic v) {
  final n = _jsNum(v);
  return n.isNaN ? 0 : (n.isInfinite ? (n > 0 ? 1 << 53 : -(1 << 53)) : n.truncate());
}

int _jsInt32(dynamic v) {
  final n = _jsNum(v);
  if (!n.isFinite) return 0;
  final m = n.truncate() % 4294967296;
  return m.toInt().toSigned(32);
}

int? _jsIndex(dynamic k) {
  final n = k is num ? k.toDouble() : (k is String && k.isNotEmpty ? double.tryParse(k) : null);
  if (n == null || n < 0 || n != n.truncateToDouble()) return null;
  return n.toInt();
}

/// A port's `new Set()` or `new Map()` (Dart's own Map is a record here):
/// keys in the order they came, a set's values being its keys.
class _JsCollection {
  final bool isSet;
  final Map<dynamic, dynamic> items = <dynamic, dynamic>{};
  _JsCollection(this.isSet);
}

dynamic _jsCollection(String kind, dynamic init) {
  final c = _JsCollection(kind == 'set');
  final from = init is _JsCollection ? _jsCollectionList(init) : init is List ? init : init is String ? [for (final r in init.runes) String.fromCharCode(r)] : const [];
  for (final x in from) {
    if (c.isSet) {
      c.items[x] = x;
    } else {
      c.items[_jsGet(x, 0.0)] = _jsGet(x, 1.0);
    }
  }
  return c;
}

List<dynamic> _jsCollectionList(_JsCollection c) =>
    c.isSet ? <dynamic>[...c.items.keys] : <dynamic>[for (final e in c.items.entries) <dynamic>[e.key, e.value]];

dynamic _jsCollectionMethod(_JsCollection c, String name, List a) {
  final v = (int i) => i < a.length ? a[i] : null;
  switch (name) {
    case 'has':
      return c.items.containsKey(v(0));
    case 'add':
      if (c.isSet) c.items[v(0)] = v(0);
      return c;
    case 'set':
      if (!c.isSet) c.items[v(0)] = v(1);
      return c;
    case 'get':
      return c.isSet ? null : c.items[v(0)];
    case 'delete':
      final had = c.items.containsKey(v(0));
      c.items.remove(v(0));
      return had;
    case 'clear':
      c.items.clear();
      return null;
    case 'keys':
      return <dynamic>[...c.items.keys];
    case 'values':
      return <dynamic>[...c.items.values];
    case 'entries':
      return <dynamic>[for (final e in c.items.entries) <dynamic>[e.key, e.value]];
    case 'forEach':
      for (final e in [...c.items.entries]) {
        _jsInvoke(v(0), [e.value, e.key, c]);
      }
      return null;
  }
  throw Exception('TypeError: $name is not a function');
}

dynamic _jsGet(dynamic o, dynamic k) {
  if (o is _JsCollection) return _jsStr(k) == 'size' ? o.items.length.toDouble() : null;
  if (o == null) throw Exception("Cannot read properties of undefined (reading '${_jsStr(k)}')");
  if (_isJsNull(o)) throw Exception("Cannot read properties of null (reading '${_jsStr(k)}')");
  // A value's prototype: a port never changes one, so an empty record.
  if (_jsStr(k) == '__proto__') return <String, dynamic>{};
  // `x.constructor` of a value that isn't a record: a function, as in JavaScript.
  if (_jsStr(k) == 'constructor' && o is! Map) return () => null;
  if (o is List) {
    final i = _jsIndex(k);
    if (i != null) return i < o.length ? o[i] : null;
    return _jsStr(k) == 'length' ? o.length.toDouble() : null;
  }
  if (o is String) {
    final i = _jsIndex(k);
    if (i != null) return i < o.length ? o[i] : null;
    return _jsStr(k) == 'length' ? o.length.toDouble() : null;
  }
  if (o is Map && o['__re'] == true) {
    // A regular expression's flags as JavaScript names them.
    const names = {'global': 'g', 'ignoreCase': 'i', 'multiline': 'm', 'sticky': 'y', 'unicode': 'u', 'dotAll': 's'};
    final f = names[_jsStr(k)];
    if (f != null) return _jsStr(o['flags']).contains(f);
  }
  if (o is Map) return o[_jsStr(k)];
  return null;
}

dynamic _jsSet(dynamic o, dynamic k, dynamic v) {
  if (o is List) {
    final i = _jsIndex(k);
    if (i == null) throw Exception("can't set '${_jsStr(k)}' on a list");
    while (o.length <= i) {
      o.add(null);
    }
    o[i] = v;
  } else if (o is Map && !_isJsNull(o)) {
    o[_jsStr(k)] = v;
  } else {
    throw Exception("Cannot set properties of ${_isJsNull(o) ? 'null' : 'undefined'} (setting '${_jsStr(k)}')");
  }
  return v;
}

dynamic _jsEach(String name, List xs, Function f) {
  final items = List<dynamic>.of(xs);
  final kept = <dynamic>[];
  for (var i = 0; i < items.length; i++) {
    final r = _jsTruthy(f(items[i], i.toDouble(), xs));
    if (name == 'filter' && r) kept.add(items[i]);
    if (name == 'every' && !r) return false;
    if (name == 'some' && r) return true;
  }
  if (name == 'filter') return kept;
  if (name == 'every') return true;
  if (name == 'some') return false;
  return null;
}

/// In place and stable, as JavaScript's sort is (Dart's isn't).
List _jsSort(List xs, dynamic f) {
  bool less(dynamic a, dynamic b) {
    if (b == null) return a != null;
    if (a == null) return false;
    if (f == null) return _jsStr(a).compareTo(_jsStr(b)) < 0;
    return _jsNum((f as Function)(a, b)) < 0;
  }
  List merge(List v) {
    if (v.length < 2) return v;
    final l = merge(v.sublist(0, v.length ~/ 2));
    final r = merge(v.sublist(v.length ~/ 2));
    final out = <dynamic>[];
    var i = 0, j = 0;
    while (i < l.length && j < r.length) {
      if (less(r[j], l[i])) {
        out.add(r[j++]);
      } else {
        out.add(l[i++]);
      }
    }
    out..addAll(l.sublist(i))..addAll(r.sublist(j));
    return out;
  }
  final sorted = merge(List<dynamic>.of(xs));
  for (var i = 0; i < xs.length; i++) {
    xs[i] = sorted[i];
  }
  return xs;
}

/// A locale (or the first of a list) whose dotted and dotless i differ: Turkish, Azerbaijani.
bool _turkic(dynamic locale) {
  final first = locale is List ? (locale.isEmpty ? null : locale[0]) : locale;
  if (first == null) return false;
  final lang = _jsStr(first).toLowerCase().split(RegExp(r'[-_]')).first;
  return lang == 'tr' || lang == 'az';
}

/// Text in lower case, with Unicode's final sigma (ΟΔΟΣ → οδος), as
/// JavaScript and the other targets do.
String _lower(String s) {
  // Dart leaves ϴ (capital theta symbol) as it is; Unicode lowers it to θ.
  // İ lowers to i and a combining dot, as Unicode (and JavaScript) has it.
  final low = s.replaceAll('İ', 'i\u0307').toLowerCase().replaceAll('ϴ', 'θ');
  if (!s.contains('Σ')) return low;
  final letter = RegExp(r'\p{L}', unicode: true);
  final mark = RegExp(r'[\p{Mn}\p{Me}\p{Cf}\p{Lm}\p{Sk}]', unicode: true);
  final chars = low.runes.map(String.fromCharCode).toList();
  final orig = s.runes.map(String.fromCharCode).toList();
  if (chars.length != orig.length) return low;
  for (var i = 0; i < orig.length; i++) {
    if (orig[i] != 'Σ') continue;
    var j = i - 1;
    while (j >= 0 && mark.hasMatch(orig[j])) {
      j--;
    }
    var k = i + 1;
    while (k < orig.length && mark.hasMatch(orig[k])) {
      k++;
    }
    if (j >= 0 && letter.hasMatch(orig[j]) && !(k < orig.length && letter.hasMatch(orig[k]))) chars[i] = 'ς';
  }
  return chars.join();
}

/// A built-in method of text or a list, as JavaScript has it.
RegExp _jsRegExp(String pattern, String flags) =>
    RegExp(pattern, caseSensitive: !flags.contains('i'), multiLine: flags.contains('m'), dotAll: flags.contains('s'), unicode: flags.contains('u') || flags.contains('v'));

/// A regular expression kept as a value: its pattern and flags.
(String, String)? _jsRegexParts(dynamic v) =>
    v is Map && v['__re'] == true ? (_jsStr(v['source']), _jsStr(v['flags'])) : null;

/// `text.replace(re, with)`: with text (`$1` and the rest) or a function.
String _jsReplaceWith(String text, String pattern, String flags, dynamic by) {
  if (by is! Function) return _jsReplace(text, pattern, flags, _jsStr(by));
  final re = _jsRegExp(pattern, flags);
  String call(RegExpMatch m) => _jsStr(_jsInvoke(by, <dynamic>[for (var i = 0; i <= m.groupCount; i++) m.group(i), m.start.toDouble(), text]));
  if (flags.contains('g')) return text.replaceAllMapped(re, (m) => call(m as RegExpMatch));
  final m = re.firstMatch(text);
  return m == null ? text : text.substring(0, m.start) + call(m) + text.substring(m.end);
}

List _jsSplitRegex(String text, RegExp re, dynamic limit) {
  final max = limit == null ? 1 << 53 : _jsInt(limit);
  if (text.isEmpty) return re.hasMatch(text) ? [] : [''];
  final out = <dynamic>[];
  var p = 0, q = 0;
  while (q < text.length) {
    final m = re.allMatches(text, q).cast<RegExpMatch?>().firstWhere((_) => true, orElse: () => null);
    if (m == null) break;
    if (m.end == m.start && m.start >= text.length) break;
    if (m.end == m.start && m.start == p) {
      q = m.start + 1;
      continue;
    }
    out.add(text.substring(p, m.start));
    for (var i = 1; i <= m.groupCount; i++) {
      out.add(m.group(i));
    }
    p = m.end;
    q = m.end == m.start ? m.end + 1 : m.end;
  }
  out.add(text.substring(p));
  return out.length > max ? out.sublist(0, max) : out;
}

dynamic _jsMethod(dynamic t, String name, List a) {
  if (t is _JsCollection) return _jsCollectionMethod(t, name, a);
  final v = (int i) => i < a.length ? a[i] : null;
  final own = _jsRegexParts(t);
  if (own != null) {
    final (pattern, flags) = own;
    final text = _jsStr(v(0));
    dynamic found;
    if (flags.contains('g') || flags.contains('y')) {
      found = modules['js']!['execFrom']!(<dynamic>[t, pattern, flags, text]);
    } else {
      final m = _jsRegExp(pattern, flags).firstMatch(text);
      found = m == null ? null : <dynamic>[for (var i = 0; i <= m.groupCount; i++) m.group(i)];
    }
    if (name == 'exec') return found;
    if (name == 'test') return found != null;
    throw Exception('TypeError: $name is not a function');
  }
  if (t is String && const ['replace', 'replaceAll', 'match', 'search', 'split'].contains(name)) {
    final parts = _jsRegexParts(v(0));
    if (parts == null && v(0) == null && name == 'split') return <dynamic>[t];
    final (pattern, flags) = parts ??
        (name == 'match' || name == 'search'
            ? (_jsStr(v(0)), '')
            : (RegExp.escape(_jsStr(v(0))), name == 'replaceAll' ? 'g' : ''));
    final re = _jsRegExp(pattern, flags);
    switch (name) {
      case 'replace':
      case 'replaceAll':
        return _jsReplaceWith(t, pattern, flags, v(1));
      case 'search':
        return (re.firstMatch(t)?.start ?? -1).toDouble();
      case 'match':
        if (flags.contains('g')) {
          final all = <dynamic>[for (final m in re.allMatches(t)) m.group(0)];
          return all.isEmpty ? null : all;
        }
        final m = re.firstMatch(t);
        return m == null ? null : <dynamic>[for (var i = 0; i <= m.groupCount; i++) m.group(i)];
      default:
        return _jsSplitRegex(t, re, v(1));
    }
  }
  int place(dynamic x, int len, int d) {
    if (x == null) return d;
    final i = _jsInt(x);
    return i < 0 ? (len + i).clamp(0, len) : i.clamp(0, len);
  }
  if (t is List) {
    final len = t.length;
    switch (name) {
      case 'includes': return _jsIndexOf(t, v(0), v(1)) >= 0;
      case 'at': {
        var i = _jsInt(v(0));
        if (i < 0) i += len;
        return i < 0 || i >= len ? null : t[i];
      }
      case 'concat': {
        final out = [...t];
        for (final x in a) {
          if (x is List) { out.addAll(x); } else { out.add(x); }
        }
        return out;
      }
      case 'flat': {
        final out = [];
        for (final x in t) {
          if (x is List) { out.addAll(x); } else { out.add(x); }
        }
        return out;
      }
      case 'reverse': {
        final r = t.reversed.toList();
        for (var i = 0; i < len; i++) { t[i] = r[i]; }
        return t;
      }
      case 'toReversed': return t.reversed.toList();
      case 'pop': return len == 0 ? null : t.removeLast();
      case 'shift': return len == 0 ? null : t.removeAt(0);
      case 'push': t.addAll(a); return t.length.toDouble();
      case 'unshift': t.insertAll(0, a); return t.length.toDouble();
      case 'fill': {
        final from = place(v(1), len, 0), to = place(v(2), len, len);
        for (var i = from; i < to; i++) { t[i] = v(0); }
        return t;
      }
      case 'splice': {
        final start = place(v(0), len, 0);
        final count = a.length < 2 ? len - start : _jsInt(v(1)).clamp(0, len - start);
        final removed = t.sublist(start, start + count);
        t.replaceRange(start, start + count, a.skip(2));
        return removed;
      }
    }
    throw Exception('TypeError: $name is not a function');
  }
  if (t is! String) throw Exception('TypeError: $name is not a function');
  String pad(bool start) {
    final want = _jsInt(v(0));
    final fill = v(1) == null ? ' ' : _jsStr(v(1));
    if (want <= t.length || fill.isEmpty) return t;
    final buf = StringBuffer();
    while (buf.length < want - t.length) { buf.write(fill); }
    final extra = buf.toString().substring(0, want - t.length);
    return start ? extra + t : t + extra;
  }
  bool space(int c) => c == 0xFEFF || ' \t\n\r\v\f\u00a0\u1680\u2028\u2029\u202f\u205f\u3000'.codeUnits.contains(c) || (c >= 0x2000 && c <= 0x200a);
  switch (name) {
    case 'includes': return _jsIndexOf(t, v(0), v(1)) >= 0;
    case 'charAt': {
      final i = v(0) == null ? 0 : _jsInt(v(0));
      return i < 0 || i >= t.length ? '' : t[i];
    }
    case 'at': {
      var i = _jsInt(v(0));
      if (i < 0) i += t.length;
      return i < 0 || i >= t.length ? null : t[i];
    }
    case 'codePointAt': {
      final i = v(0) == null ? 0 : _jsInt(v(0));
      if (i < 0 || i >= t.length) return null;
      final hi = t.codeUnitAt(i), lo = i + 1 < t.length ? t.codeUnitAt(i + 1) : 0;
      return (hi >= 0xD800 && hi < 0xDC00 && lo >= 0xDC00 && lo < 0xE000 ? 0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00) : hi).toDouble();
    }
    case 'padStart': return pad(true);
    case 'padEnd': return pad(false);
    case 'repeat': {
      final n = _jsNum(v(0));
      if (n < 0 || n.isInfinite) throw Exception('RangeError: Invalid count value');
      return t * n.toInt();
    }
    case 'trimStart':
    case 'trimLeft': {
      var i = 0;
      while (i < t.length && space(t.codeUnitAt(i))) { i++; }
      return t.substring(i);
    }
    case 'trimEnd':
    case 'trimRight': {
      var i = t.length;
      while (i > 0 && space(t.codeUnitAt(i - 1))) { i--; }
      return t.substring(0, i);
    }
    case 'concat': return a.fold<String>(t, (acc, x) => acc + _jsStr(x));
    case 'toLowerCase': return _lower(t);
    case 'toUpperCase': return t.toUpperCase();
    case 'toLocaleLowerCase': return _turkic(a.isEmpty ? null : a[0]) ? _lower(t.replaceAll('İ', 'i').replaceAll('I', 'ı')) : _lower(t);
    case 'toLocaleUpperCase': return _turkic(a.isEmpty ? null : a[0]) ? t.replaceAll('i', 'İ').toUpperCase() : t.toUpperCase();
    case 'localeCompare': {
      final o = _jsStr(v(0));
      final c = t.compareTo(o);
      return (c < 0 ? -1 : c > 0 ? 1 : 0).toDouble();
    }
  }
  throw Exception('TypeError: $name is not a function');
}

double _jsIndexOf(dynamic t, dynamic x, dynamic from) {
  final f = from == null ? 0 : _jsInt(from);
  if (t is List) {
    final start = f < 0 ? (t.length + f).clamp(0, t.length) : f;
    for (var i = start; i < t.length; i++) {
      final a = t[i];
      if ((a is num && x is num) ? a == x : eq(a, x)) return i.toDouble();
    }
    return -1;
  }
  final s = _jsStr(t);
  return s.indexOf(_jsStr(x), f.clamp(0, s.length)).toDouble();
}

/// `f(args)` with JavaScript's leniency: missing arguments are null,
/// extra ones left out.
dynamic _jsInvoke(dynamic f, List<dynamic> args) {
  if (f is! Function) panic('TypeError: ${_jsStr(f)} is not a function');
  final int n;
  if (f is dynamic Function()) {
    n = 0;
  } else if (f is dynamic Function(dynamic)) {
    n = 1;
  } else if (f is dynamic Function(dynamic, dynamic)) {
    n = 2;
  } else if (f is dynamic Function(dynamic, dynamic, dynamic)) {
    n = 3;
  } else if (f is dynamic Function(dynamic, dynamic, dynamic, dynamic)) {
    n = 4;
  } else if (f is dynamic Function(dynamic, dynamic, dynamic, dynamic, dynamic)) {
    n = 5;
  } else if (f is dynamic Function(dynamic, dynamic, dynamic, dynamic, dynamic, dynamic)) {
    n = 6;
  } else if (f is dynamic Function(dynamic, dynamic, dynamic, dynamic, dynamic, dynamic, dynamic)) {
    n = 7;
  } else if (f is dynamic Function(dynamic, dynamic, dynamic, dynamic, dynamic, dynamic, dynamic, dynamic)) {
    n = 8;
  } else if (f is dynamic Function(dynamic, dynamic, dynamic, dynamic, dynamic, dynamic, dynamic, dynamic, dynamic)) {
    n = 9;
  } else if (f is dynamic Function(dynamic, dynamic, dynamic, dynamic, dynamic, dynamic, dynamic, dynamic, dynamic, dynamic)) {
    n = 10;
  } else {
    return Function.apply(f, args);
  }
  final given = <dynamic>[for (var i = 0; i < n; i++) i < args.length ? args[i] : null];
  return Function.apply(f, given);
}

double _jsLastIndexOf(dynamic t, dynamic x, dynamic from) {
  if (t is List) {
    var i = from == null ? t.length - 1 : _jsInt(from);
    if (i < 0) i += t.length;
    for (i = i < t.length - 1 ? i : t.length - 1; i >= 0; i--) {
      final a = t[i];
      if ((a is num && x is num) ? a == x : eq(a, x)) return i.toDouble();
    }
    return -1;
  }
  final s = _jsStr(t);
  final n = _jsStr(x);
  if (n.length > s.length) return -1;
  final f = from == null ? double.infinity : _jsNum(from);
  final at = f.isNaN ? s.length : (f < 0 ? 0 : (f > s.length ? s.length : f.truncate()));
  return s.lastIndexOf(n, at > s.length - n.length ? s.length - n.length : at).toDouble();
}

int _compareUnits(String a, String b) {
  final n = a.length < b.length ? a.length : b.length;
  for (var i = 0; i < n; i++) {
    final d = a.codeUnitAt(i) - b.codeUnitAt(i);
    if (d != 0) return d;
  }
  return a.length - b.length;
}

// ---------- server ----------
// Answer HTTP requests with dart:io's HttpServer. The rules match the native
// runtime (elysium-rt/src/server.rs): the handler gets {method, path, query,
// headers, body} and gives text, a reply record, nil (404) or a value sent
// as JSON; an error it throws is a 500 and the server goes on.

const _serverTypes = {
  'html': 'text/html; charset=utf-8', 'htm': 'text/html; charset=utf-8', 'css': 'text/css; charset=utf-8',
  'js': 'text/javascript; charset=utf-8', 'mjs': 'text/javascript; charset=utf-8', 'json': 'application/json',
  'txt': 'text/plain; charset=utf-8', 'md': 'text/plain; charset=utf-8', 'svg': 'image/svg+xml', 'png': 'image/png',
  'jpg': 'image/jpeg', 'jpeg': 'image/jpeg', 'gif': 'image/gif', 'webp': 'image/webp', 'ico': 'image/x-icon',
  'wasm': 'application/wasm', 'mp4': 'video/mp4', 'wav': 'audio/wav', 'mp3': 'audio/mpeg', 'woff2': 'font/woff2',
};
const _plain = 'text/plain; charset=utf-8';

String _serverDecode(String t) {
  try {
    return Uri.decodeComponent(t.replaceAll('+', ' '));
  } catch (_) {
    return t.replaceAll('+', ' ');
  }
}

Map<String, dynamic> _serverReply(dynamic status, String body, String type) =>
    <String, dynamic>{'status': status ?? 200, 'headers': <String, dynamic>{'content-type': type}, 'body': body};

int _status(dynamic v) => v is num ? v.toInt() : 200;

/// (status, headers, body bytes) for what a handler gave.
(int, Map<String, String>, List<int>) _serverToReply(dynamic v) {
  if (v == null) return (404, {'content-type': _plain}, cv.utf8.encode('Not found'));
  if (v is String) return (200, {'content-type': _plain}, cv.utf8.encode(v));
  if (v is Map && v['status'] != null) {
    final headers = <String, String>{};
    final h = v['headers'];
    if (h is Map) h.forEach((k, x) => headers['$k'.toLowerCase()] = x is String ? x : show(x));
    final b = v['body'];
    List<int> body;
    if (b == null) {
      body = const [];
    } else if (b is String) {
      body = cv.utf8.encode(b);
    } else if (b is List && b.every((x) => x is int)) {
      body = b.cast<int>();
    } else {
      headers.putIfAbsent('content-type', () => 'application/json');
      body = cv.utf8.encode(jsonStringify(b));
    }
    return (_status(v['status']), headers, body);
  }
  return (200, {'content-type': 'application/json'}, cv.utf8.encode(jsonStringify(v)));
}

dynamic _serverRoute(String pattern, String path) {
  String trim(String s) => s.replaceAll(RegExp(r'^/+|/+$'), '');
  final ps = trim(pattern).split('/');
  final xs = trim(path.split('?').first).split('/');
  final out = <String, dynamic>{};
  for (var i = 0; i < ps.length; i++) {
    if (ps[i] == '*' && i == ps.length - 1) {
      out['*'] = xs.skip(i).join('/');
      return out;
    }
    if (i >= xs.length) return null;
    if (ps[i].startsWith(':')) {
      if (xs[i].isEmpty) return null;
      out[ps[i].substring(1)] = _serverDecode(xs[i]);
    } else if (ps[i] != xs[i]) {
      return null;
    }
  }
  return ps.length == xs.length ? out : null;
}

// WebSockets kept open, by id.
final Map<int, (io.WebSocket, String)> _sockets = {};
var _nextSocket = 1;

void _socketEvent(Function? live, String kind, int id, String path, String text) {
  if (live == null) return;
  try {
    final reply = live(<String, dynamic>{'kind': kind, 'id': id, 'path': path, 'text': text});
    if (kind == 'message' && reply is String) _sockets[id]?.$1.add(reply);
  } catch (e) {
    io.stderr.writeln('error in the socket handler: ${messageOf(e)}');
  }
}

Future<void> _serverListen(dynamic port, Function handler, [Function? live]) async {
  // In place of the port, {port, cert, key} serves HTTPS. Only this
  // computer reaches it, unless "host" (or the HOST variable) opens it up:
  // "0.0.0.0" for every network.
  io.SecurityContext? tls;
  var host = io.Platform.environment['HOST'] ?? '127.0.0.1';
  if (port is Map) {
    final o = port;
    if (o['host'] != null) host = '${o['host']}';
    port = o['port'] ?? (o['cert'] != null ? 443 : 8080);
    if (o['cert'] != null || o['key'] != null) {
      if (o['cert'] == null || o['key'] == null) panic('HTTPS needs both a cert and a key');
      try {
        tls = io.SecurityContext()
          ..useCertificateChain('${o['cert']}')
          ..usePrivateKey('${o['key']}');
      } catch (e) {
        panic("can't read the certificate or key: $e");
      }
    }
  }
  final io.HttpServer srv;
  try {
    srv = tls != null
        ? await io.HttpServer.bindSecure(host, (port as num).toInt(), tls)
        : await io.HttpServer.bind(host, (port as num).toInt());
  } catch (e) {
    io.stderr.writeln("can't listen on port $port: $e");
    io.exitCode = 1;
    return;
  }
  io.stdout.writeln('Listening on ${tls != null ? 'https' : 'http'}://localhost:${srv.port}');
  await for (final req in srv) {
    if (live != null && io.WebSocketTransformer.isUpgradeRequest(req)) {
      final path = _serverDecode(req.uri.path);
      final ws = await io.WebSocketTransformer.upgrade(req);
      final id = _nextSocket++;
      _sockets[id] = (ws, path);
      _socketEvent(live, 'open', id, path, '');
      ws.listen(
        (m) => _socketEvent(live, 'message', id, path, m is String ? m : cv.utf8.decode(m as List<int>, allowMalformed: true)),
        onDone: () {
          if (_sockets.remove(id) != null) _socketEvent(live, 'close', id, path, '');
        },
        onError: (_) {},
      );
      continue;
    }
    // Each request on its own, so one that waits holds up no other.
    _serveOne(req, handler).catchError((_) {});
  }
}

/// Answer one request with the handler's reply.
Future<void> _serveOne(io.HttpRequest req, Function handler) async {
  final bytes = await req.fold<List<int>>(<int>[], (a, b) => a..addAll(b));
  final raw = req.uri.query;
  final query = <String, dynamic>{};
  for (final p in raw.split('&')) {
    if (p.isEmpty) continue;
    final i = p.indexOf('=');
    query[_serverDecode(i < 0 ? p : p.substring(0, i))] = i < 0 ? '' : _serverDecode(p.substring(i + 1));
  }
  final headers = <String, dynamic>{};
  req.headers.forEach((k, xs) => headers[k.toLowerCase()] = xs.join(', '));
  final record = <String, dynamic>{
    'method': req.method,
    'path': _serverDecode(req.uri.path),
    'query': query,
    'headers': headers,
    'body': cv.utf8.decode(bytes, allowMalformed: true),
  };
  (int, Map<String, String>, List<int>) out;
  try {
    // An `async func` handler gives a Future: other requests are answered
    // while it waits.
    var got = handler(record);
    if (got is Future) got = await got;
    out = _serverToReply(got);
  } catch (e) {
    final msg = messageOf(e);
    io.stderr.writeln('error in the handler: $msg');
    out = (500, {'content-type': _plain}, cv.utf8.encode('Server error: $msg'));
  }
  final (status, h, body) = out;
  final res = req.response;
  res.statusCode = status;
  res.headers.clear();
  h.forEach((k, x) => res.headers.set(k, x));
  res.headers.set('connection', 'close');
  res.contentLength = body.length;
  if (req.method != 'HEAD') res.add(body);
  await res.close();
}

/// The program's arguments: `elysium run file -- a b` passes them in ELYSIUM_ARGS.
List<dynamic> _envArgs() {
  final given = io.Platform.environment['ELYSIUM_ARGS'];
  if (given != null) {
    try {
      final xs = cv.jsonDecode(given);
      if (xs is List) return [for (final x in xs) '$x'];
    } catch (_) {}
  }
  return <dynamic>[];
}

/// The arguments as a record, by the native runtime's (minimist's) rules.
Map<String, dynamic> envFlags(List<String> args, List<String> switches) {
  final out = <String, dynamic>{'_': <dynamic>[]};
  for (var i = 0; i < args.length; i++) {
    final a = args[i];
    if (a == '--') {
      (out['_'] as List).addAll(args.sublist(i + 1));
      break;
    }
    if (a.startsWith('--')) {
      final name = a.substring(2), eq = name.indexOf('=');
      if (eq >= 0) {
        out[name.substring(0, eq)] = name.substring(eq + 1);
      } else if (name.startsWith('no-')) {
        out[name.substring(3)] = false;
      } else if (!switches.contains(name) && i + 1 < args.length && !args[i + 1].startsWith('-')) {
        out[name] = args[++i];
      } else {
        out[name] = true;
      }
    } else if (a.length > 1 && a.startsWith('-') && !RegExp(r'^[0-9]').hasMatch(a.substring(1))) {
      for (final c in a.substring(1).split('')) {
        out[c] = true;
      }
    } else {
      (out['_'] as List).add(a);
    }
  }
  return out;
}

// gpio: a board's pins. Real pins are the native target's (a Raspberry Pi)
// or the Arduino target's; here ELYSIUM_GPIO=sim runs a program without a
// board, writing each change as the other targets do (elysium-rt/src/gpio.rs).
final Map<int, (String, bool)> _gpioPins = {};
bool _gpioSim() => io.Platform.environment['ELYSIUM_GPIO'] == 'sim';
void _gpioNote(String line) => writeErr('gpio: $line\n');
int _gpioPin(dynamic p) {
  if (p is int && p >= 0) return p;
  if (p is double && p >= 0 && p == p.roundToDouble()) return p.toInt();
  panic('a pin is a number from 0 up, not ${show(p)}');
}

Never _gpioReal() => panic('real pins need the native target on a Raspberry Pi, or --target arduino for an Arduino or ESP32; ELYSIUM_GPIO=sim runs the program without them');

// i2c: a sensor's bus, simulated as the other targets do (elysium-rt/src/i2c.rs).
String _i2cAddress(dynamic a) {
  if (a is! int || a < 0 || a > 0x7f) panic('an I2C address is a number from 0 to 127 (0x00 to 0x7f), not ${show(a)}');
  return '0x${a.toRadixString(16).padLeft(2, '0')}';
}

int _i2cByte(dynamic b) {
  if (b is! int || b < 0 || b > 255) panic('a byte is a number from 0 to 255, not ${show(b)}');
  return b;
}

int _i2cCount(dynamic n) {
  if (n is! int || n < 0 || n > 4096) panic('how many bytes to read is a number from 0 up, not ${show(n)}');
  return n;
}

Never _i2cReal() => panic('real I2C needs the native target on a Raspberry Pi, or --target arduino for an Arduino or ESP32; ELYSIUM_GPIO=sim runs the program without it');

void _i2cNote(String line) => writeErr('i2c: $line\n');

// ---------- mqtt (the same protocol as elysium-rt/src/mqtt.rs) ----------

class _MqttError {
  final String why;
  _MqttError(this.why);
}

final Map<String, io.RawSynchronousSocket> _mqttConns = {};
var _mqttId = 1;

List<int> _mqttStr(String s) {
  final b = cv.utf8.encode(s);
  return [b.length >> 8, b.length & 0xff, ...b];
}

List<int> _mqttPacket(int first, List<int> body) {
  final out = [first];
  var n = body.length;
  do {
    var b = n % 128;
    n ~/= 128;
    if (n > 0) b |= 0x80;
    out.add(b);
  } while (n > 0);
  return out..addAll(body);
}

List<int> _mqttNextId() {
  final id = _mqttId;
  _mqttId = id == 0xffff ? 1 : id + 1;
  return [id >> 8, id & 0xff];
}

bool _mqttMatches(String filter, String topic) {
  final f = filter.split('/'), t = topic.split('/');
  for (var i = 0;; i++) {
    if (i < f.length && f[i] == '#') return true;
    if (i >= f.length || i >= t.length) return i >= f.length && i >= t.length;
    if (f[i] != '+' && f[i] != t[i]) return false;
  }
}

/// The next byte, or -1 when `until` has passed.
int _mqttByte(io.RawSynchronousSocket s, DateTime until) {
  for (;;) {
    final int ready;
    try {
      ready = s.available();
    } catch (e) {
      throw _MqttError('the broker closed the connection');
    }
    if (ready > 0) {
      final b = s.readSync(1);
      if (b == null || b.isEmpty) throw _MqttError('the broker closed the connection');
      return b[0];
    }
    if (!DateTime.now().isBefore(until)) return -1;
    io.sleep(const Duration(milliseconds: 2));
  }
}

/// One packet (first byte, body), or null when the time's up.
(int, List<int>)? _mqttRead(io.RawSynchronousSocket s, DateTime until) {
  final first = _mqttByte(s, until);
  if (first < 0) return null;
  final rest = DateTime.now().add(const Duration(seconds: 10));
  var len = 0;
  for (var shift = 0; shift <= 21; shift += 7) {
    final b = _mqttByte(s, rest);
    if (b < 0) throw _MqttError('the broker stopped mid-message');
    len |= (b & 0x7f) << shift;
    if (b & 0x80 == 0) break;
  }
  final body = <int>[];
  while (body.length < len) {
    final b = _mqttByte(s, rest);
    if (b < 0) throw _MqttError('the broker stopped mid-message');
    body.add(b);
  }
  return (first, body);
}

void _mqttSend(io.RawSynchronousSocket s, List<int> bytes) {
  try {
    s.writeFromSync(bytes);
  } catch (e) {
    throw _MqttError('the connection dropped');
  }
}

// TLS (mqtts://). Dart has no synchronous TLS socket, so a helper isolate
// (which runs its own event loop while this one waits) makes the TLS
// connection to the broker and passes the bytes both ways through a plain
// socket on this machine's loopback, which the synchronous code below uses.
// It tells this side its port (or why it couldn't connect) in a file.
void _mqttTlsBridge(List<String> job) async {
  final file = job[0], host = job[1], port = int.parse(job[2]), ca = job[3];
  void tell(String what) {
    io.File('$file.part').writeAsStringSync(what);
    io.File('$file.part').renameSync(file);
  }

  // The system's root certificates and the one in ELYSIUM_CA_FILE (as
  // natively). On macOS and iOS the system checks them, and it refuses a
  // server certificate that lasts more than 825 days.
  final io.SecureSocket secure;
  try {
    final context = io.SecurityContext(withTrustedRoots: true);
    if (ca.isNotEmpty) context.setTrustedCertificates(ca);
    secure = await io.SecureSocket.connect(host, port, context: context, timeout: const Duration(seconds: 10));
  } catch (e) {
    tell('!${(e is io.TlsException ? (e.osError?.message ?? e.message) : e is io.SocketException ? (e.osError?.message ?? e.message) : '$e').trim()}');
    return;
  }
  final server = await io.ServerSocket.bind(io.InternetAddress.loopbackIPv4, 0);
  tell('${server.port}');
  final plain = await server.first;
  await server.close();
  plain.setOption(io.SocketOption.tcpNoDelay, true);
  secure.listen(plain.add, onDone: () => plain.destroy(), onError: (_) => plain.destroy());
  plain.listen(secure.add, onDone: () => secure.destroy(), onError: (_) => secure.destroy());
}

/// A TLS connection to `host`:`port`, as a synchronous socket.
io.RawSynchronousSocket _mqttTls(String host, int port) {
  final file = '${io.Directory.systemTemp.path}/elysium-mqtts-${io.pid}-${DateTime.now().microsecondsSinceEpoch}';
  Isolate.spawn(_mqttTlsBridge, [file, host, '$port', io.Platform.environment['ELYSIUM_CA_FILE'] ?? '']);
  final f = io.File(file), until = DateTime.now().add(const Duration(seconds: 15));
  while (!f.existsSync()) {
    if (DateTime.now().isAfter(until)) throw _MqttError('no TLS connection in 15 seconds');
    io.sleep(const Duration(milliseconds: 2));
  }
  final said = f.readAsStringSync();
  f.deleteSync();
  if (said.startsWith('!')) throw _MqttError('TLS: ${said.substring(1)}');
  return io.RawSynchronousSocket.connectSync('127.0.0.1', int.parse(said));
}

io.RawSynchronousSocket _mqttOpen(String host, int port, (String, String)? login, [bool secure = false]) {
  final io.RawSynchronousSocket s;
  try {
    s = secure ? _mqttTls(host, port) : io.RawSynchronousSocket.connectSync(host, port);
  } on io.SocketException catch (e) {
    throw _MqttError(e.osError?.message ?? e.message);
  }
  final client = 'elysium-${io.pid}-${DateTime.now().microsecondsSinceEpoch % 1000000}';
  _mqttSend(s, _mqttPacket(0x10, [
    ..._mqttStr('MQTT'), 4, 0x02 | (login != null ? 0xC0 : 0), 0, 0,
    ..._mqttStr(client),
    if (login != null) ..._mqttStr(login.$1),
    if (login != null) ..._mqttStr(login.$2),
  ]));
  final reply = _mqttRead(s, DateTime.now().add(const Duration(seconds: 10)));
  if (reply == null || reply.$1 != 0x20 || reply.$2.length < 2) throw _MqttError("the broker didn't answer");
  final code = reply.$2[1];
  if (code == 4 || code == 5) throw _MqttError('the broker refused the user and password');
  if (code != 0) throw _MqttError('the broker refused the connection (code $code)');
  return s;
}

/// Do `f` with the connection to `broker`, opening it (again) as needed.
T _mqttWith<T>(String broker, T Function(io.RawSynchronousSocket) f) {
  final secure = broker.startsWith('mqtts://');
  var rest = secure ? broker.substring(8) : broker.startsWith('mqtt://') ? broker.substring(7) : broker;
  while (rest.endsWith('/')) {
    rest = rest.substring(0, rest.length - 1);
  }
  (String, String)? login;
  final at = rest.lastIndexOf('@');
  if (at >= 0) {
    final l = rest.substring(0, at), c = l.indexOf(':');
    login = c >= 0 ? (l.substring(0, c), l.substring(c + 1)) : (l, '');
    rest = rest.substring(at + 1);
  }
  final colon = rest.lastIndexOf(':');
  final host = colon >= 0 ? rest.substring(0, colon) : rest;
  final port = colon >= 0 ? int.parse(rest.substring(colon + 1)) : secure ? 8883 : 1883;
  final key = '${secure ? 's' : ''}$host:$port';
  for (var attempt = 0;; attempt++) {
    var s = _mqttConns.remove(key);
    try {
      s ??= _mqttOpen(host, port, login, secure);
      final out = f(s);
      _mqttConns[key] = s;
      return out;
    } on _MqttError {
      // A kept connection may have dropped: once more on a new one.
      if (attempt > 0) rethrow;
    }
  }
}

// timer: a function later (after) or again and again (every), on Dart's
// timers. In a Flutter app the app draws again after each run, as after an
// event (dart_ui sets uiRedraw).
void Function()? uiRedraw;
final Map<int, Timer> _timers = {};
var _timerNext = 1;
void _timerRun(dynamic f) {
  try {
    (f as Function)();
  } catch (e, st) {
    report(e, st);
  }
  uiRedraw?.call();
}
/// Numbers from 0 to 255 as bytes (a number past that keeps its lowest 8 bits).
Uint8List _bytesOf(dynamic v) => Uint8List.fromList(v is List ? [for (final n in v) (n as num).toInt() & 255] : const <int>[]);

/// share.file: the file in the Downloads folder, and its path (a Flutter
/// app on a phone shows the share sheet instead, and gives nil).
String? Function(String name, Uint8List bytes) shareFile = (name, bytes) {
  try {
    final home = io.Platform.environment['HOME'] ?? io.Platform.environment['USERPROFILE'] ?? '.';
    var dir = io.Directory('$home${io.Platform.pathSeparator}Downloads');
    if (!dir.existsSync()) dir = io.Directory('.');
    final dot = name.lastIndexOf('.');
    final stem = dot > 0 ? name.substring(0, dot) : name, ext = dot > 0 ? name.substring(dot) : '';
    var file = io.File('${dir.path}${io.Platform.pathSeparator}$name');
    for (var k = 2; file.existsSync(); k++) {
      file = io.File('${dir.path}${io.Platform.pathSeparator}$stem ($k)$ext');
    }
    file.writeAsBytesSync(bytes);
    return file.path;
  } catch (_) {
    return null;
  }
};

/// Run a shell line with the bytes in a file it names as \$1 (the
/// system's tools read the clipboard's text or picture from it); whether it
/// worked. It waits, so a program that ends right after has still copied.
bool _withFile(List<int> bytes, String ext, String line) {
  final file = io.File('${io.Directory.systemTemp.path}${io.Platform.pathSeparator}elysium-copy-${io.pid}$ext');
  try {
    file.writeAsBytesSync(bytes);
    final p = file.path;
    final r = io.Platform.isWindows
        ? io.Process.runSync('powershell', ['-NoProfile', '-STA', '-Command', line.replaceAll(r'$1', "'${p.replaceAll("'", "''")}'")])
        : io.Process.runSync('/bin/sh', ['-c', line, 'sh', p]);
    return r.exitCode == 0;
  } catch (_) {
    return false;
  } finally {
    try {
      file.deleteSync();
    } catch (_) {}
  }
}

/// clipboard.copy on a computer: the system's tool (a Flutter app uses
/// Flutter's clipboard).
bool Function(String text) copyText = (text) => _withFile(
    cv.utf8.encode(text),
    '.txt',
    io.Platform.isMacOS
        ? r'pbcopy < "$1"'
        : io.Platform.isWindows
            ? r'Get-Content -Raw -Encoding UTF8 -Path $1 | Set-Clipboard'
            : r'wl-copy < "$1" 2>/dev/null || xclip -selection clipboard < "$1" 2>/dev/null || xsel --clipboard --input < "$1"');

/// clipboard.copyPicture on a computer: the system's tool.
bool Function(Uint8List png) copyPicture = (png) => _withFile(
    png,
    '.png',
    io.Platform.isMacOS
        ? r"""osascript -e "set the clipboard to (read (POSIX file \"$1\") as «class PNGf»)" """
        : io.Platform.isWindows
            ? r'Add-Type -AssemblyName System.Windows.Forms, System.Drawing; [System.Windows.Forms.Clipboard]::SetImage([System.Drawing.Image]::FromFile($1))'
            : r'wl-copy --type image/png < "$1" 2>/dev/null || xclip -selection clipboard -t image/png < "$1"');

/// Open a web address in the browser: the computer's own opener on a desktop.
void Function(String) openUrl = (url) {
  try {
    if (io.Platform.isMacOS) {
      io.Process.run('open', [url]);
    } else if (io.Platform.isLinux) {
      io.Process.run('xdg-open', [url]);
    } else if (io.Platform.isWindows) {
      io.Process.run('cmd', ['/c', 'start', '', url]);
    } else {
      errWriter('a web address can\'t be opened on this device yet: $url\n');
    }
  } catch (e) {
    errWriter('couldn\'t open $url: $e\n');
  }
};

/// nav: which screen an app shows, as a path, with a history to go back
/// through (the system's back button goes back through it too).
final List<String> navStack = ['/'];
String _navTidy(dynamic p) {
  var t = '${p ?? ''}'.trim();
  if (!t.startsWith('/')) t = '/$t';
  return t.length > 1 ? t.replaceAll(RegExp(r'/+$'), '') : t;
}

/// "/pricing#plans": a screen and a section of it (a view with
/// anchor: "plans"); "#plans": a section of this screen.
(String?, String?) _navSplit(dynamic p) {
  final t = '${p ?? ''}'.trim();
  final i = t.indexOf('#');
  if (i < 0) return (t, null);
  final section = t.substring(i + 1);
  return (i == 0 ? null : t.substring(0, i), section.isEmpty ? null : section);
}

/// The section to scroll to (its anchor's name, and whether smoothly): kept
/// until a view with that anchor is drawn, or the screen changes.
(String, bool)? navSeek;

/// The section the address would hold (nav.section()).
String? navShown;

final Map<String, dynamic Function(List<dynamic>)> _nav = {
  'path': (a) => navStack.last,
  'section': (a) => navShown,
  'scrollTo': (a) {
    navSeek = ('${a[0]}', true);
    uiRedraw?.call();
    return null;
  },
  'jumpTo': (a) {
    navSeek = ('${a[0]}', false);
    uiRedraw?.call();
    return null;
  },
  'go': (a) {
    // A web address opens in the browser.
    if (RegExp(r'^[a-zA-Z][a-zA-Z0-9+.-]*:').hasMatch('${a[0]}')) {
      openUrl('${a[0]}');
      return null;
    }
    final (path, section) = _navSplit(a[0]);
    final to = path == null ? navStack.last : _navTidy(path);
    if (navStack.last == to && section == null) return null;
    if (navStack.last != to) {
      navStack.add(to);
      if (section == null) navSeek = null;
    }
    navShown = section;
    if (section != null) navSeek = (section, true);
    uiRedraw?.call();
    return null;
  },
  'replace': (a) {
    final (path, section) = _navSplit(a[0]);
    final to = _navTidy(path ?? navStack.last);
    if (to != navStack.last && section == null) navSeek = null;
    navStack[navStack.length - 1] = to;
    navShown = section;
    if (section != null) navSeek = (section, true);
    uiRedraw?.call();
    return null;
  },
  'back': (a) {
    if (navStack.length < 2) return false;
    navStack.removeLast();
    navShown = null;
    navSeek = null;
    uiRedraw?.call();
    return true;
  },
  'canGoBack': (a) => navStack.length > 1,
  'match': (a) => _serverRoute('${a[0]}', navStack.last),
};

final Map<String, dynamic Function(List<dynamic>)> _timer = {
  'after': (a) {
    final id = _timerNext++;
    final ms = (a[0] as num).toInt();
    _timers[id] = Timer(Duration(milliseconds: ms < 0 ? 0 : ms), () {
      _timers.remove(id);
      _timerRun(a[1]);
    });
    return id;
  },
  'every': (a) {
    final id = _timerNext++;
    final ms = (a[0] as num).toInt();
    _timers[id] = Timer.periodic(Duration(milliseconds: ms < 1 ? 1 : ms), (_) => _timerRun(a[1]));
    return id;
  },
  'cancel': (a) {
    _timers.remove((a[0] as num).toInt())?.cancel();
    return null;
  },
};

// tcp: a connection to another program, through a synchronous socket (on a
// computer; not in a page or on a phone).
final Map<int, io.RawSynchronousSocket> _tcpConns = {};
var _tcpNext = 1;
final Map<String, dynamic Function(List<dynamic>)> _tcp = {
  'connect': (a) {
    final address = show(a[0]);
    final colon = address.lastIndexOf(':');
    final port = colon > 0 ? int.tryParse(address.substring(colon + 1)) : null;
    if (port == null) {
      writeErr('tcp connect to $address failed: an address is host:port\n');
      return null;
    }
    var host = address.substring(0, colon);
    if (host.startsWith('[') && host.endsWith(']')) host = host.substring(1, host.length - 1);
    try {
      final s = io.RawSynchronousSocket.connectSync(host, port);
      final id = _tcpNext++;
      _tcpConns[id] = s;
      return id;
    } catch (e) {
      writeErr('tcp connect to $address failed: $e\n');
      return null;
    }
  },
  'send': (a) {
    final s = _tcpConns[(a[0] as num).toInt()];
    if (s == null) return false;
    try {
      s.writeFromSync([for (final x in a[1] as List) (x as num).toInt() & 255]);
      return true;
    } catch (_) {
      return false;
    }
  },
  'receive': (a) {
    final s = _tcpConns[(a[0] as num).toInt()];
    if (s == null) return null;
    final wait = _arg(a, 1) == null ? 10000 : (a[1] as num).toInt();
    final until = DateTime.now().add(Duration(milliseconds: wait < 1 ? 1 : wait));
    for (;;) {
      final int ready;
      try {
        ready = s.available();
      } catch (_) {
        return <dynamic>[];
      }
      if (ready > 0) {
        final b = s.readSync(ready);
        return <dynamic>[...?b];
      }
      if (!DateTime.now().isBefore(until)) return null;
      io.sleep(const Duration(milliseconds: 1));
    }
  },
  'close': (a) {
    final s = _tcpConns.remove((a[0] as num).toInt());
    try {
      s?.closeSync();
    } catch (_) {}
    return null;
  },
};

// ---------- sqlite: the system's SQLite, through dart:ffi ----------
// (macOS, iOS and Linux have it; Windows has winsqlite3.)

class _Sqlite {
  final ffi.DynamicLibrary lib;
  final ffi.DynamicLibrary libc;
  _Sqlite(this.lib, this.libc);

  late final malloc = libc.lookupFunction<ffi.Pointer<ffi.Uint8> Function(ffi.IntPtr), ffi.Pointer<ffi.Uint8> Function(int)>('malloc');
  late final free = libc.lookupFunction<ffi.Void Function(ffi.Pointer<ffi.Void>), void Function(ffi.Pointer<ffi.Void>)>('free');
  late final open = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Uint8>, ffi.Pointer<ffi.Pointer<ffi.Void>>, ffi.Int32, ffi.Pointer<ffi.Void>), int Function(ffi.Pointer<ffi.Uint8>, ffi.Pointer<ffi.Pointer<ffi.Void>>, int, ffi.Pointer<ffi.Void>)>('sqlite3_open_v2');
  late final errmsg = lib.lookupFunction<ffi.Pointer<ffi.Uint8> Function(ffi.Pointer<ffi.Void>), ffi.Pointer<ffi.Uint8> Function(ffi.Pointer<ffi.Void>)>('sqlite3_errmsg');
  late final busy = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>, ffi.Int32), int Function(ffi.Pointer<ffi.Void>, int)>('sqlite3_busy_timeout');
  late final exec = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>, ffi.Pointer<ffi.Uint8>, ffi.Pointer<ffi.Void>, ffi.Pointer<ffi.Void>, ffi.Pointer<ffi.Void>), int Function(ffi.Pointer<ffi.Void>, ffi.Pointer<ffi.Uint8>, ffi.Pointer<ffi.Void>, ffi.Pointer<ffi.Void>, ffi.Pointer<ffi.Void>)>('sqlite3_exec');
  late final prepare = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>, ffi.Pointer<ffi.Uint8>, ffi.Int32, ffi.Pointer<ffi.Pointer<ffi.Void>>, ffi.Pointer<ffi.Void>), int Function(ffi.Pointer<ffi.Void>, ffi.Pointer<ffi.Uint8>, int, ffi.Pointer<ffi.Pointer<ffi.Void>>, ffi.Pointer<ffi.Void>)>('sqlite3_prepare_v2');
  late final bindNull = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>, ffi.Int32), int Function(ffi.Pointer<ffi.Void>, int)>('sqlite3_bind_null');
  late final bindInt = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>, ffi.Int32, ffi.Int64), int Function(ffi.Pointer<ffi.Void>, int, int)>('sqlite3_bind_int64');
  late final bindDouble = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>, ffi.Int32, ffi.Double), int Function(ffi.Pointer<ffi.Void>, int, double)>('sqlite3_bind_double');
  late final bindText = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>, ffi.Int32, ffi.Pointer<ffi.Uint8>, ffi.Int32, ffi.Pointer<ffi.Void>), int Function(ffi.Pointer<ffi.Void>, int, ffi.Pointer<ffi.Uint8>, int, ffi.Pointer<ffi.Void>)>('sqlite3_bind_text');
  late final bindBlob = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>, ffi.Int32, ffi.Pointer<ffi.Uint8>, ffi.Int32, ffi.Pointer<ffi.Void>), int Function(ffi.Pointer<ffi.Void>, int, ffi.Pointer<ffi.Uint8>, int, ffi.Pointer<ffi.Void>)>('sqlite3_bind_blob');
  late final step = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>), int Function(ffi.Pointer<ffi.Void>)>('sqlite3_step');
  late final columnCount = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>), int Function(ffi.Pointer<ffi.Void>)>('sqlite3_column_count');
  late final columnName = lib.lookupFunction<ffi.Pointer<ffi.Uint8> Function(ffi.Pointer<ffi.Void>, ffi.Int32), ffi.Pointer<ffi.Uint8> Function(ffi.Pointer<ffi.Void>, int)>('sqlite3_column_name');
  late final columnType = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>, ffi.Int32), int Function(ffi.Pointer<ffi.Void>, int)>('sqlite3_column_type');
  late final columnInt = lib.lookupFunction<ffi.Int64 Function(ffi.Pointer<ffi.Void>, ffi.Int32), int Function(ffi.Pointer<ffi.Void>, int)>('sqlite3_column_int64');
  late final columnDouble = lib.lookupFunction<ffi.Double Function(ffi.Pointer<ffi.Void>, ffi.Int32), double Function(ffi.Pointer<ffi.Void>, int)>('sqlite3_column_double');
  late final columnText = lib.lookupFunction<ffi.Pointer<ffi.Uint8> Function(ffi.Pointer<ffi.Void>, ffi.Int32), ffi.Pointer<ffi.Uint8> Function(ffi.Pointer<ffi.Void>, int)>('sqlite3_column_text');
  late final columnBlob = lib.lookupFunction<ffi.Pointer<ffi.Uint8> Function(ffi.Pointer<ffi.Void>, ffi.Int32), ffi.Pointer<ffi.Uint8> Function(ffi.Pointer<ffi.Void>, int)>('sqlite3_column_blob');
  late final columnBytes = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>, ffi.Int32), int Function(ffi.Pointer<ffi.Void>, int)>('sqlite3_column_bytes');
  late final finalize = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>), int Function(ffi.Pointer<ffi.Void>)>('sqlite3_finalize');
  late final changes = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>), int Function(ffi.Pointer<ffi.Void>)>('sqlite3_changes');
  late final lastId = lib.lookupFunction<ffi.Int64 Function(ffi.Pointer<ffi.Void>), int Function(ffi.Pointer<ffi.Void>)>('sqlite3_last_insert_rowid');
  late final close = lib.lookupFunction<ffi.Int32 Function(ffi.Pointer<ffi.Void>), int Function(ffi.Pointer<ffi.Void>)>('sqlite3_close_v2');

  /// Bytes in C memory (freed by the caller), with a NUL after them.
  ffi.Pointer<ffi.Uint8> bytes(List<int> b) {
    final p = malloc(b.length + 1);
    final view = p.asTypedList(b.length + 1);
    view.setAll(0, b);
    view[b.length] = 0;
    return p;
  }

  String text(ffi.Pointer<ffi.Uint8> p) {
    if (p.address == 0) return '';
    var n = 0;
    while (p[n] != 0) {
      n++;
    }
    return cv.utf8.decode(p.asTypedList(n), allowMalformed: true);
  }
}

_Sqlite? _sqliteLib;
_Sqlite _sqlite() {
  if (_sqliteLib != null) return _sqliteLib!;
  ffi.DynamicLibrary? lib;
  for (final name in io.Platform.isMacOS ? ['/usr/lib/libsqlite3.dylib', 'libsqlite3.dylib'] : io.Platform.isWindows ? ['winsqlite3.dll', 'sqlite3.dll'] : io.Platform.isIOS ? <String>[] : ['libsqlite3.so.0', 'libsqlite3.so']) {
    try {
      lib = ffi.DynamicLibrary.open(name);
      break;
    } catch (_) {}
  }
  lib ??= io.Platform.isIOS ? ffi.DynamicLibrary.process() : null;
  if (lib == null) panic("SQLite isn't installed on this system (libsqlite3)");
  final libc = io.Platform.isWindows ? ffi.DynamicLibrary.open('ucrtbase.dll') : ffi.DynamicLibrary.process();
  return _sqliteLib = _Sqlite(lib, libc);
}

final Map<int, ffi.Pointer<ffi.Void>> _sqliteDbs = {};
final Map<int, String> _sqliteErrors = {};
var _sqliteNext = 1;

/// A statement prepared with its values bound, or null (its error noted).
ffi.Pointer<ffi.Void>? _sqlitePrepare(_Sqlite s, int id, ffi.Pointer<ffi.Void> db, String text, List params, List<ffi.Pointer<ffi.Uint8>> held) {
  final sql = s.bytes(cv.utf8.encode(text));
  held.add(sql);
  final out = s.malloc(8).cast<ffi.Pointer<ffi.Void>>();
  held.add(out.cast());
  if (s.prepare(db, sql, -1, out, ffi.nullptr) != 0) {
    _sqliteErrors[id] = s.text(s.errmsg(db));
    return null;
  }
  final stmt = out.value;
  final transient = ffi.Pointer<ffi.Void>.fromAddress(-1);
  for (var i = 0; i < params.length; i++) {
    final v = params[i];
    if (v == null) {
      s.bindNull(stmt, i + 1);
    } else if (v is bool) {
      s.bindInt(stmt, i + 1, v ? 1 : 0);
    } else if (v is int) {
      s.bindInt(stmt, i + 1, v);
    } else if (v is double) {
      if (v == v.truncateToDouble() && v.abs() < 9.0e15) {
        s.bindInt(stmt, i + 1, v.toInt());
      } else {
        s.bindDouble(stmt, i + 1, v);
      }
    } else if (v is List) {
      final b = s.bytes([for (final x in v) (x as num).toInt() & 255]);
      held.add(b);
      s.bindBlob(stmt, i + 1, b, v.length, transient);
    } else {
      final b = cv.utf8.encode(show(v));
      final p = s.bytes(b);
      held.add(p);
      s.bindText(stmt, i + 1, p, b.length, transient);
    }
  }
  return stmt;
}

dynamic _sqliteWith(int id, dynamic Function(_Sqlite s, ffi.Pointer<ffi.Void> db, List<ffi.Pointer<ffi.Uint8>> held) f) {
  _sqliteErrors.remove(id);
  final db = _sqliteDbs[id];
  if (db == null) {
    _sqliteErrors[id] = 'the database is closed';
    return null;
  }
  final s = _sqlite();
  final held = <ffi.Pointer<ffi.Uint8>>[];
  try {
    return f(s, db, held);
  } finally {
    for (final p in held) {
      s.free(p.cast());
    }
  }
}

final Map<String, dynamic Function(List<dynamic>)> _sqliteMod = {
  'open': (a) {
    final s = _sqlite();
    final path = show(a[0]);
    final name = s.bytes(cv.utf8.encode(path));
    final out = s.malloc(8).cast<ffi.Pointer<ffi.Void>>();
    try {
      final rc = s.open(name, out, 0x06 | 0x40, ffi.nullptr);
      final db = out.value;
      if (rc != 0) {
        writeErr("sqlite: can't open $path: ${db.address == 0 ? 'out of memory' : s.text(s.errmsg(db))}\n");
        if (db.address != 0) s.close(db);
        return null;
      }
      s.busy(db, 5000);
      final id = _sqliteNext++;
      _sqliteDbs[id] = db;
      return id;
    } finally {
      s.free(name.cast());
      s.free(out.cast());
    }
  },
  'exec': (a) => _sqliteWith((a[0] as num).toInt(), (s, db, held) {
        final sql = s.bytes(cv.utf8.encode(show(a[1])));
        held.add(sql);
        if (s.exec(db, sql, ffi.nullptr, ffi.nullptr, ffi.nullptr) != 0) {
          _sqliteErrors[(a[0] as num).toInt()] = s.text(s.errmsg(db));
          return false;
        }
        return true;
      }) ?? false,
  'run': (a) {
    final id = (a[0] as num).toInt();
    return _sqliteWith(id, (s, db, held) {
      final stmt = _sqlitePrepare(s, id, db, show(a[1]), (_arg(a, 2) as List?) ?? const [], held);
      if (stmt == null) return null;
      try {
        var rc = s.step(stmt);
        while (rc == 100) {
          rc = s.step(stmt);
        }
        if (rc != 101) {
          _sqliteErrors[id] = s.text(s.errmsg(db));
          return null;
        }
        return <String, dynamic>{'changes': s.changes(db), 'lastId': s.lastId(db)};
      } finally {
        s.finalize(stmt);
      }
    });
  },
  'query': (a) {
    final id = (a[0] as num).toInt();
    return _sqliteWith(id, (s, db, held) {
      final stmt = _sqlitePrepare(s, id, db, show(a[1]), (_arg(a, 2) as List?) ?? const [], held);
      if (stmt == null) return null;
      try {
        final n = s.columnCount(stmt);
        final names = [for (var i = 0; i < n; i++) s.text(s.columnName(stmt, i))];
        final rows = <dynamic>[];
        for (;;) {
          final rc = s.step(stmt);
          if (rc == 101) break;
          if (rc != 100) {
            _sqliteErrors[id] = s.text(s.errmsg(db));
            return null;
          }
          final row = <String, dynamic>{};
          for (var i = 0; i < n; i++) {
            switch (s.columnType(stmt, i)) {
              case 1:
                row[names[i]] = s.columnInt(stmt, i);
              case 2:
                row[names[i]] = s.columnDouble(stmt, i);
              case 3:
                row[names[i]] = s.text(s.columnText(stmt, i));
              case 4:
                final len = s.columnBytes(stmt, i);
                final p = s.columnBlob(stmt, i);
                row[names[i]] = len == 0 ? <dynamic>[] : <dynamic>[...p.asTypedList(len)];
              default:
                row[names[i]] = null;
            }
          }
          rows.add(row);
        }
        return rows;
      } finally {
        s.finalize(stmt);
      }
    });
  },
  'error': (a) => _sqliteErrors[(a[0] as num).toInt()] ?? '',
  'close': (a) {
    final db = _sqliteDbs.remove((a[0] as num).toInt());
    if (db != null) _sqlite().close(db);
    return null;
  },
};

final Map<String, dynamic Function(List<dynamic>)> _mqtt = {
  'publish': (a) {
    final broker = show(a[0]), topic = show(a[1]), message = show(a[2]);
    final retain = _arg(a, 3) == true;
    final q = _arg(a, 4);
    final qos = q == null ? 0 : (q as num).toInt();
    if (qos < 0 || qos > 2) {
      writeErr('mqtt publish to $broker failed: QoS $qos isn\'t one (0, 1 or 2)\n');
      return false;
    }
    try {
      final confirmed = _mqttWith(broker, (s) {
        if (qos == 0) {
          _mqttSend(s, _mqttPacket(0x30 | (retain ? 1 : 0), [..._mqttStr(topic), ...cv.utf8.encode(message)]));
          return true;
        }
        // QoS 1: wait for the PUBACK with the packet's number. QoS 2: for
        // its PUBREC, then send PUBREL and wait for the PUBCOMP. Without an
        // answer in 3 seconds, a packet is sent once more (a PUBLISH, DUP).
        final id = _mqttNextId();
        bool answered(List<int> first, List<int> again, int reply) {
          for (final p in [first, again]) {
            _mqttSend(s, p);
            final until = DateTime.now().add(const Duration(seconds: 3));
            for (var r = _mqttRead(s, until); r != null; r = _mqttRead(s, until)) {
              final (kind, body) = r;
              if (kind & 0xf0 == reply && body.length >= 2 && body[0] == id[0] && body[1] == id[1]) return true;
            }
          }
          return false;
        }

        List<int> pub(bool again) => _mqttPacket(0x30 | (qos << 1) | (retain ? 1 : 0) | (again ? 8 : 0), [..._mqttStr(topic), ...id, ...cv.utf8.encode(message)]);
        if (qos == 1) return answered(pub(false), pub(true), 0x40);
        if (!answered(pub(false), pub(true), 0x50)) return false;
        final release = _mqttPacket(0x62, id);
        return answered(release, release, 0x70);
      });
      if (!confirmed) writeErr('mqtt publish to $broker failed: the broker didn\'t confirm the message (QoS $qos)\n');
      return confirmed;
    } on _MqttError catch (e) {
      writeErr('mqtt publish to $broker failed: ${e.why}\n');
      return false;
    }
  },
  'receive': (a) {
    final broker = show(a[0]), topic = show(a[1]);
    final w = _arg(a, 2);
    final wait = w is num ? math_.max(0, w.toInt()) : 5000;
    try {
      return _mqttWith(broker, (s) {
        _mqttSend(s, _mqttPacket(0x82, [..._mqttNextId(), ..._mqttStr(topic), 0]));
        final until = DateTime.now().add(Duration(milliseconds: wait));
        String? got;
        for (var p = _mqttRead(s, until); p != null; p = _mqttRead(s, until)) {
          final (first, body) = p;
          if (first & 0xF0 != 0x30 || body.length < 2) continue;
          final n = (body[0] << 8) | body[1];
          final name = cv.utf8.decode(body.sublist(2, math_.min(2 + n, body.length)), allowMalformed: true);
          final skip = 2 + n + (first & 0x06 != 0 ? 2 : 0);
          if (_mqttMatches(topic, name) && skip <= body.length) {
            got = cv.utf8.decode(body.sublist(skip), allowMalformed: true);
            break;
          }
        }
        _mqttSend(s, _mqttPacket(0xA2, [..._mqttNextId(), ..._mqttStr(topic)]));
        // Up to the UNSUBACK, so a message sent meanwhile isn't left for the next call.
        final done = DateTime.now().add(const Duration(seconds: 5));
        for (var p = _mqttRead(s, done); p != null; p = _mqttRead(s, done)) {
          if (p.$1 == 0xB0) break;
        }
        return got;
      });
    } on _MqttError catch (e) {
      writeErr('mqtt receive from $broker failed: ${e.why}\n');
      return null;
    }
  },
};

// bits: a 64-bit Int's bits, as natively.
int _bitsInt(String name, dynamic v) {
  if (v is! int) panic('bits.$name works on Ints, not ${v == null ? 'nothing' : show(v)}');
  return v;
}

int _bitsPlaces(dynamic v, int high, String what) {
  if (v is! int || v < 0 || v > high) panic('$what is from 0 to $high, not ${show(v)}');
  return v;
}

final Map<String, dynamic Function(List<dynamic>)> _bits = {
  'and': (a) => _bitsInt('and', a[0]) & _bitsInt('and', _arg(a, 1)),
  'or': (a) => _bitsInt('or', a[0]) | _bitsInt('or', _arg(a, 1)),
  'xor': (a) => _bitsInt('xor', a[0]) ^ _bitsInt('xor', _arg(a, 1)),
  'not': (a) => ~_bitsInt('not', a[0]),
  'shiftLeft': (a) => _bitsInt('shiftLeft', a[0]) << _bitsPlaces(_arg(a, 1), 63, 'a shift'),
  'shiftRight': (a) => _bitsInt('shiftRight', a[0]) >> _bitsPlaces(_arg(a, 1), 63, 'a shift'),
  'signed': (a) {
    final w = _bitsPlaces(_arg(a, 1), 64, 'a width in bits');
    if (w == 0) panic('a width in bits is from 1 to 64, not 0');
    return _bitsInt('signed', a[0]).toSigned(w);
  },
};

// spi (elysium-rt/src/spi.rs): real buses are the native target's or the
// Arduino target's; here ELYSIUM_GPIO=sim writes each transfer and zeros come back.
int _spiInt(dynamic v, int low, int high, String what) {
  if (v is! int || v < low || v > high) panic('$what is a number from $low to $high, not ${v == null ? 'nothing' : show(v)}');
  return v;
}

final Map<String, dynamic Function(List<dynamic>)> _spi = {
  'transfer': (a) {
    final chip = _spiInt(_arg(a, 0), 0, 63, 'the chip select');
    final given = _arg(a, 1);
    if (given is! List) panic('spi.transfer sends a list of bytes, not ${given == null ? 'nothing' : show(given)}');
    final data = given.map(_i2cByte).toList();
    if (_arg(a, 2) != null) _spiInt(_arg(a, 2), 1000, 80000000, 'the SPI speed in Hz');
    if (_arg(a, 3) != null) _spiInt(_arg(a, 3), 0, 3, 'the SPI mode');
    if (!_gpioSim()) panic('real SPI needs the native target on a Raspberry Pi, or --target arduino for an Arduino or ESP32; ELYSIUM_GPIO=sim runs the program without it');
    writeErr('spi: chip $chip transfer [${data.join(', ')}]\n');
    return List<dynamic>.filled(data.length, 0, growable: true);
  },
};

final Map<String, dynamic Function(List<dynamic>)> _i2c = {
  'write': (a) {
    final at = _i2cAddress(a[0]);
    final given = _arg(a, 1);
    final List<int> data = given is List ? given.map(_i2cByte).toList() : given is int ? [_i2cByte(given)] : panic('i2c.write sends a list of bytes, not ${show(given)}');
    if (!_gpioSim()) _i2cReal();
    _i2cNote('$at write [${data.join(', ')}]');
    return null;
  },
  'read': (a) {
    final at = _i2cAddress(a[0]);
    final n = _i2cCount(_arg(a, 1));
    if (!_gpioSim()) _i2cReal();
    _i2cNote('$at read $n');
    return List<dynamic>.filled(n, 0, growable: true);
  },
  'readRegister': (a) {
    final at = _i2cAddress(a[0]);
    final r = _i2cByte(_arg(a, 1));
    final n = _i2cCount(_arg(a, 2));
    if (!_gpioSim()) _i2cReal();
    _i2cNote('$at read $n from register $r');
    return List<dynamic>.filled(n, 0, growable: true);
  },
};

final Map<String, dynamic Function(List<dynamic>)> _gpio = {
  'output': (a) {
    final p = _gpioPin(a[0]);
    _gpioPins[p] = ('out', false);
    if (!_gpioSim()) _gpioReal();
    _gpioNote('pin $p output');
    return null;
  },
  'input': (a) {
    final p = _gpioPin(a[0]);
    final given = _arg(a, 1);
    final k = given == null || '$given' == '' ? 'none' : '$given';
    if (!['up', 'down', 'none'].contains(k)) panic('a pull is "up", "down" or "none", not "$k"');
    _gpioPins[p] = ('in', k == 'up');
    if (!_gpioSim()) _gpioReal();
    _gpioNote('pin $p input${k == 'up' ? ' (pull up)' : k == 'down' ? ' (pull down)' : ''}');
    return null;
  },
  'write': (a) {
    final p = _gpioPin(a[0]);
    final m = _gpioPins[p];
    if (m == null || m.$1 != 'out') panic("pin $p isn't an output: call gpio.output($p) first");
    final on = a[1] == true || (a[1] is num && a[1] != 0);
    _gpioPins[p] = ('out', on);
    if (!_gpioSim()) _gpioReal();
    _gpioNote('pin $p ${on ? 'on' : 'off'}');
    return null;
  },
  'read': (a) {
    final p = _gpioPin(a[0]);
    final m = _gpioPins[p];
    if (m == null) panic("pin $p isn't set up: call gpio.input($p) first");
    if (!_gpioSim()) _gpioReal();
    return m.$2;
  },
  'analogRead': (a) {
    _gpioPin(a[0]);
    if (!_gpioSim()) _gpioReal();
    return 0;
  },
  'pwm': (a) {
    final p = _gpioPin(a[0]);
    if (!_gpioSim()) _gpioReal();
    final d = ((_arg(a, 1) as num?) ?? 0).toDouble().clamp(0.0, 1.0);
    _gpioNote('pin $p pwm ${(d * 100).round()}%');
    return null;
  },
};

final Map<String, dynamic Function(List<dynamic>)> _server = {
  'listen': (a) {
    // A server keeps the program running: don't exit when main returns.
    exitWhenDone = false;
    _serverListen(a[0], a[1] as Function, _arg(a, 2) as Function?);
    return null;
  },
  'send': (a) {
    final s = _sockets[(a[0] as num).toInt()];
    if (s == null) return false;
    s.$1.add(a[1] is String ? a[1] : show(a[1]));
    return true;
  },
  'broadcast': (a) {
    final text = a[0] is String ? a[0] as String : show(a[0]);
    for (final s in _sockets.values) {
      s.$1.add(text);
    }
    return _sockets.length;
  },
  'close': (a) {
    final s = _sockets[(a[0] as num).toInt()];
    if (s == null) return false;
    s.$1.close();
    return true;
  },
  'text': (a) => _serverReply(_arg(a, 1), a[0] is String ? a[0] : show(a[0]), _plain),
  'html': (a) => _serverReply(_arg(a, 1), '${a[0]}', 'text/html; charset=utf-8'),
  'json': (a) => _serverReply(_arg(a, 1), jsonStringify(a[0]), 'application/json'),
  'response': (a) {
    final h = <String, dynamic>{};
    final given = _arg(a, 2);
    if (given is Map) given.forEach((k, x) => h['$k'] = x is String ? x : show(x));
    return <String, dynamic>{'status': a[0], 'headers': h, 'body': _arg(a, 1)};
  },
  'file': (a) {
    final path = '${a[0]}';
    if (path.split('/').contains('..')) return null;
    final f = io.File(path);
    if (!f.existsSync()) return null;
    return <String, dynamic>{
      'status': 200,
      'headers': <String, dynamic>{'content-type': _serverTypes[path.split('.').last.toLowerCase()] ?? 'application/octet-stream'},
      'body': f.readAsBytesSync().toList(),
    };
  },
  'route': (a) => _serverRoute('${a[0]}', '${a[1]}'),
};
