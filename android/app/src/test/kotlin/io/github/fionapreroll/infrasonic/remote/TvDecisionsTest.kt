// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import org.junit.Assert.assertEquals
import org.junit.Test

class TvDecisionsTest {
    @Test
    fun nothingGoesOutWhereTheUserDidNotAllowIt() {
        assertEquals(ConnectStep.TRY, connectStep(allowed = true, tapped = true, inLocalNetwork = true, timeUp = false))
        // A tap in an unknown Wi-Fi ends at once: "Play on …" asks there first.
        assertEquals(ConnectStep.GIVE_UP, connectStep(allowed = false, tapped = true, inLocalNetwork = true, timeUp = false))
        // A lost connection waits for an allowed network, e.g. until the app reads the Wi-Fi's name again.
        assertEquals(ConnectStep.WAIT, connectStep(allowed = false, tapped = false, inLocalNetwork = true, timeUp = false))
        // On mobile data a tap waits for a Wi-Fi too.
        assertEquals(ConnectStep.WAIT, connectStep(allowed = false, tapped = true, inLocalNetwork = false, timeUp = false))
        assertEquals(ConnectStep.GIVE_UP, connectStep(allowed = false, tapped = false, inLocalNetwork = false, timeUp = true))
    }

    @Test
    fun aTvGetsOnlyWhatTheUserLetItHave() {
        // Paired and nothing allowed yet: no token, but the question, once.
        assertEquals(OnConnect(relay = false, library = false, offerLibrary = true), onConnect(false, false, true, 12, asked = false))
        assertEquals(OnConnect(relay = false, library = false, offerLibrary = false), onConnect(false, false, true, 12, asked = true))
        // No songs here: nothing to ask about.
        assertEquals(OnConnect(relay = false, library = false, offerLibrary = false), onConnect(false, false, true, 0, asked = false))
        // Allowed before: the relay again while it runs, the music without asking.
        assertEquals(OnConnect(relay = true, library = true, offerLibrary = false), onConnect(true, true, true, 12, asked = false))
        assertEquals(OnConnect(relay = false, library = true, offerLibrary = false), onConnect(true, true, false, 12, asked = false))
    }

    @Test
    fun whatPlaysGoesOverOnceTheTvCanLookItUp() {
        assertEquals(HandOverWhen.NOTHING, handOverWhen(handing = false, tvHasServer = true, relayed = false))
        assertEquals(HandOverWhen.NOW, handOverWhen(handing = true, tvHasServer = true, relayed = false))
        assertEquals(HandOverWhen.WITH_NEXT_STATE, handOverWhen(handing = true, tvHasServer = false, relayed = false))
        assertEquals(HandOverWhen.WITH_NEXT_STATE, handOverWhen(handing = true, tvHasServer = true, relayed = true))
    }
}
