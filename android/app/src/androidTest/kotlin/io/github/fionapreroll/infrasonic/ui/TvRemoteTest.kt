// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import android.graphics.Bitmap
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.printToLog
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.services.storage.TestStorage
import androidx.test.uiautomator.UiDevice
import io.github.fionapreroll.infrasonic.core.PlayerCommand
import io.github.fionapreroll.infrasonic.core.ServerAuth
import io.github.fionapreroll.infrasonic.core.ServerProfile
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.data.ThemeMode
import io.github.fionapreroll.infrasonic.ui.components.DragHandle
import io.github.fionapreroll.infrasonic.ui.components.SidePanel
import io.github.fionapreroll.infrasonic.ui.components.rememberReorder
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The TV's screens by the keys of a remote, sent as real key presses, in landscape like a TV. The emulator is a phone,
 * so the screens are told they are on a TV, as [MainActivity] does on one.
 */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class TvRemoteTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)

    @get:Rule
    val compose = createComposeRule()

    /** A TV has no touchscreen, so it is never in touch mode, where Compose gives the focus to nothing. */
    @Before
    fun likeATv() {
        instrumentation.setInTouchMode(false)
        device.setOrientationLandscape()
    }

    @After
    fun cleanUp() {
        device.setOrientationNatural()
        instrumentation.setInTouchMode(true)
    }

    private fun tv(content: @androidx.compose.runtime.Composable () -> Unit) = compose.setContent {
        InfrasonicTheme(ThemeMode.System, dynamic = false, tv = true) { CompositionLocalProvider(LocalTv provides true, content = content) }
    }

    private fun focused(matcher: SemanticsMatcher) = compose.onAllNodes(matcher and isFocused()).fetchSemanticsNodes().isNotEmpty()

    private fun anyFocused() = compose.onAllNodes(isFocused()).fetchSemanticsNodes().isNotEmpty()

    private fun shown(matcher: SemanticsMatcher) = compose.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty()

    /** Press [key] until [matcher] has the focus, at most [times] times. */
    private fun pressUntil(what: String, times: Int, matcher: SemanticsMatcher, key: () -> Unit) {
        repeat(times) {
            compose.waitForIdle()
            if (focused(matcher)) return
            key()
        }
        waitFocused(what, 5_000, matcher)
    }

    /** Wait until [matcher] has the focus; if it does not, the log shows what has it. */
    private fun waitFocused(what: String, ms: Long, matcher: SemanticsMatcher) {
        try {
            compose.waitUntil(what, ms) { focused(matcher) }
        } catch (e: ComposeTimeoutException) {
            runCatching { compose.onAllNodes(isFocused()).printToLog("TvRemoteTest") }
            throw e
        }
    }

    private fun screenshot(name: String) {
        compose.waitForIdle()
        val bmp = instrumentation.uiAutomation.takeScreenshot() ?: return
        TestStorage().openOutputFile("screenshots/$name.png").use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    @Test
    fun aRowMovesWithTheRemote() {
        val rows = mutableStateListOf("a", "b", "c")
        tv {
            val reorder = rememberReorder(rows.size) { from, to -> rows.add(to, rows.removeAt(from)) }
            Column {
                rows.forEach { r ->
                    androidx.compose.runtime.key(r) {
                        Row {
                            Text(r)
                            DragHandle(reorder, r) { rows.indexOf(r) }
                        }
                    }
                }
            }
        }
        // The first handle takes the focus; OK picks its row up, ▼ ▼ carry it to the end, OK puts it down.
        pressUntil("the first handle", 2, hasTestTag("move")) { device.pressDPadDown() }
        device.pressDPadCenter()
        compose.waitUntil("the row picked up", 5_000) { focused(hasTestTag("moving")) }
        device.pressDPadDown()
        device.pressDPadDown()
        compose.waitUntil("the row at the end", 5_000) { rows.toList() == listOf("b", "c", "a") }
        // At the end it stays there.
        device.pressDPadDown()
        device.pressDPadCenter()
        compose.waitUntil("the row put down", 5_000) { !shown(hasTestTag("moving")) && focused(hasTestTag("move")) }
        assertEquals(listOf("b", "c", "a"), rows.toList())

        // Picked up again, Back puts it down where it is.
        device.pressDPadCenter()
        compose.waitUntil("the row picked up again", 5_000) { focused(hasTestTag("moving")) }
        device.pressDPadUp()
        compose.waitUntil("the row moved up", 5_000) { rows.toList() == listOf("b", "a", "c") }
        device.pressBack()
        compose.waitUntil("the row put down by Back", 5_000) { !shown(hasTestTag("moving")) }
    }

    @Test
    fun aSidePanelKeepsTheFocusUntilBack() {
        var open by mutableStateOf(true)
        tv {
            Button({ open = true }) { Text("Open") }
            if (open) {
                SidePanel({ open = false }) {
                    Button({}) { Text("First") }
                    Button({}) { Text("Second") }
                }
            }
        }
        // The panel's first button has the focus at once, and the focus stays in the panel.
        compose.waitUntil("the panel's first button with the focus", 10_000) { focused(hasText("First")) }
        device.pressDPadDown()
        compose.waitUntil("the second button", 5_000) { focused(hasText("Second")) }
        device.pressDPadDown()
        device.pressDPadLeft()
        compose.waitForIdle()
        assertEquals(true, focused(hasText("Second")))
        device.pressBack()
        compose.waitUntil("the panel closed", 5_000) { !open }
    }

    /**
     * The whole app: the focus starts in the page (or the rail, while the page loads), ◀ reaches the rail, the rail opens More and from there the equalizer,
     * whose bands ◀ ▶ set, and Search, whose field takes typing (a Fire TV's voice key goes to Alexa).
     */
    @Test
    fun theRailLeadsEverywhere() {
        val server = InstrumentationRegistry.getArguments().getString("server")
        assumeTrue("no server given", server != null)
        if (Graph.servers.profiles.value.isEmpty()) {
            val id = Graph.servers.newId()
            Graph.servers.save(ServerProfile(id, "Test server", server!!, ServerAuth.Plain("admin", "admin"), false, null))
            runBlocking { Graph.servers.select(id) }
        }
        // Without a song the app opens on the albums, not the player.
        Graph.player.command(PlayerCommand.Clear)
        val eq = Graph.equalizer
        val wasOn = eq.state.value.current.enabled
        eq.setEnabled(true)
        try {
            tv { AppRoot() }
            val inRail = hasAnyAncestor(hasTestTag("tv-rail"))
            compose.waitUntil("the focus", 30_000) { anyFocused() }
            screenshot("tv-1-albums")

            pressUntil("the rail", 4, inRail) { device.pressDPadLeft() }
            pressUntil("More in the rail", 8, hasText("More") and inRail) { device.pressDPadDown() }
            device.pressDPadCenter()
            compose.waitUntilAtLeastOneExists(hasText("Equalizer"), 10_000)
            device.pressDPadRight()
            pressUntil("the equalizer's entry", 16, hasText("Equalizer") and !inRail) { device.pressDPadDown() }
            device.pressDPadCenter()

            // A band (or the preamp) in the right column: ▶ raises it by half a dB, ◀ lowers it again.
            val band = SemanticsMatcher("an equalizer slider") { n ->
                n.config.getOrNull(SemanticsProperties.TestTag)?.startsWith("eq-slider-") == true
            }
            compose.waitUntil("the equalizer with the focus", 10_000) { anyFocused() && shown(band) }
            // From the left column ▶ leads there; from the actions at the top ▼ does.
            var turn = 0
            pressUntil("a band", 8, band) { if (turn++ % 2 == 0) device.pressDPadRight() else device.pressDPadDown() }
            screenshot("tv-2-equalizer")
            val before = eq.state.value.current.levels
            device.pressDPadRight()
            compose.waitUntil("the band raised", 5_000) { eq.state.value.current.levels != before }
            device.pressDPadLeft()
            compose.waitUntil("the band back", 5_000) { eq.state.value.current.levels == before }

            // Back to More, then Search from the rail; its field takes the focus, to type.
            device.pressBack()
            compose.waitUntilAtLeastOneExists(hasText("Settings"), 10_000)
            pressUntil("the rail again", 4, inRail) { device.pressDPadLeft() }
            // ◀ lands on the rail's item nearest to where the focus was; More is the last item, Search the one above.
            pressUntil("More in the rail again", 8, hasText("More") and inRail) { device.pressDPadDown() }
            pressUntil("Search in the rail", 2, hasText("Search") and inRail) { device.pressDPadUp() }
            device.pressDPadCenter()
            waitFocused("the search field with the focus", 10_000, hasSetTextAction())
            screenshot("tv-3-search")
        } finally {
            eq.setEnabled(wasOn)
        }
    }
}
