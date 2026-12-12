// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)

package io.github.fionapreroll.infrasonic.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.verticalScroll
import io.github.fionapreroll.infrasonic.ui.twoColumns
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.PlaylistAdd
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Radio
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.AlbumListKind
import io.github.fionapreroll.infrasonic.core.ItemKind
import io.github.fionapreroll.infrasonic.core.Song
import io.github.fionapreroll.infrasonic.data.AlbumList
import io.github.fionapreroll.infrasonic.data.Connection
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.downloads.Downloads
import io.github.fionapreroll.infrasonic.ui.LocalNav
import io.github.fionapreroll.infrasonic.ui.Routes
import io.github.fionapreroll.infrasonic.ui.Screen
import io.github.fionapreroll.infrasonic.ui.Tokens
import io.github.fionapreroll.infrasonic.ui.inBar
import io.github.fionapreroll.infrasonic.ui.openRoute
import io.github.fionapreroll.infrasonic.ui.rememberLocalOnly
import io.github.fionapreroll.infrasonic.ui.components.Cover
import io.github.fionapreroll.infrasonic.ui.components.Empty
import io.github.fionapreroll.infrasonic.ui.components.FastScroll
import io.github.fionapreroll.infrasonic.ui.components.initial
import io.github.fionapreroll.infrasonic.ui.components.ErrorBox
import io.github.fionapreroll.infrasonic.ui.components.Loader
import io.github.fionapreroll.infrasonic.ui.components.SectionTitle
import io.github.fionapreroll.infrasonic.ui.components.SongRow
import io.github.fionapreroll.infrasonic.ui.components.rememberPaging
import io.github.fionapreroll.infrasonic.ui.components.Tile
import io.github.fionapreroll.infrasonic.ui.components.errorText
import io.github.fionapreroll.infrasonic.ui.components.formatTime
import io.github.fionapreroll.infrasonic.ui.components.share
import io.github.fionapreroll.infrasonic.ui.toast
import kotlinx.coroutines.launch
import androidx.compose.foundation.lazy.rememberLazyListState
import io.github.fionapreroll.infrasonic.ui.ScrollToTopOnReselect
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Surface
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Tune
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.RoundedCornerShape

/** What the server calls each album list. */
private val AlbumList.kind: AlbumListKind
    get() = when (this) {
        AlbumList.All -> AlbumListKind.ByName
        AlbumList.Random -> AlbumListKind.Random
        AlbumList.Favorites -> AlbumListKind.Starred
        AlbumList.TopRated -> AlbumListKind.Highest
        AlbumList.Newest -> AlbumListKind.Newest
        AlbumList.Recent -> AlbumListKind.Recent
        AlbumList.Frequent -> AlbumListKind.Frequent
    }

/** An album list's name. */
internal val AlbumList.label: Int
    get() = when (this) {
        AlbumList.All -> R.string.albums_all
        AlbumList.Random -> R.string.albums_random
        AlbumList.Favorites -> R.string.favorites
        AlbumList.TopRated -> R.string.albums_highest
        AlbumList.Newest -> R.string.albums_newest
        AlbumList.Recent -> R.string.albums_recent
        AlbumList.Frequent -> R.string.albums_frequent
    }

/** The decades to choose albums by (LIB-years), from this one back; the first year of each. */
private fun decades(): List<Int> {
    val now = java.time.Year.now().value / 10 * 10
    return (now downTo 1950 step 10).toList()
}

private const val PAGE = 60

/**
 * The albums (docs/design.md, mockup "Alben"): the search field and Settings on top, the album lists as chips, the
 * chosen list as a grid. Offline the downloaded songs instead; without a server the local library.
 */
