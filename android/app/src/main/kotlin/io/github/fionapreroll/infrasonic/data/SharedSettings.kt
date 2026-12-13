// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import io.github.fionapreroll.infrasonic.core.Settings
import io.github.fionapreroll.infrasonic.core.SettingsAfterglow
import io.github.fionapreroll.infrasonic.core.SettingsOnOpen
import io.github.fionapreroll.infrasonic.core.SettingsScheme
import io.github.fionapreroll.infrasonic.core.SettingsScopeView
import io.github.fionapreroll.infrasonic.core.SettingsShow
import io.github.fionapreroll.infrasonic.core.SettingsTheme
import io.github.fionapreroll.infrasonic.visualizer.SceneScheme

// How the app's own values stand for those of `core::settings` (see UiPrefs), and how an older app's preferences
// move into it.

/** In the order of [ThemeMode]. */
internal val THEMES = listOf(SettingsTheme.SYSTEM, SettingsTheme.LIGHT, SettingsTheme.DARK, SettingsTheme.BLACK)

/** What the player opens with: the last used, the cover, the visualizer in its three sizes. */
internal val OPENINGS = listOf(SettingsOnOpen.LAST, SettingsOnOpen.COVER, SettingsOnOpen.IN_COVER, SettingsOnOpen.LARGE, SettingsOnOpen.FULL)

/** Never, sometimes (the title when a song starts, the battery when low), always. */
internal val SHOWS = listOf(SettingsShow.NEVER, SettingsShow.SOMETIMES, SettingsShow.ALWAYS)

/** In the order of the oscilloscope's views and afterglows on the preset sheet. */
internal val SCOPE_VIEWS = listOf(SettingsScopeView.WAVE, SettingsScopeView.STEREO, SettingsScopeView.XY)
internal val AFTERGLOWS = listOf(SettingsAfterglow.OFF, SettingsAfterglow.SHORT, SettingsAfterglow.LONG)

internal fun SettingsScheme.toScene() = SceneScheme.entries.first { it.name.uppercase() == name }

internal fun SceneScheme.toSettings() = SettingsScheme.valueOf(name.uppercase())

/** In the app's preferences: the settings below are in the core. */
internal const val IN_CORE = "in_core"

/** The keys an older app kept the shared settings under. */
internal val OLD_KEYS = listOf(
    "theme", "dynamic_color", "nav_sections", "nav_album_lists", "wifi_bit_rate", "mobile_bit_rate", "pin_bit_rate",
    "format", "download_wifi_only", "pause_for_others", "offline_mode", "auto_favorites", "speed_music", "speed_spoken",
    "visualizer_updates", "visualizer_seconds", "visualizer_blend", "visualizer_new_on_song", "visualizer_on_open",
    "visualizer_landscape_full", "visualizer_keep_on", "visualizer_second_screen", "visualizer_screen_title",
    "visualizer_rest", "visualizer_touch", "visualizer_title", "visualizer_shade", "visualizer_timeout",
    "visualizer_first_touch_shows", "visualizer_cover", "visualizer_hide_bars", "visualizer_battery",
    "visualizer_bluetooth_battery", "visualizer_hd", "visualizer_fps", "visualizer_show_fps", "visualizer_saver",
    "visualizer_scope_view", "visualizer_afterglow", "visualizer_grid", "visualizer_bold", "visualizer_scope_scheme",
    "visualizer_fall_seconds", "visualizer_fall_scheme", "visualizer_fall_labels", "visualizer_scenes_in_all",
)

/**
 * [base] with the values an older app kept in its preferences ([old], as `SharedPreferences.getAll` gives them), or
 * that app's defaults where it kept none: so a new install starts as the app always did (Opus at 192 kbit/s on mobile
 * data, a TV playing on while another app plays).
 */
