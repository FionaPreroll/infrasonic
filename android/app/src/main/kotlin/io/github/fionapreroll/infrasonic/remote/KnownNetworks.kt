// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import android.Manifest
import android.annotation.SuppressLint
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
import io.github.fionapreroll.infrasonic.core.shownName
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.net.InetAddress

/** The local network the phone is in: Wi-Fi, with its name if Android tells it, or Ethernet. */
data class LocalNetwork(val network: Network, val wifi: Boolean, val name: String?, val secured: Boolean? = null) {
    /** Only a Wi-Fi with a password can be known for good: anyone can open a network of the same name. */
    val rememberable: Boolean get() = name != null && secured == true

    internal val seen: SeenNetwork<Network> get() = SeenNetwork(network, name, secured)
}

/** The network a pairing reaches its TV through ([KnownNetworks.allowForPairing]), and whether it was allowed for it alone. */
data class PairingAllowance(val network: Network, val added: Boolean)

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

    /** The local network the phone is in; in two, the one not allowed yet, which "Play on …" asks about. Null on mobile data alone. */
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
     * Put [network] on the list, [pairedWith] a TV or allowed by the user: the one asked about ([here]) unless named.
     * One without a password, or whose name Android does not tell, is allowed only until the phone leaves it.
     */
    @MainThread
    fun remember(pairedWith: String? = null, network: Network? = null) {
        val here = up[network ?: _here.value?.network ?: return] ?: return
        val name = here.name
        if (name == null || !here.rememberable) {
            forNow += here.network
        } else {
            if (_known.value.none { it.name == name }) {
                val (key, value) = stored(KnownNetwork(name, System.currentTimeMillis(), pairedWith))
                prefs.edit { putString(key, value) }
                _known.value = read()
            }
            // On the list it is allowed by the list alone: taken off it, it is no longer allowed ([forget]).
            forNow -= here.network
        }
        update()
    }

    /** Allow the network asked about ([here]) until the phone leaves it. */
    @MainThread
    fun allowForNow() {
        _here.value?.let { forNow += it.network }
        update()
    }

    /**
     * A pairing the user started, with the TV reached through [network] (or, unknown, the network asked about): that
     * network is allowed until the phone leaves it, before anything goes to the TV. Returns the network allowed for
     * it, and whether it was allowed for the pairing alone, to [withdraw] if the pairing fails; null where there is
     * none. [allowed] tells whether the phone may talk to TVs then (not on mobile data alone, nor in a second local
     * network not allowed).
     */
    @MainThread
    fun allowForPairing(network: Network?): PairingAllowance? {
        val target = forPairing(up.values.map { it.seen }, network, _known.value, forNow) ?: return null
        // A network allowed already (on the list, or until the phone leaves it) stays as it was.
        val added = up[target]?.let { !isAllowed(listOf(it.seen), _known.value, forNow) } == true && forNow.add(target)
        update()
        return PairingAllowance(target, added)
    }

    /** Take back what [allowForPairing] allowed, for a pairing that failed. */
    @MainThread
    fun withdraw(network: Network) {
        forNow -= network
        update()
    }

    /** The local network through which the phone reaches [address]: the one with that address in its prefix. */
    @MainThread
    fun networkOf(address: InetAddress): Network? {
        val cm = cm ?: return null
        return up.keys.firstOrNull { network ->
            cm.getLinkProperties(network)?.linkAddresses.orEmpty().any { inPrefix(it.address.address, it.prefixLength, address.address) }
        }
    }

    /** The names of the Wi-Fi networks the phone is in, where Android tells them. */
    @MainThread
    fun names(): Set<String> = up.values.mapNotNull { it.name }.toSet()

    /** Take [name] off the list: in a Wi-Fi of that name the phone is no longer allowed, also not for now. */
    @MainThread
    fun forget(name: String) {
        prefs.edit { remove(stored(KnownNetwork(name, 0, null)).first) }
        _known.value = read()
        forNow.retainAll(keptAfterForget(forNow, up.values.map { it.seen }, name))
        update()
    }

    private fun read(): List<KnownNetwork> = prefs.all.mapNotNull { (key, value) -> knownNetwork(key, value) }.sortedBy { it.since }

    private fun update() {
        val known = _known.value
        fun allowed(n: LocalNetwork) = isAllowed(listOf(n.seen), known, forNow)
        // In two local networks the one to ask about is the one not allowed yet.
        _here.value = up.values.firstOrNull { !allowed(it) } ?: up.values.lastOrNull()
        // The discovery searches every local network at once: each of them has to be allowed.
        _allowed.value = isAllowed(up.values.map { it.seen }, known, forNow)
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
            watching -> {
                old?.let { runCatching { cm.unregisterNetworkCallback(it) } }
                // A network lost while the callbacks changed hands is reported to neither: the new one watches now, so
                // one Android has no capabilities for any more is gone. The others stay, reported yet or not.
                main.post {
                    if (callback === cb && up.keys.removeAll { cm.getNetworkCapabilities(it) == null }) {
                        forNow.retainAll(up.keys)
                        update()
                    }
                }
            }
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
            val readSecured = if (wifi) secured(caps) else null
            main.post {
                if (callback !== this) return@post
                val old = up[network]
                // A network keeps its Wi-Fi: Android hides the name in the background, which makes it no other.
                val name = read ?: old?.name
                val secured = readSecured ?: old?.secured
                if (old?.wifi == wifi && old.name == name && old.secured == secured) return@post
                up[network] = LocalNetwork(network, wifi, name, secured)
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

    /**
     * Whether the Wi-Fi asks for a password (WPA, WPA2, WPA3, also with a server); an open one or one with WEP does not
     * count. Null where Android does not tell: from 12 on with the connection, before from the networks around, which
     * also need the location permission.
     */
    @SuppressLint("MissingPermission") // The scan results are read only with the location permission, checked here.
    @Suppress("DEPRECATION") // WifiManager.connectionInfo and scanResults are how Android before 12 tells it.
    private fun secured(caps: NetworkCapabilities): Boolean? {
        if (Build.VERSION.SDK_INT >= 31) {
            return securityType((caps.transportInfo as? WifiInfo)?.currentSecurityType ?: return null)
        }
        if (access() != NameAccess.GRANTED) return null
        val wifi = app.getSystemService<WifiManager>() ?: return null
        return runCatching {
            val bssid = wifi.connectionInfo?.bssid ?: return@runCatching null
            wifi.scanResults.firstOrNull { it.BSSID == bssid }?.capabilities?.let(::securedByCapabilities)
        }.getOrNull()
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

/** A local network as the rule sees it: the network, its Wi-Fi name and whether it has a password, where known. */
internal data class SeenNetwork<N>(val network: N, val name: String?, val secured: Boolean?)

/**
 * The one rule: the phone may talk to TVs if it is in a local network and in each of its local [networks] the user
 * allowed it until the phone leaves it ([forNow]), or it is a Wi-Fi with a password whose name is on the [known] list.
 * An open Wi-Fi of a known name does not count: anyone can open one. On mobile data alone never.
 */
internal fun <N> isAllowed(networks: List<SeenNetwork<N>>, known: List<KnownNetwork>, forNow: Set<N>): Boolean =
    networks.isNotEmpty() &&
        networks.all { n -> n.network in forNow || (n.name != null && n.secured == true && known.any { it.name == n.name }) }

/**
 * The network a pairing the user started allows until the phone leaves it: the TV's [network] if it is one of the
 * local [networks], else the first one not allowed. Null where the phone could not talk to TVs even then: on mobile
 * data alone, or with another local network up that is not allowed.
 */
internal fun <N> forPairing(networks: List<SeenNetwork<N>>, network: N?, known: List<KnownNetwork>, forNow: Set<N>): N? {
    val target = network?.takeIf { n -> networks.any { it.network == n } }
        ?: networks.firstOrNull { !isAllowed(listOf(it), known, forNow) }?.network
        ?: networks.firstOrNull()?.network
        ?: return null
    return target.takeIf { isAllowed(networks, known, forNow + it) }
}

/** What stays allowed until the phone leaves it once the Wi-Fi [name] is taken off the list: no network of that name. */
internal fun <N> keptAfterForget(forNow: Set<N>, networks: List<SeenNetwork<N>>, name: String): Set<N> =
    forNow.filterTo(mutableSetOf()) { n -> networks.none { it.network == n && it.name == name } }

/** Whether [address] lies in the prefix of [prefixLength] bits of [own], both of the same family. */
internal fun inPrefix(own: ByteArray, prefixLength: Int, address: ByteArray): Boolean {
    if (own.size != address.size || prefixLength !in 0..own.size * 8) return false
    for (bit in 0 until prefixLength) {
        val mask = 0x80 ushr (bit % 8)
        if ((own[bit / 8].toInt() and mask) != (address[bit / 8].toInt() and mask)) return false
    }
    return true
}

/** Android's security type of a Wi-Fi (WifiInfo.SECURITY_TYPE_*): open, OWE ("enhanced open") and WEP are no password. */
internal fun securityType(type: Int): Boolean? = when (type) {
    -1 -> null // SECURITY_TYPE_UNKNOWN
    0, 1, 6 -> false // OPEN, WEP, OWE
    else -> true
}

/**
 * The capabilities of a scan result, e.g. "[WPA2-PSK-CCMP][RSN-PSK-CCMP][ESS]": whether one of its parts asks for a
 * password or an account by its key management, the field after the protocol (PSK, SAE, EAP, …). WEP counts as none,
 * and so does OWE ("[RSN-OWE-CCMP]", also the open side of a transition network), which encrypts but lets anyone in.
 */
internal fun securedByCapabilities(capabilities: String): Boolean =
    Regex("\\[([^\\]]*)]").findAll(capabilities).any { part ->
        val fields = part.groupValues[1].split('-')
        // The key management follows the protocol, for WAPI in two fields ("[WAPI-WAPI-PSK-SMS4]"); no cipher starts so.
        fields.size >= 2 && fields[0] in PROTOCOLS &&
            fields.drop(1).flatMap { it.split('+', '/') }.any { m -> KEYED.any(m::startsWith) }
    }

/** The protocols in a scan result's parts that can ask for a password, and the key management that does. */
private val PROTOCOLS = setOf("WPA", "WPA2", "RSN", "WAPI")
private val KEYED = listOf("PSK", "SAE", "EAP", "CERT", "FILS", "DPP", "SUITE_B")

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

/**
 * A Wi-Fi's name as the app shows it: without the characters that hide themselves or turn the text around them,
 * and cut to a name's length, by the core's rule for names from outside ([clean]). Anyone in range chooses a
 * network's name. One with nothing left to see is shown as its bytes in hex digits, as Android does for a name
 * that is no text. Networks are still told apart by the name as Android tells it ([wifiName]).
 */
internal fun shownWifi(name: String, clean: (String) -> String = ::shownName): String =
    clean(name).ifBlank { name.toByteArray().joinToString("") { "%02x".format(it) } }
