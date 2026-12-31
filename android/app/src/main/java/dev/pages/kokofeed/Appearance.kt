package dev.pages.kokofeed

import android.content.Context
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * The four built-in palettes, the accent presets and the corner shapes. They mirror
 * design/tokens.json, and scripts/check-android-theme.py fails when the two drift apart.
 */
class Palette(
    val bg: Color,
    val surface: Color,
    val surface2: Color,
    val ink: Color,
    val ink2: Color,
    val line: Color,
    val accent: Color,
    val dark: Boolean,
)

val PRESETS: Map<String, Palette> = linkedMapOf(
    "dark" to Palette(
        bg = Color(0xFF111110),
        surface = Color(0xFF1A1A19),
        surface2 = Color(0xFF242423),
        ink = Color(0xFFF2F2F0),
        ink2 = Color(0xFF9A9A97),
        line = Color(0x14FFFFFF),
        accent = Color(0xFF8FB4E8),
        dark = true,
    ),
    "light" to Palette(
        bg = Color(0xFFFFFFFF),
        surface = Color(0xFFF5F5F4),
        surface2 = Color(0xFFECEBE9),
        ink = Color(0xFF0B0B0B),
        ink2 = Color(0xFF6E6E6C),
        line = Color(0x1A000000),
        accent = Color(0xFF2F5F9E),
        dark = false,
    ),
    "amoled" to Palette(
        bg = Color(0xFF000000),
        surface = Color(0xFF0C0C0B),
        surface2 = Color(0xFF181817),
        ink = Color(0xFFF2F2F0),
        ink2 = Color(0xFF9A9A97),
        line = Color(0x14FFFFFF),
        accent = Color(0xFF8FB4E8),
        dark = true,
    ),
    "contrast" to Palette(
        bg = Color(0xFF000000),
        surface = Color(0xFF000000),
        surface2 = Color(0xFF1C1C1C),
        ink = Color(0xFFFFFFFF),
        ink2 = Color(0xFFE0E0E0),
        line = Color(0x99FFFFFF),
        accent = Color(0xFFFFE14D),
        dark = true,
    ),
)

/** The accent presets, as hex, in the order the controls show them. */
val ACCENTS: Map<String, String> = linkedMapOf(
    "blue" to "#8fb4e8",
    "green" to "#8fd0a0",
    "amber" to "#e6c274",
    "rose" to "#d897b8",
    "violet" to "#b897d8",
    "teal" to "#97d8d8",
)

/** The corner shapes, as the four radii the tokens file gives each one. */
val SHAPES: Map<String, List<Int>> = linkedMapOf(
    "sharp" to listOf(3, 5, 10, 4),
    "rounded" to listOf(8, 14, 22, 10),
    "pill" to listOf(16, 22, 30, 18),
)

/** The fonts the row offers: the bundled Paper Mono, or the system's own. */
val FONTS: List<String> = listOf("mono", "system")

/** The spacing choices, as a multiplier on every dp the screen is laid out in. */
val DENSITIES: Map<String, Float> = linkedMapOf("comfortable" to 1f, "compact" to 0.9f)

/** The line heights the row offers, as the multiple of the type size the design uses. */
val LINES: Map<String, Float> = linkedMapOf("tight" to 1.3f, "normal" to 1.5f, "loose" to 1.8f)

/** The bundled Paper Mono, in the two weights the design uses. */
val PAPER_MONO: FontFamily = FontFamily(
    Font(R.font.paper_mono_regular, FontWeight.Normal),
    Font(R.font.paper_mono_medium, FontWeight.Medium),
)

/**
 * Every type style in one family and at one line height, so a pick moves the whole screen at once.
 * The line height arrives as the multiple the design names, and the styles keep their proportions.
 */
fun typography(family: FontFamily?, lines: Float): Typography {
    val base = Typography()
    fun of(style: TextStyle): TextStyle {
        val size = style.fontSize
        val height = if (size == TextUnit.Unspecified) style.lineHeight else (size.value * lines).sp
        return style.copy(fontFamily = family ?: style.fontFamily, lineHeight = height)
    }
    return Typography(
        displayLarge = of(base.displayLarge),
        displayMedium = of(base.displayMedium),
        displaySmall = of(base.displaySmall),
        headlineLarge = of(base.headlineLarge),
        headlineMedium = of(base.headlineMedium),
        headlineSmall = of(base.headlineSmall),
        titleLarge = of(base.titleLarge),
        titleMedium = of(base.titleMedium),
        titleSmall = of(base.titleSmall),
        bodyLarge = of(base.bodyLarge),
        bodyMedium = of(base.bodyMedium),
        bodySmall = of(base.bodySmall),
        labelLarge = of(base.labelLarge),
        labelMedium = of(base.labelMedium),
        labelSmall = of(base.labelSmall),
    )
}

