// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic

import android.content.Intent
import android.os.SystemClock
import androidx.test.core.app.ActivityScenario
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.remote.RelayService
import io.github.fionapreroll.infrasonic.ui.MainActivity
import org.junit.After
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith

/**
 * The relay for TVs stays switched on: Android ends it with the app on an update and with the phone on a restart,
 * and it starts again with the app and after either, until it is switched off.
 */
@RunWith(AndroidJUnit4::class)
class RelayRestartTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @After
    fun switchOff() {
        RelayService.stop(context)
    }

    @Test
    fun theRelayStartsAgainUntilItIsSwitchedOff() {
        ActivityScenario.launch(MainActivity::class.java).use {
            RelayService.start(context)
            until("the relay") { RelayService.isRunning.value }
            // Switched on, but no TV of this phone's was reached: nothing listens.
            assertNull(Graph.core.relayPort())

            // Android ends it, as with the app's process on an update; the app's next start brings it back.
            context.stopService(Intent(context, RelayService::class.java))
            until("the relay to stop") { !RelayService.isRunning.value }
            it.recreate()
            until("the relay with the app") { RelayService.isRunning.value }

            // And so does the update itself.
            context.stopService(Intent(context, RelayService::class.java))
            until("the relay to stop again") { !RelayService.isRunning.value }
            RelayService.Restart().onReceive(context, Intent(Intent.ACTION_MY_PACKAGE_REPLACED))
            until("the relay after the update") { RelayService.isRunning.value }

            RelayService.stop(context)
            until("the relay switched off") { !RelayService.isRunning.value }
            assertFalse(Graph.prefs.relay.value)
        }
    }

    private fun until(what: String, condition: () -> Boolean) {
        val end = SystemClock.uptimeMillis() + 30_000
        while (!condition()) {
            check(SystemClock.uptimeMillis() < end) { "waited in vain for $what" }
            Thread.sleep(50)
        }
    }
}
