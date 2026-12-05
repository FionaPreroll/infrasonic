// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import io.github.fionapreroll.infrasonic.core.TvEqualizer
import io.github.fionapreroll.infrasonic.core.TvEqualizerCommand
import io.github.fionapreroll.infrasonic.core.TvEqualizerPreset
import io.github.fionapreroll.infrasonic.playback.BUILT_IN_PRESETS
import io.github.fionapreroll.infrasonic.playback.EQ_BANDS
import io.github.fionapreroll.infrasonic.playback.EqLevels
import io.github.fionapreroll.infrasonic.playback.EqStore
import io.github.fionapreroll.infrasonic.playback.EqualizerManager
import io.github.fionapreroll.infrasonic.playback.OutputDevice
import io.github.fionapreroll.infrasonic.playback.OutputKind
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class RemoteEqualizerTest {
    private fun tv(gains: Float = 0f, preset: String? = "flat") = TvEqualizer(
        enabled = true,
        preset = preset,
        preamp = 0f,
        gains = List(EQ_BANDS) { gains },
        presets = listOf(TvEqualizerPreset("flat", "flat", true), TvEqualizerPreset("user:1", "Living room", false)),
        outputKind = "hdmi",
        output = "",
        perDevice = true,
    )

    private val sent = mutableListOf<TvEqualizerCommand>()

    private fun TestScope.remote(scope: CoroutineScope = backgroundScope) =
        RemoteEqualizer(tv(), "Living room", scope, send = { sent += it }, now = { testScheduler.currentTime })

    /** Long enough for what waits to go (the sender runs in the background scope, which advanceUntilIdle leaves out). */
    private fun TestScope.settle() {
        testScheduler.advanceTimeBy(1_000)
        testScheduler.runCurrent()
    }

    @Test
    fun showsWhatTheTvReports() = runTest {
        val eq = remote()
        val st = eq.state.value
        assertEquals(OutputKind.Hdmi, st.device.kind)
        assertEquals("flat", st.current.preset)
        assertEquals(listOf("flat", "user:1"), st.presets.map { it.id })
        assertEquals("Living room", eq.tv)
        eq.update(tv(gains = 2f, preset = null))
        assertEquals(2f, eq.state.value.current.levels.gains[0])
        assertNull(eq.state.value.current.preset)
    }

    @Test
    fun aMovingFingerSendsOnlyTheLastLevelsAndShowsThemAtOnce() = runTest {
        val eq = remote()
        for (db in 1..6) eq.setGain(3, db.toFloat())
        assertEquals("shown at once", 6f, eq.state.value.current.levels.gains[3])
        settle()
        assertEquals(1, sent.size)
        val levels = sent[0] as TvEqualizerCommand.Levels
        assertEquals(6f, levels.gains[3])
        assertEquals(EQ_BANDS, levels.gains.size)
    }

    @Test
    fun theTvsLateReportsWaitUntilTheFingerRests() = runTest {
        val eq = remote()
        eq.setGain(0, 5f)
        // The TV answers an older change while the finger still moves: not shown yet.
        eq.update(tv(gains = 1f, preset = null))
        assertEquals(5f, eq.state.value.current.levels.gains[0])
        testScheduler.advanceTimeBy(RemoteEqualizer.QUIET_MS + 1)
        testScheduler.runCurrent()
        assertEquals(1f, eq.state.value.current.levels.gains[0])
    }

    @Test
    fun commandsKeepTheirOrder() = runTest {
        val eq = remote()
        eq.setGain(0, 3f)
        eq.selectPreset("bass")
        eq.setEnabled(false)
        settle()
        assertEquals(
            listOf(TvEqualizerCommand.Levels::class, TvEqualizerCommand.Preset::class, TvEqualizerCommand.Enable::class),
            sent.map { it::class },
        )
        // A built-in preset's bands are known here.
        assertEquals(BUILT_IN_PRESETS.first { it.id == "bass" }.levels, eq.state.value.current.levels)
    }

    @Test
    fun aTvReportsItsOwnEqualizerAndTakesThePhonesLevels() {
        val store = object : EqStore {
            override fun load(): String? = null
            override fun save(json: String) = Unit
        }
        val m = EqualizerManager(store, {}, OutputDevice("hdmi", OutputKind.Hdmi, "")).also { it.applyNow() }
        m.selectPreset("rock")
        val reported = m.state.value.toTv()
        assertEquals("hdmi", reported.outputKind)
        assertEquals(m.state.value.current, reported.toEqState().current)
        m.setLevels(EqLevels(-3f, List(EQ_BANDS) { 20f }))
        assertEquals("clamped", 12f, m.state.value.current.levels.gains[0])
        assertNull(m.state.value.current.preset)
        m.setLevels(EqLevels(0f, listOf(1f)))
        assertEquals("one gain per band", 12f, m.state.value.current.levels.gains[0])
    }
}
