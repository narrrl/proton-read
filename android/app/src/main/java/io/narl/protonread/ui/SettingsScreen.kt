package io.narl.protonread.ui

import android.text.format.DateUtils
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AccountCircle
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import io.narl.protonread.Paper
import io.narl.protonread.Progress
import io.narl.protonread.Settings
import io.narl.protonread.ShelfModel
import io.narl.protonread.Spread
import io.narl.protonread.Tab
import io.narl.protonread.Turn
import io.narl.protonread.sizeLabel
import io.narl.protonread.ui.theme.Pill
import io.narl.protonread.ui.theme.ThemeMode
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.read_bridge.Storage

@Composable
internal fun SettingsScreen(model: ShelfModel) {
    val settings by model.prefs.state.collectAsState()
    val update = model.prefs::update
    val context = LocalContext.current
    var notices by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize()) {
        PageBar("Settings")
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(bottom = 32.dp)) {
            Group("Appearance") {
                Label("Theme")
                Padded { Choice(ThemeMode.entries.map { it.label }, settings.theme.ordinal) { i ->
                    update { it.copy(theme = ThemeMode.entries[i]) }
                } }
            }
            Group("Reader") {
                Label("Direction for new series")
                Padded { Choice(listOf("Left to right", "Right to left"), if (settings.defaultRtl) 1 else 0) { i ->
                    update { it.copy(defaultRtl = i == 1) }
                } }
                Label("Pages at a time")
                Padded { Choice(Spread.entries.map { it.label }, settings.spread.ordinal) { i ->
                    update { it.copy(spread = Spread.entries[i]) }
                } }
                Text("Auto shows two pages in landscape on wide screens. Covers and landscape pages stay single.",
                    Modifier.padding(horizontal = 16.dp, vertical = 4.dp), style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                Label("Page turn")
                Padded { Choice(Turn.entries.map { it.label }, settings.turn.ordinal) { i ->
                    update { it.copy(turn = Turn.entries[i]) }
                } }
                Label("Page background")
                Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Paper.entries.forEach { p ->
                        FilterChip(settings.paper == p, { update { it.copy(paper = p) } }, { Text(p.label) },
                            leadingIcon = { Box(Modifier.size(14.dp).background(Color(p.argb), Pill)) })
                    }
                }
                Label("Gap between long-strip pages")
                Padded { Choice(listOf("None", "Small", "Large"), when (settings.stripGap) { 0 -> 0; 8 -> 1; else -> 2 }) { i ->
                    update { it.copy(stripGap = listOf(0, 8, 24)[i]) }
                } }
                Toggle("Tap the edges to turn", "Off: taps show the controls, swipes still turn pages.", settings.tapZones) { v ->
                    update { it.copy(tapZones = v) }
                }
                Toggle("Volume keys turn pages", "Volume down goes forward.", settings.volumeKeys) { v ->
                    update { it.copy(volumeKeys = v) }
                }
                Toggle("Keep the screen on", "While a page is open.", settings.keepAwake) { v ->
                    update { it.copy(keepAwake = v) }
                }
            }
            Group("Offline reading") { Offline(model, settings) }
            Group("Sync") { SyncSettings(model) }
            Group("Account") {
                ListItem(
                    headlineContent = { Text(model.username.ifEmpty { "Not signed in" }) },
                    supportingContent = {
                        Text(if (model.username.isEmpty()) "Public shares and files work without an account."
                        else "Manage folders and sign out in Sources.")
                    },
                    leadingContent = { Icon(Icons.Default.AccountCircle, null) },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.clickable { model.tab = Tab.Sources },
                )
            }
            Group("About") {
                val version = remember {
                    runCatching { context.packageManager.getPackageInfo(context.packageName, 0).versionName }
                        .getOrNull().orEmpty()
                }
                ListItem(
                    headlineContent = { Text("Proton Read $version") },
                    supportingContent = { Text("Unofficial community app. Not affiliated with Proton AG.") },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                )
                ListItem(
                    headlineContent = { Text("Open-source licenses") },
                    supportingContent = { Text("Inter typeface, SIL Open Font License 1.1") },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.clickable { notices = true },
                )
            }
        }
    }
    if (notices) {
        val text = remember {
            runCatching { context.assets.open("licenses/Inter-OFL.txt").bufferedReader().use { it.readText() } }
                .getOrDefault("License text unavailable.")
        }
        AlertDialog(
            onDismissRequest = { notices = false },
            title = { Text("Inter") },
            text = { Text(text, Modifier.verticalScroll(rememberScrollState()), style = MaterialTheme.typography.bodySmall) },
            confirmButton = { TextButton({ notices = false }) { Text("Close") } },
        )
    }
}

