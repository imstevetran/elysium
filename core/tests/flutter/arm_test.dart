import 'dart:io';
import 'dart:math' as math;
import 'dart:ui' show Size;
import 'package:flutter_test/flutter_test.dart';
import 'package:arm/main.dart' as app;
import 'package:arm/elysium_rt.dart' as ely;
import 'package:arm/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

/// The middle of the arm's top (the cap: its last two triangles).
List<double> tip(List<ely.Part3> parts) {
  final top = [for (final t in parts[0].tris.reversed.take(2)) ...t.p];
  return [for (var k = 0; k < 3; k++) top.map((p) => p[k]).reduce((a, b) => a + b) / top.length];
}

void main() {
  test('the arm follows its joints, as natively', () {
    final model = ely.Scene3D.loadGltf('arm.glb', File('assets/arm.glb').readAsBytesSync(), (_) => null);
    expect([for (final a in model.animations) a.name], ['Wave', 'Nod']);
    expect(model.animation('Nod'), 1);
    expect(model.animation('Run'), isNull);
    final rest = tip(model.pose());
    expect(rest[0], closeTo(0, 1e-4));
    expect(rest[1], closeTo(3, 1e-4));
    // Half a second into Wave, the elbow and the wrist have each turned 0.6.
    final at = tip(model.pose(0, 0.5));
    expect(at[0], closeTo(-(math.sin(0.6) + math.sin(1.2)), 1e-3));
    expect(at[1], closeTo(1 + math.cos(0.6) + math.cos(1.2), 1e-3));
    expect(tip(model.pose(0, 2.5))[0], closeTo(at[0], 1e-4));
    // Nod steps.
    expect(tip(model.pose(1, 0.4))[2], closeTo(0, 1e-4));
    expect(tip(model.pose(1, 0.6))[2], closeTo(3 * math.sin(0.5), 1e-3));
  });

  testWidgets('two posed arms and their shadows are drawn', (tester) async {
    tester.view.physicalSize = const Size(480, 360);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    app.main();
    await tester.pump(frame);
    await tester.pump(frame);
    await tester.pump(frame);
    final drawn = ui.gameDrawn;
    expect(drawn, contains('model arm.glb -1.3 0 0'));
    expect(drawn, contains('model arm.glb 1.3 0 0 1 0 #3a86ff'));
    // The ground, both arms' faces toward the camera, and their shadows.
    final tris = drawn.indexWhere((d) => d.startsWith('3d '));
    expect(tris, greaterThanOrEqualTo(0));
    expect(int.parse(drawn[tris].split(' ')[1]), greaterThan(100));
  });
}
