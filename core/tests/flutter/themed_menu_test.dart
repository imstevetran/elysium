import 'dart:ui' show Offset, Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:themed_menu/main.dart' as app;
import 'package:themed_menu/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

void main() {
  testWidgets('a game menu takes the theme', (tester) async {
    tester.view.physicalSize = const Size(400, 300);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    app.main();
    await tester.pump(frame);
    // The game's own drawing names a role, and the views take the theme's:
    // the Card its surface, the Buttons primary and their variant, all
    // rounded by its radius (10).
    expect(ui.gameDrawn, contains('rect 340 20 40 40 primary'));
    expect(ui.gameDrawn, contains('rrect 20 20 300 128 10 surface null null'));
    expect(ui.gameDrawn, contains('rrect 32 56 276 36 10 primary null null'));
    expect(ui.gameDrawn, contains('rrect 32 100 276 36 10 danger null null'));
    expect(ui.gameDrawn, contains('text "Paused · saved 0 times" 32 32'));

    await tester.tapAt(const Offset(170, 74));
    await tester.pump(frame);
    await tester.pump(frame);
    expect(ui.gameDrawn, contains('text "Paused · saved 1 times" 32 32'));
  });
}
