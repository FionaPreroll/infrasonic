// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import android.app.Activity
import android.app.ActivityManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.hardware.display.DisplayManager
import android.net.Uri
import android.os.Build
import android.os.Debug
import android.provider.MediaStore
import android.view.Display
import androidx.annotation.RequiresApi
import androidx.core.content.FileProvider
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
 * It is saved where the user picks, or shared with another app ([share]), such as Flexwormhole, which sends it to
 * another device with magic-wormhole. Where there is no save dialog (many TVs), it goes to the Download folder, where
 * file managers find it, and can be copied to the clipboard; before Android 10, which needs a permission for that
 * folder, it goes to [FILE] in the app's external files, where
 * `adb pull /sdcard/Android/data/<package>/files/error-report.txt` fetches it. [ErrorReportActivity] saves it there
 * for `adb shell am start` too.
 */
object ErrorReport {
    const val FILE = "error-report.txt"

    /** A file name for a report made now, e.g. `infrasonic-report-2026-11-30-1504.txt`. */
    fun fileName(now: Date = Date()): String =
        "infrasonic-report-${SimpleDateFormat("yyyy-MM-dd-HHmm", Locale.ROOT).format(now)}.txt"

    /** How much of the report goes to the clipboard: Android refuses a clip much larger. */
    const val CLIPBOARD_CHARS = 100_000

    private const val LOG = "\n== Log ==\n"

    /**
     * Whether the device has a save dialog (`ACTION_CREATE_DOCUMENT`). Many TVs have none, or only Android TV's
     * stub, which answers it with "no app installed for this" and nothing else.
     */
    fun canPick(context: Context): Boolean {
        val save = Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("text/plain")
        @Suppress("DEPRECATION") // the flags overload is API 33
        return context.packageManager.queryIntentActivities(save, 0).any { !isStub(it.activityInfo.packageName) }
    }

    /** Android TV's `com.android.tv.frameworkpackagestubs` (and Android Automotive's) only show a toast. */
    fun isStub(packageName: String): Boolean = packageName.endsWith(".frameworkpackagestubs")

    /** Flexwormhole, which sends a shared file with magic-wormhole: made for TVs, which have no other way out. */
    const val FLEXWORMHOLE = "io.github.fionapreroll.flexwormhole"

    /** The apps the report can be shared with, Android TV's stubs left out. */
    fun shareTargets(context: Context): Set<String> {
        @Suppress("DEPRECATION") // the flags overload is API 33
        return context.packageManager.queryIntentActivities(Intent(Intent.ACTION_SEND).setType("text/plain"), 0)
            .map { it.activityInfo.packageName }.filterNot(::isStub).toSet()
    }

    /** Write the report to the app's cache and an intent that shares it, with [app] only if given. */
    suspend fun shareIntent(context: Context, app: String? = null): Intent = withContext(Dispatchers.IO) {
        val dir = File(context.cacheDir, "reports").apply { deleteRecursively(); mkdirs() }
        val file = File(dir, fileName()).apply { writeText(Graph.core.errorReport(about(context))) }
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.reports", file)
        Intent(Intent.ACTION_SEND).setType("text/plain").setPackage(app)
            .putExtra(Intent.EXTRA_STREAM, uri)
            .putExtra(Intent.EXTRA_SUBJECT, file.name)
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            .apply { clipData = ClipData.newRawUri(file.name, uri) }
    }

    /** Hand the report to [app], or to the share menu; false if that failed. */
    suspend fun share(context: Context, app: String?): Boolean = runCatching {
        val send = shareIntent(context, app)
        val start = if (app != null) send else Intent.createChooser(send, null)
        if (context !is Activity) start.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(start)
    }.onSuccess { logMessage("info", "error report shared with ${app ?: "the share menu"}") }
        .onFailure { logMessage("warn", "cannot share the error report: $it") }.isSuccess

    /** Write the report to [uri], a document the user picked; false if that failed. */
    suspend fun save(context: Context, uri: Uri): Boolean = withContext(Dispatchers.IO) {
        runCatching {
            val text = Graph.core.errorReport(about(context))
            val out = context.contentResolver.openOutputStream(uri) ?: error("no stream for $uri")
            out.use { it.write(text.toByteArray()) }
        }.onFailure { logMessage("warn", "cannot save the error report: $it") }.isSuccess
    }

