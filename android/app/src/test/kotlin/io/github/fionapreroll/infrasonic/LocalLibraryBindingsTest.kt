// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic

import io.github.fionapreroll.infrasonic.core.FfiException
import io.github.fionapreroll.infrasonic.core.LocalArtistKind
import io.github.fionapreroll.infrasonic.core.LocalEntry
import io.github.fionapreroll.infrasonic.core.LocalOrder
import io.github.fionapreroll.infrasonic.core.LocalTagChange
import io.github.fionapreroll.infrasonic.core.LocalTagEdit
import io.github.fionapreroll.infrasonic.core.PlayerEvent
import io.github.fionapreroll.infrasonic.core.PlayerListener
import io.github.fionapreroll.infrasonic.core.Infrasonic
import io.github.fionapreroll.infrasonic.core.isLocalId
import io.github.fionapreroll.infrasonic.core.localArtistKind
import io.github.fionapreroll.infrasonic.core.localFileWanted
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList

/** The local library through the Kotlin bindings, without a server: files are paths here, not document URIs. */
class LocalLibraryBindingsTest {
    @get:Rule
    val tmp = TemporaryFolder()

    private val testdata = File(System.getProperty("infrasonic.testdata") ?: "../../testdata", "local")

    /** The files of a folder of the test music as the app lists them, the way LocalMusic lists a document tree. */
    private fun entries(root: String): List<LocalEntry> {
        val dir = File(testdata, root)
        return dir.walkTopDown().filter { it.isFile && localFileWanted(it.name) }.map { f ->
            LocalEntry(root, f.relativeTo(dir).invariantSeparatorsPath, f.path, f.length().toULong(), f.lastModified())
        }.toList()
    }

    @Test
    fun editsTagsAndUndoes() = runBlocking {
        val app = Infrasonic.withNullOutput("${tmp.root}/data", "${tmp.root}/cache", 50.0)
        val music = tmp.newFolder("Loose")
        File(testdata, "Loose").copyRecursively(music)
        val entries = music.walkTopDown().filter { it.isFile && localFileWanted(it.name) }.map { f ->
            LocalEntry("Loose", f.relativeTo(music).invariantSeparatorsPath, f.path, f.length().toULong(), f.lastModified())
        }.toList()
        app.localScan(listOf("Loose"), entries)
        val song = app.localSongs(LocalOrder.NAME).first { it.title == "Morning Tone" }
        val before = app.localTags(listOf(song.id)).single()

        val edit = LocalTagEdit(null, null, "Morgen", null, 4u, null, null, null, 2024, null, null, null, null)
        val report = app.localWriteTags(listOf(LocalTagChange(song.id, edit)))
        assertEquals(1u, report.written)
        val after = app.localTags(listOf(song.id)).single()
        assertEquals("Morgen", after.album)
        assertEquals(4u, after.track)
        assertTrue(app.localAlbums(LocalOrder.NAME).any { it.name == "Morgen" })

        assertTrue(app.localCanUndo())
        app.localUndo()
        assertEquals(before, app.localTags(listOf(song.id)).single())
    }

    @Test
    fun scansGroupsAndPlaysWithoutAServer() = runBlocking {
        val app = Infrasonic.withNullOutput("${tmp.root}/data", "${tmp.root}/cache", 50.0)
        val events = CopyOnWriteArrayList<PlayerEvent>()
        app.setListener(object : PlayerListener {
            override fun onEvent(event: PlayerEvent) {
                events += event
            }
        })
        val scan = app.localScan(listOf("Collection"), entries("Collection"))
        assertEquals(13u, scan.songs)
        assertEquals(1, scan.unreadable.size)

        app.connectLocal()
        assertTrue(app.isLocalOnly())
        try {
            app.search("Sine", 10u, 0u)
            fail("a session without server searched a server")
        } catch (e: FfiException.NotConnected) {
            // expected
        }

        val albums = app.localAlbums(LocalOrder.NAME)
        val compilation = albums.first { it.name == "Sine Hits" && it.artist == null }
        assertEquals(LocalArtistKind.VARIOUS, localArtistKind(compilation.artistId!!))
        val waves = app.album(albums.first { it.name == "Waves" }.id)
        assertEquals(3, waves.songs.size)
        assertTrue(waves.songs.all { isLocalId(it.id) })
        val root = app.folder(app.localFolderId("Collection"))
        assertTrue(root.folders.any { it.name == "Ada Sine" })
        assertTrue(app.localSearch("ada").albums.any { it.name == "Waves" })

        app.play(waves.songs.take(1), 0u)
        val end = System.nanoTime() + 60_000_000_000L
        while (events.none { it is PlayerEvent.QueueEnded } && System.nanoTime() < end) Thread.sleep(50)
        val played = events.filterIsInstance<PlayerEvent.TrackChanged>().mapNotNull { it.item?.song?.id }
        assertEquals(listOf(waves.songs[0].id), played.distinct())
        assertTrue("the song did not end: $events", events.any { it is PlayerEvent.QueueEnded })
    }
}
