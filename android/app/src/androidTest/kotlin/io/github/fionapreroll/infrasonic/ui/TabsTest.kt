// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import androidx.compose.material3.Text
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.navigation.NavGraph
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** The tabs of the bottom bar keep their pages; tapping the open one again goes back to its first page. */
@RunWith(AndroidJUnit4::class)
class TabsTest {
    @get:Rule
    val compose = createComposeRule()

    private lateinit var nav: NavHostController
    private var scrolledUp = 0

    private fun start(page: String = Routes.HOME) {
        compose.setContent {
            nav = rememberNavController()
            NavHost(nav, page) {
                listOf(Routes.HOME, Routes.ARTISTS, Routes.PLAYLISTS, Routes.SEARCH, Routes.MORE).forEach { r ->
                    composable(r) {
                        ScrollToTopOnReselect(r) { scrolledUp++ }
                        Text(r)
                    }
                }
                composable("album/{id}") { Text("album") }
                composable("artist/{id}") { Text("artist") }
                composable("server/{id}") { Text("server") }
            }
        }
    }

    private fun tap(tab: String) = compose.runOnIdle { nav.openTab(tab) }

    private fun open(route: String) = compose.runOnIdle { nav.navigate(route) }

    /** The pages on the back stack, with their ids (the app has no use for the whole stack, a test does). */
    private fun pages() = compose.runOnIdle {
        nav.currentBackStack.value.filter { it.destination !is NavGraph }.map { e ->
            e.destination.route!!.replace("{id}", e.arguments?.getString("id") ?: "")
        }
    }

    @Test
    fun tappingTheOpenTabGoesBackToItsFirstPage() {
        start()
        open(Routes.album("1"))
        tap(Routes.HOME)
        assertEquals(listOf("home"), pages())
        tap(Routes.ARTISTS)
        open(Routes.artist("2"))
        open(Routes.album("3"))
        tap(Routes.ARTISTS)
        assertEquals(listOf("home", "artists"), pages())
        // On its first page, its list goes back to the top.
        tap(Routes.ARTISTS)
        compose.waitUntil(5_000) { scrolledUp == 1 }
        assertEquals(listOf("home", "artists"), pages())
    }

    @Test
    fun eachTabKeepsItsPages() {
        start()
        open(Routes.album("1"))
        tap(Routes.ARTISTS)
        open(Routes.artist("2"))
        tap(Routes.SEARCH)
        open(Routes.album("3"))
        tap(Routes.HOME)
        assertEquals(listOf("home", "album/1"), pages())
        tap(Routes.ARTISTS)
        assertEquals(listOf("home", "artists", "artist/2"), pages())
        tap(Routes.SEARCH)
        assertEquals(listOf("home", "search", "album/3"), pages())
        // An album opened from Search belongs to Search: tapping Search again goes back to the field.
        tap(Routes.SEARCH)
        assertEquals(listOf("home", "search"), pages())
    }

    @Test
    fun tabsDoNotPileUpAfterTheFirstSetup() {
        // Then the start page is the new server's, which saving it leaves for the albums (as in ServerEditScreen).
        start(Routes.server(Routes.NEW_SERVER))
        compose.runOnIdle { nav.navigate(Routes.HOME) { popUpTo(0) } }
        tap(Routes.ARTISTS)
        tap(Routes.PLAYLISTS)
        assertEquals(listOf("home", "playlists"), pages())
        tap(Routes.HOME)
        assertEquals(listOf("home"), pages())
    }
}
