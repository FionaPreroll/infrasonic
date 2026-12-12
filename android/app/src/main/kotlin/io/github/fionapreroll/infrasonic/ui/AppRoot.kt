// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(ExperimentalMaterial3Api::class)

package io.github.fionapreroll.infrasonic.ui

import android.net.Uri
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.NavigationDrawerItem
import androidx.compose.material3.PermanentDrawerSheet
import io.github.fionapreroll.infrasonic.ui.components.formatTime
import io.github.fionapreroll.infrasonic.ui.screens.openOnQueue
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Label
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material.icons.filled.Bookmark
import androidx.compose.material.icons.filled.DownloadDone
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material.icons.filled.Podcasts
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Album
import androidx.compose.material.icons.filled.CloudOff
import androidx.compose.material.icons.filled.ConnectedTv
import androidx.compose.material.icons.filled.LibraryMusic
import androidx.compose.material.icons.filled.LinkOff
import androidx.compose.material.icons.filled.MoreHoriz
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.ScaffoldDefaults
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.foundation.focusGroup
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import io.github.fionapreroll.infrasonic.update.UpdateDialog
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.PlayState
import io.github.fionapreroll.infrasonic.data.Connection
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.data.Section
import io.github.fionapreroll.infrasonic.remote.PlayingOn
import io.github.fionapreroll.infrasonic.ui.components.Cover
import io.github.fionapreroll.infrasonic.ui.screens.AlbumScreen
import io.github.fionapreroll.infrasonic.ui.screens.ArtistScreen
import io.github.fionapreroll.infrasonic.ui.screens.ArtistsScreen
import io.github.fionapreroll.infrasonic.ui.screens.BookmarksScreen
import io.github.fionapreroll.infrasonic.ui.screens.DownloadsScreen
import io.github.fionapreroll.infrasonic.ui.screens.FolderScreen
import io.github.fionapreroll.infrasonic.ui.screens.GenreScreen
import io.github.fionapreroll.infrasonic.ui.screens.GenresScreen
import io.github.fionapreroll.infrasonic.ui.screens.HomeScreen
import io.github.fionapreroll.infrasonic.ui.screens.JukeboxScreen
import io.github.fionapreroll.infrasonic.ui.screens.LocalScreen
import io.github.fionapreroll.infrasonic.ui.screens.LocalSettingsScreen
import io.github.fionapreroll.infrasonic.ui.screens.TagEditorScreen
import io.github.fionapreroll.infrasonic.ui.screens.MoreScreen
import io.github.fionapreroll.infrasonic.ui.screens.NowPlayingScreen
import io.github.fionapreroll.infrasonic.ui.screens.PlaylistScreen
import io.github.fionapreroll.infrasonic.ui.screens.PlaylistsScreen
import io.github.fionapreroll.infrasonic.ui.screens.PodcastScreen
import io.github.fionapreroll.infrasonic.ui.screens.PodcastsScreen
import io.github.fionapreroll.infrasonic.ui.screens.SearchScreen
import io.github.fionapreroll.infrasonic.ui.screens.ServerEditScreen
import io.github.fionapreroll.infrasonic.ui.screens.ServersScreen
import io.github.fionapreroll.infrasonic.ui.screens.SettingsScreen
import io.github.fionapreroll.infrasonic.ui.screens.NavigationSettingsScreen
import io.github.fionapreroll.infrasonic.ui.screens.SongsScreen
import io.github.fionapreroll.infrasonic.ui.screens.EqualizerScreen
import io.github.fionapreroll.infrasonic.ui.screens.PresetBrowserScreen
import io.github.fionapreroll.infrasonic.ui.screens.WallpaperCropScreen
import io.github.fionapreroll.infrasonic.ui.screens.WallpaperSettingsScreen
import io.github.fionapreroll.infrasonic.ui.screens.PresetBundleDialog
import io.github.fionapreroll.infrasonic.ui.screens.SettingsGroup
import io.github.fionapreroll.infrasonic.ui.screens.VisualizerSettingsScreen
import io.github.fionapreroll.infrasonic.ui.screens.SharesScreen
import io.github.fionapreroll.infrasonic.ui.screens.TvPlayerScreen
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.mutableStateOf
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.setValue
import io.github.fionapreroll.infrasonic.core.PlayerCommand

