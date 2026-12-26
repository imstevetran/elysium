// ==== Elysium views for Flutter ====
// Every Elysium view is `view(name, named values, values, children, events)`.
// The Elysium checker has already checked each one, so this file only has to
// draw it.
// ignore_for_file: non_constant_identifier_names
library;

import 'package:flutter/foundation.dart' show kDebugMode, listEquals, defaultTargetPlatform, TargetPlatform;
import 'package:flutter/gestures.dart' show PointerScrollEvent;
import 'package:flutter/scheduler.dart' show Ticker;
import 'package:flutter/rendering.dart' show RenderProxyBox;
import 'dart:convert' as cv;
import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/services.dart' show Clipboard, ClipboardData, KeyDownEvent, KeyRepeatEvent, KeyUpEvent, MethodChannel, MissingPluginException, PhysicalKeyboardKey, rootBundle, FontLoader, HardwareKeyboard, TextInput, TextInputConnection, TextInputClient, TextInputConfiguration, TextInputAction, TextEditingValue, TextSelection, AutofillScope, RawFloatingCursorPoint;
import 'package:material_ui/material_ui.dart';

import 'elysium_rt.dart' as ely;

const _sound = MethodChannel('elysium/game');

/// Run the program's setup, then show the root component.
/// Videos (`game.video`, decision 30) are played by the platform's video
/// player: apps that use them get `elysium_video.dart`, which puts one here.
abstract class GameVideos {
  /// Open and start `assets/<name>` (called the first time it's drawn).
  void start(String name);
  double time(String name);
  bool done(String name);
  /// Its size, once it's ready.
  Size? size(String name);
  /// The picture, once it's ready.
  Widget? view(String name);
}

GameVideos? gameVideos;

/// Where a video goes among the frame's drawing: what is drawn before it is
/// under it, what is drawn after it is over it.
class _VideoOp {
  final String name;
  final double x, y;
  final double? w, h;
  _VideoOp(this.name, this.x, this.y, this.w, this.h);
}

void start(dynamic Function() setup, Widget Function()? root) {
  WidgetsFlutterBinding.ensureInitialized();
  ely.exitWhenDone = false;
  var line = '';
  ely.writer = (s) {
    line += s;
    final parts = line.split('\n');
    line = parts.removeLast();
    for (final p in parts) {
      debugPrint(p);
    }
  };
  ely.errWriter = (s) => debugPrint(s.trimRight());
  // The clipboard is Flutter's; on a phone a shared file goes to the share
  // sheet and a picture to the clipboard through the app's plugin (a
  // computer keeps the runtime's: the Downloads folder, the system's tool).
  ely.copyText = (t) {
    Clipboard.setData(ClipboardData(text: t));
    return true;
  };
  final phone = defaultTargetPlatform == TargetPlatform.iOS || defaultTargetPlatform == TargetPlatform.android;
  if (phone) {
    ely.shareFile = (name, bytes) {
      _sound.invokeMethod<void>('share', {'name': name, 'bytes': bytes}).catchError((Object e) => debugPrint('the file could not be shared: $e'));
      return null;
    };
  }
  if (phone || defaultTargetPlatform == TargetPlatform.macOS) {
    ely.copyPicture = (png) {
      _sound.invokeMethod<bool>('copyPicture', {'bytes': png}).catchError((Object e) {
        debugPrint('the picture could not be copied: $e');
        return false;
      });
      return true;
    };
  }
  // An error in a handler or a frame: Flutter shows it as always, then
  // where it was in the Elysium source.
  final shown = FlutterError.onError;
  FlutterError.onError = (details) {
    shown?.call(details);
    final at = ely.where(details.stack);
    if (at.isNotEmpty) debugPrint('In the Elysium source:\n${at.trimRight()}');
  };
  // Each call goes to the game drawing now: the app's, or a <Game> view's.
  ely.modules['game'] = {
    for (final k in _mainGame.api.keys) k: (List<dynamic> a) => _game.api[k]!(a),
  };
  // game.ui sizes an Image view by its picture, once it has loaded.
  ely.gameImageSize = (name) {
    if (!_game.images.containsKey(name)) _game._load(name);
    final img = _game.images[name];
    return img == null ? null : (img.width.toDouble(), img.height.toDouble());
  };
  // The window's size in logical pixels (as CSS pixels on the web).
  ely.screenSize = () {
    final views = WidgetsBinding.instance.platformDispatcher.views;
    if (views.isEmpty) return (0.0, 0.0);
    final v = views.first, s = v.physicalSize / v.devicePixelRatio;
    return (s.width, s.height);
  };
  ely.screenShape = () {
    final views = WidgetsBinding.instance.platformDispatcher.views;
    if (views.isEmpty) return const {};
    final v = views.first, r = v.devicePixelRatio, p = v.viewPadding;
    // Folds and hinges (a cutout is in the safe area already). Flutter
    // gives where they are and whether the phone is half open, not the angle.
    final folds = [
      for (final f in v.displayFeatures)
        if (f.type == ui.DisplayFeatureType.fold || f.type == ui.DisplayFeatureType.hinge) f
    ];
    final half = folds.any((f) => f.state == ui.DisplayFeatureState.postureHalfOpened);
    return {
      'safe': {'top': p.top / r, 'bottom': p.bottom / r, 'left': p.left / r, 'right': p.right / r},
      'keyboard': v.viewInsets.bottom / r,
      'fold': folds.isEmpty
          ? {'state': 'none'}
          : {
              'state': half ? 'half' : 'flat',
              'panels': folds.length + 1,
              'hinges': [
                for (final f in folds)
                  {'x': f.bounds.left / r, 'y': f.bounds.top / r, 'w': f.bounds.width / r, 'h': f.bounds.height / r}
              ],
            },
    };
  };
  ely.runMain(setup);
  // A program with no component may have started a game in `main`.
  if (root == null && _game.frame != null) {
    // A game fills the screen (black around it), not an app's frame.
    runApp(const Directionality(
      textDirection: TextDirection.ltr,
      child: ColoredBox(color: Color(0xFF000000), child: SafeArea(child: GameView())),
    ));
    return;
  }
  runApp(ElysiumApp(home: root == null ? const SizedBox.shrink() : root()));
}

// ==== Games (decision 26) ====
// `game.run` in `main` remembers the game; the app then shows a GameView. A
// ticker calls the frame function every frame; what it draws is recorded and
// painted, scaled to fit the screen. Touches act as the mouse.

class _Game {
  dynamic frame;
  /// A debug build's inspector (Alt+Shift+D): its top-level values, as a
  /// function of nothing, whether it's showing, and frames a second.
  dynamic inspectValues;
  bool inspectShown = false;
  double inspectFps = 0;

  /// After a frame: frames a second and each top-level value over the game,
  /// drawn with the game's own drawing.
  void drawInspector(double dt) {
    if (inspectValues == null) return;
    final alt = down.contains('AltLeft') || down.contains('AltRight');
    final shift = down.contains('ShiftLeft') || down.contains('ShiftRight');
    if (pressed.contains('KeyD') && alt && shift) inspectShown = !inspectShown;
    if (dt > 0) inspectFps = inspectFps == 0 ? 1 / dt : inspectFps * 0.9 + (1 / dt) * 0.1;
    if (!inspectShown) return;
    String one(dynamic v) {
      final t = ely.show(v).replaceAll('\n', ' ');
      return t.runes.length > 40 ? '${String.fromCharCodes(t.runes.take(39))}\u2026' : t;
    }
    final lines = ['${inspectFps.round()} frames a second'];
    final vals = inspectValues();
    if (vals is Map) {
      for (final e in vals.entries) {
        lines.add('${e.key} = ${one(e.value)}');
      }
    }
    final m = module();
    m['rect']!([8, 8, 300, 14 + 18 * lines.length, '#1c1c21e0']);
    for (var n = 0; n < lines.length; n++) {
      m['text']!([lines[n], 16, 15 + 18 * n, 13, n == 0 ? '#d0bcff' : '#eeeef2']);
    }
  }
  String title = '';
  double width = 0, height = 0, time = 0;
  /// A game that fills the screen (`game.run(title, 0, 0, frame)`), its
  /// smallest size (`game.minSize`), and points per game pixel.
  bool fill = false;
  double minW = 0, minH = 0, scale = 1;
  /// The cursor the game chose (`game.cursor`, a CSS name), and the one a
  /// menu wants this frame ("pointer" over a button). Flutter has no
  /// cursors made from pictures: those show the system arrow.
  String cursorName = 'default', cursorUi = '';

  /// Take a screen of w × h points: a game pixel a point, or smaller to be
  /// at least the smallest size (as elysium-rt's fill_size).
  void fitTo(double w, double h) {
    var k = 1.0;
    if (minW > 0 && w > 0) k = k < w / minW ? k : w / minW;
    if (minH > 0 && h > 0) k = k < h / minH ? k : h / minH;
    if (k < 0.05) k = 0.05;
    width = (w / k).roundToDouble();
    height = (h / k).roundToDouble();
    scale = k;
  }
  final Set<String> down = {}, pressed = {};

  /// The fingers on the screen, by pointer id, in the order they touched,
  /// in game pixels.
  final Map<int, Offset> touches = {};
  double mouseX = 0, mouseY = 0;
  bool mouseDown = false, mousePressed = false;
  double wheel = 0;
  /// The mouse buttons held (0 left, 1 middle, 2 right, 3 back, 4 forward), and those pressed this frame.
  final Set<int> buttons = {}, buttonsPressed = {};
  int frames = 0;
  /// A game controller's buttons held, and a frame before (one controller:
  /// Flutter doesn't say which one sent a key).
  bool padSeen = false;
  final Set<int> padDown = {};
  Set<int> padBefore = {};
  /// What was typed this frame, for a TextField ('\b' for Backspace, '\n' for Enter).
  String typed = '';
  Color clear = const Color(0xFF000000);
  /// Canvas drawing, and `_VideoOp`s where videos go.
  List<Object> drawing = [];
  final Set<String> videos = {};

  /// What the last frame drew, as text (for tests): `circle 375 380 10 #f5b041`.
  final List<String> drawn = [];
  /// The last frame's 3D triangles, far to near: for tests.
  List<List<double>> triangles3d = [];

  /// Sounds sent to the elysium_game plugin, by id (decision 28): it
  /// keeps their samples, so each is sent once. The plugin plays them; with
  /// no plugin (a widget test) the game plays on in silence.
  final Map<String, Future<bool>> sounds = {};

  void _play(String id, Future<(Float32List, int)> Function() make, double volume) {
    final loaded = sounds[id] ??= () async {
      try {
        final (samples, rate) = await make();
        await _sound.invokeMethod<void>('load', {'id': id, 'samples': samples, 'rate': rate});
        return true;
      } catch (e) {
        if (e is! MissingPluginException) debugPrint("can't play the sound $id: $e");
        return false;
      }
    }();
    loaded.then((ok) {
      if (ok) _sound.invokeMethod<void>('play', {'id': id, 'volume': volume}).catchError((Object _) {});
    });
  }

  /// A square wave, faded in and out over 5 ms (the same on every target).
  static Float32List _square(double freq, double secs, {int rate = 48000}) {
    final n = (secs * rate).floor();
    final fade = rate * 0.005;
    return Float32List.fromList([
      for (var i = 0; i < n; i++)
        ((i * freq / rate) % 1.0 < 0.5 ? 0.5 : -0.5) * [1.0, i / fade, (n - i) / fade].reduce((a, b) => a < b ? a : b),
    ]);
  }

  /// A WAV file as mono samples and their rate (the same formats natively).
  static (Float32List, int) _wav(Uint8List bytes) {
    final d = ByteData.sublistView(bytes);
    String id(int i) => String.fromCharCodes(bytes.sublist(i, i + 4));
    if (bytes.length < 12 || id(0) != 'RIFF' || id(8) != 'WAVE') throw 'not a WAV file';
    var (format, channels, rate, bits) = (0, 1, 0, 0);
    var i = 12;
    while (i + 8 <= bytes.length) {
      final len = d.getUint32(i + 4, Endian.little), body = i + 8;
      if (id(i) == 'fmt ' && len >= 16) {
        format = d.getUint16(body, Endian.little);
        channels = d.getUint16(body + 2, Endian.little).clamp(1, 64);
        rate = d.getUint32(body + 4, Endian.little);
        bits = d.getUint16(body + 14, Endian.little);
        if (format == 0xFFFE && len >= 26) format = d.getUint16(body + 24, Endian.little);
      } else if (id(i) == 'data') {
        final size = bits ~/ 8, frame = size * channels;
        final end = (body + len).clamp(0, bytes.length);
        double read(int p) => switch ((format, bits)) {
              (1, 8) => (bytes[p] - 128) / 128,
              (1, 16) => d.getInt16(p, Endian.little) / 32768,
              (1, 24) => ((bytes[p] | bytes[p + 1] << 8 | bytes[p + 2] << 16) << 8).toSigned(32) / 2147483648,
              (1, 32) => d.getInt32(p, Endian.little) / 2147483648,
              (3, 32) => d.getFloat32(p, Endian.little),
              _ => throw 'unsupported sample format ($format with $bits bits)',
            };
        final out = Float32List((end - body) ~/ frame);
        for (var f = 0; f < out.length; f++) {
          var sum = 0.0;
          for (var c = 0; c < channels; c++) {
            sum += read(body + f * frame + c * size);
          }
          out[f] = sum / channels;
        }
        return (out, rate);
      }
      i = body + len + (len & 1);
    }
    throw 'the file has no sound data';
  }

  /// Pictures from the app's assets, by name: null while one is loading
  /// (it isn't drawn until it has loaded).
  final Map<String, ui.Image?> images = {};

  bool _ready(String name) {
    if (RegExp(r'\.(obj|gltf|glb)$', caseSensitive: false).hasMatch(name)) return three.loadedModel(name, _model);
    if (!images.containsKey(name)) _load(name);
    return images[name] != null;
  }

  Future<void> _load(String name) async {
    images[name] = null;
    try {
      // A picture inside a model, or a file in the assets.
      final inside = three.embedded[name];
      final codec = await ui.instantiateImageCodec(inside ?? (await rootBundle.load('assets/$name')).buffer.asUint8List());
      images[name] = (await codec.getNextFrame()).image;
    } catch (e) {
      debugPrint("can't load the image assets/$name: $e");
    }
  }

  double _n(dynamic v) => (v as num?)?.toDouble() ?? 0;
  Color _c(dynamic v) => _gameColor(v);
  String _t(double v) => v == v.roundToDouble() ? v.round().toString() : v.toStringAsFixed(1);

  void _draw(String what, void Function(Canvas) f) {
    flush3();
    drawing.add(f);
    drawn.add(what);
  }

  // 3D: the frame's triangles, drawn far to near under the 2D that follows.
  final three = ely.Scene3D();
  final Map<String, Object?> models = {};

  // A model's file once it has loaded: an OBJ's text, or the bytes of a
  // glTF model and its buffers.
  Object? _model(String name) {
    if (!models.containsKey(name)) {
      models[name] = null;
      final binary = RegExp(r'\.(gltf|glb|bin)$', caseSensitive: false).hasMatch(name);
      final Future<Object> load = binary ? rootBundle.load('assets/$name').then((d) => d.buffer.asUint8List(d.offsetInBytes, d.lengthInBytes)) : rootBundle.loadString('assets/$name');
      load.then<void>((t) {
        models[name] = t;
      }).catchError((Object e) {
        debugPrint("can't load the model assets/$name: $e");
      });
    }
    return models[name];
  }

