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

/** How much wider than the screen the image is with parallax: the launcher's pages move through it. */
const val PARALLAX = 1.5f

/** The smallest part of an image a crop may be, as a share of its shorter side. */
private const val MIN_CROP = 0.1f

/** A rectangle in pixels. */
data class Box(val left: Float, val top: Float, val right: Float, val bottom: Float) {
    val width get() = right - left
    val height get() = bottom - top
}

/** The part of a [w] x [h] picture that fills a [width] x [height] screen: all of it on one side, cut evenly on the other. */
fun fillCrop(w: Int, h: Int, width: Int, height: Int): Box {
    val scale = max(width.toFloat() / w, height.toFloat() / h)
    val (cw, ch) = width / scale to height / scale
    return Box((w - cw) / 2, (h - ch) / 2, (w + cw) / 2, (h + ch) / 2)
}

/**
 * The part of a [w] x [h] picture shown as wide as [aspect] (width by height): the [saved] part (fractions of the
 * picture) made that wide around its middle, or without one the middle of the picture, as large as fits.
 */
fun cropFor(saved: Box?, w: Int, h: Int, aspect: Float): Box {
    if (saved == null) return fillCrop(w, h, (aspect * 10_000).roundToInt().coerceAtLeast(1), 10_000)
    val middle = Box(saved.left * w, saved.top * h, saved.right * w, saved.bottom * h)
    return moveCrop(middle, 0f, 0f, 1f, w, h, aspect)
}

/**
 * [crop] of a [w] x [h] picture moved by [dx], [dy] pixels and made [zoom] times smaller around its middle, as wide as
 * [aspect]: never larger than the picture, nor smaller than a tenth of it, and within it.
 */
fun moveCrop(crop: Box, dx: Float, dy: Float, zoom: Float, w: Int, h: Int, aspect: Float): Box {
    val largest = min(h.toFloat(), w / aspect)
    val smallest = min(largest, min(w, h) * MIN_CROP)
    val z = if (zoom > 0f && zoom.isFinite()) zoom else 1f
    val height = (crop.height / z).coerceIn(smallest, largest)
    val width = height * aspect
    val x = (crop.left + crop.right) / 2 + dx
    val y = (crop.top + crop.bottom) / 2 + dy
    val left = (x - width / 2).coerceIn(0f, w - width)
    val top = (y - height / 2).coerceIn(0f, h - height)
    return Box(left, top, left + width, top + height)
}

/** A crop as kept in the settings: fractions of the picture, "left,top,right,bottom"; "" for the middle. */
fun Box.toPref(w: Int, h: Int): String = listOf(left / w, top / h, right / w, bottom / h).joinToString(",")

/** The crop kept as [toPref] wrote it, in fractions of the picture; null for the middle. */
fun cropPref(pref: String): Box? {
    val v = pref.split(",").mapNotNull { it.toFloatOrNull() }
    if (v.size != 4 || v.any { !it.isFinite() } || v[2] <= v[0] || v[3] <= v[1]) return null
    return Box(v[0], v[1], v[2], v[3])
}

/** Where the cover lies on a [width] x [height] screen: a square of [percent] of the narrower side, in the middle. */
fun coverBox(width: Int, height: Int, percent: Int): Box {
    val side = min(width, height) * percent.coerceIn(10, 100) / 100f
    val (left, top) = (width - side) / 2 to (height - side) / 2
    return Box(left, top, left + side, top + side)
}

/** How the cover lies over the image: its size in percent of the narrower side, how opaque and how much darker. */
data class CoverLook(val size: Int, val opacity: Int, val shade: Int)

/** The [crop] of [image] as [width] x [height] pixels, black without an image. */
fun backdropPicture(image: Bitmap?, crop: Box, width: Int, height: Int): Bitmap {
    val out = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(out)
    canvas.drawColor(Color.BLACK)
    image?.let { canvas.drawBitmap(it, crop.toRect(), Rect(0, 0, width, height), Paint(Paint.FILTER_BITMAP_FLAG)) }
    return out
}

/**
 * The [cover] as it lies over the image, [side] pixels square, as [look] says: rounded, as opaque and dark as set.
 * Its pixels are premultiplied, as the visualizer takes a cover.
 */
fun coverPicture(cover: Bitmap, look: CoverLook, side: Int): Bitmap {
    val out = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(out)
    val box = RectF(0f, 0f, side.toFloat(), side.toFloat())
    val light = 1f - look.shade.coerceIn(0, 100) / 100f
    val paint = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG).apply {
        alpha = (look.opacity.coerceIn(0, 100) * 255 / 100f).roundToInt()
        colorFilter = ColorMatrixColorFilter(ColorMatrix().apply { setScale(light, light, light, 1f) })
    }
    val corner = side * 0.03f
    canvas.clipPath(Path().apply { addRoundRect(box, corner, corner, Path.Direction.CW) })
    canvas.drawBitmap(cover, Rect(0, 0, cover.width, cover.height), box, paint)
    return out
}

private fun Box.toRect() = Rect(left.roundToInt(), top.roundToInt(), right.roundToInt(), bottom.roundToInt())

/** The pixels as RGBA bytes by rows (premultiplied, as Android keeps them), as the visualizer takes them. */
fun Bitmap.rgba(): ByteArray = ByteBuffer.allocate(byteCount).also { copyPixelsToBuffer(it) }.array()
