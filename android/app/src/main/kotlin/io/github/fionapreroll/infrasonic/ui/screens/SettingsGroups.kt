// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui.screens

import android.os.Build
import android.text.format.Formatter
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.appcompat.app.AppCompatDelegate
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableIntState
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.core.os.LocaleListCompat
import io.github.fionapreroll.infrasonic.BuildConfig
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.core.ReplayGainSetting
import io.github.fionapreroll.infrasonic.core.settingChoices
import io.github.fionapreroll.infrasonic.core.SettingsLanguage
import io.github.fionapreroll.infrasonic.core.coreVersion
import io.github.fionapreroll.infrasonic.core.logMessage
import io.github.fionapreroll.infrasonic.data.ErrorReport
import io.github.fionapreroll.infrasonic.data.Graph
import io.github.fionapreroll.infrasonic.data.ThemeMode
import io.github.fionapreroll.infrasonic.data.UiPrefs
import io.github.fionapreroll.infrasonic.data.UiPrefs.Companion.SAME
import io.github.fionapreroll.infrasonic.downloads.FavoriteDownloads
import io.github.fionapreroll.infrasonic.remote.RelayService
import io.github.fionapreroll.infrasonic.ui.BAR_SECTIONS
import io.github.fionapreroll.infrasonic.ui.LocalNav
import io.github.fionapreroll.infrasonic.ui.LocalTv
import io.github.fionapreroll.infrasonic.ui.Routes
import io.github.fionapreroll.infrasonic.ui.components.ConfirmDialog
import io.github.fionapreroll.infrasonic.ui.components.SectionTitle
import io.github.fionapreroll.infrasonic.ui.components.StepSlider
import io.github.fionapreroll.infrasonic.ui.isTv
import io.github.fionapreroll.infrasonic.ui.label
import io.github.fionapreroll.infrasonic.ui.rememberSections
import io.github.fionapreroll.infrasonic.ui.toast
import io.github.fionapreroll.infrasonic.update.AppUpdates
import io.github.fionapreroll.infrasonic.update.UpdateState
import io.github.fionapreroll.infrasonic.visualizer.AUTO
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.text.DateFormat
import java.text.SimpleDateFormat
import java.util.Locale
import kotlin.math.roundToInt

// The groups' settings, as lists the page shows and the search looks through (Settings.kt).

// The values every player offers (core::settings::choices).
private val choices by lazy { settingChoices() }
private val bitRates by lazy { choices.bitRates.map { it.toInt() } }
private val formats get() = choices.formats
private val replayGains = listOf(ReplayGainSetting.AUTO, ReplayGainSetting.OFF, ReplayGainSetting.TRACK, ReplayGainSetting.ALBUM)
private val cacheSizes by lazy { choices.cacheMb.map { it.toInt() } }
private val coverCacheSizes = listOf(50, 100, 250, 500, 1024)
private val languages = listOf(SettingsLanguage.AUTO, SettingsLanguage.EN, SettingsLanguage.DE)

internal fun MutableList<Setting>.row(label: String, row: @Composable () -> Unit) {
    add(Setting(label, row = row))
}

@Composable
internal fun MutableList<Setting>.heading(@StringRes title: Int) {
    val name = stringResource(title)
    add(Setting(name, heading = true) { SectionTitle(name) })
}

@Composable
internal fun MutableList<Setting>.toggle(
    pref: UiPrefs.Pref<Boolean>,
    @StringRes title: Int,
    @StringRes hint: Int? = null,
    onChange: (Boolean) -> Unit = {},
) {
    val name = stringResource(title)
    val help = hint?.let { stringResource(it) }
    row(name) {
        val value by pref.flow.collectAsState()
        Toggle(name, help, value) {
            pref.value = it
            onChange(it)
        }
    }
}

@Composable
internal fun <T> MutableList<Setting>.choice(
    pref: UiPrefs.Pref<T>,
    @StringRes title: Int,
    options: List<T>,
    hint: String? = null,
    label: @Composable (T) -> String,
) {
    val name = stringResource(title)
    row(name) {
        val value by pref.flow.collectAsState()
        Choice(name, options, value, label, hint) { pref.value = it }
    }
}

@Composable
internal fun MutableList<Setting>.link(@StringRes title: Int, hint: String? = null, onClick: () -> Unit) {
    val name = stringResource(title)
    row(name) { LinkRow(name, hint, onClick = onClick) }
}