  List<double> _rgba(dynamic v) {
    final c = _gameColor(v);
    return [c.r, c.g, c.b, c.a];
  }

  void flush3() {
    final tris = three.take();
    if (tris.isEmpty) return;
    // Its corners on the screen, then its red, green and blue (the corners' average), 0 to 1.
    triangles3d = [
      for (final t in tris)
        [...t.pts, for (var ch = 0; ch < 3; ch++) t.rgba.length >= 12 ? (t.rgba[ch] + t.rgba[4 + ch] + t.rgba[8 + ch]) / 3 : t.rgba[ch]]
    ];
    // Far to near, a run at a time: plain triangles with their colours,
    // and those with a picture through it, darkened by their light; cut to
    // the viewport if there is one.
    final vp = three.viewport;
    if (vp != null) drawing.add((cv) => cv..save()..clipRect(Rect.fromLTWH(vp[0], vp[1], vp[2], vp[3])));
    var start = 0;
    while (start < tris.length) {
      final image = tris[start].image;
      var end = start;
      while (end < tris.length && tris[end].image == image) {
        end++;
      }
      final run = tris.sublist(start, end);
      start = end;
      final pos = Float32List(run.length * 6);
      final colors = Int32List(run.length * 3);
      for (var i = 0; i < run.length; i++) {
        final t = run[i];
        pos.setRange(i * 6, i * 6 + 6, t.pts);
        // One colour for the triangle, or one for each corner (a rounded shape).
        for (var k = 0; k < 3; k++) {
          final o = t.rgba.length >= 12 ? k * 4 : 0;
          colors[i * 3 + k] = Color.from(alpha: t.rgba[o + 3], red: t.rgba[o].clamp(0, 1), green: t.rgba[o + 1].clamp(0, 1), blue: t.rgba[o + 2].clamp(0, 1)).toARGB32();
        }
      }
      if (image == null) {
        final vertices = ui.Vertices.raw(ui.VertexMode.triangles, pos, colors: colors);
        drawing.add((cv) => cv.drawVertices(vertices, BlendMode.dst, Paint()));
        continue;
      }
      if (!images.containsKey(image)) _load(image);
      final uv = [for (final t in run) ...t.uv];
      drawing.add((cv) {
        final img = images[image];
        if (img == null) return;
        final coords = Float32List(uv.length);
        for (var i = 0; i < uv.length; i += 2) {
          coords[i] = uv[i] * img.width;
          coords[i + 1] = uv[i + 1] * img.height;
        }
        final vertices = ui.Vertices.raw(ui.VertexMode.triangles, pos, textureCoordinates: coords, colors: colors);
        final paint = Paint()..shader = ImageShader(img, TileMode.repeated, TileMode.repeated, Float64List.fromList(const [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]), filterQuality: FilterQuality.none);
        cv.drawVertices(vertices, BlendMode.modulate, paint);
      });
    }
    if (vp != null) drawing.add((cv) => cv.restore());
    drawn.add('3d ${tris.length} triangles');
  }

  /// The game module's functions, working on this game.
  late final Map<String, dynamic Function(List<dynamic>)> api = module();

  Map<String, dynamic Function(List<dynamic>)> module() => {
    'run': (a) {
      title = '${a[0]}';
      width = _n(a[1]);
      height = _n(a[2]);
      fill = !(width > 0) && !(height > 0);
      if (fill) fitTo(960, 640);
      frame = a[3];
      return null;
    },
    'inspect': (a) {
      inspectValues = a[0];
      return null;
    },
    'clear': (a) {
      clear = _c(a[0]);
      three.sky = [clear.r, clear.g, clear.b];
      three.pending = [];
      drawing = [];
      drawn
        ..clear()
        ..add('clear ${a[0]}');
      return null;
    },
    'rect': (a) {
      final (x, y, w, h, c) = (_n(a[0]), _n(a[1]), _n(a[2]), _n(a[3]), _c(a[4]));
      _draw('rect ${_t(x)} ${_t(y)} ${_t(w)} ${_t(h)} ${a[4]}', (cv) => cv.drawRect(Rect.fromLTWH(x, y, w, h), Paint()..color = c));
      return null;
    },
    // A menu's view with rounded corners: x, y, w, h, radius, fill (or null),
    // then its line's width and colour (or nulls).
    '_rrect': (a) {
      final (x, y, w, h, r) = (_n(a[0]), _n(a[1]), _n(a[2]), _n(a[3]), _n(a[4]));
      final shape = RRect.fromRectAndRadius(Rect.fromLTWH(x, y, w, h), Radius.circular(r));
      _draw('rrect ${_t(x)} ${_t(y)} ${_t(w)} ${_t(h)} ${_t(r)} ${a[5]} ${a[6]} ${a[7]}', (cv) {
        if (a[5] != null) cv.drawRRect(shape, Paint()..color = _c(a[5]));
        if (a[6] != null) {
          final lw = _n(a[6]);
          cv.drawRRect(shape.deflate(lw / 2), Paint()
            ..style = PaintingStyle.stroke
            ..strokeWidth = lw
            ..color = _c(a[7]));
        }
      });
      return null;
    },
    'circle': (a) {
      final (x, y, r, c) = (_n(a[0]), _n(a[1]), _n(a[2]), _c(a[3]));
      _draw('circle ${_t(x)} ${_t(y)} ${_t(r)} ${a[3]}', (cv) => cv.drawCircle(Offset(x, y), r, Paint()..color = c));
      return null;
    },
    'line': (a) {
      final (x1, y1, x2, y2, c) = (_n(a[0]), _n(a[1]), _n(a[2]), _n(a[3]), _c(a[4]));
      final w = a.length > 5 && a[5] != null ? _n(a[5]) : 2.0;
      _draw('line ${_t(x1)} ${_t(y1)} ${_t(x2)} ${_t(y2)} ${a[4]}', (cv) => cv.drawLine(Offset(x1, y1), Offset(x2, y2), Paint()
        ..color = c
        ..strokeWidth = w));
      return null;
    },
    'text': (a) {
      final s = ely.show(a[0]);
      final (x, y, size, c) = (_n(a[1]), _n(a[2]), _n(a[3]), _c(a[4]));
      _draw('text "$s" ${_t(x)} ${_t(y)}', (cv) {
        final p = TextPainter(text: TextSpan(text: s, style: _gameTextStyle(size, c)), textDirection: TextDirection.ltr)..layout();
        p.paint(cv, Offset(x, y + size * 0.1));
      });
      return null;
    },
    // game.font("Georgia"), a font file of the assets ("fonts/Geist.ttf"), or
    // the theme's "heading" or "body" font, at a weight; "" is the default.
    'font': (a) {
      var name = a.isEmpty || a[0] == null ? '' : '${a[0]}'.trim();
      final lower = name.toLowerCase();
      if ((lower.endsWith('.ttf') || lower.endsWith('.otf')) && !name.startsWith('assets/')) name = 'assets/$name';
      final family = _fontFamily(name);
      final w = a.length > 1 && a[1] != null ? _n(a[1]).clamp(1, 1000).toDouble() : 400.0;
      _gameFont = family == null ? null : (family, w);
      return null;
    },
    'textWidth': (a) {
      final s = ely.show(a[0]), size = _n(a[1]);
      if (_gameFont == null) return s.runes.length * size * 0.6;
      final p = TextPainter(text: TextSpan(text: s, style: _gameTextStyle(size, const Color(0xFF000000))), textDirection: TextDirection.ltr)..layout();
      return p.width;
    },
    'image': (a) {
      final name = '${a[0]}';
      if (!images.containsKey(name)) _load(name);
      final (x, y) = (_n(a[1]), _n(a[2]));
      double? given(int i) => a.length > i && a[i] != null ? _n(a[i]) : null;
      _draw('image $name ${_t(x)} ${_t(y)}', (cv) {
        final img = images[name];
        if (img == null) return;
        final w = given(3) ?? img.width.toDouble(), h = given(4) ?? img.height.toDouble();
        cv.drawImageRect(img, Rect.fromLTWH(0, 0, img.width.toDouble(), img.height.toDouble()), Rect.fromLTWH(x, y, w, h), Paint()..filterQuality = FilterQuality.none);
      });
      return null;
    },
    // A part of a picture (a frame of a sprite sheet): sw x sh pixels from
    // (sx, sy), drawn at x, y and stretched to w x h (its own size if left out).
    'sprite': (a) {
      final name = '${a[0]}';
      if (!images.containsKey(name)) _load(name);
      final (sx, sy, sw, sh, x, y) = (_n(a[1]), _n(a[2]), _n(a[3]), _n(a[4]), _n(a[5]), _n(a[6]));
      double? given(int i) => a.length > i && a[i] != null ? _n(a[i]) : null;
      final (w, h) = (given(7) ?? sw, given(8) ?? sh);
      _draw('sprite $name ${_t(sx)} ${_t(sy)} ${_t(x)} ${_t(y)}', (cv) {
        final img = images[name];
        if (img == null) return;
        cv.drawImageRect(img, Rect.fromLTWH(sx, sy, sw, sh), Rect.fromLTWH(x, y, w, h), Paint()..filterQuality = FilterQuality.none);
      });
      return null;
    },
    'video': (a) {
      final name = '${a[0]}';
      if (videos.add(name)) {
        if (gameVideos == null) debugPrint("can't play the video assets/$name: this app has no video player");
        gameVideos?.start(name);
      }
      final (x, y) = (_n(a[1]), _n(a[2]));
      double? given(int i) => a.length > i && a[i] != null ? _n(a[i]) : null;
      flush3();
      drawing.add(_VideoOp(name, x, y, given(3), given(4)));
      drawn.add('video $name ${_t(x)} ${_t(y)}');
      return null;
    },
    'videoTime': (a) => gameVideos?.time('${a[0]}') ?? 0.0,
    'videoDone': (a) => gameVideos?.done('${a[0]}') ?? false,
    'tone': (a) {
      final (freq, secs) = (_n(a[0]), _n(a[1]));
      final volume = a.length > 2 && a[2] != null ? _n(a[2]) : 0.3;
      _play('tone $freq $secs', () async => (_square(freq, secs), 48000), volume);
      return null;
    },
    'sound': (a) {
      final name = '${a[0]}';
      final volume = a.length > 1 && a[1] != null ? _n(a[1]) : 1.0;
      _play(name, () async => _wav((await rootBundle.load('assets/$name')).buffer.asUint8List()), volume);
      return null;
    },
    'keyDown': (a) => down.contains('${a[0]}'),
    'keyPressed': (a) => pressed.contains('${a[0]}'),
    'keysDown': (a) => down.toList(),
    'keysPressed': (a) => pressed.toList(),
    'frame': (a) => frames,
    'mouseButton': (a) => buttons.contains((a[0] as num).toInt()),
    'mouseButtonPressed': (a) => buttonsPressed.contains((a[0] as num).toInt()),
    'pads': (a) => padSeen ? 1 : 0,
    'padName': (a) => padSeen && (a[0] as num).toInt() == 0 ? 'Game controller' : '',
    'padButton': (a) => (a[0] as num).toInt() == 0 && padDown.contains((a[1] as num).toInt()) ? 1.0 : 0.0,
    'padAxis': (a) => 0.0,
    'padPressed': (a) => (a[0] as num).toInt() == 0 && padDown.contains((a[1] as num).toInt()) && !padBefore.contains((a[1] as num).toInt()),
    'mouseX': (a) => mouseX,
    'touches': (a) => touches.length,
    'touchX': (a) => touches.values.elementAtOrNull((a[0] as num).toInt())?.dx ?? 0.0,
    'touchY': (a) => touches.values.elementAtOrNull((a[0] as num).toInt())?.dy ?? 0.0,
    'mouseY': (a) => mouseY,
    'mouseDown': (a) => mouseDown,
    'mousePressed': (a) => mousePressed,
    'wheel': (a) => wheel,
    // Files dropped from the computer: none on Flutter (it needs a plugin for them).
    'drops': (a) => <dynamic>[],
    'filesOver': (a) => 0,
    // A model or picture of the assets: whether it has loaded (asking starts
    // loading it), and loading several before they're drawn.
    'loaded': (a) => _ready('${a[0]}'),
    'preload': (a) {
      for (final n in a.isNotEmpty && a[0] is List ? a[0] as List : const []) {
        _ready('$n');
      }
      return null;
    },
    '_typed': (a) {
      final t = typed;
      typed = '';
      return t;
    },
    // game.snapshot((png) -> ...): the picture of this frame once it's drawn
    // (from a button of the page, the next game view to draw), as PNG bytes.
    'snapshot': (a) {
      if (a.isNotEmpty && a[0] is Function) _snapshots.add(a[0] as Function);
      return null;
    },
    'minSize': (a) {
      minW = _n(a[0]) > 0 ? _n(a[0]) : 0;
      minH = _n(a[1]) > 0 ? _n(a[1]) : 0;
      return null;
    },
    'scale': (a) => scale,
    'cursor': (a) {
      final c = a.isEmpty ? 'default' : a[0];
      cursorName = c is String && !c.contains('.') ? c.trim().toLowerCase() : 'default';
      return null;
    },
    '_wantCursor': (a) {
      cursorUi = '${a[0]}';
      return null;
    },
    'width': (a) => width,
    'height': (a) => height,
    'time': (a) => time,
    // game.ui: one press, one click.
    '_used': (a) {
      mousePressed = false;
      return null;
    },
    for (final n in ely.scene3dNames)
      n: (a) {
        final r = three.call(n, a, width, height, _rgba, _model);
        if (!const ['viewport', 'camera', 'light', 'shadows', 'pose', 'animations'].contains(n)) drawn.add('$n ${a.map((x) => x is num ? _t(x.toDouble()) : '$x').join(' ')}');
        return r;
      },
    ...ely.gameUi,
  };
}

final _mainGame = _Game();

/// The functions waiting for a frame's picture (game.snapshot).
final List<Function> _snapshots = [];

/// Hand the picture of g's last frame to the functions waiting for one:
/// drawn again into a picture, then made into PNG bytes (which Flutter does
/// in the background), then the app draws again.
void _giveSnapshot(_Game g) {
  if (_snapshots.isEmpty) return;
  final fs = List<Function>.of(_snapshots);
  _snapshots.clear();
  final rec = ui.PictureRecorder();
  final canvas = Canvas(rec);
  canvas.drawRect(Rect.fromLTWH(0, 0, g.width, g.height), Paint()..color = g.clear);
  for (final d in g.drawing) {
    if (d is void Function(Canvas)) d(canvas);
  }
  final picture = rec.endRecording();
  final w = g.width.round() < 1 ? 1 : g.width.round(), h = g.height.round() < 1 ? 1 : g.height.round();
  picture.toImage(w, h).then((img) => img.toByteData(format: ui.ImageByteFormat.png)).then((data) {
    final bytes = data == null ? const <int>[] : data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
    for (final f in fs) {
      try {
        f(List<dynamic>.of(bytes));
      } catch (e, st) {
        ely.report(e, st);
      }
    }
    ely.uiRedraw?.call();
  }, onError: (Object e) => debugPrint("the game's picture could not be made: $e"));
}

/// The game the drawing calls go to: the app's (`game.run`), or a `<Game>`
/// view's while its frame function runs.
_Game _game = _mainGame;

/// The game's state, for tests: what the last frame drew.
List<String> get gameDrawn => List.unmodifiable(_game.drawn);

/// The `<Game>` views on screen, the first first: what the first one's last frame drew, for tests.
final List<_Game> _viewGames = [];
List<String> get gameViewDrawn => _viewGames.isEmpty ? const [] : List.unmodifiable(_viewGames.first.drawn);

