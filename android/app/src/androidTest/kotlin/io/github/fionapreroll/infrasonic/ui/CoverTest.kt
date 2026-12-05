// SPDX-License-Identifier: GPL-3.0-only
package io.github.fionapreroll.infrasonic.ui

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import io.github.fionapreroll.infrasonic.ui.components.rememberCover
import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith

/** A cover shows the picture of the song that plays now: never the one of the song before, while loading or without one. */
@RunWith(AndroidJUnit4::class)
class CoverTest {
    @get:Rule
    val compose = createComposeRule()

    @Test
    fun aNewSongDropsTheCoverBefore() {
        val first = ImageBitmap(4, 4)
        val second = ImageBitmap(4, 4)
        val secondLoaded = CompletableDeferred<ImageBitmap?>()
        val id = mutableStateOf<String?>("first")
        var shown: ImageBitmap? = null
        compose.setContent {
            shown = rememberCover(id.value, { if (it == "first") first else null }) { if (it == "second") secondLoaded.await() else null }
        }
        compose.runOnIdle { assertSame(first, shown) }

        // A song without a cover.
        compose.runOnIdle { id.value = null }
        compose.runOnIdle { assertNull(shown) }

        compose.runOnIdle { id.value = "first" }
        compose.runOnIdle { assertSame(first, shown) }

        // A cover that is still loading, then comes.
        compose.runOnIdle { id.value = "second" }
        compose.runOnIdle { assertNull(shown) }
        secondLoaded.complete(second)
        compose.waitUntil("the second cover", 5_000) { shown === second }

        // A cover the server does not have.
        compose.runOnIdle { id.value = "none" }
        compose.waitForIdle()
        compose.runOnIdle { assertNull(shown) }
    }
}
