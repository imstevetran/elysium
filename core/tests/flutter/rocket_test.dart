import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:rocket/main.dart' as app;
import 'package:rocket/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

/// `image rocket.png 148 456` → 148.0
double rocketX() => double.parse(ui.gameDrawn.firstWhere((l) => l.startsWith('image rocket.png ')).split(' ')[2]);

void main() {
  testWidgets('the rocket is a picture from the assets, and steers', (tester) async {
    app.main();
    await tester.pump();
    await tester.pump(frame);
    expect(ui.gameDrawn, contains('image rocket.png 148 456'));
    // The picture is bundled with the app.
    final png = await tester.runAsync(() => rootBundle.load('assets/rocket.png'));
    expect(png!.lengthInBytes, greaterThan(0));

    await tester.sendKeyDownEvent(LogicalKeyboardKey.arrowRight);
    for (var i = 0; i < 10; i++) {
      await tester.pump(frame);
    }
    await tester.sendKeyUpEvent(LogicalKeyboardKey.arrowRight);
    await tester.pump(frame);
    expect(rocketX(), greaterThan(180));
  });
}
