package io.narl.protonread.ui

import androidx.compose.animation.AnimatedVisibilityScope
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionScope
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.narl.protonread.R
import io.narl.protonread.ShelfModel
import io.narl.protonread.Title
import io.narl.protonread.ui.theme.CoverShape
import io.narl.protonread.ui.theme.InterDisplay
import io.narl.protonread.ui.theme.LocalBrand

/** The open-book mark of the launcher icon, without its plate. */
@Composable
internal fun BrandMark(size: Dp, modifier: Modifier = Modifier, alpha: Float = 1f) {
    Image(painterResource(R.drawable.ic_read_mark), contentDescription = null, modifier = modifier.size(size), alpha = alpha)
}

/** A page heading under the status bar, with actions at the end. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PageBar(
    title: String,
    brand: Boolean = false,
    navigation: @Composable () -> Unit = {},
    actions: @Composable RowScope.() -> Unit = {},
) {
    TopAppBar(
        title = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (brand) BrandMark(30.dp, Modifier.padding(end = 12.dp))
                Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        },
        navigationIcon = navigation,
        actions = actions,
        colors = TopAppBarDefaults.topAppBarColors(
            containerColor = MaterialTheme.colorScheme.background,
            scrolledContainerColor = MaterialTheme.colorScheme.surfaceContainer,
        ),
    )
}

@Composable
internal fun SectionHeading(text: String, modifier: Modifier = Modifier, trailing: @Composable () -> Unit = {}) {
    Row(modifier.fillMaxWidth().padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(text, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
        trailing()
    }
}

@Composable
internal fun EmptyState(
    title: String,
    body: String,
    modifier: Modifier = Modifier,
    actions: @Composable ColumnScope.() -> Unit = {},
) {
    Column(
        modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 32.dp, vertical = 48.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        BrandMark(64.dp, Modifier.padding(bottom = 18.dp), alpha = 0.5f)
        Text(title, style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
        Text(
            body, Modifier.padding(top = 6.dp, bottom = 20.dp),
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center,
        )
        actions()
    }
}

/** The shared-element scopes for the cover-to-details transition, when one is running. */
@OptIn(ExperimentalSharedTransitionApi::class)
internal val LocalSharedTransition = staticCompositionLocalOf<SharedTransitionScope?> { null }
internal val LocalScreenVisibility = staticCompositionLocalOf<AnimatedVisibilityScope?> { null }

@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
internal fun Modifier.sharedCover(key: String): Modifier {
    val transition = LocalSharedTransition.current ?: return this
    val visibility = LocalScreenVisibility.current ?: return this
    return with(transition) {
        this@sharedCover.sharedBounds(rememberSharedContentState("cover/$key"), visibility)
    }
}

/** A cover loaded through the model's cache, fitted intact into a 2:3 slot. */
@Composable
internal fun Cover(
    model: ShelfModel,
    title: Title,
    modifier: Modifier = Modifier,
    ribbon: Boolean = title.started,
) {
    val image by produceState<ImageBitmap?>(null, title.key, model.revision) { value = model.cover(title) }
    CoverArt(title.name, image, modifier, ribbon)
}

@Composable
internal fun CoverArt(name: String, image: ImageBitmap?, modifier: Modifier = Modifier, ribbon: Boolean = false) {
    Box(modifier.aspectRatio(2f / 3).clearAndSetSemantics { }, contentAlignment = Alignment.BottomCenter) {
        if (image != null) {
            // Bottom aligned, uncropped: a wide cover sits on the shelf like a book.
            Image(
                image, null,
                Modifier.fillMaxSize().clip(CoverShape),
                contentScale = ContentScale.Fit,
                alignment = Alignment.BottomCenter,
            )
        } else Spine(name, Modifier.fillMaxSize())
        if (ribbon) Ribbon(Modifier.align(Alignment.TopEnd).padding(end = 12.dp))
    }
}

/** A typographic cloth binding for a title without artwork. */
@Composable
private fun Spine(name: String, modifier: Modifier) {
    val scheme = MaterialTheme.colorScheme
    val hue = remember(name) { (name.hashCode() and 0x7fffffff) % 5 }
    val cloth = listOf(scheme.primaryContainer, scheme.surfaceContainerHigh, scheme.surfaceBright,
        scheme.surfaceContainer, scheme.primaryContainer.copy(alpha = 0.7f))[hue]
    Box(
        modifier.clip(CoverShape).background(cloth),
    ) {
        Box(Modifier.fillMaxHeight().width(10.dp).background(Color.Black.copy(alpha = 0.18f)))
        Column(Modifier.fillMaxSize().padding(start = 20.dp, end = 12.dp, top = 16.dp, bottom = 16.dp)) {
            Text(
                name, style = MaterialTheme.typography.titleLarge, fontFamily = InterDisplay,
                fontWeight = FontWeight.Bold, maxLines = 4, overflow = TextOverflow.Ellipsis,
                color = scheme.onSurface,
            )
            Spacer(Modifier.weight(1f))
            Box(Modifier.width(28.dp).height(2.dp).background(LocalBrand.current.highlight))
        }
    }
}

/** The copper ribbon tucked into the current cover. */
@Composable
internal fun Ribbon(modifier: Modifier = Modifier, height: Dp = 34.dp) {
    val copper = LocalBrand.current.highlight
    Box(
        modifier.size(14.dp, height).background(
            Brush.verticalGradient(listOf(copper.copy(alpha = 0.9f), copper)),
            RoundedCornerShape(bottomStart = 2.dp, bottomEnd = 2.dp),
        ),
    )
}

/** A thin reading-progress line in copper. */
@Composable
internal fun ProgressLine(percent: Int, modifier: Modifier = Modifier) {
    LinearProgressIndicator(
        progress = { percent / 100f },
        modifier = modifier.fillMaxWidth().height(3.dp).clip(RoundedCornerShape(2.dp)),
        color = LocalBrand.current.highlight,
        trackColor = MaterialTheme.colorScheme.surfaceContainerHigh,
        drawStopIndicator = {},
        gapSize = 0.dp,
    )
}

/** Placeholder tiles while the shelf loads. */
@Composable
internal fun SkeletonTile(modifier: Modifier = Modifier) {
    Column(modifier) {
        Box(Modifier.fillMaxWidth().aspectRatio(2f / 3).clip(CoverShape)
            .background(MaterialTheme.colorScheme.surfaceContainer))
        Box(Modifier.padding(top = 10.dp).fillMaxWidth(0.8f).height(12.dp).clip(RoundedCornerShape(4.dp))
            .background(MaterialTheme.colorScheme.surfaceContainer))
        Box(Modifier.padding(top = 6.dp).fillMaxWidth(0.5f).height(10.dp).clip(RoundedCornerShape(4.dp))
            .background(MaterialTheme.colorScheme.surfaceContainer))
    }
}
