// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalConfiguration

/**
 * How much room the window has (docs/design.md, Layout): compact below 600 dp with the bottom bar, medium up to
 * 1024 dp with a rail, expanded beyond with the sections by name. It follows the window, not the kind of device.
 */
enum class Width { Compact, Medium, Expanded }

@Composable
fun windowWidth(): Width {
    val w = LocalConfiguration.current.screenWidthDp
    return when {
        w < 600 -> Width.Compact
        w < 1024 -> Width.Medium
        else -> Width.Expanded
    }
}

/** Wide and low, a phone on its side: the player puts the cover beside the controls instead of shrinking both. */
@Composable
fun wideAndLow(): Boolean {
    val c = LocalConfiguration.current
    return c.screenWidthDp > c.screenHeightDp && c.screenHeightDp < 480
}

/** Room for two columns where a list and its detail fit side by side: an album's cover beside its songs. */
@Composable
fun twoColumns(): Boolean {
    val c = LocalConfiguration.current
    return c.screenWidthDp >= 600 && c.screenWidthDp > c.screenHeightDp
}
