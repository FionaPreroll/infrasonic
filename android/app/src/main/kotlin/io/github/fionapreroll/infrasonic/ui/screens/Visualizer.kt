// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import android.app.Activity
import android.view.SurfaceView
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Fullscreen
import androidx.compose.material.icons.filled.FullscreenExit
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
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
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.toRect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.VisualizerSettings
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.VisualizerSize
import io.github.fionapreroll.infrasonic.ui.swipeStep
import io.github.fionapreroll.infrasonic.visualizer.BundleState
import io.github.fionapreroll.infrasonic.visualizer.Presets
import io.github.fionapreroll.infrasonic.visualizer.VisualizerSurface
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlin.math.max
import kotlin.math.roundToInt

/** Longest side of the picture in pixels without HD; the display's scaler enlarges it for free. */
private const val MAX_SIDE = 1280

/** Whether the controls over the visualizer show fully: after a touch, for the UI timeout. */
@Stable
class Awake {
    var on by mutableStateOf(true)
        private set
    private var touches by mutableIntStateOf(0)

    fun wake() {
        on = true
        touches++
    }

    fun rest() {
        on = false
    }

    /** A tap on the picture shows the controls, or hides them. */
    fun toggle() {
        if (on) on = false else wake()
    }

    @Composable
    fun Timeout(seconds: Int) {
        LaunchedEffect(on, touches, seconds) {
            if (on) {
                delay(seconds * 1000L)
                on = false
            }
        }
    }
}

@Composable
fun rememberAwake(): Awake {
    val awake = remember { Awake() }
    val seconds by Graph.prefs.visualizerTimeout.flow.collectAsState()
    awake.Timeout(seconds)
    return awake
}

/** Keeps [awake] while touched, without taking the touch from what is under it. */
fun Modifier.wakes(awake: Awake): Modifier = pointerInput(awake) {
    awaitEachGesture {
        awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        awake.wake()
    }
}

/** [content], which takes no touch while [blocked]: a tap there only wakes [awake] (the first touch on invisible controls). */
@Composable
fun Guarded(blocked: Boolean, awake: Awake, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Box(modifier.wakes(awake)) {
        content()
        if (blocked) Box(Modifier.matchParentSize().pointerInput(Unit) { awaitEachGesture { awaitFirstDown() } })
    }
}

/** The preset on screen and why the visualizer cannot run, if it cannot; with its settings applied. */
@Composable
fun rememberVisualizer(): Pair<String?, String?> {
    val context = LocalContext.current
    val prefs = Graph.prefs
    val seconds by prefs.visualizerSeconds.flow.collectAsState()
    val blend by prefs.visualizerBlend.flow.collectAsState()
    val fps by prefs.visualizerFps.flow.collectAsState()
    var preset by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { Presets.prepare(context.applicationContext) }
    LaunchedEffect(seconds, blend, fps) {
        withContext(Dispatchers.IO) {
            Graph.core.visualizerSetSettings(VisualizerSettings(fps.toUInt(), seconds.toFloat(), blend / 10f))
        }
    }
    LaunchedEffect(Unit) {
        while (true) {
            preset = Graph.core.visualizerPreset()
            error = Graph.core.visualizerError()
            delay(500)
        }
    }
    return preset to error
}

/** Keeps the screen on while shown, if the setting says so. */
@Composable
fun KeepScreenOn() {
    val view = LocalView.current
    val on by Graph.prefs.visualizerKeepOn.flow.collectAsState()
    DisposableEffect(on) {
        view.keepScreenOn = on
        onDispose { view.keepScreenOn = false }
    }
}

