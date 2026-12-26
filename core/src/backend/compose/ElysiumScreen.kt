// Elysium's Jetpack Compose host (decision 33). The app's components run
// in its native core (Rust, loaded as libelysium_app.so); this draws what
// they show with Compose's own widgets and sends what the user does back.
// The same file serves every app.

package dev.elysium.screen

import android.graphics.BitmapFactory
import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.Build
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.window.layout.FoldingFeature
import androidx.window.layout.WindowInfoTracker
import androidx.window.layout.WindowLayoutInfo
import android.os.Bundle
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.border
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.dropShadow
import androidx.compose.ui.draw.innerShadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.ShaderBrush
import androidx.compose.ui.graphics.Shader
import androidx.compose.ui.graphics.LinearGradientShader
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.platform.LocalUriHandler
import androidx.activity.compose.BackHandler
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.scaleIn
import androidx.compose.animation.slideInVertically
import androidx.compose.ui.input.pointer.PointerIcon
import androidx.compose.ui.input.pointer.pointerHoverIcon
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LocalRippleConfiguration
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import org.json.JSONArray
import org.json.JSONObject

/** The app's core: the C functions of the native screen, through JNI. */
/** The app, for the clipboard and the share sheet (set as it starts). */
var appContext: Context? = null

/** Do what the core asked (share.file, clipboard): the share sheet with a
 *  file (its name and bytes in base64), or text or a PNG on the clipboard. */
fun perform(e: JSONObject) {
    val ctx = appContext ?: return
    val board = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
    if (e.has("copy")) board.setPrimaryClip(android.content.ClipData.newPlainText("text", e.getString("copy")))
    if (e.has("copyPicture")) {
        val uri = ElysiumFiles.keep(ctx, "picture.png", android.util.Base64.decode(e.getString("copyPicture"), android.util.Base64.DEFAULT))
        board.setPrimaryClip(android.content.ClipData.newUri(ctx.contentResolver, "picture", uri))
    }
    if (e.has("share")) {
        val name = e.getString("share")
        val uri = ElysiumFiles.keep(ctx, name, android.util.Base64.decode(e.optString("bytes"), android.util.Base64.DEFAULT))
        val send = android.content.Intent(android.content.Intent.ACTION_SEND).apply {
            type = ElysiumFiles.typeOf(name)
            putExtra(android.content.Intent.EXTRA_STREAM, uri)
            clipData = android.content.ClipData.newRawUri(name, uri)
            addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        ctx.startActivity(android.content.Intent.createChooser(send, null).addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK or android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION))
    }
}

/** The files the app hands to other apps (a shared file, a copied picture),
 *  kept in its cache folder and read through content:// addresses. */
class ElysiumFiles : android.content.ContentProvider() {
    companion object {
        private fun folder(ctx: Context) = java.io.File(ctx.cacheDir, "elysium-shared").also { it.mkdirs() }

        /** Keep the bytes under name (a plain name) and give its address. */
        fun keep(ctx: Context, name: String, bytes: ByteArray): android.net.Uri {
            val plain = java.io.File(name).name.ifEmpty { "file" }
            java.io.File(folder(ctx), plain).writeBytes(bytes)
            return android.net.Uri.Builder().scheme("content").authority(ctx.packageName + ".elysium.files").appendPath(plain).build()
        }

        fun typeOf(name: String): String =
            android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase()) ?: "application/octet-stream"
    }

    private fun fileOf(uri: android.net.Uri): java.io.File? {
        val ctx = context ?: return null
        val f = java.io.File(folder(ctx), java.io.File(uri.lastPathSegment ?: return null).name)
        return if (f.isFile) f else null
    }

    override fun onCreate() = true

    override fun getType(uri: android.net.Uri): String = typeOf(uri.lastPathSegment ?: "")

    override fun openFile(uri: android.net.Uri, mode: String): android.os.ParcelFileDescriptor? =
        fileOf(uri)?.let { android.os.ParcelFileDescriptor.open(it, android.os.ParcelFileDescriptor.MODE_READ_ONLY) }

    override fun query(uri: android.net.Uri, projection: Array<out String>?, selection: String?, selectionArgs: Array<out String>?, sortOrder: String?): android.database.Cursor? {
        val f = fileOf(uri) ?: return null
        val cols = projection ?: arrayOf(android.provider.OpenableColumns.DISPLAY_NAME, android.provider.OpenableColumns.SIZE)
        return android.database.MatrixCursor(cols, 1).apply {
            addRow(cols.map { if (it == android.provider.OpenableColumns.SIZE) f.length() else if (it == android.provider.OpenableColumns.DISPLAY_NAME) f.name else null })
        }
    }

    override fun insert(uri: android.net.Uri, values: android.content.ContentValues?): android.net.Uri? = null

    override fun delete(uri: android.net.Uri, selection: String?, selectionArgs: Array<out String>?) = 0

    override fun update(uri: android.net.Uri, values: android.content.ContentValues?, selection: String?, selectionArgs: Array<out String>?) = 0
}

object Core {
    init {
        System.loadLibrary("elysium_app")
    }

    @JvmStatic external fun start(): String

    @JvmStatic external fun event(id: Int, event: String, value: String): String
}

/** One view the core shows. */
class Node(json: JSONObject) {
    val id: Int = json.getInt("id")
    val key: String = json.getString("key")
    val type: String = json.getString("type")
    val args: JSONObject = json.getJSONObject("args")
    val values: List<String> = json.getJSONArray("values").let { a -> List(a.length()) { a.getString(it) } }
    val events: List<String> = json.getJSONArray("events").let { a -> List(a.length()) { a.getString(it) } }
    val children: List<Node> = json.getJSONArray("children").let { a -> List(a.length()) { Node(a.getJSONObject(it)) } }

    fun text(name: String): String? = if (args.has(name) && !args.isNull(name)) args.get(name).let { v ->
        if (v is Number && v.toDouble() == Math.rint(v.toDouble())) v.toLong().toString() else v.toString()
    } else null
    fun number(name: String): Double? = (args.opt(name) as? Number)?.toDouble()
    fun bool(name: String): Boolean? = args.opt(name) as? Boolean
    val shown: String get() = values.joinToString("")
}

/** The screen: the tree the core showed last. */
class Screen {
    var tree by mutableStateOf<Node?>(null)
    var error by mutableStateOf<String?>(null)
    /** Time travel (a development build): (at, of, label) of the change showing. */
    var history by mutableStateOf<Triple<Int, Int, String>?>(null)

    fun start() = take(Core.start())

    /** `$back`, `$forward`: step through the recorded changes. */
    fun travel(step: String) = take(Core.event(0, step, "null"))

    /** The window's shape in dp, for screen.width(), safeArea(),
     *  keyboardHeight() and fold(); sent when it changes. */
    private var sent = ""
    fun reshape(json: String) {
        if (json == sent) return
        sent = json
        take(Core.event(0, "\$size", json))
    }

    /** `value` is JSON: `null`, `true`, `"text"`, `0.5`. */
    fun send(node: Node, event: String, value: String = "null") {
        if (event in node.events) take(Core.event(node.id, event, value))
    }

    fun sendText(node: Node, event: String, text: String) = send(node, event, JSONObject.quote(text))

    /// Whether `nav` has a screen to go back to (the back gesture goes there).
    var canGoBack by mutableStateOf(false)

    /// nav.go("/pricing#plans"): the section to scroll to, until a view with
    /// that anchor has scrolled there (counted, so asking again scrolls again).
    var seek by mutableStateOf<Pair<String, Int>?>(null)
    private var seeks = 0

    /// The back gesture, while there's a screen to go back to.
    fun back() = take(Core.event(0, "\$navBack", "null"))

    private fun take(json: String) {
        val answer = JSONObject(json)
        canGoBack = answer.optBoolean("back", false)
        answer.optJSONObject("theme")?.let { appTheme = it }
        answer.optString("out").takeIf { it.isNotEmpty() }?.let { Log.i("elysium", it) }
        if (answer.has("tree")) {
            tree = Node(answer.getJSONObject("tree"))
            error = null
        }
        if (answer.has("error")) error = answer.getString("error")
        answer.optString("section").takeIf { it.isNotEmpty() }?.let { seek = it to ++seeks }
        answer.optJSONArray("effects")?.let { list -> for (i in 0 until list.length()) perform(list.getJSONObject(i)) }
        history = answer.optJSONObject("history")?.let { Triple(it.getInt("at"), it.getInt("of"), it.getString("label")) }
    }
}

