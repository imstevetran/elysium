import 'dart:ui' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:lights/main.dart' as app;
import 'package:lights/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

/// The red (0 to 1) of the nearest triangle drawn over the point x, y.
double redAt(double x, double y) {
  double side(double ax, double ay, double bx, double by) => (bx - ax) * (y - ay) - (by - ay) * (x - ax);
  double? red;
  for (final t in ui.gameTriangles3d) {
    final s = [side(t[0], t[1], t[2], t[3]), side(t[2], t[3], t[4], t[5]), side(t[4], t[5], t[0], t[1])];
    if (s.every((v) => v >= 0) || s.every((v) => v <= 0)) red = t[6];
  }
  return red ?? -1;
}

void main() {
  testWidgets('added lights light the faces they reach, as natively', (tester) async {
    tester.view.physicalSize = const Size(640, 400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    app.main();
    await tester.pump(frame);
    await tester.pump(frame);
    // The same points as native_backend.rs's test: the sphere's right side
    // gets only the added light from the right; its underside gets neither.
    expect(redAt(370, 200), greaterThan(150 / 255));
    expect(redAt(320, 240), lessThan(110 / 255));
    expect(redAt(285, 170), greaterThan(180 / 255));
  });
}
