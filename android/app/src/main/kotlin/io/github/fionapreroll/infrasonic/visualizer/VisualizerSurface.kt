// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import android.os.Build
import android.view.Surface
import android.view.SurfaceHolder

/**
 * Hands a SurfaceView's Surface to the Rust visualizer (crates/ffi/src/android.rs), which renders into it on a thread
 * of its own. [surfaceDestroyed] returns only once Rust no longer uses the Surface, as Android requires. Rust renders
 * into one Surface at a time: the newest, while two pages with one show at once.
 */
object VisualizerSurface : SurfaceHolder.Callback {
    init {
        System.loadLibrary("infrasonic_ffi")
    }

    private var attached: SurfaceHolder? = null

    /**
     * The frames a second the visualizer renders: the display picks its refresh rate by it (Android 11 and later), so
     * that 90 and 120 come about where the display has them, and fewer frames may save energy.
     */
    var fps = 30
        set(value) {
            field = value
            attached?.let(::vote)
        }

    /** With Auto (0) the visualizer has no single rate: the display keeps its own. */
    private fun vote(holder: SurfaceHolder) {
        if (Build.VERSION.SDK_INT >= 30) holder.surface.setFrameRate(fps.toFloat(), Surface.FRAME_RATE_COMPATIBILITY_DEFAULT)
    }

    override fun surfaceCreated(holder: SurfaceHolder) = Unit

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (attached === holder) {
            nativeResize(width, height)
        } else {
            if (attached != null) nativeDetach()
            nativeAttach(holder.surface, width, height)
            attached = holder
            vote(holder)
        }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        if (attached === holder) {
            nativeDetach()
            attached = null
        }
    }

    @JvmStatic
    private external fun nativeAttach(surface: Surface, width: Int, height: Int)

    @JvmStatic
    private external fun nativeResize(width: Int, height: Int)

    @JvmStatic
    private external fun nativeDetach()
}
