package io.narl.protonread

import android.app.Application
import android.net.Uri
import android.provider.OpenableColumns
import android.util.LruCache
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.unit.IntSize
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.read_bridge.*
import java.io.File

internal enum class Tab { Shelf, Library, Sources, Settings }

internal data class Snack(val text: String, val action: String? = null, val onAction: () -> Unit = {})

/** Shown instead of crossing into another file: where reading goes next. */
internal data class EndCard(val next: Place?, val label: String)

/** Files chosen in the picker or handed over by another app, waiting for a series name. */
internal data class Incoming(val files: List<Pair<Uri, String>>, val series: String)

/** A PDF in Drive that has to be saved before [place] can be shown. */
internal data class Gate(val place: Place, val rtl: Boolean)

/** How old a catalog may get before the app looks for new files by itself. */
private const val STALE_MS = 6L * 60 * 60 * 1000

internal class ShelfModel(private val app: Application) : AndroidViewModel(app) {
    val prefs = Prefs(app)
    private val shelf by lazy { Bookshelf(File(app.noBackupFilesDir, "library").path, PdfDocuments) }
    private var reader: Reader? = null
    val drive by lazy { DriveRuntime.drive(app) }

    // Navigation.
    var tab by mutableStateOf(Tab.Shelf)
    var search by mutableStateOf(false)
    /** A Sources form to open next: "drive" or "link". */
    var sourcesIntent by mutableStateOf<String?>(null)

    // Shelf and library.
    var titles by mutableStateOf(emptyList<Title>())
    var loaded by mutableStateOf(false)
    var sources by mutableStateOf(emptyList<SourceRow>())
    var username by mutableStateOf("")
    var query by mutableStateOf("")
    var progress by mutableStateOf(Progress.All)
    var source by mutableStateOf("")
    var sort by mutableStateOf(Sort.Recent)
    var grid by mutableStateOf(true)

    // The open title.
    var opened by mutableStateOf<Title?>(null)
    var coverSlot by mutableStateOf("")
    var book by mutableStateOf<Book?>(null)
    var remoteId by mutableStateOf<String?>(null)
    var info by mutableStateOf("")
    var match by mutableStateOf<MangaMatch?>(null)
    var results by mutableStateOf(emptyList<MangaMatch>())
    var marks by mutableStateOf(emptyList<Item>())

    // The reader.
    internal var page by mutableStateOf<VisiblePage?>(null)
    internal var companion by mutableStateOf<VisiblePage?>(null)
    /** Ready to slide in while the finger still moves. */
    var forwardPage by mutableStateOf<Pair<VisiblePage, VisiblePage?>?>(null)
    var backwardPage by mutableStateOf<Pair<VisiblePage, VisiblePage?>?>(null)
    /** Turns asked for by keys, for the reader to animate. */
    val turns = Channel<Boolean>(Channel.CONFLATED)
    var gate by mutableStateOf<Gate?>(null)
    var loading by mutableStateOf(false)
    /** The reader is on screen, possibly still waiting for its first page. */
    var reading by mutableStateOf(false)
    var ending by mutableStateOf<EndCard?>(null)
    var strip by mutableStateOf(false)
    var crossfade by mutableStateOf(false)
    private var spreads = false
    private var viewport = IntSize(1080, 1920)

    // Offline copies, sync and importing.
    var downloads by mutableStateOf(emptyList<DownloadRow>())
    /** When this device last synced, 0 if not yet, null while sync is off. */
    var synced by mutableStateOf<Long?>(null)
    var syncing by mutableStateOf(false)
    var refreshing by mutableStateOf(false)
    var incoming by mutableStateOf<Incoming?>(null)

    var busy by mutableStateOf(false)
    var notice by mutableStateOf("")
    var revision by mutableIntStateOf(0)
    var importing by mutableStateOf<Pair<Int, Int>?>(null)
    val snacks = Channel<Snack>(Channel.BUFFERED)

    /** Shows [value] as a snackbar. Kept as a property for the catalog forms. */
    var error: String?
        get() = null
        set(value) { if (value != null) snacks.trySend(Snack(value)) }

    fun say(text: String, action: String? = null, onAction: () -> Unit = {}) {
        snacks.trySend(Snack(text, action, onAction))
    }

