package io.narl.protonread

import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.v2.createComposeRule
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import io.narl.protonread.ui.Field

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class SignInFieldTest {
    @get:Rule val compose = createComposeRule()

    @Test fun passwordIsMaskedAndPreservedExactly() {
        val password = mutableStateOf("")
        compose.setContent {
            Field("Password", password.value, true) { password.value = it }
        }
        val field = compose.onNode(hasSetTextAction())
        val passwordField = SemanticsMatcher.keyIsDefined(SemanticsProperties.Password)
        val example = "  Aa!+12 b  "
        field.assert(passwordField).performTextInput(example)
        fun displayed() = field.fetchSemanticsNode().config[SemanticsProperties.EditableText].text
        assertEquals("•".repeat(example.length), displayed())
        compose.onNodeWithText("Show").performClick()
        field.assert(passwordField)
        assertEquals(example, displayed())
        compose.onNodeWithText("Hide").performClick()
        field.assert(passwordField)
        assertEquals("•".repeat(example.length), displayed())
        compose.runOnIdle { assertEquals(example, password.value) }
    }
}
