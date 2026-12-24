import 'package:flutter_test/flutter_test.dart';
import 'package:children/main.dart';
import 'package:children/elysium_ui.dart' as ui;

void main() {
  testWidgets('a component holds the views it is given', (tester) async {
    await tester.pumpWidget(ui.ElysiumApp(home: App()));
    expect(find.text('Counter'), findsOneWidget);
    expect(find.text('Count: 0'), findsOneWidget);
    expect(find.text('Empty'), findsOneWidget);
    await tester.tap(find.text('Add'));
    await tester.pump();
    expect(find.text('Count: 1'), findsOneWidget);
  });
}