/** Page cross-fade; navigation's default is 700 ms, which feels slow. */
private const val PAGE_FADE_MS = 250

val LocalNav = staticCompositionLocalOf<NavHostController> { error("no navigation") }

object Routes {
    const val HOME = "home"
    const val ARTISTS = "artists"
    const val SONGS = "songs"
    const val FOLDERS = "folders"
    const val PLAYLISTS = "playlists"
    const val LOCAL = "local"
    const val LOCAL_SETTINGS = "settings/local"
    const val TAG_EDITOR = "local/tags"
    const val SEARCH = "search"
    const val MORE = "more"
    const val NOW = "now"
    const val SERVERS = "servers"
    const val GENRES = "genres"
    const val PODCASTS = "podcasts"
    const val BOOKMARKS = "bookmarks"
    const val SHARES = "shares"
    const val DOWNLOADS = "downloads"
    const val JUKEBOX = "jukebox"
    const val SETTINGS = "settings"
    const val NAVIGATION_SETTINGS = "settings/navigation"
    const val EQUALIZER = "equalizer"
    const val VISUALIZER_SETTINGS = "settings/visualizer"
    const val PRESET_BROWSER = "settings/visualizer/presets"
    const val WALLPAPER_SETTINGS = "settings/visualizer/wallpaper"
    const val WALLPAPER_CROP = "settings/visualizer/wallpaper/crop"
    const val NEW_SERVER = "new"
    private fun e(s: String) = Uri.encode(s)
    fun server(id: String) = "server/${e(id)}"
    fun album(id: String) = "album/${e(id)}"
    fun artist(id: String) = "artist/${e(id)}"
    fun playlist(id: String) = "playlist/${e(id)}"
    fun genre(name: String) = "genre/${e(name)}"
    fun folder(id: String?) = "folder/${e(id ?: "-")}"
    fun podcast(id: String) = "podcast/${e(id)}"
}

private data class Tab(val route: String, val label: Int, val icon: ImageVector)

/** A section's name. */
val Section.label: Int
    get() = when (this) {
        Section.Albums -> R.string.albums
        Section.Artists -> R.string.artists
        Section.Songs -> R.string.section_songs
        Section.Genres -> R.string.genres
        Section.Playlists -> R.string.playlists
        Section.Folders -> R.string.folders
        Section.Local -> R.string.local
        Section.Podcasts -> R.string.podcasts
        Section.Radio -> R.string.radio
        Section.Shares -> R.string.shares
        Section.Bookmarks -> R.string.bookmarks
        Section.Offline -> R.string.offline
    }

/** A section's first page and icon; Android has no radio (LIB-radio). Without a server, Local is the first page. */
private fun Section.tab(localOnly: Boolean): Tab? {
    val (route, icon) = when (this) {
        Section.Albums -> Routes.HOME to Icons.Default.Album
        Section.Artists -> Routes.ARTISTS to Icons.Default.Person
        Section.Songs -> Routes.SONGS to Icons.Default.MusicNote
        Section.Genres -> Routes.GENRES to Icons.AutoMirrored.Filled.Label
        Section.Playlists -> Routes.PLAYLISTS to Icons.AutoMirrored.Filled.QueueMusic
        Section.Folders -> Routes.FOLDERS to Icons.Default.Folder
        Section.Local -> (if (localOnly) Routes.HOME else Routes.LOCAL) to Icons.Default.LibraryMusic
        Section.Podcasts -> Routes.PODCASTS to Icons.Default.Podcasts
        Section.Radio -> return null
        Section.Shares -> Routes.SHARES to Icons.Default.Share
        Section.Bookmarks -> Routes.BOOKMARKS to Icons.Default.Bookmark
        Section.Offline -> Routes.DOWNLOADS to Icons.Default.DownloadDone
    }
    return Tab(route, label, icon)
}

