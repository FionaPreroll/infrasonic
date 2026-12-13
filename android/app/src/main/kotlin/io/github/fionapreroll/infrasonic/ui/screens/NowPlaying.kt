// SPDX-License-Identifier: GPL-3.0-only
@file:OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)

package io.github.fionapreroll.infrasonic.ui.screens

import android.content.res.Configuration
import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.plus
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.windowInsetsTopHeight
import androidx.compose.foundation.layout.statusBarsIgnoringVisibility
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.IntOffset
import io.github.fionapreroll.infrasonic.ui.OverlayLook
import io.github.fionapreroll.infrasonic.ui.PlayerView
import io.github.fionapreroll.infrasonic.ui.VisualizerSize
import io.github.fionapreroll.infrasonic.ui.wideAndLow
import io.github.fionapreroll.infrasonic.ui.buttonsInside
import io.github.fionapreroll.infrasonic.ui.components.BatteryIndicator
import io.github.fionapreroll.infrasonic.ui.components.batteryShown
import io.github.fionapreroll.infrasonic.ui.components.rememberBluetoothBattery
import io.github.fionapreroll.infrasonic.ui.components.rememberPhoneBattery
import io.github.fionapreroll.infrasonic.ui.components.DragHandle
import io.github.fionapreroll.infrasonic.ui.components.rememberReorder
import io.github.fionapreroll.infrasonic.ui.components.reorderRow
import kotlin.math.roundToInt
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.QueueMusic
import androidx.compose.material.icons.filled.Cast
import androidx.compose.material.icons.filled.CastConnected
import androidx.compose.material.icons.filled.ClearAll
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.Lyrics
import androidx.compose.material.icons.filled.Pause
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Repeat
import androidx.compose.material.icons.filled.RepeatOne
import androidx.compose.material.icons.filled.Save
import androidx.compose.material.icons.filled.Shuffle
import androidx.compose.material.icons.filled.SkipNext
import androidx.compose.material.icons.filled.SkipPrevious
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import kotlinx.coroutines.flow.MutableStateFlow
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.downloads.FavoriteDownloads
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.SleepMode
import io.github.fionapreroll.infrasonic.core.speedLabel
import io.github.fionapreroll.infrasonic.core.speeds
import io.github.fionapreroll.infrasonic.core.ItemKind
import io.github.fionapreroll.infrasonic.core.Lyrics
import io.github.fionapreroll.infrasonic.core.PlayState
import io.github.fionapreroll.infrasonic.core.PlayerCommand
import io.github.fionapreroll.infrasonic.core.Repeat
import io.github.fionapreroll.infrasonic.core.Song
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.LocalNav
import io.github.fionapreroll.infrasonic.ui.Routes
import io.github.fionapreroll.infrasonic.ui.components.Cover
import io.github.fionapreroll.infrasonic.ui.components.Empty
import io.github.fionapreroll.infrasonic.ui.components.FastScroll
import io.github.fionapreroll.infrasonic.ui.components.TextInputDialog
import io.github.fionapreroll.infrasonic.ui.components.formatTime
import io.github.fionapreroll.infrasonic.ui.navBarPadding
import io.github.fionapreroll.infrasonic.ui.toast
import kotlinx.coroutines.launch
import androidx.compose.material.icons.filled.Bedtime
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.RadioButton
import androidx.compose.material3.TextButton
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.platform.testTag
import androidx.compose.runtime.mutableFloatStateOf
import io.github.fionapreroll.infrasonic.ui.currentLyricsLine
import io.github.fionapreroll.infrasonic.visualizer.WATERFALL
import kotlinx.coroutines.delay
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Fullscreen
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarBorder
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.draw.clip

private enum class Pane { Main, Lyrics, Queue }

/** The player opens on its queue the next time: the queue button of the player bar beside a rail. */
val openOnQueue = MutableStateFlow(false)

private val PlayerViewSaver = listSaver<PlayerView, Any>(
    save = { listOf(it.visualizer, it.size.ordinal, it.sideways) },
    restore = { PlayerView(it[0] as Boolean, PlayerView.size(it[1] as Int), it[2] as Boolean) },
)

/** Colours of the controls over the full-screen visualizer: secondary texts and icons. */
private val LocalDim = staticCompositionLocalOf<Color?> { null }

@Composable
private fun dim(): Color = LocalDim.current ?: MaterialTheme.colorScheme.onSurfaceVariant

/**
 * The player: the cover or the visualizer (in the cover, large or full screen), the lyrics or the queue, and the
 * song's controls below.
 */
