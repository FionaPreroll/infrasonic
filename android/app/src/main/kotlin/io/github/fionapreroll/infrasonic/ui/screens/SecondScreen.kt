// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import android.app.Presentation
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.Looper
import android.view.Display
import android.view.WindowManager
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.content.getSystemService
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import androidx.lifecycle.setViewTreeLifecycleOwner
import androidx.savedstate.setViewTreeSavedStateRegistryOwner
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.Song
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.components.Cover
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlin.math.max

/** The name of the second screen that is connected, null while there is none or the app is in the background. */
val secondScreen = MutableStateFlow<String?>(null)

/** The name of the second screen the visualizer shows on, null while it shows on the phone. */
val onSecondScreen = MutableStateFlow<String?>(null)

/**
 * The visualizer alone, full screen, on a second screen: a TV or monitor by cable or by screen mirroring (Miracast),
 * which Android offers apps as a presentation display. It shows there while the app is open and Settings › Visualizer
 * (or the cast button in the player) says so, with the song's title, the frame rate and the batteries over it as the
 * settings say; the phone stays the player with the cover, and its visualizer bar the remote.
 */
@Composable
fun SecondScreenVisualizer() {
    val prefs = Graph.prefs
    val on by prefs.visualizerSecondScreen.flow.collectAsState()
    val started = LocalLifecycleOwner.current.lifecycle.currentStateAsState().value.isAtLeast(Lifecycle.State.STARTED)
    val display = if (started) rememberPresentationDisplay() else null
    DisposableEffect(display) {
        secondScreen.value = display?.name
        onDispose { secondScreen.value = null }
    }
    val activity = LocalActivity.current as? ComponentActivity
    if (!on || display == null || activity == null) return

    // What the player does while it shows the visualizer, also while it is closed.
    val status by rememberUpdatedState(rememberVisualizer())
    val keepOn by prefs.visualizerKeepOn.flow.collectAsState()
    DisposableEffect(keepOn) {
        if (keepOn) activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        onDispose { activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON) }
    }
    FollowSongs(true)

    val side = rememberRendering().side
    // Android ends a presentation itself when the screen changes its resolution: then it starts again.
    var restarts by remember { mutableIntStateOf(0) }
    DisposableEffect(display.displayId, side, restarts) {
        val presentation = Presentation(activity, display)
        val context = presentation.context
        presentation.setContentView(
            FrameLayout(context).apply {
                addView(visualizerSurface(context) { side })
                addView(ComposeView(context).apply { setContent { PictureOverlay(status) } })
                // Compose finds these from its view up; a presentation, a window of its own, has none.
                setViewTreeLifecycleOwner(activity)
                setViewTreeSavedStateRegistryOwner(activity)
            },
        )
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

/** How long the title shows on the second screen after a song starts, if the setting says so. */
private const val TITLE_MS = 8_000L

/** Whether the second screen shows the title, by the setting (0 never, 1 when a song starts, 2 always). */
fun secondScreenTitle(setting: Int, songStarting: Boolean): Boolean = setting == 2 || (setting == 1 && songStarting)

/**
 * Over the visualizer's picture on a second screen or a TV, as the settings say: the frame rate and the batteries at the
 * top right, the song with its cover at the bottom left. With [info] (OK on the TV's remote) the song shows anyway, and
 * the preset at the bottom right. Nobody touches it, so it does not wait for a touch.
 */
@Composable
fun PictureOverlay(status: VisualizerStatus, info: Boolean = false) {
    val prefs = Graph.prefs
    val item = Graph.player.state.collectAsState().value?.current
    val setting by prefs.visualizerScreenTitle.flow.collectAsState()
    val cover by prefs.visualizerCover.flow.collectAsState()
    var starting by remember { mutableStateOf(true) }
    LaunchedEffect(item?.uid) {
        starting = true
        delay(TITLE_MS)
        starting = false
    }
    val title by animateFloatAsState(if (item != null && (info || secondScreenTitle(setting, starting))) 1f else 0f, tween(800), label = "title")
    val preset by animateFloatAsState(if (info) 1f else 0f, tween(400), label = "preset")
    MaterialTheme(colorScheme = darkColorScheme()) {
        Box(Modifier.fillMaxSize().testTag("second-screen")) {
            Box(
                Modifier.align(Alignment.BottomCenter).fillMaxWidth().fillMaxHeight(0.35f).alpha(max(title, preset))
                    .background(Brush.verticalGradient(0f to Color.Transparent, 1f to Color.Black.copy(alpha = 0.55f))),
            )
            // TVs may cut off the edges of the picture: all stays 5 % inside.
            Box(Modifier.fillMaxSize().padding(horizontal = 48.dp, vertical = 27.dp)) {
                VisualizerIndicators(status.fps, awake = false, barsHidden = true, Modifier.align(Alignment.TopEnd))
                item?.let { SongTitle(it.song, cover, Modifier.align(Alignment.BottomStart).alpha(title).testTag("second-screen-title")) }
                if (preset > 0f) PresetName(status, Modifier.align(Alignment.BottomEnd).alpha(preset))
            }
        }
    }
}

/** The preset on screen, with a lock while it is held. */
@Composable
private fun PresetName(status: VisualizerStatus, modifier: Modifier) {
    Row(modifier.widthIn(max = 360.dp), verticalAlignment = Alignment.CenterVertically) {
        if (status.held) Icon(Icons.Default.Lock, stringResource(R.string.visualizer_held), Modifier.padding(end = 8.dp), tint = Color.White)
        Text(presetLabel(status.preset), color = Color.White, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun SongTitle(song: Song, cover: Boolean, modifier: Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        if (cover) Cover(song.coverArt, Modifier.padding(end = 16.dp).size(72.dp), size = 300, corner = 8.dp)
        Column {
            Text(song.title, color = Color.White, style = MaterialTheme.typography.headlineSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                song.artist,
                color = Color.White.copy(alpha = 0.8f),
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