/// The 3D triangles the last frame drew, far to near, for tests: each is its
/// corners on the screen (x0, y0, x1, y1, x2, y2), then its red, green and blue as lit (0 to 1).
List<List<double>> get gameTriangles3d => List.unmodifiable(_game.triangles3d);

/// Keys named as on the web (`ArrowLeft`, `Space`, `KeyA`, `Digit1`), from
/// where they are on the keyboard (USB usage codes, which release builds keep).
/// A game controller's buttons as Flutter gives them (Android sends them as
/// keys), by their place in the standard layout. Its sticks don't come as keys.
final Map<PhysicalKeyboardKey, int> _padButtons = {
  PhysicalKeyboardKey.gameButtonA: 0, PhysicalKeyboardKey.gameButtonB: 1,
  PhysicalKeyboardKey.gameButtonX: 2, PhysicalKeyboardKey.gameButtonY: 3,
  PhysicalKeyboardKey.gameButtonLeft1: 4, PhysicalKeyboardKey.gameButtonRight1: 5,
  PhysicalKeyboardKey.gameButtonLeft2: 6, PhysicalKeyboardKey.gameButtonRight2: 7,
  PhysicalKeyboardKey.gameButtonSelect: 8, PhysicalKeyboardKey.gameButtonStart: 9,
  PhysicalKeyboardKey.gameButtonThumbLeft: 10, PhysicalKeyboardKey.gameButtonThumbRight: 11,
  PhysicalKeyboardKey.gameButtonMode: 16,
};

String? _keyName(PhysicalKeyboardKey k) {
  final u = k.usbHidUsage & 0xFFFF;
  if (u >= 0x04 && u <= 0x1d) return 'Key${String.fromCharCode(0x41 + u - 0x04)}';
  if (u >= 0x1e && u <= 0x26) return 'Digit${u - 0x1d}';
  return const {
    0x27: 'Digit0', 0x28: 'Enter', 0x29: 'Escape', 0x2a: 'Backspace', 0x2b: 'Tab', 0x2c: 'Space',
    0x4f: 'ArrowRight', 0x50: 'ArrowLeft', 0x51: 'ArrowDown', 0x52: 'ArrowUp',
    0xe0: 'ControlLeft', 0xe1: 'ShiftLeft', 0xe2: 'AltLeft', 0xe3: 'MetaLeft',
    0xe4: 'ControlRight', 0xe5: 'ShiftRight', 0xe6: 'AltRight', 0xe7: 'MetaRight',
  }[u];
}

class GameView extends StatefulWidget {
  /// A `<Game>` view's frame function: the view then has a game of its own,
  /// the size of its box. Without one it shows the app's game (`game.run`).
  final Function? onFrame;
  const GameView({super.key, this.onFrame});
  @override
  State<GameView> createState() => _GameViewState();
}

/// Pasted text in a TextField: one line (line breaks and tabs become spaces).
String _oneLine(String t) => t.replaceAll(RegExp(r'\r\n|[\r\n\t]'), ' ').replaceAll(RegExp(r'[\x00-\x1f\x7f]'), '');

/// What a phone's keyboard sends while a game menu's TextField has the
/// typing, as the game's typed text. It holds one space, so a Backspace
/// always has something to take away; a word being composed waits.
class _Typist with TextInputClient {
  _Typist(this.sink, this.closed);
  final void Function(String) sink;
  final void Function() closed;
  TextInputConnection? conn;
  static const blank = TextEditingValue(text: ' ', selection: TextSelection.collapsed(offset: 1));
  TextEditingValue _value = blank;

  @override
  TextEditingValue get currentTextEditingValue => _value;
  @override
  AutofillScope? get currentAutofillScope => null;
  @override
  void updateEditingValue(TextEditingValue v) {
    _value = v;
    if (v.composing.isValid && !v.composing.isCollapsed) return;
    final t = v.text;
    if (t == ' ') return;
    if (t.isEmpty) {
      sink('\b');
    } else {
      sink(_oneLine(t.startsWith(' ') ? t.substring(1) : t));
    }
    _value = blank;
    conn?.setEditingState(blank);
  }
  @override
  void performAction(TextInputAction action) => sink('\n');
  @override
  void performPrivateCommand(String action, Map<String, dynamic> data) {}
  @override
  void updateFloatingCursor(RawFloatingCursorPoint point) {}
  @override
  void showAutocorrectionPromptRect(int start, int end) {}
  @override
  void connectionClosed() {
    conn = null;
    closed();
  }
}

class _GameViewState extends State<GameView> with SingleTickerProviderStateMixin {
  late final Ticker _ticker;
  /// The game this view shows and runs.
  late final _Game g = widget.onFrame == null ? _mainGame : (_Game()..frame = (dynamic dt) => widget.onFrame?.call(dt));
  bool get _embedded => widget.onFrame != null;
  Duration _last = Duration.zero;
  final _focus = FocusNode();
  Size _screen = Size.zero;
  /// On a phone, the keyboard while a game menu's TextField has the typing.
  TextInputConnection? _typist;
  late final _Typist _client = _Typist((t) => g.typed += t, () => _typist = null);

  @override
  void initState() {
    super.initState();
    _ticker = createTicker(_tick)..start();
    if (_embedded) _viewGames.add(g);
  }

  @override
  void dispose() {
    _viewGames.remove(g);
    _typist?.close();
    _ticker.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _tick(Duration now) {
    final dt = ((now - _last).inMicroseconds / 1e6).clamp(0.0, 0.1);
    _last = now;
    g.time = now.inMicroseconds / 1e6;
    g.cursorUi = '';
    g.drawing = [];
    g.drawn.clear();
    // The drawing calls go to this view's game while its frame runs.
    final saved = _game;
    _game = g;
    try {
      g.frame(dt);
      g.drawInspector(dt);
      g.flush3();
      _giveSnapshot(g);
    } on ely.Panic catch (e) {
      _ticker.stop();
      debugPrint('panic: ${e.message}');
      return;
    } finally {
      _game = saved;
    }
    g.pressed.clear();
    g.mousePressed = false;
    g.buttonsPressed.clear();
    g.padBefore = {...g.padDown};
    g.frames++;
    g.wheel = 0;
    g.typed = '';
    _keyboard();
    setState(() {});
  }

  /// A phone shows its keyboard while a TextField has the typing, and hides
  /// it after. (A computer's keys come as key presses.)
  void _keyboard() {
    if (defaultTargetPlatform != TargetPlatform.android && defaultTargetPlatform != TargetPlatform.iOS) return;
    if (ely.uiTyping && _typist == null) {
      final c = TextInput.attach(_client, const TextInputConfiguration(autocorrect: false, enableSuggestions: false, inputAction: TextInputAction.done));
      _client.conn = c;
      c.setEditingState(_Typist.blank);
      c.show();
      _typist = c;
    } else if (!ely.uiTyping && _typist != null) {
      _typist!.close();
      _typist = null;
    }
  }

  /// Screen position → game position (the game is scaled to fit, centred).
  void _pointer(PointerEvent e, {bool? down}) {
    final s = _scale(_screen);
    final p = Offset((e.localPosition.dx - (_screen.width - g.width * s) / 2) / s, (e.localPosition.dy - (_screen.height - g.height * s) / 2) / s);
    // Fingers and pens are touches; the mouse follows the first one.
    if (e.kind == ui.PointerDeviceKind.touch || e.kind == ui.PointerDeviceKind.stylus) {
      if (down == false) {
        g.touches.remove(e.pointer);
      } else if (down == true || g.touches.containsKey(e.pointer)) {
        g.touches[e.pointer] = p;
      }
      if (g.touches.isNotEmpty && g.touches.keys.first != e.pointer) return;
    }
    g.mouseX = p.dx;
    g.mouseY = p.dy;
    if (e.kind == ui.PointerDeviceKind.mouse) {
      // Flutter's button bits: 1 left, 2 right, 4 middle, 8 back, 16 forward.
      const order = [(1, 0), (4, 1), (2, 2), (8, 3), (16, 4)];
      for (final (bit, b) in order) {
        if (e.buttons & bit != 0) {
          if (g.buttons.add(b)) g.buttonsPressed.add(b);
        } else {
          g.buttons.remove(b);
        }
      }
    }
    if (down == true) g.mousePressed = true;
    if (down != null) g.mouseDown = down;
  }


  double _scale(Size screen) =>
      g.width == 0 ? 1 : (screen.width / g.width) < (screen.height / g.height) ? screen.width / g.width : screen.height / g.height;

  /// The frame: canvas drawing, with each video's picture placed between
  /// what was drawn before it and what was drawn after.
  Widget _layers() {
    final s = _scale(_screen);
    final ox = (_screen.width - g.width * s) / 2, oy = (_screen.height - g.height * s) / 2;
    final layers = <Widget>[];
    var part = <void Function(Canvas)>[];
    void paint() {
      layers.add(CustomPaint(size: Size.infinite, painter: _GamePainter(g, part, layers.isEmpty ? g.clear : null, s)));
      part = [];
    }
    for (final op in g.drawing) {
      if (op is _VideoOp) {
        final picture = gameVideos?.view(op.name), size = gameVideos?.size(op.name);
        if (picture == null || size == null) continue;
        paint();
        layers.add(Positioned(
          left: ox + op.x * s,
          top: oy + op.y * s,
          width: (op.w ?? size.width) * s,
          height: (op.h ?? size.height) * s,
          child: picture,
        ));
      } else {
        part.add(op as void Function(Canvas));
      }
    }
    paint();
    if (layers.length == 1) return layers.first;
    return ClipRect(clipper: _GameArea(Rect.fromLTWH(ox, oy, g.width * s, g.height * s)), child: Stack(children: layers));
  }

  @override
  Widget build(BuildContext context) {
    return Focus(
      focusNode: _focus,
      autofocus: !_embedded,
      onKeyEvent: (node, e) {
        if (e is KeyDownEvent || e is KeyRepeatEvent) {
          if (e.physicalKey == PhysicalKeyboardKey.backspace) {
            g.typed += '\b';
          } else if (e.physicalKey == PhysicalKeyboardKey.enter || e.physicalKey == PhysicalKeyboardKey.numpadEnter) {
            g.typed += '\n';
          } else if ((HardwareKeyboard.instance.isControlPressed || HardwareKeyboard.instance.isMetaPressed) && !HardwareKeyboard.instance.isAltPressed) {
            // A shortcut, not a letter: Ctrl+V (Cmd+V) pastes into a TextField.
            if (e is KeyDownEvent && e.physicalKey == PhysicalKeyboardKey.keyV && ely.uiTyping) {
              Clipboard.getData('text/plain').then((d) => g.typed += _oneLine(d?.text ?? ''));
            }
          } else if (e.character != null && e.character!.runes.every((r) => r >= 32 && r != 127)) {
            g.typed += e.character!;
          }
        }
        final button = _padButtons[e.physicalKey];
        if (button != null) {
          if (e is KeyDownEvent) {
            g.padSeen = true;
            g.padDown.add(button);
          } else if (e is KeyUpEvent) {
            g.padDown.remove(button);
          }
          return KeyEventResult.handled;
        }
        final name = _keyName(e.physicalKey);
        if (name == null) return KeyEventResult.ignored;
        if (e is KeyDownEvent) {
          g.pressed.add(name);
          g.down.add(name);
        } else if (e is KeyUpEvent) {
          g.down.remove(name);
        }
        return KeyEventResult.handled;
      },
      child: ColoredBox(
        color: _embedded ? const Color(0x00000000) : const Color(0xFF000000),
        child: LayoutBuilder(builder: (context, box) {
          _screen = box.biggest;
          // A <Game> view's game is the size of its box.
          if (_embedded) {
            g.width = _screen.width;
            g.height = _screen.height;
          }
          // A filling game takes the screen, as it turns too; any game
          // knows its points per game pixel.
          if (g.fill) {
            g.fitTo(_screen.width, _screen.height);
          } else {
            g.scale = _scale(_screen);
          }
          return MouseRegion(cursor: _cursor(g.cursorUi.isNotEmpty ? g.cursorUi : g.cursorName), child: Listener(
            onPointerDown: (e) {
              if (_embedded) _focus.requestFocus();
              _pointer(e, down: true);
            },
            onPointerMove: (e) => _pointer(e),
            onPointerHover: (e) => _pointer(e),
            onPointerUp: (e) => _pointer(e, down: false),
            onPointerCancel: (e) => _pointer(e, down: false),
            // The wheel in lines (about 20 pixels each), down positive.
            onPointerSignal: (e) {
              if (e is PointerScrollEvent) g.wheel += e.scrollDelta.dy / 20;
            },
            child: _layers(),
          ));
        }),
      ),
    );
  }
}

class _GameArea extends CustomClipper<Rect> {
  final Rect area;
  _GameArea(this.area);
  @override
  Rect getClip(Size size) => area;
  @override
  bool shouldReclip(_GameArea old) => old.area != area;
}

class _GamePainter extends CustomPainter {
  final List<void Function(Canvas)> drawing;
  /// The background, for the bottom layer only.
  final Color? clear;
  final double scale;
  /// The game it draws (a `<Game>` view's own, not the app's).
  final _Game game;
  _GamePainter(this.game, this.drawing, this.clear, this.scale);

  @override
  void paint(Canvas canvas, Size size) {
    final w = game.width * scale, h = game.height * scale;
    canvas.translate((size.width - w) / 2, (size.height - h) / 2);
    canvas.clipRect(Rect.fromLTWH(0, 0, w, h));
    canvas.scale(scale);
    if (clear != null) canvas.drawRect(Rect.fromLTWH(0, 0, game.width, game.height), Paint()..color = clear!);
    for (final d in drawing) {
      d(canvas);
    }
  }

  @override
  bool shouldRepaint(_GamePainter old) => true;
}

// ==== Time travel ====
// State changes only in event handlers, so each change has one named cause.
// Debug builds record every change with the state before and after it; the
// bar at the bottom of the screen steps back and forward through them.
// Release builds record nothing.

/// A component's state that the recorder can copy and put back.
mixin Recorded<T extends StatefulWidget> on State<T> {
  Map<String, dynamic> $state();
  void $restore(Map<String, dynamic> s);
  void $apply(void Function() fn) => setState(fn);

  @override
  void initState() {
    super.initState();
    _mounted.add(this);
  }

  @override
  void dispose() {
    _mounted.remove(this);
    super.dispose();
  }
}

/// Components on screen, in the order they appeared: a recorded change names
/// its component by type and by which one of that type it is.
final List<Recorded> _mounted = [];

String _kind(Recorded r) => r.widget.runtimeType.toString();

int _nth(Recorded r) => _mounted.where((m) => _kind(m) == _kind(r)).toList().indexOf(r);

class Change {
  final String label;
  final Recorded owner;
  final Map<String, dynamic> before;
  Map<String, dynamic> after;
  final bool typing;
  Change(this.label, this.owner, this.before, this.after, this.typing);

