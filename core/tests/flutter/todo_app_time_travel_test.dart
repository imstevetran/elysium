import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:todo_app/main.dart';
import 'package:todo_app/elysium_ui.dart' as ui;

void main() {
  testWidgets('steps back and forward through changes', (tester) async {
    ui.history.clear();
    await tester.pumpWidget(ui.ElysiumApp(home: App()));
    expect(find.text('1 left'), findsOneWidget);

    // Typing is one change, adding is another, ticking a row is a third.
    await tester.enterText(find.byType(TextField), 'S');
    await tester.enterText(find.byType(TextField), 'Ship');
    await tester.tap(find.text('Add'));
    await tester.pump();
    await tester.tap(find.text('Build an app'));
    await tester.pump();
    expect(find.text('1 left'), findsOneWidget);
    expect(ui.history.changes.map((c) => c.label).toList(),
        ['App: draft ← TextField', 'App: Button onClick', 'App: onToggle']);
    expect(find.text('3/3  App: onToggle'), findsOneWidget);

    // Back past the tick: "Build an app" is open again.
    await tester.tap(find.byTooltip('Step back'));
    await tester.pump();
    expect(find.text('2 left'), findsOneWidget);

    // Back past the add: the new todo is gone and the field holds "Ship" again.
    await tester.tap(find.byTooltip('Step back'));
    await tester.pump();
    expect(find.text('Ship'), findsOneWidget); // only in the field
    expect(find.text('1 left'), findsOneWidget);
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, 'Ship');

    // Forward twice brings it all back.
    await tester.tap(find.byTooltip('Step forward'));
    await tester.tap(find.byTooltip('Step forward'));
    await tester.pump();
    expect(find.text('1 left'), findsOneWidget);
    expect(find.text('Ship'), findsOneWidget);
    expect(ui.history.cursor, 3);

    // A new change after stepping back drops the old future.
    ui.history.goTo(1);
    await tester.pump();
    await tester.tap(find.text('Remove').first);
    await tester.pump();
    expect(ui.history.changes.length, 2);
    expect(ui.history.changes.last.label, 'App: onRemove');
  });
}
