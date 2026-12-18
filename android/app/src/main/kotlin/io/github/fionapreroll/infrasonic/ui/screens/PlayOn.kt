// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import android.content.Context
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ConnectedTv
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.LinkOff
import androidx.compose.material.icons.filled.Smartphone
import androidx.compose.material.icons.filled.Tv
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.PairedTv
import io.github.fionapreroll.infrasonic.core.ServerAuth
import io.github.fionapreroll.infrasonic.core.TvException
import io.github.fionapreroll.infrasonic.core.TvRefusal
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.remote.NameAccess
import io.github.fionapreroll.infrasonic.remote.PlayingOn
import io.github.fionapreroll.infrasonic.remote.RelayService
import io.github.fionapreroll.infrasonic.ui.LocalTv
import io.github.fionapreroll.infrasonic.ui.components.ConfirmDialog
import kotlinx.coroutines.launch

/** The button in the player for where it plays: this phone or a TV (highlighted while one plays). */
@Composable
fun PlayOnButton() {
    if (LocalTv.current) return
    val on by Graph.tv.on.collectAsState()
    var open by remember { mutableStateOf(false) }
    IconButton(onClick = { open = true }) {
        Icon(
            if (on is PlayingOn.Here) Icons.Default.Tv else Icons.Default.ConnectedTv,
            stringResource(R.string.remote_play_on),
            tint = if (on is PlayingOn.Here) LocalContentColor.current else MaterialTheme.colorScheme.primary,
        )
    }
    if (open) PlayOnSheet { open = false }
}

/** What the pairing dialog knows already: from the network, a pairing link, or nothing (typed in). */
private data class PairTarget(val address: String? = null, val port: Int? = null, val id: String? = null, val code: String = "")

