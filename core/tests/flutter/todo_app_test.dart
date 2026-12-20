import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:todo_app/main.dart';
import 'package:todo_app/elysium_ui.dart' as ui;

void main() {
  testWidgets('adds, ticks off and removes todos', (tester) async {
    await tester.pumpWidget(ui.ElysiumApp(home: App()));
    expect(find.text('1 left'), findsOneWidget);

    await tester.enterText(find.byType(TextField), 'Ship it');
    await tester.tap(find.text('Add'));
    await tester.pump();
    expect(find.text('2 left'), findsOneWidget);
    expect(find.text('Ship it'), findsOneWidget);
    // The field is cleared after adding.
    expect(tester.widget<TextField>(find.byType(TextField)).controller!.text, '');

    await tester.tap(find.text('Build an app'));
    await tester.pump();
    expect(find.text('1 left'), findsOneWidget);

    await tester.tap(find.text('Remove').last);
    await tester.pump();
    expect(find.text('Ship it'), findsNothing);
    expect(find.text('All done!'), findsOneWidget);
  });
}
