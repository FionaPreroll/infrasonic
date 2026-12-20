// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.core.content.edit
import androidx.core.content.getSystemService
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.Infrasonic
import io.github.fionapreroll.infrasonic.core.PairedTv
import io.github.fionapreroll.infrasonic.core.PlayState
import io.github.fionapreroll.infrasonic.core.PlayerCommand
import io.github.fionapreroll.infrasonic.core.PresetChange
import io.github.fionapreroll.infrasonic.core.RemoteEvent
import io.github.fionapreroll.infrasonic.core.RemoteListener
import io.github.fionapreroll.infrasonic.core.ServerProfile
import io.github.fionapreroll.infrasonic.core.TvException
import io.github.fionapreroll.infrasonic.core.TvLink
import io.github.fionapreroll.infrasonic.core.TvRefusal
import io.github.fionapreroll.infrasonic.core.TvRemote
import io.github.fionapreroll.infrasonic.core.TvVisualizerCommand
import io.github.fionapreroll.infrasonic.core.logMessage
import io.github.fionapreroll.infrasonic.core.shownName
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.playback.PlayerController
import io.github.fionapreroll.infrasonic.playback.reason
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import java.net.InetAddress

/** Where this phone plays. */
sealed interface PlayingOn {
    data object Here : PlayingOn

    /** Connecting to [tv], the first time or again after the connection was lost ([lost] says why). */
    data class Connecting(val tv: PairedTv, val lost: String? = null) : PlayingOn

    data class Tv(val tv: PairedTv, val remote: TvRemote) : PlayingOn
}

/**
 * The phone as the remote of a TV that plays: pairing, the connection, and playback moving between phone and TV with
 * its queue and position. While connected, [PlayerController] shows and controls the TV. A lost connection (another
 * Wi-Fi, the TV or the phone asleep) is tried again, sooner when the network changes, for [GIVE_UP_MS].
 */
class TvControl(private val app: Context, private val core: Infrasonic, private val player: PlayerController, private val scope: CoroutineScope) {
    /** The Wi-Fi networks in which the phone talks to TVs; anywhere else it neither looks, connects nor listens. */
    val networks = KnownNetworks(app)
    val discovery = TvDiscovery(app) { tag -> core.remoteFindTv(tag) }
    private val addresses = app.getSharedPreferences("remote", Context.MODE_PRIVATE)
    private val main = Handler(Looper.getMainLooper())

    private val _on = MutableStateFlow<PlayingOn>(PlayingOn.Here)
    val on: StateFlow<PlayingOn> = _on.asStateFlow()

    /** The TV that plays, connected. */
    val remote: TvRemote? get() = (_on.value as? PlayingOn.Tv)?.remote

    /** Name of the TV the phone plays on (also while connecting again), for "Showing on …". */
    private val _tvName = MutableStateFlow<String?>(null)
    val tvName: StateFlow<String?> = _tvName.asStateFlow()

    private val _tvs = MutableStateFlow(core.remoteTvs())
    val tvs: StateFlow<List<PairedTv>> = _tvs.asStateFlow()

    /** The TV's visualizer: the preset on screen and whether it is held. */
    private val _visualizer = MutableStateFlow<Pair<String?, Boolean>>(null to false)
    val visualizer: StateFlow<Pair<String?, Boolean>> = _visualizer.asStateFlow()

    /** The equalizer of the TV that plays, connected, once it reported one (an older app does not). */
    private val _equalizer = MutableStateFlow<RemoteEqualizer?>(null)
    val equalizer: StateFlow<RemoteEqualizer?> = _equalizer.asStateFlow()

    /** A TV that has no server yet, connected: the phone offers it its own, once per TV while the app runs. */
    val offerServer = MutableStateFlow<PairedTv?>(null)
    private val offered = mutableSetOf<String>()

    /**
     * A connected TV that may play the music on this phone: asked once per TV while the app runs, as a TV paired
     * from a stranger's QR code should not get it without a tap. What the user allowed is kept per TV.
     */
    val offerLibrary = MutableStateFlow<PairedTv?>(null)
    private val libraryAsked = mutableSetOf<String>()

