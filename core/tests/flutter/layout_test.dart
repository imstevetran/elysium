import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:layout/main.dart' as app;

void main() {
  testWidgets('views go where align, justify, grow, wrap, Grid and pins say', (tester) async {
    tester.view.physicalSize = const Size(700, 1200);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    app.main();
    await tester.pump();
    Rect at(String t) => tester.getRect(find.text(t).first);
    void near(double a, double b, String what) => expect((a - b).abs() <= 1.5, isTrue, reason: '$what: $a vs $b');

    // justify="between": the last at the end of the padded row.
    final head = tester.getRect(find.ancestor(of: find.text('2,160 sq ft'), matching: find.byType(Row)).first);
    near(at('2,160 sq ft').right, head.right, 'justify between');
    // grow 1 and 2: the room left over, one to two.
    final bars = find.descendant(of: find.ancestor(of: find.text('Search'), matching: find.byType(Row)).first, matching: find.byType(Expanded));
    near(tester.getSize(bars.at(1)).width, 2 * tester.getSize(bars.at(0)).width, 'grow 2 vs 1');
    // wrap: a second line inside 260.
    expect(at('Porch').top > at('Kitchen').top, isTrue, reason: 'wrap');
    // Grid: the fourth cell under the first, equal columns.
    final grid = find.text('Bath').last, first = find.text('Kitchen').last;
    near(tester.getRect(grid).left, tester.getRect(first).left, 'a Grid row');
    // Pins: 16 from the top left of the Stack, 12 from its bottom right.
    final stack = tester.getRect(find.ancestor(of: find.text('Saved'), matching: find.byType(Stack)).first);
    final card = tester.getRect(find.ancestor(of: find.text('3 bed · 2 bath'), matching: find.byType(Positioned)).first);
    near(card.left, stack.left + 16, 'left');
    near(card.top, stack.top + 16, 'top');
    expect(card.width < stack.width / 2, isTrue, reason: 'a pinned Row is as wide as it needs');
    final saved = tester.getRect(find.ancestor(of: find.text('Saved'), matching: find.byType(Positioned)).first);
    near(saved.right, stack.right - 12, 'right');
    near(saved.bottom, stack.bottom - 12, 'bottom');
    // justify and align centre in 80 points.
    final mid = at('In the middle');
    final box = tester.getRect(find.ancestor(of: find.text('In the middle'), matching: find.byType(Column)).first);
    near(mid.center.dy, box.center.dy, 'justify center');
    near(mid.center.dx, box.center.dx, 'align center');
  });
}
