package io.narl.protonread.ui

import android.annotation.SuppressLint
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.AccountCircle
import androidx.compose.material.icons.filled.Cloud
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Link
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Visibility
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import io.narl.protonread.ShelfModel
import io.narl.protonread.Tab
import io.narl.protonread.ui.theme.LocalBrand
import io.narl.protonread.ui.theme.Pill
import uniffi.read_bridge.SourceRow
import uniffi.read_bridge.solved

@Composable
internal fun Field(
    label: String, value: String, secret: Boolean = false,
    keyboard: KeyboardType = if (secret) KeyboardType.Password else KeyboardType.Text,
    autofill: ContentType? = null, enabled: Boolean = true, change: (String) -> Unit
) {
    var reveal by remember(label) { mutableStateOf(false) }
    OutlinedTextField(
        value, change, Modifier.fillMaxWidth().padding(top = 12.dp).semantics {
            if (autofill != null) contentType = autofill
        },
        singleLine = true, enabled = enabled,
        keyboardOptions = KeyboardOptions(keyboardType = keyboard, autoCorrectEnabled = false),
        label = { Text(label) },
        shape = MaterialTheme.shapes.small,
        visualTransformation = if (secret && !reveal) PasswordVisualTransformation() else VisualTransformation.None,
        trailingIcon = if (secret) {
            { TextButton({ reveal = !reveal }, enabled = enabled) { Text(if (reveal) "Hide" else "Show") } }
        } else null
    )
}

private fun kindIcon(kind: String) = when {
    kind.contains("device", ignoreCase = true) -> Icons.Default.Computer
    kind.contains("share", ignoreCase = true) || kind.contains("link", ignoreCase = true) -> Icons.Default.Link
    else -> Icons.Default.Folder
}

