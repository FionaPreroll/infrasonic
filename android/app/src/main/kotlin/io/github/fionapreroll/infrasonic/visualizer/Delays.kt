// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import io.github.fionapreroll.infrasonic.playback.OutputDevice
import io.github.fionapreroll.infrasonic.playback.OutputKind
import org.json.JSONObject

/*
 * How long the visualizer's picture waits for the sound, for each output: saved as a JSON object of milliseconds by
 * [OutputDevice.key], like the equalizer of each output.
 */
const val MAX_DELAY_MS = 500

/** The delay for [device]: as set, or else 200 ms over Bluetooth (heard 150 to 300 ms late) and none otherwise. */
fun visualizerDelay(saved: String, device: OutputDevice): Int {
    val set = runCatching { JSONObject(saved).optInt(device.key, -1) }.getOrDefault(-1)
    return when {
        set >= 0 -> set.coerceAtMost(MAX_DELAY_MS)
        device.kind == OutputKind.Bluetooth -> 200
        else -> 0
    }
}

/** [saved] with the delay for [device] set to [ms]. */
fun withVisualizerDelay(saved: String, device: OutputDevice, ms: Int): String =
    (runCatching { JSONObject(saved) }.getOrNull() ?: JSONObject()).put(device.key, ms.coerceIn(0, MAX_DELAY_MS)).toString()
