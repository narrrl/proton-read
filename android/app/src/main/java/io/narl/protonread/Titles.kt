package io.narl.protonread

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
    val finished: Boolean = false,
    val files: Int = 1,
    /** Files with an offline copy. */
    val saved: Int = 0,
) {
    val local get() = source == LOCAL
    val id get() = key.substringAfter(':')
    val reading get() = started && !finished
    val offline get() = local || saved > 0
    val caption get() = when {
        finished -> "Finished"
        started -> resumeLabel
        else -> detail
    }
}

internal data class Shelves(val hero: Title?, val reading: List<Title>, val recent: List<Title>)

/** The current book, the others in progress, then everything unread, newest first. */
internal fun shelvesOf(titles: List<Title>): Shelves {
    val started = titles.filter { it.reading }.sortedByDescending { it.updated }
    val unread = titles.filter { !it.started && !it.finished }.sortedByDescending { it.added }
    return Shelves(started.firstOrNull(), started.drop(1), unread)
}

internal enum class Sort(val label: String) { Recent("Last read"), Name("Title"), Added("Recently added") }
internal enum class Progress(val label: String) {
    All("All"), Reading("Reading"), Unread("Unread"), Finished("Finished"), Offline("Offline")
}

internal fun filterTitles(
    titles: List<Title>, query: String, progress: Progress, source: String, sort: Sort,
): List<Title> {
    val words = query.trim().lowercase().split(Regex("\\s+")).filter { it.isNotEmpty() }
    return titles.filter { t ->
        (source.isEmpty() || t.source == source) &&
            when (progress) {
                Progress.All -> true
                Progress.Reading -> t.reading
                Progress.Unread -> !t.started && !t.finished
                Progress.Finished -> t.finished
                Progress.Offline -> t.offline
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

/** "1.4 GB". Decimal units, as storage settings show them. */
internal fun sizeLabel(bytes: Long): String = when {
    bytes >= 1_000_000_000 -> String.format(java.util.Locale.getDefault(), "%.1f GB", bytes / 1e9)
    bytes >= 1_000_000 -> "${bytes / 1_000_000} MB"
    bytes > 0 -> "${maxOf(1, bytes / 1000)} KB"
    else -> "0 MB"
}