/** How many sections the bottom bar shows before More (NAV-config). */
const val BAR_SECTIONS = 4

private val searchTab = Tab(Routes.SEARCH, R.string.search, Icons.Default.Search)
private val moreTab = Tab(Routes.MORE, R.string.more, Icons.Default.MoreHoriz)

/**
 * The first pages of every tab. More comes last: a section opened from it stays in More's tab ([currentTab]).
 */
private val tabRoutes = listOf(
    Routes.HOME, Routes.ARTISTS, Routes.SONGS, Routes.GENRES, Routes.PLAYLISTS, Routes.FOLDERS, Routes.LOCAL,
    Routes.PODCASTS, Routes.SHARES, Routes.BOOKMARKS, Routes.DOWNLOADS, Routes.SEARCH, Routes.MORE,
)

/** Whether the app plays local music only, without a server; the bottom bar then has fewer tabs. */
@Composable
fun rememberLocalOnly(): Boolean {
    val profiles by Graph.servers.profiles.collectAsState()
    val localOnly by Graph.prefs.localOnly.flow.collectAsState()
    return profiles.isEmpty() && localOnly
}

/** The sections the user shows, in order, of those there are: without a server only Local. */
@Composable
fun rememberSections(): List<Section> {
    val navigation by Graph.prefs.navigation.flow.collectAsState()
    val localOnly = rememberLocalOnly()
    return navigation.visible { if (localOnly) it == Section.Local else it != Section.Radio }
        .ifEmpty { listOf(if (localOnly) Section.Local else Section.Albums) }
}

/** The sections in the bottom bar (or all of them, in the rail of a wider window) and those under More. */
@Composable
private fun barAndMore(): Pair<List<Tab>, List<Tab>> {
    val localOnly = rememberLocalOnly()
    val tabs = rememberSections().mapNotNull { it.tab(localOnly) }
    val room = if (navigationAtSide()) tabs.size else BAR_SECTIONS
    return tabs.take(room) to tabs.drop(room)
}

/** On a phone's or tablet's wider window, the sections are at the left side instead of the bottom bar. */
@Composable
private fun navigationAtSide(): Boolean = !LocalTv.current && windowWidth() != Width.Compact

/** Whether the section with the first page [route] is in the bottom bar or the rail, where its page has no back arrow. */
@Composable
fun inBar(route: String): Boolean = barAndMore().first.any { it.route == route }

/** The sections that do not fit into the bottom bar, for More: route, name and icon. */
@Composable
fun moreSections(): List<Triple<String, Int, ImageVector>> = barAndMore().second.map { Triple(it.route, it.label, it.icon) }

/** A tab was tapped while its first page was open (by route): its list goes back to the top. */
val reselect = MutableSharedFlow<String>(extraBufferCapacity = 4)

/**
 * The tab whose pages are open. The other tabs only open through [openTab], on top of the albums' first page, so the
 * back stack holds that page and at most one other tab's.
 */
private fun NavHostController.currentTab(): String? =
    tabRoutes.lastOrNull { r -> runCatching { getBackStackEntry(r) }.isSuccess }

/**
 * Opens [tab] as it was left. Tapping the open tab again goes back to its first page, and there to the top of its
 * list (Search: to its field).
 */
fun NavHostController.openTab(tab: String) {
    when {
        currentTab() != tab -> navigate(tab) {
            // Not the start destination: after the first setup that is the new server's page.
            popUpTo(Routes.HOME) { saveState = true }
            launchSingleTop = true
            restoreState = true
        }
        currentDestination?.route == tab -> reselect.tryEmit(tab)
        else -> popBackStack(tab, inclusive = false)
    }
}

