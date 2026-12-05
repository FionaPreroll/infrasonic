// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.wallpaper

import android.app.WallpaperManager
import android.content.ComponentName
import android.content.Context
import android.graphics.Bitmap
import android.hardware.display.DisplayManager
import android.service.wallpaper.WallpaperService
import android.view.Display
import android.view.SurfaceHolder
import io.github.fionapreroll.infrasonic.core.PlayState
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.visualizer.Presets
import io.github.fionapreroll.infrasonic.visualizer.SceneScheme
import io.github.fionapreroll.infrasonic.visualizer.SongPresets
import io.github.fionapreroll.infrasonic.visualizer.VisualizerSurface
import io.github.fionapreroll.infrasonic.visualizer.coverColoursOf
import io.github.fionapreroll.infrasonic.visualizer.rendering
import io.github.fionapreroll.infrasonic.visualizer.visualizerSettings
import io.github.fionapreroll.infrasonic.widget.PlayerWidget
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** How long the visualizer takes to blend in or out between silence and music. */
private const val FADE_MS = 1200L
private const val FADE_STEPS = 30

/** The cover's longest side as loaded for the wallpaper. */
private const val COVER_PIXELS = 1024

/** What the wallpaper shows: the still picture (the image, the song's cover over it), and the visualizer over that. */
data class WallpaperShows(val cover: String?, val look: CoverLook, val visualizer: Boolean, val opacity: Float, val fps: Int)

/**
 * What the wallpaper shows while the player is in [state] with the song's cover [coverArt]: in silence (nothing plays,
 * or paused) the image alone; while music plays the cover and the visualizer, as switched on. Buffering counts as
 * playing, so that the picture stays between songs.
 */
fun wallpaperShows(state: PlayState?, coverArt: String?, cover: Boolean, look: CoverLook, visualizer: Boolean, opacity: Int, fps: Int): WallpaperShows {
    val playing = state == PlayState.PLAYING || state == PlayState.BUFFERING
    return WallpaperShows(
        coverArt?.takeIf { playing && cover },
        look,
        playing && visualizer,
        opacity.coerceIn(0, 100) / 100f,
        fps,
    )
}

/**
 * The live wallpaper: the image picked for it, and while music plays the song's cover and the visualizer over it, as
 * Settings › Visualizer › Live wallpaper says. The visualizer only renders while music plays and the wallpaper is
 * seen; otherwise a still picture is drawn once, without presets and audio.
 */
class VisualizerWallpaper : WallpaperService() {
    override fun onCreateEngine(): Engine = Picture()

    private inner class Picture : Engine() {
        private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        private var showing: Job? = null
        private var width = 0
        private var height = 0

        override fun onCreate(surfaceHolder: SurfaceHolder) {
            super.onCreate(surfaceHolder)
            PlayerWidget.update(applicationContext)
        }

        override fun onDestroy() {
            scope.cancel()
            VisualizerSurface.hideWallpaper(surfaceHolder)
            PlayerWidget.update(applicationContext)
            super.onDestroy()
        }

        override fun onSurfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
            super.onSurfaceChanged(holder, format, width, height)
            this.width = width
            this.height = height
            if (isVisible) show()
        }

        override fun onSurfaceDestroyed(holder: SurfaceHolder) {
            hide()
            super.onSurfaceDestroyed(holder)
        }

        override fun onVisibilityChanged(visible: Boolean) {
            if (visible) show() else hide()
        }

        private fun show() {
            showing?.cancel()
            if (width > 0 && height > 0) showing = scope.launch { follow(surfaceHolder, width, height) }
        }

