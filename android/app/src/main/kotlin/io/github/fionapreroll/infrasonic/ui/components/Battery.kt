// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.components

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.BluetoothClass
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.media.AudioDeviceInfo
import android.os.BatteryManager
import android.os.Build
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Bolt
import androidx.compose.material.icons.filled.DirectionsCar
import androidx.compose.material.icons.filled.Headphones
import androidx.compose.material.icons.filled.Speaker
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.core.content.ContextCompat
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.playback.AudioRoutes
import io.github.fionapreroll.infrasonic.playback.OutputKind

/** A battery's charge in percent, and whether it is charging. */
data class Charge(val percent: Int, val charging: Boolean = false)

/** Which icon a Bluetooth device gets. */
enum class BluetoothKind { Headphones, Speaker, Car }

/** Below these the battery shows amber and red, and with the setting "below 20 %" at all. */
const val BATTERY_LOW = 20
const val BATTERY_CRITICAL = 10

/** Whether a battery at [percent] shows, by the setting (0 never, 1 below 20 %, 2 always). */
fun batteryShown(setting: Int, percent: Int): Boolean = setting == 2 || (setting == 1 && percent < BATTERY_LOW)

fun batteryColor(percent: Int): Color = when {
    percent < BATTERY_CRITICAL -> Color(0xFFFF5449)
    percent < BATTERY_LOW -> Color(0xFFFFB300)
    else -> Color.White
}

/** The icon for a Bluetooth device of [deviceClass] ([BluetoothClass.Device]); speakers and car kits apart. */
fun bluetoothKind(deviceClass: Int?): BluetoothKind = when (deviceClass) {
    BluetoothClass.Device.AUDIO_VIDEO_CAR_AUDIO -> BluetoothKind.Car
    BluetoothClass.Device.AUDIO_VIDEO_LOUDSPEAKER, BluetoothClass.Device.AUDIO_VIDEO_PORTABLE_AUDIO,
    BluetoothClass.Device.AUDIO_VIDEO_HIFI_AUDIO, BluetoothClass.Device.AUDIO_VIDEO_VIDEO_DISPLAY_AND_LOUDSPEAKER,
    -> BluetoothKind.Speaker
    else -> BluetoothKind.Headphones
}

/** The permission that the Bluetooth device's battery needs ("Nearby devices"), or null before Android 12. */
val BLUETOOTH_PERMISSION: String? = if (Build.VERSION.SDK_INT >= 31) Manifest.permission.BLUETOOTH_CONNECT else null

fun Context.mayReadBluetooth(): Boolean =
    BLUETOOTH_PERMISSION == null || ContextCompat.checkSelfPermission(this, BLUETOOTH_PERMISSION) == PackageManager.PERMISSION_GRANTED

/**
 * A broadcast receiver for [actions] while the composition lasts; [onReceive] gets the sticky intent first, if any.
 * It is the app's: a second screen's context goes with the screen, and its receivers before the composition.
 */
@Composable
private fun Broadcasts(vararg actions: String, onReceive: (Intent) -> Unit) {
    val context = LocalContext.current.applicationContext
    DisposableEffect(context) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(c: Context, intent: Intent) = onReceive(intent)
        }
        val filter = IntentFilter().apply { actions.forEach(::addAction) }
        ContextCompat.registerReceiver(context, receiver, filter, ContextCompat.RECEIVER_NOT_EXPORTED)?.let(onReceive)
        onDispose { context.unregisterReceiver(receiver) }
    }
}

/** The phone's battery, kept current while shown. */
@Composable
fun rememberPhoneBattery(): Charge? {
    var charge by remember { mutableStateOf<Charge?>(null) }
    Broadcasts(Intent.ACTION_BATTERY_CHANGED) { i ->
        val level = i.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
        val scale = i.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
        val status = i.getIntExtra(BatteryManager.EXTRA_STATUS, 0)
        // TVs report a battery that is not there.
        val present = i.getBooleanExtra(BatteryManager.EXTRA_PRESENT, true)
        charge = if (present && level >= 0 && scale > 0) {
            Charge(level * 100 / scale, status == BatteryManager.BATTERY_STATUS_CHARGING || status == BatteryManager.BATTERY_STATUS_FULL)
        } else {
            null
        }
    }
    return charge
}

/** Sent by Android when a Bluetooth device reports its battery (not in the SDK, like the level itself). */
private const val BATTERY_LEVEL_CHANGED = "android.bluetooth.device.action.BATTERY_LEVEL_CHANGED"
private const val EXTRA_BATTERY_LEVEL = "android.bluetooth.device.extra.BATTERY_LEVEL"