@Composable
private fun bitRateLabel(kbps: Int) = when {
    kbps == SAME -> stringResource(R.string.same_as_wifi)
    kbps == 0 -> stringResource(R.string.original_quality)
    else -> stringResource(R.string.kbps, kbps)
}

@Composable
private fun themeLabel(theme: ThemeMode) = stringResource(
    when (theme) {
        ThemeMode.System -> R.string.theme_system
        ThemeMode.Light -> R.string.theme_light
        ThemeMode.Dark -> R.string.theme_dark
        ThemeMode.Black -> R.string.theme_black
    },
)

@Composable
private fun languageLabel(language: SettingsLanguage) = when (language) {
    SettingsLanguage.EN -> "English"
    SettingsLanguage.DE -> "Deutsch"
    SettingsLanguage.AUTO -> stringResource(R.string.language_system)
}

/** The app's language as the system keeps it: Android 13 and later change it in their own settings too. */
private fun currentLanguage(): SettingsLanguage = when (AppCompatDelegate.getApplicationLocales().toLanguageTags().substringBefore('-')) {
    "en" -> SettingsLanguage.EN
    "de" -> SettingsLanguage.DE
    else -> SettingsLanguage.AUTO
}

@Composable
internal fun playbackSettings(): List<Setting> {
    val prefs = Graph.prefs
    val nav = LocalNav.current
    return buildList<Setting> {
        choice(prefs.wifiBitRate, R.string.bit_rate_wifi, bitRates) { bitRateLabel(it) }
        choice(prefs.mobileBitRate, R.string.bit_rate_mobile, listOf(SAME) + bitRates) { bitRateLabel(it) }
        choice(prefs.format, R.string.format, formats, stringResource(R.string.format_hint)) {
            it.ifEmpty { null }?.uppercase() ?: stringResource(R.string.format_server)
        }
        choice(prefs.replayGain, R.string.replay_gain, replayGains) {
            stringResource(
                when (it) {
                    ReplayGainSetting.AUTO -> R.string.replay_gain_auto
                    ReplayGainSetting.OFF -> R.string.replay_gain_off
                    ReplayGainSetting.TRACK -> R.string.replay_gain_track
                    ReplayGainSetting.ALBUM -> R.string.replay_gain_album
                },
            )
        }
        row(stringResource(R.string.replay_gain_preamp_title)) {
            val saved by prefs.replayGainPreamp.flow.collectAsState()
            var v by remember(saved) { mutableStateOf(saved) }
            Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
                Text(stringResource(R.string.replay_gain_preamp, "%+.1f".format(v)), style = MaterialTheme.typography.bodyLarge)
                val step = choices.gainStepDb
                StepSlider(v, { v = (it / step).roundToInt() * step }, step, valueRange = -15f..15f, onValueChangeFinished = { prefs.replayGainPreamp.value = v })
            }
        }
        toggle(prefs.preventClipping, R.string.prevent_clipping)
        choice(prefs.crossfadeSecs, R.string.crossfade, choices.crossfadeSecs, stringResource(R.string.crossfade_hint)) {
            if (it == 0f) stringResource(R.string.crossfade_off) else stringResource(R.string.seconds, it.toInt())
        }
        link(R.string.equalizer) { nav.navigate(Routes.EQUALIZER) }
        choice(prefs.resumeAfterMinutes, R.string.resume_long, choices.resumeMinutes.map { it.toInt() }, stringResource(R.string.resume_long_hint)) {
            if (it == 0) stringResource(R.string.off) else stringResource(R.string.resume_long_from, it)
        }
        toggle(prefs.pauseForOthers, R.string.pause_for_others, R.string.pause_for_others_hint)
        toggle(prefs.scrobble, R.string.scrobble, R.string.scrobble_hint)
    }
}

@Composable
internal fun appearanceSettings(): List<Setting> {
    val prefs = Graph.prefs
    val nav = LocalNav.current
    val tv = LocalTv.current
    return buildList<Setting> {
        choice(prefs.theme, R.string.theme, ThemeMode.entries) { themeLabel(it) }
        if (Build.VERSION.SDK_INT >= 31) toggle(prefs.dynamicColor, R.string.dynamic_color)
        toggle(prefs.pageTransitions, R.string.page_transitions, R.string.page_transitions_hint)
        val language = stringResource(R.string.language)
        row(language) {
            Choice(language, languages, currentLanguage(), { languageLabel(it) }) {
                prefs.language.value = it
                AppCompatDelegate.setApplicationLocales(LocaleListCompat.forLanguageTags(if (it == SettingsLanguage.AUTO) "" else it.name.lowercase()))
            }
        }
        // What the bottom bar shows, or the TV's rail (SET-summary).
        val sections = rememberSections().let { if (tv) it else it.take(BAR_SECTIONS) }.map { stringResource(it.label) }
        link(R.string.navigation, sections.joinToString(" · ")) { nav.navigate(Routes.NAVIGATION_SETTINGS) }
    }
}

