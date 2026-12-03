// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import android.content.Context
import android.content.Intent
import android.hardware.display.DisplayManager
import android.net.Uri
import android.os.Build
import android.view.Display
import io.github.fionapreroll.infrasonic.BuildConfig
import io.github.fionapreroll.infrasonic.core.coreVersion
import io.github.fionapreroll.infrasonic.core.logMessage
import io.github.fionapreroll.infrasonic.visualizer.AUTO
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * The error report for the developer (Settings › Troubleshooting): the app, the device and the settings that
 * matter for streaming, downloads and the visualizer, then what the core measured and logged, earlier runs too.
 *
 * It is saved where the user picks, or, where there is no save dialog (many TVs), as [FILE] in the app's
 * external files, where `adb pull /sdcard/Android/data/<package>/files/error-report.txt` fetches it.
 * [ErrorReportActivity] saves it there for `adb shell am start` too.
 */
object ErrorReport {
    const val FILE = "error-report.txt"

    /** A file name for a report made now, e.g. `infrasonic-report-2026-11-30-1504.txt`. */
    fun fileName(now: Date = Date()): String =
        "infrasonic-report-${SimpleDateFormat("yyyy-MM-dd-HHmm", Locale.ROOT).format(now)}.txt"

    /** Whether the device has a save dialog (`ACTION_CREATE_DOCUMENT`); many TVs have none. */
    fun canPick(context: Context): Boolean =
        Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("text/plain")
            .resolveActivity(context.packageManager) != null

    /** Write the report to [uri], a document the user picked; false if that failed. */
    suspend fun save(context: Context, uri: Uri): Boolean = withContext(Dispatchers.IO) {
        runCatching {
            val text = Graph.core.errorReport(about(context))
            val out = context.contentResolver.openOutputStream(uri) ?: error("no stream for $uri")
            out.use { it.write(text.toByteArray()) }
        }.onFailure { logMessage("warn", "cannot save the error report: $it") }.isSuccess
    }

    /** Write the report as [FILE] in the app's external files, for adb; the file, or null if that failed. */
    fun saveForAdb(context: Context): File? = runCatching {
        val dir = context.getExternalFilesDir(null) ?: error("no external storage")
        val text = Graph.core.errorReport(about(context))
        // Whole or not at all: adb may pull it at any moment.
        val part = File(dir, "$FILE.part").apply { writeText(text) }
        File(dir, FILE).also { if (!part.renameTo(it)) error("cannot rename $part") }
    }.onSuccess { logMessage("info", "error report saved to $it") }
        .onFailure { logMessage("warn", "cannot save the error report: $it") }
        .getOrNull()

    /** Crashes go into the log before the app ends, so that the next report has them. */
    fun logCrashes() {
        val previous = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, e ->
            runCatching { logMessage("error", "crash in ${thread.name}: ${e.stackTraceToString()}") }
            previous?.uncaughtException(thread, e)
        }
    }

    private fun about(context: Context): String {
        val p = Graph.prefs
        val display = context.getSystemService(DisplayManager::class.java)?.getDisplay(Display.DEFAULT_DISPLAY)
        val rates = display?.supportedModes?.map { it.refreshRate.toInt() }?.distinct()?.sorted()
        val server = when (val c = Graph.servers.connection.value) {
            is Connection.Online -> with(c.status) {
                "${serverType ?: "Subsonic"} ${serverVersion.orEmpty()}, API $version${if (openSubsonic) ", OpenSubsonic" else ""}"
            }
            is Connection.Offline -> "offline${c.reason?.let { " ($it)" }.orEmpty()}"
            is Connection.Failed -> "failed (${c.error.message})"
            is Connection.Connecting -> "connecting"
            Connection.None -> "none"
        }
        fun rate(kbps: Int) = when {
            kbps < 0 -> "as on Wi-Fi"
            kbps == 0 -> "original"
            else -> "$kbps kbit/s"
        }
        fun on(b: Boolean) = if (b) "on" else "off"
        val build = "${BuildConfig.VERSION_CODE}, ${BuildConfig.FLAVOR}${if (BuildConfig.DEBUG) ", debug" else ""}"
        return """
            App: infrasonic ${BuildConfig.VERSION_NAME} ($build), core ${coreVersion()}
            Device: ${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT}), ${Build.SUPPORTED_ABIS.firstOrNull()}
            Display: ${display?.refreshRate?.toInt()} Hz, modes $rates
            Server: $server
            Network: ${if (Graph.network.metered.value) "metered" else "not metered"}
            Streaming: Wi-Fi ${rate(p.wifiBitRate.value)}, mobile ${rate(p.mobileBitRate.value)}, downloads ${rate(p.pinBitRate.value)}, format ${p.format.value.ifEmpty { "server's" }}
            Downloads: offline mode ${on(p.offlineMode.value)}, Wi-Fi only ${on(p.downloadOnWifiOnly.value)}, favorites ${on(p.autoFavorites.value)}, paused ${on(p.downloadsPaused.value)}
            Visualizer: ${p.visualizerFps.value.takeIf { it != AUTO }?.let { "$it fps" } ?: "Auto"}, energy saving ${on(p.visualizerSaver.value)}, HD ${on(p.visualizerHd.value)}, second screen ${on(p.visualizerSecondScreen.value)}
        """.trimIndent()
    }
}
