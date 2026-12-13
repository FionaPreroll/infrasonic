// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import androidx.annotation.StringRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusGroup
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.ui.FocusWhenOpened
import io.github.fionapreroll.infrasonic.ui.LocalNav
import io.github.fionapreroll.infrasonic.ui.LocalTv
import io.github.fionapreroll.infrasonic.ui.Routes
import io.github.fionapreroll.infrasonic.ui.Screen
import io.github.fionapreroll.infrasonic.ui.components.SectionTitle

/** The settings groups, in the same order on every player (SET-order), with the ids of `core::settings::Group`. */
enum class SettingsGroup(val id: String, @StringRes val label: Int) {
    Playback("playback", R.string.playback),
    Visualizer("visualizer", R.string.visualizer),
    Appearance("appearance", R.string.appearance),
    Offline("offline", R.string.offline_storage),
    Local("local", R.string.local_music),
    Servers("servers", R.string.servers),
    Devices("devices", R.string.devices),
    Troubleshooting("troubleshooting", R.string.troubleshooting),
    About("about", R.string.about),
    ;

    /** Local music and the servers are screens of their own; the other groups are pages of settings. */
    val paged get() = this != Local && this != Servers

    val route: String
        get() = when (this) {
            Local -> Routes.LOCAL_SETTINGS
            Servers -> Routes.SERVERS
            else -> "settings/$id"
        }
}

/** One setting: the name the search finds it by, and its row. A heading only divides a group's page. */
class Setting(val label: String, val heading: Boolean = false, val row: @Composable () -> Unit)

/** The groups this device has: a TV without a receiver for phones has no devices. */
private fun groups(tv: Boolean) = SettingsGroup.entries.filter { it != SettingsGroup.Devices || !tv || Graph.receiver != null }

/** The settings of [group]; [preview] is the visualizer's, which its sliders wake. */
@Composable
private fun settingsOf(group: SettingsGroup, preview: Awake): List<Setting> = when (group) {
    SettingsGroup.Playback -> playbackSettings()
    SettingsGroup.Visualizer -> visualizerSettings(preview)
    SettingsGroup.Appearance -> appearanceSettings()
    SettingsGroup.Offline -> offlineSettings()
    SettingsGroup.Devices -> deviceSettings()
    SettingsGroup.Troubleshooting -> troubleshootingSettings()
    SettingsGroup.About -> aboutSettings()
    SettingsGroup.Local, SettingsGroup.Servers -> emptyList()
}

/**
 * Settings: the groups with their current values in one line each (SET-summary) and a search over every setting
 * (SET-search); a group opens as a page of its own. Where there is room (a TV, a tablet, a phone on its side), the
 * groups stay at the left and the group or the search hits show beside them.
 */
@Composable
fun SettingsScreen(start: SettingsGroup? = null) {
    val tv = LocalTv.current
    var query by rememberSaveable { mutableStateOf("") }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        if (maxWidth >= TWO_PANES) {
            var current by rememberSaveable { mutableStateOf(start ?: SettingsGroup.Playback) }
            val content = remember { FocusRequester() }
            FocusWhenOpened(content)
            Screen(stringResource(R.string.settings)) {
                Row(Modifier.fillMaxSize()) {
                    Column(Modifier.width(280.dp).fillMaxHeight().verticalScroll(rememberScrollState())) {
                        // A remote types badly; the TV's rail has the search for music.
                        if (!tv) SettingsSearchField(query) { query = it }
                        val nav = LocalNav.current
                        groups(tv).forEach { g ->
                            GroupItem(g, selected = query.isEmpty() && g == current, summary = false) {
                                query = ""
                                if (g.paged) current = g else nav.navigate(g.route)
                            }
                        }
                    }
                    VerticalDivider()
                    Column(
                        Modifier.weight(1f).fillMaxHeight().verticalScroll(rememberScrollState()).testTag("settings-group")
                            .focusRequester(content).focusGroup(),
                    ) {
                        if (query.isNotEmpty()) {
                            SearchHits(query)
                        } else {
                            Text(
                                stringResource(current.label),
                                Modifier.padding(start = 16.dp, top = 8.dp, bottom = 8.dp),
                                style = MaterialTheme.typography.headlineSmall,
                            )
                            GroupContent(current)
                        }
                    }
                }
            }
        } else if (start != null) {
            SettingsPage(start)
        } else {
            Screen(stringResource(R.string.settings)) {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    SettingsSearchField(query) { query = it }
                    if (query.isNotEmpty()) {
                        SearchHits(query)
                    } else {
                        val nav = LocalNav.current
                        groups(tv).forEach { g -> GroupItem(g, selected = false, summary = true) { nav.navigate(g.route) } }
                    }
                }
            }
        }
    }
}

/** From this width the groups and a group's settings show side by side. */
private val TWO_PANES = 600.dp

/** One group's page. */
@Composable
fun SettingsPage(group: SettingsGroup) {
    Screen(stringResource(group.label)) {
        Column(Modifier.verticalScroll(rememberScrollState())) { GroupContent(group) }
    }
}

