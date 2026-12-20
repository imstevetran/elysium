package dev.elysium.elysium_game

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import kotlin.concurrent.thread

/** Sound for Elysium games: `load` keeps a sound's samples under an id,
 *  `play` plays it once. The Dart side makes the samples (tones and WAV
 *  files), so every platform plays the same ones. */
class ElysiumGamePlugin : FlutterPlugin, MethodChannel.MethodCallHandler {
    private var channel: MethodChannel? = null
    private val clips = HashMap<String, Pair<FloatArray, Int>>()

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        channel = MethodChannel(binding.binaryMessenger, "elysium/game").also { it.setMethodCallHandler(this) }
    }

    override fun onDetachedFromEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        channel?.setMethodCallHandler(null)
        channel = null
    }

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "load" -> {
                val id = call.argument<String>("id") ?: return result.error("args", "no id", null)
                val samples = call.argument<FloatArray>("samples") ?: FloatArray(0)
                val rate = call.argument<Number>("rate")?.toInt() ?: 48000
                clips[id] = Pair(samples, rate)
                result.success(null)
            }
            "play" -> {
                val clip = clips[call.argument<String>("id")]
                val volume = call.argument<Number>("volume")?.toFloat() ?: 1f
                if (clip != null && clip.first.isNotEmpty()) thread { play(clip.first, clip.second, volume) }
                result.success(null)
            }
            else -> result.notImplemented()
        }
    }

    private fun play(samples: FloatArray, rate: Int, volume: Float) {
        val track = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_GAME)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build()
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_FLOAT)
                    .setSampleRate(rate)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                    .build()
            )
            .setTransferMode(AudioTrack.MODE_STATIC)
            .setBufferSizeInBytes(samples.size * 4)
            .build()
        track.write(samples, 0, samples.size, AudioTrack.WRITE_BLOCKING)
        track.setVolume(volume)
        track.play()
        Thread.sleep(samples.size * 1000L / rate + 50)
        track.release()
    }
}
