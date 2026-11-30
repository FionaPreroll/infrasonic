// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import android.service.dreams.DreamService
import android.widget.FrameLayout
import androidx.compose.ui.platform.ComposeView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.savedstate.SavedStateRegistry
import androidx.savedstate.SavedStateRegistryController
import androidx.savedstate.SavedStateRegistryOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.screens.FollowSongs
import io.github.fionapreroll.infrasonic.ui.screens.PictureOverlay
import io.github.fionapreroll.infrasonic.ui.screens.rememberVisualizer
import io.github.fionapreroll.infrasonic.ui.screens.visualizerSurface

/**
 * The visualizer as the screensaver (Daydream; on a TV in its settings under screensaver): the picture over the whole
 * screen, as the settings make it, with the song over it as on a second screen. Any key or touch ends it.
 */
class VisualizerDream : DreamService(), LifecycleOwner, SavedStateRegistryOwner {
    private val registry = LifecycleRegistry(this)
    private val saved = SavedStateRegistryController.create(this)

    override val lifecycle: Lifecycle get() = registry
    override val savedStateRegistry: SavedStateRegistry get() = saved.savedStateRegistry

    override fun onCreate() {
        super.onCreate()
        saved.performRestore(null)
        registry.currentState = Lifecycle.State.CREATED
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        isInteractive = false
        isFullscreen = true
        val prefs = Graph.prefs
        val side = { rendering(prefs.visualizerFps.value, prefs.visualizerHd.value, prefs.visualizerSaver.value).side }
        setContentView(
            FrameLayout(this).apply {
                addView(visualizerSurface(this@VisualizerDream, side))
                addView(
                    ComposeView(this@VisualizerDream).apply {
                        setContent {
                            FollowSongs(true)
                            PictureOverlay(rememberVisualizer())
                        }
                    },
                )
                setViewTreeLifecycleOwner(this@VisualizerDream)
                setViewTreeSavedStateRegistryOwner(this@VisualizerDream)
            },
        )
    }

    override fun onDreamingStarted() {
        super.onDreamingStarted()
        registry.currentState = Lifecycle.State.RESUMED
    }

    override fun onDreamingStopped() {
        registry.currentState = Lifecycle.State.CREATED
        super.onDreamingStopped()
    }

    override fun onDestroy() {
        registry.currentState = Lifecycle.State.DESTROYED
        super.onDestroy()
    }
}
