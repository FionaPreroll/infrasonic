// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import android.Manifest
import android.graphics.Bitmap
import android.os.Build
import android.os.ParcelFileDescriptor
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performSemanticsAction
import androidx.core.view.children
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.services.storage.TestStorage
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.playback.OutputKind
import io.github.fionapreroll.infrasonic.ui.screens.onSecondScreen
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The visualizer on a second screen: the emulator's simulated secondary display is a presentation display, as a TV
 * by cable or by Miracast is. The visualizer moves there while it is connected, with the frame rate over it; the
 * player shows the cover and where the visualizer went, without the size button; the screen gets an equalizer of its
 * own; the cast button brings the visualizer back and sends it there again; it comes back to the phone when the
 * screen goes.
 */
@RunWith(AndroidJUnit4::class)
class SecondScreenTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    private fun shell(command: String) {
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command)).use { it.readBytes() }
    }

    @Before
    fun noDialog() {
        // The notification permission dialog would take the window focus.
        if (Build.VERSION.SDK_INT >= 33) {
            instrumentation.uiAutomation.grantRuntimePermission(instrumentation.targetContext.packageName, Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    @After
    fun cleanUp() {
        shell("settings delete global overlay_display_devices")
        Graph.prefs.visualizerOnOpen.value = 0
        Graph.prefs.visualizerShown.value = false
        Graph.prefs.visualizerSize.value = 0
        Graph.prefs.visualizerSecondScreen.value = true
        Graph.prefs.visualizerShowFps.value = false
    }

    private fun text(id: Int, vararg args: Any): String = instrumentation.targetContext.getString(id, *args)

    private fun screenOutput() = Graph.equalizer.state.value.device.kind == OutputKind.Screen

    private fun View.surface(): SurfaceView? = when (this) {
        is SurfaceView -> this
        is ViewGroup -> children.firstNotNullOfOrNull { it.surface() }
        else -> null
    }

    /** Whether the phone shows the visualizer's picture itself. */
    private fun onPhone(): Boolean {
        var shown = false
        compose.activityRule.scenario.onActivity { shown = it.window.decorView.surface()?.isAttachedToWindow == true }
        return shown
    }

    @Test
    fun theVisualizerMovesToTheSecondScreenAndBack() {
        // the player, opening with the visualizer in the cover
        Graph.prefs.visualizerOnOpen.value = 2
        Graph.prefs.visualizerShowFps.value = true
        openRoute.tryEmit(Routes.NOW)
        compose.waitUntil("the visualizer on the phone", 30_000) { onPhone() }

        shell("settings put global overlay_display_devices 1280x720/240")
        compose.waitUntil("the visualizer on the second screen", 30_000) { onSecondScreen.value != null && !onPhone() }
        val screen = checkNotNull(onSecondScreen.value)
        compose.onNodeWithText(screen, substring = true).assertExists()
        // The phone stays in the cover: no size button, no full screen.
        compose.onNodeWithContentDescription(text(R.string.visualizer_bigger)).assertDoesNotExist()
        compose.waitUntil("the frame rate on the second screen", 30_000) {
            compose.onAllNodes(hasText("fps", substring = true) and hasAnyAncestor(hasTestTag("second-screen"))).fetchSemanticsNodes().isNotEmpty()
        }
        compose.waitUntil("the second screen's own equalizer", 30_000) { screenOutput() }
        // The simulated screen shows in a window over the phone's.
        instrumentation.uiAutomation.takeScreenshot()?.let { bmp ->
            TestStorage().openOutputFile("screenshots/visualizer-second-screen.png").use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
        }

        // The cast button brings it back to the phone, and sends it there again.
        compose.onNodeWithContentDescription(text(R.string.visualizer_cast_stop, screen)).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitUntil("the visualizer back on the phone by the cast button", 30_000) { onSecondScreen.value == null && onPhone() }
        compose.onNodeWithContentDescription(text(R.string.visualizer_cast, screen)).performSemanticsAction(SemanticsActions.OnClick)
        compose.waitUntil("the visualizer on the second screen again", 30_000) { onSecondScreen.value != null && !onPhone() }

        shell("settings delete global overlay_display_devices")
        compose.waitUntil("the visualizer back on the phone", 30_000) { onSecondScreen.value == null && onPhone() }
        compose.waitUntil("the phone's equalizer again", 30_000) { !screenOutput() }
    }
}