internal fun sharedFromPrefs(old: Map<String, *>, base: Settings, tv: Boolean): Settings {
    fun int(key: String, default: Int) = old[key] as? Int ?: default
    fun bool(key: String, default: Boolean) = old[key] as? Boolean ?: default
    fun float(key: String, default: Float) = old[key] as? Float ?: default
    fun string(key: String, default: String) = old[key] as? String ?: default
    fun scheme(key: String, default: SceneScheme) = SceneScheme.entries.getOrElse(int(key, default.ordinal)) { default }.toSettings()
    val theme = ThemeMode.entries.firstOrNull { it.name == string("theme", "") } ?: ThemeMode.System
    return base.copy(
        playback = base.playback.copy(
            maxBitRate = int("wifi_bit_rate", 0).coerceAtLeast(0).toUInt(),
            mobileBitRate = int("mobile_bit_rate", 192).coerceAtLeast(0).toUInt(),
            format = string("format", "opus"),
            pauseForOthers = bool("pause_for_others", !tv),
            speedMusic = float("speed_music", 1f),
            speedSpoken = float("speed_spoken", 1f),
        ),
        appearance = base.appearance.copy(
            theme = THEMES[theme.ordinal],
            dynamicColor = bool("dynamic_color", false),
            navigation = Navigation.decode(string("nav_sections", ""), string("nav_album_lists", "")).ids(),
        ),
        offline = base.offline.copy(
            offlineMode = bool("offline_mode", false),
            wifiOnly = bool("download_wifi_only", true),
            downloadBitRate = int("pin_bit_rate", -1).takeIf { it >= 0 }?.toUInt(),
            autoFavorites = bool("auto_favorites", false),
        ),
        visualizer = base.visualizer.copy(
            collectionUpdates = bool("visualizer_updates", false),
            seconds = int("visualizer_seconds", 30).coerceAtLeast(0).toUInt(),
            blend = int("visualizer_blend", 25).coerceAtLeast(0).toUInt(),
            newOnSong = bool("visualizer_new_on_song", false),
            onOpen = OPENINGS.getOrElse(int("visualizer_on_open", 0)) { SettingsOnOpen.LAST },
            landscapeFull = bool("visualizer_landscape_full", true),
            keepOn = bool("visualizer_keep_on", true),
            secondScreen = bool("visualizer_second_screen", true),
            screenTitle = SHOWS.getOrElse(int("visualizer_screen_title", 1)) { SettingsShow.SOMETIMES },
            rest = int("visualizer_rest", 0).coerceIn(0, 100).toUByte(),
            touch = int("visualizer_touch", 100).coerceIn(0, 100).toUByte(),
            title = int("visualizer_title", 100).coerceIn(0, 100).toUByte(),
            shade = int("visualizer_shade", 40).coerceIn(0, 100).toUByte(),
            timeout = int("visualizer_timeout", 4).coerceIn(1, 60).toUByte(),
            firstTouchShows = bool("visualizer_first_touch_shows", true),
            coverInFull = bool("visualizer_cover", false),
            hideBars = bool("visualizer_hide_bars", true),
            battery = SHOWS.getOrElse(int("visualizer_battery", 1)) { SettingsShow.SOMETIMES },
            bluetoothBattery = bool("visualizer_bluetooth_battery", false),
            hd = bool("visualizer_hd", false),
            fps = int("visualizer_fps", 0).coerceAtLeast(0).toUInt(),
            showFps = bool("visualizer_show_fps", false),
            saver = bool("visualizer_saver", false),
            scopeView = SCOPE_VIEWS.getOrElse(int("visualizer_scope_view", 0)) { SettingsScopeView.WAVE },
            afterglow = AFTERGLOWS.getOrElse(int("visualizer_afterglow", 1)) { SettingsAfterglow.SHORT },
            grid = bool("visualizer_grid", false),
            bold = bool("visualizer_bold", false),
            scopeScheme = scheme("visualizer_scope_scheme", SceneScheme.Phosphor),
            fallSeconds = int("visualizer_fall_seconds", 10).coerceAtLeast(1).toUInt(),
            fallScheme = scheme("visualizer_fall_scheme", SceneScheme.Magma),
            fallLabels = bool("visualizer_fall_labels", true),
            scenesInAll = bool("visualizer_scenes_in_all", true),
        ),
    )
}
