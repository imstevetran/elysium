// Videos for game.video (decision 30): the platform's own player (AVPlayer
// on iOS and macOS, ExoPlayer on Android) through the video_player plugin.
// Elysium adds this file, and the plugin, only to apps that play videos.
import 'package:flutter/widgets.dart';
import 'package:video_player/video_player.dart';
import 'elysium_ui.dart' as ui;

class AppVideos implements ui.GameVideos {
  final Map<String, VideoPlayerController> players = {};

  @override
  void start(String name) {
    final v = VideoPlayerController.asset('assets/$name');
    players[name] = v;
    v.initialize().then((_) => v.play(), onError: (Object e) => debugPrint("can't play the video assets/$name: $e"));
  }

  VideoPlayerController? _ready(String name) {
    final v = players[name];
    return v != null && v.value.isInitialized ? v : null;
  }

  @override
  double time(String name) => (_ready(name)?.value.position.inMicroseconds ?? 0) / 1e6;

  @override
  bool done(String name) {
    final v = _ready(name);
    return v != null && v.value.duration > Duration.zero && v.value.position >= v.value.duration;
  }

  @override
  Size? size(String name) => _ready(name)?.value.size;

  @override
  Widget? view(String name) {
    final v = _ready(name);
    return v == null ? null : VideoPlayer(v);
  }
}
