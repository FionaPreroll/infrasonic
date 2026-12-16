// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import android.content.Context
import android.content.SharedPreferences
import androidx.core.content.edit
import io.github.fionapreroll.infrasonic.core.ServerProfile

/**
 * Whether a TV takes a server a paired phone hands it without asking. Silently only from the phone that handed that
 * profile first (a phone's relay after its address changed), or the very first server of a TV that never had one;
 * every other handover asks on the TV. So a guest's phone, paired once, cannot point the TV's server elsewhere.
 */
sealed interface Handover {
    /** Replace [old], the same profile from the same phone, keeping its id and name. */
    data class Update(val old: ServerProfile) : Handover

    /** The TV's first server. */
    data object First : Handover

    /** Ask on the TV. */
    data object Ask : Handover

    companion object {
        fun of(
            profile: ServerProfile,
            phone: String,
            profiles: List<ServerProfile>,
            handedBy: (profileId: String) -> String?,
            hadServer: Boolean,
        ): Handover {
            val old = profiles.find { it.id == profile.id } ?: profile.pinnedCertificate?.let { pin ->
                profiles.find { it.pinnedCertificate == pin }
            }
            return when {
                old != null && handedBy(old.id) == phone -> Update(old)
                profiles.isEmpty() && !hadServer -> First
                else -> Ask
            }
        }
    }
}

/** A server [phone] (called [phoneName]) handed over, to be asked about on the TV; [replaces] names the TV's profile it would replace. */
data class HandedServer(val profile: ServerProfile, val phone: String, val phoneName: String, val replaces: String?)

/** Which phone handed which profile, and whether this TV ever had a server. */
class HandoverStore(private val prefs: SharedPreferences) {
    constructor(context: Context) : this(context.getSharedPreferences("tv_handover", Context.MODE_PRIVATE))

    fun handedBy(profileId: String): String? = prefs.getString(BY + profileId, null)

    /** [phone] handed [profileId], or the user took it from that phone on the TV. */
    fun remember(profileId: String, phone: String) = prefs.edit { putString(BY + profileId, phone).putBoolean(HAD, true) }

    var hadServer: Boolean
        get() = prefs.getBoolean(HAD, false)
        set(value) = prefs.edit { putBoolean(HAD, value) }

    /** A forgotten phone hands nothing silently any more, also after it paired again. */
    fun forget(phone: String) = prefs.edit {
        prefs.all.filter { (k, v) -> k.startsWith(BY) && v == phone }.keys.forEach { remove(it) }
    }

    private companion object {
        const val BY = "by."
        const val HAD = "had_server"
    }
}
