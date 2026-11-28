// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.components

import org.junit.Assert.assertEquals
import org.junit.Test

class SpectrumScaleTest {
    @Test
    fun bandsSpanTwentyHertzToTwentyKilohertz() {
        assertEquals(20.0, SpectrumScale.freq(0, SPECTRUM_BANDS), 0.5)
        assertEquals(20_000.0, SpectrumScale.freq(SPECTRUM_BANDS - 1, SPECTRUM_BANDS), 400.0)
        assertEquals(1000.0, SpectrumScale.freq(108, 192), 20.0)
    }

    @Test
    fun zeroToMinus66DbFillTheGraphAround1Khz() {
        assertEquals(0f, SpectrumScale.depth(0f, 1000.0), 1e-6f)
        assertEquals(0.5f, SpectrumScale.depth(-33f, 1000.0), 1e-6f)
        assertEquals(1f, SpectrumScale.depth(-66f, 1000.0), 1e-6f)
        assertEquals(1f, SpectrumScale.depth(-120f, 1000.0), 0f)
        assertEquals(0f, SpectrumScale.depth(6f, 1000.0), 0f)
    }

    @Test
    fun musicFallingAboutFourAndAHalfDbAnOctaveLiesLevel() {
        for (octaves in -5..4) {
            val freq = 1000.0 * Math.pow(2.0, octaves.toDouble())
            assertEquals("$freq Hz", 0.5f, SpectrumScale.depth(-33f - 4.5f * octaves, freq), 1e-5f)
        }
    }
}