/** Drive folders and public shares: the Sources tab. */
@Composable
internal fun Catalogs(model: ShelfModel) {
    var screen by remember { mutableStateOf("sources") }
    var path by remember { mutableStateOf(emptyList<SourceRow>()) }
    var folders by remember { mutableStateOf(emptyList<SourceRow>()) }
    var label by remember { mutableStateOf("") }
    var link by remember { mutableStateOf("") }
    var user by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var answer by remember { mutableStateOf("") }
    var challenge by remember { mutableStateOf("") }
    var removing by remember { mutableStateOf<SourceRow?>(null) }
    var logout by remember { mutableStateOf(false) }
    fun browse(next: List<SourceRow>) {
        model.runJob({ model.drive.folders(next.lastOrNull()?.id.orEmpty()) }) {
            folders = it
            path = next
            label = next.lastOrNull()?.name.orEmpty()
            screen = "folders"
        }
    }
    fun reset() {
        password = ""; answer = ""; link = ""; label = ""; challenge = ""
        screen = "sources"
        path = emptyList()
        folders = emptyList()
    }
    fun back() {
        if (model.busy) return
        when {
            screen == "sources" -> model.tab = Tab.Shelf
            screen == "folders" && path.isNotEmpty() -> browse(path.dropLast(1))
            else -> {
                if (screen in listOf("login", "mailbox", "code")) model.runJob({ model.drive.cancel() }) {}
                reset()
            }
        }
    }
    fun signIn(response: String) {
        val secret = password
        val address = user.trim()
        answer = ""
        model.runJob({
            if (secret.isNotEmpty()) model.drive.cancel()
            model.drive.login(address, secret, response)
        }, onFailure = { if (screen == "code") screen = "login" }) { step ->
            if (step.startsWith("https://verify.proton.me/")) {
                challenge = step
            } else {
                password = ""
                if (step == "done") {
                    model.username = address
                    model.say("Signed in. Choose a folder to add.")
                    reset()
                    browse(emptyList())
                } else screen = step
            }
        }
    }
    LaunchedEffect(model.sourcesIntent) {
        when (model.sourcesIntent) {
            "link" -> screen = "link"
            "drive" -> if (model.username.isEmpty()) screen = "login" else browse(emptyList())
        }
        model.sourcesIntent = null
    }
    BackHandler(enabled = screen != "sources") { back() }
    Column(Modifier.fillMaxSize().imePadding()) {
        PageBar(
            when (screen) {
                "link" -> "Public share"
                "folders" -> path.lastOrNull()?.name ?: "Proton Drive"
                "sources" -> "Sources"
                "mailbox" -> "Unlock mailbox"
                "code" -> "Two-factor authentication"
                else -> "Sign in to Proton"
            },
            navigation = {
                if (screen != "sources") IconButton(::back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") }
            },
        )
        if (model.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        when (screen) {
            "sources" -> LazyColumn(contentPadding = PaddingValues(bottom = 24.dp)) {
                item {
                    Column(Modifier.padding(horizontal = 16.dp)) {
                        Text("Each source includes the CBZ and ZIP files in a folder and its subfolders. Drive files are never changed.",
                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Card(
                            Modifier.fillMaxWidth().padding(top = 16.dp),
                            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
                        ) {
                            Column(Modifier.padding(16.dp)) {
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Icon(Icons.Default.AccountCircle, null, Modifier.padding(end = 12.dp))
                                    Column(Modifier.weight(1f)) {
                                        Text(model.username.ifEmpty { "Proton Drive" }, style = MaterialTheme.typography.titleSmall)
                                        Text(if (model.username.isEmpty()) "Sign in to add folders and device backups" else "Signed in",
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    }
                                    if (model.username.isNotEmpty()) TextButton({ logout = true }, enabled = !model.busy) { Text("Sign out") }
                                }
                                Button({
                                    if (model.username.isEmpty()) screen = "login" else browse(emptyList())
                                }, Modifier.fillMaxWidth().padding(top = 12.dp), shape = Pill, enabled = !model.busy) {
                                    Icon(Icons.Default.Cloud, null, Modifier.padding(end = 8.dp))
                                    Text(if (model.username.isEmpty()) "Sign in to Proton Drive" else "Browse Drive and devices")
                                }
                                FilledTonalButton({ screen = "link" }, Modifier.fillMaxWidth().padding(top = 8.dp),
                                    shape = Pill, enabled = !model.busy) {
                                    Icon(Icons.Default.Link, null, Modifier.padding(end = 8.dp))
                                    Text("Add a public share link")
                                }
                            }
                        }
                        if (model.sources.isNotEmpty()) SectionHeading("Your sources", Modifier.padding(top = 16.dp))
                    }
                }
                items(model.sources, key = { it.id }) { source -> SourceItem(model, source) { removing = source } }
            }
            "folders" -> Column(Modifier.padding(horizontal = 16.dp)) {
                if (path.isNotEmpty()) {
                    Text(path.joinToString(" / ") { it.name }, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Field("Source name", label) { label = it }
                    Button({
                        val folder = path.last().id
                        val title = label.trim()
                        model.updateCatalogs("Source added. Its series are on your shelf.", ::reset) { model.drive.addFolder(title, folder) }
                    }, Modifier.fillMaxWidth().padding(vertical = 12.dp), shape = Pill,
                        enabled = !model.busy && label.isNotBlank()) { Text("Add this folder") }
                }
                LazyColumn {
                    if (folders.isEmpty() && !model.busy) item {
                        Text("No subfolders here. Add this folder to scan its files.",
                            color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(vertical = 16.dp))
                    }
                    items(folders, key = { it.id }) { folder ->
                        ListItem(
                            headlineContent = { Text(folder.name) },
                            supportingContent = { Text(folder.kind) },
                            leadingContent = { Icon(kindIcon(folder.kind), null) },
                            trailingContent = { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, null) },
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            modifier = Modifier.clickable(enabled = !model.busy) { browse(path + folder) },
                        )
                    }
                }
            }
            "link" -> Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp)) {
                Text("Paste the full Proton Drive link, including the part after #. No account is needed.",
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
                Field("Source name (optional)", label) { label = it }
                Field("Share link", link, true) { link = it }
                Field("Share password (optional)", password, true) { password = it }
                Button({
                    val url = link.trim()
                    val secret = password
                    val title = label.trim()
                    model.updateCatalogs("Share added. Its series are on your shelf.", ::reset) { model.drive.addLink(title, url, secret) }
                }, Modifier.fillMaxWidth().padding(top = 16.dp), shape = Pill,
                    enabled = !model.busy && link.isNotBlank()) { Text("Add share") }
            }
            else -> Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 16.dp)) {
                if (screen == "login") {
                    Text("Unofficial community app. Android Keystore protects your session. Your password is never saved.",
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Field("Proton email or username", user, keyboard = KeyboardType.Email, autofill = ContentType.Username, enabled = !model.busy) { user = it }
                    Field("Password", password, true, autofill = ContentType.Password, enabled = !model.busy) { password = it }
                } else if (screen == "code") {
                    Text("Enter the code from your authenticator app.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Field("Authenticator code", answer, true, KeyboardType.NumberPassword, enabled = !model.busy) { answer = it }
                } else {
                    Text("This account uses a separate mailbox password.", color = MaterialTheme.colorScheme.onSurfaceVariant)
                    Field("Mailbox password", answer, true, enabled = !model.busy) { answer = it }
                }
                Button({ signIn(answer) }, Modifier.fillMaxWidth().padding(top = 16.dp), shape = Pill, enabled = !model.busy &&
                    (if (screen == "login") user.isNotBlank() && password.isNotEmpty() else answer.isNotEmpty())) { Text("Continue") }
            }
        }
    }
    if (challenge.isNotEmpty()) Verification(challenge, { challenge = ""; signIn(it) }, { challenge = "" })
    if (logout || removing != null) {
        val target = removing
        AlertDialog(onDismissRequest = { removing = null; logout = false },
            title = { Text(if (target == null) "Sign out?" else "Remove ${target.name}?") },
            text = { Text("This clears the local catalog, reading positions and bookmarks for " +
                (if (target == null) "all account folders. Public shares stay available." else "this source.") +
                " Drive files stay untouched.") },
            confirmButton = { Button({
                removing = null; logout = false
                model.updateCatalogs(if (target == null) "Signed out" else "Source removed") {
                    if (target == null) model.drive.logout() else model.drive.remove(target.id)
                }
            }, colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error,
                contentColor = MaterialTheme.colorScheme.onError)) { Text(if (target == null) "Sign out" else "Remove") } },
            dismissButton = { TextButton({ removing = null; logout = false }) { Text("Cancel") } })
    }
}

@Composable
private fun SourceItem(model: ShelfModel, source: SourceRow, remove: () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val count = model.titles.count { it.source == source.id }
    val view = { model.source = source.id; model.tab = Tab.Library }
    ListItem(
        headlineContent = { Text(source.name) },
        supportingContent = { Text("${source.kind} · $count ${if (count == 1) "series" else "series"}") },
        leadingContent = { Icon(kindIcon(source.kind), null, tint = LocalBrand.current.accentInk) },
        trailingContent = {
            Box {
                IconButton({ menu = true }) { Icon(Icons.Default.MoreVert, "Actions for ${source.name}") }
                DropdownMenu(menu, { menu = false }) {
                    DropdownMenuItem({ Text("View in Library") }, { menu = false; view() },
                        leadingIcon = { Icon(Icons.Default.Visibility, null) })
                    DropdownMenuItem({ Text("Scan for changes") }, {
                        menu = false
                        model.updateCatalogs("${source.name} refreshed") { model.drive.refresh(source.id) }
                    }, enabled = !model.busy, leadingIcon = { Icon(Icons.Default.Refresh, null) })
                    DropdownMenuItem({ Text("Remove") }, { menu = false; remove() }, enabled = !model.busy,
                        leadingIcon = { Icon(Icons.Default.Delete, null) })
                }
            }
        },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.clickable(enabled = !model.busy, onClick = view),
    )
}

@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun Verification(url: String, onSolved: (String) -> Unit, cancel: () -> Unit) {
    Dialog(onDismissRequest = cancel) {
        AndroidView(modifier = Modifier.fillMaxWidth().height(510.dp), factory = { context ->
            WebView(context).apply {
                settings.javaScriptEnabled = true
                settings.domStorageEnabled = true
                settings.allowFileAccess = false
                settings.allowContentAccess = false
                val web = this
                var answered = false
                addJavascriptInterface(object {
                    @JavascriptInterface fun result(message: String) {
                        if (message.length <= 32768 && solved(message)) web.post {
                            if (!answered && web.url?.startsWith("https://verify.proton.me/") == true) {
                                answered = true
                                onSolved(message)
                            }
                        }
                    }
                }, "readVerification")
                webViewClient = object : WebViewClient() {
                    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) =
                        request.url.scheme != "https" || request.url.host?.endsWith(".proton.me") != true
                    override fun onPageFinished(view: WebView, url: String?) {
                        if (url?.startsWith("https://verify.proton.me/") == true) view.evaluateJavascript("""
                            window.addEventListener('message', e => {
                              if (e.origin === location.origin) readVerification.result(JSON.stringify(e.data))
                            })
                        """, null)
                    }
                }
                loadUrl(url)
            }
        }, onRelease = { it.destroy() })
    }
}
