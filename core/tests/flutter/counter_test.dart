import 'package:flutter_test/flutter_test.dart';
import 'package:counter/main.dart';
import 'package:counter/elysium_ui.dart' as ui;

void main() {
  testWidgets('counts taps', (tester) async {
    await tester.pumpWidget(ui.ElysiumApp(home: Counter()));
    expect(find.text('Count: 0'), findsOneWidget);
    await tester.tap(find.text('Increment'));
    await tester.tap(find.text('Increment'));
    await tester.pump();
    expect(find.text('Count: 2'), findsOneWidget);
  });
}