private val named = mapOf(
    "red" to Color(0xFFE53935), "green" to Color(0xFF43A047), "blue" to Color(0xFF1E88E5), "black" to Color.Black,
    "white" to Color.White, "grey" to Color(0xFF9E9E9E), "gray" to Color(0xFF9E9E9E), "orange" to Color(0xFFFB8C00),
    "yellow" to Color(0xFFFDD835), "purple" to Color(0xFF8E24AA), "pink" to Color(0xFFD81B60), "teal" to Color(0xFF00897B),
    "transparent" to Color.Transparent,
)

/** `theme { ... }` and `theme dark { ... }`, from the core's first answer. */
var appTheme by mutableStateOf<JSONObject?>(null)

/** Whether the system is in dark mode (set as the app draws). */
var systemDark by mutableStateOf(false)

/** The theme's values for light or dark (dark falls back to light). */
private fun themeOf(dark: Boolean): JSONObject? {
    val t = appTheme ?: return null
    val light = t.optJSONObject("light")
    val d = t.optJSONObject("dark")
    if (!dark || d == null) return light
    val both = JSONObject(light?.toString() ?: "{}")
    d.keys().forEach { both.put(it, d.get(it)) }
    return both
}

/** A role's colour (`primary`, `danger`, ...) in the theme the system is in. */
fun role(name: String, dark: Boolean = systemDark): Color? =
    themeOf(dark)?.optString(name, "")?.takeIf { it.isNotEmpty() }?.let { plainColor(it) }

/** The theme's corners, and its font (a system family: "serif", "monospace"). */
/// focusRing="3 #2e7d32" (width, then colour) or "none"; else the theme's
/// focus colour (or primary) and focusWidth (2).
fun focusRingOf(own: String?): Pair<Double, Color>? {
    val t = own?.trim() ?: ""
    if (t == "none") return null
    var width = themeOf(systemDark)?.optDouble("focusWidth")?.takeIf { !it.isNaN() } ?: 2.0
    var c: Color? = null
    if (t.isNotEmpty()) {
        val parts = t.split(Regex("\\s+"))
        val n = parts[0].toDoubleOrNull()
        if (n != null) width = n
        c = color(if (n == null) parts[0] else parts.getOrNull(1))
    }
    if (width <= 0) return null
    return width to (c ?: role("focus") ?: role("primary") ?: Color(0xFF4F5B92))
}

fun themeRadius(): Double? = themeOf(false)?.optDouble("radius")?.takeIf { !it.isNaN() }
fun themeFont(): FontFamily? = familyNamed(themeOf(systemDark)?.optString("font", ""))
fun familyNamed(name: String?): FontFamily? = name?.takeIf { it.isNotEmpty() }?.let { n ->
    // "assets/fonts/Geist.ttf": a font file the app carries.
    if (isFontFile(n)) fontFiles.getOrPut(n) {
        appAssets?.let { a -> runCatching { FontFamily(android.graphics.Typeface.createFromAsset(a, n.removePrefix("assets/"))) }.getOrNull() }
    } else FontFamily(android.graphics.Typeface.create(n, android.graphics.Typeface.NORMAL))
}
/** A variable font file (it has an `fvar` table) at a weight, by its `wght`
 *  axis; nil for a font of one weight, which Compose makes bolder. */
fun variedFamily(name: String?, weight: Int): FontFamily? {
    val n = name?.takeIf { isFontFile(it) } ?: return null
    val a = appAssets ?: return null
    return variedFamilies.getOrPut("$n@$weight") {
        runCatching {
            val path = n.removePrefix("assets/")
            val head = a.open(path).use { it.readNBytes(12 + 16 * 64) }
            val buf = java.nio.ByteBuffer.wrap(head)
            val tables = buf.getShort(4).toInt() and 0xFFFF
            val variable = (0 until tables).any { i -> 12 + i * 16 + 4 <= head.size && buf.getInt(12 + i * 16) == 0x66766172 }
            if (!variable) null
            else FontFamily(android.graphics.Typeface.Builder(a, path).setFontVariationSettings("'wght' $weight").setWeight(weight.coerceIn(1, 1000)).build())
        }.getOrNull()
    }
}
val variedFamilies = mutableMapOf<String, FontFamily?>()

/** Whether a view, or one inside it, has this anchor. */
fun holdsAnchor(node: Node, name: String): Boolean = node.text("anchor") == name || node.children.any { holdsAnchor(it, name) }

/** padding as top, right, bottom, left: one number, or CSS's "12 20", "12 20 8", "12 20 8 4". */
fun sidesOf(v: String?): List<Float>? {
    val n = v?.trim()?.split(Regex("\\s+"))?.mapNotNull { it.removeSuffix("px").toFloatOrNull() } ?: return null
    return when (n.size) {
        1 -> listOf(n[0], n[0], n[0], n[0])
        2 -> listOf(n[0], n[1], n[0], n[1])
        3 -> listOf(n[0], n[1], n[2], n[1])
        4 -> n
        else -> null
    }
}

/** A Button's or a TextField's font: a variable file at its weight, or the family named. */
fun typeFamily(node: Node): FontFamily? {
    val f = node.text("font") ?: return null
    return node.number("weight")?.let { variedFamily(f, it.toInt()) } ?: fontFamilyOf(f)
}
fun isFontFile(n: String): Boolean = n.lowercase().let { it.endsWith(".ttf") || it.endsWith(".otf") }
val fontFiles = mutableMapOf<String, FontFamily?>()
var appAssets: android.content.res.AssetManager? = null
/**
 * A Text's text, or the Spans it holds: runs of one paragraph, each in its
 * own style (bolder, coloured, on a tint).
 */
fun spansOf(node: Node): androidx.compose.ui.text.AnnotatedString {
    val runs = node.children.filter { it.type == "Span" }
    if (runs.isEmpty()) return androidx.compose.ui.text.AnnotatedString(node.shown)
    return androidx.compose.ui.text.buildAnnotatedString {
        for (r in runs) {
            val style = androidx.compose.ui.text.SpanStyle(
                color = color(r.text("color")) ?: Color.Unspecified,
                fontSize = r.number("size")?.sp ?: androidx.compose.ui.unit.TextUnit.Unspecified,
                fontWeight = r.number("weight")?.let { FontWeight(it.toInt().coerceIn(1, 1000)) } ?: if (r.bool("bold") == true) FontWeight.Bold else null,
                fontStyle = if (r.bool("italic") == true) androidx.compose.ui.text.font.FontStyle.Italic else null,
                fontFamily = r.text("font")?.let { fontFamilyOf(it) },
                background = color(r.text("background")) ?: Color.Unspecified,
                textDecoration = if (r.bool("underline") == true) TextDecoration.Underline else null,
            )
            val at = pushStyle(style)
            // wrap: false keeps it on one line (spaces and hyphens that don't break).
            append(if (r.bool("wrap") == false) r.shown.replace(' ', '\u00A0').replace('-', '\u2011') else r.shown)
            pop(at)
        }
    }
}

/** font="heading" or "body": the theme's fonts; any other name is a family. */
fun fontFamilyOf(asked: String?): FontFamily? = when (asked) {
    null, "", "body" -> themeFont()
    "heading" -> familyNamed(themeOf(systemDark)?.optString("headingFont", "")) ?: themeFont()
    else -> familyNamed(asked)
}

/** Material's colours with the theme's roles over them. */
fun schemeOf(dark: Boolean): ColorScheme {
    val base = if (dark) darkColorScheme() else lightColorScheme()
    val c = { k: String -> role(k, dark) }
    return base.copy(
        primary = c("primary") ?: base.primary,
        onPrimary = c("onPrimary") ?: base.onPrimary,
        secondary = c("secondary") ?: base.secondary,
        error = c("danger") ?: base.error,
        background = c("background") ?: base.background,
        surface = c("background") ?: base.surface,
        surfaceVariant = c("surface") ?: base.surfaceVariant,
        onBackground = c("text") ?: base.onBackground,
        onSurface = c("text") ?: base.onSurface,
        outline = c("border") ?: base.outline,
    )
}

