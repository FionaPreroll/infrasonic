// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.downloads

import android.Manifest
import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.DownloadQueue
import io.github.fionapreroll.infrasonic.core.DownloadRun
import io.github.fionapreroll.infrasonic.core.FfiException
import io.github.fionapreroll.infrasonic.core.Song
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.MainActivity
import io.github.fionapreroll.infrasonic.ui.toast
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch

/**
 * Downloads for offline use ("pinning"). The songs wait in the core's download queue, which a
 * WorkManager job downloads one after the other, also in the background and after a restart, so
 * that songs queued meanwhile simply join. Songs asked for go before the favorites, which only
 * download over Wi-Fi. The job's notification shows the progress and can pause or cancel; songs
 * that fail wait until they are tried again.
 */
object Downloads {
    const val CHANNEL = "downloads"
    internal const val PROGRESS_ID = 2
    private const val NOTICE_ID = 3

    /** One job for the songs asked for, one for the favorites (over Wi-Fi). */
    private const val WORK = "downloads"
    private const val WORK_WIFI = "downloads-wifi"

    internal const val PAUSE = "io.github.fionapreroll.infrasonic.downloads.PAUSE"
    internal const val RESUME = "io.github.fionapreroll.infrasonic.downloads.RESUME"
    internal const val CANCEL = "io.github.fionapreroll.infrasonic.downloads.CANCEL"
    internal const val RETRY = "io.github.fionapreroll.infrasonic.downloads.RETRY"

    /** Download [songs], after those asked for before and before the favorites. */
    fun songs(context: Context, songs: List<Song>) {
        try {
            Graph.core.queueDownloads(songs)
        } catch (e: FfiException) {
            context.toast(e)
            return
        }
        start(context, Graph.prefs.downloadOnWifiOnly.value)
    }

    /** Download the songs of an album, artist or folder, once [load] found them. */
    fun load(context: Context, load: suspend () -> List<Song>) {
        Graph.scope.launch { runCatching { load() }.onSuccess { songs(context, it) }.onFailure { context.toast(it) } }
    }

    /** The favorites to keep downloaded (see [FavoriteDownloads]); none stops downloading them. */
    fun favorites(context: Context, songs: List<Song>) {
        runCatching { Graph.core.setFavoriteDownloads(songs) }
        if (songs.isNotEmpty()) start(context, wifi = true)
    }

    /** Work off the queue once the network fits, unless paused. */
    fun start(context: Context, wifi: Boolean) {
        if (Graph.prefs.downloadsPaused.value) return
        val req = OneTimeWorkRequestBuilder<DownloadWorker>()
            .setConstraints(
                Constraints.Builder()
                    .setRequiredNetworkType(if (wifi) NetworkType.UNMETERED else NetworkType.CONNECTED)
                    .setRequiresStorageNotLow(true)
                    .build(),
            )
            .build()
        // Appended, so that a run about to end does not miss the songs queued now.
        WorkManager.getInstance(context).enqueueUniqueWork(if (wifi) WORK_WIFI else WORK, ExistingWorkPolicy.APPEND_OR_REPLACE, req)
    }

    /** Stop at once, until [resume]; the song at hand stays queued. */
    fun pause(context: Context) {
        Graph.prefs.downloadsPaused.value = true
        stop(context)
        val waiting = runCatching { Graph.core.downloadQueue().songs.size }.getOrDefault(0)
        if (waiting == 0) return
        notice(
            context,
            builder(context)
                .setContentTitle(context.getString(R.string.downloads_paused))
                .setContentText(context.resources.getQuantityString(R.plurals.downloads_waiting, waiting, waiting))
                .addAction(0, context.getString(R.string.resume), action(context, RESUME))
                .addAction(0, context.getString(R.string.cancel), action(context, CANCEL)),
        )
    }

    fun resume(context: Context) {
        Graph.prefs.downloadsPaused.value = false
        context.getSystemService(NotificationManager::class.java).cancel(NOTICE_ID)
        start(context, Graph.prefs.downloadOnWifiOnly.value)
    }

    /** Empty the queue and stop the song at hand. */
    fun cancel(context: Context) {
        runCatching { Graph.core.clearDownloads() }
        Graph.prefs.downloadsPaused.value = false
        stop(context)
        context.getSystemService(NotificationManager::class.java).cancel(NOTICE_ID)
    }

    /** Try the songs that failed again. */
    fun retry(context: Context) {
        runCatching { Graph.core.retryDownloads() }
        context.getSystemService(NotificationManager::class.java).cancel(NOTICE_ID)
        start(context, Graph.prefs.downloadOnWifiOnly.value)
    }

    private fun stop(context: Context) {
        val wm = WorkManager.getInstance(context)
        wm.cancelUniqueWork(WORK)
        wm.cancelUniqueWork(WORK_WIFI)
    }

