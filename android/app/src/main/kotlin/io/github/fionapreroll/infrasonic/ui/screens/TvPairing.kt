// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.PairedPhone
import io.github.fionapreroll.infrasonic.core.QrCode
import io.github.fionapreroll.infrasonic.core.qrCode
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.remote.TvReceiver
import io.github.fionapreroll.infrasonic.ui.components.SidePanel

/**
 * On the TV, in a panel at the side: pairing a phone. While it shows, one phone may pair with the code; the QR code holds
 * the TV's address, key and code for a phone's camera, and the address is there to type in where the network hides the
 * TV. Below, the phones the TV knows, with the connected ones marked, to forget one.
 */
@Composable
fun TvPairingPanel(onDismiss: () -> Unit) {
    val receiver = Graph.receiver ?: return
    val code by receiver.code.collectAsState()
    val phones by receiver.phones.collectAsState()
    DisposableEffect(receiver) {
        receiver.openPairing()
        onDispose { receiver.closePairing() }
    }
    val address = remember(code) { receiver.address() }
    val qr = remember(code) { code?.let(receiver::link)?.let(::qrCode) }
    SidePanel(onDismiss) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(start = 24.dp)) {
            Text(stringResource(R.string.tv_pair_phone), style = MaterialTheme.typography.headlineSmall)
            Spacer(Modifier.size(16.dp))
            OutlinedButton(onClick = receiver::openPairing) { Text(stringResource(R.string.tv_pair_again)) }
            Spacer(Modifier.size(16.dp))
            if (code != null) {
                Text(
                    code.orEmpty().chunked(3).joinToString(" "),
                    style = MaterialTheme.typography.displayMedium,
                    fontFamily = FontFamily.Monospace,
                )
                address?.let { (ip, port) ->
                    Text(stringResource(R.string.tv_pair_address, ip, port), style = MaterialTheme.typography.titleMedium)
                }
                qr?.let {
                    Spacer(Modifier.size(16.dp))
                    QrImage(it, Modifier.size(200.dp))
                }
                Spacer(Modifier.size(16.dp))
                Text(stringResource(R.string.tv_pair_steps), color = MaterialTheme.colorScheme.onSurfaceVariant)
            } else {
                Text(stringResource(R.string.tv_pair_closed))
            }
            Spacer(Modifier.size(24.dp))
            Phones(receiver, phones)
        }
    }
}

@Composable
private fun Phones(receiver: TvReceiver, phones: List<PairedPhone>) {
    Text(stringResource(R.string.tv_phones), style = MaterialTheme.typography.titleLarge)
    if (phones.isEmpty()) Text(stringResource(R.string.tv_phones_none), color = MaterialTheme.colorScheme.onSurfaceVariant)
    phones.forEach { phone ->
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                if (phone.connected) stringResource(R.string.tv_phone_connected, phone.name) else phone.name,
                Modifier.weight(1f),
                style = MaterialTheme.typography.titleMedium,
            )
            Spacer(Modifier.width(16.dp))
            TextButton(onClick = { receiver.forget(phone) }) {
                Icon(Icons.Default.Delete, null)
                Spacer(Modifier.width(8.dp))
                Text(stringResource(R.string.tv_phone_forget, phone.name))
            }
        }
    }
}

/** A QR code, dark on white with the quiet zone of four modules around it that readers need. */
@Composable
private fun QrImage(qr: QrCode, modifier: Modifier) {
    val size = qr.size.toInt()
    Canvas(modifier) {
        val module = this.size.minDimension / (size + 8)
        drawRect(Color.White)
        for (y in 0 until size) {
            for (x in 0 until size) {
                if (qr.modules[y * size + x]) {
                    drawRect(Color.Black, Offset((x + 4) * module, (y + 4) * module), Size(module, module))
                }
            }
        }
    }
}

/** On the TV, when a paired phone hands over a server: take it or not. */
@Composable
fun TvServerOffer() {
    val receiver = Graph.receiver ?: return
    val handed = receiver.server.collectAsState().value ?: return
    val profile = handed.profile
    AlertDialog(
        onDismissRequest = { receiver.answerServer(false) },
        title = { Text(stringResource(R.string.tv_server_title)) },
        text = {
            val replaces = handed.replaces?.let { "\n\n" + stringResource(R.string.tv_server_replaces, it) }.orEmpty()
            Text(stringResource(R.string.tv_server_text, handed.phoneName, profile.name, profile.url) + replaces)
        },
        confirmButton = { TextButton(onClick = { receiver.answerServer(true) }) { Text(stringResource(R.string.tv_server_use)) } },
        dismissButton = { TextButton(onClick = { receiver.answerServer(false) }) { Text(stringResource(R.string.cancel)) } },
    )
}