    /** Write the report to the Download folder as [fileName]; its name there, or null if that failed. */
    @RequiresApi(29)
    fun saveToDownloads(context: Context): String? {
        val resolver = context.contentResolver
        val name = fileName()
        val entry = ContentValues().apply {
            put(MediaStore.Downloads.DISPLAY_NAME, name)
            put(MediaStore.Downloads.MIME_TYPE, "text/plain")
            put(MediaStore.Downloads.IS_PENDING, 1)
        }
        val uri = runCatching { resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, entry) }.getOrNull()
        return runCatching {
            checkNotNull(uri) { "no entry in Downloads" }
            val text = Graph.core.errorReport(about(context))
            val out = resolver.openOutputStream(uri) ?: error("no stream for $uri")
            out.use { it.write(text.toByteArray()) }
            resolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
            name
        }.onSuccess { logMessage("info", "error report saved to Downloads as $it") }
            .onFailure { e ->
                uri?.let { runCatching { resolver.delete(it, null, null) } }
                logMessage("warn", "cannot save the error report: $e")
            }
            .getOrNull()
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

    /** Copy the report to the clipboard, cut to [forClipboard]; false if that failed. */
    suspend fun copy(context: Context): Boolean {
        val text = withContext(Dispatchers.IO) { runCatching { forClipboard(Graph.core.errorReport(about(context))) } }
        return text.mapCatching {
            context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(FILE, it))
        }.onFailure { logMessage("warn", "cannot copy the error report: $it") }.isSuccess
    }

    /**
     * [report] cut to [max] characters: what comes before the log whole, as far as it fits in half, then the newest
     * lines of the log.
     */
    fun forClipboard(report: String, max: Int = CLIPBOARD_CHARS): String {
        if (report.length <= max) return report
        val head = report.take(minOf(report.indexOf(LOG).let { if (it < 0) 0 else it + LOG.length }, max / 2))
        return head + "[…]\n" + report.takeLast(max - head.length - 4).substringAfter('\n')
    }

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
            Connection.Local -> "local library only"
        }
        fun rate(kbps: Int) = when {
            kbps < 0 -> "as on Wi-Fi"
            kbps == 0 -> "original"
            else -> "$kbps kbit/s"
        }
        fun on(b: Boolean) = if (b) "on" else "off"
        val memory = ActivityManager.MemoryInfo()
        context.getSystemService(ActivityManager::class.java)?.getMemoryInfo(memory)
        fun mb(bytes: Long) = "${bytes shr 20} MB"
        val build = "${BuildConfig.VERSION_CODE}, ${BuildConfig.FLAVOR}${if (BuildConfig.DEBUG) ", debug" else ""}"
        return """
            App: infrasonic ${BuildConfig.VERSION_NAME} ($build), core ${coreVersion()}
            Device: ${Build.MANUFACTURER} ${Build.MODEL}, Android ${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT}), ${Build.SUPPORTED_ABIS.firstOrNull()}
            Display: ${display?.refreshRate?.toInt()} Hz, modes $rates
            Memory: ${mb(memory.availMem)} of ${mb(memory.totalMem)} free, low below ${mb(memory.threshold)}; the app ${mb(Debug.getPss() shl 10)}
            Server: $server
            Network: ${if (Graph.network.metered.value) "metered" else "not metered"}
            Streaming: Wi-Fi ${rate(p.wifiBitRate.value)}, mobile ${rate(p.mobileBitRate.value)}, downloads ${rate(p.pinBitRate.value)}, format ${p.format.value.ifEmpty { "server's" }}
            Playback: pause for other apps ${on(p.pauseForOthers.value)}
            Downloads: offline mode ${on(p.offlineMode.value)}, Wi-Fi only ${on(p.downloadOnWifiOnly.value)}, favorites ${on(p.autoFavorites.value)}, paused ${on(p.downloadsPaused.value)}
            Visualizer: ${p.visualizerFps.value.takeIf { it != AUTO }?.let { "$it fps" } ?: "Auto"}, energy saving ${on(p.visualizerSaver.value)}, HD ${on(p.visualizerHd.value)}, second screen ${on(p.visualizerSecondScreen.value)}
        """.trimIndent()
    }
}

/**
 * Serves the shared error report ([ErrorReport.shareIntent]): a class of its own, since the GitHub build declares
 * [FileProvider] for its updates. `getUriForFile` reads the paths from the manifest's meta-data.
 */
class ReportProvider : FileProvider()
