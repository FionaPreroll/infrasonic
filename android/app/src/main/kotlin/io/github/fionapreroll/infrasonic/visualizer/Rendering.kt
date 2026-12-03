// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import kotlin.math.abs
import kotlin.math.min

/** Longest side of the picture in pixels without HD; the display's scaler enlarges it for free. */
const val MAX_SIDE = 1280

/** Saving energy: 15 frames a second at half the resolution, about an eighth of the work at 30 (also instead of Auto). */
const val SAVER_SIDE = MAX_SIDE / 2
const val SAVER_FPS = 15

/**
 * How the visualizer renders: frames a second ([AUTO]: as the visualizer finds best for each preset), and the longest
 * side of its picture (null: the display's own).
 */
data class Rendering(val fps: Int, val side: Int?)

/** What the settings make of it: the frame rate and HD chosen, or energy saving instead. */
fun rendering(fps: Int, hd: Boolean, saver: Boolean): Rendering =
    if (saver) Rendering(if (fps == AUTO) SAVER_FPS else min(fps, SAVER_FPS), SAVER_SIDE) else Rendering(fps, MAX_SIDE.takeUnless { hd })

/** The frame rate setting for Auto. */
const val AUTO = 0

/**
 * The frame rates to choose from: [AUTO], 15, 20, 30 and 60, and where the display runs at them ([refreshRates]) 90
 * and 120.
 * 24 only where the display runs at a multiple of it, from 48 Hz up: at 60 Hz its frames would stand alternately two
 * and three refreshes long, which looks less even than 20.
 */
fun frameRates(refreshRates: Collection<Float>): List<Int> {
    fun runsAt(hz: Int) = refreshRates.any { abs(it - hz) < 1f }
    val film = listOf(48, 72, 96, 120, 144).any(::runsAt)
    return listOf(AUTO, 15, 20) + listOfNotNull(24.takeIf { film }) + listOf(30, 60) + listOf(90, 120).filter(::runsAt)
}

/** The screen's brightness, 0 to 1, for a slide that stands at [level]: its square, which looks even to the eye. */
fun screenBrightness(level: Float): Float = (level * level).coerceIn(0.01f, 1f)
