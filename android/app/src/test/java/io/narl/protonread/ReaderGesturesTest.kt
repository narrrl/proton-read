package io.narl.protonread

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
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
        val frame = Frame(byteArrayOf(), null, "Test page", 2u, 5u, "Volume 1", before, after)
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
        val frame = Frame(byteArrayOf(), null, "Last page", 4u, 5u, "Volume 1", before, null)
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
            Frame(byteArrayOf(), null, "Plain", 2u, 5u, "Volume 1", before, after), Place(0u, 2u))
        compose.setContent {
            ZoomPage(page, false, Modifier.fillMaxSize(), { toggles++ }, { turns.add(it) }, tapZones = false)
        }
        compose.onNodeWithContentDescription("Plain").performTouchInput { click(centerLeft + Offset(5f, 0f)) }
        compose.mainClock.advanceTimeBy(1000)
        compose.runOnIdle {
            assertEquals(1, toggles)
            assertEquals(emptyList<Place>(), turns)
        }
    }

    // With the sliding page turn.

    private fun slide(rtl: Boolean, crossesFile: Boolean = false, onEnd: () -> Unit = {}): SemanticsNodeInteraction {
        val frame = Frame(byteArrayOf(), null, "Test page", 2u, 5u, "Volume 1", before, after)
        val page = VisiblePage(Bitmap.createBitmap(300, 450, Bitmap.Config.ARGB_8888).asImageBitmap(), frame, Place(0u, 2u))
        compose.setContent {
            ZoomPage(page, rtl, Modifier.fillMaxSize(), { toggles++ }, { turns.add(it) },
                slide = true, crossesFile = crossesFile, onEnd = onEnd)
        }
        return compose.onNodeWithContentDescription("Test page")
    }

    @Test fun aDragFollowsTheFingerThenTurns() {
        val page = slide(true)
        val start = page.fetchSemanticsNode().boundsInRoot.left
        page.performTouchInput { down(center); moveBy(Offset(120f, 0f)); moveBy(Offset(60f, 0f)) }
        compose.waitForIdle()
        assertEquals(emptyList<Place>(), turns)
        page.performTouchInput { up() }
        compose.runOnIdle { assertEquals(listOf(after), turns) }
        assertEquals(start, page.fetchSemanticsNode().boundsInRoot.left)
    }

    @Test fun aShortDragSpringsBack() {
        val page = slide(false)
        page.performTouchInput {
            down(center)
            // Slow, so that letting go is not a flick.
            repeat(10) { advanceEventTime(60); moveBy(Offset(-4f, 0f)) }
            advanceEventTime(200)
            up()
        }
        compose.runOnIdle { assertEquals(emptyList<Place>(), turns); assertEquals(0, toggles) }
    }

    @Test fun slidingTurnsBothWaysAndOnTaps() {
        val page = slide(false)
        page.performTouchInput { swipeLeft() }
        page.performTouchInput { swipeRight() }
        page.performTouchInput { click(centerRight - Offset(5f, 0f)) }
        compose.mainClock.advanceTimeBy(1000)
        compose.runOnIdle { assertEquals(listOf(after, before, after), turns) }
    }

    @Test fun aSecondFingerNeverTurns() {
        val page = slide(false)
        page.performTouchInput {
            down(0, center); moveBy(0, Offset(-120f, 0f))
            down(1, center + Offset(20f, 40f)); moveBy(0, Offset(-60f, 0f))
            up(1); up(0)
        }
        compose.runOnIdle { assertEquals(emptyList<Place>(), turns) }
    }
}
