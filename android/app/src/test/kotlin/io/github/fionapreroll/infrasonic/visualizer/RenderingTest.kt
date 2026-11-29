// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class RenderingTest {
    @Test
    fun savingEnergyTakesTheFrameRateAndResolutionDown() {
        assertEquals(Rendering(60, MAX_SIDE), rendering(60, hd = false, saver = false))
        assertEquals(Rendering(120, null), rendering(120, hd = true, saver = false))
        assertEquals(Rendering(SAVER_FPS, SAVER_SIDE), rendering(120, hd = true, saver = true))
    }

    @Test
    fun ninetyAndHundredTwentyOnlyWhereTheDisplayRunsAtThem() {
        assertEquals(listOf(15, 30, 60), frameRates(listOf(60f)))
        assertEquals(listOf(15, 30, 60, 120), frameRates(listOf(60.000004f, 119.99999f)))
        assertEquals(listOf(15, 30, 60, 90, 120), frameRates(listOf(60f, 90f, 120f)))
    }

    @Test
    fun brightnessRisesSlowlyAtTheBottomAndNeverGoesBlack() {
        assertEquals(0.01f, screenBrightness(0f))
        assertEquals(0.25f, screenBrightness(0.5f), 1e-6f)
        assertEquals(1f, screenBrightness(1f))
        assertTrue(screenBrightness(0.2f) < 0.2f)
    }
}