@Composable
fun NowPlayingScreen() {
    val st by Graph.player.state.collectAsState()
    val item = st?.current
    val prefs = Graph.prefs
    var pane by rememberSaveable { mutableStateOf(if (openOnQueue.value) Pane.Queue else Pane.Main) }
    LaunchedEffect(Unit) { openOnQueue.value = false }
    // The quick equalizer over the cover or the visualizer.
    var eqOpen by rememberSaveable { mutableStateOf(false) }
    var view by rememberSaveable(stateSaver = PlayerViewSaver) {
        mutableStateOf(PlayerView.opening(prefs.visualizerOnOpen.value, prefs.visualizerShown.value, prefs.visualizerSize.value))
    }

    // The player keeps what the user chose, also over a restart.
    fun change(v: PlayerView) {
        view = v
        prefs.visualizerShown.value = v.visualizer
        prefs.visualizerSize.value = v.size.ordinal
    }
    val landscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE
    // A phone on its side: the cover or the visualizer beside the controls instead of both shrinking.
    val low = wideAndLow()
    val auto by prefs.visualizerLandscapeFull.flow.collectAsState()
    var wasLandscape by rememberSaveable { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(landscape) {
        if (wasLandscape != landscape) {
            wasLandscape = landscape
            view = view.turned(landscape, auto)
        }
    }

    val showing = view.visualizer && pane == Pane.Main
    // While a second screen or a TV shows the visualizer, the phone shows the cover, and the visualizer bar over it.
    val presentation by onSecondScreen.collectAsState()
    val playingOnTv by Graph.tv.tvName.collectAsState()
    val casting = presentation != null || playingOnTv != null
    val size = view.onPhone(casting)
    val full = showing && size == VisualizerSize.Full
    val large = showing && size == VisualizerSize.Large
    // Beside the controls, the large visualizer fills its side; above them, the whole width up to them.
    val over = large && !low
    // Back leaves full screen, as in videos; otherwise it leaves the player, back to the queue or the album.
    BackHandler(full) { change(view.leaveFull()) }
    val awake = rememberAwake()
    val look = rememberOverlayLook()
    val firstTouch by prefs.visualizerFirstTouchShows.flow.collectAsState()
    val blocked = look.tapOnlyShows(awake.on, firstTouch)
    val controls by animateFloatAsState(look.controls(awake.on), tween(400), label = "controls")
    val hideBars by prefs.visualizerHideBars.flow.collectAsState()
    HideSystemBars(full && hideBars)
    LightStatusIcons(full || over)
    // On a second screen, that one changes it.
    FollowSongs(showing && !casting)
    // The visualizer opened while a TV plays: the TV shows it too.
    LaunchedEffect(showing, playingOnTv) {
        if (showing && playingOnTv != null) Graph.tv.showVisualizer()
    }

    // Where the cover is and where the controls start, for the visualizer below them.
    var screen by remember { mutableStateOf<LayoutCoordinates?>(null) }
    var cover by remember { mutableStateOf<Rect?>(null) }
    var stage by remember { mutableStateOf<Rect?>(null) }
    var top by remember { mutableFloatStateOf(0f) }
    fun Modifier.measured(set: (Rect) -> Unit) = onGloballyPositioned { c -> screen?.let { set(it.localBoundingBoxOf(c)) } }

    val status = if (showing) rememberVisualizer() else null
    val actions = rememberPresetActions()
    Box(Modifier.fillMaxSize().onGloballyPositioned { screen = it }) {
        if (status != null) {
            KeepScreenOn()
            val density = LocalDensity.current
            fun at(r: Rect) = Modifier.offset { IntOffset(r.left.roundToInt(), r.top.roundToInt()) }
                .size(with(density) { DpSize(r.width.toDp(), r.height.toDp()) })
            val place = when {
                full -> Modifier.fillMaxSize()
                over && top > 0f -> Modifier.fillMaxWidth().height(with(density) { top.toDp() })
                large && stage != null -> at(stage!!)
                !large && cover != null -> at(cover!!)
                else -> Modifier.fillMaxSize()
            }
            VisualizerFrame(
                place,
                awake,
                status.held,
                actions,
                onPinch = {
                    if (!casting) if (it > 0) change(view.bigger()) else view.smaller()?.let(::change)
                },
                corner = if (size == VisualizerSize.InCover) COVER_CORNER else 0.dp,
                behind = MaterialTheme.colorScheme.background,
                shade = if (over) 120.dp else 0.dp,
                brightness = if (full) rememberBrightness() else null,
            ) {
                VisualizerError(status.error, status.measuring)
                if (status.preset == WATERFALL && prefs.visualizerFallLabels.flow.collectAsState().value) {
                    // below the title bar (large) or the size button (full screen)
                    val bars = if (size == VisualizerSize.InCover) 0.dp else WindowInsets.safeDrawing.asPaddingValues().calculateTopPadding() + 64.dp
                    WaterfallLabels(bars + 4.dp)
                }
                PresetArrows(controls, blocked, awake)
                // A skip to undo; the preset's row is below the picture.
                if (!full && !actions.sheet) VisualizerSnackbar(actions.snackbar, Modifier.align(Alignment.BottomCenter).padding(12.dp))
            }
            if (full) {
                FullScreenControls(item?.song, status, awake, actions, look, controls, blocked, hideBars) { change(view.leaveFull()) }
            }
            if (actions.sheet) PresetSheet(status, actions) { actions.sheet = false }
        }
        if (!full) {
            // The cover, the visualizer in it, the lyrics or the queue; the quick equalizer over them.
            val picture = @Composable { modifier: Modifier ->
                Box(
                    modifier.measured {
                        top = it.bottom
                        stage = it
                    },
                ) {
                    when {
                        pane == Pane.Queue -> QueuePane()
                        pane == Pane.Lyrics && item != null -> LyricsPane(item.song)
                        showing && size == VisualizerSize.Large -> {}
                        item == null && !showing -> Empty(stringResource(R.string.nothing_playing))
                        else -> Box(
                            Modifier.fillMaxSize().padding(horizontal = 24.dp, vertical = 8.dp),
                            contentAlignment = if (low) Alignment.Center else Alignment.BottomCenter,
                        ) {
                            // As large as fits: the full width, or the height left on a short screen.
                            val square = Modifier.widthIn(max = 480.dp).aspectRatio(1f, matchHeightConstraintsFirst = true)
                            if (showing) {
                                Box(square.measured { cover = it })
                            } else {
                                Cover(item?.song?.coverArt, square, size = 800, corner = COVER_CORNER)
                            }
                        }
                    }
                    if (eqOpen && pane == Pane.Main) {
                        val nav = LocalNav.current
                        EqOverlay(
                            onOpenPage = {
                                eqOpen = false
                                nav.navigate(Routes.EQUALIZER)
                            },
                            onClose = { eqOpen = false },
                            Modifier.align(Alignment.Center).padding(horizontal = 12.dp).widthIn(max = 520.dp).fillMaxWidth(),
                        )
                    }
                }
            }
            val visualizerRow = @Composable {
                if (pane == Pane.Main) {
                    VisualizerRow(
                        status,
                        actions,
                        onShow = { on -> change(view.copy(visualizer = on).turned(landscape, auto)) },
                        onSize = { change(view.bigger()) }.takeIf { !casting },
                    )
                }
            }
            val topBar = @Composable { PlayerTopBar(over = over) { PlayerMenu(item?.song, status, actions) } }
            val bottomBar = @Composable {
                PlayerBottomBar(
                    pane,
                    onPane = { pane = it },
                    eqOpen = eqOpen && pane == Pane.Main,
                    onEq = { on ->
                        eqOpen = on
                        if (on) pane = Pane.Main
                    },
                )
            }
            val edges = Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal)).navBarPadding()
            if (low) {
                Row(edges) {
                    Column(Modifier.weight(0.42f).fillMaxHeight().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top))) {
                        picture(Modifier.weight(1f).fillMaxWidth())
                        visualizerRow()
                    }
                    Column(Modifier.weight(0.58f).fillMaxHeight()) {
                        topBar()
                        if (item != null) Controls(item.song)
                        Spacer(Modifier.weight(1f))
                        bottomBar()
                    }
                }
            } else {
                Column(edges) {
                    topBar()
                    picture(Modifier.weight(1f).fillMaxWidth())
                    visualizerRow()
                    if (item != null) Controls(item.song)
                    bottomBar()
                }
            }
        }
    }
}