@Composable
fun HomeScreen() {
    val connection by Graph.servers.connection.collectAsState()
    if (rememberLocalOnly()) {
        LocalScreen(Routes.HOME)
        return
    }
    if (connection is Connection.Offline) {
        DownloadsScreen(back = false)
        return
    }
    val navigation by Graph.prefs.navigation.flow.collectAsState()
    val lists = navigation.shownLists()
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    // A decade's first year, when the albums of a decade are shown.
    var decade by rememberSaveable { mutableStateOf<Int?>(null) }
    var decadesOpen by remember { mutableStateOf(false) }
    val list = lists.firstOrNull { it.id == chosen } ?: lists.firstOrNull() ?: AlbumList.All
    val nav = LocalNav.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            SearchField(Modifier.weight(1f)) { openRoute.tryEmit(Routes.SEARCH) }
            IconButton(onClick = { nav.navigate(Routes.SETTINGS) }) { Icon(Icons.Default.Tune, stringResource(R.string.settings)) }
        }
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(stringResource(R.string.albums), Modifier.weight(1f), style = MaterialTheme.typography.headlineMedium)
            IconButton(onClick = {
                scope.launch {
                    runCatching { Graph.core.randomSongs(100u, null) }.onSuccess { Graph.player.play(it) }.onFailure { context.toast(it) }
                }
            }) { Icon(Icons.Default.Shuffle, stringResource(R.string.shuffle_all)) }
        }
        Row(
            Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            lists.forEach { l ->
                ListChip(stringResource(l.label), selected = decade == null && l == list) {
                    chosen = l.id
                    decade = null
                }
            }
            Box {
                ListChip(decade?.let { stringResource(R.string.albums_decade, it) } ?: stringResource(R.string.albums_years), selected = decade != null) {
                    decadesOpen = true
                }
                DropdownMenu(expanded = decadesOpen, onDismissRequest = { decadesOpen = false }) {
                    decades().forEach { d ->
                        DropdownMenuItem(text = { Text(stringResource(R.string.albums_decade, d)) }, onClick = {
                            decade = d
                            decadesOpen = false
                        })
                    }
                }
            }
        }
        val d = decade
        if (d != null) AlbumGrid(AlbumListKind.ByYear(d, d + 9), tab = "years/$d") else AlbumGrid(list.kind, tab = list.id)
    }
}

/** The search field on top of the albums; it opens Search (NAV-search). */
@Composable
private fun SearchField(modifier: Modifier, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        modifier = modifier.height(Tokens.Target.touch),
        shape = RoundedCornerShape(Tokens.Radius.pill),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
    ) {
        Row(Modifier.padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Default.Search, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.outline)
            Text(stringResource(R.string.search), Modifier.padding(start = 12.dp), color = MaterialTheme.colorScheme.outline)
        }
    }
}

/** An album list to choose: the chosen one filled with the accent, the others outlined (docs/design.md). */
@Composable
private fun ListChip(label: String, selected: Boolean, onClick: () -> Unit) {
    FilterChip(
        selected = selected,
        onClick = onClick,
        label = { Text(label) },
        shape = RoundedCornerShape(Tokens.Radius.pill),
        colors = FilterChipDefaults.filterChipColors(
            selectedContainerColor = MaterialTheme.colorScheme.primary,
            selectedLabelColor = MaterialTheme.colorScheme.onPrimary,
        ),
        border = FilterChipDefaults.filterChipBorder(
            enabled = true,
            selected = selected,
            borderColor = MaterialTheme.colorScheme.outlineVariant,
        ),
    )
}

