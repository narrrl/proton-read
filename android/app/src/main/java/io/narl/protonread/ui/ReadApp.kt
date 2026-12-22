package io.narl.protonread.ui

import android.Manifest
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ExperimentalSharedTransitionApi
import androidx.compose.animation.SharedTransitionLayout
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.LibraryBooks
import androidx.compose.material.icons.automirrored.outlined.LibraryBooks
import androidx.compose.material.icons.filled.AutoStories
import androidx.compose.material.icons.filled.Cloud
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.outlined.AutoStories
import androidx.compose.material.icons.outlined.Cloud
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.narl.protonread.Incoming
import io.narl.protonread.ShelfModel
import io.narl.protonread.Tab
import io.narl.protonread.ui.theme.ReadTheme

private enum class Screen { Browse, Details, Lookup, Reader }

private data class Destination(val tab: Tab, val label: String, val selected: ImageVector, val idle: ImageVector)

private val destinations = listOf(
    Destination(Tab.Shelf, "Shelf", Icons.Filled.AutoStories, Icons.Outlined.AutoStories),
    Destination(Tab.Library, "Library", Icons.AutoMirrored.Filled.LibraryBooks, Icons.AutoMirrored.Outlined.LibraryBooks),
    Destination(Tab.Sources, "Sources", Icons.Filled.Cloud, Icons.Outlined.Cloud),
    Destination(Tab.Settings, "Settings", Icons.Filled.Settings, Icons.Outlined.Settings),
)

/** The last non-null value, so a screen fading out keeps drawing what it showed. */
@Composable
internal fun <T : Any> rememberLast(value: T?): T? {
    var last by remember { mutableStateOf(value) }
    if (value != null) last = value
    return value ?: last
}

@OptIn(ExperimentalSharedTransitionApi::class)
@Composable
internal fun ReadApp(model: ShelfModel) {
    val settings by model.prefs.state.collectAsState()
    ReadTheme(settings.theme) {
        val snackbars = remember { SnackbarHostState() }
        LaunchedEffect(model) {
            for (snack in model.snacks) {
                val result = snackbars.showSnackbar(
                    snack.text, snack.action,
                    duration = if (snack.action != null) SnackbarDuration.Long else SnackbarDuration.Short,
                )
                if (result == SnackbarResult.ActionPerformed) snack.onAction()
            }
        }
        val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) {
            if (it.isNotEmpty()) model.receive(it)
        }
        // Asked once there is something to notify about; saving works without it.
        val notify = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
        val saving = model.downloads.any { it.state == "queued" || it.state == "running" }
        LaunchedEffect(saving) {
            if (saving && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) notify.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
        val screen = when {
            model.reading -> Screen.Reader
            model.search && model.book != null -> Screen.Lookup
            model.book != null -> Screen.Details
            else -> Screen.Browse
        }
        BackHandler(enabled = screen != Screen.Browse || model.tab != Tab.Shelf) { model.back() }
        Surface(color = MaterialTheme.colorScheme.background, modifier = Modifier.fillMaxSize()) {
            Box(Modifier.fillMaxSize()) {
                SharedTransitionLayout {
                    AnimatedContent(
                        screen,
                        transitionSpec = { fadeIn(tween(180)) togetherWith fadeOut(tween(180)) },
                        label = "screen",
                    ) { target ->
                        CompositionLocalProvider(
                            LocalSharedTransition provides this@SharedTransitionLayout,
                            LocalScreenVisibility provides this,
                        ) {
                            when (target) {
                                Screen.Browse -> Browse(model) { picker.launch(arrayOf("*/*")) }
                                Screen.Details -> rememberLast(model.book)?.let { DetailsScreen(model, it) }
                                Screen.Lookup -> rememberLast(model.book)?.let { Lookup(model, it.series) }
                                Screen.Reader -> ReaderScreen(model, settings)
                            }
                        }
                    }
                }
                Column(
                    Modifier.align(Alignment.BottomCenter).fillMaxWidth().navigationBarsPadding()
                        .padding(bottom = if (screen == Screen.Browse) 80.dp else 0.dp),
                ) {
                    model.importing?.let { (done, total) ->
                        Surface(
                            Modifier.padding(16.dp).fillMaxWidth(), shape = MaterialTheme.shapes.large,
                            color = MaterialTheme.colorScheme.surfaceContainerHigh, tonalElevation = 2.dp,
                        ) {
                            Column(Modifier.padding(16.dp)) {
                                Text("Importing ${done + 1} of $total", style = MaterialTheme.typography.titleSmall)
                                LinearProgressIndicator(
                                    progress = { (done + 0.5f) / total },
                                    modifier = Modifier.fillMaxWidth().padding(top = 10.dp),
                                )
                            }
                        }
                    }
                    SnackbarHost(snackbars)
                }
            }
        }
        model.incoming?.let { ImportDialog(model, it) }
    }
}