private val COVER_CORNER = 12.dp

/** ⌄ closes the player, ⋯ opens its menu; over the picture of the large visualizer ([over]) in white. */
@Composable
private fun PlayerTopBar(over: Boolean, actions: @Composable RowScope.() -> Unit) {
    val nav = LocalNav.current
    val tint = if (over) Color.White else dim()
    CompositionLocalProvider(LocalContentColor provides tint) {
        Row(
            Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top)).padding(horizontal = 12.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = { nav.popBackStack() }) {
                Icon(Icons.Default.KeyboardArrowDown, stringResource(R.string.player_close))
            }
            Box(Modifier.weight(1f))
            actions()
        }
    }
}

/**
 * ⋯: what the player does less often. A bookmark at this position, the speed and the sleep timer (which show beside
 * the time while they are set), skipping the preset that shows, and the album and artist of the song.
 */
@Composable
private fun PlayerMenu(song: Song?, status: VisualizerStatus?, actions: PresetActions) {
    val nav = LocalNav.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var open by remember { mutableStateOf(false) }
    var speed by remember { mutableStateOf(false) }
    var sleep by remember { mutableStateOf(false) }
    IconButton(onClick = { open = true }, Modifier.testTag("player-menu")) { Icon(Icons.Default.MoreVert, stringResource(R.string.more)) }
    DropdownMenu(open, { open = false }) {
        fun item(label: String, onClick: () -> Unit): @Composable () -> Unit = {
            DropdownMenuItem(text = { Text(label) }, onClick = {
                open = false
                onClick()
            })
        }
        if (song != null) {
            item(stringResource(R.string.add_bookmark)) {
                val pos = Graph.player.positionNow()
                scope.launch {
                    runCatching { Graph.core.createBookmark(song.id, (pos * 1000).toULong(), null).also { Graph.pages.stale() } }
                        .onSuccess { context.toast(R.string.bookmark_saved, formatTime(pos)) }
                        .onFailure { context.toast(it) }
                }
            }()
        }
        item(stringResource(R.string.visualizer_speed)) { speed = true }()
        item(stringResource(R.string.sleep_timer)) { sleep = true }()
        status?.preset?.let { id -> item(stringResource(R.string.visualizer_skip)) { actions.skip(id) }() }
        song?.albumId?.let { id -> item(stringResource(R.string.go_to_album)) { nav.navigate(Routes.album(id)) }() }
        song?.artistId?.let { id -> item(stringResource(R.string.go_to_artist)) { nav.navigate(Routes.artist(id)) }() }
    }
    if (speed) SpeedDialog { speed = false }
    if (sleep) SleepDialog { sleep = false }
}

