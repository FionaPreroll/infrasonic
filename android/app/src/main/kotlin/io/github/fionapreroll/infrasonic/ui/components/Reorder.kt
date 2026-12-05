// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.components

import android.view.KeyEvent.KEYCODE_DPAD_DOWN
import android.view.KeyEvent.KEYCODE_DPAD_LEFT
import android.view.KeyEvent.KEYCODE_DPAD_RIGHT
import android.view.KeyEvent.KEYCODE_DPAD_UP
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.lazy.LazyListState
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
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LocalPinnableContainer
import androidx.compose.ui.layout.PinnableContainer
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.ui.LocalTv
import io.github.fionapreroll.infrasonic.ui.dropTarget
import io.github.fionapreroll.infrasonic.ui.edgeScroll

/**
 * Rows of a list that a handle drags to a new place, like the queue's: the dragged row follows the finger and the rows
 * it passes make room; held at the top or bottom edge, the list scrolls ([edgeScroll]). [onMove] gets the move when
 * the finger lets go. With a remote, the handle picks the row up and ▲ ▼ move it a row at a time ([DragHandle]).
 */
@Stable
class Reorder(internal val count: () -> Int, internal val onMove: (from: Int, to: Int) -> Unit) {
    internal var dragged by mutableStateOf<Int?>(null)

    /** How far the finger moved the dragged row. */
    internal var offset by mutableFloatStateOf(0f)

    /** How far the list scrolled under it meanwhile. */
    internal var scrolled by mutableFloatStateOf(0f)
    internal var rowHeight by mutableFloatStateOf(1f)

    /** Where in the list each row was placed last; the dragged row's [top] and where it was when picked up. */
    internal val tops = HashMap<Int, Float>()
    internal var top by mutableFloatStateOf(0f)
    internal var start = 0f

    /**
     * Keeps the dragged row in the list while it scrolls far away from where the row was, so that the drag goes on;
     * the list places it next to the rows it shows ([top]).
     */
    internal var pin: PinnableContainer.PinnedHandle? = null

    /** How far the rows see the dragged one moved. */
    internal val moved get() = offset + scrolled

    internal fun pickUp(i: Int, pins: PinnableContainer?) {
        dragged = i
        offset = 0f
        scrolled = 0f
        start = tops[i] ?: 0f
        top = start
        pin = pins?.pin()
    }

    /** The key of the row that the remote moves, if one is picked up. */
    internal var moving by mutableStateOf<Any?>(null)

    internal fun drop() {
        dragged = null
        offset = 0f
        scrolled = 0f
        pin?.release()
        pin = null
    }
}

/** Row [i] of [reorder]'s list: where it is drawn while a row is dragged. */
fun Modifier.reorderRow(reorder: Reorder, i: Int): Modifier {
    val d = reorder.dragged
    val target = d?.let { dropTarget(it, reorder.moved, reorder.rowHeight, reorder.count()) }
    val shift = when {
        d == null || target == null -> 0f
        // Under the finger, wherever the list placed it.
        i == d -> reorder.start + reorder.offset - reorder.top
        d < target && i in d + 1..target -> -reorder.rowHeight
        target < d && i in target until d -> reorder.rowHeight
        else -> 0f
    }
    return onPlaced {
        val y = it.positionInParent().y
        reorder.tops[i] = y
        if (i == reorder.dragged) reorder.top = y
    }
        .onSizeChanged { reorder.rowHeight = it.height.toFloat() }
        .zIndex(if (i == d) 1f else 0f)
        .graphicsLayer {
            translationY = shift
            shadowElevation = if (i == d) 8f else 0f
        }
}

/** The handle of the row with [key] in [reorder]'s list, now at [index]; [pins] keeps the row while it is dragged. */
fun Modifier.dragHandle(reorder: Reorder, key: Any, pins: PinnableContainer?, index: () -> Int): Modifier = pointerInput(key) {
    detectDragGestures(
        onDragStart = { reorder.pickUp(index(), pins) },
        onDragEnd = {
            reorder.dragged?.let { from ->
                val to = dropTarget(from, reorder.moved, reorder.rowHeight, reorder.count())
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
        val pins = LocalPinnableContainer.current
        Icon(Icons.Default.DragHandle, stringResource(R.string.drag_to_move), modifier.padding(8.dp).dragHandle(reorder, key, pins, index))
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

/** A [Reorder] for [list] of [count] rows, which it scrolls while a row is held at its top or bottom edge. */
@Composable
fun rememberReorder(count: Int, list: LazyListState, onMove: (from: Int, to: Int) -> Unit): Reorder {
    val n by rememberUpdatedState(count)
    val move by rememberUpdatedState(onMove)
    val reorder = remember { Reorder({ n }) { from, to -> move(from, to) } }
    val dragging = reorder.dragged != null
    LaunchedEffect(list, dragging) {
        if (!dragging) return@LaunchedEffect
        var last = withFrameNanos { it }
        while (true) {
            val now = withFrameNanos { it }
            val height = list.layoutInfo.viewportSize.height.toFloat()
            val by = edgeScroll(reorder.start + reorder.offset, reorder.rowHeight, height, (now - last) / 1e9f)
            last = now
            if (by != 0f) reorder.scrolled += list.scrollBy(by)
        }
    }
    return reorder
}
