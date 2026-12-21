import 'dart:io';
import 'dart:ui' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:lazy_panel/main.dart';
import 'package:lazy_panel/elysium_ui.dart' as ui;

void main() {
  test('the settings panel is in a deferred library', () {
    final main = File('lib/main.dart').readAsStringSync();
    expect(main, contains("import 'lazy_settings.dart' deferred as lazy_settings;"));
    expect(main, isNot(contains('class Settings ')));
    expect(File('lib/lazy_settings.dart').readAsStringSync(), contains('class Settings '));
  });

  testWidgets('opens once loaded, keeps the page state, and works', (tester) async {
    // Tall enough for the whole panel (30 rows) and its Close button.
    tester.view.physicalSize = const Size(800, 3000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(ui.ElysiumApp(home: App()));
    await tester.tap(find.text('Tap'));
    await tester.tap(find.text('Settings'));
    await tester.pump();
    // The library loads, then the panel draws.
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 50)));
    await tester.pumpAndSettle();
    expect(find.text('Taps: 1'), findsOneWidget);
    expect(find.text('Changes: 0'), findsOneWidget);
    await tester.tap(find.text('Option number 1'));
    await tester.pump();
    expect(find.text('Changes: 1'), findsOneWidget);
    await tester.tap(find.text('Close'));
    await tester.pump();
    expect(find.text('Changes: 1'), findsNothing);
    expect(find.byType(ui.Lazy), findsNothing);
  });
}
