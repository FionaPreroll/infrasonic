// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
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

    @Test
    fun aFileHasOneKeyInEveryLibraryFolder() {
        val storage = "com.android.externalstorage.documents"
        assertEquals("primary:Music/storage-0/a.mp3", fileKey(storage, "primary:Music/storage-0/a.mp3"))
        assertEquals("primary:Music/storage-0/a.mp3", deviceKey("external_primary", "Music/storage-0/a.mp3"))
        assertEquals("1234-ABCD:Music/a.mp3", deviceKey("1234-abcd", "Music/a.mp3"))
        assertEquals("1234-ABCD:Music/a.mp3", fileKey(storage, "1234-ABCD:Music/a.mp3"))
        assertEquals("primary:Music/a.mp3", legacyDeviceKey("/storage/emulated/0/Music/a.mp3", "/storage/emulated/0/"))
        assertEquals("1234-ABCD:Music/a.mp3", legacyDeviceKey("/storage/1234-abcd/Music/a.mp3", "/storage/emulated/0/"))
        assertEquals(null, legacyDeviceKey("/mnt/a.mp3", "/storage/emulated/0/"))
        assertEquals("com.example.usb/42", fileKey("com.example.usb", "42"))
    }

    @Test
    fun excludedFoldersTakeTheFoldersInsideAlong() {
        val excluded = listOf("primary:Music/Signal")
        assertTrue(isExcluded("primary:Music/Signal", excluded))
        assertTrue(isExcluded("primary:Music/Signal/2024/voice.m4a", excluded))
        assertFalse(isExcluded("primary:Music/Signals/a.mp3", excluded))
        assertFalse(isExcluded("primary:Music/a.mp3", excluded))
    }
}
