// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class GesturesTest {
    @Test
    fun aDraggedRowScrollsTheListOnlyWhereItLeavesIt() {
        // Rows 100 px high in a list 1000 px high, for a second.
        fun scroll(top: Float) = edgeScroll(top, 100f, 1000f, 1f)
        assertEquals(0f, scroll(0f))
        assertEquals(0f, scroll(900f))
        assertEquals(0f, scroll(450f))
        // Faster the further it is out, up to 15 rows a second from half of it on.
        assertTrue(scroll(-10f) < 0f && scroll(-10f) > scroll(-40f))
        assertEquals(-1500f, scroll(-50f))
        assertEquals(-1500f, scroll(-400f))
        assertTrue(scroll(910f) > 0f && scroll(910f) < scroll(940f))
        assertEquals(1500f, scroll(950f))
        assertEquals(750f, edgeScroll(950f, 100f, 1000f, 0.5f))
    }

    @Test
    fun aSwipeQueuesOnlyWhenFarOrFastEnough() {
        // Left (the next song: play next), right (add to queue), on a row 1000 px wide.
        assertEquals(1, swipeStep(-400f, 1000f, 0f))
        assertEquals(-1, swipeStep(400f, 1000f, 0f))
        assertEquals(0, swipeStep(200f, 1000f, 500f))
        assertEquals(-1, swipeStep(100f, 1000f, 2000f))
    }
}
