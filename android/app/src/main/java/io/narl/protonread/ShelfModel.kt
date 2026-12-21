package io.narl.protonread

import android.app.Application
import android.graphics.BitmapFactory
import android.net.Uri
import android.provider.OpenableColumns
import android.util.LruCache
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.read_bridge.*
import java.io.File

internal data class VisiblePage(val image: ImageBitmap, val frame: Frame, val place: Place) {
    /** Landscape artwork: always shown alone, never paired. */
    val wide get() = image.width > image.height
}

/** Decode with the longest side at most [limit] pixels. */
internal fun decode(bytes: ByteArray, limit: Int): ImageBitmap {
    val opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)
    require(opts.outWidth > 0 && opts.outHeight > 0) { "Unsupported image" }
    opts.inSampleSize = sampleFor(opts.outWidth, opts.outHeight, limit)
    opts.inJustDecodeBounds = false
    return checkNotNull(BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)) {
        "Could not decode this page"
    }.asImageBitmap()
}

internal fun sampleFor(width: Int, height: Int, limit: Int): Int {
    var sample = 1
    while (maxOf(width, height) / sample > limit) sample *= 2
    return sample
}

/**
 * Decode a long-strip page at about [target] pixels wide. Very tall pages are
 * sampled further so one page stays under 48 MB.
 */
internal fun decodeWidth(bytes: ByteArray, target: Int): ImageBitmap {
    val opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)
    require(opts.outWidth > 0 && opts.outHeight > 0) { "Unsupported image" }
    var sample = 1
    while (opts.outWidth / (sample * 2) >= target) sample *= 2
    while (opts.outWidth.toLong() / sample * (opts.outHeight / sample) * 4 > 48L * 1024 * 1024) sample *= 2
    opts.inSampleSize = sample
    opts.inJustDecodeBounds = false
    return checkNotNull(BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)) {
        "Could not decode this page"
    }.asImageBitmap()
}

internal const val LOCAL = "local"

/** One series on the shelf, local or from a Drive catalog. */
internal data class Title(
    val key: String,
    val name: String,
    val source: String,
    val sourceName: String,
    val detail: String,
    val started: Boolean,
    val updated: Long,
    val added: Long,
    val resumeLabel: String,
    val percent: Int,
) {
    val local get() = source == LOCAL
    val id get() = key.substringAfter(':')
}

internal data class Shelves(val hero: Title?, val reading: List<Title>, val recent: List<Title>)

/** The current book, the others in progress, then everything unread, newest first. */
internal fun shelvesOf(titles: List<Title>): Shelves {
    val started = titles.filter { it.started }.sortedByDescending { it.updated }
    val unread = titles.filter { !it.started }.sortedByDescending { it.added }
    return Shelves(started.firstOrNull(), started.drop(1), unread)
}

internal enum class Sort(val label: String) { Recent("Last read"), Name("Title"), Added("Recently added") }
internal enum class Progress(val label: String) { All("All"), Reading("Reading"), Unread("Unread") }

internal fun filterTitles(
    titles: List<Title>, query: String, progress: Progress, source: String, sort: Sort,
): List<Title> {
    val words = query.trim().lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }
    return titles.filter { t ->
        (source.isEmpty() || t.source == source) &&
            when (progress) {
                Progress.All -> true
                Progress.Reading -> t.started
                Progress.Unread -> !t.started
            } &&
            words.all { w -> t.name.lowercase().contains(w) || t.sourceName.lowercase().contains(w) }
    }.let { list ->
        when (sort) {
            Sort.Recent -> list.sortedWith(compareByDescending<Title> { it.updated }.thenBy { it.name.lowercase() })
            Sort.Name -> list.sortedBy { it.name.lowercase() }
            Sort.Added -> list.sortedByDescending { it.added }
        }
    }
}

internal enum class Tab { Shelf, Library, Sources, Settings }

internal data class Snack(val text: String, val action: String? = null, val onAction: () -> Unit = {})

/** Shown instead of crossing into another file: where reading goes next. */
internal data class EndCard(val next: Place?, val label: String)

