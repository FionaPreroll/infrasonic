// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import android.content.Context
import androidx.core.content.edit
import io.github.fionapreroll.infrasonic.core.Infrasonic
import io.github.fionapreroll.infrasonic.core.ReplayGainSetting
import io.github.fionapreroll.infrasonic.core.Settings
import io.github.fionapreroll.infrasonic.core.SettingsAfterglow
import io.github.fionapreroll.infrasonic.core.SettingsAppearance
import io.github.fionapreroll.infrasonic.core.SettingsLanguage
import io.github.fionapreroll.infrasonic.core.SettingsOffline
import io.github.fionapreroll.infrasonic.core.SettingsOnOpen
import io.github.fionapreroll.infrasonic.core.SettingsPlayback
import io.github.fionapreroll.infrasonic.core.SettingsScheme
import io.github.fionapreroll.infrasonic.core.SettingsScopeView
import io.github.fionapreroll.infrasonic.core.SettingsShow
import io.github.fionapreroll.infrasonic.core.SettingsTheme
import io.github.fionapreroll.infrasonic.core.SettingsVisualizer
import io.github.fionapreroll.infrasonic.ui.isTv
import io.github.fionapreroll.infrasonic.visualizer.SceneScheme
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

enum class ThemeMode { System, Light, Dark, Black }

/**
 * The app's settings. Those every player shares are `core::settings::Settings`, which the core keeps (SET-shared);
 * the rest (the wallpaper, the equalizer's look, what the app remembers) stay in the app's own preferences.
 */
class UiPrefs(context: Context, private val core: Infrasonic) {
    private val sp = context.getSharedPreferences("ui", Context.MODE_PRIVATE)

    /** The shared settings as last written; changed by one [Pref] at a time. */
    /** The settings every player shares, as the core keeps them. */
    var shared: Settings = takeOver(context)
        private set

    inner class Pref<T>(initial: T, private val write: (T) -> Unit) {
        private val state = MutableStateFlow(initial)
        val flow: StateFlow<T> = state.asStateFlow()
        var value: T
            get() = state.value
            set(v) {
                write(v)
                state.value = v
            }
    }

    /** The settings an older app kept here move into the core once; the core's own playback settings stay. */
    private fun takeOver(context: Context): Settings {
        if (sp.getBoolean(IN_CORE, false)) return core.settings()
        val taken = sharedFromPrefs(sp.all, core.settings(), context.isTv())
        core.setSettings(taken)
        sp.edit {
            OLD_KEYS.forEach { remove(it) }
            putBoolean(IN_CORE, true)
        }
        return core.settings()
    }

    private fun <T> shared(read: (Settings) -> T, write: Settings.(T) -> Settings): Pref<T> =
        Pref(read(shared)) { v ->
            synchronized(this) {
                shared = shared.write(v)
                core.setSettings(shared)
            }
        }

    private fun <T> playback(read: (SettingsPlayback) -> T, write: SettingsPlayback.(T) -> SettingsPlayback) =
        shared({ read(it.playback) }) { copy(playback = playback.write(it)) }

    private fun <T> appearance(read: (SettingsAppearance) -> T, write: SettingsAppearance.(T) -> SettingsAppearance) =
        shared({ read(it.appearance) }) { copy(appearance = appearance.write(it)) }

    private fun <T> offline(read: (SettingsOffline) -> T, write: SettingsOffline.(T) -> SettingsOffline) =
        shared({ read(it.offline) }) { copy(offline = offline.write(it)) }

    private fun <T> visualizer(read: (SettingsVisualizer) -> T, write: SettingsVisualizer.(T) -> SettingsVisualizer) =
        shared({ read(it.visualizer) }) { copy(visualizer = visualizer.write(it)) }

    private fun intPref(key: String, default: Int) = Pref(sp.getInt(key, default)) { v -> sp.edit { putInt(key, v) } }

    private fun boolPref(key: String, default: Boolean) = Pref(sp.getBoolean(key, default)) { v -> sp.edit { putBoolean(key, v) } }

    private fun stringPref(key: String, default: String) =
        Pref(sp.getString(key, default) ?: default) { v -> sp.edit { putString(key, v) } }

    // --- Settings › Appearance

