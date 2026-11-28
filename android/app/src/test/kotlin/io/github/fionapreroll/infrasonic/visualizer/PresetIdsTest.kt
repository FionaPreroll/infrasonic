// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import org.junit.Assert.assertEquals
import org.junit.Test

class PresetIdsTest {
    @Test
    fun aPresetIsNamedByItsFileWithoutTheExtension() {
        assertEquals("Fiery Swirl", presetName("Fractal/Fiery Swirl.milk"))
        assertEquals("loose", presetName("loose.MILK"))
        assertEquals("a.b", presetName("Deep/Down/a.b.milk"))
    }
}
