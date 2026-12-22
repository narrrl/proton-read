package io.narl.protonread

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ApplicationProvider
import io.narl.protonread.ui.LibraryScreen
import io.narl.protonread.ui.ShelfScreen
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** What a fresh install shows. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = android.app.Application::class)
class EmptyScreensTest {
    @get:Rule val compose = createComposeRule()
    private val model = ShelfModel(ApplicationProvider.getApplicationContext()).apply { loaded = true }

    @Test fun anEmptyShelfOffersTheFirstSteps() {
        compose.setContent { ShelfScreen(model) {} }
        compose.onNodeWithText("Open your first volume").assertIsDisplayed()
    }

    @Test fun anEmptyLibrarySaysSo() {
        compose.setContent { LibraryScreen(model) }
        compose.onNodeWithText("Your library is empty").assertIsDisplayed()
    }

    @Test fun aSearchWithoutResultsOffersToClearIt() {
        model.query = "nothing"
        compose.setContent { LibraryScreen(model) }
        compose.onNodeWithText("Clear filters").assertIsDisplayed()
    }
}