/** A route to open from outside the app's screens (launcher shortcuts). */
val openRoute = MutableSharedFlow<String>(replay = 1)

/** Scroll back to the top when the tab of [route] is tapped again. */
@Composable
fun ScrollToTopOnReselect(route: String, scroll: suspend () -> Unit) {
    LaunchedEffect(route) { reselect.filter { it == route }.collect { scroll() } }
}

@Composable
fun AppRoot() {
    val nav = rememberNavController()
    val start = remember { if (Graph.servers.profiles.value.isEmpty() && !Graph.prefs.localOnly.value) Routes.server(Routes.NEW_SERVER) else Routes.HOME }
    val snackbar = remember { SnackbarHostState() }
    // A new message replaces the one shown, instead of waiting behind it.
    LaunchedEffect(Unit) { Graph.player.messages.collectLatest { snackbar.showSnackbar(it, withDismissAction = true) } }
    LaunchedEffect(Unit) {
        openRoute.collect { r ->
            @OptIn(ExperimentalCoroutinesApi::class)
            openRoute.resetReplayCache()
            if (r == Routes.SEARCH) {
                // Search opens on its first page, with its field ready.
                nav.openTab(r)
                nav.popBackStack(r, inclusive = false)
                delay(300)
                reselect.emit(r)
            } else {
                nav.navigate(r) { launchSingleTop = true }
            }
        }
    }
    val tv = LocalTv.current
    if (tv && start == Routes.HOME) OpenPlayerWhenBack(nav)
    if (tv) OpenPlayerForVisualizer(nav)
    UpdateDialog()
    PresetBundleDialog()
    CompositionLocalProvider(LocalNav provides nav) {
        val entry by nav.currentBackStackEntryAsState()
        val route = entry?.destination?.route ?: ""
        val tab = remember(entry) { nav.currentTab() }
        val fullScreen = route == Routes.NOW || route.startsWith("server/")
        val side = navigationAtSide()
        if (tv) {
            TvFrame(tab, fullScreen, snackbar) { Pages(nav, start, it) }
        } else {
            Scaffold(
                // The player's visualizer runs behind the status bar, or over the whole screen beside a display cutout
                // (notch, camera hole) too; the player keeps its texts and buttons clear of the bars and the cutout.
                contentWindowInsets = if (route == Routes.NOW) WindowInsets(0) else ScaffoldDefaults.contentWindowInsets,
                snackbarHost = { SnackbarHost(snackbar) },
                bottomBar = {
                    if (!fullScreen && side) {
                        MiniPlayer(wide = true) { nav.navigate(Routes.NOW) }
                    } else if (!fullScreen) {
                        Column {
                            MiniPlayer(wide = false) { nav.navigate(Routes.NOW) }
                            NavigationBar {
                                (barAndMore().first + moreTab).forEach { t ->
                                    NavigationBarItem(
                                        selected = t.route == tab,
                                        onClick = { nav.openTab(t.route) },
                                        icon = { Icon(t.icon, null) },
                                        label = { Text(stringResource(t.label), maxLines = 1) },
                                    )
                                }
                            }
                        }
                    }
                },
            ) { padding ->
                Row(Modifier.fillMaxSize().padding(padding)) {
                    if (!fullScreen && side) SideNavigation(tab, expanded = windowWidth() == Width.Expanded)
                    Column(Modifier.weight(1f).fillMaxHeight()) {
                        if (!fullScreen) ConnectionBanner()
                        Pages(nav, start, Modifier.weight(1f))
                    }
                }
            }
        }
    }
}

