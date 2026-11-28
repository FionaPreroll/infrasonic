// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import io.github.fionapreroll.infrasonic.core.VisualizerScheme
import io.github.fionapreroll.infrasonic.ui.screens.frequencyAt
import org.junit.Assert.assertEquals
import org.junit.Test

class ScenesTest {
    private fun argb(r: Int, g: Int, b: Int) = (0xFF shl 24) or (r shl 16) or (g shl 8) or b

    @Test
    fun aCoverGivesADarkColourFromItsShadowsAndABrightOneFromItsMostColourfulLight() {
        // dark blue shadows; in the light, a little strong red among much pale gray
        val pixels = IntArray(50) { argb(10, 10, 40) } + IntArray(40) { argb(200, 200, 200) } + IntArray(10) { argb(250, 40, 20) }
        val c = coverColours(pixels)
        assertEquals(0x17_17_5A, c.dark) // blue, brought to 90
        assertEquals(255, c.bright shr 16 and 255)
        assertEquals(true, (c.bright shr 8 and 255) < 128 && (c.bright and 255) < 128)
        // all black still gives colours, gray ones
        assertEquals(CoverColours(0x5A5A5A, 0xFFFFFF), coverColours(IntArray(4) { argb(0, 0, 0) }))
    }

    @Test
    fun theCoverSchemeIsGrayUntilTheCoverIsKnown() {
        assertEquals(VisualizerScheme.Gray, SceneScheme.Cover.toCore(null))
        assertEquals(VisualizerScheme.Cover(0x102030u, 0xF0E0D0u), SceneScheme.Cover.toCore(CoverColours(0x102030, 0xF0E0D0)))
        assertEquals(VisualizerScheme.Magma, SceneScheme.Magma.toCore(null))
    }

    @Test
    fun theWaterfallsLabelsSitOnALogarithmicScale() {
        assertEquals(0f, frequencyAt(20), 1e-6f)
        assertEquals(1f, frequencyAt(20_000), 1e-6f)
        assertEquals(1f / 3, frequencyAt(200), 1e-6f)
    }
}