/**
 * Below the picture: the visualizer on or off, the preset that shows (its sheet), whether it is a favourite, and a size
 * bigger. With the visualizer off, only the switch and its name.
 */
@Composable
private fun VisualizerRow(status: VisualizerStatus?, actions: PresetActions, onShow: (Boolean) -> Unit, onSize: (() -> Unit)?) {
    val library by Graph.presetLibrary.state.collectAsState()
    val song = Graph.player.state.collectAsState().value?.current?.song?.id
    val id = status?.preset
    CompositionLocalProvider(LocalContentColor provides dim()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp).height(48.dp), verticalAlignment = Alignment.CenterVertically) {
            IconToggleButton(status != null, onShow) {
                Icon(
                    Icons.Default.AutoAwesome,
                    stringResource(R.string.visualizer),
                    tint = if (status != null) MaterialTheme.colorScheme.primary else LocalContentColor.current,
                )
            }
            Row(
                Modifier.weight(1f).clip(MaterialTheme.shapes.small)
                    .clickable(onClickLabel = stringResource(if (status != null) R.string.visualizer_presets_open else R.string.visualizer)) {
                        if (status != null) actions.sheet = true else onShow(true)
                    }
                    .padding(horizontal = 8.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val own = song != null && id != null && library.songs[song] == id
                if (own || status?.held == true) {
                    Icon(
                        if (own) Icons.Default.MusicNote else Icons.Default.Lock,
                        stringResource(if (own) R.string.visualizer_song_preset else R.string.visualizer_held),
                        Modifier.padding(end = 4.dp).size(16.dp),
                    )
                }
                Text(presetLabel(id), Modifier.weight(1f, fill = false), style = MaterialTheme.typography.bodyMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (status != null) Icon(Icons.Default.ArrowDropDown, null)
            }
            if (status != null && id != null) {
                val favorite = id in library.favorites
                IconButton(onClick = { actions.favorite(id) }) {
                    Icon(
                        if (favorite) Icons.Default.Star else Icons.Default.StarBorder,
                        stringResource(if (favorite) R.string.unstar else R.string.star),
                        tint = if (favorite) MaterialTheme.colorScheme.primary else LocalContentColor.current,
                    )
                }
            }
            if (status != null && onSize != null) {
                IconButton(onClick = onSize) { Icon(Icons.Default.Fullscreen, stringResource(R.string.visualizer_bigger)) }
            }
        }
    }
}

/**
 * Lyrics, equalizer, Play on and the queue: the player's other views, highlighted while they show; with a second screen,
 * the visualizer there.
 */
@Composable
private fun PlayerBottomBar(pane: Pane, onPane: (Pane) -> Unit, eqOpen: Boolean, onEq: (Boolean) -> Unit) {
    HorizontalDivider(Modifier.padding(horizontal = 24.dp), color = MaterialTheme.colorScheme.outlineVariant)
    CompositionLocalProvider(LocalContentColor provides dim()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 4.dp), horizontalArrangement = Arrangement.SpaceAround) {
            @Composable
            fun toggle(p: Pane, icon: ImageVector, label: Int) = IconToggleButton(pane == p, { onPane(if (it) p else Pane.Main) }) {
                Icon(icon, stringResource(label), tint = if (pane == p) MaterialTheme.colorScheme.primary else LocalContentColor.current)
            }
            toggle(Pane.Lyrics, Icons.Default.Lyrics, R.string.lyrics)
            EqualizerButton(eqOpen, onEq)
            PlayOnButton()
            CastButton()
            toggle(Pane.Queue, Icons.AutoMirrored.Filled.QueueMusic, R.string.queue_short)
        }
    }
}

