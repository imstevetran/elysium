package dev.elysium.elysium_game

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import kotlin.concurrent.thread
import kotlin.math.max
import kotlin.math.min

/** Sound for Elysium games: `tone` plays a square wave, faded over 5 ms. */
class ElysiumGamePlugin : FlutterPlugin, MethodChannel.MethodCallHandler {
    private var channel: MethodChannel? = null

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        channel = MethodChannel(binding.binaryMessenger, "elysium/game").also { it.setMethodCallHandler(this) }
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        channel?.setMethodCallHandler(null)
        channel = null
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        if (call.method != "tone") {
            result.notImplemented()
            return
        }
        val freq = call.argument<Number>("freq")?.toDouble() ?: 440.0
        val secs = call.argument<Number>("secs")?.toDouble() ?: 0.1
        val volume = call.argument<Number>("volume")?.toDouble() ?: 0.3
        thread { play(freq, secs, volume) }
        result.success(null)
    }

    private fun play(freq: Double, secs: Double, volume: Double) {
        val rate = 44100
        val n = max(1, (secs * rate).toInt())
        val fade = rate * 0.005
        val pcm = ShortArray(n) { i ->
            val env = min(1.0, min(i / fade, (n - i) / fade))
            val phase = (i * freq / rate) % 1.0
            ((if (phase < 0.5) 1.0 else -1.0) * volume * 0.5 * env * 32767).toInt().toShort()
        }
        val track = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_GAME)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build()
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setSampleRate(rate)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                    .build()
            )
            .setTransferMode(AudioTrack.MODE_STATIC)
            .setBufferSizeInBytes(n * 2)
            .build()
        track.write(pcm, 0, n)
        track.play()
        Thread.sleep((secs * 1000).toLong() + 50)
        track.release()
    }
}