/** A grid of dots behind a view: their colour, how far apart and how big (dp), a colour under them. */
class Dots(val color: Color, val gap: Float, val size: Float, val under: Color?)

/** What a background paints: a colour, a gradient's brush, or dots. */
class ViewPaint(val color: Color?, val brush: Brush?, val dots: Dots?)

/** A call's arguments, split at the commas outside brackets. */
fun argsOf(t: String): List<String> {
    val out = mutableListOf<String>()
    var depth = 0
    val cur = StringBuilder()
    for (ch in t) {
        if (ch == '(') depth++
        if (ch == ')') depth--
        if (ch == ',' && depth == 0) { out.add(cur.toString().trim()); cur.clear() } else cur.append(ch)
    }
    if (cur.isNotBlank()) out.add(cur.toString().trim())
    return out
}

/** background="gradient(180, #f6f1e7, #efe7d6)" (its angle, as on the web:
 *  180 goes down, then its colours) or "dots(#d6cfc0, 16, 1.5)"; else a colour. */
fun paintOf(v: String?): ViewPaint {
    if (v == null) return ViewPaint(null, null, null)
    val m = Regex("^(gradient|dots)\\((.*)\\)$").find(v.trim()) ?: return ViewPaint(color(v), null, null)
    val xs = argsOf(m.groupValues[2])
    if (m.groupValues[1] == "gradient") {
        val angle = xs.firstOrNull()?.toDoubleOrNull()
        var stops = (if (angle == null) xs else xs.drop(1)).map { color(it) ?: Color.Transparent }
        if (stops.size < 2) stops = stops + stops
        val t = Math.toRadians(angle ?: 180.0)
        val brush = object : ShaderBrush() {
            override fun createShader(size: Size): Shader {
                // The CSS gradient line: through the middle, long enough to reach the corners.
                val dx = kotlin.math.sin(t).toFloat()
                val dy = -kotlin.math.cos(t).toFloat()
                val half = (kotlin.math.abs(size.width * dx) + kotlin.math.abs(size.height * dy)) / 2
                val c = Offset(size.width / 2, size.height / 2)
                return LinearGradientShader(c - Offset(dx * half, dy * half), c + Offset(dx * half, dy * half), stops)
            }
        }
        return ViewPaint(null, brush, null)
    }
    return ViewPaint(null, null, Dots(color(xs.getOrNull(0)) ?: Color(0x33000000), xs.getOrNull(1)?.toFloatOrNull() ?: 16f, xs.getOrNull(2)?.toFloatOrNull() ?: 1f, xs.getOrNull(3)?.let { color(it) }))
}

/**
 * shadow="0 1 2 #0F1E33/6, 0 8 24 #0F1E33/8": several, each across, down,
 * blur, spread, colour, and `inset` for one inside it (true with it). A
 * number is a level instead.
 */
fun shadowsOf(v: String?): List<Pair<androidx.compose.ui.graphics.shadow.Shadow, Boolean>> {
    if (v == null || v.toDoubleOrNull() != null) return emptyList()
    // Split at the commas outside brackets.
    val layers = mutableListOf<String>()
    var depth = 0
    val cur = StringBuilder()
    for (ch in v) {
        if (ch == '(') depth++
        if (ch == ')') depth--
        if (ch == ',' && depth == 0) { layers.add(cur.toString()); cur.clear() } else cur.append(ch)
    }
    layers.add(cur.toString())
    return layers.mapNotNull { layer ->
        val parts = layer.trim().split(Regex("\\s+")).toMutableList()
        val inset = parts.remove("inset")
        val nums = mutableListOf<Float>()
        while (parts.isNotEmpty() && parts.first().toFloatOrNull() != null) nums.add(parts.removeAt(0).toFloat())
        if (nums.isEmpty()) return@mapNotNull null
        val (x, y, blur) = when (nums.size) { 1 -> listOf(0f, 0f, nums[0]); 2 -> listOf(0f, nums[0], nums[1]); else -> nums }
        val spread = nums.getOrNull(3) ?: 0f
        // A CSS blur is twice its sigma; Compose's radius is the same as CSS's blur.
        androidx.compose.ui.graphics.shadow.Shadow(radius = blur.dp, color = color(parts.joinToString(" ")) ?: Color(0x33000000), spread = spread.dp, offset = DpOffset(x.dp, y.dp)) to inset
    }
}

fun color(v: String?): Color? {
    if (v == null) return null
    // "surface/50": a colour or role at 50% opacity.
    val slash = v.lastIndexOf('/')
    if (slash > 0) {
        val pct = v.substring(slash + 1).trim().removeSuffix("%").toDoubleOrNull()
        if (pct != null) {
            val base = color(v.substring(0, slash).trim()) ?: return null
            return base.copy(alpha = base.alpha * (pct / 100).coerceIn(0.0, 1.0).toFloat())
        }
    }
    val t = appTheme
    if (t != null && (t.optJSONObject("light")?.has(v) == true || t.optJSONObject("dark")?.has(v) == true)) return role(v)
    return plainColor(v)
}

/** A colour's name or its hex code (`#1F3A5F`). */
fun plainColor(v: String): Color? {
    named[v.lowercase()]?.let { return it }
    var hex = v.removePrefix("#")
    if (hex.length == 3) hex = hex.map { "$it$it" }.joinToString("")
    // #rrggbbaa: its opacity last, as in CSS.
    if (hex.length == 8) return hex.toLongOrNull(16)?.let { Color(((it and 0xFF) shl 24) or (it ushr 8)) }
    return hex.takeIf { it.length == 6 }?.toLongOrNull(16)?.let { Color(0xFF000000 or it) }
}

/** Inside a view that scrolls already: a ScrollView doesn't scroll again. */
private val Scrolling = compositionLocalOf { false }
// The way a view with `grow` grows: "row" or "column" (its parent gave it
// that share), "both" (the app's outermost view fills the screen), or null.
private val Growing = compositionLocalOf<String?> { null }

/** border="1 #e4e4e7": its width, then its colour (a colour alone: 1 wide). */
private fun borderOf(b: String?): Pair<Double, Color>? {
    val parts = b?.trim()?.split(Regex("\\s+"))?.filter { it.isNotEmpty() } ?: return null
    if (parts.isEmpty()) return null
    val w = parts[0].toDoubleOrNull()
    return if (w != null) Pair(w, color(parts.getOrNull(1) ?: "#000000") ?: Color.Black) else Pair(1.0, color(parts[0]) ?: Color.Black)
}

/** A cursor attribute as Compose's pointer: its four kinds, else none (the arrow). */
private fun pointerIcon(c: String?): PointerIcon? = when (c?.trim()?.split(Regex("\\s+"))?.first()) {
    null, "" -> null
    "pointer", "grab", "grabbing", "move" -> PointerIcon.Hand
    "text" -> PointerIcon.Text
    "crosshair" -> PointerIcon.Crosshair
    else -> PointerIcon.Default
}

@Composable
private fun Kids(node: Node, screen: Screen) {
    node.children.forEach { child -> key(child.key) { NodeView(child, screen) } }
}

/** A view, coming in as transition="fade" | "slide" | "scale" says when it appears. */
@Composable
fun NodeView(node: Node, screen: Screen) {
    // Read here, once: the views inside it don't grow with it.
    val grows = Growing.current
    CompositionLocalProvider(Growing provides null) { Shown(node, screen, grows) }
}

@Composable
private fun Shown(node: Node, screen: Screen, grows: String?) {
    val how = node.text("transition")
    if (how != "fade" && how != "slide" && how != "scale") {
        NodeBody(node, screen, grows)
        return
    }
    val shown = remember { MutableTransitionState(false).apply { targetState = true } }
    val enter = when (how) {
        "slide" -> fadeIn(tween(300)) + slideInVertically(tween(300)) { it / 3 }
        "scale" -> fadeIn(tween(250)) + scaleIn(spring(dampingRatio = 0.7f), initialScale = 0.85f)
        else -> fadeIn(tween(250))
    }
    AnimatedVisibility(visibleState = shown, enter = enter) { NodeBody(node, screen, grows) }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class, ExperimentalFoundationApi::class)
