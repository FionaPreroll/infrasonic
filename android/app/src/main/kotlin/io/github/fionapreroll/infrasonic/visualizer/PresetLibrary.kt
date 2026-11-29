// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.visualizer

import android.util.Log
import io.github.fionapreroll.infrasonic.core.VisualizerOrder
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException

/** A preset list of the user's own: presets in the order they were put. */
data class PresetList(val id: String, val name: String, val presets: List<String>)

/*
 * The lists the visualizer can play from, by key: all presets, the favourites, the visualizer's own scenes, a
 * category of the collection ("category:Fractal") or a list of the user's own ("list:<id>"); the skipped presets only
 * for the preset browser.
 */
const val ALL = "all"
const val FAVORITES = "favorites"
const val SKIPPED = "skipped"
const val BUILTIN = "builtin"
const val CATEGORY = "category:"
const val LIST = "list:"

/** Lists of the user's own, presets in one, and presets marked as favourite or skipped or given to a song, at most. */
const val MAX_LISTS = 200
const val MAX_LIST_PRESETS = 2_000
const val MAX_MARKED = 50_000
private const val MAX_NAME = 100

/** The category of a preset of the collections: its folders, such as "Dancer › Lasers"; none for the scenes. */
fun presetCategory(id: String): String? = id.substringBeforeLast('/', "").takeIf { it.isNotEmpty() }?.replace("/", " › ")

/** The category a preset's automatic list goes by: its first folder. */
fun topCategory(id: String): String? = id.substringBefore('/', "").takeIf { it.isNotEmpty() }

/**
 * Favourites, skipped presets and the user's preset lists, which list plays, and the presets given to songs (by song
 * id). A favourite is never skipped and a skipped preset never a favourite; skipped presets are left out of every
 * list, the user's own too.
 */
