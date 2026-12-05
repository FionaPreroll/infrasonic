// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.playback

import android.os.Handler
import android.os.Looper
import io.github.fionapreroll.infrasonic.core.DownloadQueue
import io.github.fionapreroll.infrasonic.core.FfiException
import io.github.fionapreroll.infrasonic.core.Infrasonic
import io.github.fionapreroll.infrasonic.core.PlayState
import io.github.fionapreroll.infrasonic.core.PlayerCommand
import io.github.fionapreroll.infrasonic.core.PlayerEvent
import io.github.fionapreroll.infrasonic.core.PlayerListener
import io.github.fionapreroll.infrasonic.core.PlayerState
import io.github.fionapreroll.infrasonic.core.QueueItem
import io.github.fionapreroll.infrasonic.core.Song
import io.github.fionapreroll.infrasonic.core.TvException
import io.github.fionapreroll.infrasonic.core.TvRemote
import io.github.fionapreroll.infrasonic.core.logMessage
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.concurrent.CopyOnWriteArrayList

/**
 * The app's view of the Rust player: state as flows for the UI, change callbacks for the media
 * session, and the commands. Events from Rust arrive on a background thread and are handled on
 * the main thread. While a TV plays instead of this device ([useTv]), state and commands are the
 * TV's, so that the screens, the notification and the widget control it.
 */
class PlayerController(private val core: Infrasonic) : PlayerListener {
    private val main = Handler(Looper.getMainLooper())

    private val _state = MutableStateFlow<PlayerState?>(null)
    val state: StateFlow<PlayerState?> = _state.asStateFlow()

    private val _queue = MutableStateFlow<List<QueueItem>>(emptyList())
    val queue: StateFlow<List<QueueItem>> = _queue.asStateFlow()