@Composable
private fun NodeBody(node: Node, screen: Screen, grows: String?) {
    var m: Modifier = Modifier
    // anchor="pricing": the place nav.go("/#pricing") scrolls to, its top at
    // the top (a rect taller than the screen lines up by its leading edge).
    node.text("anchor")?.let { name ->
        val place = remember { BringIntoViewRequester() }
        m = m.bringIntoViewRequester(place)
        LaunchedEffect(screen.seek) {
            if (screen.seek?.first == name) {
                place.bringIntoView(androidx.compose.ui.geometry.Rect(0f, 0f, 1f, 1_000_000f))
                // (Only once it's there: a new key would cancel this effect.)
                screen.seek = null
            }
        }
    }
    // A growing view fills the share it was given, so what it centres is
    // centred in all of it.
    when (grows) {
        "row" -> m = m.fillMaxWidth()
        "column" -> m = m.fillMaxHeight()
        "both" -> m = m.fillMaxSize()
    }
    // animate={true}: its size, padding and colours glide when they change.
    val glide = node.bool("animate") == true
    if (glide) m = m.animateContentSize()
    node.number("width")?.let { m = m.width(it.dp) }
    node.number("height")?.let { m = m.height(it.dp) }
    // The least and the most room it takes.
    if (node.number("minWidth") != null || node.number("maxWidth") != null) {
        m = m.widthIn(min = node.number("minWidth")?.dp ?: androidx.compose.ui.unit.Dp.Unspecified, max = node.number("maxWidth")?.dp ?: androidx.compose.ui.unit.Dp.Unspecified)
    }
    if (node.number("minHeight") != null || node.number("maxHeight") != null) {
        m = m.heightIn(min = node.number("minHeight")?.dp ?: androidx.compose.ui.unit.Dp.Unspecified, max = node.number("maxHeight")?.dp ?: androidx.compose.ui.unit.Dp.Unspecified)
    }
    // Colours under the mouse and while pressed: watched without taking
    // the taps, so a Button or a Card still gets its clicks.
    val hoverBg = node.text("hoverBackground")
    val hoverFg = color(node.text("hoverColor"))
    val pressBg = node.text("pressedBackground")
    var over by remember { mutableStateOf(false) }
    var down by remember { mutableStateOf(false) }
    if (hoverBg != null || hoverFg != null || pressBg != null) {
        m = m.pointerInput(Unit) {
            awaitPointerEventScope {
                while (true) {
                    val e = awaitPointerEvent(PointerEventPass.Initial)
                    when (e.type) {
                        PointerEventType.Enter -> over = true
                        PointerEventType.Exit -> { over = false; down = false }
                        else -> down = e.changes.any { it.pressed }
                    }
                }
            }
        }
    }
    // background: a colour, a gradient(...) or dots(...).
    val paint = paintOf(if (down && pressBg != null) pressBg else if (over && hoverBg != null) hoverBg else node.text("background"))
    val bg = paint.color
    // Rounded corners, a shadow under it, a line around it.
    val shape = RoundedCornerShape((node.number("radius") ?: 0.0).dp)
    val soft = shadowsOf(node.text("shadow"))
    if (soft.isNotEmpty()) {
        for ((sh, inset) in soft) if (!inset) m = m.dropShadow(shape, sh)
    } else {
        val lift = (node.number("shadow") ?: 0.0).coerceIn(0.0, 4.0)
        if (lift > 0 && node.type != "Card") m = m.shadow(lift.dp, shape, clip = false)
    }
    // A Button's and a Card's colour is their own fill (below), not a box behind it.
    val ownFill = (node.type == "Button" || node.type == "Card") && paint.brush == null && paint.dots == null
    if (ownFill) {
        // nothing behind it
    } else if (glide) {
        val shown by animateColorAsState(bg ?: Color.Transparent, tween(250))
        m = m.background(shown, shape)
    } else {
        bg?.let { m = m.background(it, shape) }
    }
    paint.brush?.let { m = m.background(it, shape) }
    paint.dots?.let { d ->
        m = m.clip(shape).drawBehind {
            d.under?.let { drawRect(it) }
            var y = d.gap / 2
            while (y < size.height + d.gap) {
                var x = d.gap / 2
                while (x < size.width + d.gap) {
                    drawCircle(d.color, d.size.dp.toPx(), Offset(x.dp.toPx(), y.dp.toPx()))
                    x += d.gap
                }
                y += d.gap
            }
        }
    }
    for ((sh, inset) in soft) if (inset) m = m.innerShadow(shape, sh)
    node.number("opacity")?.let { m = m.alpha(it.toFloat().coerceIn(0f, 1f)) }
    borderOf(node.text("border"))?.let { (w, c) -> m = m.border(w.dp, c, shape) }
    // Rounded corners clip what's inside (a picture, a game).
    // (A Sheet's radius rounds only its top corners, in SheetView.)
    if ((node.number("radius") ?: 0.0) > 0 && node.type != "Sheet") m = m.clip(shape)
    // onLayout: its size after layout, {width, height} in dp, each time it changes.
    if ("onLayout" in node.events) {
        val density = androidx.compose.ui.platform.LocalDensity.current.density
        m = m.onSizeChanged { s ->
            val w = Math.round(s.width / density * 2) / 2.0
            val h = Math.round(s.height / density * 2) / 2.0
            screen.send(node, "onLayout", "{\"width\":$w,\"height\":$h}")
        }
    }
    // The ring the keyboard's focus draws: focusRing ("3 #2e7d32", or
    // "none"), else the theme's focus colour (or primary) and focusWidth.
    // Drawn inside the view, so a rounded parent doesn't cut it.
    val focusable = node.type == "Button" || node.type == "Link" || node.type == "TextField" || (node.type == "Card" && "onClick" in node.events)
    val ring = if (focusable) focusRingOf(node.text("focusRing")) else null
    var focused by remember { mutableStateOf(false) }
    if (ring != null) {
        val ringShape = when {
            node.number("radius") != null -> shape
            node.type == "Button" -> themeRadius()?.let { RoundedCornerShape(it.dp) } ?: RoundedCornerShape(percent = 50)
            node.type == "Card" -> RoundedCornerShape(12.dp)
            else -> RoundedCornerShape(4.dp)
        }
        m = m.onFocusChanged { focused = it.isFocused || it.hasFocus }.border(ring.first.dp, if (focused) ring.second else Color.Transparent, ringShape)
    }
    // padding={12}, or by side as in CSS: "12 20", "12 20 8", "12 20 8 4".
    // (A Screen's padding is its views', inside its bar.)
    if (node.type != "Screen") sidesOf(node.text("padding"))?.let { (t, r, b, l) -> m = m.padding(start = l.dp, top = t.dp, end = r.dp, bottom = b.dp) }
    // The mouse pointer over it (a mouse on a tablet or a Chromebook).
    pointerIcon(node.text("cursor"))?.let { m = m.pointerHoverIcon(it) }
    // What a screen reader says: description (an icon-only button), a toggle's
    // pressed, an opening thing's expanded, and heading={1..6}.
    val description = if (node.type == "Sheet") null else node.text("description")
    val pressed = node.bool("pressed")
    val expanded = node.bool("expanded")
    val heading = node.type in setOf("Text", "Button", "Card") && node.number("heading") != null
    if (description != null || pressed != null || expanded != null || heading) {
        m = m.semantics {
            description?.let { contentDescription = it }
            pressed?.let { toggleableState = androidx.compose.ui.state.ToggleableState(it) }
            expanded?.let { if (it) expand { true } else collapse { true } }
            if (heading) heading()
        }
    }
    val gap = node.number("spacing") ?: 8.0
    val spacing = Arrangement.spacedBy(gap.dp)
    val tint = (if (over) hoverFg else null) ?: color(node.text("color"))
    CompositionLocalProvider(LocalContentColor provides (tint ?: LocalContentColor.current)) {
        when (node.type) {
            "Text" -> {
                val size = node.number("size") ?: 16.0
                Text(
                    spansOf(node),
                    modifier = m,
                    fontSize = size.sp,
                    // weight 100..900 (bold is 700).
                    fontWeight = node.number("weight")?.let { FontWeight(it.toInt().coerceIn(1, 1000)) }
                        ?: if (node.bool("bold") == true) FontWeight.Bold else FontWeight.Normal,
                    // A variable font file draws at its weight by its `wght` axis.
                    fontFamily = (node.number("weight")?.toInt() ?: if (node.bool("bold") == true) 700 else null)?.let { w ->
                        variedFamily(when (val f = node.text("font")) { null, "", "body" -> themeOf(systemDark)?.optString("font", ""); "heading" -> themeOf(systemDark)?.optString("headingFont", ""); else -> f }, w)
                    } ?: fontFamilyOf(node.text("font")),
                    letterSpacing = (node.number("letterSpacing") ?: 0.0).sp,
                    lineHeight = node.number("lineHeight")?.let { (it * size).sp } ?: androidx.compose.ui.unit.TextUnit.Unspecified,
                    textAlign = when (node.text("align")) {
                        "center" -> androidx.compose.ui.text.style.TextAlign.Center
                        "end" -> androidx.compose.ui.text.style.TextAlign.End
                        "start" -> androidx.compose.ui.text.style.TextAlign.Start
                        else -> null
                    },
                    // lines: the most lines it takes; the rest ends in "…".
                    maxLines = node.number("lines")?.toInt()?.coerceAtLeast(1) ?: Int.MAX_VALUE,
                    softWrap = node.number("lines")?.toInt() != 1,
                    overflow = if (node.number("lines") != null) androidx.compose.ui.text.style.TextOverflow.Ellipsis else androidx.compose.ui.text.style.TextOverflow.Clip,
                    style = if (node.bool("tabular") == true) LocalTextStyle.current.copy(fontFeatureSettings = "tnum") else LocalTextStyle.current,
                )
            }
            // A link: to a screen (its onClick runs nav.go), or a web
            // address, which the system opens.
            "Link" -> {
                val to = node.text("to") ?: ""
                val uri = LocalUriHandler.current
                val go = m.clickable {
                    if (Regex("^[a-zA-Z][a-zA-Z0-9+.-]*:").containsMatchIn(to)) uri.openUri(to) else screen.send(node, "onClick")
                }
                if (node.children.isNotEmpty()) {
                    // The views it holds (a picture, a pill).
                    Column(go) { Kids(node, screen) }
                } else {
                    Text(
                        node.shown,
                        modifier = go,
                        color = color(node.text("color")) ?: role("primary") ?: MaterialTheme.colorScheme.primary,
                        textDecoration = if (node.bool("underline") == false) TextDecoration.None else TextDecoration.Underline,
                        fontSize = (node.number("size") ?: 16.0).sp,
                        fontWeight = node.number("weight")?.let { FontWeight(it.toInt().coerceIn(1, 1000)) }
                            ?: if (node.bool("bold") == true) FontWeight.Bold else FontWeight.Normal,
                        fontFamily = typeFamily(node),
                        letterSpacing = (node.number("letterSpacing") ?: 0.0).sp,
                    )
                }
            }
            // Its own colours under the mouse and while pressed take the
            // place of the ripple's lighter and darker layer.
            "Button" -> CompositionLocalProvider(LocalRippleConfiguration provides (if (hoverBg != null || pressBg != null) null else LocalRippleConfiguration.current)) { Button(
                onClick = { screen.send(node, "onClick") },
                modifier = m,
                enabled = node.bool("enabled") != false && "onClick" in node.events,
                shape = node.number("radius")?.let { RoundedCornerShape(it.dp) } ?: themeRadius()?.let { RoundedCornerShape(it.dp) } ?: ButtonDefaults.shape,
                // background (and the colours under the mouse), else
                // variant="danger": the theme's role for its colour, `onDanger` (or white) on it.
                colors = (if (ownFill && bg != null) ButtonDefaults.buttonColors(containerColor = bg, contentColor = (if (over) hoverFg else null) ?: color(node.text("color")) ?: ButtonDefaults.buttonColors().contentColor) else null)
                    ?: node.text("variant")?.let { v -> role(v) ?: variantColour(v) }?.let { fill ->
                    val v = node.text("variant")!!
                    ButtonDefaults.buttonColors(containerColor = fill, contentColor = role("on" + v.replaceFirstChar { it.uppercase() }) ?: Color.White)
                } ?: ButtonDefaults.buttonColors(),
            ) {
                // Its label, or the views it holds (an icon and a label).
                if (node.children.isEmpty()) {
                    Text(node.text("label") ?: node.values.firstOrNull() ?: "", letterSpacing = node.number("letterSpacing")?.sp ?: androidx.compose.ui.unit.TextUnit.Unspecified, style = if (node.bool("tabular") == true) LocalTextStyle.current.copy(fontFeatureSettings = "tnum") else LocalTextStyle.current, maxLines = node.number("lines")?.toInt()?.coerceAtLeast(1) ?: Int.MAX_VALUE, softWrap = node.number("lines")?.toInt() != 1, overflow = if (node.number("lines") != null) androidx.compose.ui.text.style.TextOverflow.Ellipsis else androidx.compose.ui.text.style.TextOverflow.Clip, fontSize = node.number("size")?.sp ?: androidx.compose.ui.unit.TextUnit.Unspecified, fontWeight = node.number("weight")?.let { FontWeight(it.toInt().coerceIn(1, 1000)) }, fontFamily = typeFamily(node))
                } else {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) { Kids(node, screen) }
                }
            } }
            "TextField" -> OutlinedTextField(
                value = node.text("value") ?: "",
                // maxLength: what's typed past it is left out.
                onValueChange = { t -> screen.sendText(node, "onChange", node.number("maxLength")?.let { t.take(it.toInt().coerceAtLeast(0)) } ?: t) },
                // problem: what's wrong with what was typed, for TalkBack.
                // note: the hint under it, while nothing's wrong.
                modifier = m.fillMaxWidth().then(node.text("problem")?.let { p -> Modifier.semantics { error(p) } } ?: node.text("note")?.let { n -> Modifier.semantics { stateDescription = n } } ?: Modifier),
                isError = node.text("problem") != null,
                placeholder = { Text(node.text("placeholder") ?: "") },
                singleLine = true,
                // secure: what's typed is hidden (a password).
                visualTransformation = if (node.bool("secure") == true) androidx.compose.ui.text.input.PasswordVisualTransformation() else androidx.compose.ui.text.input.VisualTransformation.None,
                // size, weight and font.
                textStyle = LocalTextStyle.current.merge(
                    androidx.compose.ui.text.TextStyle(
                        fontSize = node.number("size")?.sp ?: androidx.compose.ui.unit.TextUnit.Unspecified,
                        fontWeight = node.number("weight")?.let { FontWeight(it.toInt().coerceIn(1, 1000)) },
                        fontFamily = typeFamily(node),
                        letterSpacing = node.number("letterSpacing")?.sp ?: androidx.compose.ui.unit.TextUnit.Unspecified,
                        fontFeatureSettings = if (node.bool("tabular") == true) "tnum" else null,
                    )
                ),
                // keyboard="number": the phone's keyboard for it.
                keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(keyboardType = when (node.text("keyboard")) {
                    "number" -> androidx.compose.ui.text.input.KeyboardType.Number
                    "decimal" -> androidx.compose.ui.text.input.KeyboardType.Decimal
                    "email" -> androidx.compose.ui.text.input.KeyboardType.Email
                    "phone" -> androidx.compose.ui.text.input.KeyboardType.Phone
                    "url" -> androidx.compose.ui.text.input.KeyboardType.Uri
                    else -> androidx.compose.ui.text.input.KeyboardType.Text
                }),
            )
            "Checkbox" -> Row(m.clickable { screen.send(node, "onChange", if (node.bool("checked") == true) "false" else "true") }, verticalAlignment = Alignment.CenterVertically) {
                Checkbox(checked = node.bool("checked") == true, onCheckedChange = { screen.send(node, "onChange", it.toString()) })
                Text(node.text("label") ?: "")
            }
            "Switch" -> Row(m, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(node.text("label") ?: "", Modifier.weight(1f))
                Switch(checked = node.bool("on") == true, onCheckedChange = { screen.send(node, "onChange", it.toString()) })
            }
            "Slider" -> {
                val low = (node.number("min") ?: 0.0).toFloat()
                val high = maxOf((node.number("max") ?: 1.0).toFloat(), low + 0.0001f)
                Slider(
                    value = (node.number("value") ?: 0.0).toFloat(),
                    onValueChange = { screen.send(node, "onChange", it.toString()) },
                    valueRange = low..high,
                    modifier = m,
                )
            }
            "Svg" -> SvgView(node, m, LocalContentColor.current)
            "Image" -> {
                val src = node.text("src") ?: node.values.firstOrNull() ?: ""
                val assets = LocalContext.current.assets
                val picture by produceState<ImageBitmap?>(null, src) {
                    value = withContext(Dispatchers.IO) {
                        runCatching {
                            // A web address, or a file in the app's assets folder.
                            val stream = if (src.startsWith("http://") || src.startsWith("https://")) java.net.URL(src).openStream()
                            else assets.open(src.removePrefix("assets/"))
                            stream.use { BitmapFactory.decodeStream(it)?.asImageBitmap() }
                        }.getOrNull()
                    }
                }
                picture?.let { Image(it, contentDescription = null, modifier = m) }
            }
            "Spacer" -> Spacer(node.number("size")?.let { m.size(it.dp) } ?: m.height(8.dp))
            // A text field or slider in a row takes the room the rest leave,
            // as a child with `grow` does (its share).
            "Row" -> if (node.bool("wrap") == true) {
                FlowRow(m.fillMaxWidth(), horizontalArrangement = alongRow(node, gap), verticalArrangement = Arrangement.spacedBy(gap.dp)) { Kids(node, screen) }
            } else {
                val stretch = node.text("align") == "stretch"
                Row(
                    (if (stretch) m.height(IntrinsicSize.Min) else m).fillMaxWidth(),
                    horizontalArrangement = alongRow(node, gap),
                    verticalAlignment = when (node.text("align")) { "start" -> Alignment.Top; "end" -> Alignment.Bottom; else -> Alignment.CenterVertically },
                ) {
                    node.children.forEach { child ->
                        key(child.key) {
                            val g = child.number("grow") ?: if (child.type == "TextField" || child.type == "Slider") 1.0 else 0.0
                            val cm = (if (g > 0) Modifier.weight(g.toFloat()) else Modifier).then(if (stretch) Modifier.fillMaxHeight() else Modifier)
                            if (cm == Modifier) NodeView(child, screen) else Box(cm) { CompositionLocalProvider(Growing provides (if (g > 0) "row" else null)) { NodeView(child, screen) } }
                        }
                    }
                }
            }
            // Children in `columns` equal columns, row after row.
            "Grid" -> {
                val n = maxOf(1, Math.round(node.number("columns") ?: 1.0).toInt())
                Column(m.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(gap.dp)) {
                    node.children.chunked(n).forEach { line ->
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(gap.dp)) {
                            line.forEach { child -> key(child.key) { Box(Modifier.weight(1f)) { NodeView(child, screen) } } }
                            repeat(n - line.size) { Spacer(Modifier.weight(1f)) }
                        }
                    }
                }
            }
            // Children on top of each other at the top left; one with top,
            // left, right or bottom pinned that far from those edges.
            // A Stack with a Sheet takes the width it's offered, for the sheet.
            "Stack" -> Box(if (node.children.any { it.type == "Sheet" }) m.fillMaxWidth() else m) {
                node.children.forEach { child ->
                    key(child.key) {
                        val t = child.number("top"); val l = child.number("left"); val r = child.number("right"); val b = child.number("bottom")
                        if (child.type == "Sheet") {
                            // A Sheet covers its Stack (and draws its panel at the bottom).
                            Box(Modifier.matchParentSize()) { NodeView(child, screen) }
                        } else if (t == null && l == null && r == null && b == null) {
                            NodeView(child, screen)
                        } else {
                            val h = if (l != null || r == null) Alignment.Start else Alignment.End
                            val v = if (t != null || b == null) Alignment.Top else Alignment.Bottom
                            var pm: Modifier = Modifier.align(androidx.compose.ui.BiasAlignment(if (h == Alignment.Start) -1f else 1f, if (v == Alignment.Top) -1f else 1f))
                            if (l != null && r != null) pm = pm.fillMaxWidth()
                            if (t != null && b != null) pm = pm.matchParentSize()
                            pm = pm.padding(start = (l ?: 0.0).dp, top = (t ?: 0.0).dp, end = (r ?: 0.0).dp, bottom = (b ?: 0.0).dp)
                            Box(pm) { NodeView(child, screen) }
                        }
                    }
                }
            }
            "ScrollView" -> if (node.bool("horizontal") == true) {
                Row(m.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(gap.dp), verticalAlignment = Alignment.CenterVertically) { Kids(node, screen) }
            } else {
                val scroll = if (Scrolling.current) m else m.verticalScroll(rememberScrollState())
                CompositionLocalProvider(Scrolling provides true) { Column(scroll, verticalArrangement = spacing) { Kids(node, screen) } }
            }
            // A list draws only the rows on screen; inside another scroller
            // (a ScrollView) it can't, and is a plain column.
            "ListView" -> if (Scrolling.current) {
                Column(m, verticalArrangement = spacing) { Kids(node, screen) }
            } else {
                CompositionLocalProvider(Scrolling provides true) {
                    LazyColumn(m, verticalArrangement = spacing) { items(node.children, key = { it.key }) { NodeView(it, screen) } }
                }
            }
            // A card that answers a click is a button for TalkBack and the keyboard.
            // Its views stretch across it, as on the web and Flutter.
            "Sheet" -> SheetView(node, screen) {
                node.children.forEach { child -> key(child.key) { Box(Modifier.fillMaxWidth()) { NodeView(child, screen) } } }
            }
            "Card" -> Card(
                m.fillMaxWidth().clickable(enabled = "onClick" in node.events, role = androidx.compose.ui.semantics.Role.Button) { screen.send(node, "onClick") },
                // Its own colour (and the one under the mouse or pressed), corners and shadow.
                shape = node.number("radius")?.let { RoundedCornerShape(it.dp) } ?: CardDefaults.shape,
                colors = if (ownFill && bg != null) CardDefaults.cardColors(containerColor = bg) else CardDefaults.cardColors(),
                elevation = (if (node.text("shadow") == "none") 0.0 else node.number("shadow"))?.let { CardDefaults.cardElevation(defaultElevation = it.coerceIn(0.0, 4.0).dp) } ?: CardDefaults.cardElevation(),
            ) {
                Column(Modifier.padding(12.dp), verticalArrangement = spacing) { Kids(node, screen) }
            }
            "Screen" -> Scaffold(
                modifier = m,
                // showTitle={false}: the title names the app, with no bar.
                topBar = { if (node.bool("showTitle") != false) TopAppBar(title = { Text(node.text("title") ?: "") }) },
            ) { inner ->
                CompositionLocalProvider(Scrolling provides true) {
                    // A section further down isn't drawn yet: the screen goes to
                    // the row that holds it, which then scrolls to it.
                    val rows = rememberLazyListState()
                    LaunchedEffect(screen.seek) {
                        val name = screen.seek?.first ?: return@LaunchedEffect
                        var i = 0
                        for (child in node.children) {
                            val flat = child.type == "ListView" && child.args.keys().asSequence().all { it == "spacing" }
                            for (row in if (flat) child.children else listOf(child)) {
                                if (holdsAnchor(row, name)) {
                                    rows.scrollToItem(i)
                                    return@LaunchedEffect
                                }
                                i++
                            }
                        }
                    }
                    // Lazy: a list's rows (a plain ListView right in the
                    // screen) become the screen's own rows, drawn as they show.
                    LazyColumn(
                        Modifier.padding(inner).fillMaxSize(),
                        state = rows,
                        contentPadding = sidesOf(node.text("padding"))?.let { (t, r, b, l) -> androidx.compose.foundation.layout.PaddingValues(start = l.dp, top = t.dp, end = r.dp, bottom = b.dp) }
                            ?: androidx.compose.foundation.layout.PaddingValues(16.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        for (child in node.children) {
                            if (child.type == "ListView" && child.args.keys().asSequence().all { it == "spacing" }) {
                                items(child.children, key = { child.key + "/" + it.key }) { NodeView(it, screen) }
                            } else {
                                item(key = child.key) { NodeView(child, screen) }
                            }
                        }
                    }
                }
            }
            "Column" -> {
                val stretch = node.text("align") == "stretch"
                Column(
                    if (stretch) m.width(IntrinsicSize.Max) else m,
                    verticalArrangement = alongColumn(node, gap),
                    horizontalAlignment = when (node.text("align")) { "center" -> Alignment.CenterHorizontally; "end" -> Alignment.End; else -> Alignment.Start },
                ) {
                    node.children.forEach { child ->
                        key(child.key) {
                            // fill: its views share its height (a component given grow).
                            val g = child.number("grow") ?: (if (node.bool("fill") == true) 1.0 else 0.0)
                            val cm = (if (g > 0) Modifier.weight(g.toFloat()) else Modifier).then(if (stretch) Modifier.fillMaxWidth() else Modifier)
                            if (cm == Modifier) NodeView(child, screen) else Box(cm) { CompositionLocalProvider(Growing provides (if (g > 0) "column" else null)) { NodeView(child, screen) } }
                        }
                    }
                }
            }
            // Any view this host doesn't know: its children in a column.
            else -> Column(m, verticalArrangement = spacing) { Kids(node, screen) }
        }
    }
}

