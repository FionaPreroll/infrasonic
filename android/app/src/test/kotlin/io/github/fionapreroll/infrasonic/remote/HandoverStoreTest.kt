// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import android.content.SharedPreferences
import io.github.fionapreroll.infrasonic.core.ServerAuth
import io.github.fionapreroll.infrasonic.core.ServerProfile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HandoverStoreTest {
    @Test
    fun aForgottenPhoneHandsNothingSilentlyAnyMore() {
        val store = HandoverStore(MemoryPrefs())
        store.remember("relay", "owner")
        store.remember("home", "owner")
        store.remember("guest-server", "guest")
        store.forget("owner")
        assertNull(store.handedBy("relay"))
        assertNull(store.handedBy("home"))
        assertEquals("guest", store.handedBy("guest-server"))
        // Paired again, it is a new phone to the TV: its next handover asks.
        assertEquals(Handover.Ask, Handover.of(relayProfile, "owner", listOf(relayProfile), store::handedBy, store.hadServer))
    }

    @Test
    fun aTvRemembersThatItHadAServer() {
        val prefs = MemoryPrefs()
        assertFalse(HandoverStore(prefs).hadServer)
        HandoverStore(prefs).remember("relay", "owner")
        assertTrue(HandoverStore(prefs).hadServer)
        val other = MemoryPrefs()
        HandoverStore(other).hadServer = true
        assertTrue(HandoverStore(other).hadServer)
        assertEquals(Handover.Ask, Handover.of(relayProfile, "owner", emptyList(), HandoverStore(other)::handedBy, HandoverStore(other).hadServer))
    }

    private val relayProfile = ServerProfile("relay", "Relay", "https://192.168.1.20:45231", ServerAuth.ApiKey("key"), true, "bb")
}

/** SharedPreferences in memory, for tests on the JVM. */
private class MemoryPrefs : SharedPreferences {
    private val values = mutableMapOf<String, Any?>()

    override fun getAll(): Map<String, *> = values.toMap()
    override fun getString(key: String, defValue: String?) = values[key] as String? ?: defValue
    @Suppress("UNCHECKED_CAST")
    override fun getStringSet(key: String, defValues: Set<String>?) = values[key] as Set<String>? ?: defValues
    override fun getInt(key: String, defValue: Int) = values[key] as Int? ?: defValue
    override fun getLong(key: String, defValue: Long) = values[key] as Long? ?: defValue
    override fun getFloat(key: String, defValue: Float) = values[key] as Float? ?: defValue
    override fun getBoolean(key: String, defValue: Boolean) = values[key] as Boolean? ?: defValue
    override fun contains(key: String) = key in values
    override fun registerOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener) = Unit
    override fun unregisterOnSharedPreferenceChangeListener(listener: SharedPreferences.OnSharedPreferenceChangeListener) = Unit

    override fun edit(): SharedPreferences.Editor = object : SharedPreferences.Editor {
        private val changes = mutableMapOf<String, Any?>()
        private val removed = mutableSetOf<String>()
        private var clear = false

        private fun change(key: String, value: Any?): SharedPreferences.Editor {
            changes[key] = value
            return this
        }

        override fun putString(key: String, value: String?) = change(key, value)
        override fun putStringSet(key: String, values: Set<String>?) = change(key, values)
        override fun putInt(key: String, value: Int) = change(key, value)
        override fun putLong(key: String, value: Long) = change(key, value)
        override fun putFloat(key: String, value: Float) = change(key, value)
        override fun putBoolean(key: String, value: Boolean) = change(key, value)
        override fun remove(key: String): SharedPreferences.Editor {
            removed += key
            return this
        }
        override fun clear(): SharedPreferences.Editor {
            clear = true
            return this
        }
        override fun commit(): Boolean {
            if (clear) values.clear()
            removed.forEach { values.remove(it) }
            values.putAll(changes)
            return true
        }
        override fun apply() {
            commit()
        }
    }
}
