import 'dart:ui' show Offset, Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:fingers/main.dart' as app;
import 'package:fingers/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

void main() {
  testWidgets('each finger is a touch, in the order they touched', (tester) async {
    // A screen the game's size, so screen and game pixels are the same.
    tester.view.physicalSize = const Size(360, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    app.main();
    await tester.pump(frame);
    expect(ui.gameDrawn, contains('text "FINGERS 0" 12 12'));

    final one = await tester.startGesture(const Offset(100, 200), pointer: 1);
    final two = await tester.startGesture(const Offset(250, 500), pointer: 2);
    await tester.pump(frame);
    expect(ui.gameDrawn, contains('text "FINGERS 2" 12 12'));
    expect(ui.gameDrawn, contains('circle 100 200 40 #f5b041'));
    expect(ui.gameDrawn, contains('circle 250 500 40 #3a86ff'));

    await two.moveTo(const Offset(260, 480));
    await tester.pump(frame);
    expect(ui.gameDrawn, contains('circle 260 480 40 #3a86ff'));

    // The first finger lifts: the second is now the only one.
    await one.up();
    await tester.pump(frame);
    expect(ui.gameDrawn, contains('text "FINGERS 1" 12 12'));
    expect(ui.gameDrawn, contains('circle 260 480 40 #f5b041'));
    await two.up();
    await tester.pump(frame);
    expect(ui.gameDrawn, contains('text "FINGERS 0" 12 12'));
  });
}
