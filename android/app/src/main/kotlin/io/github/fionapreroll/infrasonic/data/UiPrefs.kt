// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import android.content.Context
import androidx.core.content.edit
import io.github.fionapreroll.infrasonic.ui.isTv
import io.github.fionapreroll.infrasonic.visualizer.SceneScheme
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

enum class ThemeMode { System, Light, Dark, Black }

/** App settings that the Rust core does not keep (theme, network dependent quality, ...). */
class UiPrefs(context: Context) {
    private val sp = context.getSharedPreferences("ui", Context.MODE_PRIVATE)

    private fun <T> pref(key: String, read: () -> T, write: (T) -> Unit): Pref<T> = Pref(read(), key, write)

    inner class Pref<T>(initial: T, val key: String, private val write: (T) -> Unit) {
        private val state = MutableStateFlow(initial)
        val flow: StateFlow<T> = state.asStateFlow()
        var value: T
            get() = state.value
            set(v) {
                write(v)
                state.value = v
            }
    }

    private fun intPref(key: String, default: Int) =
        pref(key, { sp.getInt(key, default) }) { v -> sp.edit { putInt(key, v) } }

    private fun boolPref(key: String, default: Boolean) =
        pref(key, { sp.getBoolean(key, default) }) { v -> sp.edit { putBoolean(key, v) } }

    private fun stringPref(key: String, default: String) =
        pref(key, { sp.getString(key, default) ?: default }) { v -> sp.edit { putString(key, v) } }

    val theme = pref(
        "theme",
        { runCatching { ThemeMode.valueOf(sp.getString("theme", null) ?: "") }.getOrDefault(ThemeMode.System) },
    ) { v -> sp.edit { putString("theme", v.name) } }
    val dynamicColor = boolPref("dynamic_color", false)

    /** The sections and album lists, in the user's order (NAV-config). */
    val navigation = pref(
        "navigation",
        { Navigation.decode(sp.getString("nav_sections", "") ?: "", sp.getString("nav_album_lists", "") ?: "") },
    ) { v ->
        sp.edit {
            putString("nav_sections", v.encodeSections())
            putString("nav_album_lists", v.encodeAlbumLists())
        }
    }

    /** Fade between pages; off switches pages without animation. */
    val pageTransitions = boolPref("page_transitions", true)

    /** Kbit/s, 0 = original file. */
    val wifiBitRate = intPref("wifi_bit_rate", 0)
    val mobileBitRate = intPref("mobile_bit_rate", 192)

    /** Kbit/s for downloads; -1 = same as streaming over Wi-Fi. */
    val pinBitRate = intPref("pin_bit_rate", -1)

    /** Transcoding format, "" lets the server choose. */
    val format = stringPref("format", "opus")
    val downloadOnWifiOnly = boolPref("download_wifi_only", true)

    /**
     * Other apps that play pause the music (Android's rule). Not on TVs: their home screen plays live TV as soon as
     * the user leaves the app.
     */
    val pauseForOthers = boolPref("pause_for_others", !context.isTv())

    /** The relay for TVs is switched on: it starts again with the app, after an update and after a restart. */
    val relay = boolPref("relay", false)

    /** The live wallpaper shows the visualizer while music plays; off, only its still picture (the widget's toggle). */
    val wallpaperVisualizer = boolPref("wallpaper_visualizer", true)

    /** Use only downloaded songs, even with a connection. */
    val offlineMode = boolPref("offline_mode", false)

    /** The app plays local music only, without a server (chosen at the first start, or the last server was deleted). */
    val localOnly = boolPref("local_only", false)

    /** How the Local tab shows the library: folders, artists, albums or songs. */
    val localView = intPref("local_view", 1)

    /** The order of the Local tab's albums and songs ([io.github.fionapreroll.infrasonic.core.LocalOrder]). */
    val localAlbumOrder = intPref("local_album_order", 0)
    val localSongOrder = intPref("local_song_order", 0)

    private fun floatPref(key: String, default: Float) =
        pref(key, { sp.getFloat(key, default) }) { v -> sp.edit { putFloat(key, v) } }