/** The battery of the Bluetooth device the music plays on, while shown; null when there is none or it tells nothing. */
@Composable
fun rememberBluetoothBattery(): Pair<Charge, BluetoothKind>? {
    val context = LocalContext.current
    val output by Graph.equalizer.state.collectAsState()
    var device by remember { mutableStateOf<Pair<BluetoothDevice, BluetoothKind>?>(null) }
    var level by remember { mutableStateOf<Int?>(null) }
    LaunchedEffect(output.device) {
        device = if (output.device.kind == OutputKind.Bluetooth) bluetoothOutput(context) else null
        level = device?.first?.let(::batteryLevel)
    }
    Broadcasts(BATTERY_LEVEL_CHANGED) { i ->
        @Suppress("DEPRECATION") // getParcelableExtra(name, class) is Android 13 and later
        val from = i.getParcelableExtra<BluetoothDevice>(BluetoothDevice.EXTRA_DEVICE)
        if (from != null && from == device?.first) level = i.getIntExtra(EXTRA_BATTERY_LEVEL, -1)
    }
    val d = device ?: return null
    return level?.takeIf { it in 0..100 }?.let { Charge(it) to d.second }
}

/** The Bluetooth device media plays through, and its icon. */
@SuppressLint("MissingPermission") // checked in mayReadBluetooth
private fun bluetoothOutput(context: Context): Pair<BluetoothDevice, BluetoothKind>? {
    // The device's address comes with Android 9.
    if (Build.VERSION.SDK_INT < 28 || !context.mayReadBluetooth()) return null
    val info = Graph.routes.currentDevice()?.takeIf { AudioRoutes.kind(it.type) == OutputKind.Bluetooth } ?: return null
    val adapter = context.getSystemService(BluetoothManager::class.java)?.adapter ?: return null
    val device = runCatching { adapter.getRemoteDevice(info.address) }.getOrNull() ?: return null
    val kind = if (info.type == AudioDeviceInfo.TYPE_BLE_SPEAKER) {
        BluetoothKind.Speaker
    } else {
        bluetoothKind(runCatching { device.bluetoothClass?.deviceClass }.getOrNull())
    }
    return device to kind
}

/** The level the device last reported, through Android's hidden BluetoothDevice.getBatteryLevel (−1: none). */
@SuppressLint("DiscouragedPrivateApi") // open to apps ("unsupported", not blocked); null where it is gone
private fun batteryLevel(device: BluetoothDevice): Int? =
    runCatching { BluetoothDevice::class.java.getMethod("getBatteryLevel").invoke(device) as? Int }.getOrNull()

/** A slim battery with its percentage, amber below 20 % and red below 10 %, with a bolt while charging. */
@Composable
fun BatteryIndicator(charge: Charge, modifier: Modifier = Modifier, kind: BluetoothKind? = null) {
    val color = batteryColor(charge.percent)
    val label = stringResource(R.string.battery_level, charge.percent)
    Row(modifier.semantics { contentDescription = label }, verticalAlignment = Alignment.CenterVertically) {
        when (kind) {
            BluetoothKind.Headphones -> Icons.Default.Headphones
            BluetoothKind.Speaker -> Icons.Default.Speaker
            BluetoothKind.Car -> Icons.Default.DirectionsCar
            null -> null
        }?.let {
            Icon(it, null, Modifier.size(14.dp), tint = Color.White)
            Spacer(Modifier.width(3.dp))
        }
        Text("${charge.percent} %", color = color, style = MaterialTheme.typography.labelMedium)
        Spacer(Modifier.width(4.dp))
        Canvas(Modifier.size(width = 20.dp, height = 10.dp)) {
            val stroke = 1.dp.toPx()
            val nub = 2.dp.toPx()
            val body = Size(size.width - nub, size.height)
            drawRoundRect(color, size = body, cornerRadius = CornerRadius(2.dp.toPx()), style = Stroke(stroke))
            drawRect(color, Offset(body.width, size.height * 0.3f), Size(nub, size.height * 0.4f))
            val inner = stroke * 2
            val fill = (body.width - 2 * inner) * charge.percent.coerceIn(0, 100) / 100f
            drawRoundRect(color, Offset(inner, inner), Size(fill, body.height - 2 * inner), CornerRadius(1.dp.toPx()))
        }
        if (charge.charging) Icon(Icons.Default.Bolt, null, Modifier.padding(start = 1.dp).size(12.dp), tint = color)
    }
}
