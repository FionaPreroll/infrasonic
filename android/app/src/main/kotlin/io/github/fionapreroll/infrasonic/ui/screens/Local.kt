// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(ExperimentalMaterial3Api::class)

package io.github.fionapreroll.infrasonic.ui.screens

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Sort
import androidx.compose.material.icons.filled.CreateNewFolder
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.FolderOff
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.RadioButton
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.Album
import io.github.fionapreroll.infrasonic.core.Artist
import io.github.fionapreroll.infrasonic.core.LocalArtistKind
import io.github.fionapreroll.infrasonic.core.LocalOrder
import io.github.fionapreroll.infrasonic.core.isLocalId
import io.github.fionapreroll.infrasonic.core.localArtistKind
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.data.LocalMusic
import io.github.fionapreroll.infrasonic.data.LocalRoot
import io.github.fionapreroll.infrasonic.ui.LocalNav
import io.github.fionapreroll.infrasonic.ui.Routes
import io.github.fionapreroll.infrasonic.ui.Screen
import io.github.fionapreroll.infrasonic.ui.inBar
import io.github.fionapreroll.infrasonic.ui.ScrollToTopOnReselect
import io.github.fionapreroll.infrasonic.ui.components.ConfirmDialog
import io.github.fionapreroll.infrasonic.ui.components.Cover
import io.github.fionapreroll.infrasonic.ui.components.Empty
import io.github.fionapreroll.infrasonic.ui.components.FastScroll
import io.github.fionapreroll.infrasonic.ui.components.SectionTitle
import io.github.fionapreroll.infrasonic.ui.components.SongRow
import io.github.fionapreroll.infrasonic.ui.components.Tile
import io.github.fionapreroll.infrasonic.ui.components.initial
import io.github.fionapreroll.infrasonic.ui.toast
import kotlinx.coroutines.launch

/** The views of the Local tab, in the order of their chips. */
private enum class LocalView(val label: Int) {
    Folders(R.string.folders),
    Artists(R.string.artists),
    Albums(R.string.albums),
    Songs(R.string.songs),
}

/** The orders each view offers, with their labels; the first is by name. */
private val albumOrders = listOf(
    LocalOrder.NAME to R.string.name,
    LocalOrder.ARTIST to R.string.sort_artist,
    LocalOrder.YEAR to R.string.sort_year,
    LocalOrder.ADDED to R.string.sort_added,
)
private val songOrders = listOf(
    LocalOrder.NAME to R.string.sort_title,
    LocalOrder.ARTIST to R.string.sort_artist,
    LocalOrder.ALBUM to R.string.sort_album,
    LocalOrder.ADDED to R.string.sort_added,
)

/** The name of a local artist: the unknown artist and various artists have none of their own. */
@Composable
fun artistName(id: String?, name: String): String = name.ifEmpty { id?.let { localArtistLabel(it) }.orEmpty() }

/** "Unknown artist" or "Various artists" for those two of the local library, else null. */
@Composable
fun localArtistLabel(id: String): String? = when (localArtistKind(id)) {
    LocalArtistKind.UNKNOWN -> stringResource(R.string.unknown_artist)
    LocalArtistKind.VARIOUS -> stringResource(R.string.various_artists)
    LocalArtistKind.NAMED -> null
}

/** The artist line of an album: local compilations and albums of an unknown artist get theirs from their id. */
@Composable
fun albumArtist(album: Album): String? = album.artist ?: album.artistId?.let { localArtistLabel(it) }

/** The name of an album: songs of the local library without one are grouped by artist. */
@Composable
fun albumName(name: String): String = name.ifEmpty { stringResource(R.string.no_album) }

/** The display name of a library folder. */
@Composable
fun rootName(root: LocalRoot): String = if (root.id == LocalMusic.DEVICE) stringResource(R.string.local_device_music) else root.name

/** Loads from the local library, again whenever it changed; null until the first load. */
@Composable
private fun <T> rememberLocal(vararg keys: Any?, load: suspend () -> T): T? {
    val version by Graph.local.version.collectAsState()
    val value by produceState<T?>(null, version, *keys) { value = load() }
    return value
}

