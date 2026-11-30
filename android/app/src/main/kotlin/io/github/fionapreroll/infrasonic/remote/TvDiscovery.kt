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
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.net.Inet4Address
import java.net.InetAddress

/** How TVs with infrasonic announce themselves in the local network (mDNS / DNS-SD). */
const val SERVICE_TYPE = "_infrasonic._tcp"

/** The TXT record with the id of the TV's key. */
const val ID_ATTRIBUTE = "id"

/** A TV in the local network that announces its receiver: its name, the id of its key and where it listens. */
data class FoundTv(val name: String, val id: String, val address: String, val port: Int)

/**
 * The TVs in the local network, found with Android's NsdManager while someone looks ([start] and [stop] count). The
 * announcements are anyone's, so only their form is trusted: a TV is paired and connected by the id of its key.
 */
class TvDiscovery(context: Context) {
    private val nsd = context.getSystemService<NsdManager>()
    private val main = Handler(Looper.getMainLooper())
    private val _found = MutableStateFlow<List<FoundTv>>(emptyList())
    val found: StateFlow<List<FoundTv>> = _found.asStateFlow()

    private var users = 0
    private var discovery: NsdManager.DiscoveryListener? = null

    /** Android resolves one service at a time before API 34: the others wait here. */
    private val waiting = ArrayDeque<NsdServiceInfo>()
    private var resolving = false

    fun start() {
        if (users++ > 0 || nsd == null) return
        val listener = object : NsdManager.DiscoveryListener {
            override fun onServiceFound(serviceInfo: NsdServiceInfo) = onMain {
                if (waiting.size < MAX_TVS) waiting.addLast(serviceInfo)
                resolveNext()
            }

            override fun onServiceLost(serviceInfo: NsdServiceInfo) = onMain {
                _found.value = _found.value.filter { it.name != serviceInfo.serviceName.take(MAX_NAME) }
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

    fun stop() {
        if (--users > 0) return
        users = 0
        discovery?.let { runCatching { nsd?.stopServiceDiscovery(it) } }
        discovery = null
        waiting.clear()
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
                    if (discovery != null) found(serviceInfo)?.let { tv -> _found.value = (_found.value.filter { it.id != tv.id } + tv).take(MAX_TVS) }
                    resolveNext()
                }

                override fun onResolveFailed(serviceInfo: NsdServiceInfo, errorCode: Int) = onMain {
                    resolving = false
                    resolveNext()
                }
            },
        )
    }

    private fun found(info: NsdServiceInfo): FoundTv? {
        val id = info.attributes[ID_ATTRIBUTE]?.decodeToString()?.takeIf(::isKeyId) ?: return null
        val address = address(info)?.hostAddress ?: return null
        return FoundTv(info.serviceName.take(MAX_NAME), id, address, info.port)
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
        const val MAX_NAME = 64
    }
}

/** The id of a TV's key: SHA-256, 64 lowercase hex digits. */
fun isKeyId(s: String) = s.length == 64 && s.all { it in '0'..'9' || it in 'a'..'f' }
