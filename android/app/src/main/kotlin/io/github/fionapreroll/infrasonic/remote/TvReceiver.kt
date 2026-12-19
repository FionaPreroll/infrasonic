// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Network
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.provider.Settings
import android.util.Log
import androidx.core.content.getSystemService
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
import io.github.fionapreroll.infrasonic.core.Infrasonic
import io.github.fionapreroll.infrasonic.core.PairedPhone
import io.github.fionapreroll.infrasonic.core.ServerProfile
import io.github.fionapreroll.infrasonic.core.TvEqualizerCommand
import io.github.fionapreroll.infrasonic.core.TvEvent
import io.github.fionapreroll.infrasonic.core.TvException
import io.github.fionapreroll.infrasonic.core.TvListener
import io.github.fionapreroll.infrasonic.core.logMessage
import io.github.fionapreroll.infrasonic.core.shownName
import io.github.fionapreroll.infrasonic.core.tvProtocolVersions
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.playback.EqLevels
import io.github.fionapreroll.infrasonic.playback.PlaybackService
import io.github.fionapreroll.infrasonic.playback.reason
import io.github.fionapreroll.infrasonic.ui.MainActivity
import io.github.fionapreroll.infrasonic.ui.Routes
import io.github.fionapreroll.infrasonic.ui.openRoute
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import java.net.Inet4Address

/**
 * On a TV: the receiver that paired phones control the player through, from the app's start while it runs, announced
 * in the local network. Pairing is open only while the pairing panel shows its code.
 */
class TvReceiver(private val app: Context, private val core: Infrasonic, private val scope: CoroutineScope) : TvListener {
    private val _code = MutableStateFlow<String?>(null)

    /** The code to show while a phone may pair. */
    val code: StateFlow<String?> = _code.asStateFlow()

    private val _phones = MutableStateFlow<List<PairedPhone>>(emptyList())
    val phones: StateFlow<List<PairedPhone>> = _phones.asStateFlow()

    /** A phone asks for the visualizer over the screen (true) or for the player (false), until the player does it. */
    val visualizer = MutableStateFlow<Boolean?>(null)

    /** A server a phone handed over, until the user takes it or not. Another handover meanwhile does not replace it. */
    val server = MutableStateFlow<HandedServer?>(null)

    private val handovers = HandoverStore(app)

    var name: String = ""
        private set
    private var port = 0

    /** Keeps the playback service bound, so that it plays in the foreground what phones start while the app is closed. */
    private var service: ListenableFuture<MediaController>? = null

    fun start() {
        // The model where nothing of the name could be shown, so that phones never list an empty name.
        name = Settings.Global.getString(app.contentResolver, Settings.Global.DEVICE_NAME)?.let(::shownName)?.takeIf { it.isNotBlank() } ?: Build.MODEL
        scope.launch {
            // The same port as last time where it is free, so that phones that know the address find the TV again.
            val started = runCatching { core.tvStart(name, PORT.toUShort(), this@TvReceiver) }
                .recoverCatching { core.tvStart(name, 0u, this@TvReceiver) }
            started.onSuccess { p ->
                port = p.toInt()
                _phones.value = core.tvPhones()
                announce()
                // A TV whose user set up a server, also one deleted later, takes no first server silently.
                scope.launch { Graph.servers.profiles.collect { if (it.isNotEmpty()) handovers.hadServer = true } }
                // Phones show and change the equalizer of what the TV plays on.
                scope.launch { Graph.equalizer.state.collect { core.tvSetEqualizer(it.toTv()) } }
                service = MediaController.Builder(app, SessionToken(app, ComponentName(app, PlaybackService::class.java))).buildAsync()
            }.onFailure { Log.w("infrasonic", "the TV receiver does not run: ${(it as? TvException)?.reason() ?: it}") }
        }
    }

