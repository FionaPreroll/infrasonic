// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.widget

import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import android.view.View
import android.widget.FrameLayout
import android.widget.TextView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.services.storage.TestStorage
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.Repeat
import io.github.fionapreroll.infrasonic.data.Graph
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith

/** The widget shows the buttons that fit its width, and those for a TV and the live wallpaper only when there is one. */
@RunWith(AndroidJUnit4::class)
class PlayerWidgetTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext

    /** The widget at [width] dp, laid out as a launcher would, over a wallpaper-like gradient. */
    private fun widget(width: Int): View {
        val density = context.resources.displayMetrics.density
        val w = (width.coerceAtLeast(160) * density).toInt()
        val h = (110 * density).toInt()
        lateinit var view: View
        instrumentation.runOnMainSync {
            val parent = FrameLayout(context)
            view = PlayerWidget.views(context, width).apply(context, parent)
            parent.addView(view)
            parent.measure(View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY))
            parent.layout(0, 0, w, h)
        }
        return view
    }

    private fun screenshot(view: View, name: String) {
        val bmp = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bmp)
        val paint = Paint().apply {
            shader = LinearGradient(0f, 0f, view.width.toFloat(), view.height.toFloat(), Color.rgb(240, 140, 80), Color.rgb(90, 60, 160), Shader.TileMode.CLAMP)
        }
        canvas.drawRect(0f, 0f, view.width.toFloat(), view.height.toFloat(), paint)
        instrumentation.runOnMainSync { view.draw(canvas) }
        TestStorage().openOutputFile("screenshots/$name.png").use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    private fun View.shown(id: Int) = findViewById<View>(id).visibility == View.VISIBLE

    @Test
    fun buttonsThatFit() {
        val wide = widget(400)
        assertEquals(context.getString(R.string.nothing_playing), wide.findViewById<TextView>(R.id.widget_title).text.toString())
        for (id in listOf(R.id.widget_repeat, R.id.widget_rewind, R.id.widget_previous, R.id.widget_play, R.id.widget_next, R.id.widget_forward, R.id.widget_shuffle)) {
            assertEquals(true, wide.shown(id))
        }
        // No TV paired and another wallpaper.
        assertEquals(false, wide.shown(R.id.widget_tv))
        assertEquals(false, wide.shown(R.id.widget_wallpaper))
        assertEquals(false, wide.shown(R.id.widget_position))
        screenshot(wide, "widget-wide")

        val medium = widget(280)
        assertEquals(false, medium.shown(R.id.widget_rewind))
        assertEquals(true, medium.shown(R.id.widget_repeat))
        screenshot(medium, "widget-medium")

        val narrow = widget(0)
        assertEquals(false, narrow.shown(R.id.widget_repeat))
        assertEquals(false, narrow.shown(R.id.widget_shuffle))
        assertEquals(true, narrow.shown(R.id.widget_play))
    }

    @Test
    fun repeatGoesRound() {
        assertEquals(Repeat.ALL, PlayerWidget.nextRepeat(Repeat.OFF))
        assertEquals(Repeat.ONE, PlayerWidget.nextRepeat(Repeat.ALL))
        assertEquals(Repeat.OFF, PlayerWidget.nextRepeat(Repeat.ONE))
    }

    @Test
    fun wallpaperButtonSwitchesTheVisualizer() {
        val pref = Graph.prefs.wallpaperVisualizer
        val before = pref.value
        val tap = Intent(context, PlayerWidget::class.java).setAction("wallpaper")
        instrumentation.runOnMainSync { PlayerWidget().onReceive(context, tap) }
        assertEquals(!before, pref.value)
        instrumentation.runOnMainSync { PlayerWidget().onReceive(context, tap) }
        assertEquals(before, pref.value)
    }
}
