// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class KnownNetworksTest {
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
