// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import io.github.fionapreroll.infrasonic.ui.VisualizerSize.Full
import io.github.fionapreroll.infrasonic.ui.VisualizerSize.InCover
import io.github.fionapreroll.infrasonic.ui.VisualizerSize.Large
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PlayerViewTest {
    private val inCover = PlayerView(true, InCover)

    @Test
    fun biggerAndSmallerGoOneSizeAtATime() {
        assertEquals(Large, inCover.bigger().shown)
        assertEquals(Full, inCover.bigger().bigger().shown)
        assertEquals(Full, inCover.bigger().bigger().bigger().shown)
        assertEquals(Large, PlayerView(true, Full).smaller()?.shown)
        assertEquals(InCover, PlayerView(true, Large).smaller()?.shown)
        // Nothing is smaller than the cover.
        assertNull(inCover.smaller())
    }

    @Test
    fun turningSidewaysIsFullScreenAndTurningBackTheSizeBefore() {
        val sideways = inCover.turned(landscape = true, auto = true)
        assertEquals(Full, sideways.shown)
        assertEquals(InCover, sideways.turned(landscape = false, auto = true).shown)
        assertEquals(InCover, inCover.turned(landscape = true, auto = false).shown)
        // With the cover, turning changes nothing.
        assertFalse(PlayerView(false, Large).turned(landscape = true, auto = true).sideways)
    }

    @Test
    fun leavingFullScreenReturnsToTheSizeBefore() {
        val sideways = inCover.turned(landscape = true, auto = true)
        assertEquals(PlayerView(true, InCover), sideways.leaveFull())
        assertEquals(PlayerView(true, Large), PlayerView(true, Full).leaveFull())
        // Two fingers together go one size down, also from turned full screen.
        assertEquals(PlayerView(true, Large), sideways.smaller())
    }

    @Test
    fun whileASecondScreenShowsItThePhoneStaysInTheCover() {
        assertEquals(InCover, PlayerView(true, Full).onPhone(casting = true))
        assertEquals(InCover, inCover.turned(landscape = true, auto = true).onPhone(casting = true))
        // Afterwards the size chosen before.
        assertEquals(Full, PlayerView(true, Full).onPhone(casting = false))
        assertEquals(Large, PlayerView(true, Large).onPhone(casting = false))
    }

    @Test
    fun theSettingChoosesWhatThePlayerOpensWith() {
        assertEquals(PlayerView(true, Large), PlayerView.opening(0, lastShown = true, lastSize = 1))
        assertEquals(PlayerView(false, Large), PlayerView.opening(1, lastShown = true, lastSize = 1))
        assertEquals(PlayerView(true, InCover), PlayerView.opening(2, lastShown = false, lastSize = 2))
        assertEquals(PlayerView(true, Full), PlayerView.opening(4, lastShown = false, lastSize = 0))
        assertEquals(InCover, PlayerView.opening(0, lastShown = true, lastSize = 9).size)
    }

    @Test
    fun controlsShowAsTheSlidersSay() {
        val look = OverlayLook(rest = 0f, touch = 1f, title = 0.5f, shade = 0.4f)
        assertEquals(1f, look.controls(awake = true))
        assertEquals(0f, look.controls(awake = false))
        assertTrue(look.tapOnlyShows(awake = false, firstTouchShows = true))
        assertFalse(look.tapOnlyShows(awake = false, firstTouchShows = false))
        assertFalse(look.tapOnlyShows(awake = true, firstTouchShows = true))
        // Dimmed at rest, a tap works at once.
        assertFalse(look.copy(rest = 0.25f).tapOnlyShows(awake = false, firstTouchShows = true))
    }
}
