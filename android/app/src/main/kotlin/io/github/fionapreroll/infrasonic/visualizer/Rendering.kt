// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import kotlin.math.abs
import kotlin.math.min

/** Longest side of the picture in pixels without HD; the display's scaler enlarges it for free. */
const val MAX_SIDE = 1280

/** Saving energy: 15 frames a second at half the resolution, about an eighth of the work at 30. */
const val SAVER_SIDE = MAX_SIDE / 2
const val SAVER_FPS = 15

/** How the visualizer renders: frames a second, and the longest side of its picture (null: the display's own). */
data class Rendering(val fps: Int, val side: Int?)

/** What the settings make of it: the frame rate and HD chosen, or energy saving instead. */
fun rendering(fps: Int, hd: Boolean, saver: Boolean): Rendering =
    if (saver) Rendering(min(fps, SAVER_FPS), SAVER_SIDE) else Rendering(fps, MAX_SIDE.takeUnless { hd })

/** The frame rates to choose from: 15, 30 and 60, and 90 and 120 where the display runs at them ([refreshRates]). */
fun frameRates(refreshRates: Collection<Float>): List<Int> =
    listOf(15, 30, 60) + listOf(90, 120).filter { fps -> refreshRates.any { abs(it - fps) < 1f } }

/** The screen's brightness, 0 to 1, for a slide that stands at [level]: its square, which looks even to the eye. */
fun screenBrightness(level: Float): Float = (level * level).coerceIn(0.01f, 1f)
