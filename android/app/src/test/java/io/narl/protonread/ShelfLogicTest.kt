package io.narl.protonread

import io.narl.protonread.ui.showsSpreads
import io.narl.protonread.ui.sliderPage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ShelfLogicTest {
    private fun title(name: String, started: Boolean, updated: Long = 0, added: Long = 0, source: String = LOCAL) =
        Title("$source:$name", name, source, if (source == LOCAL) "On this device" else "Manga", "", started,
            updated, added, if (started) "Ch. 1 · 1 / 5" else "", if (started) 10 else 0)

    @Test fun shelvesLeadWithTheMostRecentBook() {
        val shelves = shelvesOf(listOf(
            title("Old", true, updated = 10),
            title("New", true, updated = 20),
            title("Fresh", false, added = 5),
            title("Older import", false, added = 1),
        ))
        assertEquals("New", shelves.hero?.name)
        assertEquals(listOf("Old"), shelves.reading.map { it.name })
        assertEquals(listOf("Fresh", "Older import"), shelves.recent.map { it.name })
    }

    @Test fun emptyHistoryLeadsWithRecentAdditions() {
        val shelves = shelvesOf(listOf(title("A", false, added = 1)))
        assertNull(shelves.hero)
        assertTrue(shelves.reading.isEmpty())
        assertEquals(1, shelves.recent.size)
    }

    @Test fun filtersCombineSearchProgressAndSource() {
        val all = listOf(
            title("Glass Harbor", true, updated = 3),
            title("Glass Garden", false, source = "s1"),
            title("Paper Moon", false),
        )
        assertEquals(listOf("Glass Garden", "Glass Harbor"),
            filterTitles(all, "glass", Progress.All, "", Sort.Name).map { it.name })
        assertEquals(listOf("Glass Harbor"), filterTitles(all, "", Progress.Reading, "", Sort.Recent).map { it.name })
        assertEquals(listOf("Glass Garden"), filterTitles(all, "manga", Progress.All, "", Sort.Name).map { it.name })
        assertEquals(listOf("Paper Moon"), filterTitles(all, "", Progress.Unread, LOCAL, Sort.Name).map { it.name })
    }

    @Test fun spreadsOnlyOnWideLandscapeInAuto() {
        assertTrue(showsSpreads(Spread.Auto, landscape = true, widthDp = 800))
        assertFalse(showsSpreads(Spread.Auto, landscape = true, widthDp = 500))
        assertFalse(showsSpreads(Spread.Auto, landscape = false, widthDp = 900))
        assertTrue(showsSpreads(Spread.Double, landscape = false, widthDp = 360))
        assertFalse(showsSpreads(Spread.Single, landscape = true, widthDp = 1200))
    }

    @Test fun sliderValuesRoundIntoTheRelease() {
        assertEquals(0, sliderPage(-1f, 10))
        assertEquals(4, sliderPage(3.6f, 10))
        assertEquals(9, sliderPage(42f, 10))
        assertEquals(0, sliderPage(0f, 1))
    }

    @Test fun samplingKeepsPagesUnderTheLimit() {
        assertEquals(1, sampleFor(1000, 1500, 3072))
        assertEquals(2, sampleFor(4000, 6000, 3072))
        assertEquals(4, sampleFor(4000, 12000, 3072))
    }
}
