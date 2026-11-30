// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

/** How big the visualizer is in the player: in the cover's square, from the top to the controls, or full screen. */
enum class VisualizerSize { InCover, Large, Full }

/**
 * What the player shows where the cover is: the cover, or the [visualizer] at [size]. [sideways] is full screen
 * because the phone was turned on its side; turning it back returns to [size].
 */
data class PlayerView(val visualizer: Boolean, val size: VisualizerSize, val sideways: Boolean = false) {
    /** The size on screen. */
    val shown: VisualizerSize get() = if (sideways) VisualizerSize.Full else size

    /**
     * The size on the phone: [shown], but in the cover while a second screen shows the visualizer ([casting]); the
     * phone then shows the cover, with the visualizer bar as the remote.
     */
    fun onPhone(casting: Boolean): VisualizerSize = if (casting) VisualizerSize.InCover else shown

    /** One size bigger (⤢, two fingers apart). */
    fun bigger(): PlayerView = when (shown) {
        VisualizerSize.InCover -> copy(size = VisualizerSize.Large)
        VisualizerSize.Large -> copy(size = VisualizerSize.Full)
        VisualizerSize.Full -> this
    }

    /** One size smaller (two fingers together), or null in the cover. */
    fun smaller(): PlayerView? = when (shown) {
        VisualizerSize.InCover -> null
        VisualizerSize.Large -> copy(size = VisualizerSize.InCover)
        VisualizerSize.Full -> copy(size = VisualizerSize.Large, sideways = false)
    }

    /** Out of full screen, back to the size before (⤡, Back). */
    fun leaveFull(): PlayerView = when {
        sideways && size != VisualizerSize.Full -> copy(sideways = false)
        else -> copy(size = VisualizerSize.Large, sideways = false)
    }

    /** The phone turned: on its side, full screen if [auto] (and the visualizer shows); upright, the size before. */
    fun turned(landscape: Boolean, auto: Boolean): PlayerView = copy(sideways = landscape && auto && visualizer)

    companion object {
        /** The view when the player opens, by the setting [onOpen] (0 the last used, 1 cover, 2–4 the sizes). */
        fun opening(onOpen: Int, lastShown: Boolean, lastSize: Int): PlayerView = when (onOpen) {
            1 -> PlayerView(false, size(lastSize))
            in 2..4 -> PlayerView(true, VisualizerSize.entries[onOpen - 2])
            else -> PlayerView(lastShown, size(lastSize))
        }

        fun size(index: Int): VisualizerSize = VisualizerSize.entries.getOrElse(index) { VisualizerSize.InCover }
    }
}

/**
 * How much the controls over the visualizer show (0–1): [rest] after a while, [touch] after a touch, the title and the
 * visualizer bar [title] times that, and the shade behind them [shade] times that.
 */
data class OverlayLook(val rest: Float, val touch: Float, val title: Float, val shade: Float) {
    fun controls(awake: Boolean): Float = if (awake) touch else rest

    /** Whether a tap on the controls only shows them: they are invisible, and the setting says so. */
    fun tapOnlyShows(awake: Boolean, firstTouchShows: Boolean): Boolean = firstTouchShows && controls(awake) == 0f
}
