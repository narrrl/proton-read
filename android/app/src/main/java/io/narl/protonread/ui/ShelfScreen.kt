package io.narl.protonread.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.MenuBook
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.CreateNewFolder
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.DoneAll
import androidx.compose.material.icons.filled.DownloadDone
import androidx.compose.material.icons.filled.FileOpen
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.RemoveDone
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.*
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.narl.protonread.Progress
import io.narl.protonread.ShelfModel
import io.narl.protonread.Tab
import io.narl.protonread.Title
import io.narl.protonread.shelvesOf
import io.narl.protonread.ui.theme.LocalBrand
import io.narl.protonread.ui.theme.Pill

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ShelfScreen(model: ShelfModel, import: () -> Unit) {
    val shelves = remember(model.titles) { shelvesOf(model.titles) }
    var adding by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize()) {
        PageBar("Shelf", brand = true, actions = {
            IconButton({ model.tab = Tab.Library }) { Icon(Icons.Default.Search, "Search library") }
            Box {
                IconButton({ adding = true }) { Icon(Icons.Default.Add, "Add books") }
                AddMenu(adding, { adding = false }, model, import)
            }
        })
        PullToRefreshBox(model.refreshing, model::rescan, Modifier.fillMaxSize()) { LazyVerticalGrid(
            columns = GridCells.Adaptive(116.dp),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 24.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(18.dp),
            modifier = Modifier.fillMaxSize(),
        ) {
            when {
                !model.loaded -> skeleton()
                model.titles.isEmpty() -> full {
                    EmptyState(
                        "Open your first volume",
                        "Read comics, manga and PDFs from Proton Drive or from files on this device.",
                    ) { FirstActions(model, import) }
                }
                else -> {
                    shelves.hero?.let { hero -> full { Hero(model, hero) } }
                    if (shelves.reading.isNotEmpty()) {
                        full { SectionHeading("Reading") }
                        full { ReadingRow(model, shelves.reading) }
                    }
                    if (shelves.recent.isNotEmpty()) {
                        full {
                            SectionHeading(if (shelves.hero == null) "Recently added" else "Up next on your shelf")
                        }
                        items(shelves.recent, key = { "recent/" + it.key }) { t -> Tile(model, t, "recent") }
                    }
                    if (shelves.hero == null && shelves.recent.isEmpty()) full {
                        EmptyState("All caught up", "Every series here is finished. Find them in the Library.") {
                            OutlinedButton({ model.progress = Progress.Finished; model.tab = Tab.Library }, shape = Pill) {
                                Text("Show finished series")
                            }
                        }
                    }
                }
            }
        } }
    }
}

private fun LazyGridScope.full(content: @Composable () -> Unit) =
    item(span = { GridItemSpan(maxLineSpan) }) { content() }

private fun LazyGridScope.skeleton() = items(6) { SkeletonTile() }

@Composable
private fun FirstActions(model: ShelfModel, import: () -> Unit) {
    Column(Modifier.widthIn(max = 360.dp).fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Button({ model.sourcesIntent = "drive"; model.tab = Tab.Sources }, Modifier.fillMaxWidth(), shape = Pill) {
            Icon(Icons.Default.CreateNewFolder, null, Modifier.padding(end = 8.dp)); Text("Add a Drive folder")
        }
        FilledTonalButton({ model.sourcesIntent = "link"; model.tab = Tab.Sources }, Modifier.fillMaxWidth(), shape = Pill) {
            Icon(Icons.Default.Link, null, Modifier.padding(end = 8.dp)); Text("Paste a share link")
        }
        FilledTonalButton(import, Modifier.fillMaxWidth(), shape = Pill) {
            Icon(Icons.Default.FileOpen, null, Modifier.padding(end = 8.dp)); Text("Open files")
        }
        TextButton(model::sample, Modifier.fillMaxWidth(), enabled = !model.busy) {
            Text("Try the eight-page sample comic")
        }
    }
}

@Composable
internal fun AddMenu(expanded: Boolean, dismiss: () -> Unit, model: ShelfModel, import: () -> Unit) {
    DropdownMenu(expanded, dismiss) {
        DropdownMenuItem({ Text("Import files") }, { dismiss(); import() },
            leadingIcon = { Icon(Icons.Default.FileOpen, null) })
        DropdownMenuItem({ Text("Add a Drive folder") }, {
            dismiss(); model.sourcesIntent = "drive"; model.tab = Tab.Sources
        }, leadingIcon = { Icon(Icons.Default.CreateNewFolder, null) })
        DropdownMenuItem({ Text("Paste a share link") }, {
            dismiss(); model.sourcesIntent = "link"; model.tab = Tab.Sources
        }, leadingIcon = { Icon(Icons.Default.Link, null) })
    }
}

