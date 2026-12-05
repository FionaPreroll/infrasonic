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
import io.github.fionapreroll.infrasonic.remote.PlayingOn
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
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** How long the visualizer takes to blend in or out between silence and music. */
private const val FADE_MS = 1200L
private const val FADE_STEPS = 30

/** The cover's longest side as loaded for the wallpaper. */
private const val COVER_PIXELS = 1024

/** The backdrop's longest side at most, as the visualizer takes it. */
private const val MAX_BACKDROP = 4096f

/** How often the follower of a TV hears where the TV is, besides on every change. */
private const val TV_REPORT_MS = 2000L

/** What the wallpaper shows: the image, the song's cover over it, and the visualizer over that. */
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
 * seen; otherwise a still picture is drawn once, without presets and audio. While a TV plays, the phone decodes the
 * song itself, silently, so that the visualizer here moves with it.
 */
class VisualizerWallpaper : WallpaperService() {
    override fun onCreateEngine(): Engine = Picture()

    private inner class Picture : Engine() {
        private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        private var showing: Job? = null
        private var width = 0
        private var height = 0

        /** Where the launcher is among its pages, 0 (first) to 1 (last). */
        private var offset = 0.5f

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

        override fun onOffsetsChanged(xOffset: Float, yOffset: Float, xStep: Float, yStep: Float, xPixels: Int, yPixels: Int) {
            // A launcher with one page, or one that does not say, gives 0: the middle then.
            offset = if (xStep > 0f && xStep <= 1f) xOffset.coerceIn(0f, 1f) else 0.5f
            if (showing != null) Graph.core.visualizerSetScroll(scroll())
        }

        /** Where the wallpaper looks in its image: with parallax where the launcher is, else in the middle. */
        private fun scroll() = if (Graph.prefs.wallpaperParallax.value && !isPreview) offset else 0.5f

        private fun show() {
            showing?.cancel()
            if (width > 0 && height > 0) showing = scope.launch { follow(surfaceHolder, width, height, ::scroll) }
        }

        private fun hide() {
            showing?.cancel()
            showing = null
            VisualizerSurface.hideWallpaper(surfaceHolder)
        }
    }

    /** Show on [holder] what the player and the settings ask for, until cancelled; [scroll] says where in the image. */
    private suspend fun follow(holder: SurfaceHolder, width: Int, height: Int, scroll: () -> Float) = coroutineScope {
        val (core, prefs) = Graph.core to Graph.prefs
        // The process may have started for the wallpaper alone.
        Presets.prepare(applicationContext)
        withContext(Dispatchers.IO) { core.visualizerPlayLibrary(prefs.visualizerScenesInAll.value) }
        val moving = MutableStateFlow(false)
        launch { followSongs() }
        launch { followTv(moving) }
        // What was handed over last: they take a moment to make, so only when they change.
        var backdrop: ImageKey? = null
        var cover: Pair<String?, CoverLook>? = null
        var opacity = 1f
        suspend fun blend(to: Float) {
            val from = opacity
            for (i in 1..FADE_STEPS) {
                opacity = from + (to - from) * i / FADE_STEPS
                core.visualizerSetOpacity(opacity)
                delay(FADE_MS / FADE_STEPS)
            }
        }
        shows().collectLatest { (shows, image) ->
            val fade = prefs.wallpaperFade.value
            if (image != backdrop) {
                withContext(Dispatchers.Default) {
                    val picture = backdropOf(image, width, height)
                    core.visualizerSetBackdrop(picture.width.toUInt(), picture.height.toUInt(), picture.rgba())
                }
                core.visualizerSetScroll(scroll())
                backdrop = image
            }
            if (shows.cover to shows.look != cover) {
                withContext(Dispatchers.Default) { setCover(shows.cover, shows.look, width, height) }
                cover = shows.cover to shows.look
            }
            if (shows.visualizer) {
                val side = rendering(shows.fps, prefs.visualizerHd.value, prefs.visualizerSaver.value).side
                val scheme = SceneScheme.Cover.ordinal in listOf(prefs.visualizerScopeScheme.value, prefs.visualizerFallScheme.value)
                val colours = Graph.player.state.value?.current?.song?.coverArt?.takeIf { scheme }?.let { coverColoursOf(it) }
                val settings = visualizerSettings(prefs, Graph.equalizer.state.value.device, shows.fps, side, refreshRate(), colours)
                if (!moving.value) {
                    opacity = if (fade) 0f else shows.opacity
                    core.visualizerSetOpacity(opacity)
                }
                VisualizerSurface.showWallpaper(holder, width, height, settings)
                moving.value = true
                if (fade) blend(shows.opacity) else core.visualizerSetOpacity(shows.opacity)
            } else {
                if (moving.value && fade) blend(0f)
                VisualizerSurface.showWallpaper(holder, width, height, null)
                moving.value = false
            }
        }
    }

