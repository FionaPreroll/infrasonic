// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toPixelMap
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.fionapreroll.infrasonic.playback.EQ_BANDS
import io.github.fionapreroll.infrasonic.ui.components.EqGraph
import io.github.fionapreroll.infrasonic.ui.components.GraphSpectrum
import io.github.fionapreroll.infrasonic.ui.components.SPECTRUM_BANDS
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** The spectrum fills the graph from below up to its level, behind the equalizer's curve. */
@RunWith(AndroidJUnit4::class)
class EqSpectrumTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun theSpectrumFillsTheGraphBelowItsLevel() {
        val flat = List(EQ_BANDS) { 0f }
        // -33 dBFS at 1 kHz is the middle of the graph's height.
        val levels = List(SPECTRUM_BANDS) { -33f }
        compose.setContent {
            MaterialTheme(darkColorScheme()) {
                Column {
                    Box(Modifier.testTag("plain")) { EqGraph(flat, true, null, null, {}, { _, _ -> }, "plain") }
                    Box(Modifier.testTag("spectrum")) {
                        EqGraph(flat, true, null, null, {}, { _, _ -> }, "spectrum", spectrum = GraphSpectrum(levels, null, false, 0f, 1f))
                    }
                }
            }
        }
        val plain = compose.onNodeWithTag("plain").captureToImage().toPixelMap()
        val spectrum = compose.onNodeWithTag("spectrum").captureToImage().toPixelMap()
        // Middle of the plot, a little above its bottom and near its top (see EqGraph's Plot).
        val x = plain.width / 2 + 12
        val low = plain.height * 3 / 4
        val high = plain.height / 7
        assertNotEquals("the spectrum shows below its level", plain[x, low], spectrum[x, low])
        assertEquals("nothing above it", plain[x, high], spectrum[x, high])
    }
}
