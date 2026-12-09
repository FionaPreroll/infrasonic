// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.components

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.PlaylistAdd
import androidx.compose.material.icons.filled.QueuePlayNext
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.Song
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.LocalTv
import io.github.fionapreroll.infrasonic.ui.swipeStep
import io.github.fionapreroll.infrasonic.ui.toast
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.sign

/**
 * A song or an album in a list that a swipe queues: to the right it goes to the end of the queue, to the left right
 * after the song that plays. The row follows the finger over what the swipe will do and springs back; [swipeStep]
 * decides whether it went far or fast enough. Without [songs] it is only the row; on a TV the menu does it.
 */
@Composable
fun QueueSwipe(songs: (suspend () -> List<Song>)?, content: @Composable () -> Unit) {
    if (songs == null || LocalTv.current) {
        content()
        return
    }
    val context = LocalContext.current
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val load by rememberUpdatedState(songs)
    val offset = remember { Animatable(0f) }
    var width by remember { mutableFloatStateOf(1f) }
    val velocity = remember { VelocityTracker() }
    val side by remember { derivedStateOf { sign(offset.value) } }
    fun queue(next: Boolean) = scope.launch {
        runCatching { load() }
            .onSuccess { if (next) Graph.player.enqueueNext(it) else Graph.player.enqueue(it) }
            .onFailure { context.toast(it) }
    }
    val playNext = stringResource(R.string.play_next)
    val addToQueue = stringResource(R.string.add_to_queue)
    Box(
        Modifier
            .onSizeChanged { width = it.width.toFloat() }
            .semantics {
                customActions = listOf(
                    CustomAccessibilityAction(playNext) { queue(next = true); true },
                    CustomAccessibilityAction(addToQueue) { queue(next = false); true },
                )
            }
            .pointerInput(Unit) {
                // How far the finger went, counted here: the row's offset follows in coroutines, which may not have
                // run yet when the finger lets go.
                var dragged = 0f
                detectHorizontalDragGestures(
                    onDragStart = {
                        velocity.resetTracking()
                        dragged = 0f
                    },
                    onDragEnd = {
                        val step = swipeStep(dragged, width, velocity.calculateVelocity().x)
                        if (step != 0) {
                            haptics.performHapticFeedback(HapticFeedbackType.Confirm)
                            // swipeStep counts a swipe to the left as the next song.
                            queue(next = step > 0)
                        }
                        scope.launch { offset.animateTo(0f) }
                    },
                    onDragCancel = { scope.launch { offset.animateTo(0f) } },
                ) { change, dx ->
                    change.consume()
                    dragged += dx
                    velocity.addPosition(change.uptimeMillis, change.position)
                    scope.launch { offset.snapTo(dragged) }
                }
            },
    ) {
        if (side != 0f) {
            Row(
                Modifier.matchParentSize().background(MaterialTheme.colorScheme.secondaryContainer).padding(horizontal = 24.dp),
                horizontalArrangement = if (side > 0) Arrangement.Start else Arrangement.End,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(
                    if (side > 0) Icons.AutoMirrored.Filled.PlaylistAdd else Icons.Default.QueuePlayNext,
                    if (side > 0) addToQueue else playNext,
                    // Brighter the closer the swipe gets to queueing.
                    Modifier.testTag("queue-swipe").graphicsLayer { alpha = (abs(offset.value) / (width * 0.3f)).coerceIn(0.3f, 1f) },
                    tint = MaterialTheme.colorScheme.onSecondaryContainer,
                )
            }
        }
        Box(Modifier.graphicsLayer { translationX = offset.value }.background(MaterialTheme.colorScheme.surface)) { content() }
    }
}
