import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:name_entry/main.dart' as app;
import 'package:name_entry/elysium_ui.dart' as ui;

const frame = Duration(microseconds: 16667);

Future<void> frames(WidgetTester tester) async {
  await tester.pump(frame);
  await tester.pump(frame);
}

Matcher says(String text) => anyElement(startsWith('text "$text"'));

void main() {
  testWidgets("on a phone, a game menu's TextField takes the keyboard's text", (tester) async {
    tester.view.physicalSize = const Size(320, 160);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    app.main();
    await frames(tester);
    await tester.tapAt(const Offset(150, 70));
    await frames(tester);
    expect(tester.testTextInput.isVisible, isTrue, reason: 'a tap on the field shows the keyboard');
    // The keyboard's word (it holds one space before what's typed).
    tester.testTextInput.updateEditingValue(const TextEditingValue(text: ' Ann', selection: TextSelection.collapsed(offset: 4)));
    await frames(tester);
    expect(ui.gameDrawn, says('Hello, Ann'));
    // A Backspace takes the space away: a letter goes.
    tester.testTextInput.updateEditingValue(const TextEditingValue(text: '', selection: TextSelection.collapsed(offset: 0)));
    await frames(tester);
    expect(ui.gameDrawn, says('Hello, An'));
    // A paste through the keyboard, as one line.
    tester.testTextInput.updateEditingValue(const TextEditingValue(text: ' n Lee\nSmith', selection: TextSelection.collapsed(offset: 12)));
    await frames(tester);
    expect(ui.gameDrawn, says('Hello, Ann Lee Smith'));
    await tester.tapAt(const Offset(300, 150));
    await frames(tester);
    expect(tester.testTextInput.isVisible, isFalse, reason: 'a tap elsewhere hides the keyboard');
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets("on a computer, Ctrl+V pastes into a game menu's TextField", (tester) async {
    tester.view.physicalSize = const Size(320, 160);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    // (Tests are on Android unless told otherwise.)
    debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async => call.method == 'Clipboard.getData' ? <String, dynamic>{'text': 'Lee\nSmith'} : null);
    app.main();
    await frames(tester);
    await tester.tapAt(const Offset(150, 70));
    await frames(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await frames(tester);
    expect(ui.gameDrawn, says('Hello, aLee Smith'), reason: 'the paste goes in, and the V of Ctrl+V is no letter');
    expect(tester.testTextInput.isVisible, isFalse, reason: "a computer's keyboard needs no keyboard on the screen");
    debugDefaultTargetPlatformOverride = null;
  });
}
