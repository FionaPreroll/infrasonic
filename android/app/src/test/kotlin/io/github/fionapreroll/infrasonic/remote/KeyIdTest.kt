// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class KeyIdTest {
    @Test
    fun onlyTheFormOfAKeyIdPasses() {
        assertTrue(isKeyId("0123456789abcdef".repeat(4)))
        assertFalse("upper case", isKeyId("0123456789ABCDEF".repeat(4)))
        assertFalse("too short", isKeyId("ab".repeat(31)))
        assertFalse("too long", isKeyId("ab".repeat(33)))
        assertFalse("not hex", isKeyId("zz".repeat(32)))
        assertFalse("empty", isKeyId(""))
    }
}
