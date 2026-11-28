// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import io.github.fionapreroll.infrasonic.playback.OutputDevice
import io.github.fionapreroll.infrasonic.playback.OutputKind
import org.junit.Assert.assertEquals
import org.junit.Test

class DelaysTest {
    private val headphones = OutputDevice("bt:Headphones", OutputKind.Bluetooth, "Headphones")
    private val speaker = OutputDevice.SPEAKER

    @Test
    fun bluetoothStartsLaterThanTheSpeaker() {
        assertEquals(200, visualizerDelay("", headphones))
        assertEquals(0, visualizerDelay("", speaker))
    }

    @Test
    fun eachOutputKeepsItsOwnDelay() {
        val saved = withVisualizerDelay(withVisualizerDelay("", headphones, 120), speaker, 40)
        assertEquals(120, visualizerDelay(saved, headphones))
        assertEquals(40, visualizerDelay(saved, speaker))
        assertEquals(0, visualizerDelay(withVisualizerDelay(saved, headphones, 0), headphones))
        assertEquals(MAX_DELAY_MS, visualizerDelay(withVisualizerDelay(saved, speaker, 9999), speaker))
    }
}
