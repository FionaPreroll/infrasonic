// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import io.github.fionapreroll.infrasonic.ui.components.StepSlider
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.data.UiPrefs
import io.github.fionapreroll.infrasonic.ui.LocalNav
import io.github.fionapreroll.infrasonic.ui.LocalTv
import io.github.fionapreroll.infrasonic.ui.Routes
import io.github.fionapreroll.infrasonic.ui.Screen
import io.github.fionapreroll.infrasonic.ui.components.BLUETOOTH_PERMISSION
import io.github.fionapreroll.infrasonic.ui.components.ConfirmDialog
import io.github.fionapreroll.infrasonic.ui.components.SectionTitle
import io.github.fionapreroll.infrasonic.ui.components.mayReadBluetooth
import io.github.fionapreroll.infrasonic.visualizer.BundleState
import io.github.fionapreroll.infrasonic.visualizer.MAX_DELAY_MS
import io.github.fionapreroll.infrasonic.visualizer.Presets
import io.github.fionapreroll.infrasonic.visualizer.AUTO
import io.github.fionapreroll.infrasonic.visualizer.frameRates
import io.github.fionapreroll.infrasonic.visualizer.visualizerDelay
import io.github.fionapreroll.infrasonic.visualizer.withVisualizerDelay
import kotlin.math.roundToInt

/** Settings › Visualizer: a live preview at the top, then display, the full-screen controls, changing, collections. */
@Composable
fun VisualizerSettingsScreen() {
    val prefs = Graph.prefs
    // The preview shows the controls at rest or touched, as the slider moved last asks.
    val preview = remember { Awake() }
    Screen(stringResource(R.string.visualizer)) {
        Column(Modifier.verticalScroll(rememberScrollState())) {
            Preview(preview)

            SectionTitle(stringResource(R.string.visualizer_display))
            val openings = listOf(
                R.string.visualizer_open_last,
                R.string.visualizer_open_cover,
                R.string.visualizer_open_in_cover,
                R.string.visualizer_open_large,
                R.string.visualizer_open_full,
            )
            val onOpen by prefs.visualizerOnOpen.flow.collectAsState()
            Choice(stringResource(R.string.visualizer_on_open), openings.indices.toList(), onOpen, { stringResource(openings[it]) }) {
                prefs.visualizerOnOpen.value = it
            }
            PrefToggle(prefs.visualizerLandscapeFull, R.string.visualizer_landscape)
            PrefToggle(prefs.visualizerKeepOn, R.string.visualizer_keep_on, R.string.visualizer_keep_on_hint)
            PrefToggle(prefs.visualizerSecondScreen, R.string.visualizer_second_screen, R.string.visualizer_second_screen_hint)
            if (!LocalTv.current) PrefToggle(prefs.tvVisualizer, R.string.visualizer_on_tv, R.string.visualizer_on_tv_hint)
            // TVs have no live wallpapers.
            if (!LocalTv.current) {
                val nav = LocalNav.current
                ListItem(
                    modifier = Modifier.clickable { nav.navigate(Routes.WALLPAPER_SETTINGS) },
                    headlineContent = { Text(stringResource(R.string.wallpaper)) },
                    supportingContent = { Text(stringResource(R.string.wallpaper_entry_hint)) },
                )
            }
            val titles = listOf(R.string.off, R.string.visualizer_screen_title_start, R.string.visualizer_screen_title_always)
            val screenTitle by prefs.visualizerScreenTitle.flow.collectAsState()
            Choice(
                stringResource(R.string.visualizer_screen_title),
                titles.indices.toList(),
                screenTitle,
                { stringResource(titles[it]) },
                hint = stringResource(R.string.visualizer_screen_title_hint),
            ) { prefs.visualizerScreenTitle.value = it }

            HorizontalDivider()
            SectionTitle(stringResource(R.string.visualizer_controls))
            PrefSlider(prefs.visualizerRest, R.string.visualizer_rest, 0..100, 5, { percent(it) }, R.string.visualizer_rest_hint) {
                preview.rest()
            }
            PrefSlider(prefs.visualizerTouch, R.string.visualizer_touch, 30..100, 5, { percent(it) }) { preview.wake() }
            PrefSlider(prefs.visualizerTitle, R.string.visualizer_title, 0..100, 5, { percent(it) }) { preview.wake() }
            PrefSlider(prefs.visualizerShade, R.string.visualizer_shade, 0..80, 5, { percent(it) }) { preview.wake() }
            PrefSlider(prefs.visualizerTimeout, R.string.visualizer_timeout, 1..10, 1, { stringResource(R.string.seconds_value, it.toString()) }) {
                preview.wake()
            }
            PrefToggle(prefs.visualizerFirstTouchShows, R.string.visualizer_first_touch, R.string.visualizer_first_touch_hint)
            PrefToggle(prefs.visualizerCover, R.string.visualizer_cover, R.string.visualizer_cover_hint) { preview.wake() }
            PrefToggle(prefs.visualizerHideBars, R.string.visualizer_hide_bars, R.string.visualizer_hide_bars_hint)
            val batteries = listOf(R.string.visualizer_battery_off, R.string.visualizer_battery_low, R.string.visualizer_battery_always)
            val battery by prefs.visualizerBattery.flow.collectAsState()
            Choice(
                stringResource(R.string.visualizer_battery),
                batteries.indices.toList(),
                battery,
                { stringResource(batteries[it]) },
                hint = stringResource(R.string.visualizer_battery_hint),
            ) { prefs.visualizerBattery.value = it }
            BluetoothBatteryToggle()

            HorizontalDivider()
            SectionTitle(stringResource(R.string.visualizer_changing))
            val seconds by prefs.visualizerSeconds.flow.collectAsState()
            Choice(
                stringResource(R.string.visualizer_change),
                listOf(5, 10, 15, 30, 60, 120, 300, 0),
                seconds,
                { if (it == 0) stringResource(R.string.visualizer_by_hand) else stringResource(R.string.visualizer_every, it) },
            ) { prefs.visualizerSeconds.value = it }
            PrefSlider(prefs.visualizerBlend, R.string.visualizer_blend, 0..50, 5, { stringResource(R.string.seconds_value, "%.1f".format(it / 10f)) })
            PrefToggle(prefs.visualizerNewOnSong, R.string.visualizer_new_on_song)

            HorizontalDivider()
            SectionTitle(stringResource(R.string.visualizer_performance))
            PrefToggle(prefs.visualizerSaver, R.string.visualizer_saver, R.string.visualizer_saver_hint)
            PrefToggle(prefs.visualizerHd, R.string.visualizer_hd, R.string.visualizer_hd_hint)
            val fps by prefs.visualizerFps.flow.collectAsState()
            val display = LocalView.current.display
            val rates = remember(display) { frameRates(display?.supportedModes.orEmpty().map { it.refreshRate }) }
            Choice(
                stringResource(R.string.visualizer_fps),
                rates,
                fps,
                { if (it == AUTO) stringResource(R.string.visualizer_fps_auto) else stringResource(R.string.visualizer_fps_value, it) },
                hint = stringResource(R.string.visualizer_fps_auto_hint).takeIf { fps == AUTO },
            ) { prefs.visualizerFps.value = it }
            // A row of its own: a remote's ▲ ▼ pass by a small button at the left between two rows.
            if (fps == AUTO) {
                ListItem(
                    modifier = Modifier.clickable(onClick = Graph.core::visualizerRemeasure),
                    headlineContent = { Text(stringResource(R.string.visualizer_remeasure)) },
                )
            }
            PrefToggle(prefs.visualizerShowFps, R.string.visualizer_show_fps, R.string.visualizer_show_fps_hint)
            Delay()

            HorizontalDivider()
            Collections()
        }
    }
}