@Composable
private fun AlbumGrid(kind: AlbumListKind, tab: Any) {
    val state = rememberLazyGridState()
    ScrollToTopOnReselect(Routes.HOME) { state.animateScrollToItem(0) }
    val nav = LocalNav.current
    val paging = rememberPaging(
        "grid/$tab",
        PAGE,
        lastVisible = { state.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 },
        once = kind == AlbumListKind.Random,
    ) { offset -> Graph.core.albumList(kind, PAGE.toUInt(), offset.toUInt()) }
    val albums = paging.items
    paging.error?.let {
        ErrorBox(errorText(it)) { paging.error = null }
        return
    }
    if (albums.isEmpty() && paging.end) {
        Empty(stringResource(R.string.no_albums))
        return
    }
    // Sorted lists name the letter they are at; the others have nothing to name.
    val label: ((Int) -> String?)? = when (kind) {
        AlbumListKind.ByName -> { i -> initial(albums.getOrNull(i)?.name) }
        AlbumListKind.ByArtist -> { i -> initial(albums.getOrNull(i)?.artist) }
        else -> null
    }
    FastScroll(state, label = label) {
        LazyVerticalGrid(GridCells.Adaptive(Tokens.Layout.coverMinPhone), state = state, modifier = Modifier.padding(horizontal = 8.dp)) {
            items(albums, key = { it.id }) { a ->
                Tile(a.name, a.artist, a.coverArt, album = a.id) { nav.navigate(Routes.album(a.id)) }
            }
            if (paging.loading) item(span = { GridItemSpan(maxLineSpan) }) { Text("…", Modifier.padding(16.dp)) }
        }
    }
}

/** Every song of the server, page by page, in the server's order (LIB-songs). */
@Composable
fun SongsScreen() {
    Screen(stringResource(R.string.section_songs), back = !inBar(Routes.SONGS)) {
        val list = rememberLazyListState()
        ScrollToTopOnReselect(Routes.SONGS) { list.animateScrollToItem(0) }
        val paging = rememberPaging("songs", PAGE, lastVisible = { list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }) { offset ->
            Graph.core.allSongs(PAGE.toUInt(), offset.toUInt())
        }
        val songs = paging.items
        paging.error?.let {
            ErrorBox(errorText(it)) { paging.error = null }
            return@Screen
        }
        if (songs.isEmpty() && paging.end) {
            Empty(stringResource(R.string.nothing_here))
            return@Screen
        }
        FastScroll(list) {
            LazyColumn(state = list) {
                itemsIndexed(songs, key = { i, s -> "$i/${s.id}" }) { i, s -> SongRow(s, { Graph.player.play(songs.toList(), i) }) }
                if (paging.loading) item { Text("…", Modifier.padding(16.dp)) }
            }
        }
    }
}

