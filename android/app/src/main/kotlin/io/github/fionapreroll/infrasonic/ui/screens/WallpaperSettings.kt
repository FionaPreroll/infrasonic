// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import android.app.WallpaperManager
import android.content.ActivityNotFoundException
import android.content.ComponentName
import android.content.Intent
import android.graphics.Bitmap
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.LocalNav
import io.github.fionapreroll.infrasonic.ui.Routes
import io.github.fionapreroll.infrasonic.ui.Screen
import io.github.fionapreroll.infrasonic.ui.components.SectionTitle
import io.github.fionapreroll.infrasonic.ui.toast
import io.github.fionapreroll.infrasonic.visualizer.AUTO
import io.github.fionapreroll.infrasonic.visualizer.frameRates
import io.github.fionapreroll.infrasonic.wallpaper.VisualizerWallpaper
import io.github.fionapreroll.infrasonic.wallpaper.WallpaperImage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The thumbnail's longest side. */
private const val THUMBNAIL = 256

/**
 * Settings › Visualizer › Live wallpaper: whether it is the phone's wallpaper, its image, and what shows over the image
 * while music plays (the cover, the visualizer). Not on TVs, which have no live wallpapers.
 */
@Composable
fun WallpaperSettingsScreen() {
    val prefs = Graph.prefs
    Screen(stringResource(R.string.wallpaper)) {
        Column(Modifier.verticalScroll(rememberScrollState())) {
            WallpaperSet()
            SectionTitle(stringResource(R.string.wallpaper_image))
            ImageRow()
            PrefToggle(prefs.wallpaperParallax, R.string.wallpaper_parallax, R.string.wallpaper_parallax_hint)

            HorizontalDivider()
            SectionTitle(stringResource(R.string.wallpaper_cover_section))
            PrefToggle(prefs.wallpaperCover, R.string.wallpaper_cover, R.string.wallpaper_cover_hint)
            if (prefs.wallpaperCover.flow.collectAsState().value) {
                PrefSlider(prefs.wallpaperCoverSize, R.string.wallpaper_cover_size, 30..100, 5, { percent(it) })
                PrefSlider(prefs.wallpaperCoverOpacity, R.string.wallpaper_opacity, 10..100, 5, { percent(it) })
                PrefSlider(prefs.wallpaperCoverShade, R.string.wallpaper_cover_shade, 0..90, 5, { percent(it) })
            }

            HorizontalDivider()
            SectionTitle(stringResource(R.string.wallpaper_visualizer_section))
            PrefToggle(prefs.wallpaperVisualizer, R.string.wallpaper_visualizer, R.string.wallpaper_visualizer_hint)
            if (prefs.wallpaperVisualizer.flow.collectAsState().value) {
                PrefSlider(prefs.wallpaperVisualizerOpacity, R.string.wallpaper_opacity, 10..100, 5, { percent(it) })
                val fps by prefs.wallpaperFps.flow.collectAsState()
                val display = LocalView.current.display
                val rates = remember(display) { frameRates(display?.supportedModes.orEmpty().map { it.refreshRate }) }
                Choice(
                    stringResource(R.string.visualizer_fps),
                    rates,
                    fps,
                    { if (it == AUTO) stringResource(R.string.visualizer_fps_auto) else stringResource(R.string.visualizer_fps_value, it) },
                    hint = stringResource(R.string.wallpaper_fps_hint),
                ) { prefs.wallpaperFps.value = it }
            }
            PrefToggle(prefs.wallpaperFade, R.string.wallpaper_fade, R.string.wallpaper_fade_hint)
        }
    }
}

/** Whether the live wallpaper is the phone's, and a button that sets it (Android shows it first and asks where). */
@Composable
private fun WallpaperSet() {
    val context = LocalContext.current
    var set by remember { mutableStateOf(VisualizerWallpaper.isSet(context)) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { set = VisualizerWallpaper.isSet(context) }
    ListItem(
        modifier = Modifier.testTag("wallpaper-set"),
        headlineContent = { Text(stringResource(if (set) R.string.wallpaper_is_set else R.string.wallpaper_not_set)) },
        trailingContent = {
            OutlinedButton(onClick = {
                val intent = Intent(WallpaperManager.ACTION_CHANGE_LIVE_WALLPAPER)
                    .putExtra(WallpaperManager.EXTRA_LIVE_WALLPAPER_COMPONENT, ComponentName(context, VisualizerWallpaper::class.java))
                try {
                    context.startActivity(intent)
                } catch (_: ActivityNotFoundException) {
                    context.toast(R.string.wallpaper_unsupported)
                }
            }) { Text(stringResource(R.string.wallpaper_set)) }
        },
    )
}

/** The image under it all: a thumbnail, a button to pick one from the gallery, and one to remove it. */
@Composable
private fun ImageRow() {
    val context = LocalContext.current
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    val version by Graph.prefs.wallpaperImage.flow.collectAsState()
    val thumbnail by produceState<Bitmap?>(null, version) {
        value = withContext(Dispatchers.IO) { WallpaperImage.load(context, THUMBNAIL, THUMBNAIL) }
    }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) scope.launch { if (!WallpaperImage.pick(context, uri)) context.toast(R.string.wallpaper_image_failed) }
    }
    Row(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        val shape = RoundedCornerShape(8.dp)
        Box(Modifier.size(56.dp, 100.dp).clip(shape).background(MaterialTheme.colorScheme.surfaceVariant, shape)) {
            thumbnail?.let { Image(it.asImageBitmap(), null, Modifier.size(56.dp, 100.dp), contentScale = ContentScale.Crop) }
        }
        Column(Modifier.padding(start = 16.dp)) {
            Text(
                stringResource(R.string.wallpaper_image_hint),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Row(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }) {
                    Text(stringResource(R.string.wallpaper_image_pick))
                }
                if (thumbnail != null) {
                    OutlinedButton(onClick = { nav.navigate(Routes.WALLPAPER_CROP) }, Modifier.testTag("wallpaper-crop-open")) {
                        Text(stringResource(R.string.wallpaper_crop))
                    }
                }
            }
            if (thumbnail != null) {
                OutlinedButton(onClick = { WallpaperImage.remove(context) }, Modifier.padding(top = 8.dp)) { Text(stringResource(R.string.remove)) }
            }
        }
    }
}