/** justify of a Row or Column: where its children go along it, `gap` apart. */
private fun alongRow(node: Node, gap: Double): Arrangement.Horizontal = when (node.text("justify")) {
    "center" -> Arrangement.spacedBy(gap.dp, Alignment.CenterHorizontally)
    "end" -> Arrangement.spacedBy(gap.dp, Alignment.End)
    "between" -> Arrangement.SpaceBetween
    "around" -> Arrangement.SpaceAround
    "evenly" -> Arrangement.SpaceEvenly
    else -> Arrangement.spacedBy(gap.dp)
}

private fun alongColumn(node: Node, gap: Double): Arrangement.Vertical = when (node.text("justify")) {
    "center" -> Arrangement.spacedBy(gap.dp, Alignment.CenterVertically)
    "end" -> Arrangement.spacedBy(gap.dp, Alignment.Bottom)
    "between" -> Arrangement.SpaceBetween
    "around" -> Arrangement.SpaceAround
    "evenly" -> Arrangement.SpaceEvenly
    else -> Arrangement.spacedBy(gap.dp)
}

/** The whole app: the root component, or what went wrong. */
@Composable
fun ScreenRoot() {
    val screen = remember { Screen() }
    LaunchedEffect(Unit) { screen.start() }
    // The back gesture goes back through `nav`'s screens; from the first, it
    // leaves the app.
    BackHandler(enabled = screen.canGoBack) { screen.back() }
    // The window resized, the phone turned or folded, the keyboard came up:
    // the components draw again.
    val shape = windowShape()
    LaunchedEffect(shape, screen.tree != null) {
        if (screen.tree != null && shape.isNotEmpty()) screen.reshape(shape)
    }
    Column(Modifier.fillMaxSize()) {
        Column(Modifier.weight(1f)) {
            screen.tree?.let { tree ->
                val m = if (tree.type == "Screen") Modifier else Modifier.safeDrawingPadding().padding(16.dp)
                // The outermost view with `grow` fills the screen.
                val grows = (tree.number("grow") ?: 0.0) > 0
                Box(if (grows) m.fillMaxSize() else m) { CompositionLocalProvider(Growing provides (if (grows) "both" else null)) { NodeView(tree, screen) } }
            }
            screen.error?.let { Text(it, color = Color.Red, modifier = Modifier.safeDrawingPadding().padding(16.dp)) }
        }
        screen.history?.takeIf { it.second > 0 }?.let { (at, of, label) -> TimeBar(at, of, label, screen) }
    }
}