@Composable
internal fun offlineSettings(): List<Setting> {
    val context = LocalContext.current
    val prefs = Graph.prefs
    val nav = LocalNav.current
    val scope = rememberCoroutineScope()
    // Counts up when the caches change, to measure them again.
    val tick = remember { mutableIntStateOf(0) }
    fun size(bytes: Long) = Formatter.formatShortFileSize(context, bytes)
    return buildList<Setting> {
        toggle(prefs.offlineMode, R.string.offline_mode, R.string.offline_mode_hint) {
            Graph.scope.launch { Graph.servers.connectActive() }
        }
        toggle(prefs.downloadOnWifiOnly, R.string.download_wifi_only)
        toggle(prefs.autoFavorites, R.string.auto_favorites, R.string.auto_favorites_hint) {
            FavoriteDownloads.schedule(context.applicationContext, now = true)
        }
        choice(prefs.pinBitRate, R.string.bit_rate_download, listOf(SAME) + bitRates) { bitRateLabel(it) }
        choice(prefs.preloadSongs, R.string.preload, choices.preloadSongs.map { it.toInt() }, stringResource(R.string.preload_hint)) {
            if (it == 0) stringResource(R.string.off) else it.toString()
        }
        val songCache = stringResource(R.string.song_cache)
        row(songCache) {
            val mb by prefs.cacheMb.flow.collectAsState()
            val used = remember(tick.intValue) { Graph.core.cacheUsage().cachedBytes.toLong() }
            Choice(songCache, cacheSizes, mb, { if (it == 0) stringResource(R.string.off) else size(it * 1024L * 1024L) }, stringResource(R.string.song_cache_hint, size(used))) {
                prefs.cacheMb.value = it
                tick.intValue++
            }
        }
        val coverCache = stringResource(R.string.cover_cache)
        row(coverCache) {
            val mb by prefs.coverCacheMb.flow.collectAsState()
            val used = remember(tick.intValue, mb) { Graph.covers.diskBytes() }
            Choice(coverCache, coverCacheSizes, mb, { size(it * 1024L * 1024L) }, stringResource(R.string.cover_cache_hint, size(used))) {
                prefs.coverCacheMb.value = it
                scope.launch {
                    Graph.covers.evict()
                    tick.intValue++
                }
            }
        }
        val downloads = stringResource(R.string.downloads)
        row(downloads) {
            val usage = remember(tick.intValue) { Graph.core.cacheUsage() }
            LinkRow(downloads, stringResource(R.string.downloads_usage, size(usage.pinnedBytes.toLong()), usage.pinnedFiles.toInt())) {
                nav.navigate(Routes.DOWNLOADS)
            }
        }
        val memory = stringResource(R.string.memory_usage)
        row(memory) {
            val used = remember(tick.intValue) { Graph.covers.memoryBytes() to Graph.pages.size }
            ListItem(
                headlineContent = { Text(memory) },
                supportingContent = { Text(stringResource(R.string.memory_usage_value, size(used.first), used.second)) },
            )
        }
        clearing(R.string.clear_song_cache, R.string.clear_song_cache_confirm, tick) { runCatching { Graph.core.clearCache() } }
        clearing(R.string.clear_covers, R.string.clear_covers_confirm, tick) {
            Graph.covers.clear()
            Graph.pages.clear()
        }
    }
}

/** A row that empties a cache after asking. */
@Composable
private fun MutableList<Setting>.clearing(@StringRes title: Int, @StringRes confirm: Int, tick: MutableIntState, empty: () -> Unit) {
    val name = stringResource(title)
    row(name) {
        var asking by remember { mutableStateOf(false) }
        LinkRow(name) { asking = true }
        if (asking) {
            ConfirmDialog(stringResource(confirm), { asking = false }) {
                empty()
                tick.intValue++
            }
        }
    }
}

