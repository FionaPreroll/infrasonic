// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.components

import android.view.KeyEvent.KEYCODE_DPAD_DOWN
import android.view.KeyEvent.KEYCODE_DPAD_LEFT
import android.view.KeyEvent.KEYCODE_DPAD_RIGHT
import android.view.KeyEvent.KEYCODE_DPAD_UP
import androidx.compose.material3.Slider
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalFocusManager
import io.github.fionapreroll.infrasonic.ui.focusFrame
import io.github.fionapreroll.infrasonic.ui.rememberKeyLevel

/** Where a slider at [value] goes on [keyCode]: ◀ ▶ a [step] down or up, within [range]; null for other keys. */
fun sliderKeyStep(keyCode: Int, value: Float, range: ClosedFloatingPointRange<Float>, step: Float): Float? = when (keyCode) {
    KEYCODE_DPAD_LEFT -> (value - step).coerceIn(range)
    KEYCODE_DPAD_RIGHT -> (value + step).coerceIn(range)
    else -> null
}

/**
 * Material's slider, also for a remote: ◀ ▶ move it by [step] (held, they keep going) and end the change each time,
 * ▲ ▼ go on to the row above or below (Material's slider takes all four arrows itself, in hundredths of its range), and
 * a frame shows the focus on a TV.
 */
@Composable
fun StepSlider(
    value: Float,
    onValueChange: (Float) -> Unit,
    step: Float,
    modifier: Modifier = Modifier,
    valueRange: ClosedFloatingPointRange<Float> = 0f..1f,
    steps: Int = 0,
    onValueChangeFinished: (() -> Unit)? = null,
) {
    val focus = LocalFocusManager.current
    val keys = rememberKeyLevel(value)
    Slider(
        value,
        onValueChange,
        modifier.focusFrame().onPreviewKeyEvent { e ->
            val code = e.nativeKeyEvent.keyCode
            val down = e.type == KeyEventType.KeyDown
            if (code == KEYCODE_DPAD_UP || code == KEYCODE_DPAD_DOWN) {
                if (down) focus.moveFocus(if (code == KEYCODE_DPAD_UP) FocusDirection.Up else FocusDirection.Down)
                return@onPreviewKeyEvent true
            }
            val v = sliderKeyStep(code, keys.level, valueRange, step) ?: return@onPreviewKeyEvent false
            if (down) {
                keys.level = v
                onValueChange(v)
                onValueChangeFinished?.invoke()
            }
            true
        },
        valueRange = valueRange,
        steps = steps,
        onValueChangeFinished = onValueChangeFinished,
    )
}
