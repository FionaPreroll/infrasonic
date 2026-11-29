// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PresetLibraryTest {
    private val all = listOf("Dancer/Lasers/a.milk", "Dancer/b.milk", "Fractal/c.milk", "d.milk", OSCILLOSCOPE, WATERFALL)

    @Test
    fun aFavoriteIsNeverSkippedAndTheOtherWayRound() {
        val l = PresetLibrary().favorite("d.milk", true).skip("d.milk", true)
        assertFalse("d.milk" in l.favorites)
        assertTrue("d.milk" in l.skipped)
        val back = l.favorite("d.milk", true)
        assertTrue("d.milk" in back.favorites)
        assertFalse("d.milk" in back.skipped)
    }

    @Test
    fun theAutomaticListsComeFromThePresetsThemselves() {
        val l = PresetLibrary().favorite("Fractal/c.milk", true).skip("Dancer/b.milk", true)
        assertEquals(listOf("Fractal/c.milk"), l.playable(FAVORITES, all, scenesInAll = true))
        assertEquals(listOf(OSCILLOSCOPE, WATERFALL), l.playable(BUILTIN, all, scenesInAll = false))
        assertEquals(listOf("Dancer/Lasers/a.milk"), l.playable(CATEGORY + "Dancer", all, scenesInAll = true))
        assertEquals(listOf("Dancer/Lasers/a.milk", "Fractal/c.milk", "d.milk"), l.playable(ALL, all, scenesInAll = false))
        assertEquals(6 - 1, l.playable(ALL, all, scenesInAll = true).size)
        // the browser shows the skipped ones, to bring them back; nothing plays from them
        assertEquals(listOf("Dancer/b.milk"), l.presets(SKIPPED, all))
        assertEquals(emptyList<String>(), l.playable(SKIPPED, all, scenesInAll = true))
        assertEquals("Dancer › Lasers", presetCategory("Dancer/Lasers/a.milk"))
        assertNull(presetCategory(OSCILLOSCOPE))
    }

    @Test
    fun aListOfOnesOwnKeepsItsOrderWithoutSkippedOrGonePresets() {
        val made = PresetLibrary().newList("  Evening  ", "x")!!
        val key = LIST + "x"
        assertEquals("Evening", made.list(key)?.name)
        val l = made.add(key, listOf("d.milk", "gone.milk", WATERFALL)).add(key, listOf("d.milk", "Fractal/c.milk"))
            .move(key, 3, 0).move(key, 0, 99).skip(WATERFALL, true)
        assertEquals(listOf("Fractal/c.milk", "d.milk", "gone.milk", WATERFALL), l.presets(key, all))
        assertEquals(listOf("Fractal/c.milk", "d.milk"), l.playable(key, all, scenesInAll = true))
        assertEquals(listOf("Fractal/c.milk", "gone.milk", WATERFALL), l.remove(key, "d.milk").presets(key, all))
        assertNull("no empty names", l.newList(" ", "y"))
    }

    @Test
    fun theOrderPlaysTheListThatPlaysOrAllIfItIsGone() {
        val key = LIST + "x"
        val l = PresetLibrary().newList("Mine", "x")!!.add(key, listOf("d.milk")).play(key).shuffle(key, false).skip("Fractal/c.milk", true)
        val order = l.order(all, scenesInAll = false)
        assertEquals(listOf("d.milk"), order.list)
        assertFalse(order.shuffle)
        assertEquals(listOf("Fractal/c.milk"), order.skipped)
        assertFalse(order.scenesInAll)
        val deleted = l.delete(key)
        assertEquals(ALL, deleted.playing)
        assertNull(deleted.order(all, scenesInAll = true).list)
        assertTrue(deleted.order(all, scenesInAll = true).shuffle)
    }

    @Test
    fun theLibraryIsSavedAndReadBackWithinItsLimits() {
        val key = LIST + "x"
        val l = PresetLibrary().favorite("d.milk", true).skip("Dancer/b.milk", true).newList("Mine", "x")!!
            .add(key, listOf("Fractal/c.milk", OSCILLOSCOPE)).play(key).shuffle(key, false).forSong("song-1", WATERFALL)
        assertEquals(l, PresetLibrary.fromJson(l.toJson()))
        assertEquals(PresetLibrary(), PresetLibrary.fromJson("not json"))
        val many = (0 until MAX_LIST_PRESETS + 10).joinToString(",", "[", "]") { "\"p$it.milk\"" }
        val big = PresetLibrary.fromJson("""{"lists":[{"id":"x","name":"${"n".repeat(500)}","presets":$many}]}""")
        assertEquals(MAX_LIST_PRESETS, big.lists.single().presets.size)
        assertEquals(100, big.lists.single().name.length)
    }

    @Test
    fun aSongKeepsTheLastPresetGivenToItUntilItIsTakenAway() {
        val l = PresetLibrary().forSong("song-1", "a.milk").forSong("song-2", "b.milk").forSong("song-1", OSCILLOSCOPE)
        assertEquals(mapOf("song-1" to OSCILLOSCOPE, "song-2" to "b.milk"), l.songs)
        assertEquals(mapOf("song-2" to "b.milk"), l.forSong("song-1", null).songs)
    }
}