    val theme = appearance({ ThemeMode.entries[THEMES.indexOf(it.theme)] }) { copy(theme = THEMES[it.ordinal]) }
    val dynamicColor = appearance({ it.dynamicColor }) { copy(dynamicColor = it) }

    /** As the system keeps the app's language too (Android 13 lets it be changed there); [SettingsLanguage.AUTO] follows the system. */
    val language = appearance({ it.language }) { copy(language = it) }

    /** The sections and album lists, in the user's order (NAV-config). */
    val navigation = appearance({ Navigation.fromIds(it.navigation) }) { copy(navigation = it.ids()) }

    /** Fade between pages; off switches pages without animation. */
    val pageTransitions = boolPref("page_transitions", true)

    // --- Settings › Playback

    /** Kbit/s over Wi-Fi, 0 = original file; on mobile data, [SAME] = as over Wi-Fi. */
    val wifiBitRate = playback({ it.maxBitRate.toInt() }) { copy(maxBitRate = it.toUInt()) }
    val mobileBitRate = playback({ it.mobileBitRate?.toInt() ?: SAME }) { copy(mobileBitRate = it.takeIf { it >= 0 }?.toUInt()) }

    /** Transcoding format, "" lets the server choose. */
    val format = playback({ it.format }) { copy(format = it) }
    val replayGain = playback({ it.replayGain }) { copy(replayGain = it) }

    /** dB added to the ReplayGain value. */
    val replayGainPreamp = playback({ it.replayGainPreamp }) { copy(replayGainPreamp = it) }
    val preventClipping = playback({ it.preventClipping }) { copy(preventClipping = it) }
    val scrobble = playback({ it.scrobble }) { copy(scrobble = it) }

    /** Seconds over which songs fade into each other, 0 for gapless. */
    val crossfadeSecs = playback({ it.crossfadeSecs }) { copy(crossfadeSecs = it) }

    /** Tracks at least this many minutes long start where they were left; 0 = off. */
    val resumeAfterMinutes = playback({ it.resumeAfterMinutes.toInt() }) { copy(resumeAfterMinutes = it.toUInt()) }

    /**
     * Other apps that play pause the music (Android's rule). Off on TVs from the start: their home screen plays live
     * TV as soon as the user leaves the app.
     */
    val pauseForOthers = playback({ it.pauseForOthers }) { copy(pauseForOthers = it) }

    /** Playback speed for music and for spoken word (podcasts, audio books). */
    val speedMusic = playback({ it.speedMusic }) { copy(speedMusic = it) }
    val speedSpoken = playback({ it.speedSpoken }) { copy(speedSpoken = it) }

    /** Songs after the next one that are loaded in advance. */
    val preloadSongs = playback({ it.preloadSongs.toInt() }) { copy(preloadSongs = it.toUInt()) }

    /** The spectrum behind the equalizer curve: shown, also before the equalizer, its smoothing (0 fast, 1 medium, 2 slow) and whether it holds peaks. */
    val eqSpectrum = boolPref("eq_spectrum", true)
    val eqSpectrumBefore = boolPref("eq_spectrum_before", false)
    val eqSpectrumSpeed = intPref("eq_spectrum_speed", 1)
    val eqSpectrumPeaks = boolPref("eq_spectrum_peaks", false)

    /** The equalizer button in the player opens the equalizer over the cover or the visualizer, not its page. */
    val eqOverlay = boolPref("eq_overlay", false)

    // --- Settings › Offline and storage

    /** Use only downloaded songs, even with a connection. */
    val offlineMode = offline({ it.offlineMode }) { copy(offlineMode = it) }
    val downloadOnWifiOnly = offline({ it.wifiOnly }) { copy(wifiOnly = it) }

    /** Kbit/s for downloads; [SAME] = as streaming over Wi-Fi. */
    val pinBitRate = offline({ it.downloadBitRate?.toInt() ?: SAME }) { copy(downloadBitRate = it.takeIf { it >= 0 }?.toUInt()) }

    /** Download starred songs on Wi-Fi. */
    val autoFavorites = offline({ it.autoFavorites }) { copy(autoFavorites = it) }