/** The bar of a running scan: how many files it has read of how many, once it knows. */
@Composable
private fun ScanProgress() {
    val progress by Graph.local.progress.collectAsState()
    val p = progress
    if (p == null) {
        LinearProgressIndicator(Modifier.fillMaxWidth())
        return
    }
    LinearProgressIndicator(progress = { p.done.toFloat() / p.total.toFloat() }, modifier = Modifier.fillMaxWidth())
    Text(
        stringResource(R.string.local_scan_progress, p.done.toInt(), p.total.toInt()),
        style = MaterialTheme.typography.labelMedium,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
    )
}

/** The local library: its folders, or its artists, albums or songs by their tags; [route] is the tab it is shown in. */
@Composable
fun LocalScreen(route: String) {
    val nav = LocalNav.current
    val roots by Graph.local.roots.collectAsState()
    val scanning by Graph.local.scanning.collectAsState()
    val viewPref by Graph.prefs.localView.flow.collectAsState()
    val view = LocalView.entries.getOrElse(viewPref) { LocalView.Artists }
    var filtering by rememberSaveable { mutableStateOf(false) }
    var sorting by remember { mutableStateOf(false) }
    val albumOrder by Graph.prefs.localAlbumOrder.flow.collectAsState()
    val songOrder by Graph.prefs.localSongOrder.flow.collectAsState()
    var filter by rememberSaveable { mutableStateOf("") }
    val scope = rememberCoroutineScope()
    Screen(stringResource(R.string.local), back = !inBar(route), actions = {
        if (view != LocalView.Folders) {
            IconButton(onClick = { filtering = !filtering; filter = "" }) { Icon(Icons.Default.FilterList, stringResource(R.string.local_filter)) }
        }
        val orders = when (view) {
            LocalView.Albums -> albumOrders to Graph.prefs.localAlbumOrder
            LocalView.Songs -> songOrders to Graph.prefs.localSongOrder
            else -> null
        }
        if (orders != null) {
            Box {
                IconButton(onClick = { sorting = true }) { Icon(Icons.AutoMirrored.Filled.Sort, stringResource(R.string.local_sort)) }
                DropdownMenu(expanded = sorting, onDismissRequest = { sorting = false }) {
                    orders.first.forEachIndexed { i, (_, label) ->
                        DropdownMenuItem(
                            text = { Text(stringResource(label)) },
                            leadingIcon = { RadioButton(selected = orders.second.value == i, onClick = null) },
                            onClick = { orders.second.value = i; sorting = false },
                        )
                    }
                }
            }
        }
        IconButton(onClick = { scope.launch { Graph.player.playShuffled(Graph.core.localSongs(LocalOrder.NAME)) } }) {
            Icon(Icons.Default.Shuffle, stringResource(R.string.shuffle_all))
        }
        IconButton(enabled = !scanning, onClick = { Graph.local.scan() }) { Icon(Icons.Default.Refresh, stringResource(R.string.local_rescan)) }
        IconButton(onClick = { nav.navigate(Routes.LOCAL_SETTINGS) }) { Icon(Icons.Default.Settings, stringResource(R.string.local_music)) }
    }) {
        if (scanning) ScanProgress()
        if (roots.isEmpty()) {
            NoLibrary()
            return@Screen
        }
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            LocalView.entries.forEach { v ->
                FilterChip(selected = v == view, onClick = { Graph.prefs.localView.value = v.ordinal }, label = { Text(stringResource(v.label)) })
            }
        }
        if (filtering && view != LocalView.Folders) {
            OutlinedTextField(
                filter,
                { filter = it },
                Modifier.fillMaxWidth().padding(horizontal = 16.dp).testTag("local-filter"),
                placeholder = { Text(stringResource(R.string.local_filter)) },
                singleLine = true,
            )
        }
        val query = filter.trim()
        when (view) {
            LocalView.Folders -> Folders(roots, route)
            LocalView.Artists -> Artists(query, route)
            LocalView.Albums -> Albums(query, albumOrders.getOrElse(albumOrder) { albumOrders[0] }.first, route)
            LocalView.Songs -> Songs(query, songOrders.getOrElse(songOrder) { songOrders[0] }.first, route)
        }
    }
}