    private fun report(e: Throwable) {
        error = when (e) {
            is ReadException.Failed -> e.detail
            is ReadException.Unsaved -> e.detail
            else -> e.message ?: "Could not open this file"
        }
    }

    // Each kind of work waits only behind its own: a jump must not queue
    // behind pages nobody has asked for yet.
    private val coverLane = Dispatchers.IO.limitedParallelism(2)
    private val pageLane = Dispatchers.IO.limitedParallelism(1)
    private val aheadLane = Dispatchers.IO.limitedParallelism(2)
    private val covers = object : LruCache<String, ImageBitmap>(48 * 1024 * 1024) {
        override fun sizeOf(key: String, value: ImageBitmap) = value.width * value.height * 4
    }

    fun <T> runJob(work: () -> T, onFailure: () -> Unit = {}, apply: (T) -> Unit) {
        if (busy) return
        busy = true
        viewModelScope.launch {
            try {
                apply(withContext(Dispatchers.IO) { work() })
            } catch (e: Exception) {
                onFailure()
                report(e)
            } finally { busy = false; importing = null }
        }
    }

    init {
        refresh()
        watchDownloads()
        viewModelScope.launch {
            // Look for new files quietly, but never under an open page.
            val found = withContext(Dispatchers.IO) { runCatching { drive.refreshStale(STALE_MS) } }
            if (found.getOrDefault(false)) { revision++; if (!reading) refresh() }
            sync()
        }
    }

    /** Scan every source for changes: pull to refresh. */
    fun rescan() {
        if (refreshing) return
        refreshing = true
        viewModelScope.launch {
            withContext(Dispatchers.IO) { runCatching { drive.refreshStale(0) } }
                .onSuccess { if (!it && sources.isNotEmpty()) error = "Drive is out of reach. Showing what is stored here." }
                .onFailure(::report)
            revision++
            sync()
            refresh()
            refreshing = false
        }
    }

    /** Reload every series and catalog. The shelf keeps its order until this runs. */
    fun refresh() {
        viewModelScope.launch {
            val local = withContext(Dispatchers.IO) {
                runCatching {
                    shelf.series().mapNotNull { name ->
                        runCatching { shelf.preview(name) }.getOrNull()?.let { e ->
                            Title("$LOCAL:$name", name, LOCAL, "On this device", e.detail, e.started,
                                e.updated, e.added, e.resumeLabel, e.percent.toInt(), e.finished)
                        }
                    }
                }
            }
            val remote = withContext(Dispatchers.IO) {
                runCatching { Triple(drive.sources(), drive.titles(), drive.username()) }
            }
            local.onFailure(::report)
            remote.onSuccess { (all, books, account) ->
                sources = all
                username = account
                if (source.isNotEmpty() && source != LOCAL && all.none { it.id == source }) source = ""
            }.onFailure { error = "Drive unavailable. " + it.message }
            val names = sources.associate { it.id to it.name }
            titles = local.getOrDefault(emptyList()) + remote.getOrNull()?.second.orEmpty().map {
                Title("remote:${it.id}", it.name, it.source, names[it.source].orEmpty(), it.detail,
                    it.started, it.updated, it.added, if (it.started) it.detail else "", it.percent.toInt(),
                    it.finished, it.files.toInt(), it.saved.toInt())
            }
            loaded = true
            synced = withContext(Dispatchers.IO) { runCatching { drive.synced() }.getOrNull() }
        }
    }

    fun updateCatalogs(message: String = "", onSuccess: () -> Unit = {}, change: () -> Unit = {}) = runJob({
        change()
    }) {
        notice = message
        if (message.isNotEmpty()) say(message)
        revision++
        refresh()
        onSuccess()
    }

    suspend fun cover(t: Title): ImageBitmap? {
        covers.get(t.key)?.let { return it }
        return withContext(coverLane) {
            runCatching {
                val chosen = runCatching { drive.cover(if (t.local) t.key else t.id) }.getOrNull()
                if (chosen != null && chosen.isNotEmpty()) decode(chosen, 640, 960)
                else if (t.local) shelf.cover(t.name).draw(640, 960) else null
            }.getOrNull()?.also { covers.put(t.key, it) }
        }
    }