    /** The notification of a running job: "Downloading 12 of 340", the song, Pause and Cancel. */
    internal fun progress(context: Context, q: DownloadQueue?): Notification {
        val finished = q?.let { (it.done + it.failed).toInt() } ?: 0
        val total = finished + (q?.songs?.size ?: 0)
        val song = q?.songs?.firstOrNull { it.id == q.current }
        return builder(context)
            .setContentTitle(
                if (total == 0) context.getString(R.string.downloading)
                else context.getString(R.string.downloads_progress, finished + 1, total),
            )
            .setContentText(song?.let { "${it.title} · ${it.artist}" })
            .setProgress(total, finished, total == 0)
            .setOngoing(true)
            .addAction(0, context.getString(R.string.pause), action(context, PAUSE))
            .addAction(0, context.getString(R.string.cancel), action(context, CANCEL))
            .build()
    }

    /** At the end of a run: how many songs could not be downloaded, and Try again. */
    internal fun failed(context: Context, failed: Int) = notice(
        context,
        builder(context)
            .setContentTitle(context.resources.getQuantityString(R.plurals.downloads_failed, failed, failed))
            .addAction(0, context.getString(R.string.retry), action(context, RETRY))
            .setAutoCancel(true),
    )

    private fun builder(context: Context): NotificationCompat.Builder {
        val nm = context.getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL, context.getString(R.string.downloads), NotificationManager.IMPORTANCE_LOW),
            )
        }
        val open = Intent(MainActivity.OPEN_DOWNLOADS, null, context, MainActivity::class.java)
        return NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setSilent(true)
            .setContentIntent(PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE))
    }

    private fun action(context: Context, action: String): PendingIntent = PendingIntent.getBroadcast(
        context,
        action.hashCode(),
        Intent(action, null, context, DownloadActions::class.java),
        PendingIntent.FLAG_IMMUTABLE,
    )

    private fun notice(context: Context, n: NotificationCompat.Builder) = show(context, NOTICE_ID, n.build())

    internal fun show(context: Context, id: Int, n: Notification) {
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        context.getSystemService(NotificationManager::class.java).notify(id, n)
    }
}

/** Works off the download queue, as a foreground job with the progress in its notification. */
class DownloadWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun getForegroundInfo() = foreground(Graph.player.downloads.value)

    private fun foreground(q: DownloadQueue?): ForegroundInfo {
        val n = Downloads.progress(applicationContext, q)
        return if (Build.VERSION.SDK_INT >= 29) {
            ForegroundInfo(Downloads.PROGRESS_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            ForegroundInfo(Downloads.PROGRESS_ID, n)
        }
    }

    override suspend fun doWork(): Result {
        Graph.init(applicationContext as Application)
        if (Graph.prefs.downloadsPaused.value) return Result.success()
        if (!Graph.servers.awaitUsable()) return Result.retry()
        val core = Graph.core
        val waiting = try {
            core.downloadQueue().songs
        } catch (e: FfiException) {
            return Result.retry()
        }
        if (waiting.isEmpty()) return Result.success()
        // Favorites wait for Wi-Fi.
        val metered = applicationContext.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered
        val end = try {
            coroutineScope {
                val progress = launch {
                    Graph.player.downloads.collect {
                        val info = foreground(it)
                        // Started in the background, Android does not allow a foreground job: the
                        // progress shows all the same.
                        runCatching { setForeground(info) }
                            .onFailure { Downloads.show(applicationContext, Downloads.PROGRESS_ID, info.notification) }
                    }
                }
                try {
                    core.runDownloads(!metered)
                } catch (e: FfiException) {
                    null
                } finally {
                    progress.cancel()
                }
            }
        } finally {
            // The plain one, if shown; WorkManager removes the one of its foreground job itself.
            applicationContext.getSystemService(NotificationManager::class.java).cancel(Downloads.PROGRESS_ID)
        }
        return when (end) {
            DownloadRun.DONE -> {
                val failed = runCatching { core.downloadQueue().failed.toInt() }.getOrDefault(0)
                if (failed > 0) Downloads.failed(applicationContext, failed)
                Result.success()
            }
            DownloadRun.WAIT_FOR_WIFI -> {
                Downloads.start(applicationContext, wifi = true)
                Result.success()
            }
            DownloadRun.RETRY, null -> Result.retry()
        }
    }
}

/** The buttons of the download notifications. */
class DownloadActions : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        Graph.init(context.applicationContext as Application)
        val app = context.applicationContext
        val done = goAsync()
        // After a restart the queue is there once the server is.
        Graph.scope.launch {
            Graph.servers.awaitUsable(timeoutMs = 8_000)
            when (intent.action) {
                Downloads.PAUSE -> Downloads.pause(app)
                Downloads.RESUME -> Downloads.resume(app)
                Downloads.CANCEL -> Downloads.cancel(app)
                Downloads.RETRY -> Downloads.retry(app)
            }
            done.finish()
        }
    }
}