/** The window's shape as JSON, in dp: its size, the safe area (system bars
 *  and the camera cutout), the keyboard, and a foldable's fold (from Jetpack
 *  WindowManager) with the hinge's angle (from its sensor, Android 11+). */
@Composable
fun windowShape(): String {
    LocalConfiguration.current
    val density = LocalDensity.current
    val d = density.density
    // Whole points, as the other platforms give.
    fun dp(px: Number): Long = Math.round(px.toDouble() / d)
    val size = LocalWindowInfo.current.containerSize
    if (size.width <= 0) return ""
    val dir = LocalLayoutDirection.current
    val safe = WindowInsets.systemBars.union(WindowInsets.displayCutout)
    val keyboard = dp(WindowInsets.ime.getBottom(density))
    val context = LocalContext.current
    val activity = context as? ComponentActivity
    val layout by produceState<WindowLayoutInfo?>(null, activity) {
        if (activity != null) WindowInfoTracker.getOrCreate(activity).windowLayoutInfo(activity).collect { value = it }
    }
    val angle by produceState<Float?>(null) {
        val sensors = context.getSystemService(Context.SENSOR_SERVICE) as SensorManager
        val hinge = if (Build.VERSION.SDK_INT >= 30) sensors.getDefaultSensor(Sensor.TYPE_HINGE_ANGLE) else null
        val listener = object : SensorEventListener {
            override fun onSensorChanged(e: SensorEvent) { value = Math.round(e.values[0]).toFloat() }
            override fun onAccuracyChanged(s: Sensor?, accuracy: Int) {}
        }
        if (hinge != null) sensors.registerListener(listener, hinge, SensorManager.SENSOR_DELAY_UI)
        awaitDispose { sensors.unregisterListener(listener) }
    }
    val folds = layout?.displayFeatures?.filterIsInstance<FoldingFeature>().orEmpty()
    val fold = if (folds.isEmpty()) {
        // Closed: the outer screen shows and has no fold, but the hinge says so.
        val a = angle
        if (a != null && a < 30f) JSONObject().put("state", "closed").put("angle", a).put("panels", 1) else JSONObject().put("state", "none")
    } else {
        val half = folds.any { it.state == FoldingFeature.State.HALF_OPENED }
        val hinges = JSONArray()
        folds.forEach { f ->
            val b = f.bounds
            hinges.put(JSONObject().put("x", dp(b.left)).put("y", dp(b.top)).put("w", dp(b.width())).put("h", dp(b.height())))
        }
        JSONObject().put("state", if (half) "half" else "flat").put("angle", angle ?: JSONObject.NULL).put("panels", folds.size + 1).put("hinges", hinges)
    }
    return JSONObject()
        .put("w", dp(size.width))
        .put("h", dp(size.height))
        .put("keyboard", keyboard)
        .put(
            "safe",
            JSONObject()
                .put("top", dp(safe.getTop(density)))
                .put("bottom", dp(safe.getBottom(density)))
                .put("left", dp(safe.getLeft(density, dir)))
                .put("right", dp(safe.getRight(density, dir))),
        )
        .put("fold", fold)
        .toString()
}