@Composable
private fun GroupContent(group: SettingsGroup) {
    // Keyed, so that a row never gets the state of the row that was at its place in another group or search.
    key(group) {
        val preview = remember { Awake() }
        if (group == SettingsGroup.Visualizer) VisualizerPreview(preview)
        settingsOf(group, preview).forEach { key(it.label) { it.row() } }
    }
}

/** The settings whose names hold [query], under their group's name; groups by their own name too. */
@Composable
private fun SearchHits(query: String) {
    val tv = LocalTv.current
    val nav = LocalNav.current
    val preview = remember { Awake() }
    var any = false
    groups(tv).forEach { g ->
        val label = stringResource(g.label)
        val hits = settingsOf(g, preview).filter { !it.heading && it.label.contains(query, ignoreCase = true) }
        if (hits.isNotEmpty()) {
            any = true
            SectionTitle(label)
            hits.forEach { key(g, it.label) { it.row() } }
        } else if (label.contains(query, ignoreCase = true)) {
            any = true
            GroupItem(g, selected = false, summary = true) { nav.navigate(g.route) }
        }
    }
    if (!any) {
        Text(
            stringResource(R.string.settings_no_match),
            Modifier.padding(16.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun SettingsSearchField(query: String, onQuery: (String) -> Unit) {
    val focus = LocalFocusManager.current
    TextField(
        query,
        onQuery,
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).testTag("settings-search"),
        placeholder = { Text(stringResource(R.string.settings_search)) },
        leadingIcon = { Icon(Icons.Default.Search, null) },
        trailingIcon = {
            if (query.isNotEmpty()) IconButton({ onQuery("") }) { Icon(Icons.Default.Close, stringResource(R.string.clear_search)) }
        },
        singleLine = true,
        shape = RoundedCornerShape(50),
        colors = TextFieldDefaults.colors(
            focusedIndicatorColor = Color.Transparent,
            unfocusedIndicatorColor = Color.Transparent,
            focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
            unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
        ),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }),
    )
}

/** A group in the list: its name, its values in one line where they are a list of their own, the current one marked. */
@Composable
private fun GroupItem(group: SettingsGroup, selected: Boolean, summary: Boolean, onClick: () -> Unit) {
    val line = if (summary) settingsSummary(group) else null
    ListItem(
        modifier = Modifier
            .padding(horizontal = if (summary) 0.dp else 8.dp)
            .clip(RoundedCornerShape(if (summary) 0.dp else 6.dp))
            .selectable(selected, onClick = onClick),
        headlineContent = { Text(stringResource(group.label)) },
        supportingContent = line?.let { { Text(it, maxLines = 1, overflow = TextOverflow.Ellipsis) } },
        trailingContent = if (summary) {
            { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, null, tint = MaterialTheme.colorScheme.outline) }
        } else {
            null
        },
        colors = ListItemDefaults.colors(
            containerColor = if (selected) MaterialTheme.colorScheme.secondaryContainer else Color.Transparent,
        ),
    )
}

// --- rows ------------------------------------------------------------------------------------

/** A switch, with its name and a hint at the left. */
@Composable
fun Toggle(title: String, hint: String?, value: Boolean, onChange: (Boolean) -> Unit) {
    ListItem(
        modifier = Modifier.clickable { onChange(!value) },
        headlineContent = { Text(title) },
        supportingContent = hint?.let { { Text(it) } },
        trailingContent = { Switch(value, onChange) },
    )
}

/** A row that opens something: a page, a screen, a dialog. */
@Composable
internal fun LinkRow(title: String, hint: String? = null, enabled: Boolean = true, onClick: () -> Unit) {
    ListItem(
        modifier = Modifier.clickable(enabled = enabled, onClick = onClick),
        headlineContent = { Text(title) },
        supportingContent = hint?.let { { Text(it) } },
    )
}

/** A row that only tells: a name with its [value] at the right. */
@Composable
internal fun InfoRow(title: String, value: String, hint: String? = null) {
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = hint?.let { { Text(it) } },
        trailingContent = { Text(value, style = MaterialTheme.typography.bodyMedium) },
    )
}

/** A setting with a few fixed values, picked in a dialog; the current one at the right. */
@Composable
fun <T> Choice(
    title: String,
    options: List<T>,
    value: T,
    label: @Composable (T) -> String,
    hint: String? = null,
    onChange: (T) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    ListItem(
        modifier = Modifier.clickable { open = true },
        headlineContent = { Text(title) },
        supportingContent = hint?.let { { Text(it) } },
        trailingContent = {
            Box(Modifier.width(140.dp), contentAlignment = Alignment.CenterEnd) {
                Text(label(value), style = MaterialTheme.typography.bodyMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        },
    )
    if (open) {
        AlertDialog(
            onDismissRequest = { open = false },
            title = { Text(title) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    options.forEach { o ->
                        Row(
                            Modifier.fillMaxWidth().selectable(o == value) {
                                open = false
                                onChange(o)
                            }.padding(vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(o == value, null)
                            Text(label(o), Modifier.padding(start = 12.dp))
                        }
                    }
                }
            },
            confirmButton = { TextButton(onClick = { open = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}
