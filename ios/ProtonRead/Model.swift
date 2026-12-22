import SwiftUI
import Network
import UIKit

let localSource = "local"

/// One series on the shelf: imported onto this device, or from a Drive source.
struct Title: Identifiable, Hashable {
    /// `local:<series>` or `remote:<catalog id>`.
    let key: String
    let name: String
    let source: String
    let sourceName: String
    var id: String { key }
    var local: Bool { source == localSource }
    /// The Drive catalog id, for a title from a Drive source.
    var remoteId: String? { local ? nil : String(key.dropFirst("remote:".count)) }
    /// The key the metadata store files AniList matches and covers under.
    var metadataKey: String { remoteId ?? key }
    let detail: String
    let started: Bool
    let updated: Int64
    let added: Int64
    let resumeLabel: String
    let percent: Int
    var finished = false
    /// Files with an offline copy.
    var saved = 0
    var reading: Bool { started && !finished }
    var offline: Bool { local || saved > 0 }
    var caption: String { finished ? "Finished" : started ? resumeLabel : detail }
}

struct Shelves {
    let hero: Title?
    let reading: [Title]
    let recent: [Title]

    /// The current book, the others in progress, then everything unread, newest first.
    init(_ titles: [Title]) {
        let started = titles.filter(\.reading).sorted { $0.updated > $1.updated }
        hero = started.first
        reading = Array(started.dropFirst())
        recent = titles.filter { !$0.started && !$0.finished }.sorted { $0.added > $1.added }
    }
}

enum SortOrder: String, CaseIterable, Identifiable {
    case recent = "Last read", title = "Title", added = "Recently added"
    var id: String { rawValue }
}

enum ProgressFilter: String, CaseIterable, Identifiable {
    case all = "All", reading = "Reading", unread = "Unread", finished = "Finished", offline = "Offline"
    var id: String { rawValue }
}

func filterTitles(_ titles: [Title], query: String, progress: ProgressFilter, source: String = "",
                  sort: SortOrder) -> [Title] {
    let words = query.lowercased().split(whereSeparator: \.isWhitespace)
    let kept = titles.filter { t in
        guard source.isEmpty || t.source == source else { return false }
        let state = switch progress {
        case .all: true
        case .reading: t.reading
        case .unread: !t.started && !t.finished
        case .finished: t.finished
        case .offline: t.offline
        }
        return state && words.allSatisfy { t.name.lowercased().contains($0) || t.sourceName.lowercased().contains($0) }
    }
    switch sort {
    case .recent: return kept.sorted { ($0.updated, $1.name) > ($1.updated, $0.name) }
    case .title: return kept.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    case .added: return kept.sorted { $0.added > $1.added }
    }
}

struct Rendered: Equatable {
    var frame: Frame
    let image: CGImage
    let place: Place
    /// Two pages drawn side by side into [image]; the second page's place.
    var partner: Place?
    var next: Place?
    /// Decoded and encoded bytes.
    var cost: Int { image.bytesPerRow * image.height + frame.bytes.count }
    var wide: Bool { partner == nil && image.width > image.height }
    static func == (a: Rendered, b: Rendered) -> Bool { a.place == b.place && a.partner == b.partner && a.image === b.image }
}

struct EndCard: Equatable {
    let next: Place?
    let label: String
}

struct Opened {
    let book: Book
    let marks: [Item]
    let info: String
    let match: MangaMatch?
}

struct Catalog {
    let titles: [Title]
    let sources: [SourceRow]
    let username: String
    let problem: String?
    /// When this device last synced, 0 if not yet, nil while sync is off.
    var synced: Int64?
}

/// A PDF in Drive that has to be saved before [place] can be shown.
struct Gate: Equatable {
    let place: Place
    let rtl: Bool
}

/// Files chosen in the picker or handed over by another app, waiting for a series name.
struct Incoming {
    let files: [URL]
}

enum AppError: LocalizedError {
    case message(String)
    var errorDescription: String? {
        switch self { case let .message(text): text }
    }
}

struct Toast: Identifiable {
    let id = UUID()
    let text: String
    var action: String?
    var perform: (() -> Void)?
}