/** Devices: on a phone the relay for TVs, the Wi-Fi networks it talks to TVs in and the TVs it knows; on a TV the phones that work it. */
@Composable
internal fun deviceSettings(): List<Setting> {
    val context = LocalContext.current
    return buildList<Setting> {
        if (!context.isTv()) {
            val relay = stringResource(R.string.relay_setting)
            val hint = stringResource(R.string.relay_setting_hint)
            row(relay) {
                val on by RelayService.isRunning.collectAsState()
                Toggle(relay, hint, on) { if (it) RelayService.start(context) else RelayService.stop(context) }
            }
            knownNetworks()
            val tvs by Graph.tv.tvs.collectAsState()
            tvs.forEach { tv ->
                row(tv.name) {
                    var forgetting by remember { mutableStateOf(false) }
                    ListItem(
                        headlineContent = { Text(tv.name) },
                        trailingContent = {
                            IconButton(onClick = { forgetting = true }) { Icon(Icons.Default.Delete, stringResource(R.string.remote_forget)) }
                        },
                    )
                    if (forgetting) {
                        ConfirmDialog(stringResource(R.string.remote_forget_confirm, tv.name), { forgetting = false }) { Graph.tv.forget(tv) }
                    }
                }
            }
        } else if (Graph.receiver != null) {
            val pair = stringResource(R.string.tv_pair_phone)
            val hint = stringResource(R.string.tv_pair_phone_hint)
            row(pair) {
                var pairing by remember { mutableStateOf(false) }
                LinkRow(pair, hint) { pairing = true }
                if (pairing) TvPairingPanel { pairing = false }
            }
        }
    }
}

@Composable
internal fun troubleshootingSettings(): List<Setting> {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    return buildList<Setting> {
        val save = stringResource(R.string.error_report)
        row(save) { SaveReportRow(save) }
        toggle(Graph.prefs.anonymizeFileNames, R.string.anonymize_file_names, R.string.anonymize_file_names_hint)
        // Flexwormhole on its own entry, since TVs may have no share menu; the share menu for the other apps.
        val shareTargets = remember { ErrorReport.shareTargets(context) }
        fun share(app: String?) = scope.launch {
            if (!ErrorReport.share(context, app)) context.toast(R.string.error_report_share_failed)
        }
        if (ErrorReport.FLEXWORMHOLE in shareTargets) {
            link(R.string.error_report_wormhole, stringResource(R.string.error_report_wormhole_hint)) { share(ErrorReport.FLEXWORMHOLE) }
        }
        if ((shareTargets - ErrorReport.FLEXWORMHOLE).isNotEmpty()) {
            link(R.string.error_report_share, stringResource(R.string.error_report_share_hint)) { share(null) }
        }
        if (ErrorReport.canPick(context)) {
            val export = stringResource(R.string.export_config)
            row(export) { ExportConfigRow(export) }
        }
    }
}

/**
 * The settings and servers as the `config.toml` of the desktop and terminal players, saved where the user picks.
 * Passwords and API keys only go in when asked for, as the file holds them in plain text.
 */
@Composable
private fun ExportConfigRow(title: String) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var asking by remember { mutableStateOf(false) }
    var withSecrets by remember { mutableStateOf(false) }
    val save = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/toml")) { uri ->
        if (uri != null) {
            scope.launch {
                val saved = withContext(Dispatchers.IO) {
                    runCatching {
                        val text = Graph.core.exportConfig(withSecrets)
                        val out = context.contentResolver.openOutputStream(uri) ?: error("no stream for $uri")
                        out.use { it.write(text.toByteArray()) }
                    }.onFailure { logMessage("warn", "cannot export the settings: $it") }.isSuccess
                }
                context.toast(if (saved) R.string.export_config_saved else R.string.export_config_failed)
            }
        }
    }
    LinkRow(title, stringResource(R.string.export_config_hint)) { asking = true }
    if (asking) {
        fun export(secrets: Boolean) {
            asking = false
            withSecrets = secrets
            save.launch("config.toml")
        }
        AlertDialog(
            onDismissRequest = { asking = false },
            confirmButton = { TextButton(onClick = { export(false) }) { Text(stringResource(R.string.export_config_without)) } },
            dismissButton = { TextButton(onClick = { export(true) }) { Text(stringResource(R.string.export_config_with)) } },
            title = { Text(title) },
            text = { Text(stringResource(R.string.export_config_passwords)) },
        )
    }
}