    /** A pairing link from a QR code, waiting for the user. */
    val link = MutableStateFlow<TvLink?>(null)

    /** What played here, for a TV that cannot look songs up yet: it goes over once the TV has a server. */
    private var pending: HandOver? = null

    private data class HandOver(val ids: List<String>, val index: Int, val position: Double, val playing: Boolean)

    private var job: Job? = null

    /** Counts connections, so that what an old one reports is not taken for the current one's. */
    private var generation = 0
    private val networkChanged = MutableSharedFlow<Unit>(extraBufferCapacity = 1)

    init {
        takeOverAllowed()
        watchNetwork()
        scope.launch {
            networks.allowed.collect { allowed ->
                // The Rust library refuses pairing, connections and the relay itself where not allowed, and closes it.
                core.remoteSetNetworkAllowed(allowed)
                discovery.allow(allowed)
            }
        }
        // Android tells the Wi-Fi's name only to an app in front: read it again there, and let the relay read it on
        // its own while it runs.
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) {
                networks.refresh()
                RelayService.refresh(app)
            }
        })
    }

    /**
     * Once: what TVs were allowed moves from this app's preferences to the Rust library, which keeps it with them. What
     * could not be moved stays in the preferences for the next start, and does not count until then.
     */
    private fun takeOverAllowed() {
        val kept = mutableSetOf<String>()
        var moved = false
        for (tv in core.remoteTvs()) {
            val relay = addresses.getBoolean(RELAYED + tv.id, false)
            val library = addresses.getBoolean(LIBRARY + tv.id, false)
            if (!relay && !library) continue
            runCatching { core.remoteAllowTv(tv.id, relay.takeIf { it }, library.takeIf { it }) }
                .onSuccess { moved = true }
                .onFailure {
                    kept += tv.id
                    logMessage("warn", "what ${tv.name} may have stays in the preferences: $it")
                }
        }
        // The keys of TVs moved, and of TVs no longer paired.
        val done = addresses.all.keys.filter {
            (it.startsWith(RELAYED) || it.startsWith(LIBRARY)) && it.substringAfter(':') !in kept
        }
        if (done.isNotEmpty()) addresses.edit { done.forEach(::remove) }
        if (moved) _tvs.value = core.remoteTvs()
    }

    /** Take [name] off the list of known Wi-Fi networks; a TV connected in it is let go, and plays on. */
    fun forgetNetwork(name: String) {
        if (networks.names().contains(name)) release()
        networks.forget(name)
    }

    /**
     * Pair with the TV at [address] and [port] with the [code] it shows; with [id] (from its link) only that TV. Pairing
     * is the user's own doing, also from a TV's link in a Wi-Fi not allowed yet: the network the TV is reached through
     * is allowed for it, and goes on the list of known ones once paired, if it has a password ([networks]).
     */
    suspend fun pair(address: String, port: Int, code: String, id: String?): PairedTv {
        // The network the TV is reached through, also with two up.
        val network = runCatching { networks.networkOf(InetAddress.getByName(address)) }.getOrNull()
        val allowance = networks.allowForPairing(network)
        // Set at once: the Rust library refuses until it hears, and the collector above runs later.
        core.remoteSetNetworkAllowed(networks.allowed.value)
        val tv = try {
            if (!networks.allowed.value) throw TvException.Invalid(notAllowedHere())
            try {
                core.remotePair(address, port.toUShort(), code, deviceName(), id)
            } catch (e: TvException.Invalid) {
                // Left the network meanwhile: said in the user's words, not the library's.
                throw if (networks.allowed.value) e else TvException.Invalid(notAllowedHere())
            }
        } catch (e: Exception) {
            allowance?.takeIf { it.added }?.let { networks.withdraw(it.network) }
            core.remoteSetNetworkAllowed(networks.allowed.value)
            throw e
        }
        // The network allowed for the pairing, also where the TV's address is in no local prefix; on the list, if it has
        // a password, it is allowed by the list alone.
        networks.remember(pairedWith = tv.name, network = allowance?.network ?: network)
        remember(tv.id, address, port)
        _tvs.value = core.remoteTvs()
        return tv
    }

    /** Why the phone does not talk to TVs where it is, as the user reads it. */
    private fun notAllowedHere(): String = when (val name = networks.here.value?.name) {
        null -> app.getString(if (networks.here.value == null) R.string.no_local_network else R.string.remote_network_not_allowed)
        else -> app.getString(R.string.remote_unknown_network, shownWifi(name))
    }

    fun forget(tv: PairedTv) {
        if (playingOn()?.id == tv.id) release()
        runCatching { core.remoteForgetTv(tv.id) }
        // What the TV was allowed goes with it in the Rust library.
        addresses.edit { remove(tv.id) }
        _tvs.value = core.remoteTvs()
    }

    /**
     * Hand the connected [tv] this phone's server: directly (an API key or a salted token, never a password), or
     * [viaRelay], where the TV plays through this phone and gets a token for the relay alone ([RelayService]).
     */
    fun handServer(tv: PairedTv, profile: ServerProfile, viaRelay: Boolean) {
        val remote = remote ?: return
        runCatching { if (viaRelay) RelayService.handOver(remote) else remote.useServer(profile) }
            .onSuccess { allow(tv, relay = viaRelay) }
            .onFailure { player.say((it as? TvException)?.reason() ?: it.toString()) }
    }

    /** Note what the user let [tv] have: kept with the TV in the Rust library and forgotten with it. */
    private fun allow(tv: PairedTv, relay: Boolean? = null, library: Boolean? = null) {
        runCatching { core.remoteAllowTv(tv.id, relay, library) }.onFailure { logMessage("info", "what ${tv.name} may have: $it") }
        _tvs.value = core.remoteTvs()
    }

    /** [tv] as the phone keeps it now, with what it was allowed since it was handed around. */
    private fun current(tv: PairedTv): PairedTv = _tvs.value.find { it.id == tv.id } ?: tv

    /** Play on [tv] from now on: what plays here goes over, at the same song and second. */
    fun playOn(tv: PairedTv) {
        if (playingOn()?.id == tv.id) return
        release()
        connect(tv, handOver = true)
    }

    /** Play here again: the TV's queue comes back to the phone at the same song and second, and the TV pauses. */
    fun playHere() {
        val remote = remote ?: return release()
        val queue = remote.queue()
        val st = remote.state()
        val playing = st.state == PlayState.PLAYING || st.state == PlayState.BUFFERING
        val position = player.positionNow()
        runCatching { remote.command(PlayerCommand.Pause) }
        release()
        if (queue.isEmpty()) return
        player.setQueue(queue.map { it.song }, st.index?.toInt() ?: 0, position)
        if (playing) player.command(PlayerCommand.Play)
    }

    /** The TV played on last, else the first one paired: the widget's TV button plays there. */
    val lastTv: PairedTv? get() = tvs.value.let { tvs -> tvs.find { it.id == addresses.getString(LAST, null) } ?: tvs.firstOrNull() }

    /** The widget's TV button: back here while a TV plays or connects, else on [lastTv]. */
    fun toggle() {
        if (playingOn() != null) playHere() else lastTv?.let(::playOn)
    }

    /** Let go of the TV, which plays on; the phone shows its own player again. */
    fun disconnect() = release()

    fun visualizer(command: TvVisualizerCommand) {
        runCatching { remote?.visualizer(command) }
    }

    /** Show the visualizer over the TV's screen, if the settings say so. */
    fun showVisualizer() {
        if (Graph.prefs.tvVisualizer.value) runCatching { remote?.showVisualizer(true) }
    }

    /** Stars and skips of presets count on the TV too (it keeps its own library). */
    fun presetsChanged(changes: List<PresetChange>) {
        if (remote == null) return
        for (c in changes) {
            when (c) {
                is PresetChange.Favorite -> visualizer(TvVisualizerCommand.Favorite(c.id, c.on))
                is PresetChange.Skip -> visualizer(TvVisualizerCommand.Skip(c.id, c.on))
                else -> {}
            }
        }
    }

    private fun playingOn(): PairedTv? = when (val on = _on.value) {
        is PlayingOn.Here -> null
        is PlayingOn.Connecting -> on.tv
        is PlayingOn.Tv -> on.tv
    }

    private fun release() {
        generation++
        job?.cancel()
        job = null
        remote?.disconnect()
        if (player.onTv) player.useTv(null)
        _on.value = PlayingOn.Here
        _tvName.value = null
        _visualizer.value = null to false
        equalizer(null, null)
        offerServer.value = null
        offerLibrary.value = null
        pending = null
    }

    private fun connect(tv: PairedTv, handOver: Boolean, lost: String? = null) {
        val gen = ++generation
        job?.cancel()
        addresses.edit { putString(LAST, tv.id) }
        _on.value = PlayingOn.Connecting(tv, lost)
        _tvName.value = tv.name
        equalizer(null, null)
        job = scope.launch {
            discovery.start()
            try {
                val end = System.currentTimeMillis() + GIVE_UP_MS
                var wait = FIRST_WAIT_MS
                while (true) {
                    // Not in a network the user allowed: nothing goes out there, not even an attempt. A tap there ends
                    // at once ("Play on …" asks first); a connection lost on the way waits for an allowed network, e.g.
                    // until the app is in front again and reads the Wi-Fi's name.
                    val step = connectStep(
                        allowed = networks.allowed.value,
                        tapped = handOver && lost == null,
                        inLocalNetwork = networks.here.value != null,
                        timeUp = System.currentTimeMillis() > end,
                    )
                    if (step == ConnectStep.GIVE_UP) {
                        release()
                        player.say(app.getString(R.string.remote_unknown_network, tv.name))
                        return@launch
                    }
                    if (step == ConnectStep.WAIT) {
                        _on.value = PlayingOn.Connecting(tv, app.getString(R.string.remote_network_not_allowed))
                        withTimeoutOrNull((end - System.currentTimeMillis()).coerceAtLeast(1)) { networks.allowed.first { it } }
                        continue
                    }
                    val result = runCatching { open(tv, gen) }
                    val remote = result.getOrNull()
                    if (remote != null) {
                        connected(tv, remote, handOver, gen)
                        return@launch
                    }
                    val e = result.exceptionOrNull()
                    if (e is CancellationException) throw e
                    logMessage("info", "TV ${tv.name}: $e")
                    if (e is TvException.Refused || System.currentTimeMillis() > end) {
                        giveUp(e)
                        return@launch
                    }
                    val why = if (e is TvException) e.reason() else app.getString(R.string.remote_not_found, tv.name)
                    _on.value = PlayingOn.Connecting(tv, why)
                    withTimeoutOrNull(wait) { networkChanged.first() }
                    wait = (wait * 2).coerceAtMost(LAST_WAIT_MS)
                }
            } finally {
                discovery.stop()
            }
        }
    }

    /** Connect to [tv] where it was found or last seen; null if it is neither. */
    private suspend fun open(tv: PairedTv, gen: Int): TvRemote? {
        // A TV just switched on needs a moment to be found again.
        val found = discovery.find(tv.id) ?: withTimeoutOrNull(FIND_MS) {
            discovery.found.first { list -> list.any { it.id == tv.id } }
        }?.let { discovery.find(tv.id) }
        val (address, port) = found?.let { it.address to it.port } ?: lastSeen(tv.id) ?: return null
        val remote = core.remoteConnect(tv.id, address, port.toUShort(), Listener(gen))
        remember(tv.id, address, port)
        return remote
    }

    private suspend fun connected(tv: PairedTv, remote: TvRemote, handOver: Boolean, gen: Int) {
        if (gen != generation) return remote.disconnect()
        val handing = if (handOver && player.queue.value.isNotEmpty()) {
            HandOver(player.queue.value.map { it.song.id }, player.state.value?.index?.toInt() ?: 0, player.positionNow(), player.isPlaying)
                .also { player.command(PlayerCommand.Pause) }
        } else {
            null
        }
        player.useTv(remote)
        _on.value = PlayingOn.Tv(tv, remote)
        _visualizer.value = remote.visualizerPreset() to remote.visualizerHeld()
        equalizer(tv, remote)
        // A TV that played through this phone before gets the relay again, as the phone's address may have changed.
        // The first time takes a tap in the offer ([offerServer]): a TV paired from a stranger's QR code gets no
        // token without one. The TV takes it without asking only from the phone that handed it first, or as its
        // very first server (ServerHandover.kt); else it asks.
        val allowed = current(tv)
        val plan = onConnect(allowed.relay, allowed.library, RelayService.isRunning.value, Graph.local.songs.value, tv.id in libraryAsked)
        if (plan.library) handLibrary(remote)
        if (plan.offerLibrary) {
            libraryAsked += tv.id
            offerLibrary.value = tv
        }
        if (gen != generation) return
        val relayed = plan.relay && runCatching { RelayService.handOver(remote) }
            .onFailure { logMessage("info", "relay for ${tv.name}: $it") }
            .isSuccess
        if (!relayed) offerServerTo(tv, remote)
        // A TV without a server cannot look the songs up yet, and one that takes the relay connects anew first: then
        // they go over with its next state.
        when (handOverWhen(handing != null, remote.server() != null, relayed)) {
            HandOverWhen.NOTHING -> {}
            HandOverWhen.WITH_NEXT_STATE -> pending = handing
            HandOverWhen.NOW -> handing?.let { handOver(remote, it) }
        }
    }

    /** The answer to [offerLibrary]: [allow] the connected [tv] the music on this phone from now on, or not now. */
    fun answerLibrary(tv: PairedTv, allow: Boolean) {
        offerLibrary.value = null
        val on = _on.value as? PlayingOn.Tv ?: return
        if (!allow || on.tv.id != tv.id) return
        allow(tv, library = true)
        val gen = generation
        scope.launch { if (gen == generation) handLibrary(on.remote) }
    }

    /** Let the TV play the music on this phone through the relay, which starts for it if it is off. */
    private suspend fun handLibrary(remote: TvRemote) {
        if (Graph.local.songs.value == 0) return
        if (!RelayService.isRunning.value) {
            runCatching { RelayService.startForLibrary(app) }.onFailure { return logMessage("info", "relay for the library: $it") }
            withTimeoutOrNull(RELAY_MS) { RelayService.isRunning.first { it } } ?: return
        }
        runCatching { core.remoteUseLibrary(remote) }.onFailure { logMessage("info", "library for the TV: $it") }
    }

    private fun handOver(remote: TvRemote, h: HandOver) {
        runCatching { remote.handOver(h.ids, h.index.toUInt(), h.position, h.playing) }
            .onSuccess { showVisualizer() }
            .onFailure { player.say((it as? TvException)?.reason() ?: it.toString()) }
    }

    private fun offerServerTo(tv: PairedTv, remote: TvRemote) {
        if (remote.server() == null && offered.add(tv.id)) offerServer.value = tv
    }

    private fun giveUp(e: Throwable?) {
        val name = playingOn()?.name.orEmpty()
        release()
        val forgotten = (e as? TvException.Refused)?.refusal == TvRefusal.UNKNOWN_PHONE
        player.say(app.getString(if (forgotten) R.string.remote_forgotten else R.string.remote_lost, name))
    }

    /** What a connection reports; [gen] tells it from an older one's. */
    private inner class Listener(private val gen: Int) : RemoteListener {
        override fun onRemoteEvent(event: RemoteEvent) {
            main.post { if (gen == generation) handle(event) }
        }
    }

    private fun handle(event: RemoteEvent) {
        when (event) {
            is RemoteEvent.Player -> player.onTvEvent(event.event)
            is RemoteEvent.State -> {
                player.refresh()
                (_on.value as? PlayingOn.Tv)?.let { on ->
                    if (on.remote.server() != null) pending?.let {
                        pending = null
                        handOver(on.remote, it)
                    }
                    offerServerTo(on.tv, on.remote)
                    equalizer(on.tv, on.remote)
                }
            }
            is RemoteEvent.Equalizer -> (_on.value as? PlayingOn.Tv)?.let { equalizer(it.tv, it.remote) }
            is RemoteEvent.Visualizer -> _visualizer.value = event.preset to event.held
            is RemoteEvent.Problem -> player.say(event.message)
            // Not on purpose: try again, without handing anything over (the TV is the one truth).
            is RemoteEvent.Closed -> (_on.value as? PlayingOn.Tv)?.let { connect(it.tv, handOver = false, lost = event.reason) }
        }
    }

    /** The equalizer of [remote] as it reports it now; none without a [tv]. */
    private fun equalizer(tv: PairedTv?, remote: TvRemote?) {
        val state = remote?.equalizerState()
        val eq = _equalizer.value
        when {
            tv == null || remote == null || state == null -> {
                eq?.close()
                _equalizer.value = null
            }
            eq != null -> eq.update(state)
            else -> _equalizer.value = RemoteEqualizer(state, tv.name, scope, send = { c ->
                runCatching { remote.equalizer(c) }.onFailure { logMessage("info", "the TV's equalizer: $it") }
            })
        }
    }

    /**
     * A new network (another Wi-Fi, back from mobile data) is a reason to connect again at once. The relay closes
     * with the old network: in the new one it opens only for a TV of this phone's that is reached there. Wi-Fi is
     * watched on its own, as a VPN (a tailnet) stays the default network while the Wi-Fi under it changes.
     */
    private fun watchNetwork() {
        val cm = app.getSystemService<ConnectivityManager>() ?: return
        cm.registerDefaultNetworkCallback(
            object : ConnectivityManager.NetworkCallback() {
                private var last: Network? = null

                override fun onAvailable(network: Network) {
                    main.post {
                        val changed = last != null && last != network
                        last = network
                        if (changed) {
                            core.relayClose()
                            networkChanged.tryEmit(Unit)
                            // The connection of the old network is gone, even if it does not know yet.
                            (_on.value as? PlayingOn.Tv)?.let { connect(it.tv, handOver = false) }
                        }
                    }
                }

                override fun onLost(network: Network) {
                    main.post { if (last == network) core.relayClose() }
                }
            },
        )
        val wifi = NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).build()
        cm.registerNetworkCallback(
            wifi,
            object : ConnectivityManager.NetworkCallback() {
                override fun onLost(network: Network) {
                    main.post { core.relayClose() }
                }
            },
        )
    }

    private fun remember(id: String, address: String, port: Int) = addresses.edit { putString(id, "$address $port") }

    private fun lastSeen(id: String): Pair<String, Int>? {
        val (address, port) = addresses.getString(id, null)?.split(' ')?.takeIf { it.size == 2 } ?: return null
        return port.toIntOrNull()?.let { address to it }
    }

    /** The phone's name, as the TV lists it: the model where nothing of the name could be shown. */
    private fun deviceName(): String =
        Settings.Global.getString(app.contentResolver, Settings.Global.DEVICE_NAME)?.let(::shownName)?.takeIf { it.isNotBlank() } ?: Build.MODEL

    private companion object {
        const val GIVE_UP_MS = 10 * 60_000L
        const val FIRST_WAIT_MS = 1_000L
        const val LAST_WAIT_MS = 30_000L
        const val FIND_MS = 3_000L
        const val RELAY_MS = 5_000L

        /** Before a TV's id, until the Rust library kept it ([takeOverAllowed]): the TV plays through the relay. */
        const val RELAYED = "relay:"

        /** Before a TV's id, until the Rust library kept it: the user let it play the music on this phone. */
        const val LIBRARY = "library:"

        /** The TV played on last ([lastTv]). */
        const val LAST = "last:"
    }
}