    /** The songs downloaded as favorites before the core kept them; handed over once. */
    val autoPinned = Pref(sp.getStringSet("auto_pinned", emptySet())?.toSet().orEmpty()) { v -> sp.edit { putStringSet("auto_pinned", v) } }

    /** Limit of the song cache in MiB; songs kept offline do not count. */
    val cacheMb = offline({ it.cacheMb.toInt() }) { copy(cacheMb = it.toULong()) }

    /** Limit of the cover cache on disk in MiB. */
    val coverCacheMb = intPref("cover_cache_mb", 250)

    /** The download queue waits until resumed (from its notification or the downloads page). */
    val downloadsPaused = boolPref("downloads_paused", false)

    // --- Settings › Troubleshooting

    /** The error report shows no paths (UI-report-anon); the log keeps them. */
    val anonymizeFileNames = shared({ it.troubleshooting.anonymizeFileNames }) {
        copy(troubleshooting = troubleshooting.copy(anonymizeFileNames = it))
    }

    // --- Local music, servers, devices, updates

    /** The app plays local music only, without a server (chosen at the first start, or the last server was deleted). */
    val localOnly = boolPref("local_only", false)

    /** How the Local tab shows the library: folders, artists, albums or songs. */
    val localView = intPref("local_view", 1)

    /** The order of the Local tab's albums and songs ([io.github.fionapreroll.infrasonic.core.LocalOrder]). */
    val localAlbumOrder = intPref("local_album_order", 0)
    val localSongOrder = intPref("local_song_order", 0)

    /** The relay for TVs is switched on: it starts again with the app, after an update and after a restart. */
    val relay = boolPref("relay", false)

    /** GitHub build: look for a newer build at every start; asked once at the first start. */
    val checkUpdates = boolPref("check_updates", false)
    val askedUpdates = boolPref("asked_updates", false)

    // --- Settings › Visualizer

    /** Version of the downloaded preset collection, 0 = only the starters shipped in the app. */
    val visualizerBundle = intPref("visualizer_bundle", 0)

    /** Look for a newer preset collection at every start (off until the user turns it on). */
    val visualizerUpdates = visualizer({ it.collectionUpdates }) { copy(collectionUpdates = it) }

    /** Seconds a preset stays on screen, 0 = until swiped. */
    val visualizerSeconds = visualizer({ it.seconds.toInt() }) { copy(seconds = it.toUInt()) }

    /** Tenths of a second the blend into the next preset takes, 0 cuts. */
    val visualizerBlend = visualizer({ it.blend.toInt() }) { copy(blend = it.toUInt()) }

    /** A new preset with every new song. */
    val visualizerNewOnSong = visualizer({ it.newOnSong }) { copy(newOnSong = it) }

    /** The player shows the visualizer instead of the cover, at [visualizerSize] (a [VisualizerSize]); the last used. */
    val visualizerShown = boolPref("visualizer_shown", false)

    /** A TV that playback moves to, or whose player shows the visualizer, shows it over its screen too. */
    val tvVisualizer = boolPref("tv_visualizer", true)
    val visualizerSize = intPref("visualizer_size", 0)

    /** What the player shows when it opens: 0 the last used, 1 the cover, 2–4 the visualizer in its sizes. */
    val visualizerOnOpen = visualizer({ OPENINGS.indexOf(it.onOpen) }) { copy(onOpen = OPENINGS[it]) }

    /** Full screen while the phone lies on its side. */
    val visualizerLandscapeFull = visualizer({ it.landscapeFull }) { copy(landscapeFull = it) }

    /** The screen stays on while the visualizer shows. */
    val visualizerKeepOn = visualizer({ it.keepOn }) { copy(keepOn = it) }

    /** A second screen (a TV by cable or screen mirroring) shows the visualizer while the app is open. */
    val visualizerSecondScreen = visualizer({ it.secondScreen }) { copy(secondScreen = it) }

    /** The song's title on the second screen: 0 never, 1 for a while when a song starts, 2 always. */
    val visualizerScreenTitle = visualizer({ SHOWS.indexOf(it.screenTitle) }) { copy(screenTitle = SHOWS[it]) }

