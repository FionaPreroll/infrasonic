// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.components

import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.zIndex
import io.github.fionapreroll.infrasonic.ui.dropTarget

/**
 * Rows of a list that a handle drags to a new place, like the queue's: the dragged row follows the finger and the rows
 * it passes make room; [onMove] gets the move when the finger lets go.
 */
@Stable
class Reorder(internal val count: () -> Int, internal val onMove: (from: Int, to: Int) -> Unit) {
    internal var dragged by mutableStateOf<Int?>(null)
    internal var offset by mutableFloatStateOf(0f)
    internal var rowHeight by mutableFloatStateOf(1f)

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

/** A [Reorder] for a list of [count] rows. */
@Composable
fun rememberReorder(count: Int, onMove: (from: Int, to: Int) -> Unit): Reorder {
    val n by rememberUpdatedState(count)
    val move by rememberUpdatedState(onMove)
    return remember { Reorder({ n }, { from, to -> move(from, to) }) }
}
