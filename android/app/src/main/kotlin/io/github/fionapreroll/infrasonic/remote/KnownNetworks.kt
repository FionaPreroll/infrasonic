// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.location.LocationManager
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import androidx.annotation.MainThread
import androidx.annotation.RequiresApi
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import androidx.core.content.getSystemService
import androidx.core.location.LocationManagerCompat
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The local network the phone is in: Wi-Fi, with its name if Android tells it, or Ethernet. */
data class LocalNetwork(val network: Network, val wifi: Boolean, val name: String?)

/** A Wi-Fi the user let the phone look for TVs in: when, and with which TV, if pairing put it on the list. */
data class KnownNetwork(val name: String, val since: Long, val pairedWith: String?)

/** Whether Android tells the app the name of a Wi-Fi: it needs the location permission and location switched on. */
enum class NameAccess { GRANTED, LOCATION_OFF, NOT_GRANTED }

/**
 * The Wi-Fi networks in which the phone looks for its TVs, connects to them and opens the relay: in any other
 * network it sends nothing to TVs and listens for nothing, so that a hotspot (a train, a hotel) has nothing of it to
 * talk to. Pairing puts the Wi-Fi it happens in on the list; elsewhere "Play on …" asks first ([allowForNow],
 * [remember]). A Wi-Fi is known by its name, which Android gives only with the location permission ([access]):
 * without, every network asks. Mobile data never counts, nor does a VPN on its own: only Wi-Fi and Ethernet. Its
 * state belongs to the main thread.
 */
class KnownNetworks(private val app: Context) {
    private val prefs = app.getSharedPreferences("known_networks", Context.MODE_PRIVATE)
    private val cm = app.getSystemService<ConnectivityManager>()
    private val main = Handler(Looper.getMainLooper())

    private val _known = MutableStateFlow(read())
    val known: StateFlow<List<KnownNetwork>> = _known.asStateFlow()

    private val _here = MutableStateFlow<LocalNetwork?>(null)

    /** The local network the phone is in, the last one up if it is in two; null on mobile data alone. */
    val here: StateFlow<LocalNetwork?> = _here.asStateFlow()

    private val _allowed = MutableStateFlow(false)

    /** Whether the phone may talk to TVs where it is now. */
    val allowed: StateFlow<Boolean> = _allowed.asStateFlow()

    /** Networks allowed until the phone leaves them ("Only until I leave this Wi-Fi"). */
    private val forNow = mutableSetOf<Network>()

    /** The local networks up, in the order they came. */
    private val up = LinkedHashMap<Network, LocalNetwork>()
    private var callback: ConnectivityManager.NetworkCallback? = null

    /** The user chose to be asked in every Wi-Fi rather than give the location permission. */
    var askEveryTime: Boolean
        get() = prefs.getBoolean(ASK_EVERY_TIME, false)
        set(value) = prefs.edit { putBoolean(ASK_EVERY_TIME, value) }

    init {
        watch()
    }

    /**
     * Read the networks anew: after the location permission was given, and when the app comes to the front, as
     * Android hides a new Wi-Fi's name from an app in the background.
     */
    fun refresh() {
        main.post { watch() }
    }

    fun access(): NameAccess {
        val granted = ContextCompat.checkSelfPermission(app, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
        val location = app.getSystemService<LocationManager>()?.let(LocationManagerCompat::isLocationEnabled) ?: false
        return when {
            !granted -> NameAccess.NOT_GRANTED
            !location -> NameAccess.LOCATION_OFF
            else -> NameAccess.GRANTED
        }
    }

    /**
     * Put the Wi-Fi networks the phone is in on the list, [pairedWith] a TV or allowed by the user; one whose name
     * Android does not tell is allowed until the phone leaves it.
     */
    @MainThread
    fun remember(pairedWith: String? = null) {
        for (here in up.values) {
            val name = here.name
            if (name == null) {
                forNow += here.network
            } else if (_known.value.none { it.name == name }) {
                val (key, value) = stored(KnownNetwork(name, System.currentTimeMillis(), pairedWith))
                prefs.edit { putString(key, value) }
                _known.value = read()
            }
        }
        update()
    }

    /** Allow the networks the phone is in until it leaves them. */
    @MainThread
    fun allowForNow() {
        forNow += up.keys
        update()
    }

    /** The names of the Wi-Fi networks the phone is in, where Android tells them. */
    @MainThread
    fun names(): Set<String> = up.values.mapNotNull { it.name }.toSet()

    @MainThread
    fun forget(name: String) {
        prefs.edit { remove(stored(KnownNetwork(name, 0, null)).first) }
        _known.value = read()
        update()
    }

    private fun read(): List<KnownNetwork> = prefs.all.mapNotNull { (key, value) -> knownNetwork(key, value) }.sortedBy { it.since }

    private fun update() {
        val known = _known.value
        fun allowed(n: LocalNetwork) = isAllowed(listOf(n.network to n.name), known, forNow)
        // In two local networks the one to ask about is the one not allowed yet.
        _here.value = up.values.firstOrNull { !allowed(it) } ?: up.values.lastOrNull()
        // The discovery searches every local network at once: each of them has to be allowed.
        _allowed.value = isAllowed(up.values.map { it.network to it.name }, known, forNow)
    }

    /** Follow Wi-Fi and Ethernet networks, with the Wi-Fi's name where Android gives it ([NetworkCapabilities]). */
    private fun watch() {
        val cm = cm ?: return
        // The networks stay as they are until the new callback reports them anew, with their names where Android
        // tells them now: an app coming to the front must not close what is open for a moment. The old callback goes
        // only once the new one watches, so that no network is lost in between unseen.
        val old = callback
        val cb = if (Build.VERSION.SDK_INT >= 31) Watcher(ConnectivityManager.NetworkCallback.FLAG_INCLUDE_LOCATION_INFO) else Watcher()
        callback = cb
        val request = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET)
            // A home network need not reach the internet. A VPN is left out: it shows the transport under it too.
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        val watching = runCatching { cm.registerNetworkCallback(request, cb) }.isSuccess
        when {
            watching -> old?.let { runCatching { cm.unregisterNetworkCallback(it) } }
            // The one before watches on.
            old != null -> callback = old
            // Nothing watches: nothing counts as allowed.
            else -> {
                up.clear()
                update()
            }
        }
    }