    /** The image's part to show, as wide as the screen or with parallax wider, as high as the screen; black without one. */
    private fun backdropOf(image: ImageKey, width: Int, height: Int): Bitmap {
        val wide = if (image.parallax) width * PARALLAX else width.toFloat()
        // within what the visualizer takes
        val scale = min(1f, MAX_BACKDROP / max(wide, height.toFloat()))
        val (w, h) = (wide * scale).roundToInt().coerceAtLeast(1) to (height * scale).roundToInt().coerceAtLeast(1)
        val read = WallpaperImage.load(applicationContext, w, h) { iw, ih -> cropFor(cropPref(image.crop), iw, ih, w.toFloat() / h) }
            ?: return backdropPicture(null, Box(0f, 0f, 1f, 1f), 1, 1)
        return backdropPicture(read.first, read.second, w, h)
    }

    /** Lay the cover [coverArt] over the image as [look] says, or none. */
    private suspend fun setCover(coverArt: String?, look: CoverLook, width: Int, height: Int) {
        val box = coverBox(width, height, look.size)
        val side = box.width.roundToInt().coerceAtLeast(1)
        val picture = coverArt?.let { Graph.covers.bitmap(it, COVER_PIXELS) }?.let { coverPicture(it, look, side) }
        if (picture == null) {
            Graph.core.visualizerSetCover(0u, 0u, ByteArray(0), 0f, 0f, 0f, 0f)
        } else {
            Graph.core.visualizerSetCover(side.toUInt(), side.toUInt(), picture.rgba(), box.left / width, box.top / height, box.right / width, box.bottom / height)
        }
    }

    /** The image and how it is shown, by the image's version. */
    private data class ImageKey(val version: Int, val crop: String, val parallax: Boolean)

    /** What to show, as the player and the settings change, with the image as it is shown. */
    private fun shows(): Flow<Pair<WallpaperShows, ImageKey>> = with(Graph.prefs) {
        val look = combine(wallpaperCoverSize.flow, wallpaperCoverOpacity.flow, wallpaperCoverShade.flow) { size, opacity, shade -> CoverLook(size, opacity, shade) }
        val visualizer = combine(wallpaperVisualizer.flow, wallpaperVisualizerOpacity.flow, wallpaperFps.flow) { on, opacity, fps -> Triple(on, opacity, fps) }
        val image = combine(wallpaperImage.flow, wallpaperCrop.flow, wallpaperParallax.flow) { version, crop, parallax -> ImageKey(version, crop, parallax) }
        combine(Graph.player.state, wallpaperCover.flow, look, visualizer) { state, cover, look, (on, opacity, fps) ->
            wallpaperShows(state?.state, state?.current?.song?.coverArt, cover, look, on, opacity, fps)
        }.combine(image) { shows, image -> shows to image }.distinctUntilChanged()
    }

    /** The song's own preset while it plays, or a new one on the next song if the settings say so (as in the player). */
    private suspend fun followSongs() {
        var last: ULong? = null
        Graph.player.state.map { it?.current }.distinctUntilChanged { a, b -> a?.uid == b?.uid }.collect { item ->
            val changed = last != null && last != item?.uid
            last = item?.uid
            // On a TV the TV chooses, and the preset here follows it.
            if (Graph.tv.remote == null) SongPresets.playing(item?.song?.id, next = changed && Graph.prefs.visualizerNewOnSong.value)
        }
    }

    /**
     * While a TV plays and the visualizer here moves ([moving]): the song decoded here in time with the TV (from the
     * phone if it is there, else from the server), without sound, and the TV's preset held here too.
     */
    private suspend fun followTv(moving: StateFlow<Boolean>) {
        val core = Graph.core
        combine(Graph.tv.on, moving) { on, m -> on is PlayingOn.Tv && m }.distinctUntilChanged().collectLatest { on ->
            if (!on) return@collectLatest
            var held = false
            try {
                coroutineScope {
                    launch {
                        Graph.tv.visualizer.collect { (preset, _) ->
                            if (preset != null && preset in Presets.ids.value) {
                                core.visualizerShow(preset)
                                core.visualizerHold(true)
                                held = true
                            }
                        }
                    }
                    Graph.player.state.collectLatest { state ->
                        while (true) {
                            core.visualizerFollow(state?.current?.song, Graph.player.positionNow(), state?.state == PlayState.PLAYING)
                            delay(TV_REPORT_MS)
                        }
                    }
                }
            } finally {
                core.visualizerFollow(null, 0.0, false)
                if (held) core.visualizerHold(false)
            }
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
