import 'dart:io';
import 'dart:ui' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:morph/main.dart' as app;
import 'package:morph/elysium_rt.dart' as ely;
import 'package:morph/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

/// The highest (k = 1) or rightmost (k = 0) corner of part `p`.
double most(List<ely.Part3> parts, int p, int k) => [for (final t in parts[p].tris) for (final c in t.p) c[k]].reduce((a, b) => a > b ? a : b);

void main() {
  test('morph targets move the corners by their weights, as natively', () {
    final model = ely.Scene3D.loadGltf('morph.gltf', File('assets/morph.gltf').readAsBytesSync(), (_) => null);
    expect([for (final a in model.animations) a.name], ['Stretch']);
    // The parts come out last node first: the tall box, then the stretching one.
    final rest = model.pose();
    expect(most(rest, 1, 1), closeTo(1, 1e-5));
    // The second box keeps its own weights: tall.
    expect(most(rest, 0, 1), closeTo(2.5, 1e-5));
    expect(most(model.pose(0, 0.5), 1, 1), closeTo(1.75, 1e-5));
    expect(most(model.pose(0, 1.0), 1, 1), closeTo(2.5, 1e-5));
    final lean = model.pose(0, 1.9);
    expect(most(lean, 1, 0), closeTo(-1.2 + 0.5 + 0.8 * 0.9, 1e-4));
    expect(most(lean, 1, 1), closeTo(1 + 1.5 * 0.1, 1e-4));
  });

  testWidgets('the posed model is drawn', (tester) async {
    tester.view.physicalSize = const Size(480, 360);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    app.main();
    await tester.pump(frame);
    await tester.pump(frame);
    expect(ui.gameDrawn, contains('model morph.gltf 0 0 0'));
  });
}