  /// As a line of a recorded session.
  Map<String, dynamic> toJson() => {
        'component': _kind(owner),
        'nth': _nth(owner),
        'label': label,
        'before': _save(before),
        'after': _save(after),
      };
}

// ==== Recorded sessions ====
// `elysium run --record session.json` runs a debug build that prints each
// change as one line; the tool keeps them in the file. A test puts the app
// back in that state with `elysiumReplay(file)` from main.dart.

/// Recording for `elysium run --record`.
const bool _recording = bool.fromEnvironment('ELYSIUM_RECORD');

/// Prints change `n` for `elysium run --record`, in pieces short enough that
/// a phone's log keeps each whole: `elysium-record <n> <piece>/<pieces> <text>`.
/// A change merged into the last one (typing) is printed again with its number.
void _print(int n, String json) {
  const size = 700;
  final parts = (json.length / size).ceil().clamp(1, 1 << 30);
  for (var i = 0; i < parts; i++) {
    final end = (i + 1) * size < json.length ? (i + 1) * size : json.length;
    debugPrint('elysium-record $n ${i + 1}/$parts ${json.substring(i * size, end)}', wrapWidth: null);
  }
}

/// A value as JSON that `_load` turns back into the same value.
dynamic _save(dynamic v) {
  if (v == null || v is bool || v is String) return v;
  if (v is num) return v.isFinite ? v : null;
  if (v is List) return [for (final x in v) _save(x)];
  if (v is Set) return {r'$set': [for (final x in v) _save(x)]};
  if (v is Map) return {for (final e in v.entries) '${e.key}': _save(e.value)};
  if (v is ely.Obj) return {r'$class': v.$type, r'$fields': _save(v.$fields())};
  if (v is ely.Variant) return {r'$enum': v.enumName, r'$tag': v.tag, r'$values': _save(v.values), r'$names': v.names};
  if (v is ely.Result) return {r'$result': v.ok ? 'ok' : 'err', r'$value': _save(v.ok ? v.value : v.error)};
  throw StateError("a recorded session can't keep ${ely.show(v)}");
}

dynamic _load(dynamic v, Map<String, ely.Obj Function()> classes) {
  if (v is List) return <dynamic>[for (final x in v) _load(x, classes)];
  if (v is! Map) return v;
  if (v.containsKey(r'$class')) {
    final make = classes[v[r'$class']];
    if (make == null) throw StateError('the session has a ${v[r'$class']}, which this app has no class for');
    return make()..$load(_load(v[r'$fields'], classes) as Map<String, dynamic>);
  }
  if (v.containsKey(r'$enum')) {
    return ely.Variant(v[r'$enum'] as String, v[r'$tag'] as String, _load(v[r'$values'], classes) as List<dynamic>, [for (final n in v[r'$names'] as List) '$n']);
  }
  if (v.containsKey(r'$result')) {
    final x = _load(v[r'$value'], classes);
    return v[r'$result'] == 'ok' ? ely.ok(x) : ely.err(x);
  }
  if (v.containsKey(r'$set')) return <dynamic>{for (final x in v[r'$set'] as List) _load(x, classes)};
  return <String, dynamic>{for (final e in v.entries) '${e.key}': _load(e.value, classes)};
}

/// The changes so far, as a recorded session.
String session() => cv.jsonEncode([for (final c in history.changes.take(history.cursor)) c.toJson()]);

/// Applies a recorded session to the components on screen, one change at a
/// time, as if each had just happened; the step bar can go back through it.
void replay(String json, Map<String, ely.Obj Function()> classes) {
  final steps = cv.jsonDecode(json) as List;
  for (final (i, s) in steps.indexed) {
    final step = s as Map<String, dynamic>;
    final kind = step['component'] as String, nth = step['nth'] as int;
    final same = _mounted.where((m) => _kind(m) == kind).toList();
    if (nth >= same.length) {
      throw StateError('step ${i + 1} (${step['label']}) changes $kind number ${nth + 1}, and there are ${same.length} on screen');
    }
    final owner = same[nth];
    final before = _load(step['before'], classes) as Map<String, dynamic>;
    final after = _load(step['after'], classes) as Map<String, dynamic>;
    history._put(owner, after);
    history.record(Change(step['label'] as String, owner, before, after, false));
  }
}

class History extends ChangeNotifier {
  /// On in debug builds; tests may turn it on or off.
  bool enabled = kDebugMode;
  final List<Change> changes = [];

  /// How many changes are applied: `changes.length` unless you stepped back.
  int cursor = 0;
  bool _restoring = false;

  bool get canBack => cursor > 0;
  bool get canForward => cursor < changes.length;

  void record(Change c) {
    // A new change after stepping back starts a new future.
    if (cursor < changes.length) changes.removeRange(cursor, changes.length);
    final last = changes.isEmpty ? null : changes.last;
    // Typing into one field is one change, not one per key.
    if (c.typing && last != null && last.typing && last.label == c.label && identical(last.owner, c.owner)) {
      last.after = c.after;
    } else {
      changes.add(c);
    }
    cursor = changes.length;
    if (_recording) _print(changes.length, cv.jsonEncode(changes.last.toJson()));
    notifyListeners();
  }

  void _put(Recorded owner, Map<String, dynamic> s) {
    if (!owner.mounted) return;
    _restoring = true;
    try {
      owner.$apply(() => owner.$restore(ely.copy(s) as Map<String, dynamic>));
    } finally {
      _restoring = false;
    }
  }

  /// Undo the last applied change.
  void back() {
    if (!canBack) return;
    cursor--;
    _put(changes[cursor].owner, changes[cursor].before);
    notifyListeners();
  }

  /// Apply the next change again.
  void forward() {
    if (!canForward) return;
    _put(changes[cursor].owner, changes[cursor].after);
    cursor++;
    notifyListeners();
  }

  /// Step to `n` applied changes.
  void goTo(int n) {
    while (cursor > n && canBack) {
      back();
    }
    while (cursor < n && canForward) {
      forward();
    }
  }

  void clear() {
    changes.clear();
    cursor = 0;
    notifyListeners();
  }
}

final history = History();

/// Run an event handler's changes, recording them for time travel.
void change(Recorded owner, String label, void Function() fn, {bool typing = false}) {
  if (!history.enabled || history._restoring) {
    owner.$apply(fn);
    return;
  }
  final before = ely.copy(owner.$state()) as Map<String, dynamic>;
  owner.$apply(fn);
  final after = ely.copy(owner.$state()) as Map<String, dynamic>;
  if (ely.show(before) == ely.show(after)) return; // nothing changed here
  history.record(Change(label, owner, before, after, typing));
}

class _TimeBar extends StatelessWidget {
  const _TimeBar();

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: history,
      builder: (context, _) {
        if (history.changes.isEmpty) return const SizedBox.shrink();
        final now = history.cursor == 0 ? 'start' : history.changes[history.cursor - 1].label;
        return Material(
          elevation: 4,
          borderRadius: BorderRadius.circular(24),
          color: Theme.of(context).colorScheme.inverseSurface,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 4),
            child: Row(mainAxisSize: MainAxisSize.min, children: [
              IconButton(
                tooltip: 'Step back',
                icon: const Icon(Icons.undo),
                color: Theme.of(context).colorScheme.onInverseSurface,
                disabledColor: Theme.of(context).colorScheme.onInverseSurface.withValues(alpha: 0.35),
                onPressed: history.canBack ? history.back : null,
              ),
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 220),
                child: Text(
                  '${history.cursor}/${history.changes.length}  $now',
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: Theme.of(context).colorScheme.onInverseSurface),
                ),
              ),
              IconButton(
                tooltip: 'Step forward',
                icon: const Icon(Icons.redo),
                color: Theme.of(context).colorScheme.onInverseSurface,
                disabledColor: Theme.of(context).colorScheme.onInverseSurface.withValues(alpha: 0.35),
                onPressed: history.canForward ? history.forward : null,
              ),
            ]),
          ),
        );
      },
    );
  }
}

class ElysiumApp extends StatefulWidget {
  final Widget home;
  const ElysiumApp({super.key, required this.home});

  @override
  State<ElysiumApp> createState() => _ElysiumAppState();
}

/// The window resized or the phone turned: every component builds again, so
/// those that read screen.width() or screen.size() follow it.
class _ElysiumAppState extends State<ElysiumApp> with WidgetsBindingObserver {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    // A timer's function may change state: every component builds again.
    ely.uiRedraw = () {
      for (final s in _mounted.toList()) {
        if (s.mounted) s.$apply(() {});
      }
      if (mounted) setState(() {});
      _redrawn.value++;
      // nav.go('/pricing#plans') or nav.scrollTo: once the screen has drawn, its section.
      _seekSoon(context);
    };
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  // Dark mode turned on or off: role colours change.
  @override
  void didChangePlatformBrightness() {
    for (final s in _mounted.toList()) {
      if (s.mounted) s.$apply(() {});
    }
    setState(() {});
  }

  @override
  void didChangeMetrics() {
    for (final s in _mounted.toList()) {
      if (s.mounted) s.$apply(() {});
    }
    setState(() {});
  }

  @override
  Widget build(BuildContext context) {
    final home = widget.home;
    return MaterialApp(
      debugShowCheckedModeBanner: false,
      builder: (context, child) => !history.enabled
          ? child!
          : Overlay(initialEntries: [
              OverlayEntry(
                builder: (_) => Stack(children: [
                  child!,
                  const Positioned(left: 0, right: 0, bottom: 24, child: SafeArea(child: Center(child: _TimeBar()))),
                ]),
              ),
            ]),
      theme: _themeData(_themeLight, Brightness.light),
      darkTheme: _themeDark == null ? null : _themeData({...?_themeLight, ..._themeDark!}, Brightness.dark),
      // A root `Screen` brings its own scaffold; anything else gets one. The
      // system's back button goes back through `nav`, and leaves the app
      // from its first screen.
      // (The home route's page is built once: a redraw rebuilds the PopScope.)
      home: ValueListenableBuilder<int>(
        valueListenable: _redrawn,
        builder: (_, _, child) => PopScope(
          canPop: ely.navStack.length < 2,
          onPopInvokedWithResult: (didPop, _) {
            if (!didPop) ely.call('nav', 'back', const []);
          },
          child: child!,
        ),
        child: home is _ScreenMarker ? home : Scaffold(body: SafeArea(child: _RootBody(home))),
      ),
    );
  }
}

mixin _ScreenMarker on Widget {}

/// Counts the redraws a timer or `nav` asks for.
final ValueNotifier<int> _redrawn = ValueNotifier(0);

double? _num(dynamic v) => v is num ? v.toDouble() : null;

/// A game's colour: the same names and hex forms (`#fff`, `#f5b041`,
/// `#rrggbbaa`) as the native and web games, so it looks the same.
Color _gameColor(dynamic v) {
  if (v is! String) return const Color(0xFFFFFFFF);
  // `"surface/50"`: a colour or role at 50% opacity.
  final o = _opacity(v);
  if (o != null) {
    final c = _gameColor(o.$1);
    return c.withValues(alpha: c.a * o.$2);
  }
  // A role of the app's theme (`"primary"`).
  if (!v.startsWith('#') && (_themeLight?.containsKey(v) == true || _themeDark?.containsKey(v) == true)) {
    final r = _role(v);
    if (r != null) return r;
  }
  const names = {
    'red': 'e53935', 'green': '43a047', 'blue': '1e88e5', 'black': '000000', 'white': 'ffffff',
    'grey': '9e9e9e', 'gray': '9e9e9e', 'orange': 'fb8c00', 'yellow': 'fdd835', 'purple': '8e24aa',
    'pink': 'd81b60', 'teal': '00897b', 'transparent': '00000000',
  };
  var hex = names[v.toLowerCase()] ?? v.toLowerCase().replaceFirst('#', '');
  if (hex.length == 3 || hex.length == 4) hex = hex.split('').map((c) => '$c$c').join();
  int byte(int i) => i + 2 <= hex.length ? (int.tryParse(hex.substring(i, i + 2), radix: 16) ?? 255) : 255;
  return Color.fromARGB(hex.length >= 8 ? byte(6) : 255, byte(0), byte(2), byte(4));
}

// `theme { primary: "#1F3A5F" }` and `theme dark { ... }`: the app's colours
// by role, its font and its corners.
Map<String, dynamic>? _themeLight, _themeDark;

/// Sets the app's theme (before it starts).
void theme(dynamic light, dynamic dark) {
  _themeLight = light is Map ? Map<String, dynamic>.from(light) : null;
  _themeDark = dark is Map ? Map<String, dynamic>.from(dark) : null;
  // A game's drawing and its `game.ui` menus take the same roles.
  ely.uiThemeValue = (k) {
    final d = _isDark ? _themeDark : null;
    return (d == null ? null : d[k]) ?? _themeLight?[k];
  };
}

/// An Svg view: its path drawn in the room its viewBox (or the path's own
/// bounds) gives, scaled to fit its width and height.
/// One path of an Svg and how it's drawn.
class _Layer {
  final Path path;
  final Color? fill, line;
  final double width;
  final List<double> dash;
  const _Layer(this.path, this.fill, this.line, this.width, this.dash);

  @override
  bool operator ==(Object o) => o is _Layer && o.path == path && o.fill == fill && o.line == line && o.width == width && listEquals(o.dash, dash);
  @override
  int get hashCode => Object.hash(path, fill, line, width, Object.hashAll(dash));
}

/// dash="6 4": on, off, on, off... (an odd list repeats, as in SVG).
List<double> _dashes(dynamic v) {
  if (v is! String) return const [];
  final n = v.trim().split(RegExp(r'[\s,]+')).map(double.tryParse).whereType<double>().where((x) => x >= 0).toList();
  if (n.isEmpty || n.every((x) => x == 0)) return const [];
  return n.length.isOdd ? [...n, ...n] : n;
}

Widget _svg(Map<String, dynamic> a, Color text) {
  // Its own path, or each of `paths` (a record of a path and how it's drawn).
  final records = a['paths'] is List ? [for (final r in a['paths'] as List) if (r is Map) r] : [a];
  final layers = [
    for (final r in records)
      () {
        final line = r['stroke'] == null ? null : _color(r['stroke']);
        final fill = r['fill'] == 'none' ? null : r['fill'] != null ? _color(r['fill']) : line == null ? text : null;
        return _Layer(_svgPath('${r['path'] ?? ''}'), fill, line, _num(r['strokeWidth']) ?? 1.0, _dashes(r['dash']));
      }()
  ];
  final given = a['viewBox'] is String ? (a['viewBox'] as String).trim().split(RegExp(r'[\s,]+')).map(double.tryParse).toList() : const <double?>[];
  Rect box;
  if (given.length == 4 && given.every((n) => n != null)) {
    box = Rect.fromLTWH(given[0]!, given[1]!, given[2]!, given[3]!);
  } else {
    // The paths' own bounds, with room for half each one's line.
    box = Rect.zero;
    for (final (i, l) in layers.indexed) {
      final b = _drawnBounds(l.path).inflate(l.line == null ? 0.0 : l.width / 2);
      box = i == 0 ? b : box.expandToInclude(b);
    }
  }
  final ratio = box.height > 0 ? box.width / box.height : 1.0;
  final w = _num(a['width']), h = _num(a['height']);
  final size = Size(w ?? (h != null ? h * ratio : box.width), h ?? (w != null ? w / ratio : box.height));
  return CustomPaint(size: size, painter: _SvgPainter(layers, box));
}

class _SvgPainter extends CustomPainter {
  final List<_Layer> layers;
  final Rect box;
  _SvgPainter(this.layers, this.box);

