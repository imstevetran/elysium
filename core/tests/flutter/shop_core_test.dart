import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:shop/main.dart';
import 'package:shop/elysium_ui.dart' as ui;

// The prices come from the core module `pricing`, compiled to native code
// (Rust) and called through dart:ffi.
void main() {
  testWidgets('the cart is priced by the native core module', (tester) async {
    await tester.pumpWidget(ui.ElysiumApp(home: App()));
    expect(find.text('2 items, 16.47'), findsOneWidget);
    expect(find.text('Address: /arion-hud-pro'), findsOneWidget);
    expect(find.text('Under 5.00: 1'), findsOneWidget);

    await tester.tap(find.text('Add 2.50'));
    await tester.pump();
    expect(find.text('3 items, 19.22'), findsOneWidget);
    // countWhere calls back into the app (a Dart closure) for each price.
    expect(find.text('Under 5.00: 2'), findsOneWidget);

    await tester.enterText(find.byType(TextField), 'Café & Bar 2027');
    await tester.pump();
    expect(find.text('Address: /caf-bar-2027'), findsOneWidget);
  });
}
