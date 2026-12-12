// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic

import android.Manifest
import android.graphics.Bitmap
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Build
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.printToLog
import androidx.compose.ui.test.swipe
import androidx.compose.ui.text.AnnotatedString
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.services.storage.TestStorage
import androidx.test.uiautomator.UiDevice
import io.github.fionapreroll.infrasonic.core.PlayState
import io.github.fionapreroll.infrasonic.core.PlayerCommand
import io.github.fionapreroll.infrasonic.core.presetName
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.data.ThemeMode
import io.github.fionapreroll.infrasonic.playback.FLAT
import io.github.fionapreroll.infrasonic.ui.MainActivity
import io.github.fionapreroll.infrasonic.visualizer.FAVORITES
import io.github.fionapreroll.infrasonic.visualizer.Presets
import io.github.fionapreroll.infrasonic.wallpaper.WallpaperImage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TestRule
import org.junit.rules.TestWatcher
import org.junit.runner.Description
import org.junit.runner.RunWith
import org.junit.runners.model.Statement
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.concurrent.thread

/**
 * The app from the first start to playing an album, against a server on the host
 * (`-Pandroid.testInstrumentationRunnerArguments.server=http://10.0.2.2:4533`).
 * Saves screenshots of the main screens.
 */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class AppTest {
    /** The notification permission dialog would cover the app (and take the window focus). */
    @get:Rule(order = 0)
    val notifications = TestRule { base, _ ->
        object : Statement() {
            override fun evaluate() {
                if (Build.VERSION.SDK_INT >= 33) {
                    val inst = InstrumentationRegistry.getInstrumentation()
                    inst.uiAutomation.grantRuntimePermission(inst.targetContext.packageName, Manifest.permission.POST_NOTIFICATIONS)
                }
                base.evaluate()
            }
        }
    }

    // v2: coroutines resume through a queue. With v1's unconfined dispatcher, a coroutine
    // waiting for the Rust core resumed on the core's thread and ran UI code there (and crashed).
    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    /** What the screen showed when a step failed. */
    @get:Rule(order = 2)
    val onFailure = object : TestWatcher() {
        override fun failed(e: Throwable?, description: Description?) {
            runCatching { screenshot("failed") }
            runCatching { compose.onAllNodes(isRoot()).printToLog("AppTest", maxDepth = Int.MAX_VALUE) }
        }
    }

    private val server: String? = InstrumentationRegistry.getArguments().getString("server")

    /** A text field by its label ("Password" is also the name of an authentication method). */
    private fun field(label: String) = compose.onNode(hasText(label) and hasSetTextAction())

    /** Click without a touch: the keyboard may cover buttons below text fields. */
    private fun SemanticsNodeInteraction.tap() = performSemanticsAction(SemanticsActions.OnClick)

    /** Sets the text of a text field without focusing it (performTextReplacement focuses it, and the keyboard opens). */
    private fun SemanticsNodeInteraction.typeUnfocused(text: String) = performSemanticsAction(SemanticsActions.SetText) { it(AnnotatedString(text)) }

    private fun hasClickLabel(label: String) = SemanticsMatcher("click label $label") {
        it.config.getOrNull(SemanticsActions.OnClick)?.label == label
    }

    private fun back() = compose.activityRule.scenario.onActivity { it.onBackPressedDispatcher.onBackPressed() }

    private fun screenshot(name: String) {
        runCatching { compose.waitForIdle() }
        val bmp = InstrumentationRegistry.getInstrumentation().uiAutomation.takeScreenshot() ?: return
        TestStorage().openOutputFile("screenshots/$name.png").use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    /** The activity and the selected tabs and chips: what another theme must not change. */
    private fun page(): String {
        var activity = 0
        compose.activityRule.scenario.onActivity { activity = System.identityHashCode(it) }
        val selected = compose.onAllNodes(isSelected()).fetchSemanticsNodes().map { it.config.getOrNull(SemanticsProperties.Text) }
        return "activity $activity, selected $selected"
    }

    /** Pull requests that change how the app looks show it in both themes. */
    private fun screenshotsInBothThemes(name: String) {
        compose.waitForIdle()
        val before = page()
        Graph.prefs.theme.value = ThemeMode.Light
        screenshot("$name-light")
        Graph.prefs.theme.value = ThemeMode.Dark
        screenshot("$name-dark")
        Graph.prefs.theme.value = ThemeMode.System
        compose.waitForIdle()
        // Another theme changes the colours in place: the activity and the page stay.
        assertEquals("after switching the theme", before, page())
    }

    private fun shell(command: String) =
        InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command).close()

    /** Waits for a node; while the window changes size the activity starts anew and has no compose root for a moment. */
    private fun waitFor(matcher: SemanticsMatcher, present: Boolean = true) = compose.waitUntil(20_000) {
        runCatching { compose.onAllNodes(matcher).fetchSemanticsNodes().isNotEmpty() == present }.getOrDefault(false)
    }

    /** The window at [width] × [height] dp, as a tablet or a phone on its side has it; null: the emulator's own. */
    private fun windowSize(width: Int?, height: Int? = null) {
        fun widthNow(): Int? = runCatching {
            var w = 0
            compose.activityRule.scenario.onActivity { w = it.resources.configuration.screenWidthDp }
            w
        }.getOrNull()
        if (width == null || height == null) {
            shell("wm size reset")
            compose.waitUntil(20_000) { widthNow().let { it != null && it < 600 } }
        } else {
            val density = InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density
            shell("wm size ${(width * density).toInt()}x${(height * density).toInt()}")
            // the activity anew, at the new size (give or take the system bars)
            compose.waitUntil(20_000) { widthNow().let { it != null && kotlin.math.abs(it - width) < 100 } }
        }
        compose.waitForIdle()
    }

    /**
     * The album page and the player at the three widths of docs/design.md: the sections in a rail (medium) or by name
     * (expanded) instead of the bottom bar, the cover beside the songs, and on a phone on its side the player's cover
     * beside its controls (UX-responsive). Back at the emulator's size, the album page is as it was.
     */
    private fun atThreeWidths() {
        val side = hasTestTag("side-navigation")
        val density = InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density
        // The rail (80 dp) or the sections by name (240 dp), laid out at the new size.
        fun sideIs(expanded: Boolean) = compose.waitUntil(20_000) {
            runCatching {
                val width = compose.onNodeWithTag("side-navigation").fetchSemanticsNode().boundsInRoot.width / density
                if (expanded) width > 200 else width < 120
            }.getOrDefault(false)
        }
        try {
            windowSize(800, 1000)
            sideIs(expanded = false)
            waitFor(hasText("Low A"))
            screenshotsInBothThemes("3b-album-medium")
            windowSize(1280, 800)
            sideIs(expanded = true)
            waitFor(hasText("Low A"))
            screenshotsInBothThemes("3c-album-expanded")
            windowSize(844, 390)
            sideIs(expanded = false)
            waitFor(hasText("Low A"))
            screenshotsInBothThemes("3d-album-landscape")
            compose.onNodeWithTag("miniplayer").performClick()
            waitFor(hasContentDescription("Close the player"))
            waitFor(hasTestTag("miniplayer"), present = false)
            screenshotsInBothThemes("4g-now-playing-landscape")
            back()
            waitFor(hasTestTag("miniplayer"))
        } finally {
            windowSize(null)
        }
        waitFor(side, present = false)
        waitFor(hasText("Low A"))
    }

    @Test
    fun setUpServerAndPlayAnAlbum() {
        assumeTrue("no server given", server != null)
        if (Graph.servers.profiles.value.isEmpty()) {
            compose.waitUntilAtLeastOneExists(hasText("Server address"), 10_000)
            field("Server address").performTextReplacement(server!!)
            field("Name (optional)").performTextReplacement("Test server")
            field("User name").performTextReplacement("admin")
            field("Password").performTextReplacement("admin")
            compose.onNodeWithText("Test").tap()
            compose.waitUntilAtLeastOneExists(hasText("Works:", substring = true), 20_000)
            screenshot("1-server")
            compose.onNodeWithText("Save").tap()
        }

        // The albums open on their first list; the recently added ones are the next chip.
        compose.waitUntilAtLeastOneExists(hasText("Recently added") and hasClickAction(), 30_000)
        compose.onNode(hasText("Recently added") and hasClickAction()).tap()
        compose.waitUntilAtLeastOneExists(hasText("Sine Studies"), 30_000)
        Thread.sleep(1500) // covers
        screenshotsInBothThemes("2-albums")
        // Songs, in the bottom bar, lists every song of the server; Albums leads back to the list as it was.
        compose.onNode(hasText("Songs") and hasClickAction()).tap()
        // The server decides their order (NAV-songs): any song of the test music.
        val anySong = listOf("Infrasonic Test Ensemble", "Black Noise Collective", "The Codec Quartet")
            .map { hasText(it, substring = true) }.reduce { a, b -> a or b }
        compose.waitUntilAtLeastOneExists(anySong, 30_000)
        screenshot("2a-songs")
        compose.onNode(hasText("Albums") and hasClickAction()).tap()
        compose.waitUntilAtLeastOneExists(hasText("Sine Studies"), 30_000)
        // A swipe to the right queues the album, then one to the left plays a song of it next.
        val queued = Graph.player.queue.value.size
        compose.onAllNodesWithText("Sine Studies")[0].performTouchInput { swipe(center, center + Offset(width * 2f, 0f), 200) }
        compose.waitUntil(10_000) { Graph.player.queue.value.size > queued + 1 }
        compose.onAllNodesWithText("Sine Studies")[0].performClick()
        compose.waitUntilAtLeastOneExists(hasText("Low A"), 20_000)
        val album = Graph.player.queue.value.size
        compose.onNodeWithText("Low A").performTouchInput { swipe(center, center - Offset(width * 4f, 0f), 200) }
        compose.waitUntil(10_000) { Graph.player.queue.value.size == album + 1 }
        // The album lasts 12 s and may be over before the UI is idle for the next check, so a
        // thread of its own watches for a second of playback.
        val played = AtomicBoolean(false)
        val watcher = thread(name = "played") {
            while (!played.get()) {
                val s = Graph.player.state.value
                if (s?.state == PlayState.PLAYING && Graph.player.positionNow() > 1.0) played.set(true)
                try {
                    Thread.sleep(50)
                } catch (e: InterruptedException) {
                    break
                }
            }
        }
        compose.onAllNodesWithText("Play")[0].performClick()
        try {
            compose.waitUntil(30_000) { played.get() }
        } finally {
            watcher.interrupt()
        }
        // Another app that takes the audio focus pauses the music only where the setting says so; switched off, as on a
        // TV, whose home screen plays live TV, the music plays on.
        Graph.prefs.pauseForOthers.value = false
        val audio = InstrumentationRegistry.getInstrumentation().targetContext.getSystemService(AudioManager::class.java)
        val other = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).build()
        audio.requestAudioFocus(other)
        compose.waitUntil(10_000) { "another app took the audio focus; pause: false" in Graph.core.errorReport("") }
        assertTrue(Graph.player.isPlaying)
        audio.abandonAudioFocusRequest(other)
        Graph.prefs.pauseForOthers.value = true
        // The songs last 4 s: paused, the first one stays until "For this song" below has given it a preset and taken
        // it back; then the album plays on to its end, as the tests after this one expect.
        compose.runOnUiThread { Graph.player.command(PlayerCommand.Pause) }
        compose.waitUntil(10_000) { !Graph.player.isPlaying }
        screenshot("3-album")
        atThreeWidths()
        compose.onNodeWithTag("miniplayer").performClick()
        compose.waitUntilAtLeastOneExists(hasContentDescription("Close the player"), 10_000)
        // the album page gone, not still sliding out
        compose.waitUntilDoesNotExist(hasTestTag("miniplayer"), 10_000)
        screenshotsInBothThemes("4-now-playing")
        compose.onNodeWithContentDescription("Close the player").assertExists()

        // The quick equalizer over the cover: a preset there changes the equalizer, ✕ closes it.
        Graph.prefs.eqOverlay.value = true
        compose.onNodeWithContentDescription("Equalizer").tap()
        compose.waitUntilAtLeastOneExists(hasTestTag("eq-overlay"), 10_000)
        compose.onNode(hasText("Bass boost") and hasAnyAncestor(hasTestTag("eq-overlay"))).tap()
        compose.waitUntil(10_000) { Graph.equalizer.state.value.current.let { it.enabled && it.preset == "bass" } }
        screenshot("4a-quick-equalizer")
        compose.onNodeWithContentDescription("Close the equalizer").tap()
        compose.waitUntilDoesNotExist(hasTestTag("eq-overlay"), 10_000)
        compose.runOnUiThread {
            Graph.equalizer.selectPreset(FLAT)
            Graph.equalizer.setEnabled(false)
        }
        Graph.prefs.eqOverlay.value = false

        // The visualizer renders the starter presets into its Surface (Rust, wgpu on the emulator's GPU), in the
        // cover, large and full screen; Back leaves full screen.
        compose.onNodeWithContentDescription("Visualizer").tap()
        compose.waitUntil(60_000) { Graph.core.visualizerPreset() != null || Graph.core.visualizerError() != null }
        assertNull("visualizer error", Graph.core.visualizerError())
        screenshot("4b-visualizer")
        // A long press holds the preset, with a lock in the visualizer bar; another one lets it go.
        compose.onNodeWithTag("visualizer").performTouchInput { longClick() }
        compose.waitUntil(10_000) { Graph.core.visualizerHeld() }
        compose.waitUntilAtLeastOneExists(hasContentDescription("Preset held"), 10_000)
        // While it is held: a double tap makes it a favourite; its name opens the preset sheet, which picks the list
        // that plays; ⊘ skips it (which lets it go), and Undo brings it back.
        val shown = Graph.core.visualizerPreset()!!
        compose.onNodeWithTag("visualizer").performTouchInput { doubleClick() }
        compose.waitUntil(10_000) { shown in Graph.presetLibrary.state.value.favorites }
        compose.onNode(hasClickLabel("Show presets")).tap()
        compose.waitUntilAtLeastOneExists(hasText("Plays from"), 10_000)
        screenshot("4e-preset-sheet")
        // "For this song" gives the preset on screen to the song that plays, and takes it back.
        val song = Graph.player.state.value!!.current!!.song.id
        compose.onNodeWithText("For this song").tap()
        compose.waitUntil(10_000) { Graph.presetLibrary.state.value.songs[song] == shown && Graph.core.visualizerHeld() }
        compose.onNodeWithText("For this song").tap()
        compose.waitUntil(10_000) { song !in Graph.presetLibrary.state.value.songs }
        compose.runOnUiThread { Graph.player.command(PlayerCommand.Play) }
        compose.onNodeWithText("Favorites").tap()
        compose.waitUntil(10_000) { Graph.presetLibrary.state.value.playing == FAVORITES }
        compose.onNodeWithText("All").tap()
        // A search finds presets in all lists, the oscilloscope and the waterfall by their names; its field goes to
        // the top, the results below it, also below the long options of the oscilloscope or the waterfall.
        compose.onNodeWithTag("preset-sheet").performScrollToNode(hasSetTextAction())
        // without the keyboard, which would take the Back below
        compose.onNode(hasSetTextAction()).typeUnfocused("Oscilloscope")
        // In the sheet: the visualizer bar behind it names the preset that plays, which may be either.
        val inSheet = hasAnyAncestor(hasTestTag("preset-sheet"))
        compose.waitUntilAtLeastOneExists(hasText("Oscilloscope") and hasClickAction() and !hasSetTextAction() and inSheet, 10_000)
        compose.waitUntilDoesNotExist(hasText("Spectrum waterfall") and hasClickAction() and inSheet, 10_000)
        compose.onNode(hasSetTextAction()).typeUnfocused("")
        UiDevice.getInstance(InstrumentationRegistry.getInstrumentation()).pressBack()
        compose.waitUntilDoesNotExist(hasText("Plays from"), 10_000)
        compose.onNodeWithTag("player-menu").tap()
        compose.onNodeWithText("Skip").tap()
        // Undo shows for a few seconds only.
        compose.waitUntilAtLeastOneExists(hasText("Undo"), 3_000)
        compose.waitUntil(3_000) { shown in Graph.presetLibrary.state.value.skipped && !Graph.core.visualizerHeld() }
        compose.onNodeWithText("Undo").tap()
        compose.waitUntil(10_000) { shown !in Graph.presetLibrary.state.value.skipped && Graph.core.visualizerPreset() == shown }
        compose.onNodeWithContentDescription("Larger").tap()
        screenshot("4c-visualizer-large")
        compose.onNodeWithContentDescription("Larger").tap()
        compose.waitUntilDoesNotExist(hasContentDescription("Close the player"), 10_000)
        screenshot("4d-visualizer-full")
        // Back leaves full screen, to the large visualizer
        back()
        compose.waitUntilAtLeastOneExists(hasContentDescription("Close the player"), 10_000)
        compose.onNodeWithContentDescription("Visualizer").tap()
        compose.waitUntilAtLeastOneExists(hasContentDescription("Close the player"), 10_000)

        back()
        compose.onAllNodesWithText("More")[0].performClick()
        compose.onNodeWithText("Settings").performScrollTo().tap()
        // The groups in their order, each with its values in one line.
        compose.waitUntilAtLeastOneExists(hasText("Offline and storage"), 10_000)
        compose.onNodeWithText("ReplayGain automatic", substring = true).assertExists()
        screenshotsInBothThemes("5-settings")
        // The search finds a setting in any group and shows it there to change.
        compose.onNodeWithTag("settings-search").performTextReplacement("frame rate")
        compose.waitUntilAtLeastOneExists(hasText("Frame rate"), 10_000)
        compose.onNodeWithText("Appearance").assertDoesNotExist()
        screenshot("5b-settings-search")
        compose.onNodeWithTag("settings-search").performTextReplacement("")
        // Settings › Appearance › Navigation: the sections and album lists to move and switch off.
        compose.onNodeWithText("Appearance").performScrollTo().tap()
        compose.waitUntilAtLeastOneExists(hasText("Theme"), 10_000)
        screenshotsInBothThemes("5c-appearance")
        compose.onNodeWithText("Navigation").performScrollTo().tap()
        compose.waitUntilAtLeastOneExists(hasText("Sections"), 10_000)
        screenshot("5d-navigation")
        back()
        compose.waitUntilAtLeastOneExists(hasText("Theme"), 10_000)
        back()
        compose.waitUntilAtLeastOneExists(hasText("Offline and storage"), 10_000)
        // Settings › Visualizer, with the live preview at the top.
        compose.onNodeWithText("Visualizer").performScrollTo().tap()
        compose.waitUntilAtLeastOneExists(hasTestTag("visualizer-preview"), 10_000)
        compose.waitUntil(30_000) { Graph.core.visualizerPreset() != null }
        screenshot("6-visualizer-settings")
        // Settings › Visualizer › Live wallpaper: the cover's sliders come with the cover.
        compose.onNodeWithText("Live wallpaper").performScrollTo().tap()
        compose.waitUntilAtLeastOneExists(hasText("Not your wallpaper yet"), 10_000)
        compose.onNodeWithText("Show the cover").performScrollTo().tap()
        compose.waitUntilAtLeastOneExists(hasText("Darken"), 10_000)
        assertTrue(Graph.prefs.wallpaperCover.value)
        screenshot("6b-wallpaper-settings")
        // A wide image: its part is chosen by dragging the frame.
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val wide = java.io.File(context.cacheDir, "wide.png").apply {
            val gradient = IntArray(1200 * 400) { i -> android.graphics.Color.rgb(i % 1200 * 255 / 1200, 80, 160) }
            outputStream().use { Bitmap.createBitmap(gradient, 1200, 400, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, it) }
        }
        assertTrue(kotlinx.coroutines.runBlocking { WallpaperImage.pick(context, android.net.Uri.fromFile(wide)) })
        compose.onNodeWithTag("wallpaper-crop-open").performScrollTo().tap()
        compose.waitUntilAtLeastOneExists(hasTestTag("wallpaper-crop"), 10_000)
        compose.onNodeWithTag("wallpaper-crop").performTouchInput { swipe(center, center + Offset(width / 3f, 0f), 300) }
        screenshot("6c-wallpaper-crop")
        compose.onNodeWithText("Use").tap()
        compose.waitUntilAtLeastOneExists(hasText("Not your wallpaper yet"), 10_000)
        // moved to the right of the middle
        val crop = Graph.prefs.wallpaperCrop.value.split(",").map { it.toFloat() }
        assertTrue("${Graph.prefs.wallpaperCrop.value}", (crop[0] + crop[2]) / 2 > 0.55f)
        WallpaperImage.remove(context)
        back()
        compose.waitUntilAtLeastOneExists(hasTestTag("visualizer-preview"), 10_000)
        // The preset browser: a preset found by its name goes into a new list of one's own by a long press, and the
        // list opens to be edited.
        compose.onNodeWithText("Manage presets and lists").performScrollTo().tap()
        compose.waitUntilAtLeastOneExists(hasText("Presets and lists"), 10_000)
        val preset = Presets.ids.value.first { !it.startsWith("builtin:") }
        compose.onNode(hasSetTextAction()).performTextReplacement(presetName(preset))
        val row = hasText(presetName(preset)) and hasClickAction() and !hasSetTextAction()
        compose.waitUntilAtLeastOneExists(row, 10_000)
        screenshot("7-preset-browser")
        // TalkBack's long press: the emulator's small screen leaves the list little room beside the keyboard
        compose.onAllNodes(row).onFirst().performSemanticsAction(SemanticsActions.OnLongClick)
        compose.waitUntilAtLeastOneExists(hasText("1 selected"), 10_000)
        compose.onNodeWithContentDescription("Add to list").tap()
        field("New list").performTextReplacement("Evening")
        compose.onNodeWithText("Create").tap()
        compose.waitUntil(10_000) { Graph.presetLibrary.state.value.lists.any { it.name == "Evening" && it.presets == listOf(preset) } }
        compose.onNodeWithText("Lists").tap()
        compose.onNode(hasScrollToNodeAction()).performScrollToNode(hasText("Evening"))
        compose.onNodeWithText("Evening").tap()
        compose.waitUntilAtLeastOneExists(hasContentDescription("Drag to move"), 10_000)
        screenshot("7b-preset-list")
    }
}
