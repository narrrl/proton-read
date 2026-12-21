import SwiftUI
import ImageIO

/// One imported series on the shelf.
struct Title: Identifiable, Hashable {
    let name: String
    var id: String { name }
    let detail: String
    let started: Bool
    let updated: Int64
    let added: Int64
    let resumeLabel: String
    let percent: Int
}

struct Shelves {
    let hero: Title?
    let reading: [Title]
    let recent: [Title]

    /// The current book, the others in progress, then everything unread, newest first.
    init(_ titles: [Title]) {
        let started = titles.filter(\.started).sorted { $0.updated > $1.updated }
        hero = started.first
        reading = Array(started.dropFirst())
        recent = titles.filter { !$0.started }.sorted { $0.added > $1.added }
    }
}

enum SortOrder: String, CaseIterable, Identifiable {
    case recent = "Last read", title = "Title", added = "Recently added"
    var id: String { rawValue }
}

enum ProgressFilter: String, CaseIterable, Identifiable {
    case all = "All", reading = "Reading", unread = "Unread"
    var id: String { rawValue }
}

func filterTitles(_ titles: [Title], query: String, progress: ProgressFilter, sort: SortOrder) -> [Title] {
    let words = query.lowercased().split(whereSeparator: \.isWhitespace)
    let kept = titles.filter { t in
        let state = switch progress {
        case .all: true
        case .reading: t.started
        case .unread: !t.started
        }
        return state && words.allSatisfy { t.name.lowercased().contains($0) }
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
    var wide: Bool { partner == nil && image.width > image.height }
    static func == (a: Rendered, b: Rendered) -> Bool { a.place == b.place && a.partner == b.partner && a.image === b.image }
}

struct EndCard: Equatable {
    let next: Place?
    let label: String
}

struct Toast: Identifiable {
    let id = UUID()
    let text: String
    var action: String?
    var perform: (() -> Void)?
}

// Keep archive access, imports and image downsampling off the main actor.
actor LibraryWorker {
    private var shelf: Bookshelf?
    private var reader: Reader?
    private var metadata: Drive?

    func load() throws -> [Title] {
        let manager = FileManager.default
        var root = try manager.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                   appropriateFor: nil, create: true).appendingPathComponent("Library")
        try manager.createDirectory(at: root, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try root.setResourceValues(values)
        shelf = try Bookshelf(directory: root.path)
        metadata = try? Drive(path: root.appendingPathComponent("catalogs.sqlite3").path,
                              store: KeychainSecretStore())
        return try titles()
    }

    func titles() throws -> [Title] {
        guard let shelf else { return [] }
        return try shelf.series().compactMap { name in
            guard let e = try? shelf.preview(series: name) else { return nil }
            return Title(name: name, detail: e.detail, started: e.started, updated: e.updated,
                         added: e.added, resumeLabel: e.resumeLabel, percent: Int(e.percent))
        }
    }

    func cover(_ name: String) -> CGImage? {
        if let metadata, let bytes = try? metadata.cover(id: "local:" + name), !bytes.isEmpty,
           let image = try? decode(bytes, limit: 640) { return image }
        guard let entry = try? shelf?.preview(series: name) else { return nil }
        return try? decode(entry.cover, limit: 640)
    }

    func match(_ title: String) throws -> MangaMatch? { try metadata?.matching(id: "local:" + title) }

    func lookup(_ query: String) throws -> [MangaMatch] {
        guard let metadata else { throw CocoaError(.fileReadUnknown) }
        return try metadata.search(query: query)
    }

    func choose(_ title: String, _ match: MangaMatch?) throws {
        guard let metadata else { throw CocoaError(.fileWriteUnknown) }
        try metadata.choose(id: "local:" + title, selection: match)
    }

    func add(_ urls: [URL], to title: String, progress: @MainActor @Sendable (Int) -> Void) async throws -> [String] {
        guard let shelf else { throw CocoaError(.fileReadUnknown) }
        var failures: [String] = []
        for (i, url) in urls.enumerated() {
            await progress(i)
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            let copy = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            defer { try? FileManager.default.removeItem(at: copy) }
            do {
                try FileManager.default.copyItem(at: url, to: copy)
                try shelf.importCopy(series: title, filename: url.lastPathComponent, staged: copy.path)
            } catch { failures.append(url.lastPathComponent + " · " + error.localizedDescription) }
        }
        return failures
    }

    func remove(_ title: String) throws {
        guard let shelf else { throw CocoaError(.fileReadUnknown) }
        try shelf.removeSeries(series: title)
        try? choose(title, nil)
        reader = nil
    }

    func bookmark(_ place: Place, enabled: Bool) throws -> [Item] {
        guard let reader else { throw CocoaError(.fileReadUnknown) }
        return try reader.setBookmark(place: place, enabled: enabled)
    }

    func open(_ name: String) throws -> (Book, [Item]) {
        guard let shelf else { throw CocoaError(.fileReadUnknown) }
        let session = try shelf.open(series: name)
        reader = session
        return (session.book(), try session.bookmarks())
    }

    func book() -> Book? { reader?.book() }

    func render(_ place: Place) throws -> Rendered {
        guard let reader else { throw CocoaError(.fileReadUnknown) }
        var frame = try reader.frame(place: place)
        let image = try decode(frame.bytes, limit: 3072)
        frame.bytes = Data()
        return Rendered(frame: frame, image: image, place: place, partner: nil, next: frame.next)
    }

    func frame(_ place: Place) throws -> Frame {
        guard let reader else { throw CocoaError(.fileReadUnknown) }
        var frame = try reader.frame(place: place)
        frame.bytes = Data()
        return frame
    }

    func remember(_ place: Place, rtl: Bool) {
        try? reader?.remember(place: place, rtl: rtl)
    }

    /// A long-strip page about [width] pixels wide, however tall it is.
    func strip(_ place: Place, width: Int) throws -> CGImage {
        guard let reader else { throw CocoaError(.fileReadUnknown) }
        let bytes = try reader.frame(place: place).bytes
        guard let source = CGImageSourceCreateWithData(bytes as CFData, nil),
              let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let w = props[kCGImagePropertyPixelWidth] as? Int, let h = props[kCGImagePropertyPixelHeight] as? Int,
              w > 0 else { throw CocoaError(.fileReadCorruptFile) }
        let scale = min(1, Double(max(width, 480)) / Double(w))
        return try decode(bytes, limit: max(1, Int(Double(max(w, h)) * scale)))
    }

    private func decode(_ data: Data, limit: Int) throws -> CGImage {
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: limit,
            kCGImageSourceShouldCacheImmediately: true,
        ]
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        else { throw CocoaError(.fileReadCorruptFile) }
        return image
    }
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

enum AppTab: Hashable { case shelf, library, settings }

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

    // Library.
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
    var results: [MangaMatch] = []

    // The reader.
    var reading = false
    var page: Rendered?
    var loading = false
    var ending: EndCard?
    var strip = false
    var crossfade = false
    private var spreads = false
    private var cache: [Place: Rendered] = [:]
    private var order: [Place] = []
    private var loadTask: Task<Void, Never>?
    private var prefetchTask: Task<Void, Never>?
    private var covers = NSCache<NSString, CGImage>()

    var defaultRtl: Bool { UserDefaults.standard.object(forKey: "defaultRtl") as? Bool ?? true }

    func perform(_ job: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true
        Task { @MainActor in
            defer { busy = false }
            do { try await job() } catch { problem = error.localizedDescription }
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

    func load() { perform { self.titles = try await self.worker.load(); self.loaded = true } }

    func refresh() {
        Task { @MainActor in
            if let all = try? await worker.titles() { titles = all }
            loaded = true
        }
    }

    func cover(_ name: String) async -> CGImage? {
        if let hit = covers.object(forKey: name as NSString) { return hit }
        guard let image = await worker.cover(name) else { return nil }
        covers.setObject(image, forKey: name as NSString)
        return image
    }

    func open(_ t: Title, resume: Bool = false, from tab: AppTab? = nil) {
        perform {
            let (opened, bookmarks) = try await self.worker.open(t.name)
            self.clearPages()
            self.opened = t
            self.marks = bookmarks
            self.match = try? await self.worker.match(t.name)
            self.strip = UserDefaults.standard.bool(forKey: "strip:" + t.name)
            var b = opened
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
        clearPages()
        refresh()
    }

    func closeReader() {
        loadTask?.cancel()
        prefetchTask?.cancel()
        reading = false
        page = nil
        ending = nil
        Task { @MainActor in
            if let b = await worker.book() { book = b }
            if detailsTab == nil { book = nil; opened = nil; clearPages() }
            refresh()
        }
    }

    private func clearPages() {
        loadTask?.cancel()
        prefetchTask?.cancel()
        cache.removeAll()
        order.removeAll()
        page = nil
        ending = nil
    }

    private func pageAt(_ place: Place) async throws -> Rendered {
        if let hit = cache[place] { return hit }
        let shown = try await worker.render(place)
        cache[place] = shown
        order.append(place)
        if order.count > 8 { cache.removeValue(forKey: order.removeFirst()) }
        return shown
    }

    /// Pair a page with its neighbour: the cover and landscape pages stand alone.
    private func paired(_ p: Rendered, rtl: Bool) async throws -> Rendered {
        guard spreads, !strip, !p.wide, p.frame.index > 0 else { return p }
        var lead = p, other: Rendered
        if p.frame.index % 2 == 1 {
            guard let n = p.frame.next, n.release == p.place.release, n.page == p.place.page + 1 else { return p }
            other = try await pageAt(n)
        } else {
            guard let b = p.frame.previous, b.release == p.place.release, b.page + 1 == p.place.page, b.page != 0
            else { return p }
            lead = try await pageAt(b)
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
        reading = true
        loadTask?.cancel()
        loadTask = Task { @MainActor in
            loading = true
            defer { if !Task.isCancelled { loading = false } }
            do {
                let shown = try await paired(try await pageAt(place), rtl: direction)
                guard !Task.isCancelled else { return }
                crossfade = jump
                page = shown
                book?.resume = shown.place
                book?.rtl = direction
                book?.resumeLabel = shown.frame.label
                await worker.remember(shown.place, rtl: direction)
                if jump, let before, before.place != shown.place {
                    say("Jumped to page \(shown.frame.index + 1)", action: "Back to \(before.frame.index + 1)") {
                        self.show(before.place)
                    }
                }
                prefetch()
            } catch {
                if !Task.isCancelled { problem = error.localizedDescription; if page == nil { reading = false } }
            }
        }
    }

    private func prefetch() {
        prefetchTask?.cancel()
        let ahead = [nextPlace, previousPlace].compactMap { $0 }
        prefetchTask = Task { @MainActor in
            for place in ahead where !Task.isCancelled { _ = try? await pageAt(place) }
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
        UserDefaults.standard.set(enabled, forKey: "strip:" + t.name)
        strip = enabled
        ending = nil
        if let p = page { show(p.place) }
    }

    func stripImage(_ place: Place, width: Int) async -> CGImage? {
        try? await worker.strip(place, width: width)
    }

    /// The first visible strip page becomes the reading position.
    func track(_ place: Place) {
        guard let current = page, current.place != place, let rtl = book?.rtl else { return }
        Task { @MainActor in
            guard let frame = try? await worker.frame(place) else { return }
            await worker.remember(place, rtl: rtl)
            page = Rendered(frame: frame, image: current.image, place: place, partner: nil, next: frame.next)
            book?.resume = place
            book?.resumeLabel = frame.label
        }
    }

    func stripEnd(release: UInt32, count: UInt32) {
        Task { @MainActor in
            let next = (try? await worker.frame(Place(release: release, page: count - 1)))?.next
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
            } catch { problem = error.localizedDescription }
        }
    }

    func add(_ urls: [URL], to series: String) {
        let name = series.trimmingCharacters(in: .whitespacesAndNewlines)
        perform {
            defer { self.importStatus = nil }
            let skipped = try await self.worker.add(urls, to: name) { i in self.importStatus = (i, urls.count) }
            if let first = skipped.first { self.problem = "Skipped \(skipped.count) of \(urls.count) files. " + first }
            else { self.say("Imported \(urls.count) \(urls.count == 1 ? "file" : "files") into \(name)") }
            self.titles = try await self.worker.titles()
        }
    }

    func remove(_ name: String) {
        perform {
            try await self.worker.remove(name)
            self.covers.removeObject(forKey: name as NSString)
            self.detailsTab = nil
            self.book = nil
            self.opened = nil
            self.marks = []
            self.clearPages()
            self.say("Removed \(name)")
            self.titles = try await self.worker.titles()
        }
    }

    func lookup(_ text: String) {
        perform {
            self.results = try await self.worker.lookup(text)
            if self.results.isEmpty { self.problem = "No manga found. Try another spelling." }
        }
    }

    func selectMatch(_ choice: MangaMatch?) {
        guard let name = book?.series else { return }
        perform {
            try await self.worker.choose(name, choice)
            self.match = choice
            self.results = []
            self.covers.removeObject(forKey: name as NSString)
            self.revision += 1
            self.say(choice == nil ? "Match cleared" : "Using \(choice!.title)")
        }
    }
}
