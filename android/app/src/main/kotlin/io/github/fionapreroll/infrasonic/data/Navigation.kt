// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.data

import io.github.fionapreroll.infrasonic.core.NavigationIds

/**
 * The sections of the navigation (docs/features.md, NAV-structure), in their default order, with the ids of
 * `core::settings::Section`.
 */
enum class Section(val id: String) {
    Albums("albums"),
    Artists("artists"),
    Songs("songs"),
    Genres("genres"),
    Playlists("playlists"),
    Folders("folders"),
    Local("local"),
    Podcasts("podcasts"),
    Radio("radio"),
    Shares("shares"),
    Bookmarks("bookmarks"),
    Offline("offline"),
}

/** The lists under Albums, in their default order, with the ids of `core::settings::AlbumList`. */
enum class AlbumList(val id: String) {
    All("all"),
    Random("random"),
    Favorites("favorites"),
    TopRated("top_rated"),
    Newest("newest"),
    Recent("recent"),
    Frequent("frequent"),
}

/** A section or album list, and whether the user shows it. */
data class Shown<T>(val id: T, val shown: Boolean)

/**
 * The order of the sections and album lists, and which are shown (NAV-config), as `core::settings::Navigation` has
 * them, which keeps them as ids, a hidden one with a leading `-`.
 */
data class Navigation(val sections: List<Shown<Section>>, val albumLists: List<Shown<AlbumList>>) {
    /** The sections to show, in order, of those [offered]. */
    fun visible(offered: (Section) -> Boolean): List<Section> = sections.filter { it.shown && offered(it.id) }.map { it.id }

    fun shownLists(): List<AlbumList> = albumLists.filter { it.shown }.map { it.id }

    fun encodeSections() = encode(sections) { it.id }

    fun encodeAlbumLists() = encode(albumLists) { it.id }

    /** As the core keeps it. */
    fun ids() = NavigationIds(encodeSections().split(','), encodeAlbumLists().split(','))

    /** Each section and list once, the missing ones shown at the end, at least one section shown. */
    fun fixed(): Navigation {
        val s = complete(sections, Section.entries)
        return Navigation(
            if (s.none { it.shown }) listOf(s[0].copy(shown = true)) + s.drop(1) else s,
            complete(albumLists, AlbumList.entries),
        )
    }

    companion object {
        val Default = Navigation(emptyList(), emptyList()).fixed()

        fun fromIds(ids: NavigationIds) = decode(ids.sections.joinToString(","), ids.albumLists.joinToString(","))

        fun decode(sections: String, albumLists: String) =
            Navigation(decode(sections, Section.entries) { it.id }, decode(albumLists, AlbumList.entries) { it.id }).fixed()

        private fun <T> encode(list: List<Shown<T>>, id: (T) -> String) =
            list.joinToString(",") { (if (it.shown) "" else "-") + id(it.id) }

        private fun <T> decode(text: String, all: List<T>, id: (T) -> String): List<Shown<T>> =
            text.split(',').mapNotNull { part ->
                val name = part.trim().removePrefix("-")
                all.firstOrNull { id(it) == name }?.let { Shown(it, !part.trim().startsWith("-")) }
            }

        private fun <T> complete(list: List<Shown<T>>, all: List<T>): List<Shown<T>> {
            val once = list.distinctBy { it.id }
            return once + all.filter { a -> once.none { it.id == a } }.map { Shown(it, true) }
        }
    }
}
