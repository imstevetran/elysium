import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:todo_app/main.dart';
import 'package:todo_app/elysium_ui.dart' as ui;

void main() {
  testWidgets('a recorded session puts a fresh app back in the same state', (tester) async {
    ui.history.clear();
    await tester.pumpWidget(ui.ElysiumApp(key: const ValueKey('first'), home: App()));
    await tester.enterText(find.byType(TextField), 'Ship');
    await tester.tap(find.text('Add'));
    await tester.pump();
    await tester.tap(find.text('Build an app'));
    await tester.pump();
    expect(find.text('1 left'), findsOneWidget);

    // What `elysium run --record` writes: one entry per change, with the
    // todos (objects of the app's own class) as plain JSON.
    final session = ui.session();
    final steps = jsonDecode(session) as List;
    expect(steps.map((s) => s['label']), ['App: draft ← TextField', 'App: Button onClick', 'App: onToggle']);
    expect(steps.last['component'], 'App');
    expect(steps.last['after']['todos'][1], {
      r'$class': 'Todo',
      r'$fields': {'title': 'Build an app', 'done': true},
    });

    // A new app, from the start, then the session replayed.
    ui.history.clear();
    await tester.pumpWidget(ui.ElysiumApp(key: const ValueKey('second'), home: App()));
    await tester.pump();
    expect(find.text('1 left'), findsOneWidget);
    expect(find.text('Ship'), findsNothing);
    elysiumReplay(session);
    await tester.pump();
    expect(find.text('Ship'), findsOneWidget);
    expect(find.text('1 left'), findsOneWidget);
    expect(ui.history.changes.length, 3);

    // The replayed todos are real ones: the app keeps working on them.
    await tester.tap(find.text('Ship'));
    await tester.pump();
    expect(find.text('All done!'), findsOneWidget);

    // And the step bar goes back through the replayed session.
    // Back to after the first change: "Ship" is only typed, not added.
    ui.history.goTo(1);
    await tester.pump();
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, 'Ship');
    expect(find.text('1 left'), findsOneWidget);
  });
}