/** The current book: its cover, its exact place and one action to resume. */
@Composable
private fun Hero(model: ShelfModel, t: Title) {
    Card(
        onClick = { model.openTitle(t, slot = "hero") },
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.Bottom) {
            Cover(model, t, Modifier.width(120.dp).sharedCover("hero/${t.key}"))
            Column(Modifier.weight(1f).padding(start = 16.dp)) {
                Text("Continue reading", style = MaterialTheme.typography.labelMedium,
                    color = LocalBrand.current.highlight)
                Text(t.name, style = MaterialTheme.typography.headlineLarge, maxLines = 3,
                    color = MaterialTheme.colorScheme.onSurface,
                    overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 4.dp))
                Text(t.resumeLabel, style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 2,
                    modifier = Modifier.padding(top = 6.dp))
                if (!t.local) Text(t.sourceName, style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (t.percent > 0) ProgressLine(t.percent, Modifier.padding(top = 12.dp))
                Button(
                    { model.openTitle(t, resume = true) },
                    Modifier.padding(top = 14.dp), shape = Pill, enabled = !model.busy,
                ) {
                    Icon(Icons.AutoMirrored.Filled.MenuBook, null, Modifier.padding(end = 8.dp))
                    Text("Continue")
                }
            }
        }
    }
}

@Composable
private fun ReadingRow(model: ShelfModel, titles: List<Title>) {
    LazyRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        items(titles, key = { "reading/" + it.key }) { t ->
            Tile(model, t, "reading", Modifier.width(112.dp), resumeOnTap = false)
        }
    }
}

/** A cover with two caption lines. Tap opens details, long press opens a menu. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun Tile(
    model: ShelfModel,
    t: Title,
    slot: String,
    modifier: Modifier = Modifier,
    resumeOnTap: Boolean = false,
) {
    var menu by remember { mutableStateOf(false) }
    val haptics = LocalHapticFeedback.current
    Box(modifier) {
        Column(
            Modifier.combinedClickable(
                enabled = !model.busy,
                onLongClickLabel = "More actions",
                onLongClick = { haptics.performHapticFeedback(HapticFeedbackType.LongPress); menu = true },
            ) { model.openTitle(t, resume = resumeOnTap, slot = slot) }
                .semantics { contentDescription = t.name },
        ) {
            Cover(model, t, Modifier.fillMaxWidth().sharedCover("$slot/${t.key}"))
            if (t.reading && t.percent > 0) ProgressLine(t.percent, Modifier.padding(top = 6.dp))
            Text(t.name, Modifier.padding(top = 8.dp), style = MaterialTheme.typography.titleSmall,
                maxLines = 2, overflow = TextOverflow.Ellipsis)
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (!t.local && t.saved > 0) Icon(Icons.Default.DownloadDone, "Saved offline",
                    Modifier.size(16.dp).padding(end = 4.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(t.caption, style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        TitleMenu(model, t, menu) { menu = false }
    }
}

@Composable
internal fun TitleMenu(model: ShelfModel, t: Title, expanded: Boolean, dismiss: () -> Unit) {
    var removing by remember { mutableStateOf(false) }
    var clearing by remember { mutableStateOf(false) }
    DropdownMenu(expanded, dismiss) {
        DropdownMenuItem({ Text(if (t.started) "Resume" else "Start reading") },
            { dismiss(); model.openTitle(t, resume = true) },
            leadingIcon = { Icon(Icons.Default.PlayArrow, null) })
        DropdownMenuItem({ Text("Details") }, { dismiss(); model.openTitle(t) },
            leadingIcon = { Icon(Icons.Default.Info, null) })
        if (!t.finished) DropdownMenuItem({ Text("Mark as read") }, { dismiss(); model.markSeries(t, true) },
            leadingIcon = { Icon(Icons.Default.DoneAll, null) })
        if (t.finished || t.started) DropdownMenuItem({ Text("Mark as unread") }, { dismiss(); clearing = true },
            leadingIcon = { Icon(Icons.Default.RemoveDone, null) })
        if (t.local) DropdownMenuItem({ Text("Remove from device") }, { dismiss(); removing = true },
            leadingIcon = { Icon(Icons.Default.Delete, null) })
    }
    if (clearing) UnreadDialog(t.name, { clearing = false }) { clearing = false; model.markSeries(t, false) }
    if (removing) RemoveDialog(t.name, null, { removing = false }) { removing = false; model.remove(t.name) }
}

@Composable
internal fun UnreadDialog(name: String, dismiss: () -> Unit, confirm: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text("Mark $name as unread?") },
        text = { Text("This also forgets your place. Bookmarks stay.") },
        confirmButton = { Button(confirm) { Text("Mark as unread") } },
        dismissButton = { TextButton(dismiss) { Text("Cancel") } },
    )
}

@Composable
internal fun RemoveDialog(name: String, detail: String?, dismiss: () -> Unit, confirm: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text("Remove $name?") },
        text = {
            Text(detail ?: "Delete the imported copies, bookmarks and reading position from this device. Original files stay in place.")
        },
        confirmButton = {
            Button(confirm, colors = ButtonDefaults.buttonColors(
                containerColor = MaterialTheme.colorScheme.error,
                contentColor = MaterialTheme.colorScheme.onError,
            )) { Text("Remove") }
        },
        dismissButton = { TextButton(dismiss) { Text("Cancel") } },
    )
}
