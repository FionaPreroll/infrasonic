// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import android.app.Presentation
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.Looper
import android.view.Display
import android.view.WindowManager
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.getSystemService
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.components.OnChange
import kotlinx.coroutines.flow.MutableStateFlow

/** The name of the second screen the visualizer shows on, null while it shows on the phone. */
val onSecondScreen = MutableStateFlow<String?>(null)

/**
 * The visualizer alone, full screen, on a second screen: a TV or monitor by cable or by screen mirroring (Miracast),
 * which Android offers apps as a presentation display. It shows there while the app is open and Settings › Visualizer
 * says so; the phone stays the player, and its visualizer the remote (swiping, the preset sheet, ★ and ⊘).
 */
@Composable
fun SecondScreenVisualizer() {
    val prefs = Graph.prefs
    val on by prefs.visualizerSecondScreen.flow.collectAsState()
    val started = LocalLifecycleOwner.current.lifecycle.currentStateAsState().value.isAtLeast(Lifecycle.State.STARTED)
    val display = if (on && started) rememberPresentationDisplay() else null
    val activity = LocalActivity.current
    if (display == null || activity == null) return

    // What the player does while it shows the visualizer, also while it is closed.
    rememberVisualizer()
    val keepOn by prefs.visualizerKeepOn.flow.collectAsState()
    DisposableEffect(keepOn) {
        if (keepOn) activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        onDispose { activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) }
    }
    val song = Graph.player.state.collectAsState().value?.current?.uid
    val newOnSong by prefs.visualizerNewOnSong.flow.collectAsState()
    OnChange(song) { if (newOnSong && !Graph.core.visualizerHeld()) Graph.core.visualizerNext() }

    val hd by prefs.visualizerHd.flow.collectAsState()
    // Android ends a presentation itself when the screen changes its resolution: then it starts again.
    var restarts by remember { mutableIntStateOf(0) }
    DisposableEffect(display.displayId, hd, restarts) {
        val presentation = Presentation(activity, display)
        presentation.setContentView(visualizerSurface(presentation.context) { hd })
        // Only a picture: the phone keeps the focus and the touches.
        presentation.window?.addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE)
        var leaving = false
        presentation.setOnDismissListener {
            onSecondScreen.value = null
            if (!leaving && display.isValid) restarts++
        }
        // The screen may have gone in the meantime; the display listener then ends this.
        if (runCatching { presentation.show() }.isSuccess) onSecondScreen.value = display.name
        onDispose {
            leaving = true
            onSecondScreen.value = null
            presentation.dismiss()
        }
    }
}

/** The first presentation display, while there is one. */
@Composable
private fun rememberPresentationDisplay(): Display? {
    val displays = LocalContext.current.getSystemService<DisplayManager>() ?: return null
    fun first() = displays.getDisplays(DisplayManager.DISPLAY_CATEGORY_PRESENTATION).firstOrNull()
    var display by remember { mutableStateOf(first()) }
    DisposableEffect(displays) {
        val listener = object : DisplayManager.DisplayListener {
            override fun onDisplayAdded(id: Int) {
                display = first()
            }

            override fun onDisplayRemoved(id: Int) {
                display = first()
            }

            override fun onDisplayChanged(id: Int) = Unit
        }
        displays.registerDisplayListener(listener, Handler(Looper.getMainLooper()))
        onDispose { displays.unregisterDisplayListener(listener) }
    }
    return display
}
