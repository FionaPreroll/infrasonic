// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.playback

import io.github.fionapreroll.infrasonic.core.SleepClock
import io.github.fionapreroll.infrasonic.core.SleepMode
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/**
 * Playback speed, remembered separately for music and for spoken word, so that a podcast at
 * 1.5x does not make the next album play fast. [apply] tells the core; it is called only when
 * the speed changes.
 */
class SpeedPolicy(
    music: Float,
    spoken: Float,
    private val save: (spoken: Boolean, speed: Float) -> Unit,
    private val apply: (Float) -> Unit,
) {
    private var speeds = mutableMapOf(false to music, true to spoken)
    private var spokenNow = false
    private var applied = Float.NaN

    private val _speed = MutableStateFlow(music)
    /** The speed of what plays now. */
    val speed: StateFlow<Float> = _speed.asStateFlow()

    private val _spoken = MutableStateFlow(false)
    val spoken: StateFlow<Boolean> = _spoken.asStateFlow()

    /** A new song plays. */
    @Synchronized
    fun onSong(spoken: Boolean) {
        spokenNow = spoken
        push()
    }

    /** The user picked a speed for what plays now (and the same kind of songs). */
    @Synchronized
    fun set(speed: Float) {
        val s = speed.coerceIn(0.5f, 3f)
        speeds[spokenNow] = s
        save(spokenNow, s)
        push()
    }

    private fun push() {
        val s = speeds.getValue(spokenNow)
        _speed.value = s
        _spoken.value = spokenNow
        if (s != applied) {
            applied = s
            apply(s)
        }
    }
}

/** What the sleep timer needs from the player. */
interface SleepPlayer {
    fun volume(): Int
    fun setVolume(volume: Int)
    fun pause()
    fun pauseAfterCurrent(on: Boolean)
}

/**
 * Sleep timer: after some minutes the volume fades out over [fadeMs] and playback pauses (the
 * volume is put back for the next time), or playback pauses when the song ends. Pausing by
 * hand ends the "end of song" mode; a timer keeps running. The core's [SleepClock] decides;
 * this keeps the time.
 */
class SleepTimer(
    private val scope: CoroutineScope,
    private val player: SleepPlayer,
    private val now: () -> Long = System::currentTimeMillis,
    private val fadeMs: Long = 20_000,
) {
    private val clock = SleepClock(fadeMs.toULong())
    private val _mode = MutableStateFlow<SleepMode>(SleepMode.Off)
    val mode: StateFlow<SleepMode> = _mode.asStateFlow()
    private var job: Job? = null

    fun start(minutes: Int) {
        job?.cancel()
        if (clock.start(now().toULong(), minutes.toUInt())) player.pauseAfterCurrent(false)
        update()
        job = scope.launch {
            delay(((clock.fadeFrom() ?: return@launch).toLong() - now()).coerceAtLeast(0))
            val volume = player.volume()
            while (true) {
                val share = clock.volumeAt(now().toULong()) ?: break
                player.setVolume((volume * share).roundToInt())
                delay(fadeMs / 20)
            }
            player.pause()
            player.setVolume(volume)
            update()
        }
    }

    fun endOfSong() {
        cancel()
        clock.endOfSong()
        player.pauseAfterCurrent(true)
        update()
    }

    fun cancel() {
        job?.cancel()
        job = null
        if (clock.cancel()) player.pauseAfterCurrent(false)
        update()
    }

    /** Playback paused or stopped (by the engine at the end of the song, or by hand). */
    fun onPaused() {
        clock.onPaused()
        update()
    }

    /** Milliseconds left, for the display. */
    fun remaining(): Long? = clock.remaining(now().toULong())?.toLong()

    private fun update() {
        _mode.value = clock.mode()
    }
}
