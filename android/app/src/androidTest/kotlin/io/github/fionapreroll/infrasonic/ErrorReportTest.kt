// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic

import android.content.ContentUris
import android.os.Build
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.provider.MediaStore
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.fionapreroll.infrasonic.data.ErrorReport
import io.github.fionapreroll.infrasonic.data.ErrorReportActivity
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

/**
 * The error report for devices without a save dialog: the Download folder, and `adb shell am start` saves it where
 * `adb pull` fetches it.
 */
@RunWith(AndroidJUnit4::class)
class ErrorReportTest {
    @Test
    fun theShellSavesTheReportWhereAdbPullsIt() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val file = File(context.getExternalFilesDir(null), ErrorReport.FILE)
        file.delete()
        val start = "am start -n ${context.packageName}/${ErrorReportActivity::class.java.name}"
        ParcelFileDescriptor.AutoCloseInputStream(instrumentation.uiAutomation.executeShellCommand(start)).use { it.readBytes() }
        val end = SystemClock.uptimeMillis() + 30_000
        while (!file.isFile) {
            check(SystemClock.uptimeMillis() < end) { "no report at $file" }
            Thread.sleep(100)
        }
        val text = file.readText()
        assertTrue(text, text.startsWith("infrasonic error report"))
        assertTrue(text, "\nDevice: " in text)
        assertTrue(text, "== Visualizer: presets, slowest first ==" in text)
        assertTrue(text, "== Log ==" in text)
    }

    @Test
    fun withoutSaveDialogTheReportGoesToTheDownloadFolder() {
        assumeTrue(Build.VERSION.SDK_INT >= 29)
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val name = checkNotNull(ErrorReport.saveToDownloads(context)) { "not saved" }
        val resolver = context.contentResolver
        val downloads = MediaStore.Downloads.EXTERNAL_CONTENT_URI
        val uri = checkNotNull(
            resolver.query(downloads, arrayOf(MediaStore.Downloads._ID), "${MediaStore.Downloads.DISPLAY_NAME} = ?", arrayOf(name), null),
        ).use { c ->
            check(c.moveToFirst()) { "$name is not in Downloads" }
            ContentUris.withAppendedId(downloads, c.getLong(0))
        }
        try {
            val text = checkNotNull(resolver.openInputStream(uri)).use { it.readBytes().decodeToString() }
            assertTrue(text, text.startsWith("infrasonic error report"))
            assertTrue(text, "== Log ==" in text)
        } finally {
            resolver.delete(uri, null, null)
        }
    }
}