/** While a second screen is connected: the visualizer there (highlighted), or back on the phone. */
@Composable
private fun CastButton() {
    val screen = secondScreen.collectAsState().value ?: return
    val pref = Graph.prefs.visualizerSecondScreen
    val on by pref.flow.collectAsState()
    IconButton(onClick = { pref.value = !on }) {
        Icon(
            if (on) Icons.Default.CastConnected else Icons.Default.Cast,
            stringResource(if (on) R.string.visualizer_cast_stop else R.string.visualizer_cast, screen),
            tint = if (on) MaterialTheme.colorScheme.primary else LocalContentColor.current,
        )
    }
}

/**
 * The equalizer, the TV's while the phone plays there, highlighted while it is on: its page, or, if the settings say
 * so, the quick equalizer over the cover, [open] or not ([onOpen]).
 */
@Composable
private fun EqualizerButton(open: Boolean, onOpen: (Boolean) -> Unit) {
    val nav = LocalNav.current
    val eq by rememberEqControl().state.collectAsState()
    val overlay by Graph.prefs.eqOverlay.flow.collectAsState()
    val tint = if (eq.current.enabled) MaterialTheme.colorScheme.primary else LocalContentColor.current
    if (overlay) {
        IconToggleButton(open, onOpen) { Icon(Icons.Default.GraphicEq, stringResource(R.string.equalizer), tint = tint) }
    } else {
        IconButton(onClick = { nav.navigate(Routes.EQUALIZER) }) { Icon(Icons.Default.GraphicEq, stringResource(R.string.equalizer), tint = tint) }
    }
}

/** How the controls over the full-screen visualizer show, from the settings. */
@Composable
fun rememberOverlayLook(): OverlayLook {
    val prefs = Graph.prefs
    val rest by prefs.visualizerRest.flow.collectAsState()
    val touch by prefs.visualizerTouch.flow.collectAsState()
    val title by prefs.visualizerTitle.flow.collectAsState()
    val shade by prefs.visualizerShade.flow.collectAsState()
    return OverlayLook(rest / 100f, touch / 100f, title / 100f, shade / 100f)
}

/**
 * The controls over the full-screen visualizer: ⤡ and 🍃 at the top, the frame rate and the batteries at its edge
 * beside the notch (below the status bar while it shows), the visualizer bar and the song's controls at the bottom on
 * a shade, [alpha] as the settings and the last touch say.
 */
@Composable
fun FullScreenControls(
    song: Song?,
    status: VisualizerStatus,
    awake: Awake,
    actions: PresetActions,
    look: OverlayLook,
    alpha: Float,
    blocked: Boolean,
    barsHidden: Boolean,
    onLeave: () -> Unit,
) {
    val cover by Graph.prefs.visualizerCover.flow.collectAsState()
    Box(Modifier.fillMaxSize()) {
        Box(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth().fillMaxHeight(0.6f)
                .background(Brush.verticalGradient(0f to Color.Transparent, 1f to Color.Black.copy(alpha = look.shade * alpha))),
        )
        if (barsHidden) {
            // where the status bar would be
            Box(
                Modifier.fillMaxWidth().windowInsetsTopHeight(WindowInsets.statusBarsIgnoringVisibility)
                    .windowInsetsPadding(WindowInsets.displayCutout.only(WindowInsetsSides.Horizontal)).padding(horizontal = 16.dp),
                contentAlignment = Alignment.CenterEnd,
            ) { VisualizerIndicators(status.fps, awake.on, barsHidden) }
        }
        Row(
            Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                .padding(horizontal = 8.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Guarded(blocked, awake, Modifier.alpha(alpha)) { SizeButton(full = true, onLeave) }
            Spacer(Modifier.weight(1f))
            if (!barsHidden) VisualizerIndicators(status.fps, awake.on, barsHidden)
            Guarded(blocked, awake, Modifier.alpha(alpha)) { SaverButton(actions) }
        }
        Column(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth()
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal)),
        ) {
            VisualizerBar(status, VisualizerSize.Full, alpha * look.title, blocked, awake, actions, onLeave, Modifier.padding(horizontal = 16.dp))
            if (song != null) {
                Guarded(blocked, awake) {
                    CompositionLocalProvider(LocalContentColor provides Color.White, LocalDim provides Color.White.copy(alpha = 0.8f)) {
                        Controls(song, OnPicture(alpha * look.title, alpha, cover))
                    }
                }
            }
        }
    }
}

/**
 * The frame rate and the batteries at the top right of the full-screen visualizer and the second screen, a little
 * dimmed while the controls rest.
 */
