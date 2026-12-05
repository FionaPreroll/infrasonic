// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import android.os.Build
import android.view.Surface
import android.view.SurfaceHolder
import io.github.fionapreroll.infrasonic.core.VisualizerSettings
import io.github.fionapreroll.infrasonic.data.Graph

/**
 * Hands a SurfaceView's Surface to the Rust visualizer (crates/ffi/src/android.rs), which renders into it on a thread
 * of its own. [surfaceDestroyed] returns only once Rust no longer uses the Surface, as Android requires. Rust renders
 * into one Surface at a time: the newest, while two pages with one show at once. The live wallpaper hands over its
 * own with [showWallpaper].
 */
object VisualizerSurface : SurfaceHolder.Callback {
    init {
        System.loadLibrary("infrasonic_ffi")
    }

    private var attached: SurfaceHolder? = null
    /** The attached Surface shows only the backdrop. */
    private var still = false
    /** The frames a second of the settings in use. */
    private var fps = 30

    /**
     * The visualizer's settings in the app's own pictures; the live wallpaper renders with its own while it shows,
     * and these come back with the app's next picture.
     */
    var settings: VisualizerSettings? = null
        set(value) {
            field = value
            if (attached?.let { it in wallpapers } != true) value?.let(::applySettings)
        }

    /** The live wallpaper's Surfaces (the wallpaper itself and its preview in the system's picker). */
    private val wallpapers = mutableSetOf<SurfaceHolder>()

    private fun applySettings(s: VisualizerSettings) {
        Graph.core.visualizerSetSettings(s)
        fps = s.fps.toInt()
        attached?.let(::vote)
    }

    /**
     * The frames a second the visualizer renders: the display picks its refresh rate by it (Android 11 and later), so
     * that 90 and 120 come about where the display has them, and fewer frames may save energy. With Auto (0) the
     * visualizer has no single rate: the display keeps its own.
     */
    private fun vote(holder: SurfaceHolder) {
        if (Build.VERSION.SDK_INT >= 30 && !still) {
            holder.surface.setFrameRate(fps.toFloat(), Surface.FRAME_RATE_COMPATIBILITY_DEFAULT)
        }
    }

    override fun surfaceCreated(holder: SurfaceHolder) = Unit

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (attached !== holder) {
            // The app's own picture: without the wallpaper's backdrop, with the app's settings.
            Graph.core.visualizerClearBackdrop()
            settings?.let(::applySettings)
        }
        attach(holder, width, height, still = false)
    }

    /**
     * Render into the live wallpaper's [holder], [width] x [height] pixels: the visualizer with [settings] over the
     * backdrop set before, or with none only the backdrop, as a still picture without presets and audio.
     */
    fun showWallpaper(holder: SurfaceHolder, width: Int, height: Int, settings: VisualizerSettings?) {
        wallpapers += holder
        settings?.let(::applySettings)
        attach(holder, width, height, still = settings == null)
    }

    /** The live wallpaper's [holder] is no longer shown. */
    fun hideWallpaper(holder: SurfaceHolder) {
        wallpapers -= holder
        surfaceDestroyed(holder)
    }

    private fun attach(holder: SurfaceHolder, width: Int, height: Int, still: Boolean) {
        if (attached === holder && this.still == still) {
            nativeResize(width, height)
            return
        }
        if (attached != null) nativeDetach()
        nativeAttach(holder.surface, width, height, still)
        attached = holder
        this.still = still
        vote(holder)
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        if (attached === holder) {
            nativeDetach()
            attached = null
        }
    }

    @JvmStatic
    private external fun nativeAttach(surface: Surface, width: Int, height: Int, still: Boolean)

    @JvmStatic
    private external fun nativeResize(width: Int, height: Int)

    @JvmStatic
    private external fun nativeDetach()
}
