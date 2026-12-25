import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:theme/main.dart';
import 'package:theme/elysium_ui.dart' as ui;

void main() {
  testWidgets('a theme gives the app its colours, font and corners', (tester) async {
    ui.theme(theme_light(), theme_dark());
    await tester.pumpWidget(ui.ElysiumApp(home: Settings()));
    final theme = Theme.of(tester.element(find.text('Save')));
    expect(theme.colorScheme.primary, const Color(0xFF1F3A5F));
    expect(theme.colorScheme.error, const Color(0xFFB42318));
    expect(theme.scaffoldBackgroundColor, const Color(0xFFF6F1E7));
    expect(theme.textTheme.bodyMedium?.fontFamily, 'Georgia');
    // variant="danger": the button's own colour is the role's.
    final delete = tester.widget<FilledButton>(find.ancestor(of: find.text('Delete'), matching: find.byType(FilledButton)));
    expect(delete.style?.backgroundColor?.resolve({}), const Color(0xFFB42318));
    // A colour that names a role: background="surface", color="muted".
    final muted = tester.widget<RichText>(find.descendant(of: find.textContaining('Saved'), matching: find.byType(RichText)));
    expect(muted.text.style?.color, const Color(0xFF78716C));
    await tester.tap(find.text('Save'));
    await tester.pump();
    expect(find.text('Saved 1 times'), findsOneWidget);
  });
}
