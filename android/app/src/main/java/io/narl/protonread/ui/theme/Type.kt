package io.narl.protonread.ui.theme

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.narl.protonread.R

// Declared before the ramp: top-level properties initialise in file order.
internal val Inter = FontFamily(
    Font(R.font.inter_regular, FontWeight.Normal),
    Font(R.font.inter_semibold, FontWeight.SemiBold),
)
internal val InterDisplay = FontFamily(Font(R.font.inter_display_bold, FontWeight.Bold))

/** Proton Stream's ramp: 34 / 26 / 20 / 18 / 17 / 15 / 14 / 13 / 12 / 11. */
internal val ReadTypography = Typography(
    displayLarge = role(34f, FontWeight.Bold, InterDisplay, 1.1f),
    displayMedium = role(26f, FontWeight.Bold, InterDisplay, 1.15f),
    displaySmall = role(20f, FontWeight.SemiBold),
    headlineLarge = role(26f, FontWeight.Bold, InterDisplay, 1.15f),
    headlineMedium = role(26f, FontWeight.SemiBold),
    headlineSmall = role(18f, FontWeight.SemiBold),
    titleLarge = role(20f, FontWeight.SemiBold),
    titleMedium = role(17f, FontWeight.Medium),
    titleSmall = role(15f, FontWeight.Medium),
    bodyLarge = role(14f, FontWeight.Normal),
    bodyMedium = role(13f, FontWeight.Normal),
    bodySmall = role(12f, FontWeight.Normal),
    labelLarge = role(13f, FontWeight.Medium),
    labelMedium = role(12f, FontWeight.Medium),
    labelSmall = role(11f, FontWeight.Medium),
)

private fun role(size: Float, weight: FontWeight, family: FontFamily = Inter, leading: Float = 1.35f) =
    TextStyle(fontSize = size.sp, lineHeight = (size * leading).sp, fontWeight = weight, fontFamily = family)

/** The suite's radii: tiles 12, chips 6, small controls 8, sheets 16. */
internal val ReadShapes = Shapes(
    extraSmall = RoundedCornerShape(6.dp),
    small = RoundedCornerShape(8.dp),
    medium = RoundedCornerShape(12.dp),
    large = RoundedCornerShape(16.dp),
    extraLarge = RoundedCornerShape(16.dp),
)

/** Covers: a book's corners are only slightly rounded. */
internal val CoverShape = RoundedCornerShape(6.dp)

internal val Pill = RoundedCornerShape(percent = 50)

/** `pstr_core::appearance::SCRIM_STOPS`: an eased fade with no visible start or end. */
private val SCRIM_STOPS = floatArrayOf(1f, 0.957f, 0.844f, 0.684f, 0.5f, 0.316f, 0.156f, 0.043f, 0f)

/** A fade in [color] down the box, opaque at the top when [solidAtTop]. */
internal fun verticalScrim(color: Color, solidAtTop: Boolean): Brush {
    val last = SCRIM_STOPS.size - 1
    return Brush.verticalGradient(*Array(SCRIM_STOPS.size) { i ->
        val opacity = SCRIM_STOPS[if (solidAtTop) i else last - i]
        i.toFloat() / last to color.copy(alpha = color.alpha * opacity)
    })
}
