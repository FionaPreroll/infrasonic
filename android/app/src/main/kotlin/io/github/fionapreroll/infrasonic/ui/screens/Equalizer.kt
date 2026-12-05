// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.BluetoothAudio
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Headphones
import androidx.compose.material.icons.filled.RestartAlt
import androidx.compose.material.icons.filled.Save
import androidx.compose.material.icons.filled.Speaker
import androidx.compose.material.icons.filled.Tv
import androidx.compose.material.icons.filled.Usb
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Tune
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import io.github.fionapreroll.infrasonic.ui.components.Sheet
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.foundation.clickable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.PlayState
import io.github.fionapreroll.infrasonic.core.SpectrumLevels
import io.github.fionapreroll.infrasonic.core.SpectrumSpeed
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.playback.EqPreset
import io.github.fionapreroll.infrasonic.playback.EqControl
import io.github.fionapreroll.infrasonic.playback.EqState
import io.github.fionapreroll.infrasonic.playback.FLAT
import io.github.fionapreroll.infrasonic.playback.OutputDevice
import io.github.fionapreroll.infrasonic.playback.OutputKind
import io.github.fionapreroll.infrasonic.playback.Tone
import io.github.fionapreroll.infrasonic.ui.LocalTv
import io.github.fionapreroll.infrasonic.ui.Screen
import io.github.fionapreroll.infrasonic.ui.components.ConfirmDialog
import io.github.fionapreroll.infrasonic.ui.components.EQ_BAND_LABELS
import io.github.fionapreroll.infrasonic.ui.components.EqGraph
import io.github.fionapreroll.infrasonic.ui.components.EqKnob
import io.github.fionapreroll.infrasonic.ui.components.EqSlider
import io.github.fionapreroll.infrasonic.ui.components.GraphSpectrum
import io.github.fionapreroll.infrasonic.ui.components.SPECTRUM_BANDS
import io.github.fionapreroll.infrasonic.ui.components.TextInputDialog
import io.github.fionapreroll.infrasonic.ui.components.dbText
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
fun presetName(p: EqPreset): String = if (!p.builtIn) {
    p.name
} else {
    stringResource(
        when (p.id) {
            FLAT -> R.string.eq_flat
            "bass" -> R.string.eq_bass
            "less_bass" -> R.string.eq_less_bass
            "treble" -> R.string.eq_treble
            "loudness" -> R.string.eq_loudness
            "vocal" -> R.string.eq_vocal
            "speech" -> R.string.eq_speech
            "rock" -> R.string.eq_rock
            "pop" -> R.string.eq_pop
            "jazz" -> R.string.eq_jazz
            "classical" -> R.string.eq_classical
            "electronic" -> R.string.eq_electronic
            "acoustic" -> R.string.eq_acoustic
            else -> R.string.eq_custom
        },
    )
}

@Composable
fun deviceLabel(d: OutputDevice): String = when (d.kind) {
    OutputKind.Speaker -> stringResource(R.string.eq_device_speaker)
    OutputKind.Wired -> stringResource(R.string.eq_device_wired)
    OutputKind.Hdmi -> stringResource(R.string.eq_device_hdmi)
    else -> d.name.ifEmpty { stringResource(R.string.eq_device_other) }
}

private fun deviceIcon(d: OutputDevice): ImageVector = when (d.kind) {
    OutputKind.Speaker -> Icons.Default.Speaker
    OutputKind.Wired -> Icons.Default.Headphones
    OutputKind.Usb -> Icons.Default.Usb
    OutputKind.Bluetooth -> Icons.Default.BluetoothAudio
    OutputKind.Hdmi, OutputKind.Screen -> Icons.Default.Tv
    OutputKind.Other -> Icons.Default.Speaker
}


@Composable
private fun toneLabel(t: Tone): String = stringResource(
    when (t) {
        Tone.Bass -> R.string.eq_tone_bass
        Tone.Mid -> R.string.eq_tone_mid
        Tone.Treble -> R.string.eq_tone_treble
    },
)

