// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.components

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import io.github.fionapreroll.infrasonic.data.Connection
import io.github.fionapreroll.infrasonic.data.Graph
import kotlinx.coroutines.flow.distinctUntilChanged

/** The pages of a list loaded so far, and whether there are more (UX-paging). */
@Stable
class Paging<T> internal constructor(initial: List<T>, end: Boolean) {
    val items = mutableStateListOf<T>().apply { addAll(initial) }
    var end by mutableStateOf(end)
        internal set
    var loading by mutableStateOf(false)
        internal set
    var error by mutableStateOf<Throwable?>(null)
}

/** What [rememberPaging] keeps in [io.github.fionapreroll.infrasonic.data.PageCache]. */
private class Pages<T>(val items: List<T>, val end: Boolean)

/**
 * A list that loads [size] items at a time with [load] (from an offset) while [lastVisible] is near its end, also
 * after an error was put away; [once] lists (random ones) have one page. The pages loaded stay in memory, so that coming back to the list shows
 * them at once and where it was left (UX-back); stale ones load again from the start, keeping what is shown meanwhile.
 */
@Composable
fun <T> rememberPaging(
    page: String,
    size: Int,
    lastVisible: () -> Int,
    once: Boolean = false,
    load: suspend (offset: Int) -> List<T>,
): Paging<T> {
    val server by Graph.servers.activeId.collectAsState()
    val offline = Graph.servers.connection.collectAsState().value is Connection.Offline
    val cacheKey = Graph.pages.key(server, offline, page)
    val cached = remember(cacheKey) { Graph.pages.get(cacheKey) }
    val paging = remember(cacheKey) {
        @Suppress("UNCHECKED_CAST")
        val pages = cached?.value as? Pages<T>
        Paging(pages?.items.orEmpty(), pages?.end ?: false)
    }
    suspend fun fetch(offset: Int) {
        paging.loading = true
        // Right after the start or a server change the session is still connecting.
        Graph.servers.awaitUsable()
        runCatching { load(offset) }
            .onSuccess { got ->
                if (offset == 0) paging.items.clear()
                paging.items += got
                paging.end = got.size < size || once
                Graph.pages.put(cacheKey, Pages(paging.items.toList(), paging.end))
            }
            .onFailure { paging.error = it }
        paging.loading = false
    }
    LaunchedEffect(cacheKey) {
        if (cached?.fresh != true) fetch(0)
        snapshotFlow { lastVisible() >= paging.items.size - 12 && !paging.loading && !paging.end && paging.error == null }
            .distinctUntilChanged()
            .collect { near -> if (near) fetch(paging.items.size) }
    }
    return paging
}