    /** Playback speed for music and for spoken word (podcasts, audio books). */
    val speedMusic = floatPref("speed_music", 1f)
    val speedSpoken = floatPref("speed_spoken", 1f)

    /** The download queue waits until resumed (from its notification or the downloads page). */
    val downloadsPaused = boolPref("downloads_paused", false)

    /** Download starred songs on Wi-Fi; [autoPinned] are the songs downloaded that way. */
    val autoFavorites = boolPref("auto_favorites", false)
    val autoPinned = pref(
        "auto_pinned",
        { sp.getStringSet("auto_pinned", emptySet())?.toSet().orEmpty() },
    ) { v -> sp.edit { putStringSet("auto_pinned", v) } }

    /**
     * The spectrum behind the equalizer curve: shown, also before the equalizer, its smoothing
     * (0 fast, 1 medium, 2 slow) and whether it holds peaks.
     */
    val eqSpectrum = boolPref("eq_spectrum", true)
    val eqSpectrumBefore = boolPref("eq_spectrum_before", false)
    val eqSpectrumSpeed = intPref("eq_spectrum_speed", 1)
    val eqSpectrumPeaks = boolPref("eq_spectrum_peaks", false)

    /** The equalizer button in the player opens the equalizer over the cover or the visualizer, not its page. */
    val eqOverlay = boolPref("eq_overlay", false)

    /** Limit of the cover cache on disk in MiB. */
    val coverCacheMb = intPref("cover_cache_mb", 250)

    /** GitHub build: look for a newer build at every start; asked once at the first start. */
    val checkUpdates = boolPref("check_updates", false)
    val askedUpdates = boolPref("asked_updates", false)

    /** Version of the downloaded preset collection, 0 = only the starters shipped in the app. */
    val visualizerBundle = intPref("visualizer_bundle", 0)

    /** Look for a newer preset collection at every start (off until the user turns it on). */
    val visualizerUpdates = boolPref("visualizer_updates", false)

    /** Seconds a preset stays on screen, 0 = until swiped. */
    val visualizerSeconds = intPref("visualizer_seconds", 30)

    /** Tenths of a second the blend into the next preset takes, 0 cuts. */
    val visualizerBlend = intPref("visualizer_blend", 25)

    /** A new preset with every new song. */
    val visualizerNewOnSong = boolPref("visualizer_new_on_song", false)

    /** The player shows the visualizer instead of the cover, at [visualizerSize] (a [VisualizerSize]); the last used. */
    val visualizerShown = boolPref("visualizer_shown", false)

    /** A TV that playback moves to, or whose player shows the visualizer, shows it over its screen too. */
    val tvVisualizer = boolPref("tv_visualizer", true)
    val visualizerSize = intPref("visualizer_size", 0)

    /** What the player shows when it opens: 0 the last used, 1 the cover, 2–4 the visualizer in its sizes. */
    val visualizerOnOpen = intPref("visualizer_on_open", 0)

    /** Full screen while the phone lies on its side. */
    val visualizerLandscapeFull = boolPref("visualizer_landscape_full", true)

    /** The screen stays on while the visualizer shows. */
    val visualizerKeepOn = boolPref("visualizer_keep_on", true)

    /** A second screen (a TV by cable or screen mirroring) shows the visualizer while the app is open. */
    val visualizerSecondScreen = boolPref("visualizer_second_screen", true)

    /** The song's title on the second screen: 0 never, 1 for a while when a song starts, 2 always. */
    val visualizerScreenTitle = intPref("visualizer_screen_title", 1)

    /**
     * The controls over the full-screen visualizer, in percent: how much they show after a while ([visualizerRest])
     * and after a touch ([visualizerTouch]), the title and the visualizer bar apart from the buttons
     * ([visualizerTitle]), and the shade behind them ([visualizerShade]); [visualizerTimeout] seconds after a touch.
     */
    val visualizerRest = intPref("visualizer_rest", 0)
    val visualizerTouch = intPref("visualizer_touch", 100)
    val visualizerTitle = intPref("visualizer_title", 100)
    val visualizerShade = intPref("visualizer_shade", 40)
    val visualizerTimeout = intPref("visualizer_timeout", 4)