data class PresetLibrary(
    val favorites: Set<String> = emptySet(),
    val skipped: Set<String> = emptySet(),
    val lists: List<PresetList> = emptyList(),
    val playing: String = ALL,
    /** Lists (by key) played in their order; the others are shuffled. */
    val inOrder: Set<String> = emptySet(),
    val songs: Map<String, String> = emptyMap(),
) {
    fun favorite(id: String, on: Boolean): PresetLibrary = when {
        on && favorites.size >= MAX_MARKED -> this
        on -> copy(favorites = favorites + id, skipped = skipped - id)
        else -> copy(favorites = favorites - id)
    }

    fun skip(id: String, on: Boolean): PresetLibrary = when {
        on && skipped.size >= MAX_MARKED -> this
        on -> copy(skipped = skipped + id, favorites = favorites - id)
        else -> copy(skipped = skipped - id)
    }

    /** Give [song] the preset [id], or (null) none. */
    fun forSong(song: String, id: String?): PresetLibrary = when {
        id == null -> copy(songs = songs - song)
        song !in songs && songs.size >= MAX_MARKED -> this
        else -> copy(songs = songs + (song to id))
    }

    fun list(key: String): PresetList? = lists.firstOrNull { LIST + it.id == key }

    /** A new, empty list named [name]; null if there are too many or the name is empty. */
    fun newList(name: String, id: String): PresetLibrary? {
        val n = name.trim().take(MAX_NAME)
        if (n.isEmpty() || lists.size >= MAX_LISTS) return null
        return copy(lists = lists + PresetList(id, n, emptyList()))
    }

    fun rename(key: String, name: String): PresetLibrary {
        val n = name.trim().take(MAX_NAME)
        return if (n.isEmpty()) this else edit(key) { it.copy(name = n) }
    }

    fun delete(key: String): PresetLibrary =
        copy(lists = lists.filter { LIST + it.id != key }, playing = if (playing == key) ALL else playing, inOrder = inOrder - key)

    /** Add [ids] at the end of the list, those it does not hold yet. */
    fun add(key: String, ids: Collection<String>): PresetLibrary = edit(key) { l ->
        l.copy(presets = (l.presets + ids.filter { it !in l.presets }).distinct().take(MAX_LIST_PRESETS))
    }

    fun remove(key: String, id: String): PresetLibrary = edit(key) { l -> l.copy(presets = l.presets - id) }

    fun move(key: String, from: Int, to: Int): PresetLibrary = edit(key) { l ->
        if (from !in l.presets.indices || to !in l.presets.indices) return@edit l
        l.copy(presets = l.presets.toMutableList().apply { add(to, removeAt(from)) })
    }

    fun play(key: String): PresetLibrary = copy(playing = key)

    fun shuffled(key: String): Boolean = key !in inOrder

    fun shuffle(key: String, on: Boolean): PresetLibrary = copy(inOrder = if (on) inOrder - key else inOrder + key)

    private fun edit(key: String, change: (PresetList) -> PresetList) = copy(lists = lists.map { if (LIST + it.id == key) change(it) else it })

    /** The presets of the list [key], in its order, from [all] (every preset id, as the visualizer has them). */
    fun presets(key: String, all: List<String>): List<String> = when {
        key == ALL -> all
        key == FAVORITES -> all.filter { it in favorites }
        key == SKIPPED -> all.filter { it in skipped }
        key == BUILTIN -> listOf(OSCILLOSCOPE, WATERFALL)
        key.startsWith(CATEGORY) -> key.removePrefix(CATEGORY).let { c -> all.filter { topCategory(it) == c } }
        else -> list(key)?.presets.orEmpty()
    }

    /** The presets the list [key] plays: those of [all] that are not skipped, in "All" the scenes only if [scenesInAll]. */
    fun playable(key: String, all: List<String>, scenesInAll: Boolean): List<String> {
        val known = all.toHashSet()
        return presets(key, all).filter {
            it in known && it !in skipped && (scenesInAll || key != ALL || (it != OSCILLOSCOPE && it != WATERFALL))
        }
    }

    /** What the visualizer plays: the list that plays (all if it is gone), in its order or shuffled. */
    fun order(all: List<String>, scenesInAll: Boolean): VisualizerOrder {
        val key = if (playing.startsWith(LIST) && list(playing) == null) ALL else playing
        val list = if (key == ALL) null else presets(key, all)
        return VisualizerOrder(list, shuffled(key), skipped.toList(), scenesInAll)
    }

    fun toJson(): String = JSONObject()
        .put("favorites", JSONArray(favorites.toList()))
        .put("skipped", JSONArray(skipped.toList()))
        .put("lists", JSONArray(lists.map { JSONObject().put("id", it.id).put("name", it.name).put("presets", JSONArray(it.presets)) }))
        .put("playing", playing)
        .put("inOrder", JSONArray(inOrder.toList()))
        .put("songs", JSONObject(songs))
        .toString()

    companion object {
        /** The library saved as [json], within the limits; an empty one if it cannot be read. */
        fun fromJson(json: String): PresetLibrary = runCatching {
            val o = JSONObject(json)
            fun strings(a: JSONArray?, max: Int) = (0 until minOf(a?.length() ?: 0, max)).mapNotNull { a?.optString(it)?.takeIf(String::isNotEmpty) }
            val lists = o.optJSONArray("lists")
            val songs = o.optJSONObject("songs")
            PresetLibrary(
                favorites = strings(o.optJSONArray("favorites"), MAX_MARKED).toSet(),
                skipped = strings(o.optJSONArray("skipped"), MAX_MARKED).toSet(),
                lists = (0 until minOf(lists?.length() ?: 0, MAX_LISTS)).mapNotNull { i ->
                    val l = lists?.optJSONObject(i) ?: return@mapNotNull null
                    PresetList(l.optString("id"), l.optString("name").take(MAX_NAME), strings(l.optJSONArray("presets"), MAX_LIST_PRESETS))
                },
                playing = o.optString("playing", ALL),
                inOrder = strings(o.optJSONArray("inOrder"), MAX_LISTS + 64).toSet(),
                songs = songs?.keys()?.asSequence()?.take(MAX_MARKED)
                    ?.mapNotNull { song -> songs.optString(song).takeIf(String::isNotEmpty)?.let { song to it } }?.toMap().orEmpty(),
            )
        }.getOrDefault(PresetLibrary())
    }
}

/** The largest library file read. */
private const val MAX_FILE_BYTES = 32L shl 20

/** The library, kept in [file]: a change goes to [state] at once and to the file off the main thread. */
class PresetLibraryStore(private val file: File, private val scope: CoroutineScope) {
    private val _state = MutableStateFlow(load())
    val state: StateFlow<PresetLibrary> = _state.asStateFlow()
    private val saving = Mutex()

    /** Change the library; a change that returns null changes nothing. */
    fun update(change: (PresetLibrary) -> PresetLibrary?) {
        _state.update { change(it) ?: it }
        scope.launch(Dispatchers.IO) {
            saving.withLock {
                runCatching {
                    file.parentFile?.mkdirs()
                    val tmp = File(file.path + ".tmp")
                    tmp.writeText(_state.value.toJson())
                    if (!tmp.renameTo(file)) throw IOException("cannot replace $file")
                }.onFailure { Log.w("infrasonic", "cannot save the preset lists", it) }
            }
        }
    }

    private fun load(): PresetLibrary = file.takeIf { it.isFile && it.length() <= MAX_FILE_BYTES }
        ?.let { runCatching { PresetLibrary.fromJson(it.readText()) }.getOrNull() }
        ?: PresetLibrary()
}
