// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import android.view.KeyEvent.KEYCODE_BUTTON_A
import android.view.KeyEvent.KEYCODE_DPAD_CENTER
import android.view.KeyEvent.KEYCODE_DPAD_DOWN
import android.view.KeyEvent.KEYCODE_DPAD_LEFT
import android.view.KeyEvent.KEYCODE_DPAD_RIGHT
import android.view.KeyEvent.KEYCODE_DPAD_UP
import android.view.KeyEvent.KEYCODE_ENTER
import android.view.KeyEvent.KEYCODE_MENU
import android.view.KeyEvent.KEYCODE_NUMPAD_ENTER
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.focusable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material.icons.filled.Lyrics
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.PlayState
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.LocalNav
import io.github.fionapreroll.infrasonic.ui.PlayerView
import io.github.fionapreroll.infrasonic.ui.Routes
import io.github.fionapreroll.infrasonic.ui.components.Cover
import io.github.fionapreroll.infrasonic.ui.components.SidePanel
import io.github.fionapreroll.infrasonic.ui.components.formatTime
import io.github.fionapreroll.infrasonic.visualizer.VisualizerControl
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.filterNotNull

/**
 * The player on a TV, for its remote: the cover beside the song and large buttons, kept clear of the edges a TV may
 * cut off; or the visualizer over the whole screen, which opens as on the phone (Settings › Visualizer). D-pad and OK
 * work the buttons, the remote's media keys go to the playback service as everywhere, Back leaves the visualizer and
 * then the player. Everything goes through [Graph.player], which a phone as remote will drive as well.
 */
@Composable
fun TvPlayerScreen(asked: MutableStateFlow<Boolean?>? = Graph.receiver?.visualizer) {
    val prefs = Graph.prefs
    var visualizer by rememberSaveable {
        mutableStateOf(PlayerView.opening(prefs.visualizerOnOpen.value, prefs.visualizerShown.value, prefs.visualizerSize.value).visualizer)
    }
    fun show(on: Boolean) {
        visualizer = on
        prefs.visualizerShown.value = on
    }
    // A phone asks for the visualizer or the player.
    LaunchedEffect(asked) {
        asked?.filterNotNull()?.collect {
            show(it)
            asked.value = null
        }
    }
    if (visualizer) {
        BackHandler { show(false) }
        TvVisualizer()
    } else {
        TvNowPlaying { show(true) }
    }
}

