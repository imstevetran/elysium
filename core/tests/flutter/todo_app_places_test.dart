import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:todo_app/main.dart';
import 'package:todo_app/elysium_rt.dart' as ely;

void main() {
  test('a frame of main.dart names its line in the .elyx file', () {
    ely.places($placeFiles, $placeRuns);
    final lines = File('lib/main.dart').readAsLinesSync();
    // The add handler's first statement: line 54 of todo_app.elyx.
    final at = lines.indexWhere((l) => l.contains('[Todo(draft, false)]')) + 1;
    expect(at, greaterThan(0));
    expect(ely.placeOf(at), endsWith('todo_app.elyx:54'));
    final trace = StackTrace.fromString('#0      _AppState.add (package:todo_app/main.dart:$at:7)\n'
        '#1      ely.call (package:todo_app/elysium_rt.dart:10:3)');
    expect(ely.where(trace), matches(RegExp(r'^  at _AppState\.add \(.*todo_app\.elyx:54\)\n$')));
  });
}
