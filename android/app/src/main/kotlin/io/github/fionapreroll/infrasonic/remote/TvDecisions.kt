// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

// What TvControl decides, as pure functions with JVM tests (TvDecisionsTest): when it tries to reach a TV, and what a
// connected TV gets.

/** The next step of connecting to a TV. */
enum class ConnectStep {
    /** Try to reach the TV. */
    TRY,

    /** Wait for a network the user allowed, without sending anything. */
    WAIT,

    /** Give up: in a network the user did not allow after a tap there, or out of time. */
    GIVE_UP,
}

/**
 * Where nothing may go out ([allowed] false), a [tapped] "Play on" in a local network ([inLocalNetwork]) ends at once,
 * as the sheet asks first; a connection lost on the way waits for an allowed network until [timeUp].
 */
fun connectStep(allowed: Boolean, tapped: Boolean, inLocalNetwork: Boolean, timeUp: Boolean): ConnectStep = when {
    allowed -> ConnectStep.TRY
    (tapped && inLocalNetwork) || timeUp -> ConnectStep.GIVE_UP
    else -> ConnectStep.WAIT
}

/** What a TV gets as it connects: the relay again, the music on this phone, or the question for it. */
data class OnConnect(val relay: Boolean, val library: Boolean, val offerLibrary: Boolean)

/**
 * A TV that played through this phone gets the relay again while it runs ([relayRunning]); one the user let have the
 * music on this phone gets it; else, with songs here ([localSongs]), the user is asked once per TV while the app runs
 * ([asked]). Nothing without a tap the first time: a TV paired from a stranger's QR code gets no token unasked.
 */
fun onConnect(relayAllowed: Boolean, libraryAllowed: Boolean, relayRunning: Boolean, localSongs: Int, asked: Boolean) = OnConnect(
    relay = relayRunning && relayAllowed,
    library = libraryAllowed,
    offerLibrary = !libraryAllowed && localSongs > 0 && !asked,
)

/** When what played on the phone goes over to a TV just connected. */
enum class HandOverWhen { NOTHING, NOW, WITH_NEXT_STATE }

/**
 * A TV without a server cannot look the songs up yet, and one that takes the relay connects to it anew first: then
 * what plays goes over with its next state.
 */
fun handOverWhen(handing: Boolean, tvHasServer: Boolean, relayed: Boolean): HandOverWhen = when {
    !handing -> HandOverWhen.NOTHING
    !tvHasServer || relayed -> HandOverWhen.WITH_NEXT_STATE
    else -> HandOverWhen.NOW
}
