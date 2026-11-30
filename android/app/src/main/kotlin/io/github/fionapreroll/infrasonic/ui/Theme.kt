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
import androidx.compose.material3.ripple
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import io.github.fionapreroll.infrasonic.data.ThemeMode

private val Violet = Color(0xFF6A3DF0)
private val VioletLight = Color(0xFF9B7BFF)

private val Light = lightColorScheme(primary = Violet, secondary = Color(0xFF5C5470), tertiary = Color(0xFF8A4F7D))
private val Dark = darkColorScheme(primary = VioletLight, secondary = Color(0xFFCAC2DB), tertiary = Color(0xFFF0B6DE))

/** Pure black backgrounds for OLED screens. */
private fun ColorScheme.black() = copy(
    background = Color.Black,
    surface = Color.Black,
    surfaceContainerLowest = Color.Black,
    surfaceContainerLow = Color(0xFF0A0A0A),
    surfaceContainer = Color(0xFF111111),
    surfaceContainerHigh = Color(0xFF181818),
    surfaceContainerHighest = Color(0xFF202020),
)

/**
 * How strongly Material's components show the focus on a TV: their whole area in the accent colour, which a remote's
 * user sees from the sofa (on a phone the focus is a faint shade, if it shows at all).
 */
private val TvRipple = RippleAlpha(draggedAlpha = 0.16f, focusedAlpha = 0.28f, hoveredAlpha = 0.08f, pressedAlpha = 0.32f)

/**
 * The app's colours; a [tv] is dark unless the user picks light, since it is mostly watched with the lights low, and
 * shows the focus clearly ([TvFocusIndication], [LocalFocusFrame]).
 */
@Composable
fun InfrasonicTheme(mode: ThemeMode, dynamic: Boolean, tv: Boolean, content: @Composable () -> Unit) {
    val dark = when (mode) {
        ThemeMode.System -> tv || isSystemInDarkTheme()
        ThemeMode.Light -> false
        ThemeMode.Dark, ThemeMode.Black -> true
    }
    val context = LocalContext.current
    val base = when {
        dynamic && Build.VERSION.SDK_INT >= 31 -> if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        dark -> Dark
        else -> Light
    }
    val colors = if (mode == ThemeMode.Black) base.black() else base
    MaterialTheme(colorScheme = colors) {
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