@Composable
fun VisualizerIndicators(fps: Float, awake: Boolean, barsHidden: Boolean, modifier: Modifier = Modifier) {
    val prefs = Graph.prefs
    val showFps by prefs.visualizerShowFps.flow.collectAsState()
    val setting by prefs.visualizerBattery.flow.collectAsState()
    val bluetooth by prefs.visualizerBluetoothBattery.flow.collectAsState()
    // With the status bar, Android shows the phone's battery itself.
    val phone = if (setting > 0 && barsHidden) rememberPhoneBattery() else null
    val device = if (bluetooth) rememberBluetoothBattery() else null
    Row(
        modifier.alpha(if (awake) 1f else 0.7f).padding(end = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (showFps) {
            Text(stringResource(R.string.visualizer_fps_value, fps.roundToInt()), color = Color.White, style = MaterialTheme.typography.labelMedium)
        }
        // The Bluetooth device's battery warns below 20 % also when the phone's is off.
        device?.takeIf { batteryShown(if (setting == 2) 2 else 1, it.first.percent) }?.let { BatteryIndicator(it.first, kind = it.second) }
        phone?.takeIf { batteryShown(setting, it.percent) }?.let { BatteryIndicator(it) }
    }
}

/** The song's controls over the visualizer: how much the title and the buttons show, and the cover beside the title. */
private class OnPicture(val title: Float, val buttons: Float, val cover: Boolean)

@Composable
private fun Controls(song: Song, onPicture: OnPicture? = null) {
    val nav = LocalNav.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val st by Graph.player.state.collectAsState()
    val position by Graph.player.position.collectAsState()
    var dragging by remember { mutableStateOf<Float?>(null) }
    var starred by remember(song.id) { mutableStateOf(song.starred) }
    val duration = st?.duration ?: song.duration?.toDouble() ?: 0.0
    val buttons = Modifier.alpha(onPicture?.buttons ?: 1f)
    Column(Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 8.dp)) {
        Row(Modifier.alpha(onPicture?.title ?: 1f), verticalAlignment = Alignment.CenterVertically) {
            if (onPicture?.cover == true) {
                Cover(song.coverArt, Modifier.padding(end = 12.dp).size(56.dp), size = 160, corner = 6.dp)
            }
            Column(Modifier.weight(1f)) {
                Text(
                    song.title,
                    style = MaterialTheme.typography.titleLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.clickable(enabled = song.albumId != null) { song.albumId?.let { nav.navigate(Routes.album(it)) } },
                )
                Text(
                    listOfNotNull(song.artist, song.album).filter { it.isNotEmpty() }.joinToString(" · "),
                    style = MaterialTheme.typography.bodyLarge,
                    color = dim(),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.clickable(enabled = song.artistId != null) { song.artistId?.let { nav.navigate(Routes.artist(it)) } },
                )
            }
            IconButton(onClick = {
                val new = !starred
                scope.launch {
                    runCatching { Graph.core.setStarred(ItemKind.SONG, song.id, new).also { Graph.pages.stale() } }
                        .onSuccess {
                            starred = new
                            FavoriteDownloads.syncSoon(context.applicationContext)
                        }
                        .onFailure { context.toast(it) }
                }
            }) {
                Icon(
                    if (starred) Icons.Default.Favorite else Icons.Default.FavoriteBorder,
                    stringResource(if (starred) R.string.unstar else R.string.star),
                    tint = if (starred) MaterialTheme.colorScheme.primary else dim(),
                )
            }
        }
        Slider(
            modifier = buttons,
            value = dragging ?: position.toFloat().coerceIn(0f, duration.toFloat().coerceAtLeast(0f)),
            onValueChange = { dragging = it },
            onValueChangeFinished = {
                dragging?.let { Graph.player.seek(it.toDouble()) }
                dragging = null
            },
            valueRange = 0f..duration.toFloat().coerceAtLeast(1f),
        )
        Row(buttons.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(formatTime(dragging?.toDouble() ?: position), style = MaterialTheme.typography.bodySmall)
            Box(Modifier.weight(1f))
            SpeedChip()
            SleepChip()
            Box(Modifier.weight(1f))
            Text(formatTime(duration), style = MaterialTheme.typography.bodySmall)
        }
        Row(buttons.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { Graph.player.command(PlayerCommand.Shuffle) }) {
                Icon(Icons.Default.Shuffle, stringResource(R.string.shuffle))
            }
            IconButton(onClick = { Graph.player.previous() }, Modifier.size(56.dp)) {
                Icon(Icons.Default.SkipPrevious, stringResource(R.string.previous), Modifier.size(36.dp))
            }
            val playing = st?.state == PlayState.PLAYING || st?.state == PlayState.BUFFERING
            FilledIconButton(
                onClick = { Graph.player.togglePause() },
                Modifier.size(72.dp),
                colors = IconButtonDefaults.filledIconButtonColors(
                    containerColor = MaterialTheme.colorScheme.onSurface,
                    contentColor = MaterialTheme.colorScheme.surface,
                ),
            ) {
                Icon(
                    if (playing) Icons.Default.Pause else Icons.Default.PlayArrow,
                    stringResource(if (playing) R.string.pause else R.string.play),
                    Modifier.size(40.dp),
                )
            }
            IconButton(onClick = { Graph.player.next() }, Modifier.size(56.dp)) {
                Icon(Icons.Default.SkipNext, stringResource(R.string.next), Modifier.size(36.dp))
            }
            val repeat = st?.repeat ?: Repeat.OFF
            IconButton(
                onClick = {
                    val next = when (repeat) {
                        Repeat.OFF -> Repeat.ALL
                        Repeat.ALL -> Repeat.ONE
                        Repeat.ONE -> Repeat.OFF
                    }
                    Graph.player.command(PlayerCommand.SetRepeat(next))
                },
                colors = if (repeat != Repeat.OFF) IconButtonDefaults.iconButtonColors(contentColor = MaterialTheme.colorScheme.primary) else IconButtonDefaults.iconButtonColors(),
            ) {
                Icon(
                    if (repeat == Repeat.ONE) Icons.Default.RepeatOne else Icons.Default.Repeat,
                    stringResource(
                        when (repeat) {
                            Repeat.OFF -> R.string.repeat_off
                            Repeat.ALL -> R.string.repeat_all
                            Repeat.ONE -> R.string.repeat_one
                        },
                    ),
                )
            }
        }
    }
}