    fun lookup(text: String) = runJob({ drive.search(text) }) {
        results = it
        if (it.isEmpty()) error = "No manga found. Try another spelling."
    }

    private val metadataKey get() = remoteId ?: "$LOCAL:" + book!!.series

    fun selectMatch(item: MangaMatch?) {
        val key = metadataKey
        runJob({ drive.choose(key, item) }) {
            match = item
            results = emptyList()
            search = false
            opened?.let { covers.remove(it.key) }
            revision++
            say(if (item == null) "Match cleared" else "Using ${item.title}")
        }
    }

    // Opening titles.

    fun openTitle(t: Title, resume: Boolean = false, slot: String = "") {
        // runJob drops work while another job runs; opening the reader first would strand it.
        if (busy) return
        coverSlot = slot
        opened = t
        strip = prefs.strip(t.key)
        reading = resume
        if (t.local) open(t.name, resume) else openRemote(t.id, resume)
    }

    private fun startingDirection(b: Book) =
        if (b.resumeLabel.isEmpty()) b.copy(rtl = prefs.state.value.defaultRtl) else b

    private fun openRemote(id: String, resume: Boolean) = runJob({
        val opened = drive.book(id)
        Triple(opened, drive.bookmarks(id), drive.info(id) to drive.matching(id))
    }, onFailure = { reading = false; opened = null }) { (opened, saved, details) ->
        reader?.close()
        reader = null
        clearPages()
        remoteId = id
        book = startingDirection(opened)
        marks = saved
        info = details.first
        match = details.second
        if (resume) show(opened.resume)
    }

    private fun open(title: String, resume: Boolean) = runJob({
        val session = shelf.open(title)
        Triple(session, session.book(), session.bookmarks() to runCatching { drive.matching("$LOCAL:$title") }.getOrNull())
    }, onFailure = { reading = false; opened = null }) { (session, opened, state) ->
        reader?.close()
        reader = session
        clearPages()
        remoteId = null
        book = startingDirection(opened)
        marks = state.first
        match = state.second
        info = ""
        if (resume) show(opened.resume)
    }

    fun sample() = runJob({
        makeSample(app.cacheDir) { filename, file -> shelf.importCopy(SAMPLE, filename, file.path) }
    }) {
        say("Added $SAMPLE")
        refresh()
    }

    /** Files from the picker or another app. Asks for the series they belong to. */
    fun receive(uris: List<Uri>) {
        viewModelScope.launch {
            val named = withContext(Dispatchers.IO) { uris.mapNotNull { uri -> nameOf(uri)?.let { uri to it } } }
            val files = named.filter { isReadable(it.second) }
            if (files.isEmpty()) {
                error = if (named.isEmpty()) "Could not read this file. Share it with Proton Read from the other app."
                    else "Proton Read opens CBZ, ZIP and PDF files."
                return@launch
            }
            if (files.size < uris.size) say("Left out ${uris.size - files.size} files that are not CBZ, ZIP or PDF")
            incoming = Incoming(files, seriesName(files.first().second))
        }
    }

    private fun nameOf(uri: Uri): String? = runCatching {
        if (uri.scheme == "file") return uri.lastPathSegment
        app.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
            ?.use { if (it.moveToFirst()) it.getString(0) else null }
    }.getOrNull()

    fun add(title: String, files: List<Pair<Uri, String>>) = runJob({
        val failures = mutableListOf<String>()
        for ((i, file) in files.withIndex()) {
            viewModelScope.launch { importing = i to files.size }
            try {
                val temp = File.createTempFile("import-", ".tmp", app.cacheDir)
                try {
                    checkNotNull(app.contentResolver.openInputStream(file.first)).use { input ->
                        temp.outputStream().use { output -> input.copyTo(output) }
                    }
                    shelf.importCopy(title.trim(), file.second, temp.path)
                } finally { temp.delete() }
            } catch (e: Exception) {
                failures.add((e as? ReadException.Failed)?.detail ?: e.message ?: "Unreadable file")
            }
        }
        failures to files.size
    }) { (failures, total) ->
        val name = title.trim()
        if (failures.isNotEmpty()) error = "Skipped ${failures.size} of $total files. ${failures.first()}"
        else say("Added $total ${if (total == 1) "file" else "files"} to $name", "Open") {
            titles.firstOrNull { it.key == "$LOCAL:$name" }?.let { openTitle(it) }
        }
        covers.remove("$LOCAL:$name")
        revision++
        refresh()
    }