    /** Seconds; updated about twice per second while playing. */
    private val _position = MutableStateFlow(0.0)
    val position: StateFlow<Double> = _position.asStateFlow()
    private var positionAt = System.nanoTime()

    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 16)
    val messages: SharedFlow<String> = _messages.asSharedFlow()

    /** Incremented when a song finished downloading (refresh "downloaded" marks). */
    private val _pinned = MutableStateFlow(0)
    val pinned: StateFlow<Int> = _pinned.asStateFlow()

    /** After removing downloads. */
    fun notifyPinned() {
        _pinned.value++
    }

    /** The songs waiting to be downloaded; `null` without a server. */
    private val _downloads = MutableStateFlow<DownloadQueue?>(null)
    val downloads: StateFlow<DownloadQueue?> = _downloads.asStateFlow()

    private fun refreshDownloads() {
        _downloads.value = runCatching { core.downloadQueue() }.getOrNull()
    }

    /** The audible song changed (playback speed per kind of song). */
    var onTrack: (QueueItem?) -> Unit = {}

    /** Playback paused or stopped (sleep timer). */
    var onPaused: () -> Unit = {}

    private val listeners = CopyOnWriteArrayList<() -> Unit>()

    /** The TV that plays instead of this device, while there is one. */
    private var tv: TvRemote? = null

    /** A TV plays, not this device. */
    val onTv get() = tv != null

    /** Play on [remote] from now on, or here again (null); the state is read anew. */
    fun useTv(remote: TvRemote?) {
        tv = remote
        refresh()
    }

    /** An event of the TV that plays ([useTv]). */
    fun onTvEvent(event: PlayerEvent) {
        if (tv != null) handle(event)
    }

    /** Say [message] to the user. */
    fun say(message: String) {
        _messages.tryEmit(message)
    }

    /** Called on the main thread after every change except position updates. */
    fun addListener(l: () -> Unit) = listeners.add(l)
    fun removeListener(l: () -> Unit) = listeners.remove(l)

    override fun onEvent(event: PlayerEvent) {
        main.post {
            // While a TV plays, only what is about this device's downloads.
            val own = event is PlayerEvent.Pinned || event is PlayerEvent.DownloadsChanged || event is PlayerEvent.Scrobbled
            if (tv == null || own) handle(event)
        }
    }

    private fun currentQueue(): List<QueueItem> = tv?.queue() ?: core.queue()

    private fun handle(e: PlayerEvent) {
        when (e) {
            is PlayerEvent.Position -> {
                _position.value = e.position
                positionAt = System.nanoTime()
                _state.value = _state.value?.copy(position = e.position, duration = e.duration)
                return
            }
            is PlayerEvent.Pinned -> {
                _pinned.value++
                return
            }
            is PlayerEvent.DownloadsChanged -> {
                refreshDownloads()
                return
            }
            is PlayerEvent.Scrobbled -> return
            is PlayerEvent.Error -> _messages.tryEmit(e.message)
            is PlayerEvent.QueueChanged -> pending.queue = true
            is PlayerEvent.TrackChanged -> pending.apply {
                queue = true
                track = true
                item = e.item
                save = true
            }
            is PlayerEvent.StateChanged -> {
                if (e.state == PlayState.PAUSED || e.state == PlayState.STOPPED) onPaused()
                if (e.state == PlayState.PAUSED) pending.save = true
            }
            else -> {}
        }
        if (!posted) {
            posted = true
            main.post(::applyPending)
        }
    }

    /** What events changed since [applyPending] last ran. */
    private class Pending {
        var queue = false
        var track = false
        var item: QueueItem? = null
        var save = false
    }

    private var pending = Pending()
    private var posted = false

    /**
     * Apply the events that arrived since the last call at once: for a burst of events, a queue of thousands of songs
     * is read, saved and handed to the media session once, not once per event.
     */
    private fun applyPending() {
        val p = pending
        pending = Pending()
        posted = false
        if (p.queue) _queue.value = currentQueue()
        if (p.track) onTrack(p.item)
        refreshState()
        if (p.save) saveLocalQueue()
        listeners.forEach { it() }
    }

    private fun refreshState() {
        val s = tv?.state() ?: core.state()
        _state.value = s
        if (s != null) {
            _position.value = s.position
            positionAt = System.nanoTime()
        }
    }

    /** Read everything again (after connecting). */
    fun refresh() {
        _queue.value = currentQueue()
        refreshDownloads()
        refreshState()
        listeners.forEach { it() }
    }

    /** The position now, extrapolated between updates while playing. */
    fun positionNow(): Double {
        val s = _state.value ?: return 0.0
        if (s.state != PlayState.PLAYING) return _position.value
        val speed = if (tv != null) 1.0 else core.speed().toDouble()
        val p = _position.value + (System.nanoTime() - positionAt) / 1e9 * speed
        return s.duration?.let { p.coerceAtMost(it) } ?: p
    }

    val isPlaying get() = _state.value?.state.let { it == PlayState.PLAYING || it == PlayState.BUFFERING }

    /** This device plays: it needs the audio focus. */
    val playsHere get() = tv == null && isPlaying

    private fun guard(block: () -> Unit) {
        try {
            block()
        } catch (e: FfiException) {
            logMessage("warn", e.reason())
            _messages.tryEmit(e.reason())
        } catch (e: TvException) {
            logMessage("warn", e.toString())
            _messages.tryEmit(e.reason())
        }
    }

    private fun ids(songs: List<Song>) = songs.map { it.id }

    fun play(songs: List<Song>, start: Int = 0) = guard {
        if (songs.isEmpty()) return@guard
        tv?.play(ids(songs), start.toUInt()) ?: core.play(songs, start.toUInt())
    }
    fun playShuffled(songs: List<Song>) = play(songs.shuffled())
    fun enqueue(songs: List<Song>) = guard { tv?.enqueue(ids(songs)) ?: core.enqueue(songs) }
    fun enqueueNext(songs: List<Song>) = guard { tv?.enqueueNext(ids(songs)) ?: core.enqueueNext(songs) }
    fun setQueue(songs: List<Song>, start: Int, position: Double) = guard {
        tv?.handOver(ids(songs), start.toUInt(), position, false) ?: core.setQueue(songs, start.toUInt(), position)
    }
    fun command(c: PlayerCommand) = guard { tv?.command(c) ?: core.command(c) }
    fun togglePause() = command(if (isPlaying) PlayerCommand.Pause else PlayerCommand.Play)
    fun next() = command(PlayerCommand.Next)
    fun previous() = command(PlayerCommand.Previous)
    fun seek(seconds: Double) {
        _position.value = seconds
        positionAt = System.nanoTime()
        command(PlayerCommand.Seek(seconds))
    }

    fun saveLocalQueue() {
        if (_queue.value.isEmpty() || tv != null) return
        runCatching { core.saveLocalQueue() }
    }

    /** Put back the queue saved on this device, paused. */
    fun restoreLocalQueue(): Boolean {
        val q = core.localQueue() ?: return false
        setQueue(q.songs, q.index.toInt(), q.position)
        return true
    }
}

/** A message for the user. */
fun TvException.reason(): String = when (this) {
    is TvException.Refused -> refusal.name
    is TvException.Network -> reason
    is TvException.Invalid -> reason
}

/** A message for the user. */
fun FfiException.reason(): String = when (this) {
    is FfiException.Auth -> reason
    is FfiException.Server -> reason
    is FfiException.Network -> reason
    is FfiException.Protocol -> reason
    is FfiException.NotSupported -> reason
    is FfiException.Other -> reason
    is FfiException.NotConnected -> "not connected"
}
