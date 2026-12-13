// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import io.github.fionapreroll.infrasonic.core.Infrasonic
import io.github.fionapreroll.infrasonic.core.SettingsOnOpen
import io.github.fionapreroll.infrasonic.core.SettingsScheme
import io.github.fionapreroll.infrasonic.core.SettingsShow
import io.github.fionapreroll.infrasonic.core.SettingsTheme
import io.github.fionapreroll.infrasonic.core.defaultSettings
import io.github.fionapreroll.infrasonic.visualizer.SceneScheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The settings an older app kept in its preferences, moved into `core::settings` (UiPrefs does it once). */
class SharedSettingsTest {
    @get:Rule
    val tmp = TemporaryFolder()

    @Test
    fun aNewInstallStartsAsTheAppAlwaysDid() {
        val s = sharedFromPrefs(emptyMap<String, Any>(), defaultSettings(), tv = false)
        assertEquals(192u, s.playback.mobileBitRate)
        assertEquals("opus", s.playback.format)
        assertTrue(s.playback.pauseForOthers)
        // The visualizer's defaults were the app's before the core had them.
        assertEquals(defaultSettings().visualizer, s.visualizer)
        assertEquals(defaultSettings().appearance, s.appearance)
        // A TV plays on while its home screen plays live TV.
        assertFalse(sharedFromPrefs(emptyMap<String, Any>(), defaultSettings(), tv = true).playback.pauseForOthers)
    }

    @Test
    fun theOldValuesAreTakenOver() {
        val old = mapOf(
            "theme" to "Black",
            "nav_sections" to "songs,-albums",
            "nav_album_lists" to "-random",
            "wifi_bit_rate" to 320,
            "pin_bit_rate" to -1,
            "speed_spoken" to 1.5f,
            "offline_mode" to true,
            "visualizer_on_open" to 3,
            "visualizer_battery" to 2,
            "visualizer_scope_scheme" to SceneScheme.Ice.ordinal,
            "visualizer_fall_scheme" to SceneScheme.Cover.ordinal,
            "visualizer_seconds" to 0,
            // Written by something else: ignored.
            "visualizer_fps" to "fast",
        )
        val s = sharedFromPrefs(old, defaultSettings(), tv = false)
        assertEquals(SettingsTheme.BLACK, s.appearance.theme)
        assertEquals(listOf("songs", "-albums"), s.appearance.navigation.sections.take(2))
        assertEquals("-random", s.appearance.navigation.albumLists[0])
        assertEquals(320u, s.playback.maxBitRate)
        assertNull(s.offline.downloadBitRate)
        assertEquals(1.5f, s.playback.speedSpoken)
        assertTrue(s.offline.offlineMode)
        assertEquals(SettingsOnOpen.LARGE, s.visualizer.onOpen)
        assertEquals(SettingsShow.ALWAYS, s.visualizer.battery)
        assertEquals(SettingsScheme.ICE, s.visualizer.scopeScheme)
        assertEquals(SettingsScheme.COVER, s.visualizer.fallScheme)
        assertEquals(0u, s.visualizer.seconds)
        assertEquals(0u, s.visualizer.fps)
    }

    /** The core keeps them, so they are there after a restart; each value in its range. */
    @Test
    fun theCoreKeepsThem() {
        val dir = tmp.root.path
        val first = Infrasonic("$dir/data", "$dir/cache")
        val s = sharedFromPrefs(mapOf("theme" to "Light", "visualizer_timeout" to 4), first.settings(), tv = false)
        first.setSettings(s.copy(visualizer = s.visualizer.copy(fps = 1000u)))
        val again = Infrasonic("$dir/data", "$dir/cache").settings()
        assertEquals(SettingsTheme.LIGHT, again.appearance.theme)
        assertEquals(120u, again.visualizer.fps)
        assertEquals(s.copy(visualizer = s.visualizer.copy(fps = 120u)), again)
    }
}