/** The error report saved where the user picks; on a device without a save dialog in the Download folder, or for adb. */
@Composable
private fun SaveReportRow(title: String) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var savedOnDevice by remember { mutableStateOf<OnDevice?>(null) }
    val saveReport = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/plain")) { uri ->
        if (uri != null) {
            scope.launch {
                val saved = ErrorReport.save(context, uri)
                context.toast(if (saved) R.string.error_report_saved else R.string.error_report_failed)
            }
        }
    }
    LinkRow(title, stringResource(R.string.error_report_hint)) {
        if (ErrorReport.canPick(context)) {
            saveReport.launch(ErrorReport.fileName())
        } else {
            // No save dialog (many TVs): the Download folder, before Android 10 where adb fetches it.
            scope.launch {
                val saved = withContext(Dispatchers.IO) {
                    if (Build.VERSION.SDK_INT >= 29) {
                        ErrorReport.saveToDownloads(context)?.let { OnDevice(it, adb = false) }
                    } else {
                        ErrorReport.saveForAdb(context)?.let { OnDevice(it.path, adb = true) }
                    }
                }
                if (saved != null) savedOnDevice = saved else context.toast(R.string.error_report_failed)
            }
        }
    }
    savedOnDevice?.let { saved ->
        AlertDialog(
            onDismissRequest = { savedOnDevice = null },
            confirmButton = { TextButton(onClick = { savedOnDevice = null }) { Text(stringResource(R.string.ok)) } },
            dismissButton = {
                TextButton(onClick = {
                    scope.launch {
                        val copied = ErrorReport.copy(context)
                        // Android 13 and later confirm a copy themselves, but not on TVs.
                        if (!copied) {
                            context.toast(R.string.error_report_copy_failed)
                        } else if (Build.VERSION.SDK_INT < 33 || context.isTv()) {
                            context.toast(R.string.copied)
                        }
                    }
                }) { Text(stringResource(R.string.error_report_copy)) }
            },
            title = { Text(stringResource(R.string.error_report_saved)) },
            text = {
                Column {
                    Text(stringResource(if (saved.adb) R.string.error_report_adb else R.string.error_report_downloads))
                    Text(
                        if (saved.adb) "adb pull ${saved.where}" else "Download/${saved.where}",
                        Modifier.padding(top = 12.dp),
                        fontFamily = FontFamily.Monospace,
                    )
                }
            },
        )
    }
}

/** The error report saved [where] on a device without a save dialog: a name in the Download folder, or for [adb]. */
private data class OnDevice(val where: String, val adb: Boolean)

/** The day of the commit the app was built from, where the build knows it (the GitHub build). */
private fun buildDate(): String? = BuildConfig.COMMIT_DATE.ifEmpty { null }?.let {
    DateFormat.getDateInstance(DateFormat.MEDIUM).format(SimpleDateFormat("yyyy-MM-dd", Locale.ROOT).parse(it) ?: return null)
}

/** The commit the app was built from and its day. */
private fun build(): String? = listOfNotNull(BuildConfig.COMMIT.ifEmpty { null }, buildDate()).joinToString(" · ").ifEmpty { null }

@Composable
internal fun aboutSettings(): List<Setting> {
    val context = LocalContext.current
    val prefs = Graph.prefs
    return buildList<Setting> {
        val version = stringResource(R.string.about_version)
        row(version) { InfoRow(version, BuildConfig.VERSION_NAME) }
        build()?.let { b ->
            val title = stringResource(R.string.about_build)
            row(title) { InfoRow(title, b) }
        }
        val licence = stringResource(R.string.about_licence)
        row(licence) { InfoRow(licence, "GPL-3.0", stringResource(R.string.about_text, coreVersion())) }
        if (AppUpdates.enabled) {
            toggle(prefs.checkUpdates, R.string.check_updates, R.string.check_updates_hint)
            val now = stringResource(R.string.check_updates_now)
            row(now) {
                val updating by AppUpdates.state.collectAsState()
                LinkRow(
                    now,
                    stringResource(R.string.update_checking).takeIf { updating == UpdateState.Checking },
                    enabled = updating == UpdateState.Idle,
                ) { AppUpdates.check(context.applicationContext, manual = true) }
            }
        }
    }
}

