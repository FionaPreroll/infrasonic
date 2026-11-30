// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TvVisualizerKeyTest {
    @Test
    fun theRemotesKeysWorkTheVisualizer() {
        assertEquals(TvVisualizerKey.Previous, tvVisualizerKey(KeyEvent.KEYCODE_DPAD_LEFT))
        assertEquals(TvVisualizerKey.Next, tvVisualizerKey(KeyEvent.KEYCODE_DPAD_RIGHT))
        assertEquals(TvVisualizerKey.Presets, tvVisualizerKey(KeyEvent.KEYCODE_DPAD_UP))
        assertEquals(TvVisualizerKey.Presets, tvVisualizerKey(KeyEvent.KEYCODE_DPAD_DOWN))
        assertEquals(TvVisualizerKey.Hold, tvVisualizerKey(KeyEvent.KEYCODE_MENU))
        // OK on a remote, a keyboard and a controller
        listOf(KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER, KeyEvent.KEYCODE_BUTTON_A)
            .forEach { assertEquals(TvVisualizerKey.Info, tvVisualizerKey(it)) }
    }

    @Test
    fun backAndTheMediaKeysAreLeftToTheSystem() {
        listOf(KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_HOME, KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, KeyEvent.KEYCODE_MEDIA_FAST_FORWARD)
            .forEach { assertNull(tvVisualizerKey(it)) }
    }
}