internal class ShelfModel(private val app: Application) : AndroidViewModel(app) {
    val prefs = Prefs(app)
    private val shelf by lazy { Bookshelf(File(app.noBackupFilesDir, "library").path) }
    private var reader: Reader? = null
    val drive by lazy {
        DriveRuntime.start(app)
        Drive(File(app.noBackupFilesDir, "catalogs.sqlite3").path, KeystoreSecretStore(app))
    }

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
    var loading by mutableStateOf(false)
    /** The reader is on screen, possibly still waiting for its first page. */
    var reading by mutableStateOf(false)
    var ending by mutableStateOf<EndCard?>(null)
    var strip by mutableStateOf(false)
    var crossfade by mutableStateOf(false)
    private var spreads = false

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
        error = (e as? ReadException.Failed)?.detail ?: e.message ?: "Could not open this file"
    }

    private val thumbnails = Dispatchers.IO.limitedParallelism(2)
    private val pages = Dispatchers.IO.limitedParallelism(1)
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

    init { refresh() }

    /** Reload every series and catalog. The shelf keeps its order until this runs. */
    fun refresh() {
        viewModelScope.launch {
            val local = withContext(Dispatchers.IO) {
                runCatching {
                    shelf.series().mapNotNull { name ->
                        runCatching { shelf.preview(name) }.getOrNull()?.let { e ->
                            Title("$LOCAL:$name", name, LOCAL, "On this device", e.detail, e.started,
                                e.updated, e.added, e.resumeLabel, e.percent.toInt())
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
                    it.started, it.updated, 0, if (it.started) it.detail else "", it.percent.toInt())
            }
            loaded = true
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
        return withContext(thumbnails) {
            runCatching {
                val bytes = if (t.local) {
                    runCatching { drive.cover(t.key) }.getOrNull()?.takeIf { it.isNotEmpty() }
                        ?: shelf.preview(t.name).cover
                } else drive.cover(t.id)
                decode(bytes, 640)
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

    fun add(title: String, files: List<Uri>) = runJob({
        val resolver = app.contentResolver
        val failures = mutableListOf<String>()
        for ((i, uri) in files.withIndex()) {
            viewModelScope.launch { importing = i to files.size }
            try {
                val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                    ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: error("No filename")
                val temp = File.createTempFile("import-", ".tmp", app.cacheDir)
                try {
                    checkNotNull(resolver.openInputStream(uri)).use { input ->
                        temp.outputStream().use { output -> input.copyTo(output) }
                    }
                    shelf.importCopy(title.trim(), name, temp.path)
                } finally { temp.delete() }
            } catch (e: Exception) { failures.add(e.message ?: "Unreadable archive") }
        }
        failures to files.size
    }) { (failures, total) ->
        if (failures.isNotEmpty()) error = "Skipped ${failures.size} of $total files. ${failures.first()}"
        else say("Imported $total ${if (total == 1) "file" else "files"} into ${title.trim()}")
        refresh()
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

    private val cache = LinkedHashMap<Place, VisiblePage>(8, 0.75f, true)
    private val stripCache = object : LruCache<Place, ImageBitmap>(64 * 1024 * 1024) {
        override fun sizeOf(key: Place, value: ImageBitmap) = value.width * value.height * 4
    }
    private var loadJob: Job? = null
    private var prefetchJob: Job? = null
    private var generation = 0

    private fun clearPages() {
        loadJob?.cancel()
        prefetchJob?.cancel()
        cache.clear()
        stripCache.evictAll()
        page = null
        companion = null
        ending = null
        reading = false
    }

    private fun frameAt(place: Place): Pair<Frame, Place> {
        val id = remoteId
        return if (id == null) reader!!.frame(place) to place else drive.frame(id, place).let { it.frame to it.actual }
    }

    private fun fetch(place: Place): VisiblePage {
        val (frame, actual) = frameAt(place)
        val image = decode(frame.bytes, 3072)
        frame.bytes = ByteArray(0)
        return VisiblePage(image, frame, actual)
    }

    private suspend fun pageAt(place: Place): VisiblePage {
        cache[place]?.let { return it }
        val shown = withContext(pages) { fetch(place) }
        cache[place] = shown
        cache[shown.place] = shown
        while (cache.size > 8) cache.remove(cache.keys.first())
        return shown
    }

    /** Pair a page with its neighbour: the cover and landscape pages stand alone. */
    private suspend fun pairFor(p: VisiblePage): Pair<VisiblePage, VisiblePage?> {
        if (!spreads || strip || p.wide || p.frame.index == 0u) return p to null
        return if (p.frame.index % 2u == 1u) {
            val n = p.frame.next?.takeIf { it.release == p.place.release && it.page == p.place.page + 1u }
                ?: return p to null
            val other = pageAt(n)
            if (other.wide) p to null else p to other
        } else {
            val b = p.frame.previous?.takeIf {
                it.release == p.place.release && it.page + 1u == p.place.page && it.page != 0u
            } ?: return p to null
            val lead = pageAt(b)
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
        reading = true
        loadJob?.cancel()
        val mine = ++generation
        loadJob = viewModelScope.launch {
            loading = true
            try {
                val (lead, other) = pairFor(pageAt(place))
                crossfade = jump
                page = lead
                companion = other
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
        val ahead = listOfNotNull(nextPlace, previousPlace)
        prefetchJob = viewModelScope.launch {
            for (place in ahead) runCatching { pageAt(place) }
            if (spreads) nextPlace?.let { runCatching { pageAt(it) }.getOrNull()?.frame?.next }
                ?.let { runCatching { pageAt(it) } }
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
        return withContext(pages) {
            runCatching {
                val (frame, _) = frameAt(place)
                decodeWidth(frame.bytes, width.coerceIn(480, 2048))
            }.getOrNull()
        }?.also { stripCache.put(place, it) }
    }

    /** The first visible strip page becomes the reading position. */
    fun track(place: Place) {
        val current = page ?: return
        if (current.place == place) return
        val id = remoteId
        val session = reader
        val rtl = book?.rtl ?: true
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    val (frame, actual) = frameAt(place)
                    frame.bytes = ByteArray(0)
                    if (id == null) session?.remember(actual, rtl) else drive.remember(id, actual, rtl)
                    frame to actual
                }
            }.onSuccess { (frame, actual) ->
                page = current.copy(frame = frame, place = actual)
                book = book?.copy(resume = actual, resumeLabel = frame.label)
            }
        }
    }

    /** After the last strip page: the next file, through the end card. */
    fun stripEnd(release: UInt, count: UInt) {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) { frameAt(Place(release, count - 1u)).first.next }
            }.onSuccess { next ->
                ending = EndCard(next, next?.let(::labelFor).orEmpty())
            }.onFailure(::report)
        }
    }

    // Leaving.

    fun closeReader() {
        loadJob?.cancel()
        prefetchJob?.cancel()
        page = null
        companion = null
        ending = null
        loading = false
        reading = false
        val id = remoteId
        if (id != null) runJob({ drive.book(id) to drive.info(id) }) { book = it.first; info = it.second }
        else reader?.let { session -> runJob({ session.book() }) { book = it } }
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
