// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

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

    override fun surfaceCreated(holder: SurfaceHolder) = Unit

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (attached === holder) {
            nativeResize(width, height)
        } else {
            if (attached != null) nativeDetach()
            nativeAttach(holder.surface, width, height)
            attached = holder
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
