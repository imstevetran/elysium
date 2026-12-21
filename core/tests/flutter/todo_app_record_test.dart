import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:todo_app/main.dart';
import 'package:todo_app/elysium_ui.dart' as ui;

/// What a person does in a recorded run. `cargo test` runs this with
/// recording on and keeps its printed changes, as `elysium run --record` does.
void main() {
  testWidgets('a session to record', (tester) async {
    ui.history.clear();
    await tester.pumpWidget(ui.ElysiumApp(home: App()));
    await tester.enterText(find.byType(TextField), 'S');
    await tester.enterText(find.byType(TextField), 'Ship it');
    await tester.tap(find.text('Add'));
    await tester.pump();
    await tester.tap(find.text('Remove').first);
    await tester.pump();
    expect(find.text('Try Elysium'), findsNothing);
  });
}
