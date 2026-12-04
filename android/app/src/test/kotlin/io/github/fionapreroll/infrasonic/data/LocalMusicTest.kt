// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import org.junit.Assert.assertEquals
import org.junit.Test

class LocalMusicTest {
    @Test
    fun devicePathsAreBelowTheStorage() {
        // Android 10 and later: the media store's folder below the storage.
        assertEquals("Music/Ada Sine/Waves/01.flac", devicePath(true, "Music/Ada Sine/Waves/", "01.flac", "/storage/emulated/0/"))
        assertEquals("loose.mp3", devicePath(true, "", "loose.mp3", "/storage/emulated/0/"))
        // Before: the whole path; on an SD card it keeps its own.
        assertEquals("Music/a.mp3", devicePath(false, "/storage/emulated/0/Music/a.mp3", "a.mp3", "/storage/emulated/0/"))
        assertEquals("storage/1234-5678/a.mp3", devicePath(false, "/storage/1234-5678/a.mp3", "a.mp3", "/storage/emulated/0/"))
    }
}
