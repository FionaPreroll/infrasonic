// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.playback

import android.app.PendingIntent
import android.content.Intent
import android.os.Process
import androidx.annotation.OptIn
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.LibraryResult
import androidx.media3.session.MediaLibraryService
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionCommands
import androidx.media3.session.SessionError
import com.google.common.collect.ImmutableList
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.AlbumListKind
import io.github.fionapreroll.infrasonic.core.Song
import io.github.fionapreroll.infrasonic.core.logMessage
import io.github.fionapreroll.infrasonic.data.Connection
import io.github.fionapreroll.infrasonic.data.Covers
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.MainActivity
import kotlinx.coroutines.guava.future
import kotlinx.coroutines.launch

/**
 * The media session: notification, lock screen, Bluetooth and headset buttons, Android Auto
 * (browse tree and search), and resuming playback after the app was closed.
 */
@OptIn(UnstableApi::class)
class PlaybackService : MediaLibraryService() {
    private var session: MediaLibrarySession? = null
    private lateinit var player: RustPlayer
    private lateinit var focus: AudioFocus
    private var lastSearch: List<Song> = emptyList()

    override fun onCreate() {
        super.onCreate()
        Graph.init(application)
        player = RustPlayer(Graph.player)
        focus = AudioFocus(this, Graph.player) { Graph.prefs.pauseForOthers.value }
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        // Android 12 and later let the music play in the foreground only if it starts while the app may: for the error report.
        setListener(
            object : Listener {
                override fun onForegroundServiceStartNotAllowedException() {
                    logMessage("warn", "the music may not play in the foreground: Android keeps it from starting in the background")
                }
            },
        )
        session = MediaLibrarySession.Builder(this, player, Callback())
            .setSessionActivity(open)
            .build()
        // The system's media controls read the cover from the session's artwork URI without connecting.
        grantCovers(SYSTEM_UI)
    }

