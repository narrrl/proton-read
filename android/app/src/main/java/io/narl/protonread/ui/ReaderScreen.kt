package io.narl.protonread.ui

import android.app.Activity
import android.content.res.Configuration
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.FormatListBulleted
import androidx.compose.material.icons.filled.Bookmark
import androidx.compose.material.icons.filled.BookmarkBorder
import androidx.compose.material.icons.filled.SwapHoriz
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import io.narl.protonread.Paper
import io.narl.protonread.Settings
import io.narl.protonread.ShelfModel
import io.narl.protonread.Spread
import io.narl.protonread.VisiblePage
import io.narl.protonread.ui.theme.LocalBrand
import io.narl.protonread.ui.theme.Pill
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch
import uniffi.read_bridge.Book
import uniffi.read_bridge.Place
import kotlin.math.abs
import kotlin.math.roundToInt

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

    Box(Modifier.fillMaxSize().background(paper)) {
        when {
            page == null -> Column(Modifier.align(Alignment.Center), horizontalAlignment = Alignment.CenterHorizontally) {
                CircularProgressIndicator(color = ink.copy(alpha = 0.6f))
                // A Drive file is downloaded whole before its first page shows, which can take a while.
                if (model.remoteId != null) Text("Downloading from Drive…", Modifier.padding(top = 16.dp),
                    color = ink.copy(alpha = 0.7f), style = MaterialTheme.typography.bodyMedium)
            }
            strip -> StripView(model, page, settings, stripState) { chrome = !chrome }
            else -> {
                val next = model.nextPlace
                val previous = model.previousPlace
                Crossfade(
                    page to model.companion,
                    animationSpec = tween(if (model.crossfade) 120 else 0),
                    label = "page",
                ) { (shown, other) ->
                    ZoomPage(
                        shown, book.rtl, Modifier.fillMaxSize(), { chrome = !chrome },
                        { target -> model.turn(target == next) },
                        companion = other, next = next, previous = previous,
                        tapZones = settings.tapZones, onEnd = { model.turn(true) },
                    )
                }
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
                onContents = { contents = true }, onDisplay = { display = true })
        }
    }

    if (contents) ModalBottomSheet({ contents = false }) {
        var tab by remember { mutableStateOf(defaultContents(book, model.remoteId != null)) }
        ContentsTabs(book, model.marks.size, tab, Modifier.padding(horizontal = 16.dp)) { tab = it }
        LazyColumn(Modifier.fillMaxWidth().padding(top = 8.dp)) {
            contentRows(tab, book, model.marks) { contents = false; jump(it.place) }
        }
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
    onContents: () -> Unit,
    onDisplay: () -> Unit,
) {
    val count = page.frame.count.toInt()
    val index = if (strip) stripState.firstVisibleItemIndex.coerceAtMost(count - 1) else page.frame.index.toInt()
    var preview by remember(page.place) { mutableStateOf<Float?>(null) }
    val shown = preview?.let { sliderPage(it, count) } ?: index
    Surface(color = chromeColor(), modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.navigationBarsPadding().padding(horizontal = 12.dp, vertical = 6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onContents) { Icon(Icons.AutoMirrored.Filled.FormatListBulleted, "Contents") }
                Column(Modifier.weight(1f), horizontalAlignment = Alignment.CenterHorizontally) {
                    Text("Page ${shown + 1} of $count", style = MaterialTheme.typography.labelLarge)
                    if (preview != null) Text("Release to jump", style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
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

/** Pages of one file stacked full width, read downward. */
@Composable
private fun StripView(model: ShelfModel, page: VisiblePage, settings: Settings, state: LazyListState, toggle: () -> Unit) {
    val release = page.place.release
    val count = page.frame.count.toInt()
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val width = constraints.maxWidth
        LazyColumn(
            state = state,
            verticalArrangement = Arrangement.spacedBy(settings.stripGap.dp),
            modifier = Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { toggle() } },
        ) {
            items(count, key = { it }) { i ->
                val place = Place(release, i.toUInt())
                val image by produceState<ImageBitmap?>(null, place, width) { value = model.stripImage(place, width) }
                val loaded = image
                if (loaded != null) Image(
                    loaded, "Page ${i + 1}",
                    Modifier.fillMaxWidth().aspectRatio(loaded.width.toFloat() / loaded.height),
                    contentScale = ContentScale.FillWidth,
                ) else Box(Modifier.fillMaxWidth().aspectRatio(2f / 3), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                }
            }
            item {
                Box(Modifier.fillMaxWidth().padding(vertical = 48.dp).navigationBarsPadding(), contentAlignment = Alignment.Center) {
                    Button({ model.stripEnd(release, count.toUInt()) }, shape = Pill) { Text("Finish ${page.frame.releaseLabel}") }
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

/**
 * One page, or a spread of two, with pinch and double-tap zoom. Taps on the
 * outer thirds and horizontal swipes turn; a zoomed page never turns.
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
) {
    BoxWithConstraints(modifier.clipToBounds()) {
        val w = constraints.maxWidth.toFloat()
        val h = constraints.maxHeight.toFloat()
        var zoom by remember(page.place, w, h) { mutableFloatStateOf(1f) }
        var offset by remember(page.place, w, h) { mutableStateOf(Offset.Zero) }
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
        fun go(forward: Boolean) {
            val target = if (forward) next else previous
            if (target != null) turn(target) else if (forward) onEnd()
        }
        Box(
            Modifier.fillMaxSize()
                // Observe the whole gesture before the tap and zoom detectors consume it.
                // A second finger or a drag that began zoomed disqualifies this turn.
                .pointerInput(page.place, w, h, rtl, next, previous) {
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                        var eligible = zoom == 1f
                        var delta = Offset.Zero
                        do {
                            val event = awaitPointerEvent(PointerEventPass.Initial)
                            if (event.changes.size != 1 || event.changes.first().id != down.id) eligible = false
                            if (eligible) delta = event.changes.first().position - down.position
                        } while (event.changes.any { it.pressed })
                        if (eligible && abs(delta.x) >= minOf(w * .22f, 96.dp.toPx()) &&
                            abs(delta.x) > abs(delta.y) * 1.5f) {
                            go((delta.x > 0) == rtl)
                        }
                    }
                }
                .pointerInput(page.place, w, h) {
                    detectTransformGestures { focus, pan, scale, _ -> transform(focus, pan, scale) }
                }
                .pointerInput(page.place, w, h, rtl, tapZones, next, previous) {
                    detectTapGestures(onDoubleTap = { transform(it, Offset.Zero, if (zoom > 1f) 1f / zoom else 2.5f) }) { point ->
                        val x = point.x / w
                        if (zoom > 1f) return@detectTapGestures
                        if (!tapZones || x in 0.35f..0.65f) toggle()
                        else go((x < 0.35f) == rtl)
                    }
                }
                .graphicsLayer { scaleX = zoom; scaleY = zoom; translationX = offset.x; translationY = offset.y },
        ) {
            if (companion == null) {
                Image(page.image, page.frame.label, Modifier.fillMaxSize())
            } else {
                // Right-to-left puts the earlier page on the right. Never mirror the art.
                val (left, right) = if (rtl) companion to page else page to companion
                Row(Modifier.fillMaxSize().semantics { contentDescription = page.frame.label }) {
                    Image(left.image, null, Modifier.weight(1f).fillMaxHeight(), alignment = Alignment.CenterEnd)
                    Image(right.image, null, Modifier.weight(1f).fillMaxHeight(), alignment = Alignment.CenterStart)
                }
            }
        }
    }
}