    /** What Android says about the local networks; from 12 on with the Wi-Fi's name, which it otherwise leaves out. */
    private inner class Watcher : ConnectivityManager.NetworkCallback {
        constructor() : super()

        @RequiresApi(31)
        constructor(flags: Int) : super(flags)

        override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
            val wifi = caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)
            val read = if (wifi) wifiName(caps) else null
            main.post {
                if (callback !== this) return@post
                val old = up[network]
                // A network keeps its Wi-Fi: Android hides the name in the background, which makes it no other.
                val name = read ?: old?.name
                if (old?.wifi == wifi && old.name == name) return@post
                up[network] = LocalNetwork(network, wifi, name)
                update()
            }
        }

        override fun onLost(network: Network) {
            // From any callback, also one replaced meanwhile: a network that is gone stays gone.
            main.post {
                up.remove(network)
                forNow -= network
                update()
            }
        }
    }

    /** The Wi-Fi's name, null where Android does not tell it (no location permission, location off). */
    @Suppress("DEPRECATION") // WifiManager.connectionInfo is how Android before 12 tells the name.
    private fun wifiName(caps: NetworkCapabilities): String? {
        val ssid = if (Build.VERSION.SDK_INT >= 31) {
            (caps.transportInfo as? WifiInfo)?.ssid
        } else {
            runCatching { app.getSystemService<WifiManager>()?.connectionInfo?.ssid }.getOrNull()
        }
        return wifiName(ssid)
    }

    private companion object {
        const val ASK_EVERY_TIME = "ask_every_time"
    }
}

/**
 * The one rule: the phone may talk to TVs if it is in a local network and in each of its local [networks] (with their
 * Wi-Fi names where Android tells them) the user allowed it until the phone leaves it ([forNow]), or it is a Wi-Fi on
 * the [known] list. On mobile data alone never.
 */
internal fun <N> isAllowed(networks: List<Pair<N, String?>>, known: List<KnownNetwork>, forNow: Set<N>): Boolean =
    networks.isNotEmpty() && networks.all { (network, name) -> network in forNow || (name != null && known.any { it.name == name }) }

/** What Android says for a Wi-Fi's name it does not tell (WifiManager.UNKNOWN_SSID). */
private const val UNKNOWN_SSID = "<unknown ssid>"

/** Before a Wi-Fi's name in the preferences: when it was put on the list, a space, and the TV paired there, if any. */
private const val KNOWN = "wifi:"

/** [network] as it is kept: its key and value in the preferences. */
internal fun stored(network: KnownNetwork): Pair<String, String> =
    KNOWN + network.name to "${network.since} ${network.pairedWith.orEmpty()}"

/** The known Wi-Fi kept under [key], if that is one. */
internal fun knownNetwork(key: String, value: Any?): KnownNetwork? {
    if (!key.startsWith(KNOWN) || value !is String || key.length == KNOWN.length) return null
    val since = value.substringBefore(' ').toLongOrNull() ?: 0
    return KnownNetwork(key.removePrefix(KNOWN), since, value.substringAfter(' ', "").takeIf { it.isNotEmpty() })
}

/**
 * The name of a Wi-Fi as Android tells it ([WifiInfo.getSSID]): in quotes, or as hex digits if it is no text, which
 * stay as they are; null where Android does not tell it.
 */
internal fun wifiName(ssid: String?): String? {
    if (ssid == null || ssid == UNKNOWN_SSID || ssid.isBlank() || ssid == "\"\"") return null
    return if (ssid.length >= 2 && ssid.startsWith('"') && ssid.endsWith('"')) ssid.substring(1, ssid.length - 1) else ssid
}
