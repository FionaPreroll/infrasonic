// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import io.github.fionapreroll.infrasonic.core.Afterglow
import io.github.fionapreroll.infrasonic.core.CoverColours
import io.github.fionapreroll.infrasonic.core.OscilloscopeSettings
import io.github.fionapreroll.infrasonic.core.OscilloscopeView
import io.github.fionapreroll.infrasonic.core.VisualizerScheme
import io.github.fionapreroll.infrasonic.core.WaterfallSettings
import io.github.fionapreroll.infrasonic.core.VisualizerSettings
import io.github.fionapreroll.infrasonic.core.coverColours
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.data.UiPrefs
import io.github.fionapreroll.infrasonic.playback.OutputDevice
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The colour schemes of the oscilloscope and the waterfall, as the preset sheet shows them; the last takes the cover's. */
enum class SceneScheme { Phosphor, Amber, Ice, Fire, Magma, Viridis, Rainbow, Gray, Cover }

fun SceneScheme.toCore(cover: CoverColours?): VisualizerScheme = when (this) {
    SceneScheme.Phosphor -> VisualizerScheme.Phosphor
    SceneScheme.Amber -> VisualizerScheme.Amber
    SceneScheme.Ice -> VisualizerScheme.Ice
    SceneScheme.Fire -> VisualizerScheme.Fire
    SceneScheme.Magma -> VisualizerScheme.Magma
    SceneScheme.Viridis -> VisualizerScheme.Viridis
    SceneScheme.Rainbow -> VisualizerScheme.Rainbow
    SceneScheme.Gray -> VisualizerScheme.Gray
    SceneScheme.Cover -> cover?.let { VisualizerScheme.Cover(it.dark, it.bright) } ?: VisualizerScheme.Gray
}

private fun scheme(index: Int) = SceneScheme.entries.getOrElse(index) { SceneScheme.Gray }

/**
 * The visualizer's settings as [prefs] keep them, at [fps] with pictures at most [side] pixels long (null: the
 * window's size), for the display's [hz], the delay of [device] and [cover]'s colours for the cover scheme.
 */
fun visualizerSettings(prefs: UiPrefs, device: OutputDevice, fps: Int, side: Int?, hz: Float, cover: CoverColours?): VisualizerSettings {
    val (oscilloscope, waterfall) = sceneSettings(prefs, cover)
    return VisualizerSettings(
        fps.toUInt(),
        hz,
        prefs.visualizerSeconds.value.toFloat(),
        prefs.visualizerBlend.value / 10f,
        visualizerDelay(prefs.visualizerDelays.value, device).toUInt(),
        oscilloscope,
        waterfall,
        (side ?: 0).toUInt(),
    )
}

/** The colours of the cover [id] for the cover scheme. */
suspend fun coverColoursOf(id: String): CoverColours? = Graph.covers.bitmap(id, 96)?.let { b ->
    withContext(Dispatchers.Default) {
        coverColours(IntArray(b.width * b.height).also { b.getPixels(it, 0, b.width, 0, 0, b.width, b.height) }.toList())
    }
}

/** The scenes' settings as [prefs] keep them, with [cover]'s colours for the cover scheme. */
fun sceneSettings(prefs: UiPrefs, cover: CoverColours?): Pair<OscilloscopeSettings, WaterfallSettings> =
    OscilloscopeSettings(
        OscilloscopeView.entries.getOrElse(prefs.visualizerScopeView.value) { OscilloscopeView.WAVE },
        Afterglow.entries.getOrElse(prefs.visualizerAfterglow.value) { Afterglow.SHORT },
        prefs.visualizerGrid.value,
        prefs.visualizerBold.value,
        scheme(prefs.visualizerScopeScheme.value).toCore(cover),
    ) to WaterfallSettings(prefs.visualizerFallSeconds.value.toFloat(), scheme(prefs.visualizerFallScheme.value).toCore(cover))