  @override
  void paint(Canvas canvas, Size size) {
    if (box.width <= 0 || box.height <= 0) return;
    final k = math.min(size.width / box.width, size.height / box.height);
    canvas.save();
    canvas.translate((size.width - box.width * k) / 2 - box.left * k, (size.height - box.height * k) / 2 - box.top * k);
    canvas.scale(k);
    for (final l in layers) {
      if (l.fill != null) canvas.drawPath(l.path, Paint()..color = l.fill!..style = PaintingStyle.fill..isAntiAlias = true);
      if (l.line != null) {
        final pen = Paint()..color = l.line!..style = PaintingStyle.stroke..strokeWidth = l.width..strokeCap = StrokeCap.round..strokeJoin = StrokeJoin.round..isAntiAlias = true;
        canvas.drawPath(l.dash.isEmpty ? l.path : _dashed(l.path, l.dash), pen);
      }
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(_SvgPainter old) => old.box != box || !listEquals(old.layers, layers);
}

/// The box round what a path draws (getBounds also takes in a curve's
/// control points), measured along it every half unit or so.
Rect _drawnBounds(Path path) {
  Rect? box;
  for (final m in path.computeMetrics()) {
    final n = (m.length * 2).clamp(1, 4000).ceil();
    for (var i = 0; i <= n; i++) {
      final p = m.getTangentForOffset(m.length * i / n)?.position;
      if (p == null) continue;
      final dot = Rect.fromLTWH(p.dx, p.dy, 0, 0);
      box = box == null ? dot : box.expandToInclude(dot);
    }
  }
  return box ?? path.getBounds();
}

/// The pieces of `path` that a dash pattern draws, along each of its lines.
Path _dashed(Path path, List<double> dash) {
  final out = Path();
  for (final m in path.computeMetrics()) {
    var at = 0.0, i = 0;
    while (at < m.length) {
      final step = dash[i % dash.length];
      if (i.isEven && step > 0) out.addPath(m.extractPath(at, math.min(at + step, m.length)), Offset.zero);
      at += step;
      i++;
    }
  }
  return out;
}

/// SVG path data ("M24 96 L120 20 Z": every command, absolute and relative,
/// arcs too) as a Path. What it can't read ends the path there.
Path _svgPath(String d) {
  final path = Path();
  final tokens = RegExp(r'[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?').allMatches(d).map((m) => m.group(0)!).toList();
  bool isCmd(String t) => RegExp(r'^[A-Za-z]$').hasMatch(t);
  var i = 0;
  var cmd = 'M';
  double x = 0, y = 0, startX = 0, startY = 0, ctrlX = 0, ctrlY = 0;
  var last = '';
  try {
    double n() => double.parse(tokens[i++]);
    while (i < tokens.length) {
      if (isCmd(tokens[i])) cmd = tokens[i++];
      final rel = cmd == cmd.toLowerCase();
      final c = cmd.toUpperCase();
      final ox = rel ? x : 0.0, oy = rel ? y : 0.0;
      switch (c) {
        case 'M':
          x = ox + n();
          y = oy + n();
          path.moveTo(x, y);
          startX = x;
          startY = y;
          // More pairs after a move are lines.
          cmd = rel ? 'l' : 'L';
        case 'L':
          x = ox + n();
          y = oy + n();
          path.lineTo(x, y);
        case 'H':
          x = ox + n();
          path.lineTo(x, y);
        case 'V':
          y = oy + n();
          path.lineTo(x, y);
        case 'C':
        case 'S':
          final double x1, y1;
          if (c == 'C') {
            x1 = ox + n();
            y1 = oy + n();
          } else {
            x1 = last == 'C' || last == 'S' ? 2 * x - ctrlX : x;
            y1 = last == 'C' || last == 'S' ? 2 * y - ctrlY : y;
          }
          final x2 = ox + n(), y2 = oy + n();
          x = ox + n();
          y = oy + n();
          path.cubicTo(x1, y1, x2, y2, x, y);
          ctrlX = x2;
          ctrlY = y2;
        case 'Q':
        case 'T':
          final double qx, qy;
          if (c == 'Q') {
            qx = ox + n();
            qy = oy + n();
          } else {
            qx = last == 'Q' || last == 'T' ? 2 * x - ctrlX : x;
            qy = last == 'Q' || last == 'T' ? 2 * y - ctrlY : y;
          }
          x = ox + n();
          y = oy + n();
          path.quadraticBezierTo(qx, qy, x, y);
          ctrlX = qx;
          ctrlY = qy;
        case 'A':
          final rx = n(), ry = n(), turn = n(), large = n() != 0, sweep = n() != 0;
          x = ox + n();
          y = oy + n();
          path.arcToPoint(Offset(x, y), radius: Radius.elliptical(rx.abs(), ry.abs()), rotation: turn, largeArc: large, clockwise: sweep);
        case 'Z':
          path.close();
          x = startX;
          y = startY;
          if (i < tokens.length && !isCmd(tokens[i])) i++;
        default:
          i++;
      }
      last = c;
    }
  } catch (_) {}
  return path;
}

/// weight 100..900: the nearest of Flutter's nine weights.
FontWeight _weight(double w) => FontWeight.values[((w / 100).round() - 1).clamp(0, 8)];

/// font="heading" or "body": the theme's fonts; any other name is a family.
String? _fontFamily(dynamic f) {
  if (f is! String || f.isEmpty) return null;
  String? theme(String k) {
    final d = _isDark ? _themeDark : null;
    final v = (d == null ? null : d[k]) ?? _themeLight?[k];
    return v is String ? v : null;
  }
  if (f == 'heading') return _family(theme('headingFont') ?? theme('font'));
  if (f == 'body') return _family(theme('font'));
  return _family(f);
}

/// The font game.text draws with (game.font): a family and a weight; null
/// is bold monospace.
(String, double)? _gameFont;

TextStyle _gameTextStyle(double size, Color c) {
  final f = _gameFont;
  if (f == null) {
    return TextStyle(color: c, fontSize: size, fontWeight: FontWeight.bold, fontFamily: 'monospace', fontFamilyFallback: const ['Menlo', 'Courier', 'Roboto Mono', 'Courier New'], height: 1);
  }
  return TextStyle(color: c, fontSize: size, fontFamily: f.$1, fontWeight: _weight(f.$2), fontVariations: [FontVariation.weight(f.$2)], height: 1);
}

/// A family as it is, or a font file the app carries ("assets/fonts/Geist.ttf"),
/// loaded once and named by its file name. Text redraws once it's loaded.
final Map<String, String> _fontFiles = {};
String? _family(String? f) {
  if (f == null) return null;
  final lower = f.toLowerCase();
  if (!lower.endsWith('.ttf') && !lower.endsWith('.otf')) return f;
  return _fontFiles.putIfAbsent(f, () {
    final name = f.split('/').last.split('.').first;
    (FontLoader(name)..addFont(rootBundle.load(f))).load().catchError((Object e) => debugPrint('the font $f could not load: $e'));
    return name;
  });
}

/// lines={n}: the most lines a text takes, or null.
int? _lines(Map<String, dynamic> a) {
  final n = a['lines'];
  return n is num && n >= 1 ? n.floor() : null;
}

/// The theme's radius, where it gives one.
double? _themeRadius() {
  final d = _isDark ? _themeDark : null;
  final v = (d == null ? null : d['radius']) ?? _themeLight?['radius'];
  return v is num ? v.toDouble() : null;
}

/// The ring the keyboard's focus draws around a view: its focusRing
/// ("3 #2e7d32", or "none"), else the theme's focus colour (or primary) and
/// focusWidth (2). Drawn inside the view, so a rounded parent doesn't cut it.
Widget _ringed(Widget w, Map<String, dynamic> a, double radius) {
  final own = a['focusRing'];
  if (own is String && own.trim() == 'none') return w;
  double width = 2;
  Color? colour;
  final d = _isDark ? _themeDark : null;
  final tw = (d == null ? null : d['focusWidth']) ?? _themeLight?['focusWidth'];
  if (tw is num) width = tw.toDouble();
  if (own is String && own.trim().isNotEmpty) {
    final parts = own.trim().split(RegExp(r'\s+'));
    final n = double.tryParse(parts[0]);
    if (n != null) width = n;
    colour = _color(n == null ? parts[0] : (parts.length > 1 ? parts[1] : null));
  }
  colour ??= _role('focus') ?? _role('primary') ?? const Color(0xFF4F5B92);
  if (width <= 0) return w;
  return _FocusRing(width: width, color: colour, radius: radius, child: w);
}

class _FocusRing extends StatefulWidget {
  final double width, radius;
  final Color color;
  final Widget child;
  const _FocusRing({required this.width, required this.color, required this.radius, required this.child});
  @override
  State<_FocusRing> createState() => _FocusRingState();
}

class _FocusRingState extends State<_FocusRing> {
  bool focused = false;
  @override
  Widget build(BuildContext context) {
    // Only for the keyboard: a tap or a click shows no ring.
    final keys = FocusManager.instance.highlightMode == FocusHighlightMode.traditional;
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onFocusChange: (f) => setState(() => focused = f),
      // The same box either way, so the view keeps its focus.
      child: DecoratedBox(
        position: DecorationPosition.foreground,
        decoration: BoxDecoration(
          border: Border.all(color: focused && keys ? widget.color : const Color(0x00000000), width: widget.width),
          borderRadius: BorderRadius.circular(widget.radius),
        ),
        child: widget.child,
      ),
    );
  }
}

bool get _isDark => WidgetsBinding.instance.platformDispatcher.platformBrightness == Brightness.dark;

/// A role's colour in the theme the system is in (dark falls back to light).
Color? _role(String name) {
  final dark = _isDark ? _themeDark : null;
  final v = (dark == null ? null : dark[name]) ?? _themeLight?[name];
  return v is String ? _color(v) : null;
}

/// Material's theme from an Elysium one: its roles over a scheme from its
/// primary colour.
ThemeData _themeData(Map<String, dynamic>? t, Brightness b) {
  if (t == null) return ThemeData(colorSchemeSeed: const Color(0xFF3366FF), useMaterial3: true, brightness: b);
  Color? c(String k) => t[k] is String ? _color(t[k]) : null;
  var scheme = ColorScheme.fromSeed(seedColor: c('primary') ?? const Color(0xFF3366FF), brightness: b);
  scheme = scheme.copyWith(
    primary: c('primary'),
    onPrimary: c('onPrimary'),
    secondary: c('secondary'),
    error: c('danger'),
    surface: c('surface') ?? c('background'),
    onSurface: c('text'),
    outline: c('border'),
  );
  final radius = _num(t['radius']);
  final shape = radius == null ? null : RoundedRectangleBorder(borderRadius: BorderRadius.circular(radius));
  return ThemeData(
    colorScheme: scheme,
    useMaterial3: true,
    fontFamily: t['font'] is String ? _family(t['font'] as String) : null,
    scaffoldBackgroundColor: c('background'),
    filledButtonTheme: shape == null ? null : FilledButtonThemeData(style: FilledButton.styleFrom(shape: shape)),
    cardTheme: shape == null ? null : CardThemeData(shape: shape, color: c('surface')),
  );
}

/// `"surface/50"` (or `"#ff0000/50"`): the colour before the slash and the
/// opacity after it as a fraction.
(String, double)? _opacity(String v) {
  final slash = v.lastIndexOf('/');
  if (slash <= 0) return null;
  final pct = double.tryParse(v.substring(slash + 1).trim().replaceAll('%', ''));
  if (pct == null) return null;
  return (v.substring(0, slash).trim(), (pct / 100).clamp(0.0, 1.0).toDouble());
}

Color? _color(dynamic v) {
  if (v is! String) return null;
  final o = _opacity(v);
  if (o != null) {
    final c = _color(o.$1);
    return c?.withValues(alpha: c.a * o.$2);
  }
  if (_themeLight != null || _themeDark != null) {
    if ((_themeLight?.containsKey(v) ?? false) || (_themeDark?.containsKey(v) ?? false)) return _role(v);
  }
  const names = {
    'red': Colors.red, 'green': Colors.green, 'blue': Colors.blue, 'black': Colors.black, 'white': Colors.white,
    'grey': Colors.grey, 'gray': Colors.grey, 'orange': Colors.orange, 'yellow': Colors.yellow,
    'purple': Colors.purple, 'pink': Colors.pink, 'teal': Colors.teal, 'transparent': Colors.transparent,
  };
  final n = names[v.toLowerCase()];
  if (n != null) return n;
  // As in CSS (and on the web): #rgb, #rrggbb, or #rrggbbaa (its opacity last).
  var hex = v.replaceFirst('#', '');
  if (hex.length == 3) hex = hex.split('').map((c) => '$c$c').join();
  if (hex.length == 8) hex = hex.substring(6) + hex.substring(0, 6);
  if (hex.length == 6) hex = 'FF$hex';
  final i = int.tryParse(hex, radix: 16);
  return i == null ? null : Color(i);
}

/// A CSS cursor name as Flutter's (a picture's name: the system arrow;
/// Flutter has no cursors made from pictures).
MouseCursor _cursor(String name) => switch (name) {
      'pointer' => SystemMouseCursors.click,
      'grab' => SystemMouseCursors.grab,
      'grabbing' => SystemMouseCursors.grabbing,
      'text' => SystemMouseCursors.text,
      'crosshair' => SystemMouseCursors.precise,
      'move' => SystemMouseCursors.move,
      'wait' => SystemMouseCursors.wait,
      'progress' => SystemMouseCursors.progress,
      'not-allowed' => SystemMouseCursors.forbidden,
      'help' => SystemMouseCursors.help,
      'zoom-in' => SystemMouseCursors.zoomIn,
      'zoom-out' => SystemMouseCursors.zoomOut,
      'col-resize' => SystemMouseCursors.resizeColumn,
      'row-resize' => SystemMouseCursors.resizeRow,
      'none' => SystemMouseCursors.none,
      _ => SystemMouseCursors.basic,
    };

/// `padding`, `width`, `height`, `background`, `cursor`: what every view takes.
Widget _common(Widget w, Map<String, dynamic> a, [Function? appear]) {
  // What a screen reader says: description, a toggle's pressed, an opening
  // thing's expanded, and heading={1..6}.
  final description = a['description'], pressed = a['pressed'], expanded = a['expanded'];
  final level = _num(a['heading']);
  if (description is String || pressed is bool || expanded is bool || level != null) {
    w = Semantics(
      label: description is String ? description : null,
      toggled: pressed is bool ? pressed : null,
      expanded: expanded is bool ? expanded : null,
      header: level != null ? true : null,
      headingLevel: level?.round().clamp(1, 6),
      child: w,
    );
  }
  // Colours under the mouse and while pressed: drawn again with them.
  if (a['hoverBackground'] is String || a['hoverColor'] is String || a['pressedBackground'] is String) {
    return _HoverBox(a, w, appear);
  }
  final cursor = a['cursor'];
  if (cursor is String && cursor.trim().isNotEmpty) w = MouseRegion(cursor: _cursor(cursor.trim().split(RegExp(r'\s+')).first), child: w);
  // background: a colour, a gradient(...), or dots(...) (drawn behind it).
  final paint = _Paint.of(a['background']);
  final bg = paint.color;
  final pad = _sides(a['padding']);
  // animate={true}: its size, padding and colours glide when they change.
  final glide = a['animate'] == true;
  const time = Duration(milliseconds: 250);
  // Rounded corners, a line around it, a shadow under it.
  final radius = _num(a['radius']);
  final line = _border(a['border']);
  final shadows = _shadows(a['shadow'], inset: false);
  final insets = _shadows(a['shadow'], inset: true);
  final decorated = radius != null || line != null || shadows.isNotEmpty || insets.isNotEmpty || paint.gradient != null;
  final deco = decorated
      ? BoxDecoration(
          color: bg,
          gradient: paint.gradient,
          borderRadius: radius == null ? null : BorderRadius.circular(radius),
          border: line,
          boxShadow: shadows.isEmpty ? null : shadows,
        )
      : null;
  // An inset shadow: a ring inside the edge, as wide as its spread.
  final inner = insets.isEmpty
      ? null
      : BoxDecoration(
          borderRadius: radius == null ? null : BorderRadius.circular(radius),
          border: Border.all(color: insets.first.color, width: insets.first.spreadRadius > 0 ? insets.first.spreadRadius : 1),
        );

  if (pad != null || bg != null || glide || decorated) {
    w = glide
        ? AnimatedContainer(duration: time, curve: Curves.easeOutCubic, padding: pad ?? EdgeInsets.zero, decoration: deco ?? BoxDecoration(color: bg ?? const Color(0x00000000)), foregroundDecoration: inner, clipBehavior: radius != null ? Clip.antiAlias : Clip.none, child: w)
        : Container(padding: pad, color: decorated ? null : bg, decoration: deco, foregroundDecoration: inner, clipBehavior: radius != null && deco != null ? Clip.antiAlias : Clip.none, child: w);
  }
  // Dots cover the whole box, its padding too, inside its corners.
  if (paint.dots != null) {
    w = CustomPaint(painter: paint.dots, child: w);
    if (radius != null) w = ClipRRect(borderRadius: BorderRadius.circular(radius), child: w);
  }
  final opacity = _num(a['opacity']);
  if (opacity != null) w = Opacity(opacity: opacity.clamp(0, 1).toDouble(), child: w);
  final width = _num(a['width']), height = _num(a['height']);
  if (width != null || height != null) {
    w = glide ? AnimatedContainer(duration: time, curve: Curves.easeOutCubic, width: width, height: height, child: w) : SizedBox(width: width, height: height, child: w);
  }
  // The least and the most room it takes.
  final minW = _num(a['minWidth']), maxW = _num(a['maxWidth']), minH = _num(a['minHeight']), maxH = _num(a['maxHeight']);
  if (minW != null || maxW != null || minH != null || maxH != null) {
    w = ConstrainedBox(constraints: BoxConstraints(minWidth: minW ?? 0, maxWidth: maxW ?? double.infinity, minHeight: minH ?? 0, maxHeight: maxH ?? double.infinity), child: w);
  }
  final how = a['transition'];
  if (how == 'fade' || how == 'slide' || how == 'scale') w = _Appear(how as String, w);
  if (appear != null) w = _OnAppear(appear, w);
  final layout = a[r'$layout'];
  if (layout is Function) w = _OnLayout(layout, w);
  // anchor: "pricing": the place nav.go('/#pricing') scrolls to.
  if (a['anchor'] is String) w = _Anchor(a['anchor'] as String, w);
  // What its parent reads: its share of the room left over, or where it's pinned in a Stack.
  final top = _num(a['top']), left = _num(a['left']), right = _num(a['right']), bottom = _num(a['bottom']);
  if (top != null || left != null || right != null || bottom != null) return _Pinned(top, left, right, bottom, w);
  final grow = _num(a['grow']);
  if (grow != null && grow > 0) return _Grow(grow.round().clamp(1, 1000), w);
  return w;
}

/// padding={12}, or by side as in CSS: "12 20" (top and bottom, then the
/// sides), "12 20 8" (top, sides, bottom), "12 20 8 4" (top, right, bottom, left).
EdgeInsets? _sides(dynamic v) {
  if (v is num) return EdgeInsets.all(v.toDouble());
  if (v is! String) return null;
  final n = v.trim().split(RegExp(r'\s+')).map((w) => double.tryParse(w.replaceAll('px', ''))).whereType<double>().toList();
  return switch (n.length) {
    1 => EdgeInsets.all(n[0]),
    2 => EdgeInsets.fromLTRB(n[1], n[0], n[1], n[0]),
    3 => EdgeInsets.fromLTRB(n[1], n[0], n[1], n[2]),
    4 => EdgeInsets.fromLTRB(n[3], n[0], n[1], n[2]),
    _ => null,
  };
}

/// size, weight and font on a Button or a TextField.
TextStyle? _typeStyle(Map<String, dynamic> a) {
  final size = _num(a['size']), weight = _num(a['weight']), spacing = _num(a['letterSpacing']);
  final family = _fontFamily(a['font']);
  final tabular = a['tabular'] == true;
  if (size == null && weight == null && family == null && spacing == null && !tabular) return null;
  return TextStyle(
    fontSize: size,
    fontWeight: weight == null ? null : _weight(weight),
    fontVariations: weight == null ? null : [FontVariation.weight(weight.clamp(1, 1000).toDouble())],
    fontFamily: family,
    letterSpacing: spacing,
    fontFeatures: tabular ? const [FontFeature.tabularFigures()] : null,
  );
}

/// shadow={n} or "0 1 2 #0F1E33/6, 0 8 24 #0F1E33/8": several, each across,
/// down, blur, spread, colour, and `inset` for one inside (these: `inset`).
List<BoxShadow> _shadows(dynamic v, {required bool inset}) {
  if (v is num) {
    final k = v.clamp(0, 4).toDouble();
    return k > 0 && !inset ? [BoxShadow(color: Color.fromRGBO(0, 0, 0, 0.08 + k * 0.03), offset: Offset(0, k), blurRadius: _blur(k * 3))] : const [];
  }
  if (v is! String) return const [];
  final out = <BoxShadow>[];
  for (final layer in _topLevel(v)) {
    final parts = layer.trim().split(RegExp(r'\s+'));
    final inner = parts.remove('inset');
    if (inner != inset) continue;
    final nums = <double>[];
    while (parts.isNotEmpty && double.tryParse(parts.first) != null) {
      nums.add(double.parse(parts.removeAt(0)));
    }
    if (nums.isEmpty) continue;
    final (x, y, blur, spread) = nums.length == 1 ? (0.0, 0.0, nums[0], 0.0) : nums.length == 2 ? (0.0, nums[0], nums[1], 0.0) : (nums[0], nums[1], nums[2], nums.length > 3 ? nums[3] : 0.0);
    out.add(BoxShadow(color: _color(parts.join(' ')) ?? const Color(0x33000000), offset: Offset(x, y), blurRadius: _blur(blur), spreadRadius: spread));
  }
  return out;
}

/// The parts of a list split at the commas outside brackets.
List<String> _topLevel(String t) {
  final out = <String>[];
  var depth = 0, cur = StringBuffer();
  for (final ch in t.split('')) {
    if (ch == '(') depth++;
    if (ch == ')') depth--;
    if (ch == ',' && depth == 0) {
      out.add(cur.toString());
      cur = StringBuffer();
    } else {
      cur.write(ch);
    }
  }
  if (cur.toString().trim().isNotEmpty) out.add(cur.toString());
  return out;
}

/// A CSS blur (its sigma is half of it) as Flutter's blurRadius.
double _blur(double css) => css <= 1 ? css : (css / 2 - 0.5) / 0.57735;

/// A call's arguments, split at the commas outside brackets.
List<String> _args(String t) {
  final out = <String>[];
  var depth = 0;
  var cur = StringBuffer();
  for (final ch in t.split('')) {
    if (ch == '(') depth++;
    if (ch == ')') depth--;
    if (ch == ',' && depth == 0) {
      out.add(cur.toString().trim());
      cur = StringBuffer();
    } else {
      cur.write(ch);
    }
  }
  if (cur.toString().trim().isNotEmpty) out.add(cur.toString().trim());
  return out;
}

/// What a background paints: a colour, "gradient(180, #f6f1e7, #efe7d6)"
/// (its angle, as on the web: 180 goes down), or "dots(#d6cfc0, 16, 1.5)"
/// (a grid of dots: colour, how far apart, how big, a colour under them).
class _Paint {
  final Color? color;
  final Gradient? gradient;
  final CustomPainter? dots;
  const _Paint(this.color, this.gradient, this.dots);

