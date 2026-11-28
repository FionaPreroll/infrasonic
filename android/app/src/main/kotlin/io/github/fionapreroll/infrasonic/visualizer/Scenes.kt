// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import io.github.fionapreroll.infrasonic.core.Afterglow
import io.github.fionapreroll.infrasonic.core.OscilloscopeSettings
import io.github.fionapreroll.infrasonic.core.OscilloscopeView
import io.github.fionapreroll.infrasonic.core.VisualizerScheme
import io.github.fionapreroll.infrasonic.core.WaterfallSettings
import io.github.fionapreroll.infrasonic.data.UiPrefs
import kotlin.math.max
import kotlin.math.roundToInt

/** The colour schemes of the oscilloscope and the waterfall, as the preset sheet shows them; the last takes the cover's. */
enum class SceneScheme { Phosphor, Amber, Ice, Fire, Magma, Viridis, Rainbow, Gray, Cover }

/** Two colours of a cover, as 0xRRGGBB: a dark one from its shadows and a bright one from its most colourful light. */
data class CoverColours(val dark: Int, val bright: Int)

fun SceneScheme.toCore(cover: CoverColours?): VisualizerScheme = when (this) {
    SceneScheme.Phosphor -> VisualizerScheme.Phosphor
    SceneScheme.Amber -> VisualizerScheme.Amber
    SceneScheme.Ice -> VisualizerScheme.Ice
    SceneScheme.Fire -> VisualizerScheme.Fire
    SceneScheme.Magma -> VisualizerScheme.Magma
    SceneScheme.Viridis -> VisualizerScheme.Viridis
    SceneScheme.Rainbow -> VisualizerScheme.Rainbow
    SceneScheme.Gray -> VisualizerScheme.Gray
    SceneScheme.Cover -> cover?.let { VisualizerScheme.Cover(it.dark.toUInt(), it.bright.toUInt()) } ?: VisualizerScheme.Gray
}

private fun scheme(index: Int) = SceneScheme.entries.getOrElse(index) { SceneScheme.Gray }

/** The scenes' settings as [prefs] keep them, with [cover]'s colours for the cover scheme. */
fun sceneSettings(prefs: UiPrefs, cover: CoverColours?): Pair<OscilloscopeSettings, WaterfallSettings> =
    OscilloscopeSettings(
        OscilloscopeView.entries.getOrElse(prefs.visualizerScopeView.value) { OscilloscopeView.WAVE },
        Afterglow.entries.getOrElse(prefs.visualizerAfterglow.value) { Afterglow.SHORT },
        prefs.visualizerGrid.value,
        prefs.visualizerBold.value,
        scheme(prefs.visualizerScopeScheme.value).toCore(cover),
    ) to WaterfallSettings(prefs.visualizerFallSeconds.value.toFloat(), scheme(prefs.visualizerFallScheme.value).toCore(cover))

/**
 * The colours of a cover from its [pixels] (ARGB): the dark one from the darker half, the bright one from the most
 * colourful quarter of the lighter half, each brought to a fixed brightness so that the scheme runs from dark to
 * bright on any cover.
 */
fun coverColours(pixels: IntArray): CoverColours {
    fun lum(c: Int) = 0.3 * (c shr 16 and 255) + 0.59 * (c shr 8 and 255) + 0.11 * (c and 255)
    fun chroma(c: Int) = maxOf(c shr 16 and 255, c shr 8 and 255, c and 255) - minOf(c shr 16 and 255, c shr 8 and 255, c and 255)
    val sorted = pixels.sortedBy(::lum)
    val half = sorted.size / 2
    val light = sorted.drop(half).sortedByDescending(::chroma)
    return CoverColours(
        dark = mean(sorted.take(max(half, 1)), 90),
        bright = mean(light.take(max(light.size / 4, 1)), 255),
    )
}

/** The mean colour of [pixels], scaled so that its strongest channel is [top]; gray if there are none or all black. */
private fun mean(pixels: List<Int>, top: Int): Int {
    if (pixels.isEmpty()) return gray(top)
    val sums = IntArray(3)
    for (c in pixels) {
        sums[0] += c shr 16 and 255
        sums[1] += c shr 8 and 255
        sums[2] += c and 255
    }
    val strongest = sums.max()
    if (strongest == 0) return gray(top)
    val (r, g, b) = sums.map { (it.toDouble() / strongest * top).roundToInt() }
    return (r shl 16) or (g shl 8) or b
}

private fun gray(v: Int) = (v shl 16) or (v shl 8) or v
