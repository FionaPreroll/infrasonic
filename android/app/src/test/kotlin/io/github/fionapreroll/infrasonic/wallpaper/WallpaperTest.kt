// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.wallpaper

import io.github.fionapreroll.infrasonic.core.PlayState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class WallpaperTest {
    private val look = CoverLook(70, 85, 30)

    @Test
    fun aPictureFillsTheScreenCutEvenly() {
        // a landscape photo on a portrait screen: its full height, the middle of its width
        assertBox(Box(1250f, 0f, 2750f, 3000f), fillCrop(4000, 3000, 1000, 2000))
        // a portrait photo narrower than the screen: its full width, the middle of its height
        assertBox(Box(0f, 250f, 1000f, 1750f), fillCrop(1000, 2000, 2000, 3000))
        assertBox(Box(0f, 0f, 1080f, 2400f), fillCrop(1080, 2400, 1080, 2400))
    }

    @Test
    fun theCoverLiesInTheMiddleAsLargeAsSet() {
        assertBox(Box(162f, 822f, 918f, 1578f), coverBox(1080, 2400, 70))
        assertBox(Box(0f, 660f, 1080f, 1740f), coverBox(1080, 2400, 100))
        // the narrower side counts, in landscape too
        assertBox(Box(700f, 200f, 1300f, 800f), coverBox(2000, 1000, 60))
        // never smaller than a tenth
        assertBox(Box(450f, 450f, 550f, 550f), coverBox(1000, 1000, 5))
    }

    @Test
    fun withoutAChoiceTheMiddleShowsAsLargeAsFits() {
        // a phone (9:20) on a landscape photo: its full height
        assertBox(Box(1325f, 0f, 2675f, 3000f), cropFor(null, 4000, 3000, 0.45f))
        // with parallax half as wide again
        assertBox(Box(987.5f, 0f, 3012.5f, 3000f), cropFor(null, 4000, 3000, 0.675f))
    }

    @Test
    fun aChosenPartKeepsItsMiddleAndHeight() {
        // the left of the photo, half its height, kept as fractions
        val chosen = Box(0f, 750f, 675f, 2250f)
        val saved = cropPref(chosen.toPref(4000, 3000))
        assertBox(chosen, cropFor(saved, 4000, 3000, 0.45f))
        // with parallax wider around the same middle, but within the photo
        assertBox(Box(0f, 750f, 1012.5f, 2250f), cropFor(saved, 4000, 3000, 0.675f))
        // what is not a crop is the middle
        assertNull(cropPref(""))
        assertNull(cropPref("0.5,0.5,0.2,0.9"))
        assertNull(cropPref("a,b,c,d"))
    }

    @Test
    fun aPartMovesAndZoomsWithinThePicture() {
        val crop = cropFor(null, 4000, 3000, 0.45f)
        // dragged far to the right: at the right edge
        assertBox(Box(2650f, 0f, 4000f, 3000f), moveCrop(crop, 5000f, 0f, 1f, 4000, 3000, 0.45f))
        // twice as small around its middle, then moved up: at the top
        assertBox(Box(1662.5f, 0f, 2337.5f, 1500f), moveCrop(crop, 0f, -2000f, 2f, 4000, 3000, 0.45f))
        // never larger than the picture, never smaller than a tenth of it
        assertBox(crop, moveCrop(crop, 0f, 0f, 0.1f, 4000, 3000, 0.45f))
        assertEquals(300f, moveCrop(crop, 0f, 0f, 100f, 4000, 3000, 0.45f).height, 0.5f)
    }

    private fun assertBox(expected: Box, actual: Box) {
        val delta = 0.5f
        assertEquals(expected.left, actual.left, delta)
        assertEquals(expected.top, actual.top, delta)
        assertEquals(expected.right, actual.right, delta)
        assertEquals(expected.bottom, actual.bottom, delta)
    }

    @Test
    fun silenceShowsTheImageAlone() {
        for (state in listOf(null, PlayState.STOPPED, PlayState.PAUSED)) {
            val shows = wallpaperShows(state, "cover-1", true, look, true, 65, 30)
            assertNull(shows.cover)
            assertFalse(shows.visualizer)
        }
    }

    @Test
    fun musicShowsTheCoverAndTheVisualizerAsSwitchedOn() {
        val both = wallpaperShows(PlayState.PLAYING, "cover-1", true, look, true, 65, 30)
        assertEquals("cover-1", both.cover)
        assertTrue(both.visualizer)
        assertEquals(0.65f, both.opacity, 0.001f)
        // between songs too
        assertTrue(wallpaperShows(PlayState.BUFFERING, "cover-1", true, look, true, 65, 30).visualizer)
        val still = wallpaperShows(PlayState.PLAYING, "cover-1", true, look, false, 65, 30)
        assertEquals("cover-1", still.cover)
        assertFalse(still.visualizer)
        assertNull(wallpaperShows(PlayState.PLAYING, "cover-1", false, look, true, 65, 30).cover)
        assertNull(wallpaperShows(PlayState.PLAYING, null, true, look, true, 65, 30).cover)
    }
}