        private fun hide() {
            showing?.cancel()
            showing = null
            VisualizerSurface.hideWallpaper(surfaceHolder)
        }
    }

    /** Show on [holder] what the player and the settings ask for, until cancelled. */
    private suspend fun follow(holder: SurfaceHolder, width: Int, height: Int) = coroutineScope {
        val (core, prefs) = Graph.core to Graph.prefs
        // The process may have started for the wallpaper alone.
        Presets.prepare(applicationContext)
        withContext(Dispatchers.IO) { core.visualizerPlayLibrary(prefs.visualizerScenesInAll.value) }
        launch { followSongs() }
        var still: Pair<WallpaperShows, Int>? = null
        // The image as last read, by its version: a new song's cover needs no new read.
        var image: Pair<Int, Bitmap?>? = null
        var animated = false
        var opacity = 1f
        suspend fun blend(to: Float) {
            val from = opacity
            for (i in 1..FADE_STEPS) {
                opacity = from + (to - from) * i / FADE_STEPS
                core.visualizerSetOpacity(opacity)
                delay(FADE_MS / FADE_STEPS)
            }
        }
        shows().collectLatest { (shows, version) ->
            val fade = prefs.wallpaperFade.value
            // The still picture: handed over only when it changes, as it takes a moment to make.
            val picture = shows.copy(visualizer = false, opacity = 0f, fps = 0) to version
            if (picture != still) {
                val bitmap = withContext(Dispatchers.Default) {
                    val read = image?.takeIf { it.first == version } ?: (version to WallpaperImage.load(applicationContext, width, height))
                    image = read
                    val cover = shows.cover?.let { Graph.covers.bitmap(it, COVER_PIXELS) }
                    stillPicture(width, height, read.second, cover, shows.look)
                }
                withContext(Dispatchers.Default) { core.visualizerSetBackdrop(width.toUInt(), height.toUInt(), bitmap.rgba()) }
                still = picture
            }
            if (shows.visualizer) {
                val side = rendering(shows.fps, prefs.visualizerHd.value, prefs.visualizerSaver.value).side
                val scheme = SceneScheme.Cover.ordinal in listOf(prefs.visualizerScopeScheme.value, prefs.visualizerFallScheme.value)
                val colours = Graph.player.state.value?.current?.song?.coverArt?.takeIf { scheme }?.let { coverColoursOf(it) }
                val settings = visualizerSettings(prefs, Graph.equalizer.state.value.device, shows.fps, side, refreshRate(), colours)
                if (!animated) {
                    opacity = if (fade) 0f else shows.opacity
                    core.visualizerSetOpacity(opacity)
                }
                VisualizerSurface.showWallpaper(holder, width, height, settings)
                animated = true
                if (fade) blend(shows.opacity) else core.visualizerSetOpacity(shows.opacity)
            } else {
                if (animated && fade) blend(0f)
                VisualizerSurface.showWallpaper(holder, width, height, null)
                animated = false
            }
        }
    }

    /** What to show, as the player and the settings change, with the image's version. */
    private fun shows(): Flow<Pair<WallpaperShows, Int>> = with(Graph.prefs) {
        val look = combine(wallpaperCoverSize.flow, wallpaperCoverOpacity.flow, wallpaperCoverShade.flow) { size, opacity, shade -> CoverLook(size, opacity, shade) }
        val visualizer = combine(wallpaperVisualizer.flow, wallpaperVisualizerOpacity.flow, wallpaperFps.flow) { on, opacity, fps -> Triple(on, opacity, fps) }
        combine(Graph.player.state, wallpaperCover.flow, look, visualizer) { state, cover, look, (on, opacity, fps) ->
            wallpaperShows(state?.state, state?.current?.song?.coverArt, cover, look, on, opacity, fps)
        }.combine(wallpaperImage.flow) { shows, image -> shows to image }.distinctUntilChanged()
    }

    /** The song's own preset while it plays, or a new one on the next song if the settings say so (as in the player). */
    private suspend fun followSongs() {
        var last: ULong? = null
        Graph.player.state.map { it?.current }.distinctUntilChanged { a, b -> a?.uid == b?.uid }.collect { item ->
            val changed = last != null && last != item?.uid
            last = item?.uid
            SongPresets.playing(item?.song?.id, next = changed && Graph.prefs.visualizerNewOnSong.value)
        }
    }

    private fun refreshRate(): Float =
        getSystemService(DisplayManager::class.java)?.getDisplay(Display.DEFAULT_DISPLAY)?.refreshRate ?: 0f

    companion object {
        /** Whether the infrasonic live wallpaper is the phone's wallpaper. */
        fun isSet(context: Context): Boolean =
            WallpaperManager.getInstance(context).wallpaperInfo?.component == ComponentName(context, VisualizerWallpaper::class.java)
    }
}