/** A rounded panel of the equalizer screen, with an optional title and an [action] beside it. */
@Composable
private fun Panel(title: String?, action: (@Composable () -> Unit)? = null, content: @Composable ColumnScope.() -> Unit) {
    Surface(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp),
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.surfaceContainerLow,
    ) {
        Column(Modifier.padding(vertical = 12.dp)) {
            if (title != null) {
                Row(Modifier.padding(start = 20.dp, end = 16.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        title,
                        Modifier.weight(1f),
                        style = MaterialTheme.typography.titleSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    action?.invoke()
                }
            }
            content()
        }
    }
}

/**
 * The equalizer's panels one below the other; on a TV, which is wide and low, the [left] ones (switches, curve, tone)
 * beside the [right] ones (the bands), each column scrolling on its own.
 */
@Composable
private fun EqColumns(left: @Composable ColumnScope.() -> Unit, right: @Composable ColumnScope.() -> Unit) {
    if (LocalTv.current) {
        Row(Modifier.fillMaxSize()) {
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(vertical = 6.dp), content = left)
            Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(vertical = 6.dp), content = right)
        }
    } else {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(vertical = 6.dp)) {
            left()
            right()
        }
    }
}

/** The tone knobs' size where there is room for it. */
private val KNOB_SIZE = 88.dp

private val SPECTRUM_SPEEDS = listOf(SpectrumSpeed.FAST, SpectrumSpeed.MEDIUM, SpectrumSpeed.SLOW)

/**
 * The spectrum of what plays, read once a frame while [on]; null before the first reading. The
 * core stops listening when [on] turns false or the screen goes.
 */
@Composable
private fun rememberSpectrum(on: Boolean, speed: SpectrumSpeed): SpectrumLevels? {
    var levels by remember { mutableStateOf<SpectrumLevels?>(null) }
    LaunchedEffect(on, speed) {
        if (!on) return@LaunchedEffect
        try {
            while (true) {
                withFrameNanos {}
                levels = withContext(Dispatchers.Default) { Graph.core.spectrum(SPECTRUM_BANDS.toUInt(), speed) }
            }
        } finally {
            Graph.core.spectrumStop()
        }
    }
    return levels
}

/** The spectrum's options: shown or not, also before the equalizer, smoothing, peaks. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SpectrumSheet(onDismiss: () -> Unit) {
    val prefs = Graph.prefs
    val show by prefs.eqSpectrum.flow.collectAsState()
    val before by prefs.eqSpectrumBefore.flow.collectAsState()
    val speed by prefs.eqSpectrumSpeed.flow.collectAsState()
    val peaks by prefs.eqSpectrumPeaks.flow.collectAsState()
    val itemColors = ListItemDefaults.colors(containerColor = Color.Transparent)
    Sheet(onDismiss) {
        Column(Modifier.padding(bottom = 24.dp)) {
            ListItem(
                modifier = Modifier.clickable { prefs.eqSpectrum.value = !show },
                colors = itemColors,
                headlineContent = { Text(stringResource(R.string.eq_spectrum_show)) },
                supportingContent = { Text(stringResource(R.string.eq_spectrum_show_hint)) },
                trailingContent = { Switch(show, { prefs.eqSpectrum.value = it }) },
            )
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
                listOf(R.string.eq_spectrum_after to false, R.string.eq_spectrum_both to true).forEachIndexed { i, (label, value) ->
                    SegmentedButton(
                        selected = before == value,
                        onClick = { prefs.eqSpectrumBefore.value = value },
                        shape = SegmentedButtonDefaults.itemShape(i, 2),
                        enabled = show,
                    ) { Text(stringResource(label)) }
                }
            }
            Text(
                stringResource(R.string.eq_spectrum_speed),
                Modifier.padding(start = 20.dp, end = 20.dp, top = 12.dp),
                style = MaterialTheme.typography.titleSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
                listOf(R.string.eq_spectrum_fast, R.string.eq_spectrum_medium, R.string.eq_spectrum_slow).forEachIndexed { i, label ->
                    SegmentedButton(
                        selected = speed == i,
                        onClick = { prefs.eqSpectrumSpeed.value = i },
                        shape = SegmentedButtonDefaults.itemShape(i, 3),
                        enabled = show,
                    ) { Text(stringResource(label)) }
                }
            }
            ListItem(
                modifier = Modifier.clickable(enabled = show) { prefs.eqSpectrumPeaks.value = !peaks },
                colors = itemColors,
                headlineContent = { Text(stringResource(R.string.eq_spectrum_peaks)) },
                trailingContent = { Switch(peaks, { prefs.eqSpectrumPeaks.value = it }, enabled = show) },
            )
        }
    }
}

/** The equalizer the screens change: the TV's while the phone plays on one that reports it, else this device's. */
@Composable
fun rememberEqControl(): EqControl = Graph.tv.equalizer.collectAsState().value ?: Graph.equalizer