/** The bar that steps back and forward through the changes: "2/5  App: Button onClick". */
@Composable
fun TimeBar(at: Int, of: Int, label: String, screen: Screen) {
    Surface(tonalElevation = 3.dp) {
        Row(
            Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TextButton(onClick = { screen.travel("\$back") }, enabled = at > 0) { Text("Back") }
            Text(
                "$at/$of  $label",
                style = MaterialTheme.typography.labelMedium.copy(fontFamily = FontFamily.Monospace),
                maxLines = 1,
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = { screen.travel("\$forward") }, enabled = at < of) { Text("Forward") }
        }
    }
}

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // storage keeps its file in the app's own folder.
        android.system.Os.setenv("ELYSIUM_DATA_DIR", filesDir.path, true)
        // Font files in the app's assets folder.
        appAssets = assets
        appContext = applicationContext
        enableEdgeToEdge()
        setContent {
            val dark = isSystemInDarkTheme()
            systemDark = dark
            MaterialTheme(colorScheme = schemeOf(dark)) {
                Surface(Modifier.fillMaxSize()) { ScreenRoot() }
            }
        }
    }
}

/** An Svg view: its path drawn in the room its viewBox (or the path's own
 * bounds) gives, scaled to fit its width and height, its line scaled too. */
@Composable
fun SvgView(node: Node, m: Modifier, text: Color) {
    // Its own path, or each of `paths` (a record of a path and how it's
    // drawn: stroke, strokeWidth, fill, dash), in order.
    val records: List<JSONObject> = node.args.optJSONArray("paths")?.let { a -> (0 until a.length()).mapNotNull { a.optJSONObject(it) } } ?: listOf(node.args)
    val own = color(node.text("color")) ?: text
    val layers = remember(records.toString(), own) {
        records.map { r ->
            fun str(k: String): String? = if (r.has(k) && !r.isNull(k)) r.get(k).toString() else null
            val d = str("path") ?: ""
            val line = color(str("stroke"))
            val fill = when {
                str("fill") == "none" -> null
                str("fill") != null -> color(str("fill"))
                line == null -> own
                else -> null
            }
            val dash = (str("dash") ?: "").trim().split(Regex("[\\s,]+")).mapNotNull { it.toFloatOrNull() }.filter { it >= 0f }
            SvgLayer(
                runCatching { androidx.compose.ui.graphics.vector.PathParser().parsePathString(d).toPath() }.getOrElse { androidx.compose.ui.graphics.Path() },
                fill, line, (r.opt("strokeWidth") as? Number)?.toFloat() ?: 1f,
                if (dash.isEmpty() || dash.all { it == 0f }) null else (if (dash.size % 2 == 1) dash + dash else dash).toFloatArray(),
            )
        }
    }
    val given = node.text("viewBox")?.trim()?.split(Regex("[\\s,]+"))?.mapNotNull { it.toFloatOrNull() }
    val box = if (given != null && given.size == 4) androidx.compose.ui.geometry.Rect(given[0], given[1], given[0] + given[2], given[1] + given[3])
    else layers.map { drawnBounds(it.path).inflate(if (it.line == null) 0f else it.width / 2) }.reduceOrNull { a, b -> androidx.compose.ui.geometry.Rect(minOf(a.left, b.left), minOf(a.top, b.top), maxOf(a.right, b.right), maxOf(a.bottom, b.bottom)) } ?: androidx.compose.ui.geometry.Rect.Zero
    val ratio = if (box.height > 0f) box.width / box.height else 1f
    val w = node.number("width")?.toFloat()
    val h = node.number("height")?.toFloat()
    val width = w ?: h?.let { it * ratio } ?: box.width
    val height = h ?: w?.let { it / ratio } ?: box.height
    androidx.compose.foundation.Canvas(m.size(width.dp, height.dp)) {
        if (box.width <= 0f || box.height <= 0f) return@Canvas
        val k = minOf(size.width / box.width, size.height / box.height)
        translate((size.width - box.width * k) / 2 - box.left * k, (size.height - box.height * k) / 2 - box.top * k) {
            scale(k, k, pivot = androidx.compose.ui.geometry.Offset.Zero) {
                for (l in layers) {
                    l.fill?.let { drawPath(l.path, it) }
                    l.line?.let {
                        drawPath(l.path, it, style = androidx.compose.ui.graphics.drawscope.Stroke(
                            width = l.width,
                            cap = androidx.compose.ui.graphics.StrokeCap.Round,
                            join = androidx.compose.ui.graphics.StrokeJoin.Round,
                            pathEffect = l.dash?.let { d -> androidx.compose.ui.graphics.PathEffect.dashPathEffect(d, 0f) },
                        ))
                    }
                }
            }
        }
    }
}

