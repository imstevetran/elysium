import 'package:flutter_test/flutter_test.dart';
import 'package:sprites/main.dart' as app;
import 'package:sprites/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

/// The big sprite's frame: `sprite walker.png 32 0 128 40` → 32.0
double bigFrame() => double.parse(ui.gameDrawn.firstWhere((l) => l.startsWith('sprite walker.png ') && l.endsWith(' 128 40')).split(' ')[2]);

void main() {
  testWidgets('sprites are frames of one picture, and the big one animates', (tester) async {
    app.main();
    await tester.pump();
    await tester.pump(frame);
    // The four frames on their own, side by side.
    for (final f in [0, 1, 2, 3]) {
      expect(ui.gameDrawn, contains('sprite walker.png ${f * 16} 0 ${100 + f * 32} 140'));
    }
    expect(ui.gameDrawn, contains('image walker.png 96 190'));
    final first = bigFrame();
    // A tenth of a second later it shows the next frame.
    for (var i = 0; i < 7; i++) {
      await tester.pump(frame);
    }
    expect(bigFrame(), (first + 16) % 64);
  });
}