    /** A tap on invisible controls only shows them. */
    val visualizerFirstTouchShows = boolPref("visualizer_first_touch_shows", true)

    /** A small cover beside the title in full screen and on the second screen. */
    val visualizerCover = boolPref("visualizer_cover", false)

    /** Full screen hides the status and navigation bars. */
    val visualizerHideBars = boolPref("visualizer_hide_bars", true)

    /** The phone's battery in full screen and on the second screen: 0 never, 1 below 20 %, 2 always; and the Bluetooth device's. */
    val visualizerBattery = intPref("visualizer_battery", 1)
    val visualizerBluetoothBattery = boolPref("visualizer_bluetooth_battery", false)

    /**
     * Render at the display's full resolution instead of at most 1280 pixels; 15, 30, 60, 90 or 120 frames a second
     * (the last two where the display has them); the frame rate in full screen; energy saving instead of both.
     */
    val visualizerHd = boolPref("visualizer_hd", false)
    /** Frames a second; 0 for Auto, the rate and resolution each preset runs at on this device. */
    val visualizerFps = intPref("visualizer_fps", 0)
    val visualizerShowFps = boolPref("visualizer_show_fps", false)
    val visualizerSaver = boolPref("visualizer_saver", false)

    /** How long the picture waits for the sound on each output, as visualizer/Delays.kt keeps it. */
    val visualizerDelays = stringPref("visualizer_delays", "")

    /** The oscilloscope: view (wave, stereo, XY), afterglow (off, short, long), grid, bold trace, colour scheme. */
    val visualizerScopeView = intPref("visualizer_scope_view", 0)
    val visualizerAfterglow = intPref("visualizer_afterglow", 1)
    val visualizerGrid = boolPref("visualizer_grid", false)
    val visualizerBold = boolPref("visualizer_bold", false)
    val visualizerScopeScheme = intPref("visualizer_scope_scheme", SceneScheme.Phosphor.ordinal)

    /** The waterfall: seconds on screen (20, 10, 5), colour scheme, frequency labels. */
    val visualizerFallSeconds = intPref("visualizer_fall_seconds", 10)
    val visualizerFallScheme = intPref("visualizer_fall_scheme", SceneScheme.Magma.ordinal)
    val visualizerFallLabels = boolPref("visualizer_fall_labels", true)

    /** The oscilloscope and the waterfall come up between the presets of "All". */
    val visualizerScenesInAll = boolPref("visualizer_scenes_in_all", true)

    /**
     * The live wallpaper while music plays: the song's cover over the image (its size in percent of the narrower side,
     * how opaque, how much darker), and the visualizer over both (how opaque; switched on and off by [wallpaperVisualizer]); off, the
     * still image alone. Its frame rate (0 for Auto), and whether it blends between silence and music.
     */
    val wallpaperCover = boolPref("wallpaper_cover", false)
    val wallpaperCoverSize = intPref("wallpaper_cover_size", 70)
    val wallpaperCoverOpacity = intPref("wallpaper_cover_opacity", 100)
    val wallpaperCoverShade = intPref("wallpaper_cover_shade", 0)
    val wallpaperVisualizerOpacity = intPref("wallpaper_visualizer_opacity", 65)
    val wallpaperFps = intPref("wallpaper_fps", 30)
    val wallpaperFade = boolPref("wallpaper_fade", true)

    /** Bumped when the wallpaper's image changes (it is kept as wallpaper/WallpaperImage.kt says). */
    val wallpaperImage = intPref("wallpaper_image", 0)

    /** The part of the wallpaper's image shown, as wallpaper/WallpaperPicture.kt keeps it ("" for the middle). */
    val wallpaperCrop = stringPref("wallpaper_crop", "")

    /** The wallpaper's image moves a little as the launcher's pages are swiped; the cover and the visualizer stay. */
    val wallpaperParallax = boolPref("wallpaper_parallax", false)
}