/**
 * "Play on …": this phone, the paired TVs (with whether they are connected or in this network), the TVs in this network
 * not paired yet, and a TV by its address. Choosing a TV hands it what plays; choosing the phone takes it back. In a
 * Wi-Fi the user has not allowed, it asks first and looks for nothing until then (remote/KnownNetworks.kt).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PlayOnSheet(onDismiss: () -> Unit) {
    val control = Graph.tv
    val on by control.on.collectAsState()
    val paired by control.tvs.collectAsState()
    val found by control.discovery.found.collectAsState()
    val allowed by control.networks.allowed.collectAsState()
    val here by control.networks.here.collectAsState()
    DisposableEffect(Unit) {
        // The discovery starts only once the network is allowed (TvDiscovery.allow).
        control.discovery.start()
        onDispose { control.discovery.stop() }
    }
    // Once per sheet, the first time there is a Wi-Fi without a name: why the app would ask for the location.
    var explaining by remember {
        mutableStateOf(
            !control.networks.askEveryTime && control.networks.here.value?.let { it.wifi && it.name == null } == true &&
                control.networks.access() == NameAccess.NOT_GRANTED,
        )
    }
    var pairing by remember { mutableStateOf<PairTarget?>(null) }
    var forgetting by remember { mutableStateOf<PairedTv?>(null) }
    val current = when (val o = on) {
        is PlayingOn.Here -> null
        is PlayingOn.Connecting -> o.tv.id
        is PlayingOn.Tv -> o.tv.id
    }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(Modifier.verticalScroll(rememberScrollState()).padding(bottom = 16.dp)) {
            Text(
                stringResource(R.string.remote_play_on),
                Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
                style = MaterialTheme.typography.titleLarge,
            )
            Device(Icons.Default.Smartphone, stringResource(R.string.remote_this_phone), null, selected = current == null) {
                control.playHere()
                onDismiss()
            }
            val network = here
            if (!allowed && network != null) {
                UnknownNetwork(network, onDeny = onDismiss)
            } else if (!allowed) {
                Text(
                    stringResource(R.string.no_local_network),
                    Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (allowed) paired.forEach { tv ->
                val status = when {
                    tv.id != current -> stringResource(R.string.remote_in_network).takeIf { found.any { it.id == tv.id } }
                    on is PlayingOn.Tv -> stringResource(R.string.remote_connected)
                    else -> (on as? PlayingOn.Connecting)?.lost?.let { stringResource(R.string.remote_reconnecting, it) }
                        ?: stringResource(R.string.remote_connecting)
                }
                Device(
                    Icons.Default.Tv,
                    tv.name,
                    status,
                    selected = tv.id == current,
                    trailing = {
                        IconButton(onClick = { forgetting = tv }) { Icon(Icons.Default.Delete, stringResource(R.string.remote_forget)) }
                    },
                ) {
                    control.playOn(tv)
                    onDismiss()
                }
            }
            if (allowed) found.filter { f -> paired.none { it.id == f.id } }.forEach { f ->
                Device(Icons.Default.Tv, f.name, stringResource(R.string.remote_new_tv), selected = false) {
                    pairing = PairTarget(f.address, f.port, f.id)
                }
            }
            if (current != null) {
                Device(Icons.Default.LinkOff, stringResource(R.string.remote_disconnect), null, selected = false) {
                    control.disconnect()
                    onDismiss()
                }
            }
            if (allowed) Device(Icons.Default.Add, stringResource(R.string.remote_add), null, selected = false) { pairing = PairTarget() }
            if (allowed) Text(
                stringResource(R.string.remote_help),
                Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
    pairing?.let { target ->
        PairDialog(target) { tv ->
            pairing = null
            if (tv != null) {
                control.playOn(tv)
                onDismiss()
            }
        }
    }
    forgetting?.let { tv ->
        ConfirmDialog(stringResource(R.string.remote_forget_confirm, tv.name), { forgetting = null }) { control.forget(tv) }
    }
    if (explaining) WifiNamesDialog { explaining = false }
}

@Composable
private fun Device(
    icon: ImageVector,
    name: String,
    status: String?,
    selected: Boolean,
    trailing: (@Composable () -> Unit)? = null,
    onClick: () -> Unit,
) {
    val color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface
    ListItem(
        headlineContent = { Text(name) },
        supportingContent = status?.let { { Text(it) } },
        leadingContent = { Icon(icon, null) },
        trailingContent = trailing,
        colors = ListItemDefaults.colors(headlineColor = color, leadingIconColor = color),
        modifier = Modifier.clickable(onClick = onClick),
    )
}

/** Pair with a TV: its address if not known yet, and the code it shows. [onDone] gets the TV, or null if left. */
@Composable
private fun PairDialog(target: PairTarget, onDone: (PairedTv?) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var address by remember { mutableStateOf(target.address.orEmpty()) }
    var port by remember { mutableStateOf(target.port?.toString().orEmpty()) }
    var code by remember { mutableStateOf(target.code) }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val portNumber = port.toIntOrNull()?.takeIf { it in 1..65_535 }
    val number = KeyboardOptions(keyboardType = KeyboardType.Number)
    AlertDialog(
        onDismissRequest = { if (!busy) onDone(null) },
        title = { Text(stringResource(R.string.remote_pair_title)) },
        text = {
            Column {
                if (target.address == null) {
                    OutlinedTextField(
                        address,
                        { address = it.trim().take(64) },
                        label = { Text(stringResource(R.string.remote_address)) },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    )
                    OutlinedTextField(
                        port,
                        { port = it.filter(Char::isDigit).take(5) },
                        label = { Text(stringResource(R.string.remote_port)) },
                        singleLine = true,
                        keyboardOptions = number,
                    )
                } else if (target.code.isNotEmpty()) {
                    Text(stringResource(R.string.remote_link_hint, address))
                }
                Text(stringResource(R.string.remote_code_hint), Modifier.padding(vertical = 8.dp))
                OutlinedTextField(
                    code,
                    { code = it.filter(Char::isDigit).take(6) },
                    label = { Text(stringResource(R.string.remote_code)) },
                    singleLine = true,
                    keyboardOptions = number,
                )
                error?.let { Text(it, Modifier.padding(top = 8.dp), color = MaterialTheme.colorScheme.error) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy && address.isNotBlank() && portNumber != null && code.length == 6,
                onClick = {
                    busy = true
                    error = null
                    scope.launch {
                        try {
                            onDone(Graph.tv.pair(address, portNumber ?: return@launch, code, target.id))
                        } catch (e: TvException) {
                            error = pairingError(context, e)
                        } finally {
                            busy = false
                        }
                    }
                },
            ) { Text(stringResource(R.string.remote_pair)) }
        },
        dismissButton = { TextButton(enabled = !busy, onClick = { onDone(null) }) { Text(stringResource(R.string.cancel)) } },
    )
}

private fun pairingError(context: Context, e: TvException): String = when (e) {
    is TvException.Refused -> context.getString(
        when (e.refusal) {
            TvRefusal.WRONG_CODE -> R.string.remote_wrong_code
            TvRefusal.PAIRING_CLOSED -> R.string.remote_pairing_closed
            TvRefusal.VERSION -> R.string.remote_version
            TvRefusal.BUSY -> R.string.remote_busy
            TvRefusal.TOO_MANY_PHONES -> R.string.remote_too_many
            TvRefusal.UNKNOWN_PHONE, TvRefusal.OTHER -> R.string.remote_unreachable
        },
    )
    is TvException.Network -> context.getString(R.string.remote_unreachable)
    is TvException.Invalid -> e.reason
}

/**
 * The phone's dialogs for TVs, wherever the app is: pairing from a TV's link (its QR code, opened by the camera),
 * handing a TV without a server this phone's, and letting a TV play the music on this phone.
 */
@Composable
fun PlayOnDialogs() {
    if (LocalTv.current) return
    val control = Graph.tv
    val link by control.link.collectAsState()
    link?.let { l ->
        PairDialog(PairTarget(l.address, l.port.toInt(), l.id, l.code)) { tv ->
            control.link.value = null
            tv?.let(control::playOn)
        }
    }
    val offer by control.offerServer.collectAsState()
    val library by control.offerLibrary.collectAsState()
    // One question at a time: the server first, as the TV cannot play anything without one.
    offer?.let { tv -> HandServerToTv(tv) { control.offerServer.value = null } }
        ?: library?.let { tv -> LibraryToTv(tv) { allow -> control.answerLibrary(tv, allow) } }
}

/** Ask once per TV whether [tv] may play the music on this phone: one paired from a stranger's QR code gets no token. */
@Composable
private fun LibraryToTv(tv: PairedTv, onDone: (Boolean) -> Unit) {
    AlertDialog(
        onDismissRequest = { onDone(false) },
        title = { Text(stringResource(R.string.remote_library_title, tv.name)) },
        text = { Text(stringResource(R.string.remote_library_hint)) },
        confirmButton = { TextButton(onClick = { onDone(true) }) { Text(stringResource(R.string.remote_library_allow)) } },
        dismissButton = { TextButton(onClick = { onDone(false) }) { Text(stringResource(R.string.remote_server_not_now)) } },
    )
}

/** Offer [tv] this phone's server: never a password, so a server that needs one is for logging in on the TV. */
@Composable
private fun HandServerToTv(tv: PairedTv, onDone: () -> Unit) {
    val profile = Graph.servers.active()
    if (profile == null) {
        LaunchedEffect(Unit) { onDone() }
        return
    }
    val plain = profile.auth is ServerAuth.Plain
    // Through the relay the TV needs no login of its own, not even for a server that wants the password.
    val relay by RelayService.isRunning.collectAsState()
    AlertDialog(
        onDismissRequest = onDone,
        title = { Text(stringResource(R.string.remote_server_title, tv.name)) },
        text = {
            Column {
                Text(stringResource(if (plain) R.string.remote_server_plain else R.string.remote_server_hint, profile.name))
                if (relay) Text(stringResource(R.string.remote_server_relay_hint), Modifier.padding(top = 8.dp))
            }
        },
        confirmButton = {
            Row {
                if (relay) {
                    TextButton(onClick = {
                        Graph.tv.handServer(tv, profile, viaRelay = true)
                        onDone()
                    }) { Text(stringResource(R.string.remote_server_relay)) }
                }
                if (!plain) {
                    TextButton(onClick = {
                        Graph.tv.handServer(tv, profile, viaRelay = false)
                        onDone()
                    }) { Text(stringResource(R.string.remote_server_give)) }
                }
            }
        },
        dismissButton = {
            TextButton(onClick = onDone) { Text(stringResource(if (plain) R.string.ok else R.string.remote_server_not_now)) }
        },
    )
}
