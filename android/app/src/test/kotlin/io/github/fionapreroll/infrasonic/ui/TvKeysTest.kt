// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import android.view.KeyEvent
import io.github.fionapreroll.infrasonic.ui.components.eqKeyStep
import io.github.fionapreroll.infrasonic.ui.components.keyMoveTarget
import io.github.fionapreroll.infrasonic.ui.components.sliderKeyStep
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** What the keys of a remote and a game controller do outside the visualizer. */
class TvKeysTest {
    @Test
    fun aControllersButtonsPlay() {
        assertEquals(ControllerKey.Previous, controllerKey(KeyEvent.KEYCODE_BUTTON_L1))
        assertEquals(ControllerKey.Next, controllerKey(KeyEvent.KEYCODE_BUTTON_R1))
        assertEquals(ControllerKey.Rewind, controllerKey(KeyEvent.KEYCODE_BUTTON_L2))
        assertEquals(ControllerKey.Forward, controllerKey(KeyEvent.KEYCODE_BUTTON_R2))
        assertEquals(ControllerKey.PlayPause, controllerKey(KeyEvent.KEYCODE_BUTTON_START))
        assertEquals(ControllerKey.Search, controllerKey(KeyEvent.KEYCODE_SEARCH))
        // A and B are OK and Back by Android; the arrows and the media keys are the screen's and the session's.
        listOf(KeyEvent.KEYCODE_BUTTON_A, KeyEvent.KEYCODE_BUTTON_B, KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_MEDIA_NEXT)
            .forEach { assertNull(controllerKey(it)) }
    }

    @Test
    fun sideToSideMovesASliderInSteps() {
        assertEquals(55f, sliderKeyStep(KeyEvent.KEYCODE_DPAD_RIGHT, 50f, 0f..100f, 5f)!!, 0f)
        assertEquals(45f, sliderKeyStep(KeyEvent.KEYCODE_DPAD_LEFT, 50f, 0f..100f, 5f)!!, 0f)
        // not past either end
        assertEquals(100f, sliderKeyStep(KeyEvent.KEYCODE_DPAD_RIGHT, 98f, 0f..100f, 5f)!!, 0f)
        assertEquals(-15f, sliderKeyStep(KeyEvent.KEYCODE_DPAD_LEFT, -14.8f, -15f..15f, 0.5f)!!, 0f)
        // Up and down leave the slider.
        assertNull(sliderKeyStep(KeyEvent.KEYCODE_DPAD_UP, 50f, 0f..100f, 5f))
    }

    @Test
    fun theEqualizerMovesInHalfDecibels() {
        assertEquals(1.5f, eqKeyStep(KeyEvent.KEYCODE_DPAD_RIGHT, 1f, knob = false)!!, 0f)
        assertEquals(-0.5f, eqKeyStep(KeyEvent.KEYCODE_DPAD_LEFT, 0f, knob = false)!!, 0f)
        assertEquals(12f, eqKeyStep(KeyEvent.KEYCODE_DPAD_RIGHT, 12f, knob = false)!!, 0f)
        // A slider leaves ▲ ▼ to the page; a knob taken hold of turns with them too.
        assertNull(eqKeyStep(KeyEvent.KEYCODE_DPAD_UP, 0f, knob = false))
        assertEquals(0.5f, eqKeyStep(KeyEvent.KEYCODE_DPAD_UP, 0f, knob = true)!!, 0f)
        assertEquals(-0.5f, eqKeyStep(KeyEvent.KEYCODE_DPAD_DOWN, 0f, knob = true)!!, 0f)
        assertNull(eqKeyStep(KeyEvent.KEYCODE_DPAD_CENTER, 0f, knob = true))
    }

    @Test
    fun quickPressesStepOnBeforeTheLevelShows() {
        val keys = KeyLevel(0f)
        // Two presses before the next frame: the second starts where the first went.
        keys.level = eqKeyStep(KeyEvent.KEYCODE_DPAD_RIGHT, keys.level, knob = false)!!
        keys.show(0f)
        keys.level = eqKeyStep(KeyEvent.KEYCODE_DPAD_LEFT, keys.level, knob = false)!!
        assertEquals(0f, keys.level, 0f)
        // A level set otherwise (a finger, a preset) is where the next key starts.
        keys.show(3f)
        assertEquals(3f, keys.level, 0f)
    }

    @Test
    fun aRowMovesOneAtATimeAndStopsAtTheEnds() {
        assertEquals(1, keyMoveTarget(0, 1, 3))
        assertEquals(1, keyMoveTarget(2, -1, 3))
        assertNull(keyMoveTarget(0, -1, 3))
        assertNull(keyMoveTarget(2, 1, 3))
        // A row that is gone from the list
        assertNull(keyMoveTarget(-1, 1, 3))
    }
}
