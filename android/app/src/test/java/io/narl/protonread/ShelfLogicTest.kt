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

    @Test fun pagesAreDecodedForTheScreenAndNeverEnlarged() {
        assertEquals(1080 to 1620, fitted(2000, 3000, 1080, 2400))
        assertEquals(720 to 1080, fitted(2000, 3000, 2400, 1080))
        assertEquals(600 to 900, fitted(600, 900, 1080, 2400))
        // A PDF has no pixels of its own, so it always fills the box.
        assertEquals(1080 to 1620, fitted(200, 300, 1080, 2400, enlarge = true))
        // A very tall strip gives up width rather than memory.
        val (w, h) = fitted(1600, 40000, 1440, Int.MAX_VALUE)
        assertTrue(w.toLong() * h * 4 <= 49L * 1024 * 1024)
        assertEquals(25.0, h.toDouble() / w, 0.1)
    }

    @Test fun finishedSeriesLeaveTheShelfAndKeepTheirFilter() {
        val all = listOf(
            title("Done", true, updated = 30).copy(finished = true),
            title("Marked", false, added = 9, source = "s1").copy(finished = true, saved = 2),
            title("Open", true, updated = 20),
            title("New", false, added = 1, source = "s1"),
        )
        val shelves = shelvesOf(all)
        assertEquals("Open", shelves.hero?.name)
        assertTrue(shelves.reading.isEmpty())
        assertEquals(listOf("New"), shelves.recent.map { it.name })
        fun names(p: Progress) = filterTitles(all, "", p, "", Sort.Name).map { it.name }
        assertEquals(listOf("Done", "Marked"), names(Progress.Finished))
        assertEquals(listOf("Open"), names(Progress.Reading))
        assertEquals(listOf("New"), names(Progress.Unread))
        // Imported files are always here; Drive series once something is saved.
        assertEquals(listOf("Done", "Marked", "Open"), names(Progress.Offline))
        assertEquals("Finished", all[0].caption)
    }

    @Test fun sizesReadLikeStorageSettings() {
        assertEquals("0 MB", sizeLabel(0))
        assertEquals("1 KB", sizeLabel(12))
        assertEquals("48 MB", sizeLabel(48_900_000))
    }
}
