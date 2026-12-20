import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:paddle/main.dart' as app;
import 'package:paddle/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

/// `circle 375.0 380.0 10 #f5b041` → [375.0, 380.0]
List<double> at(String kind) {
  final line = ui.gameDrawn.firstWhere((l) => l.startsWith('$kind '));
  return line.split(' ').skip(1).take(2).map(double.parse).toList();
}

void main() {
  testWidgets('the game runs, draws, and takes keys', (tester) async {
    app.main();
    await tester.pump();
    for (var i = 0; i < 45; i++) {
      await tester.pump(frame);
    }
    // 0.75 s of flight from (240, 200) at (180, 240) pixels a second.
    final ball = at('circle');
    expect(ball[0], closeTo(375, 0.5));
    expect(ball[1], closeTo(380, 0.5));
    expect(ui.gameDrawn, contains('text "SCORE 0" 16 16'));

    // The left arrow moves the paddle left.
    final before = at('rect')[0];
    await tester.sendKeyDownEvent(LogicalKeyboardKey.arrowLeft);
    for (var i = 0; i < 10; i++) {
      await tester.pump(frame);
    }
    await tester.sendKeyUpEvent(LogicalKeyboardKey.arrowLeft);
    expect(at('rect')[0], lessThan(before - 50));

    // The ball gets past the paddle; Space starts again.
    for (var i = 0; i < 90; i++) {
      await tester.pump(frame);
    }
    expect(ui.gameDrawn, contains('text "MISSED!" 170 280'));
    await tester.sendKeyEvent(LogicalKeyboardKey.space);
    await tester.pump(frame);
    await tester.pump(frame);
    expect(ui.gameDrawn.any((l) => l.contains('MISSED')), isFalse);
    expect(at('circle')[1], closeTo(200, 10));
  });
}
