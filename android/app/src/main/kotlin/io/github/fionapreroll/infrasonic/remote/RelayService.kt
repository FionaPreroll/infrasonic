// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import android.Manifest
import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.Infrasonic
import io.github.fionapreroll.infrasonic.core.TvRemote
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.MainActivity
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * Passes the phone's server on to paired TVs in the WLAN (crates/remote/src/relay.rs), for a
 * server only the phone reaches, e.g. one in a tailnet. A TV gets the relay with
 * [handOver]: the phone's address and a token for the relay alone; the server's credentials
 * stay on the phone. Switched on, it listens only once it was handed to a TV over their
 * authenticated connection, on the phone's address in that network, takes TLS only from such TVs,
 * and closes when the phone changes networks ([TvControl]). It also serves the music on the phone ([startForLibrary]). A foreground service, so that Android keeps it while the phone sleeps;
 * its notification stops it.
 */
class RelayService : Service() {
    private var start: Job? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        Graph.init(application as Application)
        if (intent?.action == STOP) {
            Graph.prefs.relay.value = false
            stopSelf()
            return START_NOT_STICKY
        }
        try {
            ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(), types(located = true))
        } catch (e: SecurityException) {
            // Android may refuse the location service (the permission taken back meanwhile): the relay runs on without.
            Log.w(TAG, "the relay runs without reading the Wi-Fi's name: ${e.message}")
            ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(), types(located = false))
        }
        if (start == null) {
            start = Graph.scope.launch {
                running.value = runCatching { startRelay(Graph.core) }
                    .onFailure { Log.w(TAG, "the relay did not start: ${it.message}") }
                    .isSuccess
                if (!running.value) stopSelf()
            }
        }
        return START_STICKY
    }

    override fun onDestroy() {
        start?.cancel()
        Graph.core.relayStop()
        running.value = false
        super.onDestroy()
    }

    /**
     * A connected device, and a location service where Android allows it (the permission given, the app in front, [located] not ruled out):
     * then the phone reads the Wi-Fi's name in the background too, to know a known Wi-Fi again after it dropped
     * ([KnownNetworks]). It reads nothing else of the location.
     */
    private fun types(located: Boolean): Int {
        if (Build.VERSION.SDK_INT < 29) return 0
        val location = located &&
            ContextCompat.checkSelfPermission(this, Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED &&
            ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)
        return ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE or (if (location) ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION else 0)
    }

    private fun notification(): android.app.Notification {
        val nm = getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL, getString(R.string.relay), NotificationManager.IMPORTANCE_LOW),
            )
        }
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = PendingIntent.getService(
            this, 0, Intent(STOP, null, this, RelayService::class.java), PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(getString(R.string.relay_running))
            .setContentText(getString(R.string.relay_running_hint))
            .setSilent(true)
            .setOngoing(true)
            .setContentIntent(open)
            .addAction(0, getString(R.string.relay_stop), stop)
            .build()
    }

    companion object {
        private const val TAG = "infrasonic"
        private const val CHANNEL = "relay"
        private const val NOTIFICATION_ID = 7
        private const val STOP = "io.github.fionapreroll.infrasonic.RELAY_STOP"

        /** The same port every time, so that the address the TVs keep stays right. */
        private const val PORT: UShort = 45231u

        private val running = MutableStateFlow(false)

        /** Whether the relay listens. */
        val isRunning: StateFlow<Boolean> = running.asStateFlow()

        /** Switch the relay on, also for the next starts of the app and the phone. */
        fun start(context: Context) {
            Graph.prefs.relay.value = true
            context.startForegroundService(Intent(context, RelayService::class.java))
        }

        /** Switch the relay on for a TV that plays the music on this phone, until it is stopped: not for the next starts. */
        fun startForLibrary(context: Context) {
            context.startForegroundService(Intent(context, RelayService::class.java))
        }

        fun stop(context: Context) {
            Graph.prefs.relay.value = false
            context.stopService(Intent(context, RelayService::class.java))
        }

        /**
         * Start the relay again if it was left on: Android ends it with the app's process on an
         * update and with the phone on a restart. Only from where Android lets an app start a
         * foreground service: the app in front, or [Restart] after an update or a restart.
         */
        fun resume(context: Context) {
            if (!Graph.prefs.relay.value || running.value) return
            runCatching { context.startForegroundService(Intent(context, RelayService::class.java)) }
                .onFailure { Log.w(TAG, "the relay did not start again: ${it.message}") }
        }

        /** The app came to the front: a running relay may now read the Wi-Fi's name in the background too ([types]). */
        fun refresh(context: Context) {
            if (!running.value) return
            runCatching { context.startForegroundService(Intent(context, RelayService::class.java)) }
                .onFailure { Log.w(TAG, "the relay did not refresh: ${it.message}") }
        }

        /** Hand the TV behind [remote] the phone's server through the relay. */
        fun handOver(remote: TvRemote) = Graph.core.remoteUseRelay(remote)

        /** On the usual port, or any free one if something else holds it once it opens. */
        private suspend fun startRelay(core: Infrasonic) {
            core.relayStart(PORT)
        }
    }

    /** After an update of the app and a restart of the device: the relay on a phone, staying in the background on a TV. */
    class Restart : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action != Intent.ACTION_MY_PACKAGE_REPLACED && intent.action != Intent.ACTION_BOOT_COMPLETED) return
            Graph.init(context.applicationContext as Application)
            resume(context)
            TvBackgroundService.start(context)
        }
    }
}
