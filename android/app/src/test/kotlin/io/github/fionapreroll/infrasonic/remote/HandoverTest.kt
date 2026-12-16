// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import io.github.fionapreroll.infrasonic.core.ServerAuth
import io.github.fionapreroll.infrasonic.core.ServerProfile
import org.junit.Assert.assertEquals
import org.junit.Test

class HandoverTest {
    private fun profile(id: String, pin: String? = null, url: String = "https://$id") =
        ServerProfile(id, "Server $id", url, ServerAuth.ApiKey("key"), pin != null, pin)

    private val home = profile("home", pin = "aa")
    private val relay = profile("relay", pin = "bb", url = "https://192.168.1.20:45231")

    private fun of(
        handed: ServerProfile,
        phone: String,
        profiles: List<ServerProfile>,
        by: Map<String, String> = emptyMap(),
        hadServer: Boolean = profiles.isNotEmpty(),
    ) = Handover.of(handed, phone, profiles, by::get, hadServer)

    @Test
    fun anEmptyTvTakesItsFirstServerSilently() {
        assertEquals(Handover.First, of(relay, "owner", emptyList(), hadServer = false))
    }

    @Test
    fun aTvThatHadAServerAsksAlsoWhenItHasNoneLeft() {
        assertEquals(Handover.Ask, of(relay, "owner", emptyList(), hadServer = true))
    }

    @Test
    fun thePhoneThatHandedAProfileUpdatesItSilently() {
        // The relay at the phone's new address: same certificate, new URL and token.
        val moved = profile("relay-2", pin = "bb", url = "https://10.0.0.7:45231")
        assertEquals(Handover.Update(relay), of(moved, "owner", listOf(home, relay), mapOf("relay" to "owner")))
        assertEquals(Handover.Update(relay), of(relay, "owner", listOf(home, relay), mapOf("relay" to "owner")))
    }

    @Test
    fun aGuestPhoneCannotRepointAProfileOrAddOneSilently() {
        // The certificate of the TV's server is no secret: a guest who knows it still has to be asked.
        val repointed = profile("evil", pin = "aa", url = "https://203.0.113.9")
        assertEquals(Handover.Ask, of(repointed, "guest", listOf(home), mapOf("home" to "owner")))
        assertEquals(Handover.Ask, of(profile("guest-server"), "guest", listOf(home)))
        // A profile the user set up on the TV itself was handed by no phone.
        assertEquals(Handover.Ask, of(repointed, "owner", listOf(home)))
    }
}