@Composable
private fun NoLibrary() {
    val nav = LocalNav.current
    Column(Modifier.fillMaxSize().padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
        Text(stringResource(R.string.local_empty), style = MaterialTheme.typography.bodyLarge)
        Spacer(Modifier.size(16.dp))
        Button(onClick = { nav.navigate(Routes.LOCAL_SETTINGS) }) { Text(stringResource(R.string.local_choose_folders)) }
    }
}

private fun String.matches(query: String) = query.isEmpty() || contains(query, ignoreCase = true)

/** The library folders; with only one, its content right away. */
@Composable
private fun Folders(roots: List<LocalRoot>, route: String) {
    val nav = LocalNav.current
    roots.singleOrNull()?.let {
        FolderContent(Graph.core.localFolderId(it.id), route)
        return
    }
    val list = rememberLazyListState()
    ScrollToTopOnReselect(route) { list.animateScrollToItem(0) }
    LazyColumn(state = list) {
        items(roots, key = { it.id }) { r ->
            ListItem(
                modifier = Modifier.clickable { nav.navigate(Routes.folder(Graph.core.localFolderId(r.id))) },
                leadingContent = { Icon(Icons.Default.Folder, null) },
                headlineContent = { Text(rootName(r)) },
            )
        }
    }
}

@Composable
private fun Artists(query: String, route: String) {
    val nav = LocalNav.current
    val groups = rememberLocal { Graph.core.localArtists() } ?: return
    val unknown = stringResource(R.string.unknown_artist)
    val various = stringResource(R.string.various_artists)
    // Header and artists of each letter, filtered; the unknown and various artists by the names shown.
    val rows = remember(groups, query) {
        groups.mapNotNull { g ->
            val artists = g.artists.filter { a ->
                val shown = a.name.ifEmpty { if (localArtistKind(a.id) == LocalArtistKind.VARIOUS) various else unknown }
                shown.matches(query)
            }
            if (artists.isEmpty()) null else g.name to artists
        }
    }
    if (rows.isEmpty()) {
        Empty(stringResource(if (query.isEmpty()) R.string.nothing_here else R.string.no_results))
        return
    }
    val letters = remember(rows) { rows.flatMap { (name, artists) -> List(artists.size + 1) { name } } }
    val list = rememberLazyListState()
    ScrollToTopOnReselect(route) { list.animateScrollToItem(0) }
    FastScroll(list, label = { letters.getOrNull(it) }) {
        LazyColumn(state = list) {
            rows.forEach { (name, artists) ->
                item(key = "h$name") { SectionTitle(name) }
                items(artists, key = { it.id }) { a -> ArtistRow(a) { nav.navigate(Routes.artist(a.id)) } }
            }
        }
    }
}

@Composable
private fun ArtistRow(a: Artist, onClick: () -> Unit) {
    ListItem(
        modifier = Modifier.clickable(onClick = onClick),
        leadingContent = { Cover(a.coverArt, Modifier.size(48.dp), size = 96, corner = 24.dp) },
        headlineContent = { Text(artistName(a.id, a.name)) },
        supportingContent = a.albumCount?.takeIf { it > 0u }?.let { n -> { Text(pluralStringResource(R.plurals.albums_count, n.toInt(), n.toInt())) } },
    )
}

@Composable
private fun Albums(query: String, order: LocalOrder, route: String) {
    val nav = LocalNav.current
    val all = rememberLocal(order) { Graph.core.localAlbums(order) } ?: return
    val albums = remember(all, query) { all.filter { it.name.matches(query) || it.artist.orEmpty().matches(query) } }
    if (albums.isEmpty()) {
        Empty(stringResource(if (query.isEmpty()) R.string.nothing_here else R.string.no_results))
        return
    }
    val grid = rememberLazyGridState()
    ScrollToTopOnReselect(route) { grid.animateScrollToItem(0) }
    FastScroll(grid, label = { i ->
        val a = albums.getOrNull(i)
        when (order) {
            LocalOrder.ARTIST -> initial(a?.artist)
            LocalOrder.YEAR -> a?.year?.toString()
            LocalOrder.ADDED -> null
            else -> initial(a?.name)
        }
    }) {
        LazyVerticalGrid(GridCells.Adaptive(150.dp), state = grid, modifier = Modifier.padding(horizontal = 8.dp)) {
            items(albums, key = { it.id }) { a ->
                Tile(albumName(a.name), albumArtist(a), a.coverArt, album = a.id) { nav.navigate(Routes.album(a.id)) }
            }
        }
    }
}

