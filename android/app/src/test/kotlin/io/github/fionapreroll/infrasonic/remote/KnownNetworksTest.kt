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
        val home = listOf(KnownNetwork("Home", 1, "TV"))
        fun wifi(network: String, name: String?, secured: Boolean? = true) = SeenNetwork(network, name, secured)
        // Mobile data alone, or no network.
        assertFalse(isAllowed<String>(emptyList(), home, emptySet()))
        // A known Wi-Fi, and one that is not.
        assertTrue(isAllowed(listOf(wifi("net 1", "Home")), home, emptySet()))
        assertFalse(isAllowed(listOf(wifi("net 1", "Hotel guests")), home, emptySet()))
        // A Wi-Fi whose name Android does not tell is never known, only allowed until the phone leaves it.
        assertFalse(isAllowed(listOf(wifi("net 1", null)), home, emptySet()))
        assertTrue(isAllowed(listOf(wifi("net 1", null)), home, setOf("net 1")))
        assertFalse(isAllowed(listOf(wifi("net 2", null)), home, setOf("net 1")))
        assertTrue(isAllowed(listOf(wifi("net 2", "Hotel guests")), emptyList(), setOf("net 2")))
        // An open Wi-Fi with a known name is somebody else's: anyone can open one. Nor does one count whose security
        // Android does not tell.
        assertFalse(isAllowed(listOf(wifi("net 3", "Home", secured = false)), home, emptySet()))
        assertFalse(isAllowed(listOf(wifi("net 3", "Home", secured = null)), home, emptySet()))
        assertTrue(isAllowed(listOf(wifi("net 3", "Home", secured = false)), home, setOf("net 3")))
        // In two local networks at once (Wi-Fi and Ethernet), the search reaches both: both have to be allowed.
        assertFalse(isAllowed(listOf(wifi("net 1", "Home"), wifi("net 2", null, null)), home, emptySet()))
        assertTrue(isAllowed(listOf(wifi("net 1", "Home"), wifi("net 2", null, null)), home, setOf("net 2")))
    }

    @Test
    fun anAddressBelongsToTheNetworkOfItsPrefix() {
        val own = byteArrayOf(192.toByte(), 168.toByte(), 178.toByte(), 23)
        assertTrue(inPrefix(own, 24, byteArrayOf(192.toByte(), 168.toByte(), 178.toByte(), 40)))
        assertFalse(inPrefix(own, 24, byteArrayOf(192.toByte(), 168.toByte(), 1, 40)))
        assertTrue(inPrefix(own, 20, byteArrayOf(192.toByte(), 168.toByte(), 191.toByte(), 1)))
        assertFalse(inPrefix(own, 20, byteArrayOf(192.toByte(), 168.toByte(), 192.toByte(), 1)))
        // Another family never.
        assertFalse(inPrefix(own, 24, ByteArray(16)))
    }

    @Test
    fun onlyAWifiWithAPasswordCountsAsSecured() {
        assertEquals(null, securityType(-1))
        assertEquals(false, securityType(0)) // open
        assertEquals(false, securityType(1)) // WEP
        assertEquals(false, securityType(6)) // OWE, "enhanced open"
        assertEquals(true, securityType(2)) // WPA/WPA2 personal
        assertEquals(true, securityType(4)) // WPA3 personal
        assertEquals(true, securityType(3)) // enterprise
        assertTrue(securedByCapabilities("[WPA2-PSK-CCMP][RSN-PSK-CCMP][ESS]"))
        assertTrue(securedByCapabilities("[RSN-SAE-CCMP][ESS]"))
        assertTrue(securedByCapabilities("[WPA2-EAP-CCMP][ESS]"))
        assertTrue(securedByCapabilities("[WPA2-EAP/SHA1-CCMP][RSN-EAP/SHA1-CCMP][ESS]"))
        assertTrue(securedByCapabilities("[RSN-PSK+SAE-CCMP][ESS]"))
        assertTrue(securedByCapabilities("[RSN-FT/PSK-CCMP][ESS]"))
        assertTrue(securedByCapabilities("[WAPI-WAPI-PSK-SMS4][ESS]"))
        assertTrue(securedByCapabilities("[WAPI-WAPI-CERT-SMS4][ESS]"))
        assertFalse(securedByCapabilities("[ESS]"))
        assertFalse(securedByCapabilities("[WEP][ESS]"))
        // OWE encrypts but lets anyone in, also the open side of a transition network.
        assertFalse(securedByCapabilities("[RSN-OWE-CCMP][ESS]"))
        assertFalse(securedByCapabilities("[RSN-OWE_TRANSITION-CCMP][ESS]"))
    }

    @Test
    fun aPairingTheUserStartedAllowsTheNetworkOfTheTv() {
        val home = listOf(KnownNetwork("Home", 1, "TV"))
        fun wifi(network: String, name: String?, secured: Boolean? = true) = SeenNetwork(network, name, secured)
        // After a fresh install, in the TV's Wi-Fi: that one.
        assertEquals("net 1", forPairing(listOf(wifi("net 1", "Home")), "net 1", emptyList(), emptySet()))
        // The TV's address in no network the phone knows of: the one not allowed yet.
        assertEquals("net 2", forPairing(listOf(wifi("net 1", "Home"), wifi("net 2", "Flat")), null, home, emptySet()))
        // Known already: nothing more to allow, the pairing goes ahead.
        assertEquals("net 1", forPairing(listOf(wifi("net 1", "Home")), null, home, emptySet()))
        // Mobile data alone: nowhere to pair.
        assertNull(forPairing<String>(emptyList(), null, home, emptySet()))
        // The TV in one network, another one up and not allowed: the search would reach that one too.
        assertNull(forPairing(listOf(wifi("net 1", "Flat"), wifi("net 2", null, null)), "net 1", home, emptySet()))
        assertEquals("net 1", forPairing(listOf(wifi("net 1", "Flat"), wifi("net 2", null, null)), "net 1", home, setOf("net 2")))
    }

    @Test
    fun aWifiTakenOffTheListIsNoLongerAllowedThere() {
        val home = listOf(KnownNetwork("Home", 1, "TV"))
        val here = listOf(SeenNetwork("net 1", "Home", true), SeenNetwork("net 2", null, null))
        // Allowed by the list, then off it: also not for now, while the other network stays allowed for now.
        val kept = keptAfterForget(setOf("net 1", "net 2"), here, "Home")
        assertEquals(setOf("net 2"), kept)
        assertFalse(isAllowed(here, emptyList(), kept))
        assertTrue(isAllowed(here, home, kept))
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

    @Test
    fun aWifisNameIsShownCleanedAndNeverEmpty() {
        // The core's rule stands in here: it drops what hides itself or turns the text around.
        val clean = { name: String -> name.filterNot { it == '\u202e' || it == '\u001b' } }
        assertEquals("Home", shownWifi("Home", clean))
        assertEquals("Homeevil", shownWifi("Home\u202eevil", clean))
        // Nothing left to see: the bytes, so that two such networks still read differently.
        assertEquals("e280ae", shownWifi("\u202e", clean))
        assertEquals("e280ae1b", shownWifi("\u202e\u001b", clean))
    }
}
