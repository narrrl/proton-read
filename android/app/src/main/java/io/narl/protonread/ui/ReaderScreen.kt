package io.narl.protonread.ui

import android.app.Activity
import android.content.res.Configuration
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearOutSlowInEasing
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.FormatListBulleted
import androidx.compose.material.icons.filled.Bookmark
import androidx.compose.material.icons.filled.BookmarkBorder
import androidx.compose.material.icons.filled.GridView
import androidx.compose.material.icons.filled.SwapHoriz
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import io.narl.protonread.Gate
import io.narl.protonread.Paper
import io.narl.protonread.Settings
import io.narl.protonread.ShelfModel
import io.narl.protonread.Spread
import io.narl.protonread.Turn
import io.narl.protonread.VisiblePage
import io.narl.protonread.sizeLabel
import io.narl.protonread.ui.theme.CoverShape
import io.narl.protonread.ui.theme.LocalBrand
import io.narl.protonread.ui.theme.Pill
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.ReceiveChannel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import uniffi.read_bridge.Book
import uniffi.read_bridge.Place

/** Two pages side by side: a wide window in landscape, or whenever the reader asks. */
internal fun showsSpreads(spread: Spread, landscape: Boolean, widthDp: Int) = when (spread) {
    Spread.Single -> false
    Spread.Double -> true
    Spread.Auto -> landscape && widthDp >= 600
}

