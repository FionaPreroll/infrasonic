// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import android.Manifest
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Wifi
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.remote.LocalNetwork
import io.github.fionapreroll.infrasonic.remote.NameAccess
import io.github.fionapreroll.infrasonic.remote.shownWifi
import java.text.DateFormat
import java.util.Date

// The Wi-Fi networks in which the phone talks to TVs (remote/KnownNetworks.kt): their list in the settings, the
// question in another one, and why the app asks for the location permission.

/** Settings › Devices: the known Wi-Fi networks, each to remove, and whether Android tells the app their names. */
@Composable
internal fun MutableList<Setting>.knownNetworks() {
    heading(R.string.known_networks)
    val networks = Graph.tv.networks
    val known by networks.known.collectAsState()
    val here by networks.here.collectAsState()
    known.forEach { network ->
        row(shownWifi(network.name)) {
            val how = network.pairedWith?.let { stringResource(R.string.known_network_paired, it) }
                ?: stringResource(R.string.known_network_allowed, DateFormat.getDateInstance(DateFormat.MEDIUM).format(Date(network.since)))
            val connected = here?.name == network.name
            ListItem(
                leadingContent = {
                    Icon(Icons.Default.Wifi, null, tint = if (connected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                },
                headlineContent = { Text(shownWifi(network.name)) },
                supportingContent = { Text(if (connected) "$how · ${stringResource(R.string.known_network_connected)}" else how) },
                trailingContent = {
                    IconButton(onClick = { Graph.tv.forgetNetwork(network.name) }) {
                        Icon(Icons.Default.Close, stringResource(R.string.known_network_remove, shownWifi(network.name)))
                    }
                },
            )
        }
    }
    val hint = stringResource(if (known.isEmpty()) R.string.known_networks_none else R.string.known_networks_hint)
    row(hint) {
        Text(
            hint,
            Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
    }
    val names = stringResource(R.string.wifi_names)
    row(names) { WifiNamesRow(names) }
}

/** Whether Android tells the app the Wi-Fi's name; "Change" explains and asks, or opens where it is switched. */
@Composable
private fun WifiNamesRow(title: String) {
    val context = LocalContext.current
    val networks = Graph.tv.networks
    // Read again on each return: the permission and the location switch change outside the app.
    var resumed by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        resumed++
        onPauseOrDispose {}
    }
    val here by networks.here.collectAsState()
    val access = remember(here, resumed) { networks.access() }
    var explaining by remember { mutableStateOf(false) }
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = {
            Text(
                stringResource(
                    when (access) {
                        NameAccess.GRANTED -> R.string.wifi_names_granted
                        NameAccess.LOCATION_OFF -> R.string.wifi_names_location_off
                        NameAccess.NOT_GRANTED -> R.string.wifi_names_not_granted
                    },
                ),
            )
        },
        trailingContent = {
            TextButton(onClick = {
                when (access) {
                    NameAccess.NOT_GRANTED -> explaining = true
                    NameAccess.LOCATION_OFF -> runCatching { context.startActivity(Intent(Settings.ACTION_LOCATION_SOURCE_SETTINGS)) }
                    NameAccess.GRANTED -> runCatching {
                        context.startActivity(
                            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", context.packageName, null)),
                        )
                    }
                }
            }) { Text(stringResource(R.string.wifi_names_change)) }
        },
    )
    if (explaining) WifiNamesDialog { explaining = false }
}

/**
 * Why the app asks for the location permission: for the Wi-Fi's name alone. "Continue" opens Android's own question;
 * "Ask every time" leaves it, and the phone asks in every Wi-Fi.
 */
@Composable
internal fun WifiNamesDialog(onDone: () -> Unit) {
    val networks = Graph.tv.networks
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        networks.refresh()
        onDone()
    }
    AlertDialog(
        onDismissRequest = onDone,
        icon = { Icon(Icons.Default.Wifi, null) },
        title = { Text(stringResource(R.string.wifi_names_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(stringResource(R.string.wifi_names_explain))
                Text(
                    stringResource(R.string.wifi_names_explain_hint),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = {
                ask.launch(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION))
            }) { Text(stringResource(R.string.wifi_names_continue)) }
        },
        dismissButton = {
            TextButton(onClick = {
                networks.askEveryTime = true
                onDone()
            }) { Text(stringResource(R.string.wifi_names_ask)) }
        },
    )
}

/**
 * "Play on …" in a network the user has not allowed: nothing has gone out yet. [here] is remembered, allowed until the
 * phone leaves it, or not; one whose name Android does not tell cannot be remembered.
 */
@Composable
internal fun UnknownNetwork(here: LocalNetwork, onDeny: () -> Unit) {
    val networks = Graph.tv.networks
    var explaining by remember { mutableStateOf(false) }
    Column(Modifier.padding(horizontal = 24.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(stringResource(R.string.unknown_network_title), style = MaterialTheme.typography.titleMedium)
        val name = here.name
        Text(if (name != null) stringResource(R.string.unknown_network_named, shownWifi(name)) else stringResource(R.string.unknown_network_unnamed))
        Text(
            stringResource(R.string.unknown_network_hint),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
        if (here.rememberable) {
            Button(onClick = { networks.remember() }, Modifier.fillMaxWidth()) { Text(stringResource(R.string.unknown_network_remember)) }
        } else if (name != null) {
            // Anyone can open a Wi-Fi of the same name: an open one is allowed only until the phone leaves it. Where
            // Android has not told yet whether it has a password, the button comes once it does.
            Text(
                stringResource(if (here.secured == false) R.string.unknown_network_open else R.string.unknown_network_unsure),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        OutlinedButton(onClick = { networks.allowForNow() }, Modifier.fillMaxWidth()) { Text(stringResource(R.string.unknown_network_for_now)) }
        TextButton(onClick = onDeny, Modifier.fillMaxWidth()) { Text(stringResource(R.string.unknown_network_deny)) }
        if (name == null && networks.access() != NameAccess.GRANTED) {
            TextButton(onClick = { explaining = true }, Modifier.fillMaxWidth()) { Text(stringResource(R.string.wifi_names_title)) }
        }
    }
    if (explaining) WifiNamesDialog { explaining = false }
}
