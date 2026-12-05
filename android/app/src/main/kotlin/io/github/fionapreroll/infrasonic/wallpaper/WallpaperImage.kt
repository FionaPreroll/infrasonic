// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.wallpaper

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Build
import io.github.fionapreroll.infrasonic.data.Graph
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.math.max

/**
 * The live wallpaper's image: picked once from the gallery, kept in the app as a JPEG at most [MAX_SIDE] pixels long
 * (Android lets no app read the wallpaper set before without access to all files, and forgets it once a live
 * wallpaper is set).
 */
object WallpaperImage {
    /** Sharp on any phone's screen, and within what the visualizer takes as a backdrop. */
    const val MAX_SIDE = 3072
    private const val QUALITY = 92

    private fun file(context: Context) = File(context.filesDir, "wallpaper/image.jpg")

    /** Take [uri] as the image; false if it is no image Android can read. */
    suspend fun pick(context: Context, uri: Uri): Boolean = withContext(Dispatchers.IO) {
        val bitmap = runCatching { decode(context, uri) }.getOrNull() ?: return@withContext false
        val target = file(context)
        target.parentFile?.mkdirs()
        val part = File(target.path + ".part")
        part.outputStream().use { bitmap.compress(Bitmap.CompressFormat.JPEG, QUALITY, it) }
        part.renameTo(target)
        changed()
        true
    }

    fun remove(context: Context) {
        file(context).delete()
        changed()
    }

    private fun changed() {
        Graph.prefs.wallpaperImage.value += 1
    }

    /** The image, if one was picked, read only as large as it must be to fill [width] x [height] pixels. */
    fun load(context: Context, width: Int, height: Int): Bitmap? {
        val path = file(context).takeIf { it.isFile }?.path ?: return null
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(path, bounds)
        var sample = 1
        while (bounds.outWidth / (sample * 2) >= width && bounds.outHeight / (sample * 2) >= height) sample *= 2
        return BitmapFactory.decodeFile(path, BitmapFactory.Options().apply { inSampleSize = sample })
    }

    /** [uri] decoded at most [MAX_SIDE] long, turned as the camera took it (Android 9 and later). */
    private fun decode(context: Context, uri: Uri): Bitmap? {
        if (Build.VERSION.SDK_INT >= 28) {
            return ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { decoder, info, _ ->
                val longest = max(info.size.width, info.size.height)
                if (longest > MAX_SIDE) {
                    decoder.setTargetSize(info.size.width * MAX_SIDE / longest, info.size.height * MAX_SIDE / longest)
                }
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            }
        }
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        context.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
        var sample = 1
        while (max(bounds.outWidth, bounds.outHeight) / sample > MAX_SIDE) sample *= 2
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        return context.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) }
    }
}