/** For whom the equalizer's settings are: this output, all outputs, or those of the TV. */
@Composable
private fun eqTarget(st: EqState, tv: String?): String = when {
    tv != null && st.perDevice -> stringResource(R.string.eq_on_tv, tv, deviceLabel(st.device))
    tv != null -> stringResource(R.string.eq_on_tv_all, tv)
    st.perDevice -> stringResource(R.string.eq_for_device, deviceLabel(st.device))
    else -> stringResource(R.string.eq_for_all)
}

/** The presets in a row, the selected one (or "Custom", which saves the bands with [onCustom]) scrolled into view. */
@Composable
private fun PresetChips(st: EqState, eq: EqControl, onCustom: () -> Unit, modifier: Modifier = Modifier) {
    val cur = st.current
    val chips = remember(st.presets, cur.preset) { (if (cur.preset == null) listOf(null) else emptyList()) + st.presets }
    val row = rememberLazyListState()
    LaunchedEffect(Unit) {
        val i = chips.indexOfFirst { it?.id == cur.preset }
        if (i > 0) row.scrollToItem(i, -48)
    }
    LazyRow(
        modifier.fillMaxWidth(),
        state = row,
        contentPadding = PaddingValues(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(chips, key = { it?.id ?: "" }) { p ->
            if (p == null) {
                FilterChip(selected = cur.enabled, onClick = onCustom, label = { Text(stringResource(R.string.eq_custom)) })
            } else {
                FilterChip(
                    selected = cur.enabled && p.id == cur.preset,
                    onClick = { eq.selectPreset(p.id) },
                    label = { Text(presetName(p)) },
                )
            }
        }
    }
}

/**
 * The equalizer over the player's cover or visualizer, for a quick change: on and off, the curve to drag and the
 * presets; [onOpenPage] opens the whole page.
 */
@Composable
fun EqOverlay(onOpenPage: () -> Unit, onClose: () -> Unit, modifier: Modifier = Modifier) {
    val eq = rememberEqControl()
    val st by eq.state.collectAsState()
    val cur = st.current
    var active by remember { mutableStateOf<Int?>(null) }
    var saving by remember { mutableStateOf(false) }
    Surface(
        modifier.testTag("eq-overlay"),
        shape = RoundedCornerShape(24.dp),
        color = MaterialTheme.colorScheme.surfaceContainerLow.copy(alpha = 0.94f),
        tonalElevation = 2.dp,
        shadowElevation = 6.dp,
    ) {
        Column(Modifier.padding(vertical = 8.dp)) {
            Row(Modifier.padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Switch(cur.enabled, { eq.setEnabled(it) })
                Column(Modifier.weight(1f).padding(start = 12.dp)) {
                    Text(stringResource(R.string.equalizer), style = MaterialTheme.typography.titleSmall)
                    Text(
                        eqTarget(st, eq.tv),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                IconButton(onClick = onOpenPage) { Icon(Icons.Default.Tune, stringResource(R.string.eq_open_page)) }
                IconButton(onClick = onClose) { Icon(Icons.Default.Close, stringResource(R.string.eq_close)) }
            }
            EqGraph(
                gains = cur.levels.gains,
                enabled = cur.enabled,
                active = active,
                highlight = null,
                onActive = { active = it },
                onGain = { band, v -> eq.setGain(band, v) },
                description = stringResource(R.string.eq_curve_description),
                modifier = Modifier.padding(horizontal = 8.dp).height(180.dp),
            )
            PresetChips(st, eq, onCustom = { saving = true }, Modifier.padding(top = 4.dp))
        }
    }
    if (saving) SaveDialog(eq, st.preset) { saving = false }
}

@Composable
private fun SaveDialog(eq: EqControl, preset: EqPreset?, onDone: () -> Unit) {
    TextInputDialog(
        stringResource(R.string.eq_save_preset),
        preset?.takeIf { !it.builtIn }?.name.orEmpty(),
        stringResource(R.string.name),
        onDismiss = onDone,
    ) {
        eq.savePreset(it)
        onDone()
    }
}

@Composable
fun EqualizerScreen(eq: EqControl = rememberEqControl()) {
    val st by eq.state.collectAsState()
    val cur = st.current
    val gains = cur.levels.gains
    var saving by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf<EqPreset?>(null) }
    // What is being set right now, so that the graph and the sliders show it together.
    var activeBand by remember { mutableStateOf<Int?>(null) }
    var activeTone by remember { mutableStateOf<Tone?>(null) }
    // Bands and level of the tone control being turned, when it started.
    var toneStart by remember { mutableStateOf<Pair<List<Float>, Float>?>(null) }
    val preset = st.preset
    val itemColors = ListItemDefaults.colors(containerColor = Color.Transparent)
    // The spectrum runs while it is shown, music plays and the screen is in front.
    val prefs = Graph.prefs
    val showSpectrum by prefs.eqSpectrum.flow.collectAsState()
    val spectrumBefore by prefs.eqSpectrumBefore.flow.collectAsState()
    val spectrumSpeed by prefs.eqSpectrumSpeed.flow.collectAsState()
    val spectrumPeaks by prefs.eqSpectrumPeaks.flow.collectAsState()
    val playing = Graph.player.state.collectAsState().value?.state == PlayState.PLAYING
    val resumed = LocalLifecycleOwner.current.lifecycle.currentStateAsState().value.isAtLeast(Lifecycle.State.RESUMED)
    // A TV's equalizer has no spectrum here: the TV plays.
    val remote = eq.tv != null
    val listening = showSpectrum && playing && resumed && !remote
    val spectrum = rememberSpectrum(listening, SPECTRUM_SPEEDS[spectrumSpeed.coerceIn(0, 2)])
    val spectrumAlpha by animateFloatAsState(if (listening && spectrum != null) 1f else 0f, label = "spectrum")
    var spectrumSheet by remember { mutableStateOf(false) }

    Screen(stringResource(R.string.equalizer), actions = {
        IconButton(onClick = { eq.selectPreset(FLAT) }) { Icon(Icons.Default.RestartAlt, stringResource(R.string.eq_reset)) }
        IconButton(onClick = { saving = true }) { Icon(Icons.Default.Save, stringResource(R.string.eq_save_preset)) }
        if (preset != null && !preset.builtIn) {
            IconButton(onClick = { deleting = preset }) { Icon(Icons.Default.Delete, stringResource(R.string.eq_delete_preset)) }
        }
    }) {
        EqColumns({
            Panel(null) {
                ListItem(
                    modifier = Modifier.clickable { eq.setEnabled(!cur.enabled) },
                    colors = itemColors,
                    headlineContent = { Text(stringResource(R.string.equalizer)) },
                    supportingContent = { Text(eqTarget(st, eq.tv)) },
                    leadingContent = { Icon(if (remote) Icons.Default.Tv else deviceIcon(st.device), null) },
                    trailingContent = { Switch(cur.enabled, { eq.setEnabled(it) }) },
                )
                // Whether a TV keeps its settings per output is the TV's to say.
                if (!remote) {
                    HorizontalDivider(Modifier.padding(horizontal = 20.dp), color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f))
                    ListItem(
                        modifier = Modifier.clickable { eq.setPerDevice(!st.perDevice) },
                        colors = itemColors,
                        headlineContent = { Text(stringResource(R.string.eq_per_device)) },
                        supportingContent = { Text(stringResource(R.string.eq_per_device_hint)) },
                        trailingContent = { Switch(st.perDevice, { eq.setPerDevice(it) }) },
                    )
                }
                // A TV has no player with a cover to put it over.
                if (!LocalTv.current) {
                    val overlay = prefs.eqOverlay
                    val on by overlay.flow.collectAsState()
                    HorizontalDivider(Modifier.padding(horizontal = 20.dp), color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f))
                    ListItem(
                        modifier = Modifier.clickable { overlay.value = !on },
                        colors = itemColors,
                        headlineContent = { Text(stringResource(R.string.eq_overlay)) },
                        supportingContent = { Text(stringResource(R.string.eq_overlay_hint)) },
                        trailingContent = { Switch(on, { overlay.value = it }) },
                    )
                }
            }

            Panel(
                stringResource(R.string.eq_curve),
                action = if (remote) null else {
                    {
                        FilterChip(
                        selected = showSpectrum,
                        onClick = { spectrumSheet = true },
                        label = { Text(stringResource(R.string.eq_spectrum)) },
                            trailingIcon = { Icon(Icons.Default.ArrowDropDown, null) },
                        )
                    }
                },
            ) {
                EqGraph(
                    gains = gains,
                    enabled = cur.enabled,
                    active = activeBand,
                    highlight = activeTone?.bands,
                    onActive = { activeBand = it },
                    onGain = { band, v -> eq.setGain(band, v) },
                    description = stringResource(R.string.eq_curve_description),
                    modifier = Modifier.padding(horizontal = 12.dp),
                    spectrum = spectrum?.let {
                        GraphSpectrum(it.levels, it.peaks.takeIf { spectrumPeaks }, spectrumBefore, cur.levels.preamp, spectrumAlpha)
                    },
                )
                PresetChips(st, eq, onCustom = { saving = true }, Modifier.padding(top = 8.dp))
            }

            Panel(stringResource(R.string.eq_tone)) {
                // Three knobs side by side, smaller where the column is narrow (the TV's, beside the bands).
                BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = 8.dp)) {
                    val knob = minOf(KNOB_SIZE, maxWidth / Tone.entries.size)
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                        for (t in Tone.entries) {
                            EqKnob(
                                label = toneLabel(t),
                                value = t.level(gains),
                                enabled = cur.enabled,
                                onActive = { on ->
                                    activeTone = if (on) t else null
                                    toneStart = if (on) gains to t.level(gains) else null
                                },
                                onTurn = { v ->
                                    val (from, level) = toneStart ?: (gains to t.level(gains))
                                    eq.setGains(t.turn(from, v - level))
                                },
                                size = knob,
                            )
                        }
                    }
                }
            }
        }) {
            Panel(stringResource(R.string.eq_bands)) {
                EqSlider(
                    stringResource(R.string.eq_preamp),
                    cur.levels.preamp,
                    cur.enabled,
                    active = false,
                    onActive = {},
                    onChange = { eq.setPreamp(it) },
                    modifier = Modifier.padding(horizontal = 8.dp),
                )
                HorizontalDivider(Modifier.padding(horizontal = 20.dp, vertical = 4.dp), color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f))
                gains.forEachIndexed { i, g ->
                    EqSlider(
                        "${EQ_BAND_LABELS[i]} Hz",
                        g,
                        cur.enabled,
                        active = activeBand == i || (activeTone?.let { it.weight(i) > 0f } ?: false),
                        onActive = { on -> activeBand = if (on) i else null },
                        onChange = { eq.setGain(i, it) },
                        modifier = Modifier.padding(horizontal = 8.dp),
                    )
                }
                val headroom = cur.levels.headroom
                if (cur.enabled && headroom < cur.levels.preamp) {
                    Text(
                        stringResource(R.string.eq_headroom, dbText(headroom - cur.levels.preamp)),
                        Modifier.padding(start = 20.dp, end = 20.dp, top = 8.dp),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            Spacer(Modifier.height(8.dp))
        }
    }

    if (spectrumSheet) SpectrumSheet { spectrumSheet = false }
    if (saving) SaveDialog(eq, preset) { saving = false }
    deleting?.let { p ->
        ConfirmDialog(stringResource(R.string.eq_delete_confirm, p.name), { deleting = null }) {
            eq.deletePreset(p.id)
            deleting = null
        }
    }
}
