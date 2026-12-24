// Storage for a Flutter app: shared_preferences (localStorage on the web,
// UserDefaults on iOS and macOS, SharedPreferences on Android). Read once
// before the app starts, so `storage.get` answers at once.
import 'package:flutter/widgets.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'elysium_rt.dart' as ely;

const _prefix = 'elysium:';

Future<void> useAppStorage() async {
  WidgetsFlutterBinding.ensureInitialized();
  final prefs = await SharedPreferences.getInstance();
  ely.storageLoad = () => {
        for (final k in prefs.getKeys())
          if (k.startsWith(_prefix) && prefs.get(k) is String) k.substring(_prefix.length): prefs.getString(k)!,
      };
  ely.storagePut = (key, value, all) {
    if (value == null) {
      prefs.remove('$_prefix$key');
    } else {
      prefs.setString('$_prefix$key', value);
    }
  };
}
