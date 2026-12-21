import 'package:flutter/widgets.dart' show Scrollable;
import 'package:flutter_test/flutter_test.dart';
import 'package:long_list/main.dart';
import 'package:long_list/elysium_ui.dart' as ui;

void main() {
  testWidgets('a long list builds only the rows on screen', (tester) async {
    await tester.pumpWidget(ui.ElysiumApp(home: App()));
    // 5000 rows; a screenful is built.
    final built = find.textContaining(RegExp(r'^Row ')).evaluate().length;
    expect(built, greaterThan(5));
    expect(built, lessThan(60));
    expect(find.text('Row 0'), findsOneWidget);
    expect(find.text('Row 300'), findsNothing);
    // Far down the list, a row still works.
    await tester.scrollUntilVisible(find.text('Row 300'), 400, scrollable: find.byType(Scrollable).first, maxScrolls: 200);
    await tester.ensureVisible(find.text('Row 300'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Row 300'));
    await tester.pump();
    await tester.scrollUntilVisible(find.text('Picked: Row 300'), -400, scrollable: find.byType(Scrollable).first, maxScrolls: 200);
    expect(find.text('Picked: Row 300'), findsOneWidget);
  });
}