@Composable
private fun Offline(model: ShelfModel, settings: Settings) {
    var storage by remember { mutableStateOf<Storage?>(null) }
    var cleared by remember { mutableIntStateOf(0) }
    LaunchedEffect(cleared, model.downloads) {
        storage = withContext(Dispatchers.IO) { runCatching { model.drive.storage() }.getOrNull() }
    }
    Toggle("Save over Wi-Fi only", "Off: saving also uses mobile data.", settings.wifiOnly, model::setWifiOnly)
    val moving = model.downloads.count { it.state == "queued" || it.state == "running" }
    val stopped = model.downloads.count { it.state == "paused" || it.state == "failed" }
    Entry("Saved files", "${model.downloads.count { it.state == "saved" }} files, ${sizeLabel(storage?.saved?.toLong() ?: 0)}") {
        model.progress = Progress.Offline; model.tab = Tab.Library
    }
    if (moving > 0) Entry("Pause saving", if (moving == 1) "1 file to go" else "$moving files to go") { model.pauseDownloads() }
    else if (stopped > 0) Entry("Continue saving", if (stopped == 1) "1 file stopped" else "$stopped files stopped") { model.resumeDownloads() }
    Entry("Clear cache", "${sizeLabel(storage?.cache?.toLong() ?: 0)} of pages and covers. Saved files stay.") {
        model.runJob({ model.drive.clearCache() }) { cleared++; model.say("Cache cleared") }
    }
}

@Composable
private fun SyncSettings(model: ShelfModel) {
    var deleting by remember { mutableStateOf(false) }
    val time = model.synced
    if (model.username.isEmpty()) {
        Entry("Sync across devices", "Sign in to Proton Drive first.") { model.tab = Tab.Sources }
        return
    }
    Toggle("Sync across devices",
        "Keeps places, read marks and bookmarks of Drive series in a small encrypted file in your own Drive.",
        time != null) { model.setSync(it) }
    if (time != null) Entry(if (model.syncing) "Syncing…" else "Sync now",
        if (time == 0L) "Not synced yet" else "Last synced " +
            DateUtils.getRelativeTimeSpanString(time, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS)) {
        model.sync(quiet = false)
    }
    Entry("Delete synced data", "Turns sync off and moves its files in Drive to the trash.") { deleting = true }
    if (deleting) AlertDialog(
        onDismissRequest = { deleting = false },
        title = { Text("Delete synced data?") },
        text = { Text("The sync files of all your devices move to Drive's trash. Places and bookmarks stay on each device.") },
        confirmButton = { Button({ deleting = false; model.deleteSynced() }) { Text("Delete") } },
        dismissButton = { TextButton({ deleting = false }) { Text("Cancel") } },
    )
}

@Composable
private fun Entry(title: String, detail: String, onClick: () -> Unit) {
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = { Text(detail) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.clickable(onClick = onClick),
    )
}

@Composable
private fun Group(title: String, content: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.padding(top = 12.dp)) {
        Text(title, Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary)
        content()
        HorizontalDivider(Modifier.padding(top = 12.dp), color = MaterialTheme.colorScheme.outlineVariant)
    }
}

@Composable
private fun Label(text: String) {
    Text(text, Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 6.dp),
        style = MaterialTheme.typography.labelLarge)
}

@Composable
private fun Padded(content: @Composable () -> Unit) {
    Box(Modifier.padding(horizontal = 16.dp)) { content() }
}

@Composable
private fun Toggle(title: String, detail: String, value: Boolean, change: (Boolean) -> Unit) {
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = { Text(detail) },
        trailingContent = { Switch(value, change) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.clickable { change(!value) },
    )
}