/** Each group's current values in one line (SET-summary). */
@Composable
internal fun settingsSummary(group: SettingsGroup): String? {
    val context = LocalContext.current
    val prefs = Graph.prefs
    fun size(bytes: Long) = Formatter.formatShortFileSize(context, bytes)
    val parts: List<String> = when (group) {
        SettingsGroup.Playback -> {
            val rate by prefs.wifiBitRate.flow.collectAsState()
            val rg by prefs.replayGain.flow.collectAsState()
            listOf(
                bitRateLabel(rate),
                stringResource(
                    when (rg) {
                        ReplayGainSetting.AUTO -> R.string.summary_replay_gain_auto
                        ReplayGainSetting.OFF -> R.string.summary_replay_gain_off
                        ReplayGainSetting.TRACK -> R.string.summary_replay_gain_track
                        ReplayGainSetting.ALBUM -> R.string.summary_replay_gain_album
                    },
                ),
            )
        }
        SettingsGroup.Visualizer -> {
            val seconds by prefs.visualizerSeconds.flow.collectAsState()
            val fps by prefs.visualizerFps.flow.collectAsState()
            val saver by prefs.visualizerSaver.flow.collectAsState()
            listOfNotNull(
                if (seconds == 0) stringResource(R.string.summary_change_by_hand) else stringResource(R.string.summary_change_every, seconds),
                if (fps == AUTO) stringResource(R.string.summary_fps_auto) else stringResource(R.string.visualizer_fps_value, fps),
                stringResource(R.string.visualizer_saver).takeIf { saver },
            )
        }
        SettingsGroup.Appearance -> {
            val theme by prefs.theme.flow.collectAsState()
            val tv = LocalTv.current
            val sections = rememberSections().size.let { if (tv) it else it.coerceAtMost(BAR_SECTIONS) }
            listOf(
                themeLabel(theme),
                languageLabel(currentLanguage()),
                if (tv) {
                    pluralStringResource(R.plurals.summary_sections, sections, sections)
                } else {
                    pluralStringResource(R.plurals.summary_bar_sections, sections, sections)
                },
            )
        }
        SettingsGroup.Offline -> {
            val offline by prefs.offlineMode.flow.collectAsState()
            val cacheMb by prefs.cacheMb.flow.collectAsState()
            val pinned = remember { Graph.core.cacheUsage().pinnedBytes.toLong() }
            listOfNotNull(
                stringResource(R.string.offline_mode).takeIf { offline },
                stringResource(R.string.summary_offline, size(pinned)),
                stringResource(R.string.summary_cache, size(cacheMb * 1024L * 1024L)).takeIf { cacheMb > 0 },
            )
        }
        SettingsGroup.Local -> {
            val roots by Graph.local.roots.collectAsState()
            val songs by Graph.local.songs.collectAsState()
            listOf(
                pluralStringResource(R.plurals.summary_folders, roots.size, roots.size),
                pluralStringResource(R.plurals.songs_count, songs, songs),
            )
        }
        SettingsGroup.Servers -> {
            val localOnly by prefs.localOnly.flow.collectAsState()
            val profiles by Graph.servers.profiles.collectAsState()
            val active by Graph.servers.activeId.collectAsState()
            listOf(
                when {
                    localOnly -> stringResource(R.string.local_only)
                    else -> profiles.find { it.id == active }?.name ?: stringResource(R.string.no_servers)
                },
            )
        }
        SettingsGroup.Devices -> {
            val receiver = Graph.receiver
            if (receiver != null) {
                val phones by receiver.phones.collectAsState()
                listOf(
                    if (phones.isEmpty()) {
                        stringResource(R.string.summary_no_phone)
                    } else {
                        pluralStringResource(R.plurals.summary_phones, phones.size, phones.size)
                    },
                )
            } else {
                val tvs by Graph.tv.tvs.collectAsState()
                val relay by RelayService.isRunning.collectAsState()
                listOfNotNull(
                    when (tvs.size) {
                        0 -> stringResource(R.string.summary_no_tv)
                        1 -> stringResource(R.string.summary_tv_paired, tvs[0].name)
                        else -> pluralStringResource(R.plurals.summary_tvs, tvs.size, tvs.size)
                    },
                    stringResource(R.string.relay).takeIf { relay },
                )
            }
        }
        SettingsGroup.Troubleshooting -> {
            val anonymous by prefs.anonymizeFileNames.flow.collectAsState()
            listOfNotNull(stringResource(R.string.anonymize_file_names).takeIf { anonymous })
        }
        SettingsGroup.About -> listOfNotNull(stringResource(R.string.summary_version, BuildConfig.VERSION_NAME), buildDate())
    }
    return parts.joinToString(" · ").ifEmpty { null }
}