/** The app's pages by their routes. */
@Composable
private fun Pages(nav: NavHostController, start: String, modifier: Modifier) {
    val tv = LocalTv.current
    val animate by Graph.prefs.pageTransitions.flow.collectAsState()
    NavHost(
        nav,
        start,
        modifier,
        enterTransition = { if (animate) fadeIn(tween(PAGE_FADE_MS)) else EnterTransition.None },
        exitTransition = { if (animate) fadeOut(tween(PAGE_FADE_MS)) else ExitTransition.None },
    ) {
        composable(Routes.HOME) { HomeScreen() }
        composable(Routes.ARTISTS) { ArtistsScreen() }
        composable(Routes.SONGS) { SongsScreen() }
        composable(Routes.FOLDERS) { FolderScreen(null) }
        composable(Routes.PLAYLISTS) { PlaylistsScreen() }
        composable(Routes.LOCAL) { LocalScreen(Routes.LOCAL) }
        composable(Routes.LOCAL_SETTINGS) { LocalSettingsScreen() }
        composable(Routes.TAG_EDITOR) { TagEditorScreen() }
        composable(Routes.SEARCH) { SearchScreen() }
        composable(Routes.MORE) { MoreScreen() }
        composable(Routes.NOW) { if (tv) TvPlayerScreen() else NowPlayingScreen() }
        composable(Routes.SERVERS) { ServersScreen() }
        composable("server/{id}") { ServerEditScreen(it.arg("id")) }
        composable("album/{id}") { AlbumScreen(it.arg("id")) }
        composable("artist/{id}") { ArtistScreen(it.arg("id")) }
        composable("playlist/{id}") { PlaylistScreen(it.arg("id")) }
        composable(Routes.GENRES) { GenresScreen() }
        composable("genre/{name}") { GenreScreen(it.arg("name")) }
        composable("folder/{id}") { FolderScreen(it.arg("id").takeIf { id -> id != "-" }) }
        composable(Routes.PODCASTS) { PodcastsScreen() }
        composable("podcast/{id}") { PodcastScreen(it.arg("id")) }
        composable(Routes.BOOKMARKS) { BookmarksScreen() }
        composable(Routes.SHARES) { SharesScreen() }
        composable(Routes.DOWNLOADS) { DownloadsScreen(back = !inBar(Routes.DOWNLOADS)) }
        composable(Routes.JUKEBOX) { JukeboxScreen() }
        composable(Routes.SETTINGS) { SettingsScreen() }
        // Settings › a group, from the search or a list of their own; the visualizer's has its own page below.
        SettingsGroup.entries.filter { it.paged && it != SettingsGroup.Visualizer }.forEach { g ->
            composable(g.route) { SettingsScreen(g) }
        }
        composable(Routes.NAVIGATION_SETTINGS) { NavigationSettingsScreen() }
        composable(Routes.EQUALIZER) { EqualizerScreen() }
        composable(Routes.VISUALIZER_SETTINGS) { VisualizerSettingsScreen() }
        composable(Routes.PRESET_BROWSER) { PresetBrowserScreen() }
        composable(Routes.WALLPAPER_SETTINGS) { WallpaperSettingsScreen() }
        composable(Routes.WALLPAPER_CROP) { WallpaperCropScreen() }
    }
}

/**
 * The TV's frame: the tabs as a rail at the left, with the player above them, and the page beside it, clear of the
 * edges a TV may cut off; the player and the server's page take the whole screen. The remote's focus starts in the
 * page, and goes back to it whenever nothing has it (a tile that had it opened another page, say). Left goes to the
 * rail from anywhere in a page.
 */
@Composable
private fun TvFrame(tab: String?, fullScreen: Boolean, snackbar: SnackbarHostState, pages: @Composable (Modifier) -> Unit) {
    val page = remember { FocusRequester() }
    Scaffold(contentWindowInsets = WindowInsets(0), snackbarHost = { SnackbarHost(snackbar) }) { padding ->
        KeepFocus(Modifier.fillMaxSize().padding(padding), target = page) {
            Row(Modifier.fillMaxSize()) {
                if (!fullScreen) TvRail(tab)
                val safe = if (fullScreen) Modifier else Modifier.padding(end = TvSafeHorizontal, top = TvSafeVertical, bottom = TvSafeVertical)
                Column(Modifier.weight(1f).then(safe).focusRequester(page).focusGroup()) {
                    if (!fullScreen) ConnectionBanner()
                    pages(Modifier.weight(1f))
                }
            }
        }
    }
}