  static _Paint of(dynamic v) {
    if (v is! String) return const _Paint(null, null, null);
    final m = RegExp(r'^(gradient|dots)\((.*)\)$').firstMatch(v.trim());
    if (m == null) return _Paint(_color(v), null, null);
    final xs = _args(m.group(2)!);
    if (m.group(1) == 'gradient') {
      final angle = double.tryParse(xs.isEmpty ? '' : xs.first);
      final stops = (angle == null ? xs : xs.skip(1)).map((c) => _color(c) ?? const Color(0x00000000)).toList();
      final t = (angle ?? 180) * math.pi / 180;
      final end = Alignment(math.sin(t), -math.cos(t));
      return _Paint(null, LinearGradient(begin: -end, end: end, colors: stops.length < 2 ? [...stops, ...stops] : stops), null);
    }
    final under = xs.length > 3 ? _color(xs[3]) : null;
    return _Paint(null, null, _Dots(_color(xs.isEmpty ? '' : xs[0]) ?? const Color(0x33000000), double.tryParse(xs.length > 1 ? xs[1] : '') ?? 16, double.tryParse(xs.length > 2 ? xs[2] : '') ?? 1, under));
  }
}

/// A grid of dots behind a view, as the web's: one at the middle of each cell.
class _Dots extends CustomPainter {
  final Color color;
  final double gap, size;
  final Color? under;
  _Dots(this.color, this.gap, this.size, this.under);
  @override
  void paint(Canvas canvas, Size box) {
    final p = Paint()..color = color;
    canvas.save();
    canvas.clipRect(Offset.zero & box);
    if (under != null) canvas.drawRect(Offset.zero & box, Paint()..color = under!);
    for (var y = gap / 2; y < box.height + gap; y += gap) {
      for (var x = gap / 2; x < box.width + gap; x += gap) {
        canvas.drawCircle(Offset(x, y), size, p);
      }
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(_Dots old) => old.color != color || old.gap != gap || old.size != size || old.under != under;
}

/// A Card: its colour (background), corners (radius) and shadow, and its
/// colours under the mouse and while pressed, drawn by the card itself.
class _CardView extends StatefulWidget {
  final Map<String, dynamic> a;
  final Function? click;
  final Widget body;
  final bool behind;
  const _CardView({required this.a, required this.click, required this.body, required this.behind});
  @override
  State<_CardView> createState() => _CardViewState();
}

class _CardViewState extends State<_CardView> {
  bool over = false, down = false;
  @override
  Widget build(BuildContext context) {
    final a = widget.a, click = widget.click;
    final hover = _color(a['hoverBackground']), press = _color(a['pressedBackground']), hoverFg = _color(a['hoverColor']);
    final own = hover != null || press != null;
    var c = widget.behind ? const Color(0x00000000) : _color(a['background']);
    if (over && hover != null) c = hover;
    if (down && press != null) c = press;
    final radius = _num(a['radius']);
    // shadow={0} or "none" turns its own shadow off.
    final lift = a['shadow'] == 'none' ? 0.0 : a['shadow'] is num ? _num(a['shadow'])!.clamp(0, 4).toDouble() : null;
    Widget body = widget.body;
    if (over && hoverFg != null) body = DefaultTextStyle.merge(style: TextStyle(color: hoverFg), child: IconTheme.merge(data: IconThemeData(color: hoverFg), child: body));
    // A card that answers a click is a button for screen readers (and
    // the keyboard: Enter or Space, as InkWell has it).
    final inner = click == null
        ? body
        : Semantics(button: true, child: InkWell(onTap: () => click(), overlayColor: own ? const WidgetStatePropertyAll(Color(0x00000000)) : null, child: body));
    Widget card = Card(
      color: c,
      elevation: lift,
      shape: radius == null ? null : RoundedRectangleBorder(borderRadius: BorderRadius.circular(radius)),
      clipBehavior: Clip.antiAlias,
      child: inner,
    );
    if (!own && hoverFg == null) return card;
    return MouseRegion(
      onEnter: (_) => setState(() => over = true),
      onExit: (_) => setState(() { over = false; down = false; }),
      child: Listener(
        onPointerDown: (_) => setState(() => down = true),
        onPointerUp: (_) => setState(() => down = false),
        onPointerCancel: (_) => setState(() => down = false),
        child: card,
      ),
    );
  }
}

/// A view with colours under the mouse (hoverBackground, hoverColor) and
/// while pressed (pressedBackground): drawn again with them.
class _HoverBox extends StatefulWidget {
  final Map<String, dynamic> a;
  final Widget child;
  final Function? appear;
  const _HoverBox(this.a, this.child, this.appear);
  @override
  State<_HoverBox> createState() => _HoverBoxState();
}

class _HoverBoxState extends State<_HoverBox> {
  bool over = false, down = false;
  @override
  Widget build(BuildContext context) {
    final a = {...widget.a}..remove('hoverBackground')..remove('hoverColor')..remove('pressedBackground');
    if (over && widget.a['hoverBackground'] is String) a['background'] = widget.a['hoverBackground'];
    if (down && widget.a['pressedBackground'] is String) a['background'] = widget.a['pressedBackground'];
    Widget child = widget.child;
    final fg = over ? _color(widget.a['hoverColor']) : null;
    if (fg != null) child = DefaultTextStyle.merge(style: TextStyle(color: fg), child: IconTheme.merge(data: IconThemeData(color: fg), child: child));
    return MouseRegion(
      onEnter: (_) => setState(() => over = true),
      onExit: (_) => setState(() { over = false; down = false; }),
      child: Listener(
        onPointerDown: (_) => setState(() => down = true),
        onPointerUp: (_) => setState(() => down = false),
        onPointerCancel: (_) => setState(() => down = false),
        child: _common(child, a, widget.appear),
      ),
    );
  }
}

/// onAppear: runs once, after the frame that first shows the view.
class _OnAppear extends StatefulWidget {
  final Function run;
  final Widget child;
  const _OnAppear(this.run, this.child);
  @override
  State<_OnAppear> createState() => _OnAppearState();
}

class _OnAppearState extends State<_OnAppear> {
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) widget.run();
    });
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

/// "40 5": two numbers (a width and a height), or nil.
(double, double)? _pair(dynamic v) {
  if (v is! String) return null;
  final xs = v.trim().split(RegExp(r'\s+')).map(double.tryParse).toList();
  return xs.length == 2 && xs[0] != null && xs[1] != null ? (xs[0]!, xs[1]!) : null;
}

/// A Span of a Text: its text and style (its Text draws it).
class _Span extends StatelessWidget {
  final String text;
  final TextStyle style;
  const _Span(this.text, this.style);
  @override
  Widget build(BuildContext context) => Text(text, style: style);
}

/// onLayout: its size after layout, `{width, height}`, each time it changes.
class _OnLayout extends SingleChildRenderObjectWidget {
  final Function report;
  const _OnLayout(this.report, Widget child) : super(child: child);
  @override
  RenderObject createRenderObject(BuildContext context) => _SizeReporter(report);
  @override
  void updateRenderObject(BuildContext context, _SizeReporter r) => r.report = report;
}

class _SizeReporter extends RenderProxyBox {
  Function report;
  Size? _last;
  _SizeReporter(this.report);
  @override
  void performLayout() {
    super.performLayout();
    if (size == _last) return;
    _last = size;
    final s = size;
    // After the frame: the app may change its state, which builds again.
    WidgetsBinding.instance.addPostFrameCallback((_) => report(<String, dynamic>{'width': s.width, 'height': s.height}));
  }
}

/// A child with `grow`: its Row or Column gives it this share of the room left over.
class _Grow extends StatelessWidget {
  final int flex;
  final Widget child;
  const _Grow(this.flex, this.child);
  @override
  Widget build(BuildContext context) {
    // A Row or a Column makes its growing children Expanded. The app's
    // outermost view (only components between it and the screen, nothing
    // that lays out) fills the screen instead.
    var atRoot = false;
    context.visitAncestorElements((e) {
      if (e.widget is _RootBody) {
        atRoot = true;
        return false;
      }
      return e.widget is! RenderObjectWidget;
    });
    return atRoot ? SizedBox.expand(child: child) : child;
  }
}

/// A child of a Stack pinned this far from its edges.
class _Pinned extends StatelessWidget {
  final double? top, left, right, bottom;
  final Widget child;
  const _Pinned(this.top, this.left, this.right, this.bottom, this.child);
  @override
  Widget build(BuildContext context) => child;
}

/// Where each view with an anchor is, by its name.
final Map<String, BuildContext> _anchors = {};

class _Anchor extends StatefulWidget {
  final String name;
  final Widget child;
  const _Anchor(this.name, this.child);
  @override
  State<_Anchor> createState() => _AnchorState();
}

class _AnchorState extends State<_Anchor> {
  @override
  Widget build(BuildContext context) {
    _anchors[widget.name] = context;
    // The section asked for before this view was drawn (after a launch screen).
    if (ely.navSeek?.$1 == widget.name) _seekSoon(context);
    return widget.child;
  }

