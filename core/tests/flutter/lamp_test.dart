import 'dart:ui' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:lamp/main.dart' as app;
import 'package:lamp/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

/// The colour (red, green, blue, 0 to 1) of the nearest triangle drawn over the point x, y.
List<double> colorAt(double x, double y) {
  double side(double ax, double ay, double bx, double by) => (bx - ax) * (y - ay) - (by - ay) * (x - ax);
  List<double>? color;
  for (final t in ui.gameTriangles3d) {
    final s = [side(t[0], t[1], t[2], t[3]), side(t[2], t[3], t[4], t[5]), side(t[4], t[5], t[0], t[1])];
    if (s.every((v) => v >= 0) || s.every((v) => v <= 0)) color = t.sublist(6, 9);
  }
  return color ?? const [-1, -1, -1];
}

void main() {
  testWidgets('lamps light what is near them, as natively', (tester) async {
    tester.view.physicalSize = const Size(640, 400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    app.main();
    await tester.pump(frame);
    await tester.pump(frame);
    // The same points as native_backend.rs's test: warm under one lamp,
    // blue under the other, dark away from both.
    final warm = colorAt(250, 215);
    expect(warm[0], greaterThan(90 / 255));
    expect(warm[0] - warm[2], greaterThan(15 / 255));
    final blue = colorAt(430, 190);
    expect(blue[2], greaterThan(110 / 255));
    expect(blue[2] - blue[0], greaterThan(50 / 255));
    expect(colorAt(320, 340).every((v) => v < 75 / 255), isTrue);
  });
}
