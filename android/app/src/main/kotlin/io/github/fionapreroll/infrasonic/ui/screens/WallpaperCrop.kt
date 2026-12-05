// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import android.content.Context
import android.graphics.Bitmap
import android.os.Build
import android.view.WindowManager
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.LocalNav
import io.github.fionapreroll.infrasonic.ui.Screen
import io.github.fionapreroll.infrasonic.wallpaper.Box as Part
import io.github.fionapreroll.infrasonic.wallpaper.PARALLAX
import io.github.fionapreroll.infrasonic.wallpaper.WallpaperImage
import io.github.fionapreroll.infrasonic.wallpaper.cropFor
import io.github.fionapreroll.infrasonic.wallpaper.cropPref
import io.github.fionapreroll.infrasonic.wallpaper.moveCrop
import io.github.fionapreroll.infrasonic.wallpaper.toPref
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** The image's longest side as read for choosing a part of it. */
private const val PREVIEW = 1600

/**
 * Settings › Visualizer › Live wallpaper › Choose part: the whole image, and over it a frame as wide as the screen (with
 * parallax as wide as the pages move through). Dragging moves the frame, two fingers change its size; what is outside
 * is dimmed. With parallax, lines mark the part the middle page shows.
 */
@Composable
fun WallpaperCropScreen() {
    val context = LocalContext.current
    val nav = LocalNav.current
    val prefs = Graph.prefs
    val version by prefs.wallpaperImage.flow.collectAsState()
    val parallax by prefs.wallpaperParallax.flow.collectAsState()
    val image by produceState<Bitmap?>(null, version) {
        value = withContext(Dispatchers.IO) { WallpaperImage.load(context, PREVIEW, PREVIEW) }
    }
    val aspect = screenAspect(context) * if (parallax) PARALLAX else 1f
    Screen(stringResource(R.string.wallpaper_crop)) {
        val bitmap = image ?: return@Screen
        val (w, h) = bitmap.width to bitmap.height
        var crop by remember(bitmap, aspect) { mutableStateOf(cropFor(cropPref(prefs.wallpaperCrop.value), w, h, aspect)) }
        Text(
            stringResource(R.string.wallpaper_crop_hint),
            Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Box(Modifier.weight(1f).fillMaxWidth().padding(16.dp)) {
            val picture = remember(bitmap) { bitmap.asImageBitmap() }
            Canvas(
                Modifier.fillMaxSize().testTag("wallpaper-crop").pointerInput(bitmap, aspect) {
                    detectTransformGestures { _, pan, zoom, _ ->
                        val scale = min(size.width.toFloat() / w, size.height.toFloat() / h)
                        crop = moveCrop(crop, pan.x / scale, pan.y / scale, 1f / zoom, w, h, aspect)
                    }
                },
            ) {
                val scale = min(size.width / w, size.height / h)
                val origin = Offset((size.width - w * scale) / 2, (size.height - h * scale) / 2)
                drawImage(
                    picture,
                    dstOffset = IntOffset(origin.x.roundToInt(), origin.y.roundToInt()),
                    dstSize = IntSize((w * scale).roundToInt(), (h * scale).roundToInt()),
                )
                val frame = Part(origin.x + crop.left * scale, origin.y + crop.top * scale, origin.x + crop.right * scale, origin.y + crop.bottom * scale)
                val dim = Color.Black.copy(alpha = 0.6f)
                val (right, bottom) = origin.x + w * scale to origin.y + h * scale
                drawRect(dim, Offset(origin.x, origin.y), Size(w * scale, frame.top - origin.y))
                drawRect(dim, Offset(origin.x, frame.bottom), Size(w * scale, bottom - frame.bottom))
                drawRect(dim, Offset(origin.x, frame.top), Size(frame.left - origin.x, frame.height))
                drawRect(dim, Offset(frame.right, frame.top), Size(right - frame.right, frame.height))
                drawRect(Color.White, Offset(frame.left, frame.top), Size(frame.width, frame.height), style = Stroke(2.dp.toPx()))
                if (parallax) {
                    val page = frame.width / PARALLAX
                    val left = frame.left + (frame.width - page) / 2
                    val faint = Color.White.copy(alpha = 0.5f)
                    for (x in listOf(left, left + page)) drawLine(faint, Offset(x, frame.top), Offset(x, frame.bottom), 1.dp.toPx())
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
            OutlinedButton(onClick = { crop = cropFor(null, w, h, aspect) }) { Text(stringResource(R.string.wallpaper_crop_middle)) }
            Button(onClick = {
                prefs.wallpaperCrop.value = crop.toPref(w, h)
                nav.popBackStack()
            }) { Text(stringResource(R.string.wallpaper_crop_done)) }
        }
    }
}

/** The screen's width by its height, upright: the wallpaper's shape on a phone. */
private fun screenAspect(context: Context): Float {
    val (w, h) = if (Build.VERSION.SDK_INT >= 30) {
        context.getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds.let { it.width() to it.height() }
    } else {
        context.resources.displayMetrics.let { it.widthPixels to it.heightPixels }
    }
    return min(w, h).toFloat() / max(w, h).coerceAtLeast(1)
}
