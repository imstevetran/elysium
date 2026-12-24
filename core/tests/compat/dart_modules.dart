import 'dart:convert';
import 'elysium_rt.dart' as ely;

void main() {
  print(jsonEncode(ely.modules.map((k, v) => MapEntry(k, v.keys.toList()..sort()))));
}