/** Which series the chosen files belong to: a guess from the first name, or one already here. */
@Composable
private fun ImportDialog(model: ShelfModel, incoming: Incoming) {
    var series by rememberSaveable(incoming.series) { mutableStateOf(incoming.series) }
    val known = remember(model.titles, series) {
        model.titles.filter { it.local && it.name != series.trim() && it.name.contains(series.trim(), ignoreCase = true) }.take(3)
    }
    AlertDialog(
        onDismissRequest = { model.incoming = null },
        title = { Text(if (incoming.files.size == 1) "Add to your library" else "Add ${incoming.files.size} files") },
        text = {
            Column {
                Text(incoming.files.first().second + if (incoming.files.size > 1) " and ${incoming.files.size - 1} more" else "",
                    maxLines = 2, overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Field("Series name", series) { series = it }
                known.forEach { t -> TextButton({ series = t.name }) { Text("Add to ${t.name}", maxLines = 1, overflow = TextOverflow.Ellipsis) } }
                Text("A copy is kept in the app. The original stays where it is.", Modifier.padding(top = 8.dp),
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
        confirmButton = {
            Button({ model.incoming = null; model.add(series, incoming.files) }, enabled = series.isNotBlank() && !model.busy) { Text("Add") }
        },
        dismissButton = { TextButton({ model.incoming = null }) { Text("Cancel") } },
    )
}

/** The four tabs, with a bar on phones and a rail from 600 dp. */
@Composable
private fun Browse(model: ShelfModel, import: () -> Unit) {
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val rail = maxWidth >= 600.dp
        val content = @Composable {
            when (model.tab) {
                Tab.Shelf -> ShelfScreen(model, import)
                Tab.Library -> LibraryScreen(model)
                Tab.Sources -> Catalogs(model)
                Tab.Settings -> SettingsScreen(model)
            }
        }
        if (rail) Row(Modifier.fillMaxSize()) {
            NavigationRail(
                containerColor = MaterialTheme.colorScheme.surface,
                header = { BrandMark(36.dp, Modifier.padding(vertical = 12.dp)) },
            ) {
                Spacer(Modifier.weight(1f))
                destinations.forEach { d ->
                    NavigationRailItem(
                        selected = model.tab == d.tab, onClick = { model.tab = d.tab },
                        icon = { Icon(if (model.tab == d.tab) d.selected else d.idle, null) },
                        label = { Text(d.label) },
                        colors = NavigationRailItemDefaults.colors(
                            selectedIconColor = MaterialTheme.colorScheme.onPrimary,
                            indicatorColor = MaterialTheme.colorScheme.primary,
                        ),
                    )
                }
                Spacer(Modifier.weight(1f))
            }
            Box(Modifier.weight(1f).fillMaxHeight().navigationBarsPadding()) { content() }
        } else Column(Modifier.fillMaxSize()) {
            Box(Modifier.weight(1f)) { content() }
            NavigationBar(containerColor = MaterialTheme.colorScheme.surface) {
                destinations.forEach { d ->
                    NavigationBarItem(
                        selected = model.tab == d.tab, onClick = { model.tab = d.tab },
                        icon = { Icon(if (model.tab == d.tab) d.selected else d.idle, null) },
                        label = { Text(d.label) },
                        colors = NavigationBarItemDefaults.colors(
                            selectedIconColor = MaterialTheme.colorScheme.onPrimary,
                            indicatorColor = MaterialTheme.colorScheme.primary,
                        ),
                    )
                }
            }
        }
    }
}
