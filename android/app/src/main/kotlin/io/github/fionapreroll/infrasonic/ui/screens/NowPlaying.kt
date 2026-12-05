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
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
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
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material.icons.filled.BookmarkAdd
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
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.downloads.FavoriteDownloads
import io.github.fionapreroll.infrasonic.R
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
import io.github.fionapreroll.infrasonic.playback.SPEEDS
import io.github.fionapreroll.infrasonic.playback.SleepMode
import io.github.fionapreroll.infrasonic.playback.speedLabel
import io.github.fionapreroll.infrasonic.ui.currentLyricsLine
import io.github.fionapreroll.infrasonic.visualizer.WATERFALL
import kotlinx.coroutines.delay

private enum class Pane { Main, Lyrics, Queue }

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
    var pane by rememberSaveable { mutableStateOf(Pane.Main) }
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
    // Back leaves full screen, as in videos; otherwise it leaves the player, back to the queue or the album.
    BackHandler(full) { change(view.leaveFull()) }
    val awake = rememberAwake()
    val look = rememberOverlayLook()
    val firstTouch by prefs.visualizerFirstTouchShows.flow.collectAsState()
    val blocked = look.tapOnlyShows(awake.on, firstTouch)
    val controls by animateFloatAsState(look.controls(awake.on), tween(400), label = "controls")
    val hideBars by prefs.visualizerHideBars.flow.collectAsState()
    HideSystemBars(full && hideBars)
    LightStatusIcons(full || large)
    // On a second screen, that one changes it.
    FollowSongs(showing && !casting)
    // The visualizer opened while a TV plays: the TV shows it too.
    LaunchedEffect(showing, playingOnTv) {
        if (showing && playingOnTv != null) Graph.tv.showVisualizer()
    }

    // Where the cover is and where the controls start, for the visualizer below them.
    var screen by remember { mutableStateOf<LayoutCoordinates?>(null) }
    var cover by remember { mutableStateOf<Rect?>(null) }
    var top by remember { mutableFloatStateOf(0f) }
    fun Modifier.measured(set: (Rect) -> Unit) = onGloballyPositioned { c -> screen?.let { set(it.localBoundingBoxOf(c)) } }

    Box(Modifier.fillMaxSize().onGloballyPositioned { screen = it }) {
        if (showing) {
            KeepScreenOn()
            val status = rememberVisualizer()
            val density = LocalDensity.current
            val place = when {
                full -> Modifier.fillMaxSize()
                large && top > 0f -> Modifier.fillMaxWidth().height(with(density) { top.toDp() })
                !large && cover != null -> cover!!.let { r ->
                    Modifier.offset { IntOffset(r.left.roundToInt(), r.top.roundToInt()) }
                        .size(with(density) { DpSize(r.width.toDp(), r.height.toDp()) })
                }
                else -> Modifier.fillMaxSize()
            }
            val actions = rememberPresetActions()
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
                shade = if (large) 120.dp else 0.dp,
                brightness = if (full) rememberBrightness() else null,
            ) {
                VisualizerError(status.error, status.measuring)
                if (status.preset == WATERFALL && prefs.visualizerFallLabels.flow.collectAsState().value) {
                    // below the title bar (large) or the size button (full screen)
                    val bars = if (size == VisualizerSize.InCover) 0.dp else WindowInsets.safeDrawing.asPaddingValues().calculateTopPadding() + 64.dp
                    WaterfallLabels(bars + 4.dp)
                }
                PresetArrows(controls, blocked, awake)
                if (!full) {
                    VisualizerBar(
                        status,
                        size,
                        controls * look.title,
                        blocked,
                        awake,
                        actions,
                        onSize = { change(view.bigger()) }.takeIf { !casting },
                        Modifier.align(Alignment.BottomCenter).padding(12.dp),
                    )
                }
            }
            if (full) {
                FullScreenControls(item?.song, status, awake, actions, look, controls, blocked, hideBars) { change(view.leaveFull()) }
            }
            if (actions.sheet) PresetSheet(status, actions) { actions.sheet = false }
        }
        if (!full) {
            Column(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal)).navBarPadding()) {
                PlayerTopBar(over = large) {
                    PlayOnButton()
                    CastButton()
                    IconToggleButton(showing, { on ->
                        pane = Pane.Main
                        change(view.copy(visualizer = on).turned(landscape, auto))
                    }) {
                        Icon(Icons.Default.AutoAwesome, stringResource(R.string.visualizer))
                    }
                    EqualizerButton(eqOpen && pane == Pane.Main) { on ->
                        eqOpen = on
                        if (on) pane = Pane.Main
                    }
                    IconToggleButton(pane == Pane.Lyrics, { pane = if (it) Pane.Lyrics else Pane.Main }) {
                        Icon(Icons.Default.Lyrics, stringResource(R.string.lyrics))
                    }
                    IconToggleButton(pane == Pane.Queue, { pane = if (it) Pane.Queue else Pane.Main }) {
                        Icon(Icons.AutoMirrored.Filled.QueueMusic, stringResource(R.string.queue_short))
                    }
                }
                Box(Modifier.weight(1f).fillMaxWidth().measured { top = it.bottom }) {
                    when {
                        pane == Pane.Queue -> QueuePane()
                        pane == Pane.Lyrics && item != null -> LyricsPane(item.song)
                        showing && size == VisualizerSize.Large -> {}
                        item == null && !showing -> Empty(stringResource(R.string.nothing_playing))
                        else -> Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
                            val square = Modifier.widthIn(max = 480.dp).fillMaxWidth().aspectRatio(1f)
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
                if (item != null) Controls(item.song)
            }
        }
    }
}