@Composable
private fun TvNowPlaying(onVisualizer: () -> Unit) {
    val st by Graph.player.state.collectAsState()
    val song = st?.current?.song
    val playing = st?.state == PlayState.PLAYING || st?.state == PlayState.BUFFERING
    // The focus starts on ⏯, or on the visualizer while nothing plays.
    val first = remember { FocusRequester() }
    LaunchedEffect(song == null) { first.requestFocus() }
    var panel by rememberSaveable { mutableStateOf<TvPanel?>(null) }
    val nav = LocalNav.current
    Row(
        Modifier.fillMaxSize().padding(horizontal = 48.dp, vertical = 27.dp).testTag("tv-player"),
        horizontalArrangement = Arrangement.spacedBy(48.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(song?.coverArt, Modifier.fillMaxHeight(0.8f).aspectRatio(1f, matchHeightConstraintsFirst = true), size = 800, corner = 12.dp)
        Column(Modifier.weight(1f)) {
            Text(
                song?.title ?: stringResource(R.string.nothing_playing),
                style = MaterialTheme.typography.displaySmall,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            if (song != null) {
                val dim = MaterialTheme.colorScheme.onSurfaceVariant
                Text(song.artist, color = dim, style = MaterialTheme.typography.headlineSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(song.album, color = dim, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Spacer(Modifier.height(32.dp))
                Progress(st?.duration ?: song.duration?.toDouble())
            }
            if (song != null) {
                Spacer(Modifier.height(32.dp))
                Row(horizontalArrangement = Arrangement.spacedBy(24.dp)) {
                    TvButton(Icons.Default.SkipPrevious, stringResource(R.string.previous)) { Graph.player.previous() }
                    TvButton(
                        if (playing) Icons.Default.Pause else Icons.Default.PlayArrow,
                        stringResource(if (playing) R.string.pause else R.string.play),
                        Modifier.focusRequester(first),
                    ) { Graph.player.togglePause() }
                    TvButton(Icons.Default.SkipNext, stringResource(R.string.next)) { Graph.player.next() }
                }
            }
            // Below the song's buttons, smaller: what else the player shows.
            Spacer(Modifier.height(24.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                val small = 56.dp
                TvButton(Icons.Default.AutoAwesome, stringResource(R.string.visualizer), if (song == null) Modifier.focusRequester(first) else Modifier, small, onVisualizer)
                TvButton(Icons.AutoMirrored.Filled.QueueMusic, stringResource(R.string.queue_short), size = small) { panel = TvPanel.Queue }
                if (song != null) TvButton(Icons.Default.Lyrics, stringResource(R.string.lyrics), size = small) { panel = TvPanel.Lyrics }
                TvButton(Icons.Default.Settings, stringResource(R.string.settings), size = small) { nav.navigate(Routes.SETTINGS) }
            }
        }
    }
    when (panel) {
        TvPanel.Queue -> SidePanel({ panel = null }) { QueuePane() }
        TvPanel.Lyrics -> if (song != null) SidePanel({ panel = null }) { LyricsPane(song) }
        null -> {}
    }
}

/** What the TV player shows in a panel at the side. */
private enum class TvPanel { Queue, Lyrics }

/** Where the song is; on its own, so that the position does not redraw the rest of the player. */
@Composable
private fun Progress(duration: Double?) {
    val position by Graph.player.position.collectAsState()
    if (duration != null && duration > 0) {
        LinearProgressIndicator(progress = { (position / duration).toFloat().coerceIn(0f, 1f) }, modifier = Modifier.fillMaxWidth())
    }
    Row(Modifier.fillMaxWidth().padding(top = 8.dp)) {
        Text(formatTime(position), style = MaterialTheme.typography.titleMedium)
        Spacer(Modifier.weight(1f))
        Text(formatTime(duration), style = MaterialTheme.typography.titleMedium)
    }
}

/** A round button that grows and fills with the accent colour while it has the focus, to be seen from the sofa. */
@Composable
private fun TvButton(icon: ImageVector, label: String, modifier: Modifier = Modifier, size: Dp = 72.dp, onClick: () -> Unit) {
    val interaction = remember { MutableInteractionSource() }
    val focused by interaction.collectIsFocusedAsState()
    val colors = MaterialTheme.colorScheme
    Surface(
        onClick = onClick,
        modifier = modifier.size(size).graphicsLayer {
            scaleX = if (focused) 1.15f else 1f
            scaleY = scaleX
        },
        shape = CircleShape,
        color = if (focused) colors.primary else colors.surfaceContainerHigh,
        contentColor = if (focused) colors.onPrimary else colors.onSurface,
        interactionSource = interaction,
    ) {
        Box(contentAlignment = Alignment.Center) { Icon(icon, label, Modifier.size(size / 2)) }
    }
}

/** What a key of the remote or a controller does over the TV's visualizer. */
enum class TvVisualizerKey { Previous, Next, Presets, Skip, Info, Hold }

/**
 * ◀ ▶ the previous or next preset, ▲ the preset list, ▼ skips the preset (⊘ on a phone), OK the song and the preset
 * (held long, it holds the preset), ☰ holds the preset; null for the keys it leaves alone (Back, the media keys).
 */
fun tvVisualizerKey(keyCode: Int): TvVisualizerKey? = when (keyCode) {
    KEYCODE_DPAD_LEFT -> TvVisualizerKey.Previous
    KEYCODE_DPAD_RIGHT -> TvVisualizerKey.Next
    KEYCODE_DPAD_UP -> TvVisualizerKey.Presets
    KEYCODE_DPAD_DOWN -> TvVisualizerKey.Skip
    KEYCODE_DPAD_CENTER, KEYCODE_ENTER, KEYCODE_NUMPAD_ENTER, KEYCODE_BUTTON_A -> TvVisualizerKey.Info
    KEYCODE_MENU -> TvVisualizerKey.Hold
    else -> null
}

/**
 * The visualizer over the whole TV, by the keys of [tvVisualizerKey], with the overlay of the second screen. After a
 * skip, OK takes it back while the message shows.
 */
@Composable
private fun TvVisualizer() {
    val status = rememberVisualizer()
    val awake = rememberAwake()
    val actions = rememberPresetActions()
    val focus = remember { FocusRequester() }
    // OK held long holds the preset; then letting go of it does not toggle the overlay.
    var heldByOk by remember { mutableStateOf(false) }
    val undoByOk = stringResource(R.string.tv_undo)
    KeepScreenOn()
    FollowSongs(true)

    fun onKey(event: KeyEvent): Boolean {
        val native = event.nativeKeyEvent
        val key = tvVisualizerKey(native.keyCode) ?: return false
        when (event.type) {
            // Only the first press: a held ◀ or ▶ would load one preset after another.
            KeyEventType.KeyDown -> when {
                key == TvVisualizerKey.Info && native.isLongPress -> {
                    heldByOk = true
                    actions.holdShown()
                }
                native.repeatCount > 0 -> {}
                key == TvVisualizerKey.Previous || key == TvVisualizerKey.Next -> {
                    if (key == TvVisualizerKey.Next) Graph.core.visualizerNext() else Graph.core.visualizerPrevious()
                    awake.wake()
                }
                key == TvVisualizerKey.Presets -> actions.sheet = true
                // The preset on screen now: the status is up to half a second behind a ◀ ▶ just before.
                key == TvVisualizerKey.Skip -> VisualizerControl.preset()?.let { actions.skip(it, undoByOk) }
                key == TvVisualizerKey.Hold -> actions.holdShown()
                else -> {}
            }
            KeyEventType.KeyUp -> if (key == TvVisualizerKey.Info) {
                val undo = actions.snackbar.currentSnackbarData?.takeIf { it.visuals.actionLabel != null }
                when {
                    heldByOk -> {}
                    undo != null -> undo.performAction()
                    else -> awake.toggle()
                }
                heldByOk = false
            }
            else -> {}
        }
        return true
    }

    VisualizerFrame(
        Modifier.fillMaxSize().onKeyEvent(::onKey).focusRequester(focus).focusable(),
        awake,
        status.held,
        actions,
        onPinch = {},
    ) {
        VisualizerError(status.error, status.measuring)
        PictureOverlay(status, info = awake.on)
        if (!actions.sheet) {
            VisualizerSnackbar(actions.snackbar, Modifier.align(Alignment.BottomCenter).padding(horizontal = 48.dp, vertical = 27.dp))
        }
        if (awake.on) {
            Text(
                stringResource(R.string.tv_visualizer_keys),
                Modifier.align(Alignment.TopStart).padding(horizontal = 48.dp, vertical = 27.dp),
                color = Color.White.copy(alpha = 0.8f),
                style = MaterialTheme.typography.titleSmall,
            )
        }
    }
    if (actions.sheet) PresetSheet(status, actions) { actions.sheet = false }
    // Back from the preset list: the keys are the visualizer's again.
    LaunchedEffect(actions.sheet) { if (!actions.sheet) focus.requestFocus() }
}