  @override
  void dispose() {
    if (identical(_anchors[widget.name], context)) _anchors.remove(widget.name);
    super.dispose();
  }
}

/// The section waiting to be scrolled to, after this frame.
bool _seekQueued = false;
void _seekSoon(BuildContext app) {
  if (ely.navSeek == null || _seekQueued) return;
  _seekQueued = true;
  WidgetsBinding.instance.addPostFrameCallback((_) {
    _seekQueued = false;
    final s = ely.navSeek;
    if (s != null && app.mounted) _seekSection(app, s.$1, 0);
  });
}

/// Scrolls the view with this anchor to the top. One further down a
/// screen's list isn't built yet: the list moves on a page, and it looks again.
void _seekSection(BuildContext app, String name, int tries) {
  final at = _anchors[name];
  if (at != null && at.mounted) {
    final smooth = ely.navSeek?.$2 ?? true;
    ely.navSeek = null;
    Scrollable.ensureVisible(at, duration: smooth ? const Duration(milliseconds: 300) : Duration.zero, curve: Curves.easeInOut);
    return;
  }
  if (tries >= 50 || !app.mounted) return;
  ScrollableState? list;
  void find(Element e) {
    if (list != null) return;
    if (e is StatefulElement && e.state is ScrollableState && (e.state as ScrollableState).position.axis == Axis.vertical) {
      list = e.state as ScrollableState;
      return;
    }
    e.visitChildElements(find);
  }
  (app as Element).visitChildElements(find);
  final p = list?.position;
  if (p == null || p.pixels >= p.maxScrollExtent) return;
  p.jumpTo((p.pixels + p.viewportDimension).clamp(0, p.maxScrollExtent));
  WidgetsBinding.instance.addPostFrameCallback((_) => _seekSection(app, name, tries + 1));
}

/// Where the app's outermost view goes.
class _RootBody extends StatelessWidget {
  final Widget child;
  const _RootBody(this.child);
  @override
  Widget build(BuildContext context) => child;
}

/// A child without what only a Row, a Column or a Stack reads.
Widget _bare(Widget c) => c is _Grow ? c.child : c is _Pinned ? c.child : c;

/// justify: where children go along a Row or Column.
MainAxisAlignment _along(dynamic justify) => switch (justify) {
      'center' => MainAxisAlignment.center,
      'end' => MainAxisAlignment.end,
      'between' => MainAxisAlignment.spaceBetween,
      'around' => MainAxisAlignment.spaceAround,
      'evenly' => MainAxisAlignment.spaceEvenly,
      _ => MainAxisAlignment.start,
    };

/// align: where children go across a Row or Column.
CrossAxisAlignment _cross(dynamic align, CrossAxisAlignment otherwise) => switch (align) {
      'start' => CrossAxisAlignment.start,
      'center' => CrossAxisAlignment.center,
      'end' => CrossAxisAlignment.end,
      'stretch' => CrossAxisAlignment.stretch,
      _ => otherwise,
    };

/// border="1 #e4e4e7": its width, then its colour (a colour alone: 1 wide).
Border? _border(dynamic b) {
  if (b is! String || b.trim().isEmpty) return null;
  final parts = b.trim().split(RegExp(r'\s+'));
  final w = double.tryParse(parts[0]);
  final c = _color(w == null ? parts[0] : (parts.length > 1 ? parts[1] : '#000000')) ?? const Color(0xFF000000);
  return Border.all(color: c, width: w ?? 1);
}

/// transition="fade" | "slide" | "scale": how a view comes in when it appears.
class _Appear extends StatefulWidget {
  final String how;
  final Widget child;
  const _Appear(this.how, this.child);
  @override
  State<_Appear> createState() => _AppearState();
}

class _AppearState extends State<_Appear> with SingleTickerProviderStateMixin {
  late final AnimationController _c = AnimationController(vsync: this, duration: Duration(milliseconds: widget.how == 'slide' ? 300 : 250))..forward();

  @override
  void dispose() {
    _c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (MediaQuery.maybeDisableAnimationsOf(context) == true) return widget.child;
    final t = CurvedAnimation(parent: _c, curve: widget.how == 'scale' ? Curves.easeOutBack : Curves.easeOutCubic);
    return FadeTransition(
      opacity: CurvedAnimation(parent: _c, curve: Curves.easeOut),
      child: switch (widget.how) {
        'slide' => SlideTransition(position: Tween(begin: const Offset(0, 0.3), end: Offset.zero).animate(t), child: widget.child),
        'scale' => ScaleTransition(scale: Tween(begin: 0.85, end: 1.0).animate(t), child: widget.child),
        _ => widget.child,
      },
    );
  }
}

Widget view(String name, Map<String, dynamic> a, List<dynamic> values, List<Widget> children, Map<String, Function> on) {
  // key={...}: which one it is; a new key is a new view (its state and
  // onAppear start again).
  if (a.containsKey('key')) {
    final k = a['key'];
    return KeyedSubtree(key: ValueKey('$k'), child: view(name, {...a}..remove('key'), values, children, on));
  }
  // onLayout travels with its attributes to where the box is drawn.
  if (on['onLayout'] != null) a = {...a, r'$layout': on['onLayout']};
  var color = _color(a['color']);
  final spacing = _num(a['spacing']) ?? 0;
  dynamic first() => values.isNotEmpty ? values.first : null;
  void Function(dynamic)? changed(String event) {
    final user = on[event], bind = on[r'$bind'];
    if (user == null && bind == null) return null;
    return (dynamic v) {
      if (bind != null) bind(v);
      if (user != null) user(v);
    };
  }

  // A Span: a run of its Text, in a style of its own.
  if (name == 'Span') {
    final weight = _num(a['weight']);
    final bg = _color(a['background']);
    // wrap: false keeps it on one line (spaces and hyphens that don't break).
    final said = values.map((v) => ely.show(v)).join();
    return _Span(
      a['wrap'] == false ? said.replaceAll(' ', '\u00A0').replaceAll('-', '\u2011') : said,
      TextStyle(
        fontSize: _num(a['size']),
        fontWeight: weight != null ? _weight(weight) : a['bold'] == true ? FontWeight.bold : null,
        fontVariations: weight != null ? [FontVariation.weight(weight.clamp(1, 1000).toDouble())] : null,
        fontFamily: _fontFamily(a['font']),
        fontStyle: a['italic'] == true ? FontStyle.italic : null,
        decoration: a['underline'] == true ? TextDecoration.underline : null,
        color: color,
        backgroundColor: bg,
      ),
    );
  }
  Widget w;
  switch (name) {
    case 'Text':
      final size = _num(a['size']);
      final spacing = _num(a['letterSpacing']);
      final line = _num(a['lineHeight']);
      final weight = _num(a['weight']);
      // The Spans it holds: one paragraph of runs, each in its own style.
      final runs = children.whereType<_Span>().map((s) => TextSpan(text: s.text, style: s.style)).toList();
      w = Text.rich(
        runs.isEmpty ? TextSpan(text: values.map((v) => ely.show(v)).join()) : TextSpan(children: runs),
        textAlign: a['align'] == 'center' ? TextAlign.center : a['align'] == 'end' ? TextAlign.end : a['align'] == 'start' ? TextAlign.start : null,
        // lines: the most lines it takes; the rest ends in "…".
        maxLines: _lines(a),
        softWrap: _lines(a) == 1 ? false : null,
        overflow: _lines(a) == null ? null : TextOverflow.ellipsis,
        style: TextStyle(
          fontSize: size,
          fontWeight: weight != null ? _weight(weight) : a['bold'] == true ? FontWeight.bold : null,
          fontFamily: _fontFamily(a['font']),
          letterSpacing: spacing,
          height: line,
          fontFeatures: a['tabular'] == true ? const [FontFeature.tabularFigures()] : null,
          // A variable font draws at its weight by its `wght` axis (a font
          // of one weight leaves this out and is made bolder).
          fontVariations: weight != null ? [FontVariation.weight(weight.clamp(1, 1000).toDouble())] : a['bold'] == true ? const [FontVariation.weight(700)] : null,
          color: color,
        ),
      );
    case 'Link':
      final tap = on['onClick'];
      final spacing = _num(a['letterSpacing']);
      final type = _typeStyle(a);
      // Its text (underlined unless underline: false), or the views it holds.
      final Widget shown = children.isNotEmpty
          ? (children.length == 1 ? children.first : Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.start, children: children))
          : Text(
              values.map((v) => ely.show(v)).join(),
              style: (type ?? const TextStyle()).copyWith(
                color: color ?? _role('primary') ?? const Color(0xFF4F5B92),
                decoration: a['underline'] == false ? TextDecoration.none : TextDecoration.underline,
                fontWeight: type?.fontWeight ?? (a['bold'] == true ? FontWeight.bold : null),
                letterSpacing: spacing,
              ),
            );
      w = Semantics(
        link: true,
        child: MouseRegion(
          cursor: SystemMouseCursors.click,
          child: GestureDetector(onTap: tap == null ? null : () => tap(), child: shown),
        ),
      );
    case 'Button':
      final click = on['onClick'];
      // Its background is the button's own colour, so Flutter lightens it
      // under the pointer and darkens it while pressed.
      // So are its corners, its line and its shadow.
      // variant="danger": the theme's role for its colour, and `onDanger`
      // (or white) for its text.
      final variant = a['variant'] is String ? a['variant'] as String : null;
      // A gradient or dots: drawn behind a see-through button.
      final painted = _Paint.of(a['background']);
      final behind = painted.gradient != null || painted.dots != null;
      final fill = behind ? Colors.transparent : _color(a['background']) ?? (variant == null ? null : _role(variant) ?? _variantColour(variant));
      if (variant != null && color == null && fill != null) {
        color = _role('on${variant[0].toUpperCase()}${variant.substring(1)}') ?? Colors.white;
      }
      final radius = _num(a['radius']);
      final line = _border(a['border'])?.top;
      final lift = a['shadow'] == 'none' ? 0.0 : a['shadow'] is num ? _num(a['shadow']) : (behind ? 0.0 : null);
      // Its own colours under the mouse and while pressed, in place of
      // Material's lighter and darker layer.
      final hover = _color(a['hoverBackground']), press = _color(a['pressedBackground']), hoverFg = _color(a['hoverColor']);
      final own = hover != null || press != null;
      final styled = fill != null || color != null || radius != null || line != null || lift != null || own || hoverFg != null;
      var style = FilledButton.styleFrom(
        backgroundColor: fill,
        foregroundColor: color,
        shape: radius == null ? null : RoundedRectangleBorder(borderRadius: BorderRadius.circular(radius)),
        side: line,
        elevation: lift?.clamp(0, 4).toDouble(),
      );
      if (own || hoverFg != null) {
        final base = fill, text = color;
        style = style.copyWith(
          backgroundColor: own
              ? WidgetStateProperty.resolveWith((s) => s.contains(WidgetState.disabled)
                  ? null
                  : s.contains(WidgetState.pressed) && press != null
                      ? press
                      : (s.contains(WidgetState.hovered) || s.contains(WidgetState.pressed)) && hover != null
                          ? hover
                          : base)
              : null,
          foregroundColor: hoverFg != null ? WidgetStateProperty.resolveWith((s) => s.contains(WidgetState.hovered) && !s.contains(WidgetState.disabled) ? hoverFg : text) : null,
          overlayColor: own ? const WidgetStatePropertyAll(Color(0x00000000)) : null,
        );
      }
      w = FilledButton(
        onPressed: a['enabled'] == false || click == null ? null : () => click(),
        style: styled ? style : null,
        // Its label, or the views it holds (an icon and a label).
        child: children.isNotEmpty
            ? (children.length == 1 ? children.first : Row(mainAxisSize: MainAxisSize.min, children: children))
            : Text(ely.show(a['label'] ?? first() ?? ''), style: _typeStyle(a), maxLines: _lines(a), softWrap: _lines(a) == 1 ? false : null, overflow: _lines(a) == null ? null : TextOverflow.ellipsis),
      );
      final rest = {...a}..remove('border')..remove('hoverBackground')..remove('pressedBackground')..remove('hoverColor');
      if (!behind) rest..remove('background')..remove('radius');
      if (a['shadow'] is num || a['shadow'] == 'none') rest.remove('shadow');
      w = _ringed(w, a, radius ?? _themeRadius() ?? 999);
      w = _common(w, rest);
      return w;
    case 'TextField':
      // problem: what's wrong with what was typed, for screen readers.
      // note: the hint under it, while nothing's wrong.
      final problem = a['problem'] is String ? a['problem'] as String : a['note'] is String ? a['note'] as String : null;
      w = _TextFieldView(
        value: '${a['value'] ?? ''}',
        placeholder: a['placeholder'] as String?,
        onChanged: changed('onChange'),
        onSubmitted: on['onSubmit'] == null ? null : (v) => on['onSubmit']!(v),
        style: _typeStyle(a),
        maxLength: _num(a['maxLength'])?.round(),
        secure: a['secure'] == true,
        // autocomplete: what the system may fill in.
        autofill: switch (a['autocomplete']) {
          'postal-code' => const [AutofillHints.postalCode],
          'email' => const [AutofillHints.email],
          'name' => const [AutofillHints.name],
          'tel' => const [AutofillHints.telephoneNumber],
          'one-time-code' => const [AutofillHints.oneTimeCode],
          'street-address' => const [AutofillHints.fullStreetAddress],
          'username' => const [AutofillHints.username],
          'new-password' => const [AutofillHints.newPassword],
          'current-password' => const [AutofillHints.password],
          _ => null,
        },
        // keyboard="number": the phone's keyboard for it.
        keyboard: switch (a['keyboard']) {
          'number' => TextInputType.number,
          'decimal' => const TextInputType.numberWithOptions(decimal: true),
          'email' => TextInputType.emailAddress,
          'phone' => TextInputType.phone,
          'url' => TextInputType.url,
          _ => null,
        },
      );
      if (problem != null) w = Semantics(hint: problem, child: w);
    case 'Checkbox':
      final c = changed('onChange');
      w = CheckboxListTile(
        value: a['checked'] == true,
        title: a['label'] == null ? null : Text(ely.show(a['label'])),
        controlAffinity: ListTileControlAffinity.leading,
        onChanged: c == null ? null : (v) => c(v ?? false),
      );
    case 'Switch':
      final c = changed('onChange');
      w = SwitchListTile(
        value: a['on'] == true,
        title: a['label'] == null ? null : Text(ely.show(a['label'])),
        onChanged: c == null ? null : (v) => c(v),
      );
    case 'Slider':
      final c = changed('onChange');
      w = Slider(
        value: _num(a['value']) ?? 0,
        min: _num(a['min']) ?? 0,
        max: _num(a['max']) ?? 1,
        onChanged: c == null ? null : (v) => c(v),
      );
    case 'Game':
      // A game in a box of the page; 300 wide where the row leaves it free, 300 tall.
      final frame = on['onFrame'];
      final h = _num(a['height']);
      w = LayoutBuilder(builder: (context, box) => SizedBox(
        width: box.hasBoundedWidth ? box.maxWidth : 300,
        height: h ?? (box.hasBoundedHeight ? box.maxHeight : 300),
        child: GameView(onFrame: frame),
      ));
    case 'Svg':
      w = _svg(a, color ?? _role('text') ?? const Color(0xFF1C1B1F));
    case 'Image':
      final src = '${a['src'] ?? first() ?? ''}';
      w = src.startsWith('http') ? Image.network(src) : Image.asset(src);
    case 'Spacer':
      final size = _num(a['size']);
      w = size == null ? const Spacer() : SizedBox(width: size, height: size);
    case 'Column':
      final align = a['align'], justify = a['justify'];
      // fill: its views share its height (a component given grow).
      final fill = a['fill'] == true;
      final growing = fill || children.any((c) => c is _Grow);
      Widget column(bool bounded, bool wideEnough) => Column(
            crossAxisAlignment: _cross(align == 'stretch' && !wideEnough ? null : align, CrossAxisAlignment.start),
            mainAxisAlignment: _along(justify),
            mainAxisSize: bounded && (growing || justify != null) ? MainAxisSize.max : MainAxisSize.min,
            children: _spaced([for (final c in children) c is _Grow ? (bounded ? Expanded(flex: c.flex, child: c.child) : c.child) : (fill && bounded ? Expanded(child: c) : c)], spacing, true),
          );
      // Growing children and stretching need a Column with edges; in a
      // scroller or a row (no edges) they keep their own size.
      w = growing || align == 'stretch'
          ? LayoutBuilder(builder: (context, box) => column(box.hasBoundedHeight, box.hasBoundedWidth))
          : column(false, true);
    case 'Row':
      final align = a['align'], justify = a['justify'];
      if (a['wrap'] == true) {
        w = Wrap(
          spacing: spacing,
          runSpacing: spacing,
          alignment: switch (justify) { 'center' => WrapAlignment.center, 'end' => WrapAlignment.end, 'between' => WrapAlignment.spaceBetween, 'around' => WrapAlignment.spaceAround, 'evenly' => WrapAlignment.spaceEvenly, _ => WrapAlignment.start },
          crossAxisAlignment: switch (align) { 'start' => WrapCrossAlignment.start, 'end' => WrapCrossAlignment.end, _ => WrapCrossAlignment.center },
          children: [for (final c in children) c is _Grow ? c.child : c],
        );
        break;
      }
      // Inputs that fill space (a text field, a checkbox line) share the row's
      // free width, as children with `grow` do (their share).
      final wide = children.any((c) => c is _Wide || c is _Grow);
      final shared = [for (final c in children) c is _Grow ? Expanded(flex: c.flex, child: c.child) : c is _Wide ? Expanded(child: c) : c];
      w = Row(
        mainAxisSize: wide || justify != null ? MainAxisSize.max : MainAxisSize.min,
        mainAxisAlignment: _along(justify),
        crossAxisAlignment: _cross(align, CrossAxisAlignment.center),
        children: _spaced(shared, spacing, false),
      );
      // Stretched children are as tall as the tallest.
      if (align == 'stretch') w = IntrinsicHeight(child: w);
    case 'Grid':
      // `columns` equal columns, row after row.
      final n = ((_num(a['columns']) ?? 1).round()).clamp(1, 1000);
      final rows = <Widget>[];
      for (var i = 0; i < children.length; i += n) {
        final line = [for (var k = i; k < i + n; k++) Expanded(child: k < children.length ? _bare(children[k]) : const SizedBox())];
        rows.add(Row(crossAxisAlignment: CrossAxisAlignment.start, children: _spaced(line, spacing, false)));
      }
      w = Column(crossAxisAlignment: CrossAxisAlignment.stretch, mainAxisSize: MainAxisSize.min, children: _spaced(rows, spacing, true));
    case 'Stack':
      // Children at its top left; one with top, left, right or bottom pinned to those edges.
      w = Stack(children: [
        for (final c in children)
          c is _Pinned ? Positioned(top: c.top, left: c.left, right: c.right, bottom: c.bottom, child: c.child) : _bare(c),
      ]);
      // A Stack with a Sheet takes the width it's given, for the sheet.
      if (children.any((c) => c is _Pinned && c.child is _Sheet)) {
        final stack = w;
        w = LayoutBuilder(builder: (_, box) => box.hasBoundedWidth ? SizedBox(width: box.maxWidth, child: stack) : stack);
      }
    case 'ScrollView':
      w = a['horizontal'] == true
          ? SingleChildScrollView(scrollDirection: Axis.horizontal, child: Row(children: children))
          : SingleChildScrollView(child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: children));
    case 'ListView':
      final rows = _Rows(_spaced(children, spacing, true));
      // A plain list right in a screen gives the screen its rows (below).
      if (a.keys.every((k) => k == 'spacing')) return rows;
      w = rows;
    case 'Sheet':
      // Pinned over its whole Stack, it draws its panel at the bottom; the
      // room above lets taps through to the views under it.
      final change = on['onChange'];
      return _Pinned(0, 0, 0, 0, _Sheet(
        open: a['open'] is bool ? a['open'] as bool : null,
        peek: _num(a['peek']) ?? 96,
        height: _num(a['height']),
        onChange: change == null ? null : (bool v) => change(v),
        label: a['description'] is String ? a['description'] as String : 'Sheet',
        radius: _num(a['radius']) ?? 16,
        handleColor: _color(a['handleColor']),
        handleSize: _pair(a['handleSize']) ?? const (36.0, 4.0),
        child: _common(Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: _spaced(children, _num(a['spacing']) ?? 8, true)), {...a, 'height': null, 'radius': null, 'description': null, 'spacing': null, 'padding': a['padding'] ?? '0 16 16'}),
      ));
    case 'Card':
      final click = on['onClick'];
      final body = Padding(padding: const EdgeInsets.all(12), child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: children));
      // A card that answers a click is a button for screen readers (and
      // the keyboard: Enter or Space, as InkWell has it).
      // Its colour, corners, shadow and colours under the mouse are the
      // card's own (not a box behind it); a gradient or dots go behind a
      // see-through card.
      final painted = _Paint.of(a['background']);
      final behind = painted.gradient != null || painted.dots != null;
      w = _CardView(a: a, click: click, body: body, behind: behind);
      if (click != null) w = _ringed(w, a, _num(a['radius']) ?? 12);
      final rest = {...a}..remove('hoverBackground')..remove('pressedBackground')..remove('hoverColor')..remove('radius');
      if (!behind) rest.remove('background');
      if (a['shadow'] is num || a['shadow'] == 'none') rest.remove('shadow');
      w = _common(w, rest, on['onAppear']);
      return w;
    case 'Screen':
      // The screen's rows, with a list's rows among them, are built as they
      // scroll into view.
      final rows = [for (final c in children) ...(c is _Rows ? c.rows : [c])];
      // Its padding is its views' (16 by default), not around its bar;
      // showTitle: false names the app without a bar.
      return _Screen(
        title: a['showTitle'] == false ? null : a['title'] as String?,
        child: _common(
          ListView.builder(padding: _sides(a['padding']) ?? const EdgeInsets.all(16), itemCount: rows.length, itemBuilder: (_, i) => rows[i]),
          {...a}..remove('padding'),
          on['onAppear'],
        ),
      );
    default:
      w = Text('<$name>');
  }
  if (name == 'Link' || name == 'TextField') w = _ringed(w, a, name == 'TextField' ? (_themeRadius() ?? 4) : 4);
  w = _common(w, a, on['onAppear']);
  final wide = const {'TextField', 'Checkbox', 'Switch', 'Slider'}.contains(name) || (name == 'Stack' && children.any((c) => c is _Pinned && c.child is _Sheet));
  return wide && w is! _Grow && w is! _Pinned ? _Wide(w) : w;
}