/// Draw two pages side by side at the same height. Right-to-left puts the earlier page on the right.
func spread(_ first: CGImage, _ second: CGImage, rtl: Bool) -> CGImage? {
    let height = max(first.height, second.height)
    func width(_ i: CGImage) -> Int { Int(Double(i.width) * Double(height) / Double(i.height)) }
    let (left, right) = rtl ? (second, first) : (first, second)
    let total = width(left) + width(right)
    guard let context = CGContext(data: nil, width: total, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
    context.interpolationQuality = .high
    context.draw(left, in: CGRect(x: 0, y: 0, width: width(left), height: height))
    context.draw(right, in: CGRect(x: width(left), y: 0, width: width(right), height: height))
    return context.makeImage()
}

/// "1.4 GB", as storage settings show it.
func sizeLabel(_ bytes: UInt64) -> String {
    ByteCountFormatter.string(fromByteCount: Int64(clamping: bytes), countStyle: .file)
}

/// How old a catalog may get before the app looks for new files by itself.
private let staleMs: Int64 = 6 * 60 * 60 * 1000

enum AppTab: Hashable { case shelf, library, sources, settings }

@MainActor
@Observable
final class ReadModel {
    let worker = LibraryWorker()
    var titles: [Title] = []
    var loaded = false
    var tab: AppTab = .shelf
    var busy = false
    var revision = 0
    var importStatus: (Int, Int)?
    var toast: Toast?
    var problem: String?

    // Drive.
    var sources: [SourceRow] = []
    var username = ""
    /// A Sources form to open next: "drive" or "link".
    var sourcesIntent: String?

    // Library.
    var source = ""
    var query = ""
    var progress: ProgressFilter = .all
    var sort: SortOrder = .recent
    var grid = true

    // The open title.
    var opened: Title?
    var detailsTab: AppTab?
    var book: Book?
    var marks: [Item] = []
    var match: MangaMatch?
    var info = ""
    var results: [MangaMatch] = []

    // The reader.
    var reading = false
    var page: Rendered?
    var loading = false
    var ending: EndCard?
    var strip = false
    var crossfade = false
    /// Ready to slide in while the finger still moves.
    var forwardPage: Rendered?
    var backwardPage: Rendered?
    var gate: Gate?
    private var spreads = false
    /// The space a page is drawn in, in pixels.
    private var viewport = CGSize(width: 1200, height: 2400)
    private var cache: [Place: Rendered] = [:]
    private var order: [Place] = []
    /// Where "the last page of the file before" turned out to be.
    private var actual: [Place: Place] = [:]
    private final class Fetch {
        var task: Task<Rendered, Error>!
        /// Written on a worker queue, read on the main actor: at worst a page is fetched twice.
        nonisolated(unsafe) var started = false
    }
    private var fetching: [Place: Fetch] = [:]
    private var stripFrames: [Place: Frame] = [:]
    private let thumbs = NSCache<NSString, CGImage>()

    // Offline copies, sync and importing.
    var downloads: [DownloadRow] = []
    var synced: Int64?
    var syncing = false
    var incoming: Incoming?
    private var watchTask: Task<Void, Never>?
    private var downloading = false
    private let network = NWPathMonitor()
    private var metered = false

    private var loadTask: Task<Void, Never>?
    private var prefetchTask: Task<Void, Never>?
    private let covers = NSCache<NSString, CGImage>()

    init() {
        covers.totalCostLimit = 48 << 20
        thumbs.totalCostLimit = 24 << 20
    }

    var defaultRtl: Bool { UserDefaults.standard.object(forKey: "defaultRtl") as? Bool ?? true }

    func perform(_ job: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true
        Task { @MainActor in
            defer { busy = false }
            do { try await job() } catch { problem = describe(error) }
        }
    }

    func say(_ text: String, action: String? = nil, perform: (() -> Void)? = nil) {
        let toast = Toast(text: text, action: action, perform: perform)
        self.toast = toast
        Task { @MainActor in
            try? await Task.sleep(for: .seconds(action == nil ? 2.5 : 5))
            if self.toast?.id == toast.id { self.toast = nil }
        }
    }

    func load() {
        perform {
            self.take(try await self.worker.load())
            self.loaded = true
            self.network.pathUpdateHandler = { path in
                Task { @MainActor in self.networkChanged(metered: path.isExpensive || path.isConstrained) }
            }
            self.network.start(queue: .main)
            self.watchDownloads()
            Task { @MainActor in
                // Look for new files quietly, but never under an open page.
                if (try? await self.worker.change { try $0.refreshStale(ageMs: staleMs) }) == true {
                    self.revision += 1
                    if !self.reading { await self.reload() }
                }
                self.sync()
            }
        }
    }

    /// Scan every source for changes: pull to refresh.
    func rescan() async {
        do {
            let reached = try await worker.change { try $0.refreshStale(ageMs: 0) }
            if !reached, !sources.isEmpty { problem = "Drive is out of reach. Showing what is stored here." }
        } catch { problem = describe(error) }
        revision += 1
        await reload()
        sync()
    }

    private func take(_ catalog: Catalog) {
        titles = catalog.titles
        sources = catalog.sources
        username = catalog.username
        synced = catalog.synced
        if let problem = catalog.problem { self.problem = problem }
        if !source.isEmpty, source != localSource, !sources.contains(where: { $0.id == source }) { source = "" }
    }

    /// Reload every series and Drive source.
    func refresh() {
        Task { @MainActor in
            await reload()
            loaded = true
        }
    }

    private func reload() async {
        do { take(try await worker.titles()) } catch { problem = describe(error) }
    }

    func cover(_ title: Title) async -> CGImage? {
        if let hit = covers.object(forKey: title.key as NSString) { return hit }
        guard let image = await worker.cover(title) else { return nil }
        covers.setObject(image, forKey: title.key as NSString, cost: image.bytesPerRow * image.height)
        return image
    }

    private func stripKey(_ t: Title) -> String { "strip:" + (t.local ? t.name : t.key) }

    func open(_ t: Title, resume: Bool = false, from tab: AppTab? = nil) {
        perform {
            let state = try await self.worker.open(t)
            self.clearPages()
            self.opened = t
            self.marks = state.marks
            self.match = state.match
            self.info = state.info
            self.strip = UserDefaults.standard.bool(forKey: self.stripKey(t))
            var b = state.book
            if b.resumeLabel.isEmpty { b.rtl = self.defaultRtl }
            self.book = b
            if resume { self.show(b.resume) } else { self.detailsTab = tab ?? self.tab }
        }
    }

    func closeDetails() {
        detailsTab = nil
        book = nil
        opened = nil
        match = nil
        info = ""
        clearPages()
        refresh()
    }

    func closeReader() {
        loadTask?.cancel()
        prefetchTask?.cancel()
        reading = false
        page = nil
        forwardPage = nil
        backwardPage = nil
        ending = nil
        gate = nil
        loading = false
        sync()
        Task { @MainActor in
            if let b = await worker.book() { book = b }
            if detailsTab == nil { book = nil; opened = nil; clearPages() }
            refresh()
        }
    }

    /// Read marks and the current chapter as of this page, for the contents sheet.
    func refreshBook() {
        let id = opened?.id
        Task { @MainActor in
            if let fresh = await worker.book(), opened?.id == id { book = fresh }
        }
    }

    private func clearPages() {
        loadTask?.cancel()
        prefetchTask?.cancel()
        dropCaches()
        actual.removeAll()
        stripFrames.removeAll()
        PdfDocuments.shared.close()
        page = nil
        forwardPage = nil
        backwardPage = nil
        ending = nil
        gate = nil
    }

    /// Also when the system runs short of memory.
    func dropCaches() {
        cache.removeAll()
        order.removeAll()
        thumbs.removeAllObjects()
    }

    /// Pages are decoded for the space they are drawn in, and again when it changes.
    func setViewport(_ size: CGSize) {
        guard size != viewport, size.width > 0, size.height > 0 else { return }
        viewport = size
        cache.removeAll()
        order.removeAll()
        forwardPage = nil
        backwardPage = nil
        if !strip, let p = page { show(p.place) }
    }

    private func pageAt(_ place: Place, ahead: Bool = false) async throws -> Rendered {
        if let hit = cache[actual[place] ?? place] { return hit }
        // Join a prefetch that is under way. One still in line would make the
        // reader wait for pages nobody is looking at.
        if let running = fetching[place], ahead || running.started { return try await running.task.value }
        let box = viewport
        let fetch = Fetch()
        fetch.task = Task { try await self.worker.render(place, in: box, ahead: ahead) { fetch.started = true } }
        fetching[place] = fetch
        defer { if fetching[place] === fetch { fetching[place] = nil } }
        let shown = try await fetch.task.value
        guard box == viewport else { return shown }
        actual[place] = shown.place
        if cache.updateValue(shown, forKey: shown.place) == nil { order.append(shown.place) }
        var total = cache.values.reduce(0) { $0 + $1.cost }
        while total > 160 << 20, order.count > 4 {
            if let old = cache.removeValue(forKey: order.removeFirst()) { total -= old.cost }
        }
        return shown
    }

    /// The page with enough pixels for a close look, or nil if it has no more.
    func sharper(_ page: Rendered) async -> CGImage? {
        guard page.partner == nil else { return nil }
        return await worker.sharper(page, in: CGSize(width: viewport.width * 3, height: viewport.height * 3))
    }

    /// Previews of this file cost no download.
    func previewsAreFree(_ release: UInt32) -> Bool {
        (opened?.local ?? true) || download(release)?.state == "saved"
    }

    func thumb(_ place: Place, load: Bool) async -> CGImage? {
        let key = "\(place.release)/\(place.page)" as NSString
        if let hit = thumbs.object(forKey: key) { return hit }
        if let hit = cache[place] { return hit.image }
        guard load, let image = await worker.thumb(place) else { return nil }
        thumbs.setObject(image, forKey: key, cost: image.bytesPerRow * image.height)
        return image
    }

    /// Pair a page with its neighbour: the cover and landscape pages stand alone.
    private func paired(_ p: Rendered, rtl: Bool, ahead: Bool = false) async throws -> Rendered {
        guard spreads, !strip, !p.wide, p.frame.index > 0 else { return p }
        var lead = p, other: Rendered
        if p.frame.index % 2 == 1 {
            guard let n = p.frame.next, n.release == p.place.release, n.page == p.place.page + 1 else { return p }
            other = try await pageAt(n, ahead: ahead)
        } else {
            guard let b = p.frame.previous, b.release == p.place.release, b.page + 1 == p.place.page, b.page != 0
            else { return p }
            lead = try await pageAt(b, ahead: ahead)
            other = p
        }
        guard !other.wide, !lead.wide, let image = spread(lead.image, other.image, rtl: rtl) else { return p }
        return Rendered(frame: lead.frame, image: image, place: lead.place, partner: other.place, next: other.frame.next)
    }

    func setSpreads(_ enabled: Bool) {
        guard spreads != enabled else { return }
        spreads = enabled
        if let p = page { show(p.place) }
    }

    var nextPlace: Place? { page?.next }
    var previousPlace: Place? { page?.frame.previous }

    func show(_ place: Place, rtl: Bool? = nil, jump: Bool = false) {
        guard let current = book else { return }
        let direction = rtl ?? current.rtl
        let before = page
        ending = nil
        gate = nil
        reading = true
        loadTask?.cancel()
        prefetchTask?.cancel()
        // A neighbour that is ready appears at once, in the frame its slide ends in.
        if direction == current.rtl, !strip, let ready = [forwardPage, backwardPage].compactMap({ $0 })
            .first(where: { $0.place == actual[place] ?? place || $0.partner == place }) {
            loading = false
            settle(ready, direction: direction, jump: jump, before: before)
            return
        }
        loading = true
        loadTask = Task { @MainActor in
            defer { if !Task.isCancelled { loading = false } }
            do {
                let shown = try await paired(try await pageAt(place), rtl: direction)
                guard !Task.isCancelled else { return }
                settle(shown, direction: direction, jump: jump, before: before)
            } catch ReadError.Unsaved {
                if !Task.isCancelled { gate = Gate(place: place, rtl: direction) }
            } catch {
                if !Task.isCancelled { problem = describe(error); if page == nil { reading = false } }
            }
        }
    }

    private func settle(_ shown: Rendered, direction: Bool, jump: Bool, before: Rendered?) {
        crossfade = jump
        page = shown
        forwardPage = nil
        backwardPage = nil
        book?.resume = shown.place
        book?.rtl = direction
        book?.resumeLabel = shown.frame.label
        Task { await worker.remember(shown.place, rtl: direction) }
        if jump, let before, before.place != shown.place {
            say("Jumped to page \(shown.frame.index + 1)", action: "Back to \(before.frame.index + 1)") {
                self.show(before.place)
            }
        }
        prefetch(rtl: direction)
    }

    private func prefetch(rtl: Bool) {
        prefetchTask?.cancel()
        let after = nextPlace, before = previousPlace, release = page?.place.release
        prefetchTask = Task { @MainActor in
            if let after, let shown = try? await paired(try await pageAt(after, ahead: true), rtl: rtl, ahead: true),
               !Task.isCancelled {
                if after.release == release { forwardPage = shown }
                if let further = shown.next { Task { _ = try? await pageAt(further, ahead: true) } }
            }
            if let before, !Task.isCancelled,
               let shown = try? await paired(try await pageAt(before, ahead: true), rtl: rtl, ahead: true),
               !Task.isCancelled { backwardPage = shown }
        }
    }

    /// Turn by one page or spread. Crossing into another file first shows the end card.
    func turn(forward: Bool) {
        guard let current = page else { return }
        if let card = ending {
            if !forward { ending = nil } else if let next = card.next { show(next) }
            return
        }
        let target = forward ? nextPlace : previousPlace
        if forward, target == nil || target!.release != current.place.release {
            ending = EndCard(next: target, label: target.map(label) ?? "")
            return
        }
        if let target { show(target) }
    }

    func label(_ place: Place) -> String {
        guard let b = book else { return "" }
        let chapter = b.contents.first { $0.place == place }?.label
        let volume = b.volumes.indices.contains(Int(place.release)) ? b.volumes[Int(place.release)].label : nil
        return [chapter, volume].compactMap { $0 }.reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }
            .joined(separator: " · ")
    }

    func toggleDirection() {
        guard let b = book, let p = page else { return }
        show(p.place, rtl: !b.rtl)
        say(b.rtl ? "Left to right" : "Right to left (manga)")
    }

    func setStrip(_ enabled: Bool) {
        guard let t = opened else { return }
        UserDefaults.standard.set(enabled, forKey: stripKey(t))
        strip = enabled
        ending = nil
        if let p = page { show(p.place) }
    }

    func stripImage(_ place: Place, width: Int) async -> CGImage? {
        guard let (frame, image) = try? await worker.strip(place, width: width) else { return nil }
        stripFrames[place] = frame
        return image
    }

    /// The first visible strip page becomes the reading position.
    func track(_ place: Place) {
        guard let current = page, current.place != place, let rtl = book?.rtl else { return }
        Task { @MainActor in
            var known = stripFrames[place]
            if known == nil { known = (try? await worker.frame(place))?.0 }
            guard let frame = known else { return }
            await worker.remember(place, rtl: rtl)
            page = Rendered(frame: frame, image: current.image, place: place, partner: nil, next: frame.next)
            book?.resume = place
            book?.resumeLabel = frame.label
        }
    }

    func stripEnd(release: UInt32, count: UInt32) {
        Task { @MainActor in
            let next = (try? await worker.frame(Place(release: release, page: count - 1)))?.0.next
            ending = EndCard(next: next, label: next.map(label) ?? "")
        }
    }

    func bookmark() {
        guard let place = page?.place else { return }
        let enabled = !marks.contains { $0.place == place }
        Task { @MainActor in
            do {
                marks = try await worker.bookmark(place, enabled: enabled)
                say(enabled ? "Page bookmarked" : "Bookmark removed")
            } catch { problem = describe(error) }
        }
    }

    // Read marks.

    /// Mark chapters or files of the open book.
    func mark(_ item: Item, read: Bool) {
        Task { @MainActor in
            do { book = try await worker.mark(item.keys, read: read) } catch { problem = describe(error) }
        }
    }

    /// Mark a whole series. Unread also forgets the place in it.
    func markSeries(_ title: Title, read: Bool, then: @escaping () -> Void = {}) {
        Task { @MainActor in
            do {
                try await worker.markSeries(title, read: read)
                if book != nil, let fresh = await worker.book() { book = fresh }
                await reload()
                then()
            } catch { problem = describe(error) }
        }
    }

    /// From the first page, forgetting that the series was finished.
    func readAgain() {
        guard let title = opened else { return }
        markSeries(title, read: false) { self.show(Place(release: 0, page: 0)) }
    }

    // Offline copies. iOS suspends the app in the background, so they download
    // while it is open and continue where they stopped the next time.

    var wifiOnly: Bool { UserDefaults.standard.object(forKey: "wifiOnly") as? Bool ?? true }

    func download(_ release: UInt32) -> DownloadRow? {
        guard let id = opened?.remoteId else { return nil }
        return downloads.first { $0.series == id && $0.release == release }
    }

    func save(_ id: String, _ releases: [UInt32]) {
        Task { @MainActor in
            do { try await worker.store { try $0.save(id: id, releases: releases) } } catch { problem = describe(error) }
            watchDownloads()
        }
    }

    func unsave(_ id: String, _ releases: [UInt32]) {
        Task { @MainActor in
            do { try await worker.store { try $0.unsave(id: id, releases: releases) } } catch { problem = describe(error) }
            watchDownloads()
            await reload()
        }
    }

    func pauseDownloads() {
        Task { @MainActor in
            do { try await worker.store { try $0.pauseDownloads() } } catch { problem = describe(error) }
            watchDownloads()
        }
    }

    /// Continue what was paused or failed.
    func resumeDownloads() {
        let waiting = Dictionary(grouping: downloads.filter { ["paused", "failed"].contains($0.state) }, by: \.series)
        Task { @MainActor in
            do {
                try await worker.store { drive in
                    for (id, rows) in waiting { try drive.save(id: id, releases: rows.map(\.release)) }
                }
            } catch { problem = describe(error) }
            watchDownloads()
        }
    }

    func setWifiOnly(_ enabled: Bool) {
        UserDefaults.standard.set(enabled, forKey: "wifiOnly")
        networkChanged(metered: metered)
    }

    private func networkChanged(metered: Bool) {
        self.metered = metered
        if metered && wifiOnly { worker.stopDownloads() } else { watchDownloads() }
    }

    /// Work on the queue and follow it while something in it moves.
    private func watchDownloads() {
        watchTask?.cancel()
        watchTask = Task { @MainActor in
            while !Task.isCancelled {
                let before = downloads.filter { $0.state == "saved" }.count
                downloads = (try? await worker.store { try $0.downloads() }) ?? []
                if let g = gate, download(g.place.release)?.state == "saved" { show(g.place, rtl: g.rtl) }
                if downloads.filter({ $0.state == "saved" }).count != before, !reading { await reload() }
                guard downloads.contains(where: { $0.state == "queued" || $0.state == "running" }) else { return }
                if metered && wifiOnly { return }
                if !downloading, UIApplication.shared.applicationState != .background {
                    downloading = true
                    Task { @MainActor in
                        try? await worker.download()
                        downloading = false
                    }
                }
                try? await Task.sleep(for: .milliseconds(700))
            }
        }
    }

    /// Finish the current block and the exchange of places before iOS suspends the app.
    func enterBackground() {
        worker.stopDownloads()
        guard synced != nil, !syncing else { return }
        var task = UIBackgroundTaskIdentifier.invalid
        let end: @MainActor @Sendable () -> Void = {
            if task != .invalid { UIApplication.shared.endBackgroundTask(task); task = .invalid }
        }
        task = UIApplication.shared.beginBackgroundTask(expirationHandler: end)
        sync(then: end)
    }

    func enterForeground() {
        guard loaded else { return }
        watchDownloads()
        sync()
    }

    // Sync.

    func setSync(_ enabled: Bool) {
        Task { @MainActor in
            do {
                synced = try await worker.store { try $0.setSync(enabled: enabled); return try $0.synced() }
                if enabled { sync(quiet: false) }
            } catch { problem = describe(error) }
        }
    }

    /// Exchange places and marks with other devices, if sync is on.
    func sync(quiet: Bool = true, then: @escaping () -> Void = {}) {
        guard synced != nil, !syncing else { then(); return }
        syncing = true
        Task { @MainActor in
            defer { syncing = false; then() }
            do {
                let changed = try await worker.change { try $0.syncNow() }
                synced = try await worker.store { try $0.synced() }
                guard !changed.isEmpty else { return }
                if !reading { await reload() }
                if let id = opened?.remoteId, changed.contains(id) { await adoptPlace(id) }
            } catch { if !quiet { problem = describe(error) } }
        }
    }

    /// Another device moved the open book. Never move an open page: offer it.
    private func adoptPlace(_ id: String) async {
        guard let fresh = await worker.book(), opened?.remoteId == id else { return }
        if !reading { book = fresh; return }
        guard let here = page?.place, fresh.resume != here else { return }
        say("Another device is at \(fresh.resumeLabel)", action: "Go there") {
            self.show(fresh.resume, rtl: fresh.rtl, jump: true)
        }
    }

    func deleteSynced() {
        perform {
            try await self.worker.change { try $0.deleteSynced() }
            self.synced = nil
            self.say("Sync is off and its files are in Drive's trash")
        }
    }

    // Importing.

    /// Files from the picker or another app. Asks for the series they belong to.
    func receive(_ urls: [URL]) {
        let files = urls.filter { isReadable(filename: $0.lastPathComponent) }
        guard !files.isEmpty else {
            problem = "Proton Read opens CBZ, ZIP and PDF files."
            return
        }
        if files.count < urls.count { say("Left out \(urls.count - files.count) files that are not CBZ, ZIP or PDF") }
        incoming = Incoming(files: files)
    }

    func add(_ urls: [URL], to series: String) {
        let name = series.trimmingCharacters(in: .whitespacesAndNewlines)
        perform {
            defer { self.importStatus = nil }
            let skipped = try await self.worker.add(urls, to: name) { i in self.importStatus = (i, urls.count) }
            if let first = skipped.first { self.problem = "Skipped \(skipped.count) of \(urls.count) files. " + first }
            await self.reload()
            self.covers.removeObject(forKey: (localSource + ":" + name) as NSString)
            self.revision += 1
            if skipped.isEmpty {
                self.say("Added \(urls.count) \(urls.count == 1 ? "file" : "files") to \(name)", action: "Open") {
                    if let t = self.titles.first(where: { $0.key == localSource + ":" + name }) { self.open(t) }
                }
            }
            // Copies other apps handed over were made for this import.
            for url in urls where url.path.contains("/Documents/Inbox/") { try? FileManager.default.removeItem(at: url) }
        }
    }

    func remove(_ name: String) {
        perform {
            try await self.worker.remove(name)
            self.covers.removeObject(forKey: (localSource + ":" + name) as NSString)
            self.detailsTab = nil
            self.book = nil
            self.opened = nil
            self.marks = []
            self.clearPages()
            self.say("Removed \(name)")
            await self.reload()
        }
    }

    func lookup(_ text: String) {
        perform {
            self.results = try await self.worker.lookup(text)
            if self.results.isEmpty { self.problem = "No manga found. Try another spelling." }
        }
    }

    func selectMatch(_ choice: MangaMatch?) {
        guard let title = opened else { return }
        perform {
            try await self.worker.choose(title.metadataKey, choice)
            self.match = choice
            self.results = []
            self.covers.removeObject(forKey: title.key as NSString)
            self.revision += 1
            self.say(choice == nil ? "Match cleared" : "Using \(choice!.title)")
        }
    }

    // Drive sources and the account.

    /// One step of signing in: "done", "mailbox", "code", or a verification page URL.
    func login(user: String, password: String, answer: String, then: @escaping (String) -> Void,
               failed: @escaping () -> Void = {}) {
        guard !busy else { return }
        busy = true
        Task { @MainActor in
            defer { busy = false }
            do {
                let step = try await worker.login(user: user, password: password, answer: answer)
                if step == "done" { username = user; await reload() }
                then(step)
            } catch {
                problem = describe(error)
                failed()
            }
        }
    }

    func cancelLogin() { Task { await worker.cancelLogin() } }

    /// Show the Sources tab, opening [intent] ("drive" or "link") there.
    func openSources(_ intent: String) {
        sourcesIntent = intent
        tab = .sources
    }

    func folders(_ parent: String, then: @escaping ([SourceRow]) -> Void) {
        perform { then(try await self.worker.folders(parent)) }
    }

    /// Change the Drive catalogs, then reload the shelf and say [message].
    func updateCatalogs(_ message: String, then: @escaping () -> Void = {}, change: @escaping (Drive) throws -> Void) {
        perform {
            try await self.worker.change(change)
            self.covers.removeAllObjects()
            self.revision += 1
            await self.reload()
            self.say(message)
            then()
        }
    }
}