@Composable
private fun Songs(query: String, order: LocalOrder, route: String) {
    val all = rememberLocal(order) { Graph.core.localSongs(order) } ?: return
    val songs = remember(all, query) { all.filter { it.title.matches(query) || it.artist.matches(query) || it.album.matches(query) } }
    if (songs.isEmpty()) {
        Empty(stringResource(if (query.isEmpty()) R.string.nothing_here else R.string.no_results))
        return
    }
    val list = rememberLazyListState()
    ScrollToTopOnReselect(route) { list.animateScrollToItem(0) }
    FastScroll(list, label = { i ->
        val s = songs.getOrNull(i)
        when (order) {
            LocalOrder.ARTIST -> initial(s?.artist)
            LocalOrder.ALBUM -> initial(s?.album)
            LocalOrder.ADDED -> null
            else -> initial(s?.title)
        }
    }) {
        LazyColumn(state = list) {
            itemsIndexed(songs, key = { _, s -> s.id }) { i, s -> SongRow(s, onClick = { Graph.player.play(songs, i) }) }
        }
    }
}

/** Where the library's music comes from: folders picked in the system's picker, and all music on the device. */
@Composable
fun LocalSettingsScreen() {
    val context = LocalContext.current
    val roots by Graph.local.roots.collectAsState()
    val unreachable by Graph.local.unreachable.collectAsState()
    val scanning by Graph.local.scanning.collectAsState()
    val songs by Graph.local.songs.collectAsState()
    val unreadable by Graph.local.unreadable.collectAsState()
    var removing by remember { mutableStateOf<LocalRoot?>(null) }
    val excluded by Graph.local.excluded.collectAsState()
    val pick = rememberLauncherForActivityResult(OpenFolder) { uri -> uri?.let { Graph.local.addTree(it) } }
    val exclude = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri -> uri?.let { Graph.local.exclude(it) } }
    val allow = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) Graph.local.setDeviceMusic(true) else context.toast(R.string.local_permission_denied)
    }
    val device = roots.any { it.id == LocalMusic.DEVICE }
    Screen(stringResource(R.string.local_music)) {
        if (scanning) ScanProgress()
        LazyColumn {
            item {
                val status = when {
                    scanning -> stringResource(R.string.local_scanning)
                    unreadable.isNotEmpty() -> pluralStringResource(R.plurals.local_unreadable, unreadable.size, unreadable.size)
                    else -> null
                }
                ListItem(
                    headlineContent = { Text(pluralStringResource(R.plurals.songs_count, songs, songs)) },
                    supportingContent = status?.let { { Text(it) } },
                    trailingContent = {
                        OutlinedButton(enabled = !scanning && roots.isNotEmpty(), onClick = { Graph.local.scan() }) {
                            Text(stringResource(R.string.local_rescan))
                        }
                    },
                )
                HorizontalDivider()
                ListItem(
                    modifier = Modifier.clickable {
                        when {
                            device -> Graph.local.setDeviceMusic(false)
                            Graph.local.mayReadDevice() -> Graph.local.setDeviceMusic(true)
                            else -> allow.launch(LocalMusic.DEVICE_PERMISSION)
                        }
                    },
                    headlineContent = { Text(stringResource(R.string.local_device_music)) },
                    supportingContent = { Text(stringResource(R.string.local_device_music_hint)) },
                    trailingContent = { Switch(checked = device, onCheckedChange = null) },
                )
                SectionTitle(stringResource(R.string.local_folders))
            }
            items(roots.filter { it.id != LocalMusic.DEVICE }, key = { it.id }) { r ->
                val gone = r.id in unreachable
                ListItem(
                    leadingContent = { Icon(if (gone) Icons.Default.Warning else Icons.Default.Folder, null) },
                    headlineContent = { Text(rootName(r)) },
                    supportingContent = { Text(if (gone) stringResource(R.string.local_folder_gone) else folderPlace(r.id)) },
                    trailingContent = { IconButton(onClick = { removing = r }) { Icon(Icons.Default.Delete, stringResource(R.string.remove)) } },
                )
            }
            item {
                Row(Modifier.padding(16.dp)) {
                    Button(onClick = {
                        try {
                            pick.launch(null)
                        } catch (_: ActivityNotFoundException) {
                            context.toast(R.string.local_no_picker)
                        }
                    }) {
                        Icon(Icons.Default.CreateNewFolder, null)
                        Text(stringResource(R.string.local_add_folder), Modifier.padding(start = 8.dp))
                    }
                }
                SectionTitle(stringResource(R.string.local_excluded))
                Text(
                    stringResource(R.string.local_excluded_hint),
                    style = MaterialTheme.typography.bodyMedium,
                    modifier = Modifier.padding(horizontal = 16.dp),
                )
            }
            items(excluded, key = { "excluded:" + it.key }) { f ->
                ListItem(
                    leadingContent = { Icon(Icons.Default.FolderOff, null) },
                    headlineContent = { Text(f.name.ifEmpty { f.key }) },
                    supportingContent = { Text(f.key.replace(':', '/')) },
                    trailingContent = { IconButton(onClick = { Graph.local.include(f.key) }) { Icon(Icons.Default.Delete, stringResource(R.string.remove)) } },
                )
            }
            item {
                Row(Modifier.padding(16.dp)) {
                    OutlinedButton(onClick = {
                        // Start in the first library folder, where the folders to leave out are.
                        val start = roots.firstOrNull { it.id != LocalMusic.DEVICE }?.let { r ->
                            runCatching {
                                val tree = Uri.parse(r.id)
                                android.provider.DocumentsContract.buildDocumentUriUsingTree(tree, android.provider.DocumentsContract.getTreeDocumentId(tree))
                            }.getOrNull()
                        }
                        try {
                            exclude.launch(start)
                        } catch (_: ActivityNotFoundException) {
                            context.toast(R.string.local_no_picker)
                        }
                    }) {
                        Icon(Icons.Default.FolderOff, null)
                        Text(stringResource(R.string.local_exclude), Modifier.padding(start = 8.dp))
                    }
                }
            }
            if (unreadable.isNotEmpty()) {
                item {
                    SectionTitle(stringResource(R.string.local_unreadable_files))
                    Text(
                        stringResource(R.string.local_unreadable_hint),
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.padding(horizontal = 16.dp),
                    )
                }
                items(unreadable, key = { "unreadable:" + it.location }) { f ->
                    ListItem(
                        leadingContent = { Icon(Icons.Default.Warning, null) },
                        headlineContent = { Text(f.path) },
                        supportingContent = { Text(f.reason) },
                    )
                }
            }
        }
    }
    removing?.let { r ->
        ConfirmDialog(stringResource(R.string.local_remove_folder, rootName(r)), onDismiss = { removing = null }) { Graph.local.remove(r.id) }
    }
}

/** Where a picked folder is, as its document id says (`primary:Music/Albums`). */
private fun folderPlace(tree: String): String =
    runCatching { android.provider.DocumentsContract.getTreeDocumentId(Uri.parse(tree)) }.getOrNull()?.replace(':', '/') ?: tree

/** The system's folder picker, asking for a permission that lasts (and writing, for the tag editor). */
private object OpenFolder : ActivityResultContracts.OpenDocumentTree() {
    override fun createIntent(context: Context, input: Uri?): Intent = super.createIntent(context, input).addFlags(
        Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION,
    )
}

/** Whether an id is of the local library (song, album, artist, folder): those have no server features. */
fun local(id: String?): Boolean = id != null && isLocalId(id)
