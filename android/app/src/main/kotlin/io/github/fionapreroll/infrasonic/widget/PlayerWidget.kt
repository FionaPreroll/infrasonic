// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.widget

import android.app.PendingIntent
import android.app.WallpaperManager
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.util.SizeF
import android.view.KeyEvent
import android.view.View
import android.widget.RemoteViews
import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaButtonReceiver
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.PlayerCommand
import io.github.fionapreroll.infrasonic.core.Repeat
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.remote.PlayingOn
import io.github.fionapreroll.infrasonic.ui.MainActivity
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

/**
 * Home screen widget over the wallpaper: title, the position in the queue, artist and album, and a row of buttons.
 * Play, previous and next send media button events, which start the playback service if needed (and resume the last
 * queue); the others come back here. The TV button plays on the TV played on last or back here, and while the app's
 * live wallpaper is on, its button switches it between the visualizer and its still picture.
 */
class PlayerWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) = update(context)

    override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) = update(context)

    override fun onReceive(context: Context, intent: Intent) {
        val player = Graph.player
        when (intent.action) {
            REPEAT -> player.command(PlayerCommand.SetRepeat(nextRepeat(player.state.value?.repeat)))
            SHUFFLE -> player.command(PlayerCommand.Shuffle)
            REWIND -> player.command(PlayerCommand.SeekBy(-REWIND_S))
            FORWARD -> player.command(PlayerCommand.SeekBy(FORWARD_S))
            TV -> Graph.tv.toggle()
            WALLPAPER -> Graph.prefs.wallpaperVisualizer.run { value = !value }
            else -> return super.onReceive(context, intent)
        }
        update(context)
    }

    companion object {
        private const val REPEAT = "repeat"
        private const val SHUFFLE = "shuffle"
        private const val REWIND = "rewind"
        private const val FORWARD = "forward"
        private const val TV = "tv"
        private const val WALLPAPER = "wallpaper"

        /** As the notification's buttons. */
        private const val REWIND_S = 10.0
        private const val FORWARD_S = 30.0

        /** Widths (dp) from which the repeat and shuffle buttons, and then the seek buttons, fit. */
        private const val MEDIUM = 250
        private const val WIDE = 330
        private val WIDTHS = listOf(0, MEDIUM, WIDE)

        /** Buttons that are off. */
        private const val DIM = 110

        /** The app's live wallpaper (wallpaper/VisualizerWallpaper.kt). */
        private const val LIVE_WALLPAPER = "io.github.fionapreroll.infrasonic.wallpaper.VisualizerWallpaper"

        private var listening = false

        /** Keep widgets in step with the player, the TV and the wallpaper; call once the app runs. */
        fun follow(context: Context) {
            if (listening) return
            listening = true
            val app = context.applicationContext
            Graph.player.addListener { update(app) }
            Graph.scope.launch {
                combine(Graph.tv.on, Graph.tv.tvs, Graph.prefs.wallpaperVisualizer.flow) { _, _, _ -> }.collect { update(app) }
            }
        }

        fun nextRepeat(r: Repeat?): Repeat = when (r) {
            Repeat.ALL -> Repeat.ONE
            Repeat.ONE -> Repeat.OFF
            else -> Repeat.ALL
        }

        @OptIn(UnstableApi::class)
        private fun mediaButton(context: Context, keyCode: Int): PendingIntent {
            val intent = Intent(Intent.ACTION_MEDIA_BUTTON)
                .setComponent(ComponentName(context, MediaButtonReceiver::class.java))
                .putExtra(Intent.EXTRA_KEY_EVENT, KeyEvent(KeyEvent.ACTION_DOWN, keyCode))
            return PendingIntent.getBroadcast(context, keyCode, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }

        private fun action(context: Context, action: String): PendingIntent =
            PendingIntent.getBroadcast(context, 0, Intent(context, PlayerWidget::class.java).setAction(action), PendingIntent.FLAG_IMMUTABLE)

        fun update(context: Context) {
            val manager = AppWidgetManager.getInstance(context)
            val ids = manager.getAppWidgetIds(ComponentName(context, PlayerWidget::class.java))
            if (ids.isEmpty()) return
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                // The launcher picks the largest that fits, also when the widget is resized.
                manager.updateAppWidget(ids, RemoteViews(WIDTHS.associate { SizeF(it.toFloat(), 0f) to views(context, it) }))
            } else {
                for (id in ids) {
                    val width = manager.getAppWidgetOptions(id).getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH)
                    manager.updateAppWidget(id, views(context, width.takeIf { it > 0 } ?: WIDE))
                }
            }
        }

        /** The widget at [width] dp. */
        fun views(context: Context, width: Int): RemoteViews {
            val st = Graph.player.state.value
            val song = st?.current?.song
            val views = RemoteViews(context.packageName, R.layout.widget_player)
            views.setTextViewText(R.id.widget_title, song?.title ?: context.getString(R.string.nothing_playing))
            views.setTextViewText(R.id.widget_artist, song?.let { listOf(it.artist, it.album).filter(String::isNotBlank).joinToString(" – ") })
            val index = st?.index
            views.setViewVisibility(R.id.widget_position, visible(song != null && index != null))
            if (st != null && index != null) views.setTextViewText(R.id.widget_position, "${index + 1u}/${st.queueLength}")

            val playing = Graph.player.isPlaying
            views.setImageViewResource(R.id.widget_play, if (playing) R.drawable.ic_pause else R.drawable.ic_play)
            views.setContentDescription(R.id.widget_play, context.getString(if (playing) R.string.pause else R.string.play))
            views.setOnClickPendingIntent(R.id.widget_play, mediaButton(context, KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE))
            views.setOnClickPendingIntent(R.id.widget_next, mediaButton(context, KeyEvent.KEYCODE_MEDIA_NEXT))
            views.setOnClickPendingIntent(R.id.widget_previous, mediaButton(context, KeyEvent.KEYCODE_MEDIA_PREVIOUS))

            val repeat = st?.repeat ?: Repeat.OFF
            views.setImageViewResource(R.id.widget_repeat, if (repeat == Repeat.ONE) R.drawable.ic_repeat_one else R.drawable.ic_repeat)
            views.setInt(R.id.widget_repeat, "setImageAlpha", if (repeat == Repeat.OFF) DIM else 255)
            val repeatText = when (repeat) {
                Repeat.OFF -> R.string.repeat_off
                Repeat.ALL -> R.string.repeat_all
                Repeat.ONE -> R.string.repeat_one
            }
            views.setContentDescription(R.id.widget_repeat, context.getString(repeatText))
            for ((id, action) in listOf(R.id.widget_repeat to REPEAT, R.id.widget_shuffle to SHUFFLE)) {
                views.setViewVisibility(id, visible(width >= MEDIUM))
                views.setOnClickPendingIntent(id, action(context, action))
            }
            for ((id, action) in listOf(R.id.widget_rewind to REWIND, R.id.widget_forward to FORWARD)) {
                views.setViewVisibility(id, visible(width >= WIDE))
                views.setOnClickPendingIntent(id, action(context, action))
            }

            val on = Graph.tv.on.value
            val tv = Graph.tv.lastTv
            views.setViewVisibility(R.id.widget_tv, visible(on !is PlayingOn.Here || tv != null))
            views.setImageViewResource(R.id.widget_tv, if (on is PlayingOn.Here) R.drawable.ic_cast else R.drawable.ic_cast_connected)
            views.setInt(R.id.widget_tv, "setImageAlpha", if (on is PlayingOn.Connecting) DIM else 255)
            views.setContentDescription(
                R.id.widget_tv,
                if (on is PlayingOn.Here) context.getString(R.string.widget_play_on_tv, tv?.name.orEmpty()) else context.getString(R.string.widget_play_here),
            )
            views.setOnClickPendingIntent(R.id.widget_tv, action(context, TV))

            val wallpaper = WallpaperManager.getInstance(context).wallpaperInfo?.component == ComponentName(context.packageName, LIVE_WALLPAPER)
            val visualizer = Graph.prefs.wallpaperVisualizer.value
            views.setViewVisibility(R.id.widget_wallpaper, visible(wallpaper))
            views.setImageViewResource(R.id.widget_wallpaper, if (visualizer) R.drawable.ic_graphic_eq else R.drawable.ic_image)
            views.setContentDescription(
                R.id.widget_wallpaper,
                context.getString(if (visualizer) R.string.widget_wallpaper_visualizer else R.string.widget_wallpaper_still),
            )
            views.setOnClickPendingIntent(R.id.widget_wallpaper, action(context, WALLPAPER))

            val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
            views.setOnClickPendingIntent(R.id.widget_root, open)
            return views
        }

        private fun visible(on: Boolean) = if (on) View.VISIBLE else View.GONE
    }
}