@Composable
internal fun percent(value: Int) = stringResource(R.string.percent, value)

/**
 * The full-screen visualizer in small: the picture, and the controls over it as the settings make them. A tap
 * touches it, like the real one.
 */
@Composable
private fun Preview(awake: Awake) {
    val st by Graph.player.state.collectAsState()
    val status = rememberVisualizer()
    val look = rememberOverlayLook()
    val hideBars by Graph.prefs.visualizerHideBars.flow.collectAsState()
    val window = LocalWindowInfo.current.containerSize
    val screen = with(LocalDensity.current) { DpSize(window.width.toDp(), window.height.toDp()) }
    awake.Timeout(Graph.prefs.visualizerTimeout.flow.collectAsState().value)
    Column(Modifier.fillMaxWidth().padding(16.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        BoxWithConstraints(
            Modifier.width(150.dp)
                .aspectRatio(window.width.toFloat() / window.height.coerceAtLeast(1))
                .clip(RoundedCornerShape(16.dp))
                .border(2.dp, MaterialTheme.colorScheme.outline, RoundedCornerShape(16.dp))
                .testTag("visualizer-preview"),
        ) {
            VisualizerSurfaceView(Modifier.fillMaxSize())
            val scale = maxWidth / screen.width
            Box(
                Modifier.requiredSize(screen).graphicsLayer {
                    scaleX = scale
                    scaleY = scale
                },
            ) {
                FullScreenControls(st?.current?.song, status, awake, rememberPresetActions(), look, look.controls(awake.on), false, hideBars) {}
            }
            // Only a look: a tap touches it as a whole.
            Box(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { awake.toggle() } })
        }
        Text(
            stringResource(R.string.visualizer_preview),
            Modifier.padding(top = 8.dp),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
internal fun PrefToggle(pref: UiPrefs.Pref<Boolean>, title: Int, hint: Int? = null, onChange: () -> Unit = {}) {
    val value by pref.flow.collectAsState()
    Toggle(stringResource(title), hint?.let { stringResource(it) }, value) {
        pref.value = it
        onChange()
    }
}

/** A setting on a slider from [range] in [step]s, its value [label]ed at the right; [onChange] while it moves. */
@Composable
internal fun PrefSlider(
    pref: UiPrefs.Pref<Int>,
    title: Int,
    range: IntRange,
    step: Int,
    label: @Composable (Int) -> String,
    hint: Int? = null,
    onChange: () -> Unit = {},
) {
    val value by pref.flow.collectAsState()
    SliderRow(stringResource(title), hint?.let { stringResource(it) }, value, range, step, label) {
        pref.value = it
        onChange()
    }
}

@Composable
private fun SliderRow(
    title: String,
    hint: String?,
    value: Int,
    range: IntRange,
    step: Int,
    label: @Composable (Int) -> String,
    onValue: (Int) -> Unit,
) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.bodyLarge)
                hint?.let {
                    Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            Text(label(value), Modifier.padding(start = 8.dp), style = MaterialTheme.typography.bodyMedium)
        }
        StepSlider(
            value.toFloat(),
            { onValue(((it / step).roundToInt() * step).coerceIn(range)) },
            step.toFloat(),
            valueRange = range.first.toFloat()..range.last.toFloat(),
            steps = (range.last - range.first) / step - 1,
        )
    }
}

