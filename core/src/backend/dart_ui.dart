// ==== Elysium views for Flutter ====
// Every Elysium view is `view(name, named values, values, children, events)`.
// The Elysium checker has already checked each one, so this file only has to
// draw it.
// ignore_for_file: non_constant_identifier_names
library;

import 'package:flutter/foundation.dart' show kDebugMode;
import 'package:material_ui/material_ui.dart';

import 'elysium_rt.dart' as ely;

/// Run the program's setup, then show the root component.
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
  ely.runMain(setup);
  runApp(ElysiumApp(home: root == null ? const SizedBox.shrink() : root()));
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
}

class Change {
  final String label;
  final Recorded owner;
  final Map<String, dynamic> before;
  Map<String, dynamic> after;
  final bool typing;
  Change(this.label, this.owner, this.before, this.after, this.typing);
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

class ElysiumApp extends StatelessWidget {
  final Widget home;
  const ElysiumApp({super.key, required this.home});

  @override
  Widget build(BuildContext context) {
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
      theme: ThemeData(colorSchemeSeed: const Color(0xFF3366FF), useMaterial3: true),
      // A root `Screen` brings its own scaffold; anything else gets one.
      home: home is _ScreenMarker ? home : Scaffold(body: SafeArea(child: home)),
    );
  }
}

mixin _ScreenMarker on Widget {}

double? _num(dynamic v) => v is num ? v.toDouble() : null;

Color? _color(dynamic v) {
  if (v is! String) return null;
  const names = {
    'red': Colors.red, 'green': Colors.green, 'blue': Colors.blue, 'black': Colors.black, 'white': Colors.white,
    'grey': Colors.grey, 'gray': Colors.grey, 'orange': Colors.orange, 'yellow': Colors.yellow,
    'purple': Colors.purple, 'pink': Colors.pink, 'teal': Colors.teal, 'transparent': Colors.transparent,
  };
  final n = names[v.toLowerCase()];
  if (n != null) return n;
  var hex = v.replaceFirst('#', '');
  if (hex.length == 6) hex = 'FF$hex';
  final i = int.tryParse(hex, radix: 16);
  return i == null ? null : Color(i);
}

/// `padding`, `width`, `height`, `background`: what every view takes.
Widget _common(Widget w, Map<String, dynamic> a) {
  final bg = _color(a['background']);
  final pad = _num(a['padding']);
  if (pad != null || bg != null) {
    w = Container(padding: pad == null ? null : EdgeInsets.all(pad), color: bg, child: w);
  }
  final width = _num(a['width']), height = _num(a['height']);
  if (width != null || height != null) w = SizedBox(width: width, height: height, child: w);
  return w;
}

Widget view(String name, Map<String, dynamic> a, List<dynamic> values, List<Widget> children, Map<String, Function> on) {
  final color = _color(a['color']);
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

  Widget w;
  switch (name) {
    case 'Text':
      w = Text(
        values.map((v) => ely.show(v)).join(),
        style: TextStyle(
          fontSize: _num(a['size']),
          fontWeight: a['bold'] == true ? FontWeight.bold : null,
          color: color,
        ),
      );
    case 'Button':
      final click = on['onClick'];
      w = FilledButton(
        onPressed: a['enabled'] == false || click == null ? null : () => click(),
        child: Text(ely.show(a['label'] ?? first() ?? '')),
      );
    case 'TextField':
      w = _TextFieldView(
        value: '${a['value'] ?? ''}',
        placeholder: a['placeholder'] as String?,
        onChanged: changed('onChange'),
        onSubmitted: on['onSubmit'] == null ? null : (v) => on['onSubmit']!(v),
      );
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
    case 'Image':
      final src = '${a['src'] ?? first() ?? ''}';
      w = src.startsWith('http') ? Image.network(src) : Image.asset(src);
    case 'Spacer':
      final size = _num(a['size']);
      w = size == null ? const Spacer() : SizedBox(width: size, height: size);
    case 'Column':
      w = Column(crossAxisAlignment: CrossAxisAlignment.start, mainAxisSize: MainAxisSize.min, children: _spaced(children, spacing, true));
    case 'Row':
      // Inputs that fill space (a text field, a checkbox line) share the row's free width.
      final wide = children.any((c) => c is _Wide);
      final shared = [for (final c in children) c is _Wide ? Expanded(child: c) : c];
      w = Row(mainAxisSize: wide ? MainAxisSize.max : MainAxisSize.min, children: _spaced(shared, spacing, false));
    case 'Stack':
      w = Stack(children: children);
    case 'ScrollView':
      w = SingleChildScrollView(child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: children));
    case 'ListView':
      w = ListView(shrinkWrap: true, children: _spaced(children, spacing, true));
    case 'Card':
      final click = on['onClick'];
      final body = Padding(padding: const EdgeInsets.all(12), child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: children));
      w = Card(child: click == null ? body : InkWell(onTap: () => click(), child: body));
    case 'Screen':
      return _Screen(title: a['title'] as String?, child: _common(ListView(padding: const EdgeInsets.all(16), children: children), a));
    default:
      w = Text('<$name>');
  }
  w = _common(w, a);
  return const {'TextField', 'Checkbox', 'Switch', 'Slider'}.contains(name) ? _Wide(w) : w;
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
  const _TextFieldView({required this.value, this.placeholder, this.onChanged, this.onSubmitted});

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
      controller: _c,
      decoration: InputDecoration(hintText: widget.placeholder, border: const OutlineInputBorder()),
      onChanged: widget.onChanged,
      onSubmitted: widget.onSubmitted,
    );
  }
}
