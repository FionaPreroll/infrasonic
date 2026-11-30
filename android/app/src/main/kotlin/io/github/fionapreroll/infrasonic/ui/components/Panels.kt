// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.components

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import io.github.fionapreroll.infrasonic.ui.KeepFocus
import io.github.fionapreroll.infrasonic.ui.LocalTv
import io.github.fionapreroll.infrasonic.ui.TvSafeHorizontal
import io.github.fionapreroll.infrasonic.ui.TvSafeVertical

/** How wide a [SidePanel] is: a third to a half of a TV (960 dp wide at 1080p). */
private val PANEL_WIDTH = 440.dp

/**
 * A panel at the right edge, over the screen, for a TV's remote: the focus starts on its first element and stays inside
 * (it is a window of its own) until Back closes it.
 */
@Composable
fun SidePanel(onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    Dialog(onDismiss, DialogProperties(usePlatformDefaultWidth = false)) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.CenterEnd) {
            Surface(
                Modifier.fillMaxHeight().width(PANEL_WIDTH),
                shape = RoundedCornerShape(topStart = 24.dp, bottomStart = 24.dp),
                color = MaterialTheme.colorScheme.surfaceContainerLow,
            ) {
                KeepFocus {
                    Column(Modifier.padding(top = TvSafeVertical, bottom = TvSafeVertical, end = TvSafeHorizontal), content = content)
                }
            }
        }
    }
}

/** A sheet from the bottom on a touchscreen, a [SidePanel] on a TV, where a sheet from below looks out of place. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Sheet(onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    if (LocalTv.current) SidePanel(onDismiss, content) else ModalBottomSheet(onDismissRequest = onDismiss, content = content)
}
