// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.components

import android.view.KeyEvent.KEYCODE_DPAD_DOWN
import android.view.KeyEvent.KEYCODE_DPAD_LEFT
import android.view.KeyEvent.KEYCODE_DPAD_RIGHT
import android.view.KeyEvent.KEYCODE_DPAD_UP
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.DragHandle
import androidx.compose.material.icons.filled.SwapVert
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.ui.LocalTv
import io.github.fionapreroll.infrasonic.ui.dropTarget

/**
 * Rows of a list that a handle drags to a new place, like the queue's: the dragged row follows the finger and the rows
 * it passes make room; [onMove] gets the move when the finger lets go. With a remote, the handle picks the row up and
 * ▲ ▼ move it a row at a time ([DragHandle]).
 */
@Stable
class Reorder(internal val count: () -> Int, internal val onMove: (from: Int, to: Int) -> Unit) {
    internal var dragged by mutableStateOf<Int?>(null)
    internal var offset by mutableFloatStateOf(0f)
    internal var rowHeight by mutableFloatStateOf(1f)

    /** The key of the row that the remote moves, if one is picked up. */
    internal var moving by mutableStateOf<Any?>(null)

    internal fun drop() {
        dragged = null
        offset = 0f
    }
}

/** Row [i] of [reorder]'s list: where it is drawn while a row is dragged. */
fun Modifier.reorderRow(reorder: Reorder, i: Int): Modifier {
    val d = reorder.dragged
    val target = d?.let { dropTarget(it, reorder.offset, reorder.rowHeight, reorder.count()) }
    val shift = when {
        d == null || target == null -> 0f
        i == d -> reorder.offset
        d < target && i in d + 1..target -> -reorder.rowHeight
        target < d && i in target until d -> reorder.rowHeight
        else -> 0f
    }
    return onSizeChanged { reorder.rowHeight = it.height.toFloat() }
        .zIndex(if (i == d) 1f else 0f)
        .graphicsLayer {
            translationY = shift
            shadowElevation = if (i == d) 8f else 0f
        }
}

/** The handle of the row with [key] in [reorder]'s list, now at [index]. */
fun Modifier.dragHandle(reorder: Reorder, key: Any, index: () -> Int): Modifier = pointerInput(key) {
    detectDragGestures(
        onDragStart = {
            reorder.dragged = index()
            reorder.offset = 0f
        },
        onDragEnd = {
            reorder.dragged?.let { from ->
                val to = dropTarget(from, reorder.offset, reorder.rowHeight, reorder.count())
                if (to != from) reorder.onMove(from, to)
            }
            reorder.drop()
        },
        onDragCancel = reorder::drop,
    ) { change, amount ->
        change.consume()
        reorder.offset += amount.y
    }
}

/** Where ▲ (-1) or ▼ (+1) moves the row at [from] in a list of [count]; null at either end. */
fun keyMoveTarget(from: Int, by: Int, count: Int): Int? = (from + by).takeIf { from >= 0 && it in 0 until count }

/**
 * The handle of the row with [key], now at [index], in [reorder]'s list. On a touchscreen it is dragged; on a TV it is
 * a button for the remote: OK picks the row up, ▲ ▼ move it, OK or Back put it down.
 */
@Composable
fun DragHandle(reorder: Reorder, key: Any, modifier: Modifier = Modifier, index: () -> Int) {
    if (!LocalTv.current) {
        Icon(Icons.Default.DragHandle, stringResource(R.string.drag_to_move), modifier.padding(8.dp).dragHandle(reorder, key, index))
        return
    }
    val moving = reorder.moving == key
    val view = remember { BringIntoViewRequester() }
    BackHandler(moving) { reorder.moving = null }
    // The row keeps the focus as it moves; the list follows it.
    val at = index()
    LaunchedEffect(at, moving) { if (moving) view.bringIntoView() }
    val keys = modifier.bringIntoViewRequester(view).onPreviewKeyEvent { e ->
        if (!moving) return@onPreviewKeyEvent false
        val by = when (e.nativeKeyEvent.keyCode) {
            KEYCODE_DPAD_UP -> -1
            KEYCODE_DPAD_DOWN -> 1
            // Sideways the focus would leave the row it carries.
            KEYCODE_DPAD_LEFT, KEYCODE_DPAD_RIGHT -> 0
            else -> return@onPreviewKeyEvent false
        }
        if (e.type == KeyEventType.KeyDown && by != 0) {
            val from = index()
            keyMoveTarget(from, by, reorder.count())?.let { reorder.onMove(from, it) }
        }
        true
    }
    // One button either way, so that it keeps the focus.
    IconButton(
        { reorder.moving = if (moving) null else key },
        keys.testTag(if (moving) "moving" else "move"),
        colors = if (moving) IconButtonDefaults.filledIconButtonColors() else IconButtonDefaults.iconButtonColors(),
    ) {
        Icon(if (moving) Icons.Default.SwapVert else Icons.Default.DragHandle, stringResource(if (moving) R.string.tv_put_down else R.string.tv_move))
    }
}

/** A [Reorder] for a list of [count] rows. */
@Composable
fun rememberReorder(count: Int, onMove: (from: Int, to: Int) -> Unit): Reorder {
    val n by rememberUpdatedState(count)
    val move by rememberUpdatedState(onMove)
    return remember { Reorder({ n }, { from, to -> move(from, to) }) }
}