/** The slider position for a page. Mirrored in right-to-left so the start sits on the right. */
internal fun sliderPage(value: Float, count: Int): Int = value.roundToInt().coerceIn(0, (count - 1).coerceAtLeast(0))

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ReaderScreen(model: ShelfModel, settings: Settings) {
    val book = rememberLast(model.book) ?: return
    val page = model.page
    var chrome by rememberSaveable { mutableStateOf(true) }
    var contents by remember { mutableStateOf(false) }
    var display by remember { mutableStateOf(false) }
    val paper = Color(settings.paper.argb)
    val ink = if (settings.paper.dark) Color(0xFFF4F2FA) else Color(0xFF1B1340)
    val view = LocalView.current
    // Controls hidden means the page owns the whole screen, system bars too.
    DisposableEffect(chrome, view) {
        val window = (view.context as? Activity)?.window
        val controller = window?.let { WindowCompat.getInsetsController(it, view) }
        controller?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        if (chrome) controller?.show(WindowInsetsCompat.Type.systemBars())
        else controller?.hide(WindowInsetsCompat.Type.systemBars())
        onDispose { controller?.show(WindowInsetsCompat.Type.systemBars()) }
    }
    DisposableEffect(settings.keepAwake, view) {
        view.keepScreenOn = settings.keepAwake
        onDispose { view.keepScreenOn = false }
    }
    val config = LocalConfiguration.current
    val double = showsSpreads(settings.spread, config.orientation == Configuration.ORIENTATION_LANDSCAPE, config.screenWidthDp)
    LaunchedEffect(double) { model.setSpreads(double) }
    var pages by remember { mutableStateOf(false) }
    val haptics = LocalHapticFeedback.current
    val slides = settings.turn == Turn.Slide && !reducedMotion()
    val strip = model.strip
    val stripState = remember(page?.place?.release, strip) {
        LazyListState(page?.frame?.index?.toInt() ?: 0)
    }
    val scope = rememberCoroutineScope()
    fun jump(place: Place) {
        val current = page
        if (strip && current != null && place.release == current.place.release) {
            scope.launch { stripState.scrollToItem(place.page.toInt()) }
        } else model.show(place, jump = true)
    }

    Box(Modifier.fillMaxSize().background(paper).onSizeChanged(model::setViewport)) {
        val gate = model.gate
        when {
            gate != null -> PdfGate(model, gate, Modifier.align(Alignment.Center))
            page == null -> Column(Modifier.align(Alignment.Center), horizontalAlignment = Alignment.CenterHorizontally) {
                CircularProgressIndicator(color = ink.copy(alpha = 0.6f))
                // The first page of a Drive file waits for its directory and a block or two.
                if (model.remoteId != null) Text("Opening from Drive…", Modifier.padding(top = 16.dp),
                    color = ink.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyMedium)
            }
            strip -> StripView(model, page, settings, stripState) { chrome = !chrome }
            else -> {
                val next = model.nextPlace
                val sameFile = next?.release == page.place.release
                ZoomPage(
                    page, book.rtl, Modifier.fillMaxSize(), { chrome = !chrome },
                    { target -> model.turn(target == next) },
                    companion = model.companion, next = next, previous = model.previousPlace,
                    tapZones = settings.tapZones,
                    onEnd = { haptics.performHapticFeedback(HapticFeedbackType.LongPress); model.turn(true) },
                    slide = slides, crossesFile = !sameFile,
                    forwardPage = model.forwardPage, backwardPage = model.backwardPage,
                    loading = model.loading, fade = model.crossfade, turns = model.turns,
                    sharper = model::sharper,
                )
            }
        }
        if (model.loading && page != null) CircularProgressIndicator(
            Modifier.align(Alignment.BottomEnd).navigationBarsPadding().padding(20.dp).size(22.dp),
            color = ink.copy(alpha = 0.7f), strokeWidth = 2.dp,
        )
        model.ending?.let { card ->
            EndOfFile(card.label, card.next != null, page?.frame?.releaseLabel.orEmpty(),
                Modifier.align(Alignment.Center),
                onContinue = { model.turn(true) },
                onStay = { model.ending = null },
                onLeave = model::closeReader)
        }
        AnimatedVisibility(chrome, Modifier.align(Alignment.TopCenter),
            enter = fadeIn() + slideInVertically { -it / 2 }, exit = fadeOut() + slideOutVertically { -it / 2 }) {
            TopChrome(model, book, page)
        }
        if (page != null) AnimatedVisibility(chrome, Modifier.align(Alignment.BottomCenter),
            enter = fadeIn() + slideInVertically { it / 2 }, exit = fadeOut() + slideOutVertically { it / 2 }) {
            BottomChrome(book, page, strip, stripState, ::jump,
                thumb = model::thumb, free = model.previewsAreFree(page.place.release),
                onContents = { model.refreshBook(); contents = true }, onPages = { pages = true }, onDisplay = { display = true })
        }
    }

    if (contents) ModalBottomSheet({ contents = false }) {
        var tab by remember { mutableStateOf(defaultContents(book, model.remoteId != null)) }
        ContentsTabs(book, model.marks.size, tab, Modifier.padding(horizontal = 16.dp)) { tab = it }
        LazyColumn(Modifier.fillMaxWidth().padding(top = 8.dp)) {
            contentRows(tab, book, model.marks, model) { contents = false; jump(it.place) }
        }
    }
    if (pages && page != null) ModalBottomSheet({ pages = false }) {
        PageGrid(model, page) { pages = false; jump(it) }
    }
    if (display) ModalBottomSheet({ display = false }) {
        DisplaySheet(model, book, settings)
    }
}

@Composable
private fun chromeColor() = MaterialTheme.colorScheme.surface.copy(alpha = 0.94f)

