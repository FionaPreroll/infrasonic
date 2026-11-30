// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import android.app.Activity
import android.os.Bundle
import io.github.fionapreroll.infrasonic.R
import io.github.fionapreroll.infrasonic.ui.toast

/**
 * Saves the error report for adb, without a screen of its own, for devices without a save dialog (TVs):
 *
 *     adb shell am start -n io.github.fionapreroll.infrasonic/io.github.fionapreroll.infrasonic.data.ErrorReportActivity
 *     adb pull /sdcard/Android/data/io.github.fionapreroll.infrasonic/files/error-report.txt
 *
 * Only the shell may start it: the manifest asks for `android.permission.DUMP`, which adb has and apps do not.
 */
class ErrorReportActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val file = ErrorReport.saveForAdb(this)
        if (file != null) toast(R.string.error_report_saved_to, file.path) else toast(R.string.error_report_failed)
        finish()
    }
}