/** Hides the status and navigation bars while shown ([hide]); a swipe from the edge brings them back for a moment. */
@Composable
fun HideSystemBars(hide: Boolean) {
    val view = LocalView.current
    DisposableEffect(hide) {
        val window = (view.context as? Activity)?.window
        val insets = window?.let { WindowCompat.getInsetsController(it, view) }
        if (hide) {
            insets?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            insets?.hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose { if (hide) insets?.show(WindowInsetsCompat.Type.systemBars()) }
    }
}

/** Light status bar icons while shown ([dark]), over the picture. */
@Composable
fun LightStatusIcons(dark: Boolean) {
    val view = LocalView.current
    DisposableEffect(dark) {
        val window = (view.context as? Activity)?.window
        val insets = window?.let { WindowCompat.getInsetsController(it, view) }
        val was = insets?.isAppearanceLightStatusBars
        if (dark) insets?.isAppearanceLightStatusBars = false
        onDispose { if (dark && was != null) insets.isAppearanceLightStatusBars = was }
    }
}

/** The Surface the visualizer renders into, at most [MAX_SIDE] pixels on its longest side unless HD is on. */
@Composable
fun VisualizerSurfaceView(modifier: Modifier = Modifier) {
    val hd by Graph.prefs.visualizerHd.flow.collectAsState()
    val full by rememberUpdatedState(hd)
    AndroidView(
        factory = { ctx ->
            SurfaceView(ctx).apply {
                holder.addCallback(VisualizerSurface)
                addOnLayoutChangeListener { v, l, t, r, b, _, _, _, _ -> fit(v as SurfaceView, r - l, b - t, full) }
            }
        },
        update = { fit(it, it.width, it.height, hd) },
        modifier = modifier,
    )
}

private fun fit(view: SurfaceView, w: Int, h: Int, hd: Boolean) {
    val scale = MAX_SIDE.toFloat() / max(w, h).coerceAtLeast(1)
    if (hd || scale >= 1f) {
        view.holder.setSizeFromLayout()
    } else {
        view.holder.setFixedSize((w * scale).roundToInt().coerceAtLeast(1), (h * scale).roundToInt().coerceAtLeast(1))
    }
}

/**
 * The gestures on the picture: a tap ([onTap]), a swipe to the left or right (+1 next, −1 previous, [onSwipe]), and
 * two fingers apart or together (+1 bigger, −1 smaller, [onPinch]).
 */
fun Modifier.visualizerGestures(onTap: () -> Unit, onSwipe: (Int) -> Unit, onPinch: (Int) -> Unit): Modifier = pointerInput(Unit) {
    awaitEachGesture {
        val down = awaitFirstDown(requireUnconsumed = false)
        val velocity = VelocityTracker().apply { addPosition(down.uptimeMillis, down.position) }
        var dx = 0f
        var travelled = 0f
        var spread = 0f
        var pinch = 0
        var fingers = 1
        while (true) {
            val event = awaitPointerEvent()
            val pressed = event.changes.filter { it.pressed }
            if (pressed.isEmpty()) break
            fingers = max(fingers, pressed.size)
            if (pressed.size >= 2) {
                val d = (pressed[0].position - pressed[1].position).getDistance()
                when {
                    spread == 0f -> spread = d
                    pinch == 0 && d > spread * PINCH -> pinch = 1
                    pinch == 0 && d < spread / PINCH -> pinch = -1
                }
            } else if (fingers == 1) {
                val c = pressed[0]
                dx += c.positionChange().x
                travelled += c.positionChange().getDistance()
                velocity.addPosition(c.uptimeMillis, c.position)
            }
            event.changes.forEach { if (it.positionChange() != Offset.Zero) it.consume() }
        }
        when {
            pinch != 0 -> onPinch(pinch)
            fingers > 1 -> {}
            travelled > viewConfiguration.touchSlop -> {
                val step = swipeStep(dx, size.width.toFloat(), velocity.calculateVelocity().x)
                if (step != 0) onSwipe(step)
            }
            else -> onTap()
        }
    }
}

/** How far two fingers have to move apart (or together, by its inverse) to change the size. */
private const val PINCH = 1.3f

/**
 * The visualizer's picture with its gestures; [corner] rounds it on a background of [behind] (in the cover), [shade]
 * darkens its top behind the status and title bars (large). [content] goes on top: arrows and the visualizer bar.
 */
@Composable
fun VisualizerFrame(
    modifier: Modifier,
    awake: Awake,
    onPinch: (Int) -> Unit,
    corner: Dp = 0.dp,
    behind: Color = Color.Black,
    shade: Dp = 0.dp,
    content: @Composable BoxScope.() -> Unit,
) {
    Box(modifier.background(Color.Black).testTag("visualizer")) {
        VisualizerSurfaceView(Modifier.fillMaxSize())
        Box(
            Modifier.fillMaxSize()
                .drawWithContent {
                    if (shade > 0.dp) {
                        drawRect(Brush.verticalGradient(0f to Color.Black.copy(alpha = 0.55f), 1f to Color.Transparent, endY = shade.toPx()))
                    }
                    if (corner > 0.dp) {
                        val r = corner.toPx()
                        val mask = Path().apply {
                            fillType = PathFillType.EvenOdd
                            addRect(size.toRect())
                            addRoundRect(RoundRect(size.toRect(), CornerRadius(r)))
                        }
                        drawPath(mask, behind)
                    }
                }
                .visualizerGestures(
                    onTap = awake::toggle,
                    onSwipe = {
                        if (it > 0) Graph.core.visualizerNext() else Graph.core.visualizerPrevious()
                        awake.wake()
                    },
                    onPinch = onPinch,
                ),
        )
        content()
    }
}

/** ‹ and › at the middle of the picture's edges, for the previous and next preset. */
@Composable
fun BoxScope.PresetArrows(alpha: Float, blocked: Boolean, awake: Awake) {
    @Composable
    fun Arrow(next: Boolean) {
        Guarded(blocked, awake, Modifier.align(if (next) Alignment.CenterEnd else Alignment.CenterStart).padding(4.dp).alpha(alpha)) {
            IconButton(onClick = { if (next) Graph.core.visualizerNext() else Graph.core.visualizerPrevious() }) {
                Icon(
                    if (next) Icons.AutoMirrored.Filled.KeyboardArrowRight else Icons.AutoMirrored.Filled.KeyboardArrowLeft,
                    stringResource(if (next) R.string.visualizer_next else R.string.visualizer_previous),
                    Modifier.background(Color.Black.copy(alpha = 0.3f), CircleShape).padding(2.dp),
                    tint = Color.White,
                )
            }
        }
    }
    Arrow(next = false)
    Arrow(next = true)
}

/** The visualizer bar: the preset's name and the size button (⤢, in full screen ⤡). */
@Composable
fun VisualizerBar(preset: String?, size: VisualizerSize, alpha: Float, blocked: Boolean, awake: Awake, onSize: () -> Unit, modifier: Modifier = Modifier) {
    Guarded(blocked, awake, modifier.alpha(alpha)) {
        Row(
            Modifier.fillMaxWidth().background(Color.Black.copy(alpha = 0.45f), CircleShape).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Spacer(Modifier.size(48.dp))
            Text(
                presetLabel(preset),
                Modifier.weight(1f),
                color = Color.White,
                style = MaterialTheme.typography.titleSmall,
                textAlign = TextAlign.Center,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            SizeButton(size == VisualizerSize.Full, onSize)
        }
    }
}

/** ⤢ one size bigger, or in full screen ⤡ back to the size before. */
@Composable
fun SizeButton(full: Boolean, onClick: () -> Unit, modifier: Modifier = Modifier) {
    IconButton(onClick = onClick, modifier) {
        Icon(
            if (full) Icons.Default.FullscreenExit else Icons.Default.Fullscreen,
            stringResource(if (full) R.string.visualizer_smaller else R.string.visualizer_bigger),
            tint = Color.White,
        )
    }
}

/** Why the visualizer cannot run, over its picture. */
@Composable
fun BoxScope.VisualizerError(error: String?) {
    error?.let {
        Text(
            stringResource(R.string.visualizer_unavailable, it),
            Modifier.align(Alignment.Center).padding(16.dp),
            color = Color.White,
            textAlign = TextAlign.Center,
        )
    }
}

/** What the preset on screen is called: the visualizer's own scenes by their names, presets by their file names. */
@Composable
fun presetLabel(preset: String?): String = when (preset) {
    null -> stringResource(R.string.visualizer)
    "builtin:oscilloscope" -> stringResource(R.string.visualizer_oscilloscope)
    "builtin:waterfall" -> stringResource(R.string.visualizer_waterfall)
    else -> preset
}


/** The offer of a preset collection and its download (see [Presets]). */
@Composable
fun PresetBundleDialog() {
    val state by Presets.state.collectAsState()
    val context = LocalContext.current.applicationContext
    when (val s = state) {
        is BundleState.Available -> AlertDialog(
            onDismissRequest = Presets::dismiss,
            title = { Text(stringResource(R.string.visualizer_bundle_title)) },
            text = {
                val presets = pluralStringResource(R.plurals.visualizer_presets_count, s.bundle.presets, s.bundle.presets)
                Text(stringResource(R.string.visualizer_bundle_text, s.bundle.version, presets, s.bundle.megabytes()))
            },
            confirmButton = {
                TextButton({ Presets.download(context, s.bundle) }) { Text(stringResource(R.string.visualizer_download)) }
            },
            dismissButton = { TextButton(Presets::dismiss) { Text(stringResource(R.string.update_later)) } },
        )
        is BundleState.Downloading, BundleState.Installing -> AlertDialog(
            onDismissRequest = {},
            title = { Text(stringResource(R.string.visualizer_bundle_title)) },
            text = {
                Column {
                    if (s is BundleState.Downloading) {
                        LinearProgressIndicator(progress = { s.progress }, modifier = Modifier.fillMaxWidth())
                    } else {
                        Text(stringResource(R.string.visualizer_installing))
                        Spacer(Modifier.height(8.dp))
                        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                    }
                }
            },
            confirmButton = {},
            dismissButton = {
                if (s is BundleState.Downloading) TextButton(Presets::dismiss) { Text(stringResource(R.string.cancel)) }
            },
        )
        BundleState.Failed -> AlertDialog(
            onDismissRequest = Presets::dismiss,
            title = { Text(stringResource(R.string.visualizer_bundle_title)) },
            text = { Text(stringResource(R.string.visualizer_bundle_failed)) },
            confirmButton = { TextButton(Presets::dismiss) { Text(stringResource(R.string.ok)) } },
        )
        else -> {}
    }
}