@Composable
private fun TopChrome(model: ShelfModel, book: Book, page: VisiblePage?) {
    val marked = page != null && model.marks.any { m -> m.place == page.place || m.place == model.companion?.place }
    Surface(color = chromeColor(), modifier = Modifier.fillMaxWidth()) {
        Row(Modifier.statusBarsPadding().padding(horizontal = 4.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically) {
            IconButton(model::back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back to contents") }
            Column(Modifier.weight(1f)) {
                Text(model.match?.title ?: book.series, style = MaterialTheme.typography.titleSmall,
                    maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (page != null) Text(
                    listOf(page.frame.releaseLabel, page.frame.label).filter { it.isNotEmpty() }.joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            IconButton(model::toggleDirection, enabled = page != null) {
                Icon(Icons.Default.SwapHoriz, if (book.rtl) "Reading right to left. Switch to left to right"
                    else "Reading left to right. Switch to right to left")
            }
            IconButton(model::bookmark, enabled = page != null) {
                if (marked) Icon(Icons.Default.Bookmark, "Remove bookmark", tint = LocalBrand.current.highlight)
                else Icon(Icons.Default.BookmarkBorder, "Bookmark this page")
            }
        }
    }
}

@Composable
private fun BottomChrome(
    book: Book,
    page: VisiblePage,
    strip: Boolean,
    stripState: LazyListState,
    jump: (Place) -> Unit,
    thumb: suspend (Place, Boolean) -> ImageBitmap?,
    free: Boolean,
    onContents: () -> Unit,
    onPages: () -> Unit,
    onDisplay: () -> Unit,
) {
    val count = page.frame.count.toInt()
    val index = if (strip) stripState.firstVisibleItemIndex.coerceAtMost(count - 1) else page.frame.index.toInt()
    var preview by remember(page.place) { mutableStateOf<Float?>(null) }
    val shown = preview?.let { sliderPage(it, count) } ?: index
    Column {
    if (preview != null) SliderPreview(Place(page.place.release, shown.toUInt()), thumb, free)
    Surface(color = chromeColor(), modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.navigationBarsPadding().padding(horizontal = 12.dp, vertical = 6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onContents) { Icon(Icons.AutoMirrored.Filled.FormatListBulleted, "Contents") }
                IconButton(onPages) { Icon(Icons.Default.GridView, "All pages") }
                Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("Page ${shown + 1} of $count", style = MaterialTheme.typography.labelLarge)
                    if (preview != null) Text("Release to jump", style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Spacer(Modifier.width(48.dp))
                IconButton(onDisplay) { Icon(Icons.Default.Tune, "Display settings") }
            }
            if (count > 1) CompositionLocalProvider(
                LocalLayoutDirection provides if (book.rtl) LayoutDirection.Rtl else LayoutDirection.Ltr,
            ) {
                Slider(
                    value = preview ?: index.toFloat(),
                    onValueChange = { preview = it },
                    onValueChangeFinished = {
                        preview?.let { value ->
                            val target = sliderPage(value, count)
                            if (target != index) jump(Place(page.place.release, target.toUInt()))
                        }
                        preview = null
                    },
                    valueRange = 0f..(count - 1).toFloat(),
                    colors = SliderDefaults.colors(
                        thumbColor = LocalBrand.current.highlight,
                        activeTrackColor = LocalBrand.current.highlight,
                        inactiveTrackColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                        activeTickColor = Color.Transparent,
                        inactiveTickColor = Color.Transparent,
                    ),
                    modifier = Modifier.semantics { contentDescription = "Page navigator" },
                )
            }
        }
    }
    }
}

/** The page under the slider's thumb. */
@Composable
private fun SliderPreview(place: Place, thumb: suspend (Place, Boolean) -> ImageBitmap?, free: Boolean) {
    var image by remember { mutableStateOf<ImageBitmap?>(null) }
    LaunchedEffect(place) {
        val known = thumb(place, false)
        image = known
        if (known == null) {
            // From Drive, wait for the finger to rest: each preview downloads a page.
            delay(if (free) 40 else 350)
            image = thumb(place, true)
        }
    }
    Box(Modifier.fillMaxWidth().padding(bottom = 10.dp), contentAlignment = Alignment.Center) {
        Surface(shape = CoverShape, color = MaterialTheme.colorScheme.surfaceContainerHigh, shadowElevation = 6.dp) {
            Box(Modifier.size(112.dp, 168.dp), contentAlignment = Alignment.Center) {
                val shown = image
                if (shown != null) Image(shown, null, Modifier.fillMaxSize())
                else Text("${place.page + 1u}", style = MaterialTheme.typography.headlineMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

/** Every page of the open file. Drive pages not here yet stay numbers until asked for. */
@Composable
private fun PageGrid(model: ShelfModel, page: VisiblePage, pick: (Place) -> Unit) {
    val release = page.place.release
    val free = model.previewsAreFree(release)
    var load by remember { mutableStateOf(free) }
    val state = rememberLazyGridState((page.place.page.toInt() - 6).coerceAtLeast(0))
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(page.frame.releaseLabel, Modifier.weight(1f), style = MaterialTheme.typography.titleLarge,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (!load) TextButton({ load = true }) { Text("Load previews") }
    }
    if (!free) Text("Previews of pages you have not read download them from Drive.",
        Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant)
    LazyVerticalGrid(
        GridCells.Adaptive(88.dp), Modifier.fillMaxWidth().padding(top = 12.dp), state,
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 32.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(page.frame.count.toInt(), key = { it }) { i ->
            val place = Place(release, i.toUInt())
            val image by produceState<ImageBitmap?>(null, place, load) { value = model.thumb(place, load) }
            val marked = model.marks.any { it.place == place }
            val current = place == page.place || place == model.companion?.place
            Box(
                Modifier.aspectRatio(2f / 3).clip(CoverShape)
                    .background(MaterialTheme.colorScheme.surfaceContainerHighest)
                    .then(if (current) Modifier.border(2.dp, LocalBrand.current.highlight, CoverShape) else Modifier)
                    .clickable(onClickLabel = "Open page ${i + 1}") { pick(place) },
                contentAlignment = Alignment.Center,
            ) {
                val shown = image
                if (shown != null) Image(shown, null, Modifier.fillMaxSize())
                if (marked) Ribbon(Modifier.align(Alignment.TopEnd).padding(end = 8.dp), height = 22.dp)
                Text(
                    "${i + 1}",
                    if (shown == null) Modifier else Modifier.align(Alignment.BottomCenter).padding(4.dp)
                        .background(Color.Black.copy(alpha = 0.6f), Pill).padding(horizontal = 8.dp),
                    style = if (shown == null) MaterialTheme.typography.titleMedium else MaterialTheme.typography.labelSmall,
                    color = if (shown == null) MaterialTheme.colorScheme.onSurfaceVariant else Color.White,
                )
            }
        }
    }
}

/** A PDF in Drive opens from a complete copy: say so, and how large it is. */
@Composable
private fun PdfGate(model: ShelfModel, gate: Gate, modifier: Modifier) {
    val release = gate.place.release
    val row = model.download(release.toInt())
    val waiting = row?.state == "queued" || row?.state == "running"
    Surface(modifier.padding(24.dp).widthIn(max = 380.dp), shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainerHigh, tonalElevation = 6.dp) {
        Column(Modifier.padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(model.book?.volumes?.getOrNull(release.toInt())?.label.orEmpty(),
                style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
            Text(
                when {
                    row?.state == "failed" -> row.error
                    row?.state == "running" -> "${sizeLabel(row.done.toLong())} of ${sizeLabel(row.size.toLong())}"
                    waiting -> if (model.prefs.state.value.wifiOnly) "Waiting for Wi-Fi" else "Waiting"
                    else -> "A PDF is downloaded once, then opens from this device."
                },
                Modifier.padding(top = 8.dp, bottom = 16.dp), textAlign = TextAlign.Center,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (waiting && row != null) {
                LinearProgressIndicator(
                    progress = { if (row.size > 0u) row.done.toFloat() / row.size.toFloat() else 0f },
                    modifier = Modifier.fillMaxWidth().padding(bottom = 16.dp),
                )
                if (row.state == "queued" && model.prefs.state.value.wifiOnly)
                    FilledTonalButton({ model.setWifiOnly(false) }, Modifier.fillMaxWidth(), shape = Pill) { Text("Use mobile data") }
            } else Button({ model.save(model.remoteId.orEmpty(), listOf(release)) }, Modifier.fillMaxWidth(), shape = Pill) {
                Text("Download and open")
            }
            TextButton({ if (model.page == null) model.closeReader() else model.gate = null }) { Text("Not now") }
        }
    }
}

@Composable
private fun reducedMotion(): Boolean {
    val resolver = LocalContext.current.contentResolver
    return remember { android.provider.Settings.Global.getFloat(resolver,
        android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
}

@Composable
private fun EndOfFile(
    nextLabel: String, hasNext: Boolean, current: String, modifier: Modifier,
    onContinue: () -> Unit, onStay: () -> Unit, onLeave: () -> Unit,
) {
    Surface(modifier.padding(24.dp).widthIn(max = 380.dp), shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainerHigh, tonalElevation = 6.dp, shadowElevation = 8.dp) {
        Column(Modifier.padding(24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Ribbon(height = 28.dp)
            Text(if (current.isEmpty()) "End of file" else "End of $current",
                style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center,
                modifier = Modifier.padding(top = 12.dp))
            Text(
                if (hasNext) "Next: ${nextLabel.ifEmpty { "the following file" }}" else "You are all caught up.",
                color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center,
                modifier = Modifier.padding(top = 4.dp, bottom = 16.dp),
            )
            if (hasNext) Button(onContinue, Modifier.fillMaxWidth(), shape = Pill) { Text("Continue reading") }
            OutlinedButton(onLeave, Modifier.fillMaxWidth(), shape = Pill) { Text("Back to contents") }
            TextButton(onStay) { Text("Stay on this page") }
        }
    }
}

@Composable
private fun DisplaySheet(model: ShelfModel, book: Book, settings: Settings) {
    Column(Modifier.padding(start = 20.dp, end = 20.dp, bottom = 32.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Text("Display", style = MaterialTheme.typography.titleLarge)
        Text("Direction", style = MaterialTheme.typography.labelLarge)
        Choice(listOf("Left to right", "Right to left"), if (book.rtl) 1 else 0) {
            if ((it == 1) != book.rtl) model.toggleDirection()
        }
        Text("Layout", style = MaterialTheme.typography.labelLarge)
        Choice(listOf("Pages", "Long strip"), if (model.strip) 1 else 0) { model.setStripMode(it == 1) }
        if (!model.strip) {
            Text("Pages at a time", style = MaterialTheme.typography.labelLarge)
            Choice(Spread.entries.map { it.label }, settings.spread.ordinal) { i ->
                model.prefs.update { it.copy(spread = Spread.entries[i]) }
            }
        }
        if (!model.strip) {
            Text("Page turn", style = MaterialTheme.typography.labelLarge)
            Choice(Turn.entries.map { it.label }, settings.turn.ordinal) { i ->
                model.prefs.update { it.copy(turn = Turn.entries[i]) }
            }
        }
        Text("Background", style = MaterialTheme.typography.labelLarge)
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Paper.entries.forEach { p ->
                FilterChip(settings.paper == p, { model.prefs.update { it.copy(paper = p) } }, { Text(p.label) },
                    leadingIcon = { Box(Modifier.size(14.dp).background(Color(p.argb), Pill)) })
            }
        }
    }
}

@Composable
internal fun Choice(options: List<String>, selected: Int, pick: (Int) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        options.forEachIndexed { i, label ->
            SegmentedButton(selected == i, { pick(i) }, SegmentedButtonDefaults.itemShape(i, options.size)) {
                Text(label, maxLines = 1)
            }
        }
    }
}

/** Pages of one file stacked full width, read downward. Pinch or double-tap to zoom. */
@Composable
private fun StripView(model: ShelfModel, page: VisiblePage, settings: Settings, state: LazyListState, toggle: () -> Unit) {
    val release = page.place.release
    val count = page.frame.count.toInt()
    // Pages not loaded yet take the shape of the last one seen, so nothing jumps.
    var ratio by remember(release) { mutableFloatStateOf(page.image.width.toFloat() / page.image.height) }
    val ratios = remember(release) { mutableStateMapOf<Int, Float>() }
    BoxWithConstraints(Modifier.fillMaxSize().clipToBounds()) {
        val width = constraints.maxWidth
        var zoom by remember(width) { mutableFloatStateOf(1f) }
        var pan by remember(width) { mutableFloatStateOf(0f) }
        fun scaleTo(target: Float, focus: Float, moved: Float = 0f) {
            val next = target.coerceIn(1f, 3f)
            val delta = focus - width / 2f
            val limit = width * (next - 1) / 2
            pan = (delta + (pan - delta) * (next / zoom) + moved).coerceIn(-limit, limit)
            zoom = next
        }
        // The parent sees every touch first and takes only what the list has no
        // use for: pinches, sideways drags while zoomed, and taps.
        Box(Modifier.fillMaxSize()
            .pointerInput(width) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                    do {
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        if (event.changes.count { it.pressed } > 1) {
                            scaleTo(zoom * event.calculateZoom(), event.calculateCentroid().x, event.calculatePan().x)
                            event.changes.forEach { it.consume() }
                        } else if (zoom > 1f) scaleTo(zoom, width / 2f, event.calculatePan().x)
                    } while (event.changes.any { it.pressed })
                }
            }
            .pointerInput(width) {
                detectTapGestures(onDoubleTap = { scaleTo(if (zoom > 1f) 1f else 2f, it.x) }) { toggle() }
            }
        ) { LazyColumn(
            state = state,
            verticalArrangement = Arrangement.spacedBy(settings.stripGap.dp),
            modifier = Modifier.fillMaxWidth()
                // Zoomed in, the list is shorter so its scaled height still fills the screen.
                .height(this@BoxWithConstraints.maxHeight / zoom)
                .graphicsLayer {
                    transformOrigin = TransformOrigin(0.5f, 0f)
                    scaleX = zoom; scaleY = zoom; translationX = pan
                },
        ) {
            items(count, key = { it }) { i ->
                val place = Place(release, i.toUInt())
                val image by produceState<ImageBitmap?>(null, place, width) {
                    value = model.stripImage(place, width)?.also {
                        ratio = it.width.toFloat() / it.height
                        ratios[i] = ratio
                    }
                }
                val loaded = image
                Box(Modifier.fillMaxWidth().aspectRatio(ratios[i] ?: ratio), contentAlignment = Alignment.Center) {
                    if (loaded != null) Image(loaded, "Page ${i + 1}", Modifier.fillMaxSize(), contentScale = ContentScale.FillWidth)
                    else CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                }
            }
            item {
                Box(Modifier.fillMaxWidth().padding(vertical = 48.dp).navigationBarsPadding(), contentAlignment = Alignment.Center) {
                    Button({ model.stripEnd(release, count.toUInt()) }, shape = Pill) { Text("Finish ${page.frame.releaseLabel}") }
                }
            }
        }
        }
    }
    LaunchedEffect(state, release) {
        snapshotFlow { state.firstVisibleItemIndex }.distinctUntilChanged().collect { i ->
            if (i < count) model.track(Place(release, i.toUInt()))
        }
    }
}

/** Two pages next to each other, or one, drawn intact. */
@Composable
private fun PageImages(page: VisiblePage, companion: VisiblePage?, rtl: Boolean, image: ImageBitmap, modifier: Modifier) {
    if (companion == null) Image(image, page.frame.label, modifier)
    else {
        // Right-to-left puts the earlier page on the right. Never mirror the art.
        val (left, right) = if (rtl) companion to page else page to companion
        Row(modifier.semantics { contentDescription = page.frame.label }) {
            Image(left.image, null, Modifier.weight(1f).fillMaxHeight(), alignment = Alignment.CenterEnd)
            Image(right.image, null, Modifier.weight(1f).fillMaxHeight(), alignment = Alignment.CenterStart)
        }
    }
}

/**
 * One page, or a spread of two, with pinch and double-tap zoom. A horizontal
 * drag pulls the neighbouring page in; letting go past a fifth of the width, or
 * with a flick, turns. Taps on the outer thirds turn with the same motion. A
 * zoomed page never turns.
 */
@Composable
internal fun ZoomPage(
    page: VisiblePage,
    rtl: Boolean,
    modifier: Modifier,
    toggle: () -> Unit,
    turn: (Place) -> Unit,
    companion: VisiblePage? = null,
    next: Place? = page.frame.next,
    previous: Place? = page.frame.previous,
    tapZones: Boolean = true,
    onEnd: () -> Unit = {},
    slide: Boolean = false,
    /** Forward leads into another file, behind the end card: nothing slides in. */
    crossesFile: Boolean = false,
    forwardPage: Pair<VisiblePage, VisiblePage?>? = null,
    backwardPage: Pair<VisiblePage, VisiblePage?>? = null,
    loading: Boolean = false,
    fade: Boolean = false,
    turns: ReceiveChannel<Boolean>? = null,
    sharper: suspend (VisiblePage) -> ImageBitmap? = { null },
) {
    BoxWithConstraints(modifier.clipToBounds()) {
        val w = constraints.maxWidth.toFloat()
        val h = constraints.maxHeight.toFloat()
        val scope = rememberCoroutineScope()
        val span = w + with(LocalDensity.current) { 12.dp.toPx() }
        var zoom by remember(page.place, w, h) { mutableFloatStateOf(1f) }
        var offset by remember(page.place, w, h) { mutableStateOf(Offset.Zero) }
        // A new page starts centred in the very frame it replaces the old one.
        val drag = remember(page.place, companion?.place, w, h) { Animatable(0f) }
        val appear = remember(page.place) { Animatable(if (fade) 0f else 1f) }
        LaunchedEffect(appear) { appear.animateTo(1f, tween(120)) }
        var settling by remember(drag) { mutableStateOf<Job?>(null) }
        /** A turn is under way, and until it is committed, its direction. */
        var turning by remember(drag) { mutableStateOf(false) }
        var pending by remember(drag) { mutableStateOf<Boolean?>(null) }
        var sharp by remember(page.place, w, h) { mutableStateOf<ImageBitmap?>(null) }
        val close = zoom > 1.2f && companion == null
        LaunchedEffect(page.place, close) { if (close && sharp == null) { delay(120); sharp = sharper(page) } }

        // The content's aspect: one page, or two side by side at the same height.
        val aspect = page.image.width.toFloat() / page.image.height +
            (companion?.let { it.image.width.toFloat() / it.image.height } ?: 0f)
        val contentH = minOf(w / aspect, h)
        val contentW = contentH * aspect
        fun transform(focus: Offset, pan: Offset, factor: Float) {
            val target = (zoom * factor).coerceIn(1f, 5f)
            val delta = focus - Offset(w / 2, h / 2)
            val moved = delta + (offset - delta) * (target / zoom) + pan
            val dx = ((contentW * target - w) / 2).coerceAtLeast(0f)
            val dy = ((contentH * target - h) / 2).coerceAtLeast(0f)
            offset = Offset(moved.x.coerceIn(-dx, dx), moved.y.coerceIn(-dy, dy))
            zoom = target
        }
        /** The side the finger moves to when going forward: +1 is right. */
        fun side(forward: Boolean) = if (forward == rtl) 1f else -1f
        fun commit(forward: Boolean) {
            val target = if (forward) next else previous
            if (target != null) turn(target) else if (forward) onEnd()
        }
        fun springBack() { settling = scope.launch { drag.animateTo(0f, spring(stiffness = Spring.StiffnessMediumLow)) } }
        val stillLoading by rememberUpdatedState(loading)
        fun go(forward: Boolean) {
            settling?.cancel()
            if (turning) {
                // Another turn during the motion: finish the first and turn at
                // once. Fast reading is never held up by an animation.
                pending?.let { pending = null; commit(it) }
                commit(forward)
                turning = false
                springBack()
                return
            }
            if (!slide || (if (forward) next else previous) == null || (forward && crossesFile)) {
                commit(forward)
                springBack()
                return
            }
            turning = true
            pending = forward
            settling = scope.launch {
                drag.animateTo(side(forward) * span, tween(180, easing = LinearOutSlowInEasing))
                pending = null
                commit(forward)
                // Still here: the page is loading, or could not be loaded.
                withFrameNanos { }
                snapshotFlow { stillLoading }.first { !it }
                drag.snapTo(0f)
                turning = false
            }
        }
        val currentGo by rememberUpdatedState<(Boolean) -> Unit> { go(it) }
        if (turns != null) LaunchedEffect(turns) { for (forward in turns) currentGo(forward) }

        Box(
            Modifier.fillMaxSize()
                // Observe the whole gesture before the tap and zoom detectors consume it.
                // A second finger or a drag that began zoomed disqualifies this turn.
                .pointerInput(page.place, w, h, rtl, next, previous, slide, crossesFile) {
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                        var eligible = zoom == 1f && !turning
                        var decided = false
                        var delta = Offset.Zero
                        val velocity = VelocityTracker()
                        velocity.addPosition(down.uptimeMillis, down.position)
                        do {
                            val event = awaitPointerEvent(PointerEventPass.Initial)
                            val change = event.changes.first()
                            if (event.changes.size != 1 || change.id != down.id) eligible = false
                            if (!eligible) continue
                            delta = change.position - down.position
                            velocity.addPosition(change.uptimeMillis, change.position)
                            if (!decided && delta.getDistance() > viewConfiguration.touchSlop) {
                                decided = true
                                eligible = abs(delta.x) > abs(delta.y) * 1.5f
                            }
                            if (eligible && decided && slide) {
                                val forward = (delta.x > 0) == rtl
                                val open = if (forward) next != null && !crossesFile else previous != null
                                // Nothing to pull in: give a little, then resist.
                                val shown = if (open) delta.x else delta.x * 0.25f
                                settling?.cancel()
                                scope.launch { drag.snapTo(shown.coerceIn(-span, span)) }
                            }
                        } while (event.changes.any { it.pressed })
                        val flick = velocity.calculateVelocity().x
                        val far = abs(delta.x) >= minOf(w * .22f, 96.dp.toPx())
                        val flung = abs(flick) > 600.dp.toPx() && abs(delta.x) > 24.dp.toPx() && (flick > 0) == (delta.x > 0)
                        val returned = abs(flick) > 600.dp.toPx() && (flick > 0) != (delta.x > 0)
                        if (eligible && decided && (far || flung) && !returned) go((delta.x > 0) == rtl)
                        else if (decided && drag.value != 0f) springBack()
                    }
                }
                .pointerInput(page.place, w, h) {
                    detectTransformGestures { focus, pan, scale, _ -> transform(focus, pan, scale) }
                }
                .pointerInput(page.place, w, h, rtl, tapZones, next, previous, slide, crossesFile) {
                    detectTapGestures(onDoubleTap = { transform(it, Offset.Zero, if (zoom > 1f) 1f / zoom else 2.5f) }) { point ->
                        val x = point.x / w
                        if (zoom > 1f) return@detectTapGestures
                        if (!tapZones || x in 0.35f..0.65f) toggle()
                        else go((x < 0.35f) == rtl)
                    }
                },
        ) {
            if (slide) for (forward in listOf(true, false)) {
                val (first, second) = (if (forward) forwardPage else backwardPage) ?: continue
                PageImages(first, second, rtl, first.image, Modifier.fillMaxSize().clearAndSetSemantics { }.graphicsLayer {
                    translationX = drag.value - side(forward) * span
                    // Off screen it costs nothing to draw.
                    alpha = if (drag.value * side(forward) > 0f) 1f else 0f
                })
            }
            PageImages(page, companion, rtl, sharp ?: page.image, Modifier.fillMaxSize().graphicsLayer {
                alpha = appear.value
                scaleX = zoom; scaleY = zoom
                translationX = offset.x + drag.value; translationY = offset.y
            })
        }
    }
}
