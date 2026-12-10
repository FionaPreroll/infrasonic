// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.data.Navigation
import io.github.fionapreroll.infrasonic.data.Section
import io.github.fionapreroll.infrasonic.data.Shown
import io.github.fionapreroll.infrasonic.ui.Screen
import io.github.fionapreroll.infrasonic.ui.components.DragHandle
import io.github.fionapreroll.infrasonic.ui.components.Reorder
import io.github.fionapreroll.infrasonic.ui.components.SectionTitle
import io.github.fionapreroll.infrasonic.ui.components.rememberReorder
import io.github.fionapreroll.infrasonic.ui.components.reorderRow
import io.github.fionapreroll.infrasonic.ui.label

/** [this] with the item at [from] moved to [to]. */
internal fun <T> List<T>.moved(from: Int, to: Int): List<T> = toMutableList().apply { add(to, removeAt(from)) }

/**
 * Settings › Appearance › Navigation (NAV-config): which sections and album lists there are and in which order. The
 * first four sections go into the bottom bar, the others under More.
 */
@Composable
fun NavigationSettingsScreen() {
    val navigation by Graph.prefs.navigation.flow.collectAsState()
    fun save(n: Navigation) {
        Graph.prefs.navigation.value = n.fixed()
    }
    // Android has no radio; it keeps its place for the other players.
    val sections = navigation.sections.filter { it.id != Section.Radio }
    fun saveSections(list: List<Shown<Section>>) {
        val radio = navigation.sections.indexOfFirst { it.id == Section.Radio }
        val all = list.toMutableList()
        if (radio >= 0) all.add(radio.coerceAtMost(all.size), navigation.sections[radio])
        save(navigation.copy(sections = all))
    }
    val lists = navigation.albumLists
    val rows = rememberLazyListState()
    val sectionMoves = rememberReorder(sections.size, rows) { from, to -> saveSections(sections.moved(from, to)) }
    val listMoves = rememberReorder(lists.size, rows) { from, to -> save(navigation.copy(albumLists = lists.moved(from, to))) }
    Screen(stringResource(R.string.navigation)) {
        LazyColumn(Modifier.fillMaxSize(), state = rows) {
            item {
                Text(
                    stringResource(R.string.navigation_hint),
                    Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            item { SectionTitle(stringResource(R.string.navigation_sections)) }
            itemsIndexed(sections, key = { _, s -> "section/${s.id.id}" }) { i, s ->
                ShownRow(stringResource(s.id.label), s.shown, sectionMoves, "section/${s.id.id}", i, { sections.indexOfFirst { it.id == s.id } }) { on ->
                    saveSections(sections.map { if (it.id == s.id) it.copy(shown = on) else it })
                }
            }
            item { SectionTitle(stringResource(R.string.albums)) }
            itemsIndexed(lists, key = { _, l -> "list/${l.id.id}" }) { i, l ->
                ShownRow(stringResource(l.id.label), l.shown, listMoves, "list/${l.id.id}", i, { lists.indexOfFirst { it.id == l.id } }) { on ->
                    save(navigation.copy(albumLists = lists.map { if (it.id == l.id) it.copy(shown = on) else it }))
                }
            }
        }
    }
}

/** A section or album list: its handle to move it, its name and a switch to show it. */
@Composable
private fun ShownRow(
    name: String,
    shown: Boolean,
    reorder: Reorder,
    key: String,
    i: Int,
    index: () -> Int,
    onShown: (Boolean) -> Unit,
) {
    ListItem(
        modifier = Modifier.reorderRow(reorder, i),
        leadingContent = { DragHandle(reorder, key, index = index) },
        headlineContent = { Text(name) },
        trailingContent = { Switch(shown, onShown) },
    )
}
