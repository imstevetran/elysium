import 'package:flutter_test/flutter_test.dart';
import 'package:starminer/main.dart' as app;
import 'package:starminer/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

void main() {
  testWidgets('the intro video plays, then a tap starts field 1', (tester) async {
    app.main();
    await tester.pump();
    await tester.pump(frame);
    expect(ui.gameDrawn, contains('video intro.mp4 60 110'));

    await tester.tapAt(const Offset(400, 300));
    await tester.pump(frame);
    await tester.pump(frame);
    // Field 1 is the same on every target: 52 fuel, the ship in the middle.
    expect(ui.gameDrawn, contains('text "FUEL 52" 130 10'));
    expect(ui.gameDrawn, contains('circle 195 285 11 #f5b041'));
    expect(ui.gameDrawn.where((l) => l.endsWith(' 9 #5ce1e6')).length, 6);
  });
}
