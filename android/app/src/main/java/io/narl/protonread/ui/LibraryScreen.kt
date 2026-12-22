package io.narl.protonread.ui

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Sort
import androidx.compose.material.icons.automirrored.filled.ViewList
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.GridView
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.*
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.narl.protonread.LOCAL
import io.narl.protonread.Progress
import io.narl.protonread.ShelfModel
import io.narl.protonread.Sort
import io.narl.protonread.Title
import io.narl.protonread.filterTitles
import io.narl.protonread.ui.theme.LocalBrand

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun LibraryScreen(model: ShelfModel) {
    val shown = remember(model.titles, model.query, model.progress, model.source, model.sort) {
        filterTitles(model.titles, model.query, model.progress, model.source, model.sort)
    }
    // Large type does not fit two caption lines under a narrow cover: use the list.
    val list = !model.grid || LocalDensity.current.fontScale >= 1.6f
    var sorting by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize()) {
        PageBar("Library", actions = {
            Box {
                IconButton({ sorting = true }) { Icon(Icons.AutoMirrored.Filled.Sort, "Sort") }
                DropdownMenu(sorting, { sorting = false }) {
                    Sort.entries.forEach { option ->
                        DropdownMenuItem({ Text(option.label) }, { model.sort = option; sorting = false },
                            leadingIcon = { if (option == model.sort) Icon(Icons.Default.Check, null) })
                    }
                }
            }
            IconButton({ model.grid = !model.grid }) {
                Icon(if (model.grid) Icons.AutoMirrored.Filled.ViewList else Icons.Default.GridView,
                    if (model.grid) "Show as list" else "Show as grid")
            }
        })
        OutlinedTextField(
            model.query, { model.query = it },
            Modifier.fillMaxWidth().padding(horizontal = 16.dp),
            placeholder = { Text("Search titles and sources") },
            leadingIcon = { Icon(Icons.Default.Search, null) },
            trailingIcon = {
                if (model.query.isNotEmpty()) IconButton({ model.query = "" }) { Icon(Icons.Default.Close, "Clear search") }
            },
            singleLine = true,
            shape = MaterialTheme.shapes.extraLarge,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        )
        Row(
            Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Progress.entries.forEach { p ->
                FilterChip(model.progress == p, { model.progress = p }, { Text(p.label) })
            }
            val owners = buildList {
                if (model.titles.any { it.local }) add(LOCAL to "On this device")
                model.sources.forEach { add(it.id to it.name) }
            }
            if (owners.size > 1 || model.source.isNotEmpty()) {
                VerticalDivider(Modifier.height(32.dp).align(Alignment.CenterVertically))
                owners.forEach { (id, name) ->
                    FilterChip(model.source == id, { model.source = if (model.source == id) "" else id }, { Text(name) })
                }
            }
        }
        val filtered = model.query.isNotBlank() || model.progress != Progress.All || model.source.isNotEmpty()
        PullToRefreshBox(model.refreshing, model::rescan, Modifier.fillMaxSize()) { when {
            !model.loaded -> LazyVerticalGrid(GridCells.Adaptive(116.dp), contentPadding = PaddingValues(16.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp)) { items(6) { SkeletonTile() } }
            shown.isEmpty() && filtered -> EmptyState(
                "Nothing matches", "Try another search or clear the filters.", Modifier.verticalScroll(rememberScrollState()),
            ) {
                OutlinedButton({ model.query = ""; model.progress = Progress.All; model.source = "" }) { Text("Clear filters") }
            }
            shown.isEmpty() -> EmptyState(
                "Your library is empty", "Add a Drive folder, a share link or files from the Shelf.",
                Modifier.verticalScroll(rememberScrollState()),
            )
            list -> LazyColumn(contentPadding = PaddingValues(bottom = 24.dp)) {
                items(shown, key = { it.key }) { t -> ListRow(model, t) }
            }
            else -> LazyVerticalGrid(
                GridCells.Adaptive(116.dp),
                contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 24.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalArrangement = Arrangement.spacedBy(18.dp),
            ) {
                items(shown, key = { it.key }) { t -> Tile(model, t, "library") }
            }
        } }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ListRow(model: ShelfModel, t: Title) {
    var menu by remember { mutableStateOf(false) }
    Box {
        ListItem(
            headlineContent = { Text(t.name, maxLines = 2, overflow = TextOverflow.Ellipsis) },
            supportingContent = {
                Column {
                    Text(t.caption, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(t.sourceName, style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (t.reading && t.percent > 0) ProgressLine(t.percent, Modifier.padding(top = 6.dp).widthIn(max = 220.dp))
                }
            },
            leadingContent = { Cover(model, t, Modifier.width(52.dp).sharedCover("library/${t.key}")) },
            trailingContent = {
                if (t.finished) Icon(Icons.Default.Check, null, tint = LocalBrand.current.highlight)
                else if (t.started && t.percent > 0) Text("${t.percent}%", color = LocalBrand.current.highlight,
                    style = MaterialTheme.typography.labelMedium)
            },
            colors = ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.background),
            modifier = Modifier.combinedClickable(
                enabled = !model.busy, onLongClickLabel = "More actions", onLongClick = { menu = true },
            ) { model.openTitle(t, slot = "library") },
        )
        TitleMenu(model, t, menu) { menu = false }
    }
}
