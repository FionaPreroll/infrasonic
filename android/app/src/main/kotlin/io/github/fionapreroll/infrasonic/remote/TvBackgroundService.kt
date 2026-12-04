// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.remote

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.logMessage
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.isTv

/**
 * On a TV: keeps the app running after the user leaves it, from its first start and from the TV's, so that the music
 * plays on in the background and paired phones reach the receiver ([TvReceiver]) and start playing while the app is
 * not on screen. TVs free memory eagerly and freeze apps in the background; a foreground service keeps them from it.
 * Its notification is one TVs do not show.
 */
class TvBackgroundService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        Graph.init(application as Application)
        ServiceCompat.startForeground(
            this,
            NOTIFICATION_ID,
            notification(),
            if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0,
        )
        return START_STICKY
    }

    private fun notification(): android.app.Notification {
        val nm = getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CHANNEL) == null) {
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL, getString(R.string.tv_background), NotificationManager.IMPORTANCE_MIN),
            )
        }
        return NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(getString(R.string.tv_background_running))
            .setContentText(getString(R.string.tv_background_hint))
            .setSilent(true)
            .setOngoing(true)
            .build()
    }

    companion object {
        private const val CHANNEL = "tv_background"
        private const val NOTIFICATION_ID = 8

        /**
         * Start it on a TV. Only from where Android lets an app start a foreground service: the app in front, or
         * [RelayService.Restart] after an update or a restart.
         */
        fun start(context: Context) {
            if (!context.isTv()) return
            runCatching { context.startForegroundService(Intent(context, TvBackgroundService::class.java)) }
                .onFailure { logMessage("warn", "the app does not stay in the background: $it") }
        }
    }
}
