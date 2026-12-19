// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import androidx.core.content.getSystemService
import io.github.fionapreroll.infrasonic.core.PairedTv
import io.github.fionapreroll.infrasonic.core.TvTag
import io.github.fionapreroll.infrasonic.core.shownName
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.net.Inet4Address
import java.net.InetAddress

/** How TVs with infrasonic announce themselves in the local network (mDNS / DNS-SD). */
const val SERVICE_TYPE = "_infrasonic._tcp"

/** The TXT record with the id of the TV's key, there only while pairing is open. */
const val ID_ATTRIBUTE = "id"

/** The TXT records of a TV with pairing closed: a nonce and a hash its paired phones recognize (TvTag). */
const val NONCE_ATTRIBUTE = "n"
const val TAG_ATTRIBUTE = "t"

/**
 * The TXT record with the protocol versions the TV speaks, such as "1-2" (tvProtocolVersions); TVs before version 2
 * have none. Not authenticated, like the rest: only to tell the user something, the hello inside TLS decides.
 */
const val VERSIONS_ATTRIBUTE = "v"

/** The name a TV announces itself by while pairing is closed. */
const val HIDDEN_NAME = "infrasonic"

/** A TV in the local network that announces its receiver: its name, the id of its key and where it listens. */
data class FoundTv(val name: String, val id: String, val address: String, val port: Int)

/**
 * The TVs in the local network, found with Android's NsdManager while someone looks ([start] and [stop] count) and the
 * network is one the user allowed ([allow]). The announcements are anyone's, so only their form is trusted: a TV is
 * paired and connected by the id of its key.
 */
class TvDiscovery(context: Context, private val paired: (TvTag) -> PairedTv?) {
    private val nsd = context.getSystemService<NsdManager>()
    private val main = Handler(Looper.getMainLooper())
    private val _found = MutableStateFlow<List<FoundTv>>(emptyList())
    val found: StateFlow<List<FoundTv>> = _found.asStateFlow()

    /** The TV id behind each service name found: a TV's name is not its service's while pairing is closed. */
    private val services = mutableMapOf<String, String>()

    private var users = 0
    private var discovery: NsdManager.DiscoveryListener? = null

    /** Android resolves one service at a time before API 34: the others wait here. */
    private val waiting = ArrayDeque<NsdServiceInfo>()
    private var resolving = false

    /** Whether the phone may look in the network it is in ([KnownNetworks]): until then [start] only counts. */
    private var allowed = false

    fun start() {
        users++
        begin()
    }

    fun stop() {
        if (--users > 0) return
        users = 0
        end()
    }

    /** Look for TVs only while [on]: the phone sends nothing in a network the user did not allow. */
    fun allow(on: Boolean) {
        allowed = on
        if (on) begin() else end()
    }

    private fun begin() {
        if (users == 0 || !allowed || discovery != null || nsd == null) return
        val listener = object : NsdManager.DiscoveryListener {
            override fun onServiceFound(serviceInfo: NsdServiceInfo) = onMain {
                if (discovery !== this) return@onMain
                if (waiting.size < MAX_TVS) waiting.addLast(serviceInfo)
                resolveNext()
            }

            override fun onServiceLost(serviceInfo: NsdServiceInfo) = onMain {
                if (discovery !== this) return@onMain
                val id = services.remove(serviceInfo.serviceName) ?: return@onMain
                _found.value = _found.value.filter { it.id != id }
            }

            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) = onMain {
                Log.w("infrasonic", "no TV discovery: $errorCode")
                if (discovery === this) discovery = null
            }

            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) = Unit
            override fun onDiscoveryStarted(serviceType: String) = Unit
            override fun onDiscoveryStopped(serviceType: String) = Unit
        }
        discovery = listener
        nsd.discoverServices(SERVICE_TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
    }

    private fun end() {
        discovery?.let { runCatching { nsd?.stopServiceDiscovery(it) } }
        discovery = null
        waiting.clear()
        services.clear()
        _found.value = emptyList()
    }

    /** Where the TV with the key [id] was found, if it was. */
    fun find(id: String): FoundTv? = _found.value.find { it.id == id }

    private fun onMain(block: () -> Unit) {
        main.post(block)
    }

    @Suppress("DEPRECATION") // registerServiceInfoCallback is API 34 and keeps watching; one answer is enough here.
    private fun resolveNext() {
        if (resolving || discovery == null) return
        val info = waiting.removeFirstOrNull() ?: return
        resolving = true
        nsd?.resolveService(
            info,
            object : NsdManager.ResolveListener {
                override fun onServiceResolved(serviceInfo: NsdServiceInfo) = onMain {
                    resolving = false
                    if (discovery != null) found(serviceInfo)?.let { tv ->
                        if (services.size < MAX_TVS) services[serviceInfo.serviceName] = tv.id
                        _found.value = (_found.value.filter { it.id != tv.id } + tv).take(MAX_TVS)
                    }
                    resolveNext()
                }

                override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) = onMain {
                    resolving = false
                    resolveNext()
                }
            },
        )
    }

    /** A TV open for pairing by its name and id, or one of this phone's by its tag; nothing else. */
    private fun found(info: NsdServiceInfo): FoundTv? {
        val address = address(info)?.hostAddress ?: return null
        info.attributes[ID_ATTRIBUTE]?.decodeToString()?.takeIf(::isKeyId)?.let { id ->
            // Anyone in the network can announce a name: no direction override in the pairing list.
            return FoundTv(shownName(info.serviceName), id, address, info.port)
        }
        val nonce = info.attributes[NONCE_ATTRIBUTE]?.decodeToString() ?: return null
        val hash = info.attributes[TAG_ATTRIBUTE]?.decodeToString() ?: return null
        val tv = paired(TvTag(nonce, hash)) ?: return null
        return FoundTv(tv.name, tv.id, address, info.port)
    }

    /** An IPv4 address if there is one: IPv6 ones from mDNS are often link-local, which need the interface too. */
    @Suppress("DEPRECATION")
    private fun address(info: NsdServiceInfo): InetAddress? =
        if (Build.VERSION.SDK_INT >= 34) {
            info.hostAddresses.firstOrNull { it is Inet4Address } ?: info.hostAddresses.firstOrNull { !it.isLinkLocalAddress }
        } else {
            info.host?.takeIf { it is Inet4Address || !it.isLinkLocalAddress }
        }

    private companion object {
        const val MAX_TVS = 32
    }
}

/** The id of a TV's key: SHA-256, 64 lowercase hex digits. */
fun isKeyId(s: String) = s.length == 64 && s.all { it in '0'..'9' || it in 'a'..'f' }