/** The text sizes the row offers, as a multiplier on every type style. */
val SCALES: Map<String, Float> = linkedMapOf("small" to 0.9f, "normal" to 1f, "large" to 1.15f)

/** What the person picked: a preset, an accent as #rrggbb or none, a corner shape and a text size. */
data class Appearance(
    val theme: String = "dark",
    val accent: String? = null,
    val shape: String = "sharp",
    val scale: Float = 1f,
    val font: String = "mono",
    val density: String = "comfortable",
    val lines: String = "normal",
    /// The account the screen last acted as, by its id. Null until a person chooses one, and a
    /// choice whose account is gone falls back to the first account held.
    val active: String? = null,
)

private const val PREFS = "kokofeed"
private const val KEY_THEME = "theme"
private const val KEY_ACCENT = "accent"
private const val KEY_SHAPE = "shape"
private const val KEY_SCALE = "scale"
private const val KEY_FONT = "font"
private const val KEY_DENSITY = "density"
private const val KEY_LINES = "lines"
private const val KEY_ACTIVE = "active"

fun loadAppearance(context: Context): Appearance {
    val saved = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    val theme = saved.getString(KEY_THEME, null)?.takeIf { PRESETS.containsKey(it) } ?: "dark"
    val shape = saved.getString(KEY_SHAPE, null)?.takeIf { SHAPES.containsKey(it) } ?: "sharp"
    val accent = saved.getString(KEY_ACCENT, null)?.takeIf { parseHex(it) != null }
    val scale = saved.getFloat(KEY_SCALE, 1f).takeIf { it in SCALES.values } ?: 1f
    val font = saved.getString(KEY_FONT, null)?.takeIf { it in FONTS } ?: "mono"
    val density = saved.getString(KEY_DENSITY, null)?.takeIf { DENSITIES.containsKey(it) } ?: "comfortable"
    val lines = saved.getString(KEY_LINES, null)?.takeIf { LINES.containsKey(it) } ?: "normal"
    val active = saved.getString(KEY_ACTIVE, null)
    return Appearance(theme, accent, shape, scale, font, density, lines, active)
}

fun saveAppearance(context: Context, appearance: Appearance) {
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        .edit()
        .putString(KEY_THEME, appearance.theme)
        .putString(KEY_SHAPE, appearance.shape)
        .putFloat(KEY_SCALE, appearance.scale)
        .putString(KEY_FONT, appearance.font)
        .putString(KEY_DENSITY, appearance.density)
        .putString(KEY_LINES, appearance.lines)
        .putString(KEY_ACCENT, appearance.accent)
        .putString(KEY_ACTIVE, appearance.active)
        .apply()
}

/** A colour from #rrggbb text, or null when the text is not one. */
fun parseHex(text: String): Color? {
    val bare = text.removePrefix("#")
    if (bare.length != 6) return null
    if (!bare.all { it.isDigit() || it in 'a'..'f' || it in 'A'..'F' }) return null
    return Color(("ff$bare").toLong(16))
}

/** Black or white, whichever reads better on the given colour. */
fun readableOn(background: Color): Color {
    fun channel(value: Float): Double {
        val c = value.toDouble()
        return if (c <= 0.03928) c / 12.92 else Math.pow((c + 0.055) / 1.055, 2.4)
    }
    val luminance = 0.2126 * channel(background.red) +
        0.7152 * channel(background.green) +
        0.0722 * channel(background.blue)
    val onBlack = (luminance + 0.05) / 0.05
    val onWhite = 1.05 / (luminance + 0.05)
    return if (onBlack >= onWhite) Color.Black else Color.White
}

/** The Material colours this app draws with, from the saved look. */
fun scheme(appearance: Appearance): ColorScheme {
    val palette = PRESETS[appearance.theme] ?: PRESETS.getValue("dark")
    val accent = appearance.accent?.let { parseHex(it) } ?: palette.accent
    val base = if (palette.dark) darkColorScheme() else lightColorScheme()
    return base.copy(
        primary = accent,
        onPrimary = readableOn(accent),
        background = palette.bg,
        onBackground = palette.ink,
        surface = palette.surface,
        onSurface = palette.ink,
        surfaceVariant = palette.surface2,
        onSurfaceVariant = palette.ink2,
        outline = palette.line,
        error = Color(0xFFEE9A8E),
        onError = palette.bg,
    )
}

/** The corner radii this app draws with, from the saved look. */
fun shapes(appearance: Appearance): Shapes {
    val radii = SHAPES[appearance.shape] ?: SHAPES.getValue("sharp")
    return Shapes(
        extraSmall = RoundedCornerShape(radii[0].dp),
        small = RoundedCornerShape(radii[1].dp),
        medium = RoundedCornerShape(radii[2].dp),
        large = RoundedCornerShape(radii[3].dp),
        extraLarge = RoundedCornerShape(radii[3].dp),
    )
}
