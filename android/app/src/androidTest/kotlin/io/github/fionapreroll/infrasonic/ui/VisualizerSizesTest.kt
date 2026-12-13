// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import android.Manifest
import android.graphics.Bitmap
import android.hardware.display.DisplayManager
import android.os.Build
import android.os.ParcelFileDescriptor
import android.view.Display
import android.view.SurfaceView
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.v2.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.core.content.getSystemService
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.children
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.filters.SdkSuppress
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.services.storage.TestStorage
import io.github.fionapreroll.infrasonic.data.Graph
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TestRule
import org.junit.runner.RunWith
import org.junit.runners.model.Statement
import kotlin.math.abs

/** The emulator's "Display cutout" developer option: a tall notch at the top. */
private const val TALL_NOTCH = "com.android.internal.display.cutout.emulation.tall"

/**
 * The visualizer in the player in its three sizes on a phone with a notch: in the cover's square, large from the top
 * of the screen behind the status bar, and full screen beside the notch; its buttons keep clear of the notch, the
 * battery and the frame rate sit beside it at the edge. In full screen, sliding at the right edge sets the brightness.
 */
@SdkSuppress(minSdkVersion = 30)
@RunWith(AndroidJUnit4::class)
class VisualizerSizesTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    /** A notch while the test runs (before the app starts, which would restart for it otherwise). */
    @get:Rule(order = 0)
    val notch = TestRule { base, _ ->
        object : Statement() {
            override fun evaluate() {
                // The notification permission dialog would take the window focus.
                if (Build.VERSION.SDK_INT >= 33) {
                    instrumentation.uiAutomation.grantRuntimePermission(
                        instrumentation.targetContext.packageName,
                        Manifest.permission.POST_NOTIFICATIONS,
                    )
                }
                shell("cmd overlay enable $TALL_NOTCH")
                try {
                    waitFor("the notch") { hasNotch() }
                    base.evaluate()
                } finally {
                    shell("cmd overlay disable $TALL_NOTCH")
                    waitFor("the notch to go") { !hasNotch() }
                }
            }
        }
    }

    @get:Rule(order = 1)
    val compose = createAndroidComposeRule<MainActivity>()

    private fun shell(command: String) {
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(command)).use { it.readBytes() }
    }

    private fun hasNotch(): Boolean {
        val displays = instrumentation.targetContext.getSystemService<DisplayManager>()
        return displays?.getDisplay(Display.DEFAULT_DISPLAY)?.cutout != null
    }

    private fun waitFor(what: String, condition: () -> Boolean) {
        val until = System.currentTimeMillis() + 30_000
        while (!condition()) {
            check(System.currentTimeMillis() < until) { "no $what after 30 s" }
            Thread.sleep(50)
        }
    }

    private fun View.surface(): SurfaceView? = when (this) {
        is SurfaceView -> this
        is ViewGroup -> children.firstNotNullOfOrNull { it.surface() }
        else -> null
    }

    private class Geometry(val top: Int, val width: Int, val height: Int, val rootWidth: Int, val rootHeight: Int, val statusBar: Boolean, val notch: Int)

    /** Where the visualizer's Surface is, once it is there. */
    private fun geometry(): Geometry? {
        var g: Geometry? = null
        compose.activityRule.scenario.onActivity {
            val root = it.window.decorView
            val surface = root.surface() ?: return@onActivity
            if (surface.width == 0 || !surface.isAttachedToWindow) return@onActivity
            val at = IntArray(2).also(surface::getLocationInWindow)
            val insets = ViewCompat.getRootWindowInsets(root) ?: return@onActivity
            g = Geometry(
                at[1],
                surface.width,
                surface.height,
                root.width,
                root.height,
                insets.isVisible(WindowInsetsCompat.Type.statusBars()),
                insets.getInsets(WindowInsetsCompat.Type.displayCutout()).top,
            )
        }
        return g
    }

    /** The player, opening with the visualizer at [size] (Settings › Visualizer › When the player opens). */
    private fun open(size: VisualizerSize) {
        Graph.prefs.visualizerOnOpen.value = 2 + size.ordinal
        openRoute.tryEmit(Routes.NOW)
    }

    @After
    fun lastUsed() {
        Graph.prefs.visualizerOnOpen.value = 0
        Graph.prefs.visualizerShown.value = false
        Graph.prefs.visualizerSize.value = 0
        Graph.prefs.visualizerBattery.value = 1
        Graph.prefs.visualizerShowFps.value = false
    }

    private fun screenshot(name: String) {
        val bmp = instrumentation.uiAutomation.takeScreenshot() ?: return
        TestStorage().openOutputFile("screenshots/$name.png").use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    @Test
    fun fullScreenFillsTheScreenBesideTheNotch() {
        Graph.prefs.visualizerBattery.value = 2
        Graph.prefs.visualizerShowFps.value = true
        open(VisualizerSize.Full)
        compose.waitUntil("the visualizer fills the screen", 30_000) {
            geometry()?.let { it.top == 0 && it.height == it.rootHeight && !it.statusBar } == true
        }
        val notch = checkNotNull(geometry()).notch
        assertTrue("the app sees no notch", notch > 0)
        compose.onAllNodesWithContentDescription("Smaller").fetchSemanticsNodes().forEach {
            assertTrue("⤡ at ${it.boundsInWindow.top} px, the notch ends at $notch px", it.boundsInWindow.top >= notch)
        }
        // where the status bar would be, beside the notch
        compose.waitUntilAtLeastOneExists(hasContentDescription("Battery", substring = true), 10_000)
        listOf(hasContentDescription("Battery", substring = true), hasText(" fps", substring = true)).forEach { matcher ->
            val top = compose.onNode(matcher).fetchSemanticsNode().boundsInWindow.top
            assertTrue("$matcher at $top px, below the notch ending at $notch px", top < notch)
        }
        screenshot("visualizer-full")
    }

    @Test
    fun slidingAtTheRightEdgeSetsTheBrightnessUntilFullScreenEnds() {
        open(VisualizerSize.Full)
        compose.waitUntil("full screen", 30_000) { geometry()?.let { it.height == it.rootHeight && !it.statusBar } == true }
        // between the buttons at the top and the arrow in the middle
        compose.onNodeWithTag("visualizer").performTouchInput {
            swipe(Offset(width - 8f, height * 0.4f), Offset(width - 8f, height * 0.2f), durationMillis = 400)
        }
        compose.waitUntil("a brightness of its own", 10_000) { brightness() > 0f }
        back()
        compose.waitUntil("the system's brightness again", 10_000) { brightness() == WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE }
    }

    private fun brightness(): Float {
        var b = 0f
        compose.activityRule.scenario.onActivity { b = it.window.attributes.screenBrightness }
        return b
    }

    @Test
    fun largeRunsFromTheTopBehindTheStatusBar() {
        open(VisualizerSize.Large)
        compose.waitUntil("the large visualizer", 30_000) {
            geometry()?.let { it.top == 0 && it.width == it.rootWidth && it.height < it.rootHeight && it.statusBar } == true
        }
        val notch = checkNotNull(geometry()).notch
        val back = compose.onNodeWithContentDescription("Close the player").fetchSemanticsNode().boundsInWindow
        assertTrue("back button at ${back.top} px, the notch ends at $notch px", back.top >= notch)
        screenshot("visualizer-large")
    }

    @Test
    fun inTheCoverItTakesTheCoversSquare() {
        open(VisualizerSize.InCover)
        compose.waitUntil("the visualizer in the cover", 30_000) {
            geometry()?.let { it.top > it.notch && it.width < it.rootWidth && abs(it.width - it.height) <= 1 } == true
        }
        val g = checkNotNull(geometry())
        val back = compose.onNodeWithContentDescription("Close the player").fetchSemanticsNode().boundsInWindow
        assertTrue("the picture at ${g.top} px starts above the title bar's end at ${back.bottom} px", g.top >= back.bottom)
        screenshot("visualizer-in-cover")
    }

    @Test
    fun theSizeButtonGrowsItAndBackLeavesFullScreenThenThePlayer() {
        open(VisualizerSize.InCover)
        compose.waitUntil("the visualizer in the cover", 30_000) { geometry()?.let { it.width < it.rootWidth } == true }
        compose.onNodeWithContentDescription("Larger").performSemanticsAction(SemanticsActions.OnClick)
        compose.waitUntil("large", 10_000) { geometry()?.let { it.top == 0 && it.width == it.rootWidth && it.statusBar } == true }
        compose.onNodeWithContentDescription("Larger").performSemanticsAction(SemanticsActions.OnClick)
        compose.waitUntil("full screen", 10_000) { geometry()?.let { it.height == it.rootHeight && !it.statusBar } == true }
        back()
        compose.waitUntil("large again", 10_000) { geometry()?.let { it.top == 0 && it.height < it.rootHeight && it.statusBar } == true }
        // out of full screen, Back leaves the player, back to where it was opened from
        back()
        compose.waitUntil("the player closed", 10_000) { geometry() == null }
    }

    private fun back() = compose.activityRule.scenario.onActivity { it.onBackPressedDispatcher.onBackPressed() }
}
