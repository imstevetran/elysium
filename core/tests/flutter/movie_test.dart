import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:movie/main.dart' as app;
import 'package:movie/elysium_ui.dart' as ui;
import 'package:movie/elysium_video.dart';

const frame = Duration(microseconds: 16667);

void main() {
  testWidgets('the video is drawn in its place and has a player', (tester) async {
    app.main();
    await tester.pump();
    await tester.pump(frame);
    // Under the bar, over the background.
    expect(ui.gameDrawn, containsAllInOrder(['clear #202020', 'video redblue.mp4 80 60']));
    expect(ui.gameDrawn.last, startsWith('rect 80 190'));
    // The app hands videos to the platform's player.
    expect(ui.gameVideos, isA<AppVideos>());
    // The video is bundled with the app.
    final mp4 = await tester.runAsync(() => rootBundle.load('assets/redblue.mp4'));
    expect(mp4!.lengthInBytes, greaterThan(0));
    // No player runs in a widget test: it reads as not started.
    expect(ui.gameVideos!.time('redblue.mp4'), 0.0);
    expect(ui.gameVideos!.done('redblue.mp4'), isFalse);
  });
}