/** The song's lyrics, the line that is sung in the middle; a line seeks to it. Also the TV player's. */
@Composable
internal fun LyricsPane(song: Song) {
    // The position between the player's updates, so that lines change on time.
    val ms by produceState(0L, song.id) {
        while (true) {
            value = (Graph.player.positionNow() * 1000).toLong()
            delay(100)
        }
    }
    val lyrics by produceState<Result<Lyrics?>?>(null, song.id) { value = runCatching { Graph.core.lyrics(song) } }
    val l = lyrics?.getOrNull()
    when {
        lyrics == null -> Box(Modifier.fillMaxSize())
        l == null || l.lines.isEmpty() -> Empty(stringResource(R.string.no_lyrics))
        else -> {
            val list = rememberLazyListState()
            val starts = remember(l) { l.lines.map { it.startMs } }
            val current = if (l.synced) currentLyricsLine(starts, ms) else -1
            // The sung line stays a third down the screen.
            LaunchedEffect(current) {
                if (current >= 0) list.animateScrollToItem(current, -list.layoutInfo.viewportSize.height / 3)
            }
            LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = androidx.compose.foundation.layout.PaddingValues(24.dp)) {
                itemsIndexed(l.lines) { i, line ->
                    val active = i == current
                    Text(
                        line.text.ifBlank { "♪" },
                        Modifier.fillMaxWidth().padding(vertical = 6.dp).clickable(enabled = line.startMs != null) {
                            line.startMs?.let { Graph.player.seek(it / 1000.0) }
                        },
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
                        color = when {
                            active || !l.synced -> MaterialTheme.colorScheme.onSurface
                            else -> MaterialTheme.colorScheme.onSurfaceVariant
                        },
                        textAlign = TextAlign.Center,
                    )
                }
            }
        }
    }
}

