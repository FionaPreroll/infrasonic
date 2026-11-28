// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.components

import kotlin.math.log2
import kotlin.math.pow

/** Bands the spectrum behind the equalizer curve is analysed in, from 20 Hz to 20 kHz. */
const val SPECTRUM_BANDS = 192

/**
 * Where the spectrum's levels go in the equalizer graph: 0 dBFS at the top, −66 dBFS at the bottom, tilted
 * 4.5 dB an octave around 1 kHz so that music lies about level. The ±12 dB grid of the equalizer stays as it is.
 */
object SpectrumScale {
    const val RANGE_DB = 66f
    const val TILT_DB = 4.5f

    /** The middle of band [band] of [bands], spaced evenly on a logarithmic scale from 20 Hz to 20 kHz. */
    fun freq(band: Int, bands: Int): Double = 20.0 * 1000.0.pow((band + 0.5) / bands)

    /** How far down the graph [db] at [freq] goes: 0 at the top, 1 at the bottom. */
    fun depth(db: Float, freq: Double): Float = (-(db + TILT_DB * log2(freq / 1000.0).toFloat()) / RANGE_DB).coerceIn(0f, 1f)
}

/**
 * The spectrum behind the equalizer curve: [levels] before the equalizer in dBFS, one per band of [SpectrumScale],
 * the [peaks] they reached (null: not shown), whether the line [before] the equalizer shows too, the equalizer's
 * [preamp], and how much of it shows ([alpha], for fading in and out).
 */
class GraphSpectrum(val levels: List<Float>, val peaks: List<Float>?, val before: Boolean, val preamp: Float, val alpha: Float)
