import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:todo_app/main.dart';
import 'package:todo_app/elysium_ui.dart' as ui;

/// A session file written by `elysium run --record` (`cargo test` passes its path).
const file = String.fromEnvironment('ELYSIUM_SESSION');

void main() {
  testWidgets('a recorded session file replays', (tester) async {
    ui.history.clear();
    await tester.pumpWidget(ui.ElysiumApp(home: App()));
    elysiumReplay(File(file).readAsStringSync());
    await tester.pump();
    expect(ui.history.changes.map((c) => c.label).toList(), ['App: draft ← TextField', 'App: Button onClick', 'App: onRemove']);
    expect(find.text('Try Elysium'), findsNothing);
    expect(find.text('Ship it'), findsOneWidget);
    expect(find.text('2 left'), findsOneWidget);
  }, skip: file.isEmpty);
}
