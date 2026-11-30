// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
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
 * stay on the phone. A foreground service, so that Android keeps it while the phone sleeps;
 * its notification stops it.
 */
class RelayService : Service() {
    private var start: Job? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        Graph.init(application as Application)
        if (intent?.action == STOP) {
            stopSelf()
            return START_NOT_STICKY
        }
        ServiceCompat.startForeground(
            this,
            NOTIFICATION_ID,
            notification(),
            if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0,
        )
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

        fun start(context: Context) {
            context.startForegroundService(Intent(context, RelayService::class.java))
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, RelayService::class.java))
        }

        /** Hand the TV behind [remote] the phone's server through the relay. */
        fun handOver(remote: TvRemote) = Graph.core.remoteUseRelay(remote)

        /** On the usual port, or any free one if something else holds it. */
        private suspend fun startRelay(core: Infrasonic) {
            runCatching { core.relayStart(PORT) }.getOrElse { core.relayStart(0u) }
        }
    }
}
