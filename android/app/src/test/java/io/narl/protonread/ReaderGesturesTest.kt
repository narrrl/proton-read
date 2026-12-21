package io.narl.protonread

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import android.graphics.Bitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import uniffi.read_bridge.Frame
import uniffi.read_bridge.Place
import io.narl.protonread.ui.ZoomPage

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class ReaderGesturesTest {
    @get:Rule val compose = createComposeRule()
    private val before = Place(0u, 1u)
    private val after = Place(0u, 3u)
    private val turns = mutableListOf<Place>()
    private var toggles = 0

    private fun render(rtl: Boolean): SemanticsNodeInteraction {
        val frame = Frame(byteArrayOf(), "Test page", 2u, 5u, "Volume 1", before, after)
        val page = VisiblePage(Bitmap.createBitmap(300, 450, Bitmap.Config.ARGB_8888).asImageBitmap(), frame, Place(0u, 2u))
        compose.setContent {
            ZoomPage(page, rtl, Modifier.fillMaxSize(), { toggles++ }, { turns.add(it) })
        }
        return compose.onNodeWithContentDescription("Test page")
    }

    @Test fun rightToLeft() {
        val page = render(true)
        page.performTouchInput { swipeRight() }
        page.performTouchInput { swipeLeft() }
        compose.runOnIdle {
            assertEquals(listOf(after, before), turns)
            assertEquals(0, toggles)
        }
    }

    @Test fun leftToRight() {
        val page = render(false)
        page.performTouchInput { swipeRight() }
        page.performTouchInput { swipeLeft() }
        compose.runOnIdle { assertEquals(listOf(before, after), turns) }
    }

    @Test fun zoomPanAndVerticalDragsNeverTurn() {
        val page = render(true)
        page.performTouchInput { swipeUp() }
        page.performTouchInput { doubleClick() }
        page.performTouchInput { swipeRight() }
        compose.runOnIdle { assertEquals(emptyList<Place>(), turns) }
        page.performTouchInput { doubleClick() }
        page.performTouchInput { swipeRight() }
        compose.runOnIdle { assertEquals(listOf(after), turns) }
    }

    @Test fun turnPastTheLastPageAsksForTheEndCard() {
        var ended = 0
        val frame = Frame(byteArrayOf(), "Last page", 4u, 5u, "Volume 1", before, null)
        val page = VisiblePage(Bitmap.createBitmap(300, 450, Bitmap.Config.ARGB_8888).asImageBitmap(), frame, Place(0u, 4u))
        compose.setContent {
            ZoomPage(page, false, Modifier.fillMaxSize(), { toggles++ }, { turns.add(it) }, onEnd = { ended++ })
        }
        compose.onNodeWithContentDescription("Last page").performTouchInput { swipeLeft() }
        compose.runOnIdle {
            assertEquals(1, ended)
            assertEquals(emptyList<Place>(), turns)
        }
    }

    @Test fun tapZonesOffOnlyToggleControls() {
        val page = VisiblePage(Bitmap.createBitmap(300, 450, Bitmap.Config.ARGB_8888).asImageBitmap(),
            Frame(byteArrayOf(), "Plain", 2u, 5u, "Volume 1", before, after), Place(0u, 2u))
        compose.setContent {
            ZoomPage(page, false, Modifier.fillMaxSize(), { toggles++ }, { turns.add(it) }, tapZones = false)
        }
        compose.onNodeWithContentDescription("Plain").performTouchInput { click(centerLeft + androidx.compose.ui.geometry.Offset(5f, 0f)) }
        compose.mainClock.advanceTimeBy(1000)
        compose.runOnIdle {
            assertEquals(1, toggles)
            assertEquals(emptyList<Place>(), turns)
        }
    }
}
