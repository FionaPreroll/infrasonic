// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import io.github.fionapreroll.infrasonic.core.Infrasonic
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * Tells the core whether the network costs (mobile data), which picks the streaming quality; also reconnects when
 * the network comes back while offline.
 */
class NetworkQuality(
    context: Context,
    private val core: Infrasonic,
    private val prefs: UiPrefs,
    private val servers: Servers,
) {
    private val cm = context.getSystemService(ConnectivityManager::class.java)
    private val _metered = MutableStateFlow(cm.isActiveNetworkMetered)
    val metered: StateFlow<Boolean> = _metered.asStateFlow()

    init {
        cm.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                _metered.value = !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
            }

            override fun onAvailable(network: Network) {
                val c = servers.connection.value
                if (c is Connection.Offline && !prefs.offlineMode.value) {
                    Graph.scope.launch { servers.connectActive() }
                }
            }
        })
        Graph.scope.launch { _metered.collect { core.setMetered(it) } }
    }
}
