import CoreGraphics
import Foundation

/// Archive access, imports, Drive and image decoding, off the main actor.
///
/// Every call into Rust blocks, so each kind of work has a queue of its own and
/// waits only behind its own kind: a jump must not queue behind a cover or a
/// page nobody has asked for yet.
final class LibraryWorker: @unchecked Sendable {
    private let pageQueue = DispatchQueue(label: "page", qos: .userInitiated)
    private let aheadQueue = LibraryWorker.pool("ahead", 2, .utility)
    private let coverQueue = LibraryWorker.pool("cover", 2, .utility)
    /// The databases. Never anything that waits for a network.
    private let storeQueue = DispatchQueue(label: "store", qos: .userInitiated)
    private let networkQueue = DispatchQueue(label: "network", qos: .userInitiated)
    private let downloadQueue = DispatchQueue(label: "download", qos: .utility)

    private static func pool(_ name: String, _ width: Int, _ qos: QualityOfService) -> OperationQueue {
        let queue = OperationQueue()
        queue.name = name
        queue.maxConcurrentOperationCount = width
        queue.qualityOfService = qos
        return queue
    }
    private func run<T>(_ queue: DispatchQueue, _ work: @escaping () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { done in queue.async { done.resume(with: Result(catching: work)) } }
    }
    private func run<T>(_ queue: OperationQueue, _ work: @escaping () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { done in
            queue.addOperation { done.resume(with: Result(catching: work)) }
        }
    }

    private struct State {
        var shelf: Bookshelf?
        /// The Drive catalogs, sign-in and AniList. Nil only if its database failed to open.
        var drive: Drive?
        var reader: Reader?
        /// The open title's catalog id when it comes from Drive.
        var remote: String?
    }
    private let lock = NSLock()
    private var state = State()
    private var now: State {
        lock.lock()
        defer { lock.unlock() }
        return state
    }
    private func update(_ change: (inout State) -> Void) {
        lock.lock()
        change(&state)
        lock.unlock()
    }
    private func cloud() throws -> Drive {
        guard let drive = now.drive else { throw AppError.message("Proton Drive is unavailable on this device.") }
        return drive
    }
    private func library() throws -> Bookshelf {
        guard let shelf = now.shelf else { throw CocoaError(.fileReadUnknown) }
        return shelf
    }

