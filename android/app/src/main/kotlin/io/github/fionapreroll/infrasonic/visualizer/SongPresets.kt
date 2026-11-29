// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import io.github.fionapreroll.infrasonic.data.Graph

/** The presets given to songs: the visualizer shows the song's own and holds it while the song plays. */
object SongPresets {
    /** The visualizer holds a song's preset, to let go when another song starts. */
    private var holding = false

    /**
     * [song] plays (or the visualizer has just come up for it): its own preset, held; otherwise the next one if
     * [next] and nothing is held.
     */
    fun playing(song: String?, next: Boolean) {
        val core = Graph.core
        val library = Graph.presetLibrary.state.value
        val preset = song?.let { library.songs[it] }?.takeIf { it in Presets.ids.value && it !in library.skipped }
        if (preset != null) {
            holding = holding || !core.visualizerHeld()
            core.visualizerShow(preset)
            core.visualizerHold(true)
            return
        }
        if (holding) core.visualizerHold(false)
        holding = false
        if (next && !core.visualizerHeld()) core.visualizerNext()
    }

    /** The user held the preset or let it go: that stays as it is when the song ends. */
    fun byHand() {
        holding = false
    }
}
