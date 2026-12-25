import 'dart:ui' show Offset, Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:game_view/main.dart' as app;
import 'package:game_view/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

void main() {
  testWidgets('a game in a box of a page', (tester) async {
    tester.view.physicalSize = const Size(900, 500);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    app.main();
    await tester.pump(frame);
    await tester.pump(frame);
    // Its box is its size, and it draws with the theme's roles.
    expect(tester.getSize(find.byType(ui.GameView)), const Size(480, 320));
    expect(ui.gameViewDrawn, contains('text "480.0 x 320.0" 30 30'));
    expect(ui.gameViewDrawn.any((d) => d.startsWith('rect 260 20 200 280 ')), isTrue);
    expect(find.text('Picked: nothing'), findsOneWidget);

    // A click on its right half changes the component's state.
    final at = tester.getTopLeft(find.byType(ui.GameView));
    await tester.tapAt(at + const Offset(400, 160));
    await tester.pump(frame);
    await tester.pump(frame);
    expect(find.text('Picked: the garage'), findsOneWidget);
    expect(find.text('Clicks: 1'), findsOneWidget);
  });
}
