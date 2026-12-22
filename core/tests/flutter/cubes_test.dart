import 'dart:ui' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:cubes/main.dart' as app;
import 'package:cubes/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

void main() {
  testWidgets('a 3D scene is drawn under its 2D bar', (tester) async {
    tester.view.physicalSize = const Size(640, 400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    app.main();
    await tester.pump(frame);
    await tester.pump(frame);
    final drawn = ui.gameDrawn;
    expect(drawn, contains('plane 0 0 0 10 10 #5c9e46'));
    expect(drawn, anyElement(startsWith('cube 0 1 0 1.5 #e53935')));
    expect(drawn, contains('sphere 1.6 0.6 0 0.6 #fdd835'));
    expect(drawn, contains('model pyramid.obj 2.4 0 -2.2 1.4 0.3 #7e57c2'));
    // The crate wears a picture from the assets.
    expect(drawn, anyElement(allOf(startsWith('box '), contains('crate.png'))));
    // A glTF model with its own colours (no colour in the call).
    expect(drawn, anyElement(startsWith('model tree.glb -3.4 0 1.2 1.3')));
    // The ground (2 triangles) and the faces of the cube, ball and crate
    // that turn toward the camera, drawn before the bar on top.
    final tris = drawn.indexWhere((d) => d.startsWith('3d '));
    // (The pyramid's faces join them once its file has loaded.)
    expect(int.parse(drawn[tris].split(' ')[1]), greaterThanOrEqualTo(258));
    expect(tris, lessThan(drawn.indexOf('rect 0 0 640 36 #00000088')));
  });
}