private val COVER_CORNER = 12.dp

/** The title bar of the player, over the picture of the large visualizer ([over]). */
@Composable
private fun PlayerTopBar(over: Boolean, actions: @Composable RowScope.() -> Unit) {
    val nav = LocalNav.current
    TopAppBar(
        title = { Text(stringResource(R.string.now_playing), maxLines = 1, overflow = TextOverflow.Ellipsis) },
        navigationIcon = {
            IconButton(onClick = { nav.popBackStack() }) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, stringResource(R.string.back))
            }
        },
        actions = actions,
        windowInsets = WindowInsets.safeDrawing.only(WindowInsetsSides.Top),
        colors = if (over) {
            TopAppBarDefaults.topAppBarColors(
                containerColor = Color.Transparent,
                titleContentColor = Color.White,
                navigationIconContentColor = Color.White,
                actionIconContentColor = Color.White,
            )
        } else {
            TopAppBarDefaults.topAppBarColors()
        },
    )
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
                    song.artist,
                    style = MaterialTheme.typography.bodyLarge,
                    color = dim(),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.clickable(enabled = song.artistId != null) { song.artistId?.let { nav.navigate(Routes.artist(it)) } },
                )
            }
            IconButton(onClick = {
                val pos = Graph.player.positionNow()
                scope.launch {
                    runCatching { Graph.core.createBookmark(song.id, (pos * 1000).toULong(), null).also { Graph.pages.stale() } }
                        .onSuccess { context.toast(R.string.bookmark_saved, formatTime(pos)) }
                        .onFailure { context.toast(it) }
                }
            }) { Icon(Icons.Default.BookmarkAdd, stringResource(R.string.add_bookmark)) }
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
            SpeedButton()
            SleepButton()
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
            FilledIconButton(onClick = { Graph.player.togglePause() }, Modifier.size(72.dp)) {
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

@Composable
private fun SpeedButton() {
    val speed by Graph.speed.speed.collectAsState()
    val spoken by Graph.speed.spoken.collectAsState()
    var open by remember { mutableStateOf(false) }
    TextButton(onClick = { open = true }) {
        Text(
            speedLabel(speed),
            color = if (speed != 1f) MaterialTheme.colorScheme.primary else dim(),
        )
    }
    if (open) {
        AlertDialog(
            onDismissRequest = { open = false },
            title = { Text(stringResource(if (spoken) R.string.speed_spoken else R.string.speed_music)) },
            text = {
                Column {
                    SPEEDS.forEach { s ->
                        Row(
                            Modifier.fillMaxWidth().clickable {
                                Graph.speed.set(s)
                                open = false
                            }.padding(vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(selected = s == speed, onClick = null)
                            Text(speedLabel(s), Modifier.padding(start = 12.dp))
                        }
                    }
                }
            },
            confirmButton = { TextButton(onClick = { open = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

private val sleepMinutes = listOf(5, 10, 15, 30, 45, 60, 90)

@Composable
private fun SleepButton() {
    val mode by Graph.sleep.mode.collectAsState()
    var open by remember { mutableStateOf(false) }
    val left by produceState<Long?>(null, mode) {
        while (true) {
            value = Graph.sleep.remaining()
            delay(1000)
        }
    }
    val active = mode != SleepMode.Off
    TextButton(onClick = { open = true }) {
        Icon(
            Icons.Default.Bedtime,
            stringResource(R.string.sleep_timer),
            Modifier.size(18.dp),
            tint = if (active) MaterialTheme.colorScheme.primary else dim(),
        )
        when {
            mode == SleepMode.EndOfSong -> Text(stringResource(R.string.sleep_end_of_song_short), Modifier.padding(start = 4.dp))
            left != null -> Text(formatTime(left!! / 1000.0), Modifier.padding(start = 4.dp))
        }
    }
    if (open) {
        AlertDialog(
            onDismissRequest = { open = false },
            title = { Text(stringResource(R.string.sleep_timer)) },
            text = {
                Column {
                    @Composable
                    fun option(label: String, onClick: () -> Unit) = Text(
                        label,
                        Modifier.fillMaxWidth().clickable {
                            onClick()
                            open = false
                        }.padding(vertical = 10.dp),
                    )
                    sleepMinutes.forEach { m -> option(stringResource(R.string.sleep_minutes, m)) { Graph.sleep.start(m) } }
                    option(stringResource(R.string.sleep_end_of_song)) { Graph.sleep.endOfSong() }
                    if (active) option(stringResource(R.string.sleep_off)) { Graph.sleep.cancel() }
                }
            },
            confirmButton = { TextButton(onClick = { open = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}
