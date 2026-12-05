// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.fionapreroll.infrasonic.ui.components.DragHandle
import io.github.fionapreroll.infrasonic.ui.components.rememberReorder
import io.github.fionapreroll.infrasonic.ui.components.reorderRow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** A row dragged to the bottom of the list and held there scrolls the list along and lands far below. */
@RunWith(AndroidJUnit4::class)
class ReorderTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun holdingADraggedRowAtTheEdgeScrollsTheList() {
        var moved: Pair<Int, Int>? = null
        lateinit var list: LazyListState
        compose.setContent {
            list = rememberLazyListState()
            val reorder = rememberReorder(200, list) { from, to -> moved = from to to }
            MaterialTheme {
                LazyColumn(Modifier.height(400.dp), state = list) {
                    items(200, key = { it }) { i ->
                        Row(Modifier.reorderRow(reorder, i).fillMaxWidth().height(50.dp)) {
                            Text("row $i", Modifier.weight(1f))
                            DragHandle(reorder, i, Modifier.testTag("drag-$i")) { i }
                        }
                    }
                }
            }
        }
        // The scrolling runs every frame for as long as the row is held: the clock must not wait for it to end.
        compose.mainClock.autoAdvance = false
        compose.onNodeWithTag("drag-1").performTouchInput {
            down(center)
            moveBy(Offset(0f, 400.dp.toPx()))
        }
        compose.mainClock.advanceTimeBy(3000)
        val first = list.firstVisibleItemIndex
        assertTrue("scrolled to $first", first > 30)
        // Far from where it was, the row is still held and lands among the rows on screen.
        compose.onNodeWithTag("drag-1").performTouchInput { up() }
        compose.mainClock.advanceTimeBy(500)
        assertEquals(1, moved?.first)
        val to = moved!!.second
        assertTrue("dropped at $to, showing from $first", to in first..first + 10)
    }
}