/** The tabs of the bottom bar, as a rail for the remote; above them the player, while there is a song. */
@Composable
private fun TvRail(tab: String?) {
    val nav = LocalNav.current
    val song = Graph.player.state.collectAsState().value?.current?.song
    NavigationRail(
        Modifier.padding(start = TvSafeHorizontal / 2, top = TvSafeVertical, bottom = TvSafeVertical).testTag("tv-rail"),
        header = {
            if (song != null) {
                NavigationRailItem(
                    selected = false,
                    onClick = { nav.navigate(Routes.NOW) },
                    icon = { Cover(song.coverArt, Modifier.size(32.dp), size = 96, corner = 4.dp) },
                    label = { Text(stringResource(R.string.tv_player), maxLines = 1) },
                )
            }
        },
        windowInsets = WindowInsets(0),
    ) {
        // Six items and the player are taller than a low screen (a phone on its side): the rail scrolls to the focus.
        Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            // Search is a field on the phone's album page; the remote reaches it here.
            (barAndMore().first + searchTab + moreTab).forEach { t ->
                NavigationRailItem(
                    selected = t.route == tab,
                    onClick = { nav.openTab(t.route) },
                    icon = { Icon(t.icon, null) },
                    label = { Text(stringResource(t.label), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                )
            }
        }
    }
}

/**
 * The sections at the left of a wider window: a rail of icons (medium), or a column with their names (expanded).
 * Search first, More with the settings last; the sections between scroll on a low window.
 */
@Composable
private fun SideNavigation(tab: String?, expanded: Boolean) {
    val nav = LocalNav.current
    val sections = barAndMore().first
    if (expanded) {
        PermanentDrawerSheet(Modifier.width(240.dp).testTag("side-navigation"), windowInsets = WindowInsets(0)) {
            @Composable
            fun item(t: Tab) = NavigationDrawerItem(
                label = { Text(stringResource(t.label), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                selected = t.route == tab,
                onClick = { nav.openTab(t.route) },
                icon = { Icon(t.icon, null) },
                modifier = Modifier.padding(horizontal = 12.dp),
            )
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                item(searchTab)
                Spacer(Modifier.height(8.dp))
                sections.forEach { item(it) }
            }
            Column(Modifier.padding(bottom = 12.dp)) { item(moreTab) }
        }
    } else {
        NavigationRail(Modifier.testTag("side-navigation"), windowInsets = WindowInsets(0)) {
            @Composable
            fun item(t: Tab) = NavigationRailItem(
                selected = t.route == tab,
                onClick = { nav.openTab(t.route) },
                icon = { Icon(t.icon, null) },
                label = { Text(stringResource(t.label), maxLines = 1, overflow = TextOverflow.Ellipsis) },
            )
            Column(
                Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                item(searchTab)
                Spacer(Modifier.height(8.dp))
                sections.forEach { item(it) }
            }
            item(moreTab)
            Spacer(Modifier.height(8.dp))
        }
    }
}

/** On a TV, a phone that asks for the visualizer gets the player, which shows it ([TvPlayerScreen]). */
@Composable
private fun OpenPlayerForVisualizer(nav: NavHostController) {
    val asked = Graph.receiver?.visualizer ?: return
    LaunchedEffect(asked) {
        asked.collect { if (it == true && nav.currentDestination?.route != Routes.NOW) nav.navigate(Routes.NOW) }
    }
}

/**
 * On a TV the player is the way in: it opens once the queue of the last time is back, over the albums, which Back
 * leads to. Once per start, and not if the user went elsewhere in the meantime.
 */
@Composable
private fun OpenPlayerWhenBack(nav: NavHostController) {
    var opened by rememberSaveable { mutableStateOf(false) }
    if (opened) return
    LaunchedEffect(Unit) {
        Graph.player.state.first { it?.current != null }
        if (nav.currentDestination?.route == Routes.HOME) nav.navigate(Routes.NOW)
        opened = true
    }
}

private fun androidx.navigation.NavBackStackEntry.arg(name: String) = Uri.decode(arguments?.getString(name) ?: "")

/** A screen with a top bar; `back` shows the up arrow. */
@Composable
fun Screen(
    title: String,
    back: Boolean = true,
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    val nav = LocalNav.current
    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            navigationIcon = {
                // A TV's remote has its own Back key.
                if (back && !LocalTv.current) {
                    IconButton(onClick = { nav.popBackStack() }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, stringResource(R.string.back))
                    }
                }
            },
            actions = actions,
            windowInsets = WindowInsets(0),
        )
        content()
    }
}

