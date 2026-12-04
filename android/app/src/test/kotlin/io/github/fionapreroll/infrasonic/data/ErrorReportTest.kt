// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ErrorReportTest {
    @Test
    fun androidTvsStubIsNoSaveDialog() {
        assertTrue(ErrorReport.isStub("com.android.tv.frameworkpackagestubs"))
        assertTrue(ErrorReport.isStub("com.android.car.frameworkpackagestubs"))
        assertFalse(ErrorReport.isStub("com.android.documentsui"))
        assertFalse(ErrorReport.isStub("com.google.android.documentsui"))
    }

    @Test
    fun aShortReportGoesToTheClipboardWhole() {
        val report = "infrasonic error report\n\n== Log ==\none\ntwo\n"
        assertEquals(report, ErrorReport.forClipboard(report, max = 100))
    }

    @Test
    fun aLongReportKeepsWhatComesBeforeTheLogAndTheNewestLines() {
        val head = "infrasonic error report\n\nDevice: TV box\n\n== Visualizer: presets, slowest first ==\nAurora 12 fps\n"
        val log = (1..5000).joinToString("") { "2026-12-04 12:00:00.000 WARN  app: line $it\n" }
        val report = "$head\n== Log ==\n$log"

        val clip = ErrorReport.forClipboard(report, max = 10_000)

        assertTrue(clip.length <= 10_000)
        assertTrue(clip, clip.startsWith("$head\n== Log ==\n[…]\n2026-12-04"))
        assertTrue(clip.endsWith("line 5000\n"))
    }

    @Test
    fun aHugeHeadIsCutToHalf() {
        val report = "x".repeat(20_000) + "\n== Log ==\n" + "line\n".repeat(10_000)

        val clip = ErrorReport.forClipboard(report, max = 10_000)

        assertTrue(clip.length <= 10_000)
        assertTrue(clip.startsWith("x".repeat(5_000) + "[…]\n"))
        assertTrue(clip.endsWith("line\n"))
    }
}