/// A Sheet's panel: `peek` tall at the bottom, opened (a tap on its handle,
/// or a drag) to `height`, or 85% of the room; its views scroll inside it.
class _Sheet extends StatefulWidget {
  final bool? open;
  final double peek;
  final double? height;
  final void Function(bool)? onChange;
  final Widget child;
  final String label;
  final double radius;
  final Color? handleColor;
  final (double, double) handleSize;
  const _Sheet({this.open, required this.peek, this.height, this.onChange, required this.child, this.label = 'Sheet', this.radius = 16, this.handleColor, this.handleSize = (36, 4)});
  @override
  State<_Sheet> createState() => _SheetState();
}

class _SheetState extends State<_Sheet> {
  late bool _open = widget.open ?? false;
  double? _dragged;

  @override
  void didUpdateWidget(_Sheet old) {
    super.didUpdateWidget(old);
    if (widget.open != null && widget.open != _open) _open = widget.open!;
  }

  void _set(bool open) {
    setState(() {
      _open = open;
      _dragged = null;
    });
    widget.onChange?.call(open);
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(builder: (context, box) {
        final room = box.hasBoundedHeight ? box.maxHeight : MediaQuery.of(context).size.height;
        final full = math.max(widget.peek, widget.height ?? room * 0.85);
        final h = (_dragged ?? (_open ? full : widget.peek)).clamp(widget.peek, full);
        final surface = _role('surface') ?? Theme.of(context).colorScheme.surface;
        final handle = Semantics(
          button: true,
          expanded: _open,
          label: widget.label,
          onTap: () => _set(!_open),
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => _set(!_open),
            onVerticalDragUpdate: (d) => setState(() => _dragged = ((_dragged ?? h) - d.delta.dy).clamp(widget.peek, full)),
            onVerticalDragEnd: (d) {
              final speed = -(d.primaryVelocity ?? 0);
              _set(speed.abs() > 500 ? speed > 0 : (_dragged ?? h) > (widget.peek + full) / 2);
            },
            child: SizedBox(
              height: 24,
              child: Center(
                child: Container(width: widget.handleSize.$1, height: widget.handleSize.$2, decoration: BoxDecoration(color: widget.handleColor ?? (_role('text') ?? const Color(0xFF1C1B1F)).withValues(alpha: 0.25), borderRadius: BorderRadius.circular(widget.handleSize.$2 / 2))),
              ),
            ),
          ),
        );
        return Align(
          alignment: Alignment.bottomCenter,
          child: AnimatedContainer(
            duration: _dragged == null ? const Duration(milliseconds: 250) : Duration.zero,
            curve: Curves.easeOutCubic,
            height: h,
            width: double.infinity,
            decoration: BoxDecoration(
              color: surface,
              borderRadius: BorderRadius.vertical(top: Radius.circular(widget.radius)),
              boxShadow: const [BoxShadow(color: Color(0x1F000000), blurRadius: 24, offset: Offset(0, -4))],
            ),
            clipBehavior: Clip.antiAlias,
            child: Column(children: [handle, Expanded(child: SingleChildScrollView(child: widget.child))]),
          ),
        );
      });
}

/// A view that takes the width it's given; inside a `Row` it shares the free width.
class _Wide extends StatelessWidget {
  final Widget child;
  const _Wide(this.child);

  @override
  Widget build(BuildContext context) => child;
}

List<Widget> _spaced(List<Widget> children, double spacing, bool vertical) {
  if (spacing == 0 || children.length < 2) return children;
  final out = <Widget>[];
  for (var i = 0; i < children.length; i++) {
    if (i > 0) out.add(SizedBox(width: vertical ? 0 : spacing, height: vertical ? spacing : 0));
    out.add(children[i]);
  }
  return out;
}

/// A list's rows. Given a height (or filling a screen) only the rows on
/// screen are laid out; with no limit (inside a column) every row is.
class _Rows extends StatelessWidget {
  final List<Widget> rows;
  const _Rows(this.rows);

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(builder: (context, size) {
      final bounded = size.hasBoundedHeight;
      return ListView.builder(shrinkWrap: !bounded, itemCount: rows.length, itemBuilder: (_, i) => rows[i]);
    });
  }
}

class _Screen extends StatelessWidget with _ScreenMarker {
  final String? title;
  final Widget child;
  const _Screen({required this.title, required this.child});

  @override
  Widget build(BuildContext context) {
    return Scaffold(appBar: title == null ? null : AppBar(title: Text(title!)), body: SafeArea(child: child));
  }
}

/// A text field keeps its own cursor while the state it is bound to changes.
class _TextFieldView extends StatefulWidget {
  final String value;
  final String? placeholder;
  final void Function(dynamic)? onChanged;
  final void Function(String)? onSubmitted;
  final TextStyle? style;
  final TextInputType? keyboard;
  final int? maxLength;
  final List<String>? autofill;
  final bool secure;
  const _TextFieldView({this.secure = false, required this.value, this.placeholder, this.onChanged, this.onSubmitted, this.style, this.keyboard, this.maxLength, this.autofill});

  @override
  State<_TextFieldView> createState() => _TextFieldViewState();
}

class _TextFieldViewState extends State<_TextFieldView> {
  late final TextEditingController _c = TextEditingController(text: widget.value);

  @override
  void didUpdateWidget(_TextFieldView old) {
    super.didUpdateWidget(old);
    if (widget.value != _c.text) _c.text = widget.value;
  }

  @override
  void dispose() {
    _c.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return TextField(
      style: widget.style,
      keyboardType: widget.keyboard,
      controller: _c,
      maxLength: widget.maxLength,
      autofillHints: widget.autofill,
      obscureText: widget.secure,
      // (A maximum without the counter under the field, as on the web.)
      decoration: InputDecoration(hintText: widget.placeholder, border: const OutlineInputBorder(), counterText: ''),
      onChanged: widget.onChanged,
      onSubmitted: widget.onSubmitted,
    );
  }
}

// ---------- lazy components ----------
// A component the app may not show at first is in a deferred library (the
// compiler puts it there): Flutter web loads it as a file of its own. It's
// drawn once the library is in: the first time it shows, or before, since
// the app loads them all soon after it starts.

final Map<Future<void> Function(), Future<void>> _loading = {};
final Set<Future<void> Function()> _loaded = {};

Future<void> _loadLazy(Future<void> Function() load) =>
    _loading.putIfAbsent(load, () => load().then((_) => _loaded.add(load)));

/// Loads the lazy libraries after the first frame.
void loadSoon(List<Future<void> Function()> loads) {
  WidgetsBinding.instance.addPostFrameCallback((_) {
    for (final l in loads) {
      _loadLazy(l);
    }
  });
}

class Lazy extends StatefulWidget {
  final Future<void> Function() load;
  final Widget Function() build;
  const Lazy(this.load, this.build, {super.key});
  @override
  State<Lazy> createState() => _LazyState();
}

class _LazyState extends State<Lazy> {
  @override
  void initState() {
    super.initState();
    if (!_loaded.contains(widget.load)) {
      _loadLazy(widget.load).then((_) {
        if (mounted) setState(() {});
      });
    }
  }

  @override
  Widget build(BuildContext context) =>
      _loaded.contains(widget.load) ? widget.build() : const SizedBox.shrink();
}

/// A Button's variant the theme doesn't name still has its colour.
Color? _variantColour(String v) => const {'danger': Color(0xFFB42318), 'success': Color(0xFF15803D), 'warning': Color(0xFFB45309)}[v];
