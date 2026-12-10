// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import io.github.fionapreroll.infrasonic.ui.screens.moved
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The order of the sections and album lists, as stored, read back and repaired (NAV-config). */
class NavigationTest {
    @Test
    fun nothingStoredIsEverythingInTheDefaultOrder() {
        val n = Navigation.decode("", "")
        assertEquals(Navigation.Default, n)
        assertEquals(Section.entries, n.visible { true })
        assertEquals(listOf(Section.Albums, Section.Artists, Section.Songs, Section.Genres), n.visible { true }.take(4))
        assertEquals(AlbumList.entries, n.shownLists())
    }

    @Test
    fun theOrderAndHiddenOnesComeBack() {
        val n = Navigation.decode("songs,-albums,local", "-random,newest")
        assertEquals(n, Navigation.decode(n.encodeSections(), n.encodeAlbumLists()))
        // The ones named first, the missing ones after them, shown.
        assertEquals(listOf(Section.Songs, Section.Local, Section.Artists), n.visible { true }.take(3))
        assertTrue(Section.Albums !in n.visible { true })
        assertEquals(AlbumList.Newest, n.shownLists().first())
        assertTrue(AlbumList.Random !in n.shownLists())
        // What the server or the platform does not offer stays out.
        assertTrue(Section.Radio !in n.visible { it != Section.Radio })
    }

    @Test
    fun unknownTwiceAndAllHiddenAreRepaired() {
        val hidden = Section.entries.joinToString(",") { "-" + it.id }
        val n = Navigation.decode("$hidden,albums,nonsense", "all,all")
        // Each once, and the first one shown when none was.
        assertEquals(Section.entries.size, n.sections.size)
        assertEquals(listOf(Section.Albums), n.visible { true })
        assertEquals(AlbumList.entries.size, n.albumLists.size)
    }

    @Test
    fun aMoveTakesARowToItsNewPlace() {
        assertEquals(listOf("b", "c", "a"), listOf("a", "b", "c").moved(0, 2))
        assertEquals(listOf("c", "a", "b"), listOf("a", "b", "c").moved(2, 0))
    }
}
