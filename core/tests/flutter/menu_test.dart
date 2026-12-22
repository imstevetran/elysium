import 'dart:ui' show Offset, Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:menu/main.dart' as app;
import 'package:menu/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

void main() {
  testWidgets('the menu is drawn by the game and its buttons click', (tester) async {
    // A screen the game's size, so screen and game pixels are the same.
    tester.view.physicalSize = const Size(480, 320);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    app.main();
    await tester.pump(frame);
    // The card at (330, 60), 140 wide: its column 12 in, the Pause button
    // under MENU (16 tall, then 8 of gap), its label centred.
    expect(ui.gameDrawn, contains('rect 330 60 140 148 #24273a'));
    expect(ui.gameDrawn, contains('rect 342 96 116 36 #3b82f6'));
    expect(ui.gameDrawn, contains('text "Pause" 376 106'));
    expect(ui.gameDrawn, contains('text "clicks 0" 342 184'));

    await tester.tapAt(const Offset(400, 114));
    await tester.pump(frame);
    await tester.pump(frame);
    expect(ui.gameDrawn, contains('text "Play" 380.8 106'));
    // Paused: Faster can't be clicked, and the menu counted the click.
    expect(ui.gameDrawn, contains('rect 342 140 116 36 #4b5563'));
    expect(ui.gameDrawn, contains('text "clicks 1" 342 184'));
  });
}
