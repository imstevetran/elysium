import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:kept_note/main.dart';
import 'package:kept_note/elysium_storage.dart';
import 'package:kept_note/elysium_ui.dart' as ui;

void main() {
  testWidgets('keeps the note in shared_preferences', (tester) async {
    SharedPreferences.setMockInitialValues({'elysium:note': 'Paint the hall'});
    await useAppStorage();
    await tester.pumpWidget(ui.ElysiumApp(home: KeptNote()));
    expect(find.text('Kept: Paint the hall'), findsOneWidget);
    await tester.tap(find.text('Forget'));
    await tester.pump();
    expect(find.text('Nothing kept yet'), findsOneWidget);
    final prefs = await SharedPreferences.getInstance();
    expect(prefs.getString('elysium:note'), isNull);
  });
}