@Composable
private fun ConnectionBanner() {
    val c by Graph.servers.connection.collectAsState()
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    val text = when (val x = c) {
        is Connection.Offline -> stringResource(R.string.offline_banner)
        is Connection.Failed -> stringResource(R.string.connect_failed, x.profile.name)
        is Connection.Connecting -> stringResource(R.string.connecting, x.profile.name)
        else -> null
    } ?: return
    Surface(color = MaterialTheme.colorScheme.secondaryContainer) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Default.CloudOff, null, Modifier.size(18.dp))
            Text(text, Modifier.weight(1f).padding(start = 8.dp), style = MaterialTheme.typography.bodySmall)
            when (c) {
                is Connection.Offline -> if (!Graph.prefs.offlineMode.value) {
                    TextButton(onClick = { scope.launch { Graph.servers.connectActive() } }) { Text(stringResource(R.string.retry)) }
                }
                is Connection.Failed -> TextButton(onClick = { nav.navigate(Routes.SERVERS) }) { Text(stringResource(R.string.servers)) }
                else -> {}
            }
        }
    }
}

/**
 * The song that plays, which opens the player. Beside a rail ([wide]) a bar over the whole width, with the time, the
 * previous song and the queue too.
 */
@Composable
private fun MiniPlayer(wide: Boolean, onOpen: () -> Unit) {
    val st by Graph.player.state.collectAsState()
    val position by Graph.player.position.collectAsState()
    val on by Graph.tv.on.collectAsState()
    val item = st?.current
    if (item == null) {
        if (on !is PlayingOn.Here) TvBar(on, wide, onOpen)
        return
    }
    val d = st?.duration ?: item.song.duration?.toDouble()
    MiniPlayerSurface(wide) {
        Column {
            val scope = rememberCoroutineScope()
            val offset = remember { Animatable(0f) }
            var width by remember { mutableFloatStateOf(1f) }
            val velocity = remember { VelocityTracker() }
            Row(
                Modifier.fillMaxWidth().testTag("miniplayer")
                    .onSizeChanged { width = it.width.toFloat() }
                    .pointerInput(Unit) {
                        // Swipe left for the next song, right for the previous one. The distance is counted here, as
                        // in QueueSwipe: the offset follows in coroutines.
                        var dragged = 0f
                        detectHorizontalDragGestures(
                            onDragStart = {
                                velocity.resetTracking()
                                dragged = 0f
                            },
                            onDragEnd = {
                                val step = swipeStep(dragged, width, velocity.calculateVelocity().x)
                                when (step) {
                                    1 -> Graph.player.next()
                                    -1 -> Graph.player.command(PlayerCommand.PlayIndex(((st?.index ?: 0u).toInt() - 1).coerceAtLeast(0).toUInt()))
                                }
                                scope.launch { offset.animateTo(0f) }
                            },
                            onDragCancel = { scope.launch { offset.animateTo(0f) } },
                        ) { change, dx ->
                            dragged += dx
                            velocity.addPosition(change.uptimeMillis, change.position)
                            scope.launch { offset.snapTo(dragged) }
                        }
                    }
                    .graphicsLayer {
                        translationX = offset.value
                        alpha = 1f - (kotlin.math.abs(offset.value) / width).coerceIn(0f, 0.6f)
                    }
                    .clickable(onClick = onOpen).padding(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Cover(item.song.coverArt, Modifier.size(44.dp), size = 96, corner = 4.dp)
                Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                    Text(item.song.title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
                    Text(item.song.artist, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall)
                }
                if (wide) {
                    Text(
                        "${formatTime(position)} / ${formatTime(d)}",
                        Modifier.padding(end = 8.dp),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    IconButton(onClick = { Graph.player.previous() }) { Icon(Icons.Default.SkipPrevious, stringResource(R.string.previous)) }
                }
                val playing = st?.state == PlayState.PLAYING || st?.state == PlayState.BUFFERING
                IconButton(onClick = { Graph.player.togglePause() }) {
                    Icon(if (playing) Icons.Default.Pause else Icons.Default.PlayArrow, stringResource(if (playing) R.string.pause else R.string.play))
                }
                IconButton(onClick = { Graph.player.next() }) { Icon(Icons.Default.SkipNext, stringResource(R.string.next)) }
                if (wide) {
                    IconButton(onClick = {
                        openOnQueue.value = true
                        onOpen()
                    }) { Icon(Icons.AutoMirrored.Filled.QueueMusic, stringResource(R.string.queue_short)) }
                }
            }
            if (d != null && d > 0) {
                LinearProgressIndicator(
                    progress = { (position / d).toFloat().coerceIn(0f, 1f) },
                    modifier = Modifier.fillMaxWidth().height(2.dp),
                    trackColor = MaterialTheme.colorScheme.outlineVariant,
                    gapSize = 0.dp,
                    drawStopIndicator = {},
                )
            }
        }
    }
}

/**
 * The mini player's ground: raised above the page, with rounded corners and a margin (docs/design.md); beside a rail
 * ([wide]) a bar over the whole width, below a line.
 */
@Composable
private fun MiniPlayerSurface(wide: Boolean, content: @Composable () -> Unit) {
    if (wide) {
        // Without the bottom bar below it, the bar keeps clear of the system's navigation itself.
        Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
            Column(Modifier.navigationBarsPadding()) {
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                Box(Modifier.padding(horizontal = 8.dp)) { content() }
            }
        }
    } else {
        Surface(
            Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
            shape = RoundedCornerShape(Tokens.Radius.sheet),
            color = MaterialTheme.colorScheme.surfaceContainerHigh,
            content = content,
        )
    }
}

/**
 * The bar while the phone plays on a TV that plays nothing: the TV has no server yet, or nothing in its queue, or the
 * phone is still connecting. It leads to the player as ever, and lets go of the TV at once.
 */
@Composable
private fun TvBar(on: PlayingOn, wide: Boolean, onOpen: () -> Unit) {
    val name by Graph.tv.tvName.collectAsState()
    val status = when {
        on is PlayingOn.Connecting -> on.lost?.let { stringResource(R.string.remote_reconnecting, it) } ?: stringResource(R.string.remote_connecting)
        (on as? PlayingOn.Tv)?.remote?.server() == null -> stringResource(R.string.remote_no_server)
        else -> stringResource(R.string.remote_nothing_plays)
    }
    MiniPlayerSurface(wide) {
        Row(
            Modifier.fillMaxWidth().testTag("miniplayer").clickable(onClick = onOpen).padding(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(Icons.Default.ConnectedTv, null, Modifier.size(44.dp).padding(8.dp), tint = MaterialTheme.colorScheme.primary)
            Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                Text(name.orEmpty(), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyMedium)
                Text(status, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall)
            }
            IconButton(onClick = { Graph.tv.disconnect() }) { Icon(Icons.Default.LinkOff, stringResource(R.string.remote_disconnect)) }
        }
    }
}

/** Navigation bar insets for screens without the bottom bar. */
fun Modifier.navBarPadding() = this.navigationBarsPadding()
