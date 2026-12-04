// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import android.graphics.Bitmap
import androidx.activity.ComponentActivity
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.test.ComposeTimeoutException
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.printToLog
import androidx.navigation.compose.rememberNavController
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.services.storage.TestStorage
import androidx.test.uiautomator.UiDevice
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.PresetChange
import io.github.fionapreroll.infrasonic.data.Graph
import kotlinx.coroutines.flow.MutableStateFlow
import io.github.fionapreroll.infrasonic.ui.screens.TvPlayerScreen
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The TV's player by the keys of a remote, sent as real key presses: the focus starts on a button, ▶ and OK open the
 * visualizer, ◀ ▶ change its preset, ☰ holds it, ▲ opens the preset list and Back closes it, then the visualizer.
 */
@RunWith(AndroidJUnit4::class)
class TvPlayerTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val device = UiDevice.getInstance(instrumentation)

    @get:Rule
    val compose = createAndroidComposeRule<ComponentActivity>()

    /**
     * A TV has no touchscreen, so it is never in touch mode, where Compose gives the focus to no button; the emulator
     * is a phone and starts in it.
     */
    @Before
    fun noTouchMode() {
        instrumentation.setInTouchMode(false)
        // The player asks for the focus only once, when it opens, so its window has to be out of touch mode by then.
        // The window may hear of the change late or not at all; a key of the remote ends touch mode as on a TV (on the
        // still empty window, where it moves nothing).
        val window = { compose.activity.window.decorView }
        compose.waitUntil("the window with the focus", 10_000) { compose.runOnUiThread { window().hasWindowFocus() } }
        if (compose.runOnUiThread { window().isInTouchMode }) device.pressDPadDown()
        compose.waitUntil("the window out of touch mode", 10_000) { compose.runOnUiThread { !window().isInTouchMode } }
    }

    @After
    fun cleanUp() {
        instrumentation.setInTouchMode(true)
        Graph.prefs.visualizerOnOpen.value = 0
        Graph.prefs.visualizerShown.value = false
        if (Graph.core.visualizerHeld()) Graph.core.visualizerHold(false)
    }

    private fun text(id: Int): String = instrumentation.targetContext.getString(id)

    private fun focused(matcher: androidx.compose.ui.test.SemanticsMatcher) =
        compose.onAllNodes(matcher and isFocused()).fetchSemanticsNodes().isNotEmpty()

    private fun focusedNode() = compose.onAllNodes(isFocused()).fetchSemanticsNodes().singleOrNull()?.id

    /**
     * Press a key that moves the focus, and wait until it has: the press only queues the key, and the next look at the
     * focus would otherwise see where it was and press once too often.
     */
    private fun move(press: () -> Boolean) {
        val from = focusedNode()
        press()
        try {
            compose.waitUntil("the focus moved", 10_000) { focusedNode() != from }
        } catch (e: ComposeTimeoutException) {
            runCatching { compose.onAllNodes(isFocused()).printToLog("TvPlayerTest") }
            throw e
        }
    }

    private fun shown(tag: String) = compose.onAllNodes(hasTestTag(tag)).fetchSemanticsNodes().isNotEmpty()

    @Test
    fun theRemoteWorksThePlayerAndTheVisualizer() {
        // The player opens with the cover.
        Graph.prefs.visualizerOnOpen.value = 1
        compose.setContent {
            MaterialTheme(colorScheme = darkColorScheme()) {
                CompositionLocalProvider(LocalTv provides true, LocalNav provides rememberNavController()) { TvPlayerScreen() }
            }
        }
        compose.waitUntil("a button with the focus", 10_000) { compose.onAllNodes(isFocused()).fetchSemanticsNodes().isNotEmpty() }

        // ⏮ ⏯ ⏭ while a song plays, below them the visualizer button first
        val visualizerButton = hasContentDescription(text(R.string.visualizer))
        if (!focused(visualizerButton)) move { device.pressDPadDown() }
        repeat(2) { if (!focused(visualizerButton)) move { device.pressDPadLeft() } }
        compose.waitUntil("the focus on the visualizer button", 10_000) { focused(visualizerButton) }
        InstrumentationRegistry.getInstrumentation().uiAutomation.takeScreenshot()?.let { bmp ->
            TestStorage().openOutputFile("screenshots/tv-player.png").use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
        }
        device.pressDPadCenter()
        compose.waitUntil("the visualizer with the focus", 10_000) { focused(hasTestTag("visualizer")) }
        compose.waitUntil("a preset", 30_000) { Graph.core.visualizerPreset() != null }

        val before = Graph.core.visualizerPreset()
        device.pressDPadRight()
        compose.waitUntil("the next preset", 30_000) { Graph.core.visualizerPreset() != before }

        device.pressMenu()
        compose.waitUntil("the preset held", 10_000) { Graph.core.visualizerHeld() }
        device.pressMenu()
        compose.waitUntil("the preset let go", 10_000) { !Graph.core.visualizerHeld() }

        // ▼ skips the preset; OK, while the message says so, takes it back.
        val skipped = { id: String -> id in Graph.presetLibrary.state.value.skipped }
        val first = Graph.core.visualizerPreset()!!
        device.pressDPadDown()
        compose.waitUntil("the preset skipped", 10_000) { skipped(first) }
        device.pressDPadCenter()
        compose.waitUntil("the skip taken back", 10_000) { !skipped(first) }

        // In the preset list the focus starts on ★; ▶ leads to ⊘, which skips the preset too.
        device.pressDPadUp()
        compose.waitUntil("the preset list", 10_000) { shown("preset-sheet") }
        val second = Graph.core.visualizerPreset()!!
        // (The visualizer behind the list keeps its focus too: the list is a window of its own.)
        compose.waitUntil("the focus on ★", 10_000) { focused(hasText(text(R.string.visualizer_favorite))) }
        device.pressDPadRight()
        compose.waitUntil("the focus on ⊘", 10_000) { focused(hasText(text(R.string.visualizer_skip))) }
        device.pressDPadCenter()
        compose.waitUntil("the preset skipped in the list", 10_000) { skipped(second) }
        Graph.presetLibrary.change(PresetChange.Skip(second, false))
        device.pressBack()
        compose.waitUntil("the visualizer with the focus again", 10_000) { !shown("preset-sheet") && focused(hasTestTag("visualizer")) }

        device.pressBack()
        compose.waitUntil("the player again", 10_000) { shown("tv-player") && !shown("visualizer") }
    }

    /** A phone asks for the visualizer: the player shows it in place of the cover, and the cover again when asked. */
    @Test
    fun aPhoneOpensTheVisualizer() {
        val asked = MutableStateFlow<Boolean?>(null)
        Graph.prefs.visualizerOnOpen.value = 1
        compose.setContent {
            MaterialTheme(colorScheme = darkColorScheme()) {
                CompositionLocalProvider(LocalTv provides true, LocalNav provides rememberNavController()) { TvPlayerScreen(asked) }
            }
        }
        compose.waitUntil("the player", 10_000) { shown("tv-player") && !shown("visualizer") }
        asked.value = true
        compose.waitUntil("the visualizer", 10_000) { shown("visualizer") }
        compose.waitUntil("the request done", 10_000) { asked.value == null }
        asked.value = false
        compose.waitUntil("the player again", 10_000) { shown("tv-player") && !shown("visualizer") }
    }
}