    func load() async throws -> Catalog {
        try await run(storeQueue) {
            let manager = FileManager.default
            var root = try manager.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                       appropriateFor: nil, create: true).appendingPathComponent("Library")
            try manager.createDirectory(at: root, withIntermediateDirectories: true)
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try root.setResourceValues(values)
            let shelf = try Bookshelf(directory: root.path, pdf: PdfDocuments.shared)
            let drive = try? Drive(path: root.appendingPathComponent("catalogs.sqlite3").path,
                                   store: KeychainSecretStore(), pdf: PdfDocuments.shared)
            self.update { $0.shelf = shelf; $0.drive = drive }
            return try self.catalog()
        }
    }

    /// Every local series, then the series of every Drive source.
    func titles() async throws -> Catalog { try await run(storeQueue) { try self.catalog() } }

    private func catalog() throws -> Catalog {
        guard let shelf = now.shelf else { return Catalog(titles: [], sources: [], username: "", problem: nil) }
        var all: [Title] = try shelf.series().compactMap { name in
            guard let e = try? shelf.preview(series: name) else { return nil }
            return Title(key: localSource + ":" + name, name: name, source: localSource, sourceName: "On this device",
                         detail: e.detail, started: e.started, updated: e.updated, added: e.added,
                         resumeLabel: e.resumeLabel, percent: Int(e.percent), finished: e.finished)
        }
        guard let drive = now.drive else { return Catalog(titles: all, sources: [], username: "", problem: nil) }
        do {
            let sources = try drive.sources()
            let names = Dictionary(sources.map { ($0.id, $0.name) }, uniquingKeysWith: { a, _ in a })
            all += try drive.titles().map { t in
                Title(key: "remote:" + t.id, name: t.name, source: t.source, sourceName: names[t.source] ?? "",
                      detail: t.detail, started: t.started, updated: t.updated, added: t.added,
                      resumeLabel: t.started ? t.detail : "", percent: Int(t.percent), finished: t.finished,
                      saved: Int(t.saved))
            }
            return Catalog(titles: all, sources: sources, username: drive.username(), problem: nil,
                           synced: try? drive.synced())
        } catch {
            return Catalog(titles: all, sources: [], username: "", problem: "Drive unavailable. " + describe(error))
        }
    }

    func cover(_ title: Title) async -> CGImage? {
        let box = CGSize(width: 640, height: 960)
        return try? await run(coverQueue) {
            if let bytes = try? self.now.drive?.cover(id: title.metadataKey), !bytes.isEmpty,
               let image = try? decode(bytes, in: box) { return image }
            guard title.local, let shelf = self.now.shelf else { throw CocoaError(.fileReadUnknown) }
            return try shelf.cover(series: title.name).draw(in: box)
        }
    }

    func lookup(_ query: String) async throws -> [MangaMatch] {
        try await run(networkQueue) { try self.cloud().search(query: query) }
    }
    func choose(_ key: String, _ match: MangaMatch?) async throws {
        try await run(storeQueue) { try self.cloud().choose(id: key, selection: match) }
    }

    // Drive sources and the account.

    func login(user: String, password: String, answer: String) async throws -> String {
        try await run(networkQueue) {
            let drive = try self.cloud()
            // A fresh password starts a new attempt; an answer continues the pending one.
            if !password.isEmpty { drive.cancel() }
            return try drive.login(user: user, password: password, answer: answer)
        }
    }
    func cancelLogin() async { _ = try? await run(storeQueue) { self.now.drive?.cancel() } }
    func folders(_ parent: String) async throws -> [SourceRow] {
        try await run(networkQueue) { try self.cloud().folders(parent: parent) }
    }
    /// Add, rescan or remove a source, or sign out; [change] runs against the catalogs.
    func change<T>(_ change: @escaping (Drive) throws -> T) async throws -> T {
        try await run(networkQueue) { try change(try self.cloud()) }
    }
    /// The same for what only touches the database.
    func store<T>(_ change: @escaping (Drive) throws -> T) async throws -> T {
        try await run(storeQueue) { try change(try self.cloud()) }
    }
    /// Work through the queue of offline copies until it is empty or stopped.
    func download() async throws {
        try await run(downloadQueue) {
            let drive = try self.cloud()
            while try drive.downloadNext() {}
        }
    }
    func stopDownloads() { now.drive?.stopDownloads() }

    // Local files.

    func add(_ files: [URL], to title: String, progress: @escaping @MainActor (Int) -> Void) async throws -> [String] {
        let shelf = try library()
        var failures: [String] = []
        for (i, url) in files.enumerated() {
            await progress(i)
            do {
                try await run(networkQueue) {
                    let scoped = url.startAccessingSecurityScopedResource()
                    defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                    let copy = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
                    defer { try? FileManager.default.removeItem(at: copy) }
                    try FileManager.default.copyItem(at: url, to: copy)
                    try shelf.importCopy(series: title, filename: url.lastPathComponent, staged: copy.path)
                }
            } catch { failures.append(url.lastPathComponent + " · " + describe(error)) }
        }
        return failures
    }
    func remove(_ title: String) async throws {
        try await run(storeQueue) {
            try self.library().removeSeries(series: title)
            try? self.now.drive?.choose(id: localSource + ":" + title, selection: nil)
            self.update { $0.reader = nil }
        }
    }

    // The open title.

    /// Open a title for its details and the reader: its book, bookmarks, Drive notes and AniList match.
    func open(_ title: Title) async throws -> Opened {
        try await run(storeQueue) {
            if let id = title.remoteId {
                let drive = try self.cloud()
                let opened = Opened(book: try drive.book(id: id), marks: try drive.bookmarks(id: id),
                                    info: (try? drive.info(id: id)) ?? "", match: try? drive.matching(id: id))
                self.update { $0.reader = nil; $0.remote = id }
                return opened
            }
            let session = try self.library().open(series: title.name)
            self.update { $0.reader = session; $0.remote = nil }
            return Opened(book: try session.book(), marks: try session.bookmarks(), info: "",
                          match: try? self.now.drive?.matching(id: title.key))
        }
    }
    func book() async -> Book? {
        try? await run(storeQueue) {
            let state = self.now
            if let remote = state.remote { return try self.cloud().book(id: remote) }
            guard let reader = state.reader else { throw CocoaError(.fileReadUnknown) }
            return try reader.book()
        }
    }
    func bookmark(_ place: Place, enabled: Bool) async throws -> [Item] {
        try await run(storeQueue) {
            let state = self.now
            if let remote = state.remote {
                return try self.cloud().setBookmark(id: remote, place: place, enabled: enabled)
            }
            guard let reader = state.reader else { throw CocoaError(.fileReadUnknown) }
            return try reader.setBookmark(place: place, enabled: enabled)
        }
    }
    /// Mark chapters or files of the open book.
    func mark(_ keys: [String], read: Bool) async throws -> Book {
        try await run(storeQueue) {
            let state = self.now
            if let remote = state.remote { return try self.cloud().mark(id: remote, keys: keys, read: read) }
            guard let reader = state.reader else { throw CocoaError(.fileReadUnknown) }
            return try reader.mark(keys: keys, read: read)
        }
    }
    func markSeries(_ title: Title, read: Bool) async throws {
        try await run(storeQueue) {
            if let id = title.remoteId { try self.cloud().markSeries(id: id, read: read) }
            else { try self.library().markSeries(series: title.name, read: read) }
        }
    }
    func remember(_ place: Place, rtl: Bool) async {
        _ = try? await run(storeQueue) {
            let state = self.now
            if let remote = state.remote { try self.cloud().remember(id: remote, place: place, rtl: rtl) }
            else { try state.reader?.remember(place: place, rtl: rtl) }
        }
    }

    // Pages.

    /// The page at [place], and where it really is: Drive may move a place whose file changed.
    private func frameAt(_ place: Place, ahead: Bool) throws -> (Frame, Place) {
        let state = now
        if let remote = state.remote {
            let shown = try cloud().frame(id: remote, place: place, ahead: ahead)
            return (shown.frame, shown.actual)
        }
        guard let reader = state.reader else { throw CocoaError(.fileReadUnknown) }
        return (try reader.frame(place: place), place)
    }
    /// The encoded bytes stay in the frame, for a sharper decode on zoom.
    func render(_ place: Place, in box: CGSize, ahead: Bool, started: @escaping () -> Void = {}) async throws -> Rendered {
        let work = {
            started()
            let (frame, actual) = try self.frameAt(place, ahead: ahead)
            return Rendered(frame: frame, image: try frame.draw(in: box), place: actual, partner: nil, next: frame.next)
        }
        if ahead { return try await run(aheadQueue, work) }
        return try await run(pageQueue, work)
    }
    func sharper(_ page: Rendered, in box: CGSize) async -> CGImage? {
        let image = try? await run(aheadQueue) { try page.frame.draw(in: box) }
        return image.flatMap { $0.width > page.image.width ? $0 : nil }
    }
    func thumb(_ place: Place) async -> CGImage? {
        try? await run(aheadQueue) {
            try self.frameAt(place, ahead: true).0.draw(in: CGSize(width: 240, height: 360))
        }
    }
    func frame(_ place: Place) async throws -> (Frame, Place) {
        try await run(pageQueue) {
            let (frame, actual) = try self.frameAt(place, ahead: false)
            return (frame.withoutBytes(), actual)
        }
    }
    /// A long-strip page [width] pixels wide, however tall it is.
    func strip(_ place: Place, width: Int) async throws -> (Frame, CGImage) {
        try await run(pageQueue) {
            let frame = try self.frameAt(place, ahead: false).0
            let box = CGSize(width: CGFloat(max(width, 480)), height: .greatestFiniteMagnitude)
            return (frame.withoutBytes(), try frame.draw(in: box))
        }
    }
}
