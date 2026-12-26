import 'dart:ui' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:roof/main.dart' as app;
import 'package:roof/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

void main() {
  testWidgets('tilted boxes, a mesh and a stretched cube are drawn', (tester) async {
    tester.view.physicalSize = const Size(640, 400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    app.main();
    await tester.pump(frame);
    await tester.pump(frame);
    final drawn = ui.gameDrawn;
    // Each slope: kept, moved, turned, drawn, and put back.
    expect(drawn.where((d) => d.trim() == 'push').length, 3);
    expect(drawn.where((d) => d.trim() == 'pop').length, 3);
    expect(drawn, anyElement(startsWith('rotate 0 0 -0.6')));
    expect(drawn, anyElement(startsWith('scaleBy 0.4 1.4 0.4')));
    expect(drawn, anyElement(startsWith('mesh ')));
    // The faces turned toward the camera, the big ones cut in pieces to sort.
    final tris = drawn.firstWhere((d) => d.startsWith('3d '));
    expect(int.parse(tris.split(' ')[1]), greaterThan(60));
  });
}