@Composable
fun ArtistsScreen() {
    val nav = LocalNav.current
    Screen(stringResource(R.string.artists), back = !inBar(Routes.ARTISTS), actions = {
        IconButton(onClick = { nav.navigate(Routes.folder(null)) }) { Icon(Icons.Default.Folder, stringResource(R.string.folders)) }
    }) {
        val list = rememberLazyListState()
        ScrollToTopOnReselect(Routes.ARTISTS) { list.animateScrollToItem(0) }
        Loader(cache = "artists", load = { Graph.core.artists() }) { groups, _ ->
            // The index group of each row (header and artists), for the scroller bubble.
            val letters = remember(groups) { groups.flatMap { g -> List(g.artists.size + 1) { g.name } } }
            FastScroll(list, label = { letters.getOrNull(it) }) {
                LazyColumn(state = list) {
                    groups.forEach { g ->
                        item(key = "h" + g.name) { SectionTitle(g.name) }
                        items(g.artists, key = { it.id }) { a ->
                            ListItem(
                                modifier = Modifier.clickable { nav.navigate(Routes.artist(a.id)) },
                                leadingContent = { Cover(a.coverArt, Modifier.size(48.dp), size = 96, corner = 24.dp) },
                                headlineContent = { Text(a.name) },
                                supportingContent = a.albumCount?.let { n -> { Text(pluralAlbums(n.toInt())) } },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun pluralAlbums(n: Int) = androidx.compose.ui.res.pluralStringResource(R.plurals.albums_count, n, n)

@Composable
fun ArtistScreen(id: String) {
    val nav = LocalNav.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val local = local(id)
    Loader(id, localVersion(id), cache = "artist/$id", load = { Graph.core.artist(id) }) { artist, _ ->
        Screen(artistName(artist.id, artist.name), actions = {
            if (!local) {
                IconButton(onClick = { Downloads.load(context) { Graph.core.artistSongs(artist.id) } }) {
                    Icon(Icons.Default.Download, stringResource(R.string.download))
                }
            }
        }) {
            val grid = rememberLazyGridState()
            FastScroll(grid) {
                LazyVerticalGrid(GridCells.Adaptive(Tokens.Layout.coverMinPhone), state = grid, modifier = Modifier.padding(horizontal = 8.dp)) {
                    item(span = { GridItemSpan(maxLineSpan) }) {
                        Row(Modifier.padding(8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            FilledTonalButton(onClick = {
                                scope.launch { runCatching { Graph.core.artistSongs(id) }.onSuccess { Graph.player.play(it) }.onFailure { context.toast(it) } }
                            }) { Icon(Icons.Default.PlayArrow, null); Text(stringResource(R.string.play)) }
                            FilledTonalButton(onClick = {
                                scope.launch { runCatching { Graph.core.artistSongs(id) }.onSuccess { Graph.player.playShuffled(it) }.onFailure { context.toast(it) } }
                            }) { Icon(Icons.Default.Shuffle, null); Text(stringResource(R.string.shuffle)) }
                            if (!local) {
                                FilledTonalButton(onClick = {
                                    scope.launch { runCatching { Graph.core.artistRadio(id, 50u) }.onSuccess { Graph.player.play(it) }.onFailure { context.toast(it) } }
                                }) { Icon(Icons.Default.Radio, null); Text(stringResource(R.string.radio)) }
                            }
                        }
                    }
                    items(artist.albums, key = { it.id }) { a ->
                        // A local artist's albums include those they only appear on: those name their artist.
                        val sub = if (local && a.artistId != artist.id) albumArtist(a) else a.year?.toString()
                        Tile(albumName(a.name), sub, a.coverArt, album = a.id) { nav.navigate(Routes.album(a.id)) }
                    }
                    if (!local) {
                        item(span = { GridItemSpan(maxLineSpan) }) { TopSongs(artist.name) }
                        item(span = { GridItemSpan(maxLineSpan) }) { ArtistBio(id) }
                    }
                }
            }
        }
    }
}

@Composable
private fun TopSongs(name: String) {
    var songs by remember(name) { mutableStateOf<List<Song>>(emptyList()) }
    LaunchedEffect(name) { songs = runCatching { Graph.core.topSongs(name, 10u) }.getOrDefault(emptyList()) }
    if (songs.isEmpty()) return
    Column {
        SectionTitle(stringResource(R.string.top_songs))
        songs.forEachIndexed { i, s -> SongRow(s, onClick = { Graph.player.play(songs, i) }) }
    }
}

@Composable
private fun ArtistBio(id: String) {
    var bio by remember(id) { mutableStateOf<String?>(null) }
    LaunchedEffect(id) { bio = runCatching { Graph.core.artistInfo(id).biography }.getOrNull() }
    val text = bio ?: return
    Column(Modifier.padding(8.dp)) {
        SectionTitle(stringResource(R.string.biography))
        Text(
            androidx.core.text.HtmlCompat.fromHtml(text, androidx.core.text.HtmlCompat.FROM_HTML_MODE_COMPACT).toString(),
            style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier.padding(horizontal = 8.dp),
        )
    }
}

@Composable
fun AlbumScreen(id: String) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val nav = LocalNav.current
    Loader(id, localVersion(id), cache = "album/$id", load = { Graph.core.album(id) }) { album, reload ->
        var starred by remember(album) { mutableStateOf(album.starred) }
        val local = local(album.id)
        Screen(albumName(album.name), actions = {
            IconButton(onClick = {
                scope.launch {
                    runCatching { Graph.core.setStarred(ItemKind.ALBUM, album.id, !starred).also { Graph.pages.stale() } }
                        .onSuccess { starred = !starred }.onFailure { context.toast(it) }
                }
            }) { Icon(if (starred) Icons.Default.Favorite else Icons.Default.FavoriteBorder, stringResource(R.string.star)) }
            if (local) LocalTagsMenu { album.songs.map { it.id } }
            if (!local) {
                IconButton(onClick = { Downloads.songs(context, album.songs) }) {
                    Icon(Icons.Default.Download, stringResource(R.string.download))
                }
                IconButton(onClick = { share(context, scope, listOf(album.id), album.name) }) {
                    Icon(Icons.Default.Share, stringResource(R.string.share))
                }
            }
        }) {
            val multiDisc = album.songs.mapNotNull { it.disc }.distinct().size > 1
            val list = rememberLazyListState()
            val two = twoColumns()
            val head = @Composable { wide: Boolean ->
                val about = @Composable {
                    Text(albumName(album.name), style = MaterialTheme.typography.titleLarge)
                    albumArtist(album)?.let { a ->
                        Text(
                            a,
                            color = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.clickable(enabled = album.artistId != null) { album.artistId?.let { nav.navigate(Routes.artist(it)) } },
                        )
                    }
                    Text(
                        listOfNotNull(album.year?.toString(), album.genre, formatTime(album.duration?.toDouble())).joinToString(" · "),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                if (wide) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Cover(album.coverArt, Modifier.fillMaxWidth().aspectRatio(1f), size = 800)
                        Spacer(Modifier.height(8.dp))
                        about()
                    }
                } else {
                    Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                        Cover(album.coverArt, Modifier.size(128.dp), size = 512)
                        Column(Modifier.padding(start = 16.dp)) { about() }
                    }
                }
                PlayButtons(album.songs)
            }
            val songs = @Composable {
                FastScroll(list) {
                    LazyColumn(state = list) {
                        if (!two) item { head(false) }
                        itemsIndexed(album.songs, key = { _, s -> s.id }) { i, s ->
                            val n = listOfNotNull(s.disc?.takeIf { multiDisc }, s.track).joinToString(".")
                            SongRow(s, onClick = { Graph.player.play(album.songs, i) }, leading = n.ifEmpty { "${i + 1}" })
                        }
                    }
                }
            }
            // Beside the songs on a wide window (a tablet, a phone on its side), the cover stays while they scroll.
            if (two) {
                Row {
                    Column(Modifier.fillMaxWidth(0.4f).widthIn(max = 360.dp).fillMaxHeight().verticalScroll(rememberScrollState())) {
                        head(true)
                    }
                    Box(Modifier.weight(1f)) { songs() }
                }
            } else {
                songs()
            }
        }
    }
}

@Composable
fun PlayButtons(songs: List<Song>) {
    // In a narrow column (beside an album's songs) the buttons wrap.
    FlowRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        FilledTonalButton(onClick = { Graph.player.play(songs) }) { Icon(Icons.Default.PlayArrow, null); Text(stringResource(R.string.play)) }
        FilledTonalButton(onClick = { Graph.player.playShuffled(songs) }) { Icon(Icons.Default.Shuffle, null); Text(stringResource(R.string.shuffle)) }
        FilledTonalButton(onClick = { Graph.player.enqueue(songs) }) {
            Icon(Icons.AutoMirrored.Filled.PlaylistAdd, null)
            Text(stringResource(R.string.queue_short), maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
fun GenresScreen() {
    val nav = LocalNav.current
    Screen(stringResource(R.string.genres), back = !inBar(Routes.GENRES)) {
        Loader(cache = "genres", load = { Graph.core.genres() }) { genres, _ ->
            if (genres.isEmpty()) Empty(stringResource(R.string.nothing_here))
            val list = rememberLazyListState()
            FastScroll(list, label = { initial(genres.getOrNull(it)?.name) }) {
                LazyColumn(state = list) {
                    items(genres, key = { it.name }) { g ->
                        ListItem(
                            modifier = Modifier.clickable { nav.navigate(Routes.genre(g.name)) },
                            headlineContent = { Text(g.name) },
                            supportingContent = g.albumCount?.let { n -> { Text(pluralAlbums(n.toInt())) } },
                        )
                    }
                }
            }
        }
    }
}

@Composable
fun GenreScreen(name: String) {
    val nav = LocalNav.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    Screen(name, actions = {
        IconButton(onClick = {
            scope.launch {
                runCatching { Graph.core.songsByGenre(name, 200u, 0u) }.onSuccess { Graph.player.playShuffled(it) }.onFailure { context.toast(it) }
            }
        }) { Icon(Icons.Default.Shuffle, stringResource(R.string.shuffle)) }
    }) {
        Loader(name, cache = "genre/$name", load = { Graph.core.albumList(AlbumListKind.ByGenre(name), 200u, 0u) }) { albums, _ ->
            val grid = rememberLazyGridState()
            FastScroll(grid) {
                LazyVerticalGrid(GridCells.Adaptive(Tokens.Layout.coverMinPhone), state = grid, modifier = Modifier.padding(horizontal = 8.dp)) {
                    items(albums, key = { it.id }) { a -> Tile(a.name, a.artist, a.coverArt, album = a.id) { nav.navigate(Routes.album(a.id)) } }
                }
            }
        }
    }
}

/** File view (`getIndexes` / `getMusicDirectory`), and the folders of the local library. */
@Composable
fun FolderScreen(id: String?) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val roots by Graph.local.roots.collectAsState()
    Loader(id, localVersion(id), cache = "folder/$id", load = { Graph.core.folder(id) }) { folder, _ ->
        // A library folder itself has no name in the library, only the one the app gave it.
        val root = if (local(id) && folder.parent == null) roots.find { Graph.core.localFolderId(it.id) == id } else null
        val title = root?.let { rootName(it) } ?: folder.name.ifEmpty { stringResource(R.string.folders) }
        Screen(title, back = id != null || !inBar(Routes.FOLDERS), actions = {
            if (id != null) {
                IconButton(onClick = {
                    scope.launch { runCatching { Graph.core.folderSongs(id) }.onSuccess { Graph.player.play(it) }.onFailure { context.toast(it) } }
                }) { Icon(Icons.Default.PlayArrow, stringResource(R.string.play_all)) }
                if (local(id)) {
                    LocalTagsMenu { Graph.core.folderSongs(id).map { it.id } }
                } else {
                    IconButton(onClick = { Downloads.load(context) { Graph.core.folderSongs(id) } }) { Icon(Icons.Default.Download, stringResource(R.string.download)) }
                }
            }
        }) { FolderList(folder) }
    }
}

/** A folder's content in a page of another, such as the Local tab with a single library folder. */
@Composable
fun FolderContent(id: String, route: String) {
    Loader(id, localVersion(id), cache = "folder/$id", load = { Graph.core.folder(id) }) { folder, _ -> FolderList(folder, route) }
}

/** For pages of local items: changes when the library did, for them to load again. */
@Composable
fun localVersion(id: String?): Int = if (local(id)) Graph.local.version.collectAsState().value else 0

@Composable
private fun FolderList(folder: io.github.fionapreroll.infrasonic.core.Folder, route: String? = null) {
    val nav = LocalNav.current
    val list = rememberLazyListState()
    if (route != null) ScrollToTopOnReselect(route) { list.animateScrollToItem(0) }
    // Folders are sorted by name; songs come in their own order and get no letter.
    FastScroll(list, label = { initial(folder.folders.getOrNull(it)?.name) }) {
        LazyColumn(state = list) {
            items(folder.folders, key = { "d" + it.id }) { f ->
                ListItem(
                    modifier = Modifier.clickable { nav.navigate(Routes.folder(f.id)) },
                    leadingContent = {
                        if (local(f.id)) {
                            Icon(Icons.Default.Folder, null, Modifier.size(48.dp).padding(12.dp))
                        } else {
                            Cover(f.coverArt, Modifier.size(48.dp), size = 96, corner = 4.dp)
                        }
                    },
                    headlineContent = { Text(f.name) },
                )
            }
            itemsIndexed(folder.songs, key = { _, s -> "s" + s.id }) { i, s ->
                SongRow(s, onClick = { Graph.player.play(folder.songs, i) })
            }
        }
    }
}