    /**
     * The controls over the full-screen visualizer, in percent: how much they show after a while ([visualizerRest])
     * and after a touch ([visualizerTouch]), the title and the visualizer bar apart from the buttons
     * ([visualizerTitle]), and the shade behind them ([visualizerShade]); [visualizerTimeout] seconds after a touch.
     */
    val visualizerRest = visualizer({ it.rest.toInt() }) { copy(rest = it.toUByte()) }
    val visualizerTouch = visualizer({ it.touch.toInt() }) { copy(touch = it.toUByte()) }
    val visualizerTitle = visualizer({ it.title.toInt() }) { copy(title = it.toUByte()) }
    val visualizerShade = visualizer({ it.shade.toInt() }) { copy(shade = it.toUByte()) }
    val visualizerTimeout = visualizer({ it.timeout.toInt() }) { copy(timeout = it.toUByte()) }

    /** A tap on invisible controls only shows them. */
    val visualizerFirstTouchShows = visualizer({ it.firstTouchShows }) { copy(firstTouchShows = it) }

    /** A small cover beside the title in full screen and on the second screen. */
    val visualizerCover = visualizer({ it.coverInFull }) { copy(coverInFull = it) }

    /** Full screen hides the status and navigation bars. */
    val visualizerHideBars = visualizer({ it.hideBars }) { copy(hideBars = it) }

    /** The phone's battery in full screen and on the second screen: 0 never, 1 below 20 %, 2 always; and the Bluetooth device's. */
    val visualizerBattery = visualizer({ SHOWS.indexOf(it.battery) }) { copy(battery = SHOWS[it]) }
    val visualizerBluetoothBattery = visualizer({ it.bluetoothBattery }) { copy(bluetoothBattery = it) }

    /**
     * Render at the display's full resolution instead of at most 1280 pixels; 15, 30, 60, 90 or 120 frames a second
     * (the last two where the display has them); the frame rate in full screen; energy saving instead of both.
     */
    val visualizerHd = visualizer({ it.hd }) { copy(hd = it) }

    /** Frames a second; 0 for Auto, the rate and resolution each preset runs at on this device. */
    val visualizerFps = visualizer({ it.fps.toInt() }) { copy(fps = it.toUInt()) }
    val visualizerShowFps = visualizer({ it.showFps }) { copy(showFps = it) }
    val visualizerSaver = visualizer({ it.saver }) { copy(saver = it) }

    /** How long the picture waits for the sound on each output, as visualizer/Delays.kt keeps it. */
    val visualizerDelays = stringPref("visualizer_delays", "")

    /** The oscilloscope: view (wave, stereo, XY), afterglow (off, short, long), grid, bold trace, colour scheme. */
    val visualizerScopeView = visualizer({ SCOPE_VIEWS.indexOf(it.scopeView) }) { copy(scopeView = SCOPE_VIEWS[it]) }
    val visualizerAfterglow = visualizer({ AFTERGLOWS.indexOf(it.afterglow) }) { copy(afterglow = AFTERGLOWS[it]) }
    val visualizerGrid = visualizer({ it.grid }) { copy(grid = it) }
    val visualizerBold = visualizer({ it.bold }) { copy(bold = it) }
    val visualizerScopeScheme = visualizer({ it.scopeScheme.toScene().ordinal }) { copy(scopeScheme = SceneScheme.entries[it].toSettings()) }

    /** The waterfall: seconds on screen (20, 10, 5), colour scheme, frequency labels. */
    val visualizerFallSeconds = visualizer({ it.fallSeconds.toInt() }) { copy(fallSeconds = it.toUInt()) }
    val visualizerFallScheme = visualizer({ it.fallScheme.toScene().ordinal }) { copy(fallScheme = SceneScheme.entries[it].toSettings()) }
    val visualizerFallLabels = visualizer({ it.fallLabels }) { copy(fallLabels = it) }

    /** The oscilloscope and the waterfall come up between the presets of "All". */
    val visualizerScenesInAll = visualizer({ it.scenesInAll }) { copy(scenesInAll = it) }

    /** The live wallpaper shows the visualizer while music plays; off, only its still picture (the widget's toggle). */
    val wallpaperVisualizer = boolPref("wallpaper_visualizer", true)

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

    companion object {
        /** A bit rate that follows another one: mobile data and downloads as over Wi-Fi. */
        const val SAME = -1
    }
}