    private fun grantCovers(packageName: String) {
        runCatching {
            grantUriPermission(packageName, Covers.ROOT, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_PREFIX_URI_PERMISSION)
        }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaLibrarySession? = session

    override fun onTaskRemoved(rootIntent: Intent?) {
        if (!Graph.player.isPlaying) {
            Graph.player.saveLocalQueue()
            stopSelf()
        }
    }

    override fun onDestroy() {
        Graph.player.saveLocalQueue()
        focus.release()
        session?.run {
            release()
            player.release()
        }
        session = null
        super.onDestroy()
    }

    private fun nav(id: String, title: Int, type: Int = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED) =
        browsable("nav:$id", getString(title), type = type)

    private fun songsIn(context: String, songs: List<Song>) = songs.map { it.toMediaItem(MediaIds.inContext(context, it.id)) }

    private suspend fun children(parent: String): List<MediaItem> {
        val core = Graph.core
        val offline = Graph.servers.connection.value is Connection.Offline
        return when {
            parent == MediaIds.ROOT && offline -> listOf(nav("pinned", R.string.downloads))
            parent == MediaIds.ROOT -> listOf(
                nav("recent", R.string.albums_recent, MediaMetadata.MEDIA_TYPE_FOLDER_ALBUMS),
                nav("newest", R.string.albums_newest, MediaMetadata.MEDIA_TYPE_FOLDER_ALBUMS),
                nav("random", R.string.albums_random, MediaMetadata.MEDIA_TYPE_FOLDER_ALBUMS),
                nav("starred", R.string.favorites),
                nav("playlists", R.string.playlists, MediaMetadata.MEDIA_TYPE_FOLDER_PLAYLISTS),
                nav("pinned", R.string.downloads),
            )
            parent == "nav:recent" -> core.albumList(AlbumListKind.Recent, 60u, 0u).map { it.toMediaItem() }
            parent == "nav:newest" -> core.albumList(AlbumListKind.Newest, 60u, 0u).map { it.toMediaItem() }
            parent == "nav:random" -> core.albumList(AlbumListKind.Random, 60u, 0u).map { it.toMediaItem() }
            parent == "nav:starred" -> core.starred().let { r -> r.albums.map { it.toMediaItem() } + songsIn(parent, r.songs) }
            parent == "nav:playlists" -> core.playlists().map { it.toMediaItem() }
            parent == "nav:pinned" -> songsIn(parent, core.pinned())
            else -> songsIn(parent, contextSongs(parent))
        }
    }

    /** The songs a context id stands for (album, playlist, favorites, downloads). */
    private suspend fun contextSongs(context: String): List<Song> {
        val core = Graph.core
        return when {
            context.startsWith("album:") -> core.album(context.removePrefix("album:")).songs
            context.startsWith("playlist:") -> core.playlist(context.removePrefix("playlist:")).songs
            context.startsWith("artist:") -> core.artistSongs(context.removePrefix("artist:"))
            context == "nav:starred" -> core.starred().songs
            context == "nav:pinned" -> core.pinned()
            else -> emptyList()
        }
    }

    /** Turn what a controller asks to play into songs; a song in a context plays the context. */
    private suspend fun expand(items: List<MediaItem>, startIndex: Int, startPositionMs: Long): MediaSession.MediaItemsWithStartPosition {
        // Voice search ("play … on infrasonic") comes as one item with only a query.
        items.singleOrNull()?.requestMetadata?.searchQuery?.let { q ->
            val songs = runCatching { songsForQuery(q) }.getOrDefault(emptyList())
            return MediaSession.MediaItemsWithStartPosition(songs.map { it.toMediaItem() }, 0, 0)
        }
        val single = items.singleOrNull()?.mediaId
        if (single != null) {
            val ctx = when {
                single.contains('|') -> single.substringBeforeLast('|')
                single.startsWith("album:") || single.startsWith("playlist:") || single.startsWith("artist:") -> single
                else -> null
            }
            if (ctx != null) {
                val songs = runCatching { contextSongs(ctx) }.getOrDefault(emptyList())
                val songId = songIdOf(single)
                val start = songs.indexOfFirst { it.id == songId }.coerceAtLeast(0)
                return MediaSession.MediaItemsWithStartPosition(songs.map { it.toMediaItem() }, start, 0)
            }
        }
        val resolved = items.mapNotNull { item ->
            val id = songIdOf(item.mediaId) ?: return@mapNotNull null
            (SongRegistry.get(id) ?: runCatching { Graph.core.song(id) }.getOrNull())?.toMediaItem()
        }
        return MediaSession.MediaItemsWithStartPosition(resolved, startIndex, startPositionMs)
    }

    /**
     * Controllers that may browse the library, see what plays and load covers: this app, the
     * system (notification, lock screen, Bluetooth, and apps the user made notification
     * listeners), Android Auto and Automotive, and a few Google apps by verified package name.
     */
    private fun trusted(session: MediaSession, c: MediaSession.ControllerInfo): Boolean =
        c.uid == Process.myUid() || c.isTrusted ||
            session.isMediaNotificationController(c) ||
            session.isAutoCompanionController(c) || session.isAutomotiveController(c) ||
            (c.isPackageNameVerified && c.packageName in TRUSTED_PACKAGES)

    private inner class Callback : MediaLibrarySession.Callback {
        override fun onConnect(session: MediaSession, controller: MediaSession.ControllerInfo): MediaSession.ConnectionResult {
            if (trusted(session, controller)) {
                // Android Auto and the like load covers themselves.
                if (controller.uid != Process.myUid() && controller.packageName != MediaSession.ControllerInfo.LEGACY_CONTROLLER_PACKAGE_NAME) {
                    grantCovers(controller.packageName)
                }
                return MediaSession.ConnectionResult.AcceptedResultBuilder(session).build()
            }
            // Any other app: play, pause and skip, but neither the library nor what plays.
            return MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                .setAvailableSessionCommands(SessionCommands.EMPTY)
                .setAvailablePlayerCommands(UNTRUSTED_COMMANDS)
                .build()
        }

        override fun onGetLibraryRoot(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<MediaItem>> =
            Futures.immediateFuture(LibraryResult.ofItem(browsable(MediaIds.ROOT, getString(R.string.app_name)), params))

        override fun onGetChildren(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            parentId: String,
            page: Int,
            pageSize: Int,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> = Graph.scope.future {
            Graph.servers.awaitUsable()
            try {
                val all = children(parentId)
                val from = (page * pageSize).coerceAtMost(all.size)
                val to = (from + pageSize).coerceAtMost(all.size)
                LibraryResult.ofItemList(ImmutableList.copyOf(all.subList(from, to)), params)
            } catch (e: Exception) {
                LibraryResult.ofError(SessionError.ERROR_IO)
            }
        }

        override fun onGetItem(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            mediaId: String,
        ): ListenableFuture<LibraryResult<MediaItem>> = Graph.scope.future {
            val id = songIdOf(mediaId)
            val song = id?.let { SongRegistry.get(it) ?: runCatching { Graph.core.song(it) }.getOrNull() }
            if (song != null) LibraryResult.ofItem(song.toMediaItem(mediaId), null)
            else LibraryResult.ofError(SessionError.ERROR_BAD_VALUE)
        }

        override fun onSearch(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            query: String,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<Void>> {
            Graph.scope.launch {
                lastSearch = runCatching { Graph.core.search(query, 30u, 0u).songs }.getOrDefault(emptyList())
                session.notifySearchResultChanged(browser, query, lastSearch.size, params)
            }
            return Futures.immediateFuture(LibraryResult.ofVoid())
        }

        override fun onGetSearchResult(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            query: String,
            page: Int,
            pageSize: Int,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> = Graph.scope.future {
            val songs = lastSearch.ifEmpty { runCatching { Graph.core.search(query, 30u, 0u).songs }.getOrDefault(emptyList()) }
            LibraryResult.ofItemList(ImmutableList.copyOf(songs.map { it.toMediaItem() }), params)
        }

        override fun onSetMediaItems(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaItems: MutableList<MediaItem>,
            startIndex: Int,
            startPositionMs: Long,
        ): ListenableFuture<MediaSession.MediaItemsWithStartPosition> = Graph.scope.future {
            Graph.servers.awaitUsable()
            expand(mediaItems, startIndex, startPositionMs)
        }

        override fun onAddMediaItems(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaItems: MutableList<MediaItem>,
        ): ListenableFuture<MutableList<MediaItem>> = Graph.scope.future {
            expand(mediaItems, 0, 0).mediaItems.toMutableList()
        }

        /** Bluetooth headsets and "resume" in the system media controls start from here. */
        override fun onPlaybackResumption(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            isForPlayback: Boolean,
        ): ListenableFuture<MediaSession.MediaItemsWithStartPosition> = Graph.scope.future {
            Graph.servers.awaitUsable()
            val q = Graph.core.localQueue()
                ?: throw UnsupportedOperationException("nothing to resume")
            MediaSession.MediaItemsWithStartPosition(
                q.songs.map { it.toMediaItem() }, q.index.toInt(), (q.position * 1000).toLong(),
            )
        }
    }

    private companion object {
        const val SYSTEM_UI = "com.android.systemui"

        /** Google apps that control media for the user (Assistant, Wear OS) and get the full session. */
        val TRUSTED_PACKAGES = setOf(
            "com.google.android.googlequicksearchbox",
            "com.google.android.wearable.app",
            "com.google.android.apps.wear.companion",
        )

        val UNTRUSTED_COMMANDS: Player.Commands = Player.Commands.Builder().addAll(
            Player.COMMAND_PLAY_PAUSE,
            Player.COMMAND_STOP,
            Player.COMMAND_SEEK_TO_NEXT,
            Player.COMMAND_SEEK_TO_PREVIOUS,
            Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
            Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
        ).build()
    }
}
