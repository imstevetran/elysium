package dev.elysium.elysium_game

import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import java.io.File
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import io.flutter.embedding.engine.plugins.FlutterPlugin
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import kotlin.concurrent.thread

/** Sound for Elysium games: `load` keeps a sound's samples under an id,
 *  `play` plays it once. The Dart side makes the samples (tones and WAV
 *  files), so every platform plays the same ones. Also `share` {name,
 *  bytes}: the share sheet with that file, and `copyPicture` {bytes}: a PNG
 *  on the clipboard (both through [ElysiumFiles]). */
class ElysiumGamePlugin : FlutterPlugin, MethodChannel.MethodCallHandler {
    private var channel: MethodChannel? = null
    private var context: Context? = null
    private val clips = HashMap<String, Pair<FloatArray, Int>>()

    override fun onAttachedToEngine(binding: FlutterPlugin.FlutterPluginBinding) {
        context = binding.applicationContext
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
            "share" -> {
                val ctx = context
                val name = call.argument<String>("name") ?: "file"
                val bytes = call.argument<ByteArray>("bytes")
                if (ctx != null && bytes != null) {
                    val uri = ElysiumFiles.keep(ctx, name, bytes)
                    val send = Intent(Intent.ACTION_SEND).apply {
                        type = ElysiumFiles.typeOf(name)
                        putExtra(Intent.EXTRA_STREAM, uri)
                        clipData = ClipData.newRawUri(name, uri)
                        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    }
                    ctx.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION))
                }
                result.success(null)
            }
            "copyPicture" -> {
                val ctx = context
                val bytes = call.argument<ByteArray>("bytes")
                if (ctx == null || bytes == null) return result.success(false)
                val uri = ElysiumFiles.keep(ctx, "picture.png", bytes)
                val board = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
                board.setPrimaryClip(ClipData.newUri(ctx.contentResolver, "picture", uri))
                result.success(true)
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

/** The files the app hands to other apps (a shared file, a copied picture),
 *  kept in its cache folder and read through content:// addresses. Its own
 *  small provider, so the plugin needs no AndroidX library. */
class ElysiumFiles : ContentProvider() {
    companion object {
        private fun folder(ctx: Context) = File(ctx.cacheDir, "elysium-shared").also { it.mkdirs() }

        fun authority(ctx: Context) = ctx.packageName + ".elysium.files"

        /** Keep the bytes under name (a plain name) and give its address. */
        fun keep(ctx: Context, name: String, bytes: ByteArray): Uri {
            val plain = File(name).name.ifEmpty { "file" }
            File(folder(ctx), plain).writeBytes(bytes)
            return Uri.Builder().scheme("content").authority(authority(ctx)).appendPath(plain).build()
        }

        fun typeOf(name: String): String =
            MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase()) ?: "application/octet-stream"
    }

    private fun fileOf(uri: Uri): File? {
        val ctx = context ?: return null
        val name = uri.lastPathSegment ?: return null
        val f = File(folder(ctx), File(name).name)
        return if (f.isFile) f else null
    }

    override fun onCreate() = true

    override fun getType(uri: Uri): String = typeOf(uri.lastPathSegment ?: "")

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor? =
        fileOf(uri)?.let { ParcelFileDescriptor.open(it, ParcelFileDescriptor.MODE_READ_ONLY) }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?): Cursor? {
        val f = fileOf(uri) ?: return null
        val cols = projection ?: arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        return MatrixCursor(cols, 1).apply {
            addRow(cols.map { if (it == OpenableColumns.SIZE) f.length() else if (it == OpenableColumns.DISPLAY_NAME) f.name else null })
        }
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = null

    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0

    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?) = 0
}
