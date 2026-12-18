// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class KnownNetworksTest {
    @Test
    fun thePhoneTalksToTvsOnlyInAllowedNetworks() {
        val home = KnownNetwork("Home", 1, "TV")
        // Mobile data alone, or no network.
        assertFalse(isAllowed<String>(null, null, listOf(home), emptySet()))
        // A known Wi-Fi, and one that is not.
        assertTrue(isAllowed("net 1", "Home", listOf(home), emptySet()))
        assertFalse(isAllowed("net 1", "Hotel guests", listOf(home), emptySet()))
        // A Wi-Fi whose name Android does not tell is never known, only allowed until the phone leaves it.
        assertFalse(isAllowed("net 1", null, listOf(home), emptySet()))
        assertTrue(isAllowed("net 1", null, listOf(home), setOf("net 1")))
        assertFalse(isAllowed("net 2", null, listOf(home), setOf("net 1")))
        assertTrue(isAllowed("net 2", "Hotel guests", emptyList(), setOf("net 2")))
    }

    @Test
    fun aWifiIsKnownByTheNameAndroidTells() {
        assertEquals("Home", wifiName("\"Home\""))
        assertEquals("Café \"Ost\"", wifiName("\"Café \"Ost\"\""))
        // A name that is no text comes as hex digits.
        assertEquals("c3a4ff", wifiName("c3a4ff"))
        // Without the location permission, or with location off, Android does not tell it: no Wi-Fi is known then.
        assertNull(wifiName("<unknown ssid>"))
        assertNull(wifiName(null))
        assertNull(wifiName(""))
        assertNull(wifiName("\"\""))
    }

    @Test
    fun knownNetworksAreKeptWithWhenAndHow() {
        val paired = KnownNetwork("FRITZ!Box 7590 ZX", 1_765_000_000_000, "Living room TV")
        val allowed = KnownNetwork("wifi: with a space", 1_765_100_000_000, null)
        for (network in listOf(paired, allowed)) {
            val (key, value) = stored(network)
            assertEquals(network, knownNetwork(key, value))
        }
        // Other preferences are no networks.
        assertNull(knownNetwork("ask_every_time", true))
        assertNull(knownNetwork("wifi:", "1 "))
    }
}
