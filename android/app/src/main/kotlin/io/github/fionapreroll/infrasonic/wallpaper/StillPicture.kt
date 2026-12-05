// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.wallpaper

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Rect
import android.graphics.RectF
import java.nio.ByteBuffer
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** A rectangle in pixels. */
data class Box(val left: Float, val top: Float, val right: Float, val bottom: Float)

/** The part of a [w] x [h] picture that fills a [width] x [height] screen: all of it on one side, cut evenly on the other. */
fun fillCrop(w: Int, h: Int, width: Int, height: Int): Box {
    val scale = max(width.toFloat() / w, height.toFloat() / h)
    val (cw, ch) = width / scale to height / scale
    return Box((w - cw) / 2, (h - ch) / 2, (w + cw) / 2, (h + ch) / 2)
}

/** Where the cover lies on a [width] x [height] screen: a square of [percent] of the narrower side, in the middle. */
fun coverBox(width: Int, height: Int, percent: Int): Box {
    val side = min(width, height) * percent.coerceIn(10, 100) / 100f
    val (left, top) = (width - side) / 2 to (height - side) / 2
    return Box(left, top, left + side, top + side)
}

/** How the cover lies over the image: its size in percent of the narrower side, how opaque and how much darker. */
data class CoverLook(val size: Int, val opacity: Int, val shade: Int)

/**
 * The wallpaper's still picture, [width] x [height] pixels: the [image] filling the screen (black without one), and
 * over it the [cover] as [look] says. The visualizer goes over it while music plays.
 */
fun stillPicture(width: Int, height: Int, image: Bitmap?, cover: Bitmap?, look: CoverLook): Bitmap {
    val out = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(out)
    canvas.drawColor(Color.BLACK)
    val smooth = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)
    image?.let {
        val crop = fillCrop(it.width, it.height, width, height)
        canvas.drawBitmap(it, crop.toRect(), Rect(0, 0, width, height), smooth)
    }
    cover?.let {
        val box = coverBox(width, height, look.size).let { b -> RectF(b.left, b.top, b.right, b.bottom) }
        val light = 1f - look.shade.coerceIn(0, 100) / 100f
        val paint = Paint(smooth).apply {
            alpha = (look.opacity.coerceIn(0, 100) * 255 / 100f).roundToInt()
            colorFilter = ColorMatrixColorFilter(ColorMatrix().apply { setScale(light, light, light, 1f) })
        }
        val corner = box.width() * 0.03f
        canvas.save()
        canvas.clipPath(Path().apply { addRoundRect(box, corner, corner, Path.Direction.CW) })
        canvas.drawBitmap(it, Rect(0, 0, it.width, it.height), box, paint)
        canvas.restore()
    }
    return out
}

private fun Box.toRect() = Rect(left.roundToInt(), top.roundToInt(), right.roundToInt(), bottom.roundToInt())

/** The pixels as RGBA bytes by rows, as the visualizer takes a backdrop. */
fun Bitmap.rgba(): ByteArray = ByteBuffer.allocate(byteCount).also { copyPixelsToBuffer(it) }.array()