/** The box round what a path draws (getBounds also takes in a curve's
 *  control points), measured along it every half unit or so. */
fun drawnBounds(path: androidx.compose.ui.graphics.Path): androidx.compose.ui.geometry.Rect {
    val m = android.graphics.PathMeasure(path.asAndroidPath(), false)
    var x0 = Float.MAX_VALUE; var y0 = Float.MAX_VALUE; var x1 = -Float.MAX_VALUE; var y1 = -Float.MAX_VALUE
    val at = FloatArray(2)
    do {
        val n = (m.length * 2).toInt().coerceIn(1, 4000)
        for (i in 0..n) {
            if (m.getPosTan(m.length * i / n, at, null)) {
                x0 = minOf(x0, at[0]); y0 = minOf(y0, at[1]); x1 = maxOf(x1, at[0]); y1 = maxOf(y1, at[1])
            }
        }
    } while (m.nextContour())
    return if (x0 <= x1) androidx.compose.ui.geometry.Rect(x0, y0, x1, y1) else path.getBounds()
}

/** A Sheet's panel: `peek` tall at the bottom, opened (a tap on its handle,
 *  or a drag) to `height`, or 85% of the room; its views scroll inside it. */
@Composable
fun SheetView(node: Node, screen: Screen, content: @Composable () -> Unit) {
    var own by remember { mutableStateOf(false) }
    var dragged by remember { mutableStateOf<Float?>(null) }
    val open = node.bool("open") ?: own
    val peek = (node.number("peek") ?: 96.0).toFloat()
    fun set(v: Boolean) {
        own = v
        dragged = null
        screen.send(node, "onChange", v.toString())
    }
    androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.BottomCenter) {
        val full = maxOf(peek, (node.number("height")?.toFloat() ?: (maxHeight.value * 0.85f)))
        val target = (dragged ?: if (open) full else peek).coerceIn(peek, full)
        val h by androidx.compose.animation.core.animateFloatAsState(target, if (dragged == null) androidx.compose.animation.core.tween(250) else androidx.compose.animation.core.snap(), label = "sheet")
        val density = androidx.compose.ui.platform.LocalDensity.current
        val corner = (node.number("radius") ?: 16.0).dp
        val shape = androidx.compose.foundation.shape.RoundedCornerShape(topStart = corner, topEnd = corner)
        Column(
            Modifier.fillMaxWidth().height(h.dp)
                .shadow(8.dp, shape)
                .background(role("surface") ?: MaterialTheme.colorScheme.surface, shape)
        ) {
            Box(
                Modifier.fillMaxWidth().height(24.dp)
                    .semantics {
                        this.role = androidx.compose.ui.semantics.Role.Button
                        contentDescription = node.text("description") ?: "Sheet"
                        this.stateDescription = if (open) "expanded" else "collapsed"
                    }
                    .clickable { set(!open) }
                    .pointerInput(full, peek) {
                        detectVerticalDragGestures(
                            onDragEnd = { set((dragged ?: target) > (peek + full) / 2) },
                            onDragCancel = { dragged = null },
                        ) { _, dy: Float -> dragged = ((dragged ?: target) - with(density) { dy.toDp().value }).coerceIn(peek, full) }
                    },
                contentAlignment = Alignment.Center,
            ) {
                // handleSize="40 5": its width and height.
                val hs = (node.text("handleSize") ?: "").trim().split(Regex("\\s+")).mapNotNull { it.toFloatOrNull() }.takeIf { it.size == 2 } ?: listOf(36f, 4f)
                Box(Modifier.size(hs[0].dp, hs[1].dp).background(color(node.text("handleColor")) ?: MaterialTheme.colorScheme.onSurface.copy(alpha = 0.25f), androidx.compose.foundation.shape.RoundedCornerShape(50)))
            }
            Column(
                Modifier.weight(1f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
                verticalArrangement = Arrangement.spacedBy((node.number("spacing") ?: 8.0).dp),
            ) { content() }
        }
    }
}

/** One path of an Svg and how it's drawn (dash: on, off, ... as in SVG). */
class SvgLayer(val path: androidx.compose.ui.graphics.Path, val fill: Color?, val line: Color?, val width: Float, val dash: FloatArray?)

/** A Button's variant the theme doesn't name still has its colour. */
fun variantColour(v: String): Color? = when (v) {
    "danger" -> Color(0xFFB42318)
    "success" -> Color(0xFF15803D)
    "warning" -> Color(0xFFB45309)
    else -> null
}
