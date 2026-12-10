// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import android.os.Build
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.LocalIndication
import androidx.compose.material.ripple.RippleAlpha
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LocalRippleConfiguration
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RippleConfiguration
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.material3.Typography
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontVariation
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.data.ThemeMode

/** Material's colour roles from the tokens: neutral grounds, the accent for state and the main action. */
private fun TokenColors.scheme(dark: Boolean): ColorScheme = (if (dark) darkColorScheme() else lightColorScheme()).copy(
    primary = accent,
    onPrimary = onAccent,
    primaryContainer = accent,
    onPrimaryContainer = onAccent,
    inversePrimary = accent,
    secondary = text2,
    onSecondary = ground,
    secondaryContainer = hover,
    onSecondaryContainer = text,
    tertiary = accent,
    onTertiary = onAccent,
    tertiaryContainer = hover,
    onTertiaryContainer = text,
    background = ground,
    onBackground = text,
    surface = ground,
    onSurface = text,
    surfaceVariant = raised,
    onSurfaceVariant = text2,
    // Material tints raised surfaces with this; the grounds stay neutral.
    surfaceTint = surface,
    surfaceBright = raised,
    surfaceDim = ground,
    surfaceContainerLowest = ground,
    surfaceContainerLow = surface,
    surfaceContainer = surface,
    surfaceContainerHigh = raised,
    surfaceContainerHighest = hover,
    inverseSurface = text,
    inverseOnSurface = ground,
    outline = text3,
    outlineVariant = line,
    error = danger,
    onError = ground,
    errorContainer = hover,
    onErrorContainer = danger,
)

/** The wallpaper's colours on the black theme's grounds. */
private fun ColorScheme.black(): ColorScheme {
    val black = Tokens.Black
    return copy(
        background = black.ground,
        surface = black.ground,
        surfaceDim = black.ground,
        surfaceContainerLowest = black.ground,
        surfaceContainerLow = black.surface,
        surfaceContainer = black.surface,
        surfaceContainerHigh = black.raised,
        surfaceContainerHighest = black.hover,
    )
}

/** Figtree, a variable font, at the weights the design uses. */
private val Figtree = FontFamily(
    listOf(400, 500, 600, 700).map {
        Font(R.font.figtree, FontWeight(it), variationSettings = FontVariation.Settings(FontVariation.weight(it)))
    },
)

/** Material's type scale in Figtree with tabular figures, body, meta, group and page sizes from the tokens. */
private val Type = Typography().run {
    fun TextStyle.figtree() = copy(fontFamily = Figtree, fontFeatureSettings = "tnum")
    Typography(
        displayLarge = displayLarge.figtree(),
        displayMedium = displayMedium.figtree(),
        displaySmall = displaySmall.figtree(),
        headlineLarge = headlineLarge.figtree(),
        headlineMedium = headlineMedium.figtree().copy(fontSize = Tokens.FontSize.page, lineHeight = 34.sp, fontWeight = FontWeight.Bold),
        headlineSmall = headlineSmall.figtree(),
        titleLarge = titleLarge.figtree(),
        titleMedium = titleMedium.figtree().copy(fontSize = Tokens.FontSize.group, lineHeight = 24.sp, fontWeight = FontWeight.SemiBold),
        titleSmall = titleSmall.figtree(),
        bodyLarge = bodyLarge.figtree().copy(fontSize = Tokens.FontSize.body, lineHeight = 22.sp),
        bodyMedium = bodyMedium.figtree(),
        bodySmall = bodySmall.figtree().copy(fontSize = Tokens.FontSize.meta, lineHeight = 18.sp),
        labelLarge = labelLarge.figtree(),
        labelMedium = labelMedium.figtree(),
        labelSmall = labelSmall.figtree(),
    )
}

/**
 * How strongly Material's components show the focus on a TV: their whole area in the accent colour, which a remote's
 * user sees from the sofa (on a phone the focus is a faint shade, if it shows at all).
 */
private val TvRipple = RippleAlpha(draggedAlpha = 0.16f, focusedAlpha = 0.28f, hoveredAlpha = 0.08f, pressedAlpha = 0.32f)

/**
 * The app's colours and type ([Tokens], docs/design.md), or the wallpaper's colours where the user wants them; a [tv]
 * is dark unless the user picks light, since it is mostly watched with the lights low, and shows the focus clearly
 * ([TvFocusIndication], [LocalFocusFrame]).
 */
@Composable
fun InfrasonicTheme(mode: ThemeMode, dynamic: Boolean, tv: Boolean, content: @Composable () -> Unit) {
    // Called whatever the mode: a call only for System changed the composition's structure when the mode came to or
    // left System, and the whole app below was built anew, back on its start page.
    val systemDark = isSystemInDarkTheme()
    val dark = when (mode) {
        ThemeMode.System -> tv || systemDark
        ThemeMode.Light -> false
        ThemeMode.Dark, ThemeMode.Black -> true
    }
    val context = LocalContext.current
    val colors = when {
        dynamic && Build.VERSION.SDK_INT >= 31 -> when {
            mode == ThemeMode.Black -> dynamicDarkColorScheme(context).black()
            dark -> dynamicDarkColorScheme(context)
            else -> dynamicLightColorScheme(context)
        }
        mode == ThemeMode.Black -> Tokens.Black.scheme(dark = true)
        dark -> Tokens.Dark.scheme(dark = true)
        else -> Tokens.Light.scheme(dark = false)
    }
    MaterialTheme(colorScheme = colors, typography = Type) {
        if (tv) TvFocus(colors.primary, content) else content()
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TvFocus(accent: Color, content: @Composable () -> Unit) {
    CompositionLocalProvider(
        LocalRippleConfiguration provides RippleConfiguration(accent, TvRipple),
        LocalIndication provides TvFocusIndication(accent, ripple()),
        LocalFocusFrame provides accent,
        content = content,
    )
}