    /**
     * Announce the TV in the local network: with its name and the id of its key while pairing is open, so that a phone
     * can offer it, otherwise under a neutral name with a fresh tag its paired phones recognize
     * (crates/remote/src/discovery.rs). The tag changes every hour and with the network, so that a device that only
     * listens cannot follow the TV by it.
     */
    private fun announce() {
        val nsd = app.getSystemService<NsdManager>() ?: return
        val changed = MutableSharedFlow<Unit>(extraBufferCapacity = 1)
        app.getSystemService<ConnectivityManager>()?.registerDefaultNetworkCallback(
            object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    changed.tryEmit(Unit)
                }
            },
        )
        scope.launch {
            var registered: NsdManager.RegistrationListener? = null
            while (true) {
                val open = code.value != null
                registered?.let { runCatching { nsd.unregisterService(it) } }
                registered = announcement(open)?.let { info -> registration().also { nsd.registerService(info, NsdManager.PROTOCOL_DNS_SD, it) } }
                withTimeoutOrNull(ANNOUNCE_MS) {
                    merge(code.map { (it != null) != open }.filter { it }, changed).first()
                }
            }
        }
    }

    private fun announcement(open: Boolean): NsdServiceInfo? {
        val info = NsdServiceInfo().apply {
            serviceType = SERVICE_TYPE
            port = this@TvReceiver.port
        }
        if (open) {
            info.serviceName = name
            info.setAttribute(ID_ATTRIBUTE, core.tvId() ?: return null)
        } else {
            val tag = core.tvTag() ?: return null
            info.serviceName = HIDDEN_NAME
            info.setAttribute(NONCE_ATTRIBUTE, tag.nonce)
            info.setAttribute(TAG_ATTRIBUTE, tag.hash)
        }
        info.setAttribute(VERSIONS_ATTRIBUTE, tvProtocolVersions())
        return info
    }

    private fun registration() = object : NsdManager.RegistrationListener {
        override fun onRegistrationFailed(serviceInfo: NsdServiceInfo, errorCode: Int) {
            Log.w("infrasonic", "the TV is not announced: $errorCode")
        }

        override fun onUnregistrationFailed(serviceInfo: NsdServiceInfo, errorCode: Int) = Unit
        override fun onServiceRegistered(serviceInfo: NsdServiceInfo) = Unit
        override fun onServiceUnregistered(serviceInfo: NsdServiceInfo) = Unit
    }

    /** Let one phone pair while the code shows. */
    fun openPairing() {
        _code.value = runCatching { core.tvOpenPairing() }.getOrNull()
    }

    fun closePairing() {
        core.tvClosePairing()
        _code.value = null
    }

    fun forget(phone: PairedPhone) {
        runCatching { core.tvForgetPhone(phone.id) }
        handovers.forget(phone.id)
        _phones.value = core.tvPhones()
    }

    /** Where phones reach this TV: its IPv4 address in the local network and the port. */
    fun address(): Pair<String, Int>? {
        val cm = app.getSystemService<ConnectivityManager>() ?: return null
        val ip = cm.getLinkProperties(cm.activeNetwork)?.linkAddresses
            ?.map { it.address }
            ?.firstOrNull { it is Inet4Address && !it.isLoopbackAddress }
            ?.hostAddress ?: return null
        return (ip to port).takeIf { port != 0 }
    }

    /** The link for the QR code: a phone's camera opens it in the app, which pairs with this TV only. */
    fun link(code: String): String? = address()?.let { (ip, _) -> runCatching { core.tvPairingLink(ip, code) }.getOrNull() }

    /** Take the server a phone handed over, or not. */
    fun answerServer(take: Boolean) {
        val handed = server.value ?: return
        server.value = null
        if (!take) return
        val profile = handed.profile
        handovers.remember(profile.id, handed.phone)
        Graph.servers.save(profile)
        scope.launch { Graph.servers.select(profile.id) }
    }

    /** A server [phone] handed over: taken at once or asked for on the TV ([Handover]). */
    private suspend fun handed(phone: String, profile: ServerProfile) {
        val profiles = Graph.servers.profiles.value
        if (profiles.isNotEmpty()) handovers.hadServer = true
        when (val h = Handover.of(profile, phone, profiles, handovers::handedBy, handovers.hadServer)) {
            is Handover.Update -> {
                Graph.servers.save(profile.copy(id = h.old.id, name = h.old.name))
                if (Graph.servers.activeId.value == h.old.id) Graph.servers.connectActive()
            }
            Handover.First -> {
                handovers.remember(profile.id, phone)
                Graph.servers.save(profile)
                Graph.servers.select(profile.id)
            }
            Handover.Ask -> {
                // The question on screen stays as it is: what the user agrees to is what they read.
                if (server.value != null) {
                    logMessage("info", "a server handed over while the TV asks about another one is not taken")
                    return
                }
                val phoneName = _phones.value.find { it.id == phone }?.name ?: phone
                val replaces = profiles.find { it.id == profile.id }?.name
                server.value = HandedServer(profile, phone, phoneName, replaces)
            }
        }
    }

    override fun onTvEvent(event: TvEvent) {
        scope.launch {
            when (event) {
                is TvEvent.Pairing -> _code.value = event.code
                is TvEvent.PhonesChanged -> _phones.value = core.tvPhones()
                is TvEvent.Server -> handed(event.phone, event.profile)
                is TvEvent.PresetLibraryChanged -> Graph.presetLibrary.reload()
                is TvEvent.ShowVisualizer -> visualizer.value = event.on
                is TvEvent.PhonePlays -> comeToFront()
                is TvEvent.Equalizer -> equalizer(event.command)
            }
        }
    }

    /** A phone changes the equalizer; the change comes back to it with the new state. */
    private fun equalizer(c: TvEqualizerCommand) {
        val eq = Graph.equalizer
        when (c) {
            is TvEqualizerCommand.Enable -> eq.setEnabled(c.on)
            is TvEqualizerCommand.Preset -> eq.selectPreset(c.id)
            is TvEqualizerCommand.Levels -> eq.setLevels(EqLevels(c.preamp, c.gains))
            is TvEqualizerCommand.Save -> eq.savePreset(c.name)
            is TvEqualizerCommand.Delete -> eq.deletePreset(c.id)
        }
    }

    /**
     * A phone starts playing here while the app is not on screen: it comes to the front with the player. Android 10
     * and later let only the music play (the user opens the app), as they keep apps in the background from opening.
     */
    private fun comeToFront() {
        if (ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) return
        openRoute.tryEmit(Routes.NOW)
        runCatching { app.startActivity(Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            .onFailure { logMessage("info", "the app does not come to the front: $it") }
    }

    private companion object {
        /** Where the TV listens if it can; any free port if not. */
        const val PORT = 47_321

        /** A new tag at least this often (limits::ANNOUNCE_EVERY). */
        const val ANNOUNCE_MS = 60 * 60_000L
    }
}
