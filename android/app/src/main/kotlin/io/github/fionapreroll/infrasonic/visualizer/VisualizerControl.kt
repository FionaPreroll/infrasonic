// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import io.github.fionapreroll.infrasonic.core.TvVisualizerCommand
import io.github.fionapreroll.infrasonic.data.Graph

/**
 * The visualizer the user's gestures and buttons control: the TV's while the phone plays there, as the second screen's
 * is controlled from the phone, otherwise this device's own.
 */
object VisualizerControl {
    private val onTv get() = Graph.tv.remote != null

    fun next() = if (onTv) Graph.tv.visualizer(TvVisualizerCommand.Next) else Graph.core.visualizerNext()

    fun previous() = if (onTv) Graph.tv.visualizer(TvVisualizerCommand.Previous) else Graph.core.visualizerPrevious()

    fun show(id: String) = if (onTv) Graph.tv.visualizer(TvVisualizerCommand.Show(id)) else Graph.core.visualizerShow(id)

    fun hold(on: Boolean) = if (onTv) Graph.tv.visualizer(TvVisualizerCommand.Hold(on)) else Graph.core.visualizerHold(on)

    /** The preset on screen. */
    fun preset(): String? = if (onTv) Graph.tv.visualizer.value.first else Graph.core.visualizerPreset()

    fun held(): Boolean = if (onTv) Graph.tv.visualizer.value.second else Graph.core.visualizerHeld()
}