    // Read marks.

    /** Mark chapters or files of the open book. */
    fun mark(item: Item, read: Boolean) {
        val id = remoteId
        val session = reader
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { if (id == null) session!!.mark(item.keys, read) else drive.mark(id, item.keys, read) }
            }.onSuccess { book = it }.onFailure(::report)
        }
    }

    /** Mark a whole series. Unread also forgets the place in it. */
    fun markSeries(t: Title, read: Boolean, then: () -> Unit = {}) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching {
                    if (t.local) shelf.markSeries(t.name, read) else drive.markSeries(t.id, read)
                    if (book == null) null else if (t.local) reader?.book() else drive.book(t.id)
                }
            }.onSuccess {
                if (it != null) book = it
                refresh()
                then()
            }.onFailure(::report)
        }
    }

    /** From the first page, forgetting that the series was finished. */
    fun readAgain() {
        val t = opened ?: return
        markSeries(t, false) { show(Place(0u, 0u)) }
    }

    // Offline copies.

    fun download(release: Int): DownloadRow? =
        downloads.firstOrNull { it.series == remoteId && it.release.toInt() == release }

    fun save(id: String, releases: List<UInt>) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { runCatching { drive.save(id, releases) } }
                .onSuccess {
                    DownloadWorker.start(app, prefs.state.value.wifiOnly)
                    watchDownloads()
                }.onFailure(::report)
        }
    }

    fun unsave(id: String, releases: List<UInt>) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { runCatching { drive.unsave(id, releases) } }.onFailure(::report)
            watchDownloads()
            refresh()
        }
    }

    fun pauseDownloads() {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { runCatching { drive.pauseDownloads() } }.onFailure(::report)
            watchDownloads()
        }
    }

    /** Continue what was paused or failed. */
    fun resumeDownloads() {
        val waiting = downloads.filter { it.state == "paused" || it.state == "failed" }
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                runCatching { waiting.groupBy { it.series }.forEach { (id, rows) -> drive.save(id, rows.map { it.release }) } }
            }.onFailure(::report)
            DownloadWorker.start(app, prefs.state.value.wifiOnly)
            watchDownloads()
        }
    }

    fun setWifiOnly(enabled: Boolean) {
        prefs.update { it.copy(wifiOnly = enabled) }
        if (downloads.any { it.state == "queued" || it.state == "running" }) DownloadWorker.start(app, enabled)
    }

    private var watchJob: Job? = null

    /** Follow the queue while something in it moves. */
    private fun watchDownloads() {
        watchJob?.cancel()
        watchJob = viewModelScope.launch {
            while (true) {
                val before = downloads.count { it.state == "saved" }
                downloads = withContext(Dispatchers.IO) { runCatching { drive.downloads() }.getOrDefault(emptyList()) }
                gate?.let { g ->
                    if (download(g.place.release.toInt())?.state == "saved") show(g.place, g.rtl)
                }
                if (downloads.count { it.state == "saved" } != before && !reading) refresh()
                if (downloads.none { it.state == "queued" || it.state == "running" }) break
                delay(700)
            }
        }
    }

    // Sync.

    fun setSync(enabled: Boolean) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { runCatching { drive.setSync(enabled); drive.synced() } }
                .onSuccess { synced = it; if (enabled) sync(quiet = false) }
                .onFailure(::report)
        }
    }

    /** Exchange places and marks with other devices, if sync is on. */
    fun sync(quiet: Boolean = true) {
        if (syncing) return
        syncing = true
        viewModelScope.launch {
            withContext(Dispatchers.IO) { runCatching { drive.syncNow() to drive.synced() } }
                .onSuccess { (changed, time) ->
                    synced = time
                    if (changed.isNotEmpty()) {
                        if (!reading) refresh()
                        remoteId?.takeIf { it in changed }?.let { adoptPlace(it) }
                    }
                }.onFailure { if (!quiet) report(it) }
            syncing = false
        }
    }

    /** Another device moved the open book. Never move an open page: offer it. */
    private suspend fun adoptPlace(id: String) {
        val fresh = withContext(Dispatchers.IO) { runCatching { drive.book(id) }.getOrNull() } ?: return
        if (remoteId != id) return
        val here = page?.place
        if (!reading) book = fresh
        else if (here != null && fresh.resume != here) {
            say("Another device is at ${fresh.resumeLabel}", "Go there") { show(fresh.resume, fresh.rtl, jump = true) }
        }
    }

    fun deleteSynced() = runJob({ drive.deleteSynced() }) {
        synced = null
        say("Sync is off and its files are in Drive's trash")
    }

    fun remove(title: String) = runJob({
        runCatching { drive.choose("$LOCAL:$title", null) }
        shelf.removeSeries(title)
    }) {
        reader?.close()
        reader = null
        book = null
        opened = null
        marks = emptyList()
        clearPages()
        covers.remove("$LOCAL:$title")
        say("Removed $title")
        refresh()
    }

    fun bookmark() {
        val place = page?.place ?: return
        val id = remoteId
        val session = reader
        val enabled = marks.none { it.place == place }
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    if (id == null) session!!.setBookmark(place, enabled) else drive.setBookmark(id, place, enabled)
                }
            }.onSuccess {
                marks = it
                say(if (enabled) "Page bookmarked" else "Bookmark removed")
            }.onFailure(::report)
        }
    }

    fun setStripMode(enabled: Boolean) {
        val key = opened?.key ?: return
        prefs.setStrip(key, enabled)
        strip = enabled
        ending = null
        page?.let { show(it.place) }
    }

    // Pages.

    private val cache = object : LruCache<Place, VisiblePage>(
        (Runtime.getRuntime().maxMemory() / 3).coerceAtMost(128L * 1024 * 1024).toInt(),
    ) {
        override fun sizeOf(key: Place, value: VisiblePage) = value.bytes
    }
    /** Where "the last page of the file before" turned out to be. */
    private val actual = HashMap<Place, Place>()
    private val stripCache = object : LruCache<Place, ImageBitmap>(64 * 1024 * 1024) {
        override fun sizeOf(key: Place, value: ImageBitmap) = value.width * value.height * 4
    }
    private val stripFrames = HashMap<Place, Frame>()
    private val thumbs = object : LruCache<Place, ImageBitmap>(24 * 1024 * 1024) {
        override fun sizeOf(key: Place, value: ImageBitmap) = value.width * value.height * 4
    }
    private var loadJob: Job? = null
    private var prefetchJob: Job? = null
    private var generation = 0

    private fun clearPages() {
        loadJob?.cancel()
        prefetchJob?.cancel()
        cache.evictAll()
        actual.clear()
        stripCache.evictAll()
        stripFrames.clear()
        thumbs.evictAll()
        PdfDocuments.close()
        page = null
        companion = null
        forwardPage = null
        backwardPage = null
        ending = null
        gate = null
        reading = false
    }

    /** The space a page is drawn in. Pages are decoded for it, and again when it changes. */
    fun setViewport(size: IntSize) {
        if (size == viewport || size.width <= 0 || size.height <= 0) return
        viewport = size
        cache.evictAll()
        if (!strip) page?.let { show(it.place) }
    }

    private fun frameAt(place: Place, ahead: Boolean): Pair<Frame, Place> {
        val id = remoteId
        return if (id == null) reader!!.frame(place) to place
        else drive.frame(id, place, ahead).let { it.frame to it.actual }
    }

    private class Fetch(val job: Deferred<VisiblePage>) { @Volatile var started = false }
    private val fetching = HashMap<Place, Fetch>()

    private fun known(place: Place) = cache.get(actual[place] ?: place)

    private suspend fun pageAt(place: Place, ahead: Boolean = false): VisiblePage {
        known(place)?.let { return it }
        // Join a prefetch that is under way. One still in line would make the
        // reader wait for pages nobody is looking at.
        fetching[place]?.takeIf { ahead || it.started }?.let { return it.job.await() }
        val box = viewport
        lateinit var fetch: Fetch
        fetch = Fetch(viewModelScope.async(start = kotlinx.coroutines.CoroutineStart.LAZY) {
            withContext(if (ahead) aheadLane else pageLane) {
                fetch.started = true
                val (frame, at) = frameAt(place, ahead)
                VisiblePage(frame.draw(box.width, box.height), frame, at)
            }
        })
        fetching[place] = fetch
        try {
            val shown = fetch.job.await()
            if (box == viewport) {
                actual[place] = shown.place
                cache.put(shown.place, shown)
            }
            return shown
        } finally { if (fetching[place] === fetch) fetching.remove(place) }
    }

    /** The page with enough pixels for a close look, or null if it has no more. */
    suspend fun sharper(shown: VisiblePage): ImageBitmap? = withContext(aheadLane) {
        runCatching { shown.frame.draw(viewport.width * 3, viewport.height * 3) }.getOrNull()
            ?.takeIf { it.width > shown.image.width }
    }

    /** Previews of this file cost no download. */
    fun previewsAreFree(release: UInt) = remoteId == null || download(release.toInt())?.state == "saved"

    suspend fun thumb(place: Place, load: Boolean): ImageBitmap? {
        thumbs.get(place)?.let { return it }
        known(place)?.let { return it.image }
        if (!load) return null
        return withContext(aheadLane) {
            runCatching { frameAt(place, true).first.draw(240, 360) }.getOrNull()
        }?.also { thumbs.put(place, it) }
    }

    /** Pair a page with its neighbour: the cover and landscape pages stand alone. */
    private suspend fun pairFor(p: VisiblePage, ahead: Boolean = false): Pair<VisiblePage, VisiblePage?> {
        if (!spreads || strip || p.wide || p.frame.index == 0u) return p to null
        return if (p.frame.index % 2u == 1u) {
            val n = p.frame.next?.takeIf { it.release == p.place.release && it.page == p.place.page + 1u }
                ?: return p to null
            val other = pageAt(n, ahead)
            if (other.wide) p to null else p to other
        } else {
            val b = p.frame.previous?.takeIf {
                it.release == p.place.release && it.page + 1u == p.place.page && it.page != 0u
            } ?: return p to null
            val lead = pageAt(b, ahead)
            if (lead.wide) p to null else lead to p
        }
    }

    fun setSpreads(enabled: Boolean) {
        if (spreads == enabled) return
        spreads = enabled
        page?.let { show(it.place) }
    }

    /** The place a forward turn reaches: after the right-hand page of a spread. */
    val nextPlace get() = (companion ?: page)?.frame?.next
    val previousPlace get() = page?.frame?.previous

    fun show(place: Place, rtl: Boolean = book?.rtl ?: true, jump: Boolean = false) {
        val before = page
        val id = remoteId
        val session = reader
        ending = null
        gate = null
        reading = true
        loadJob?.cancel()
        prefetchJob?.cancel()
        val mine = ++generation
        loadJob = viewModelScope.launch {
            loading = true
            try {
                val (lead, other) = pairFor(pageAt(place))
                crossfade = jump
                page = lead
                companion = other
                forwardPage = null
                backwardPage = null
                book = book?.copy(resume = lead.place, rtl = rtl, resumeLabel = lead.frame.label)
                if (jump && before != null && before.place.release == lead.place.release &&
                    before.place != lead.place) {
                    say("Jumped to page ${lead.frame.index + 1u}", "Back to ${before.frame.index + 1u}") {
                        show(before.place, jump = false)
                    }
                } else if (jump && before != null && before.place != lead.place) {
                    say("Jumped to ${lead.frame.releaseLabel}", "Go back") { show(before.place) }
                }
                launch(Dispatchers.IO) {
                    runCatching {
                        if (id == null) session?.remember(lead.place, rtl) else drive.remember(id, lead.place, rtl)
                    }
                }
                prefetch()
            } catch (e: CancellationException) {
                throw e
            } catch (_: ReadException.Unsaved) {
                gate = Gate(place, rtl)
            } catch (e: Exception) {
                report(e)
                if (page == null) reading = false
            } finally {
                if (mine == generation) loading = false
            }
        }
    }

    private fun prefetch() {
        prefetchJob?.cancel()
        val after = nextPlace
        val before = previousPlace
        val release = page?.place?.release
        prefetchJob = viewModelScope.launch {
            if (after != null) runCatching {
                val pair = pairFor(pageAt(after, true), true)
                if (after.release == release) forwardPage = pair
                (pair.second ?: pair.first).frame.next
            }.getOrNull()?.let { further -> launch { runCatching { pageAt(further, true) } } }
            if (before != null) runCatching { backwardPage = pairFor(pageAt(before, true), true) }
        }
    }

    /** Turn by one page or spread. Crossing into another file first shows the end card. */
    fun turn(forward: Boolean) {
        val current = page ?: return
        ending?.let { card ->
            if (!forward) ending = null else card.next?.let { show(it) }
            return
        }
        val target = if (forward) nextPlace else previousPlace
        if (forward && (target == null || target.release != current.place.release)) {
            ending = EndCard(target, target?.let(::labelFor).orEmpty())
            return
        }
        target?.let { show(it) }
    }

    private fun labelFor(place: Place): String {
        val b = book ?: return ""
        val chapter = b.contents.firstOrNull { it.place == place }?.label
        val volume = b.volumes.getOrNull(place.release.toInt())?.label
        return listOfNotNull(chapter, volume).distinct().joinToString(" · ")
    }

    fun toggleDirection() {
        val b = book ?: return
        val p = page ?: return
        show(p.place, !b.rtl)
        say(if (b.rtl) "Left to right" else "Right to left (manga)")
    }

    // Long strip.

    suspend fun stripImage(place: Place, width: Int): ImageBitmap? {
        stripCache.get(place)?.let { return it }
        return withContext(pageLane) {
            runCatching {
                val (frame, _) = frameAt(place, false)
                val image = frame.draw(width.coerceIn(480, 2048), Int.MAX_VALUE)
                frame.bytes = ByteArray(0)
                frame to image
            }.getOrNull()
        }?.let { (frame, image) ->
            stripFrames[place] = frame
            stripCache.put(place, image)
            image
        }
    }

    /** The first visible strip page becomes the reading position. */
    fun track(place: Place) {
        val current = page ?: return
        if (current.place == place) return
        val id = remoteId
        val session = reader
        val rtl = book?.rtl ?: true
        val known = stripFrames[place]
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    val frame = known ?: frameAt(place, false).first.apply { bytes = ByteArray(0) }
                    if (id == null) session?.remember(place, rtl) else drive.remember(id, place, rtl)
                    frame
                }
            }.onSuccess { frame ->
                page = current.copy(frame = frame, place = place)
                book = book?.copy(resume = place, resumeLabel = frame.label)
            }
        }
    }

    /** After the last strip page: the next file, through the end card. */
    fun stripEnd(release: UInt, count: UInt) {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) { frameAt(Place(release, count - 1u), false).first.next }
            }.onSuccess { next ->
                ending = EndCard(next, next?.let(::labelFor).orEmpty())
            }.onFailure(::report)
        }
    }

    // Leaving.

    /** Read marks and the current chapter as of this page, for the contents sheet. */
    fun refreshBook() {
        val id = remoteId
        val session = reader
        viewModelScope.launch {
            val fresh = withContext(Dispatchers.IO) {
                runCatching { if (id != null) drive.book(id) else session?.book() }.getOrNull()
            } ?: return@launch
            if (remoteId == id && reader === session) book = fresh
        }
    }

    fun closeReader() {
        loadJob?.cancel()
        prefetchJob?.cancel()
        page = null
        companion = null
        forwardPage = null
        backwardPage = null
        ending = null
        gate = null
        loading = false
        reading = false
        val id = remoteId
        if (id != null) runJob({ drive.book(id) to drive.info(id) }) { book = it.first; info = it.second }
        else reader?.let { session -> runJob({ session.book() }) { book = it } }
        refresh()
        sync()
    }

    fun closeDetails() {
        remoteId = null
        match = null
        reader?.close()
        reader = null
        book = null
        opened = null
        clearPages()
        refresh()
    }

    fun back() {
        when {
            search -> { search = false; results = emptyList() }
            reading -> closeReader()
            book != null -> closeDetails()
            tab != Tab.Shelf -> tab = Tab.Shelf
        }
    }

    override fun onCleared() {
        reader?.close()
        super.onCleared()
    }
}