/** How long the picture waits for the sound, set for the output that plays now; each output keeps its own. */
@Composable
private fun Delay() {
    val pref = Graph.prefs.visualizerDelays
    val saved by pref.flow.collectAsState()
    val device = Graph.equalizer.state.collectAsState().value.device
    SliderRow(
        stringResource(R.string.visualizer_delay, deviceLabel(device)),
        stringResource(R.string.visualizer_delay_hint),
        visualizerDelay(saved, device),
        0..MAX_DELAY_MS,
        10,
        { stringResource(R.string.milliseconds_value, it) },
    ) { pref.value = withVisualizerDelay(saved, device, it) }
}

/** The Bluetooth device's battery; switching it on asks for the permission for nearby devices first. */
@Composable
private fun BluetoothBatteryToggle() {
    val context = LocalContext.current
    val pref = Graph.prefs.visualizerBluetoothBattery
    val on by pref.flow.collectAsState()
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { pref.value = it }
    Toggle(stringResource(R.string.visualizer_bluetooth_battery), stringResource(R.string.visualizer_bluetooth_battery_hint), on) {
        if (it && !context.mayReadBluetooth()) BLUETOOTH_PERMISSION?.let(ask::launch) else pref.value = it
    }
}

/** The preset collections: the full collection on request, and whether to look for newer ones. */
@Composable
private fun Collections() {
    val context = LocalContext.current.applicationContext
    val prefs = Graph.prefs
    val installed by Presets.installed.collectAsState()
    val count by Presets.count.collectAsState()
    val state by Presets.state.collectAsState()
    val updates by prefs.visualizerUpdates.flow.collectAsState()
    var removing by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { Presets.prepare(context) }
    SectionTitle(stringResource(R.string.visualizer_collections))
    ListItem(
        headlineContent = { Text(stringResource(R.string.visualizer_presets)) },
        supportingContent = {
            Text(
                if (installed > 0) {
                    stringResource(R.string.visualizer_full, pluralStringResource(R.plurals.visualizer_presets_count, count, count))
                } else {
                    pluralStringResource(R.plurals.visualizer_starters, count, count)
                },
            )
        },
    )
    if (installed == 0) {
        ListItem(
            modifier = Modifier.clickable(enabled = state == BundleState.Idle || state == BundleState.Failed) {
                Presets.check(context, manual = true)
            },
            headlineContent = { Text(stringResource(R.string.visualizer_download)) },
            supportingContent = { Text(stringResource(R.string.visualizer_download_hint)) },
        )
    } else {
        ListItem(
            modifier = Modifier.clickable { removing = true },
            headlineContent = { Text(stringResource(R.string.visualizer_remove)) },
        )
    }
    PrefToggle(prefs.visualizerScenesInAll, R.string.visualizer_scenes_in_all, R.string.visualizer_scenes_in_all_hint)
    val nav = LocalNav.current
    ListItem(
        modifier = Modifier.clickable { nav.navigate(Routes.PRESET_BROWSER) },
        headlineContent = { Text(stringResource(R.string.visualizer_manage_button)) },
    )
    Toggle(stringResource(R.string.visualizer_updates), stringResource(R.string.visualizer_updates_hint), updates) {
        prefs.visualizerUpdates.value = it
        if (it) Presets.check(context, manual = false)
    }
    if (removing) {
        ConfirmDialog(stringResource(R.string.visualizer_remove), { removing = false }) { Presets.remove(context) }
    }
}
