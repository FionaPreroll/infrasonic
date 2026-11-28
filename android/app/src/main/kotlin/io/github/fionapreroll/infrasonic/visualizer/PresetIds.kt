// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

/*
 * The visualizer knows a preset by its id: the path in the collection, such as `Fractal/Name.milk`, so that it stays
 * the same across updates of the collection; the visualizer's own scenes are `builtin:…`.
 */
const val OSCILLOSCOPE = "builtin:oscilloscope"
const val WATERFALL = "builtin:waterfall"

/** The name of a preset of the collections: its file name without `.milk`. */
fun presetName(id: String): String =
    id.substringAfterLast('/').let { if (it.endsWith(".milk", ignoreCase = true)) it.dropLast(5) else it }
