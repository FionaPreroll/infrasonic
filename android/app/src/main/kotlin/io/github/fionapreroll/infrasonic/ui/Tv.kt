// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import android.app.UiModeManager
import android.content.Context
import android.content.res.Configuration
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.core.content.getSystemService

/** Whether the app runs on a TV (Android TV, Google TV, Fire TV), which has a remote instead of a touchscreen. */
fun Context.isTv(): Boolean = getSystemService<UiModeManager>()?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION

/** Whether the screens are the TV's ([isTv]): dark, for the remote, opening with the player. */
val LocalTv = staticCompositionLocalOf { false }