/** The queue: a row plays, its handle moves it. Also the TV player's. */
@Composable
internal fun QueuePane() {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val queue by Graph.player.queue.collectAsState()
    val st by Graph.player.state.collectAsState()
    var saving by remember { mutableStateOf(false) }
    val list = rememberLazyListState()
    LaunchedEffect(Unit) { st?.index?.toInt()?.let { if (it > 1) list.scrollToItem(it - 1) } }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(
                stringResource(R.string.queue_count, queue.size),
                Modifier.weight(1f).padding(start = 8.dp),
                style = MaterialTheme.typography.titleSmall,
            )
            IconButton(enabled = queue.isNotEmpty(), onClick = { saving = true }) { Icon(Icons.Default.Save, stringResource(R.string.save_as_playlist)) }
            IconButton(enabled = queue.isNotEmpty(), onClick = { Graph.player.command(PlayerCommand.Clear) }) {
                Icon(Icons.Default.ClearAll, stringResource(R.string.clear_queue))
            }
        }
        if (queue.isEmpty()) {
            Empty(stringResource(R.string.queue_empty))
            return@Column
        }
        val reorder = rememberReorder(queue.size, list) { from, to -> Graph.player.command(PlayerCommand.Move(from.toUInt(), to.toUInt())) }
        FastScroll(list) {
            LazyColumn(Modifier.fillMaxSize(), state = list) {
                itemsIndexed(queue, key = { _, q -> q.uid.toLong() }) { i, q ->
                    val current = st?.index?.toInt() == i
                    val moveUp = stringResource(R.string.move_up)
                    val moveDown = stringResource(R.string.move_down)
                    ListItem(
                        modifier = Modifier.reorderRow(reorder, i)
                            .semantics {
                                customActions = listOfNotNull(
                                    CustomAccessibilityAction(moveUp) {
                                        Graph.player.command(PlayerCommand.Move(i.toUInt(), (i - 1).toUInt()))
                                        true
                                    }.takeIf { i > 0 },
                                    CustomAccessibilityAction(moveDown) {
                                        Graph.player.command(PlayerCommand.Move(i.toUInt(), (i + 1).toUInt()))
                                        true
                                    }.takeIf { i < queue.size - 1 },
                                )
                            }
                            .buttonsInside()
                            .clickable { Graph.player.command(PlayerCommand.PlayIndex(i.toUInt())) },
                        colors = if (current) ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.secondaryContainer) else ListItemDefaults.colors(),
                        leadingContent = { Cover(q.song.coverArt, Modifier.size(40.dp), size = 96, corner = 4.dp) },
                        headlineContent = {
                            Text(q.song.title, maxLines = 1, overflow = TextOverflow.Ellipsis, fontWeight = if (current) FontWeight.Bold else null)
                        },
                        supportingContent = { Text(q.song.artist, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        trailingContent = {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                IconButton(onClick = { Graph.player.command(PlayerCommand.Remove(i.toUInt())) }) {
                                    Icon(Icons.Default.Close, stringResource(R.string.remove))
                                }
                                DragHandle(reorder, q.uid, Modifier.testTag("drag-$i")) { queue.indexOfFirst { it.uid == q.uid } }
                            }
                        },
                    )
                }
            }
        }
    }
    if (saving) {
        TextInputDialog(stringResource(R.string.save_as_playlist), label = stringResource(R.string.name), onDismiss = { saving = false }) { name ->
            saving = false
            scope.launch {
                runCatching { Graph.core.saveQueueAsPlaylist(name, null).also { Graph.pages.stale() } }
                    .onSuccess { context.toast(R.string.playlist_saved, name) }
                    .onFailure { context.toast(it) }
            }
        }
    }
}

/** The speed beside the time while it is not 1×; it opens the [SpeedDialog]. */
@Composable
private fun SpeedChip() {
    val speed by Graph.speed.speed.collectAsState()
    var open by remember { mutableStateOf(false) }
    if (speed == 1f) return
    TextButton(onClick = { open = true }) { Text(speedLabel(speed), color = MaterialTheme.colorScheme.primary) }
    if (open) SpeedDialog { open = false }
}

@Composable
private fun SpeedDialog(onDismiss: () -> Unit) {
    val speed by Graph.speed.speed.collectAsState()
    val spoken by Graph.speed.spoken.collectAsState()
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(if (spoken) R.string.speed_spoken else R.string.speed_music)) },
        text = {
            Column {
                speeds().forEach { s ->
                    Row(
                        Modifier.fillMaxWidth().clickable {
                            Graph.speed.set(s)
                            onDismiss()
                        }.padding(vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(selected = s == speed, onClick = null)
                        Text(speedLabel(s), Modifier.padding(start = 12.dp))
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

private val sleepMinutes = listOf(5, 10, 15, 30, 45, 60, 90)

/** The sleep timer beside the time while it runs, with what is left; it opens the [SleepDialog]. */
@Composable
private fun SleepChip() {
    val mode by Graph.sleep.mode.collectAsState()
    var open by remember { mutableStateOf(false) }
    val left by produceState<Long?>(null, mode) {
        while (true) {
            value = Graph.sleep.remaining()
            delay(1000)
        }
    }
    if (mode == SleepMode.Off) return
    TextButton(onClick = { open = true }) {
        Icon(Icons.Default.Bedtime, stringResource(R.string.sleep_timer), Modifier.size(18.dp), tint = MaterialTheme.colorScheme.primary)
        when {
            mode == SleepMode.EndOfSong -> Text(stringResource(R.string.sleep_end_of_song_short), Modifier.padding(start = 4.dp))
            left != null -> Text(formatTime(left!! / 1000.0), Modifier.padding(start = 4.dp))
        }
    }
    if (open) SleepDialog { open = false }
}

@Composable
private fun SleepDialog(onDismiss: () -> Unit) {
    val mode by Graph.sleep.mode.collectAsState()
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.sleep_timer)) },
        text = {
            Column {
                @Composable
                fun option(label: String, onClick: () -> Unit) = Text(
                    label,
                    Modifier.fillMaxWidth().clickable {
                        onClick()
                        onDismiss()
                    }.padding(vertical = 10.dp),
                )
                sleepMinutes.forEach { m -> option(stringResource(R.string.sleep_minutes, m)) { Graph.sleep.start(m) } }
                option(stringResource(R.string.sleep_end_of_song)) { Graph.sleep.endOfSong() }
                if (mode != SleepMode.Off) option(stringResource(R.string.sleep_off)) { Graph.sleep.cancel() }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}
