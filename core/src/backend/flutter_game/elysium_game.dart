// Sound for Elysium games on phones and desktops (decision 28): the app's
// `game.tone` sends here, and the platform code plays a square wave.
import 'package:flutter/services.dart';

const _channel = MethodChannel('elysium/game');

/// Play a square wave of [freq] Hz for [secs] seconds. Where there's no
/// platform code (a widget test, an unsupported desktop) it plays nothing.
void tone(double freq, double secs, double volume) {
  _channel.invokeMethod<void>('tone', {'freq': freq, 'secs': secs, 'volume': volume}).catchError((Object _) {});
}
