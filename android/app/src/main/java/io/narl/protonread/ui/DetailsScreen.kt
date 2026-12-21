package io.narl.protonread.ui

import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.MenuBook
import androidx.compose.material.icons.filled.Bookmark
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.ManageSearch
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.ViewDay
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.narl.protonread.ShelfModel
import io.narl.protonread.ui.theme.LocalBrand
import io.narl.protonread.ui.theme.Pill
import uniffi.read_bridge.Book
import uniffi.read_bridge.Item

/** Chapters, Volumes (files) and Bookmarks, as on the details page and in the reader's contents. */
internal enum class Contents(val label: String) { Chapters("Chapters"), Volumes("Volumes"), Bookmarks("Bookmarks") }

internal fun defaultContents(book: Book, remote: Boolean) =
    if (remote || book.contents.isEmpty()) Contents.Volumes else Contents.Chapters

@Composable
internal fun DetailsScreen(model: ShelfModel, book: Book) {
    val t = model.opened
    var tab by rememberSaveable(book.series) { mutableStateOf(defaultContents(book, model.remoteId != null)) }
    var menu by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf(false) }
    var expanded by rememberSaveable { mutableStateOf(false) }
    val details = model.match?.info ?: model.info
    Column(Modifier.fillMaxSize()) {
        PageBar(
            "",
            navigation = { IconButton(model::back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") } },
            actions = {
                IconButton({ model.search = true }) { Icon(Icons.Default.ManageSearch, "Find metadata") }
                Box {
                    IconButton({ menu = true }) { Icon(Icons.Default.MoreVert, "More") }
                    DropdownMenu(menu, { menu = false }) {
                        DropdownMenuItem(
                            { Text("Long strip") }, { menu = false; model.setStripMode(!model.strip) },
                            leadingIcon = { Icon(Icons.Default.ViewDay, null) },
                            trailingIcon = { if (model.strip) Icon(Icons.Default.Check, null) },
                        )
                        if (model.remoteId == null) DropdownMenuItem(
                            { Text("Remove from device") }, { menu = false; removing = true },
                            leadingIcon = { Icon(Icons.Default.Delete, null) },
                        )
                    }
                }
            },
        )
        LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 32.dp)) {
            item {
                Row(Modifier.padding(horizontal = 16.dp), verticalAlignment = Alignment.Bottom) {
                    val cover = Modifier.width(128.dp).sharedCover("${model.coverSlot}/${t?.key}")
                    if (t != null) Cover(model, t, cover, ribbon = book.resumeLabel.isNotEmpty())
                    else CoverArt(book.series, null, cover)
                    Column(Modifier.weight(1f).padding(start = 16.dp)) {
                        Text(model.match?.title ?: book.series, style = MaterialTheme.typography.headlineLarge,
                            maxLines = 4, overflow = TextOverflow.Ellipsis)
                        val owner = t?.sourceName.orEmpty()
                        val counts = listOfNotNull(
                            book.contents.size.takeIf { it > 0 }?.let { "$it chapters" },
                            "${book.volumes.size} ${if (book.volumes.size == 1) "file" else "files"}",
                        ).joinToString(" · ")
                        Text(listOf(owner, counts).filter { it.isNotEmpty() }.joinToString(" · "),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(top = 6.dp))
                        Text(if (book.rtl) "Right to left" else "Left to right",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                        if (t != null && t.started && t.percent > 0) ProgressLine(t.percent, Modifier.padding(top = 10.dp))
                    }
                }
            }
            item {
                Button(
                    { model.show(book.resume) },
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 16.dp).heightIn(min = 48.dp),
                    shape = Pill, enabled = !model.busy,
                ) {
                    Icon(Icons.AutoMirrored.Filled.MenuBook, null, Modifier.padding(end = 8.dp))
                    Text(if (book.resumeLabel.isEmpty()) "Start reading" else "Continue · ${book.resumeLabel}",
                        maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            if (details.isNotBlank()) item {
                Text(
                    details,
                    Modifier.padding(horizontal = 16.dp).animateContentSize().clickable { expanded = !expanded },
                    style = MaterialTheme.typography.bodyLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = if (expanded) Int.MAX_VALUE else 4, overflow = TextOverflow.Ellipsis,
                )
            }
            item { ContentsTabs(book, model.marks.size, tab, Modifier.padding(16.dp)) { tab = it } }
            if (tab == Contents.Chapters && model.remoteId != null) item {
                Text("Chapters inside volumes appear after you open them.",
                    Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            contentRows(tab, book, model.marks) { model.show(it.place) }
        }
    }
    if (removing) RemoveDialog(
        book.series,
        "Delete ${book.volumes.size} imported files, ${model.marks.size} bookmarks and your reading position from this device. Original files stay in place.",
        { removing = false },
    ) { removing = false; model.remove(book.series) }
}

@Composable
internal fun ContentsTabs(book: Book, marks: Int, tab: Contents, modifier: Modifier = Modifier, pick: (Contents) -> Unit) {
    SingleChoiceSegmentedButtonRow(modifier.fillMaxWidth()) {
        Contents.entries.forEachIndexed { i, c ->
            val count = when (c) {
                Contents.Chapters -> book.contents.size
                Contents.Volumes -> book.volumes.size
                Contents.Bookmarks -> marks
            }
            SegmentedButton(tab == c, { pick(c) }, SegmentedButtonDefaults.itemShape(i, Contents.entries.size),
                icon = {}) {
                Text("${c.label} $count", maxLines = 1)
            }
        }
    }
}

internal fun LazyListScope.contentRows(tab: Contents, book: Book, marks: List<Item>, pick: (Item) -> Unit) {
    val rows = when (tab) {
        Contents.Chapters -> book.contents
        Contents.Volumes -> book.volumes
        Contents.Bookmarks -> marks
    }
    if (rows.isEmpty()) item {
        Text(
            when (tab) {
                Contents.Bookmarks -> "Bookmark a page while reading to find it here."
                Contents.Chapters -> "No chapter labels found. Open Volumes to read whole files."
                Contents.Volumes -> "No files."
            },
            Modifier.padding(16.dp), color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    items(rows, key = { "${tab.name}/${it.place.release}/${it.place.page}/${it.label}" }) { item ->
        ContentRow(item, tab == Contents.Bookmarks) { pick(item) }
    }
}

@Composable
private fun ContentRow(item: Item, bookmark: Boolean, onClick: () -> Unit) {
    val brand = LocalBrand.current
    ListItem(
        headlineContent = { Text(item.label, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        supportingContent = {
            Text(item.detail, maxLines = 1, overflow = TextOverflow.Ellipsis,
                color = MaterialTheme.colorScheme.onSurfaceVariant)
        },
        leadingContent = {
            Box(Modifier.size(24.dp), contentAlignment = Alignment.Center) {
                when {
                    bookmark -> Icon(Icons.Default.Bookmark, null, tint = brand.highlight)
                    item.current -> Ribbon(height = 22.dp)
                    item.read -> Icon(Icons.Default.Check, "Read", tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        },
        trailingContent = {
            if (item.current && !bookmark) Text("Reading", color = brand.highlight, style = MaterialTheme.typography.labelMedium)
        },
        colors = ListItemDefaults.colors(
            containerColor = androidx.compose.ui.graphics.Color.Transparent,
            headlineColor = if (item.read && !item.current) MaterialTheme.colorScheme.onSurfaceVariant
            else MaterialTheme.colorScheme.onSurface,
        ),
        modifier = Modifier.clickable(onClick = onClick),
    )
}

@Composable
internal fun Lookup(model: ShelfModel, title: String) {
    var query by rememberSaveable(title) { mutableStateOf(title) }
    Column(Modifier.fillMaxSize()) {
        PageBar("Metadata", navigation = {
            IconButton(model::back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") }
        })
        LazyColumn(
            Modifier.fillMaxSize().imePadding(),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 32.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            model.match?.let { current ->
                item {
                    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer)) {
                        Column(Modifier.padding(16.dp)) {
                            Text("Current match", style = MaterialTheme.typography.labelMedium,
                                color = LocalBrand.current.highlight)
                            Text(current.title, style = MaterialTheme.typography.titleLarge)
                            Text(current.info, maxLines = 6, overflow = TextOverflow.Ellipsis,
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                            TextButton({ model.selectMatch(null) }, enabled = !model.busy) { Text("Clear AniList match") }
                        }
                    }
                }
            }
            item {
                Text(
                    "Optional. Search sends only this text to AniList. Choosing a match also loads its cover from AniList's image host.",
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Field("Title to search", query) { query = it }
                Button({ model.lookup(query) }, Modifier.padding(top = 12.dp), shape = Pill,
                    enabled = query.isNotBlank() && !model.busy) { Text("Search AniList") }
                if (model.busy) LinearProgressIndicator(Modifier.fillMaxWidth().padding(top = 12.dp))
            }
            items(model.results, key = { it.id.toString() }) { result ->
                OutlinedCard {
                    Column(Modifier.padding(16.dp)) {
                        Text(result.title, style = MaterialTheme.typography.titleMedium)
                        Text(result.info, maxLines = 6, overflow = TextOverflow.Ellipsis,
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                        FilledTonalButton({ model.selectMatch(result) }, Modifier.padding(top = 8.dp),
                            enabled = !model.busy, shape = Pill) { Text("Use this match") }
                    }
                }
            }
        }
    }
}
