// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import android.os.SystemClock
import io.github.fionapreroll.infrasonic.core.TvEqualizer
import io.github.fionapreroll.infrasonic.core.TvEqualizerCommand
import io.github.fionapreroll.infrasonic.core.TvEqualizerPreset
import io.github.fionapreroll.infrasonic.playback.BUILT_IN_PRESETS
import io.github.fionapreroll.infrasonic.playback.DeviceEq
import io.github.fionapreroll.infrasonic.playback.EQ_BANDS
import io.github.fionapreroll.infrasonic.playback.EqControl
import io.github.fionapreroll.infrasonic.playback.EqLevels
import io.github.fionapreroll.infrasonic.playback.EqPreset
import io.github.fionapreroll.infrasonic.playback.EqState
import io.github.fionapreroll.infrasonic.playback.EqualizerManager
import io.github.fionapreroll.infrasonic.playback.OutputDevice
import io.github.fionapreroll.infrasonic.playback.OutputKind
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * The equalizer of the TV the phone plays on, as the TV reports it ([update]); changes go to the TV with [send], in
 * order. A change shows here at once: the TV's reports, which lag behind a moving finger, are taken only once nothing
 * changed here for [QUIET_MS]. Of levels following each other quickly only the last goes, every [SEND_MS] at most.
 */
class RemoteEqualizer(
    first: TvEqualizer,
    override val tv: String,
    private val scope: CoroutineScope,
    private val send: (TvEqualizerCommand) -> Unit,
    private val now: () -> Long = SystemClock::uptimeMillis,
) : EqControl {
    private val _state = MutableStateFlow(first.toEqState())
    override val state: StateFlow<EqState> = _state.asStateFlow()

    /** When something last changed here. */
    private var changed = Long.MIN_VALUE / 2

    /** What the TV reported last, while it waits for the user to let go. */
    private var reported: EqState? = null
    private var waiting: Job? = null

    private val commands = Channel<TvEqualizerCommand>(Channel.UNLIMITED)
    private val sender = scope.launch {
        var next: TvEqualizerCommand? = null
        while (true) {
            var c = next ?: commands.receive()
            next = null
            if (c is TvEqualizerCommand.Levels) {
                delay(SEND_MS)
                while (true) {
                    val more = commands.tryReceive().getOrNull() ?: break
                    if (more is TvEqualizerCommand.Levels) {
                        c = more
                    } else {
                        next = more
                        break
                    }
                }
            }
            send(c)
        }
    }

    /** The TV reports its equalizer. */
    fun update(tv: TvEqualizer) {
        reported = tv.toEqState()
        take()
    }

    private fun take() {
        val wait = changed + QUIET_MS - now()
        if (wait > 0) {
            if (waiting == null) {
                waiting = scope.launch {
                    delay(wait)
                    waiting = null
                    take()
                }
            }
            return
        }
        reported?.let { _state.value = it }
        reported = null
    }

    /** Let go of the TV. */
    fun close() {
        sender.cancel()
        waiting?.cancel()
        commands.close()
    }

    private fun local(f: (DeviceEq) -> DeviceEq) {
        val s = _state.value
        _state.value = s.copy(current = f(s.current))
        changed = now()
    }

    private fun levels(f: (EqLevels) -> EqLevels) {
        local { it.copy(preset = null, levels = f(it.levels)) }
        val l = _state.value.current.levels
        commands.trySend(TvEqualizerCommand.Levels(l.preamp, l.gains))
    }

    override fun setEnabled(enabled: Boolean) {
        local { it.copy(enabled = enabled) }
        commands.trySend(TvEqualizerCommand.Enable(enabled))
    }

    override fun selectPreset(id: String) {
        // The bands of the built-in ones are known here; the TV's own come with its answer.
        BUILT_IN_PRESETS.firstOrNull { it.id == id }?.let { p -> local { it.copy(preset = id, levels = p.levels, enabled = true) } }
        commands.trySend(TvEqualizerCommand.Preset(id))
    }

    override fun setGain(band: Int, db: Float) {
        if (band !in 0 until EQ_BANDS) return
        levels { l -> l.copy(gains = l.gains.toMutableList().apply { this[band] = EqualizerManager.clamp(db) }) }
    }

    override fun setGains(gains: List<Float>) {
        if (gains.size != EQ_BANDS) return
        levels { l -> l.copy(gains = gains.map(EqualizerManager::clamp)) }
    }

    override fun setPreamp(db: Float) = levels { l -> l.copy(preamp = EqualizerManager.clamp(db)) }

    override fun savePreset(name: String): String? {
        if (name.isNotBlank()) commands.trySend(TvEqualizerCommand.Save(name.trim()))
        return null
    }

    override fun deletePreset(id: String) {
        commands.trySend(TvEqualizerCommand.Delete(id))
    }

    /** The TV's own setting; changed there. */
    override fun setPerDevice(on: Boolean) = Unit

    companion object {
        const val QUIET_MS = 600L
        const val SEND_MS = 40L
    }
}

private val FLAT_LEVELS = EqLevels(0f, List(EQ_BANDS) { 0f })

/** What the TV reports, as the equalizer's screens show it. */
fun TvEqualizer.toEqState(): EqState {
    val kind = OutputKind.entries.firstOrNull { it.name.equals(outputKind, ignoreCase = true) } ?: OutputKind.Other
    val levels = EqLevels(EqualizerManager.clamp(preamp), List(EQ_BANDS) { EqualizerManager.clamp(gains.getOrElse(it) { 0f }) })
    return EqState(
        OutputDevice("$outputKind:$output", kind, output),
        DeviceEq(enabled, preset, levels, output),
        presets.map { p -> EqPreset(p.id, p.name, BUILT_IN_PRESETS.firstOrNull { it.id == p.id }?.levels ?: FLAT_LEVELS, p.builtIn) },
        perDevice,
    )
}

/** This device's equalizer, for the phones (on a TV). */
fun EqState.toTv(): TvEqualizer = TvEqualizer(
    enabled = current.enabled,
    preset = current.preset,
    preamp = current.levels.preamp,
    gains = current.levels.gains,
    presets = presets.map { TvEqualizerPreset(it.id, it.name, it.builtIn) },
    outputKind = device.kind.name.lowercase(),
    output = device.name,
    perDevice = perDevice,
)
