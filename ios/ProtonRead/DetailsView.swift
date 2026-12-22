import SwiftUI

/// Chapters, Volumes (files) and Bookmarks, on the details page and in the reader's contents.
enum ContentsTab: String, CaseIterable, Identifiable {
    case chapters = "Chapters", volumes = "Volumes", bookmarks = "Bookmarks"
    var id: String { rawValue }
    static func initial(_ book: Book) -> ContentsTab { book.contents.isEmpty ? .volumes : .chapters }
}

struct DetailsView: View {
    @Bindable var model: ReadModel
    @State private var tab: ContentsTab = .chapters
    @State private var removing = false
    @State private var lookup = false
    @State private var expanded = false

    var body: some View {
        if let book = model.book {
            List {
                Section {
                    header(book)
                    if let info = model.match?.info ?? (model.info.isEmpty ? nil : model.info), !info.isEmpty {
                        Text(info).font(.inter(14)).foregroundStyle(Palette.muted)
                            .lineLimit(expanded ? nil : 4)
                            .onTapGesture { withAnimation { expanded.toggle() } }
                    }
                    Picker("Contents", selection: $tab) {
                        ForEach(ContentsTab.allCases) { c in Text("\(c.rawValue) \(count(c, book))").tag(c) }
                    }.pickerStyle(.segmented)
                }
                .listRowSeparator(.hidden)
                .listRowBackground(Palette.page)
                ContentRows(model: model, tab: tab, book: book) { model.show($0.place) }
                    .listRowBackground(Palette.page)
            }
            // Below the list rather than in it: always one tap away.
            .safeAreaInset(edge: .bottom) {
                Button { if book.finished { model.readAgain() } else { model.show(book.resume) } } label: {
                    Label(book.finished ? "Read again" : book.resumeLabel.isEmpty ? "Start reading" : "Continue · \(book.resumeLabel)",
                          systemImage: "book.fill")
                        .lineLimit(1).frame(maxWidth: .infinity)
                }
                .buttonStyle(.pill).disabled(model.busy)
                .padding(.horizontal, 16).padding(.vertical, 10)
                .background(.bar)
            }
            .listStyle(.plain)
            .background(Palette.page)
            .scrollContentBackground(.hidden)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItemGroup(placement: .primaryAction) {
                    if let id = model.opened?.remoteId { SaveAll(model: model, book: book, id: id) }
                    Button { lookup = true } label: { Image(systemName: "text.magnifyingglass") }
                        .accessibilityLabel("Find metadata")
                    Menu {
                        Toggle(isOn: Binding(get: { model.strip }, set: { model.setStrip($0) })) {
                            Label("Long strip", systemImage: "rectangle.split.1x2")
                        }
                        if let t = model.opened {
                            if !book.finished {
                                Button { model.markSeries(t, read: true) } label: { Label("Mark as read", systemImage: "checkmark.circle") }
                            }
                            if book.finished || !book.resumeLabel.isEmpty {
                                Button { model.markSeries(t, read: false) } label: {
                                    Label("Mark as unread and forget place", systemImage: "arrow.uturn.backward.circle")
                                }
                            }
                        }
                        if model.opened?.local ?? true {
                            Button(role: .destructive) { removing = true } label: {
                                Label("Remove from device", systemImage: "trash")
                            }
                        }
                    } label: { Image(systemName: "ellipsis.circle") }.accessibilityLabel("More")
                }
            }
            .onAppear { tab = ContentsTab.initial(book) }
            .sheet(isPresented: $lookup) { LookupView(model: model, title: book.series) }
            .confirmationDialog("Remove \(book.series)?", isPresented: $removing, titleVisibility: .visible) {
                Button("Remove", role: .destructive) { model.remove(book.series) }
            } message: {
                Text("Delete \(book.volumes.count) imported files, \(model.marks.count) bookmarks and your reading position from this device. Original files stay in place.")
            }
        }
    }

    private func count(_ c: ContentsTab, _ book: Book) -> Int {
        switch c {
        case .chapters: book.contents.count
        case .volumes: book.volumes.count
        case .bookmarks: model.marks.count
        }
    }

    private func header(_ book: Book) -> some View {
        HStack(alignment: .bottom, spacing: 16) {
            if let t = model.opened {
                CoverView(model: model, title: t, ribbon: !book.resumeLabel.isEmpty).frame(width: 128)
            }
            VStack(alignment: .leading, spacing: 6) {
                Text(model.match?.title ?? book.series).font(.display(26)).lineLimit(4)
                let counts = [book.contents.isEmpty ? nil : "\(book.contents.count) chapters",
                              "\(book.volumes.count) \(book.volumes.count == 1 ? "file" : "files")"]
                Text(counts.compactMap { $0 }.joined(separator: " · ")).font(.inter(13)).foregroundStyle(Palette.muted)
                Text(book.rtl ? "Right to left" : "Left to right").font(.inter(12)).foregroundStyle(Palette.muted)
                if let t = model.opened, !t.local, !t.sourceName.isEmpty {
                    Label(t.sourceName, systemImage: "cloud").font(.inter(12)).foregroundStyle(Palette.muted)
                }
                if book.finished { Text("Finished").font(.inter(13, semibold: true)).foregroundStyle(Palette.copper) }
                else if let t = model.opened, t.started { ProgressLine(percent: t.percent).padding(.top, 4) }
            }
        }
    }
}

/// Save the whole series for offline reading, or drop its copies.
private struct SaveAll: View {
    let model: ReadModel
    let book: Book
    let id: String

    var body: some View {
        let rows = model.downloads.filter { $0.series == id }
        let saved = rows.filter { $0.state == "saved" }.count
        let moving = rows.contains { $0.state == "queued" || $0.state == "running" }
        let missing = book.volumes.indices.map(UInt32.init).filter { release in
            !["saved", "queued", "running"].contains(model.download(release)?.state ?? "")
        }
        Menu {
            Section("\(saved) of \(book.volumes.count) files saved, \(sizeLabel(rows.reduce(0) { $0 + $1.done }))") {
                if moving {
                    Button { model.pauseDownloads() } label: { Label("Pause", systemImage: "pause") }
                } else if !missing.isEmpty {
                    Button { model.save(id, missing) } label: {
                        Label(missing.count == book.volumes.count ? "Save all" : "Save \(missing.count) more", systemImage: "arrow.down.circle")
                    }
                }
                if !rows.isEmpty {
                    Button(role: .destructive) { model.unsave(id, book.volumes.indices.map(UInt32.init)) } label: {
                        Label(saved > 0 ? "Remove offline copies" : "Cancel downloads", systemImage: "trash")
                    }
                }
            }
        } label: {
            Image(systemName: moving ? "arrow.down.circle.dotted" : missing.isEmpty ? "arrow.down.circle.fill" : "arrow.down.circle")
        }
        .accessibilityLabel(missing.isEmpty ? "Saved offline" : "Save for offline reading")
    }
}

struct ContentRows: View {
    let model: ReadModel
    let tab: ContentsTab
    let book: Book
    let pick: (Item) -> Void

    /// Consecutive chapters of one volume share a heading.
    private struct Part: Identifiable {
        let id: Int
        let name: String
        var rows: [Item]
    }
    private var parts: [Part] {
        let rows = switch tab {
        case .chapters: book.contents
        case .volumes: book.volumes
        case .bookmarks: model.marks
        }
        guard tab == .chapters, rows.contains(where: { !$0.group.isEmpty }) else {
            return rows.isEmpty ? [] : [Part(id: 0, name: "", rows: rows)]
        }
        return rows.reduce(into: [Part]()) { parts, item in
            let name = item.group.isEmpty ? "Single chapters" : item.group
            if parts.last?.name == name { parts[parts.count - 1].rows.append(item) }
            else { parts.append(Part(id: parts.count, name: name, rows: [item])) }
        }
    }

    var body: some View {
        let parts = self.parts
        if parts.isEmpty {
            Text(tab == .bookmarks ? "Bookmark a page while reading to find it here."
                 : "No chapter labels found. Open Volumes to read whole files.")
                .font(.inter(14)).foregroundStyle(Palette.muted)
        }
        ForEach(parts) { part in
            if part.name.isEmpty { list(part.rows) }
            else {
                Section { list(part.rows) } header: {
                    Text(part.name).font(.inter(13, semibold: true)).foregroundStyle(Palette.accentInk)
                }
            }
        }
    }

    private func list(_ rows: [Item]) -> some View {
        ForEach(Array(rows.enumerated()), id: \.offset) { _, item in row(item) }
    }

    private func row(_ item: Item) -> some View {
        let copy = tab == .volumes ? model.download(item.place.release) : nil
        return Button { pick(item) } label: {
            HStack(spacing: 14) {
                ZStack {
                    if tab == .bookmarks { Image(systemName: "bookmark.fill").foregroundStyle(Palette.copper) }
                    else if item.current { Ribbon(height: 22) }
                    else if item.read { Image(systemName: "checkmark").foregroundStyle(Palette.muted) }
                }.frame(width: 24)
                VStack(alignment: .leading, spacing: 2) {
                    Text(item.label).font(.inter(15, semibold: item.current))
                        .foregroundStyle(item.read && !item.current ? Palette.muted : Palette.ink)
                    let text = detail(item, copy)
                    if !text.isEmpty {
                        Text(text).font(.inter(12)).foregroundStyle(copy?.state == "failed" ? Color.red : Palette.muted).lineLimit(1)
                    }
                }
                Spacer()
                if item.current && tab != .bookmarks {
                    Text("Reading").font(.inter(12, semibold: true)).foregroundStyle(Palette.copper)
                }
                if copy?.state == "saved" {
                    Image(systemName: "arrow.down.circle.fill").foregroundStyle(Palette.muted).accessibilityLabel("Saved offline")
                } else if let copy, copy.state == "running" {
                    ProgressView(value: copy.size > 0 ? Double(copy.done) / Double(copy.size) : 0)
                        .progressViewStyle(.circular)
                }
            }
            .frame(minHeight: 44).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityValue(item.current ? "Reading" : item.read ? "Read" : "")
        .contextMenu { if tab != .bookmarks { menu(item, copy) } }
    }

    private func detail(_ item: Item, _ copy: DownloadRow?) -> String {
        guard let copy else { return item.detail }
        return switch copy.state {
        case "running": "Saving · \(sizeLabel(copy.done)) of \(sizeLabel(copy.size))"
        case "queued": "Waiting to be saved"
        case "paused": "Paused · \(sizeLabel(copy.done)) saved"
        case "failed": copy.error
        case "outdated": "Changed in Drive since it was saved"
        default: item.detail
        }
    }

    @ViewBuilder private func menu(_ item: Item, _ copy: DownloadRow?) -> some View {
        Button { model.mark(item, read: !item.read) } label: {
            Label(item.read ? "Mark as unread" : "Mark as read",
                  systemImage: item.read ? "arrow.uturn.backward.circle" : "checkmark.circle")
        }
        if tab == .volumes, let id = model.opened?.remoteId {
            if copy == nil || ["paused", "failed", "outdated"].contains(copy?.state ?? "") {
                Button { model.save(id, [item.place.release]) } label: {
                    Label("Save for offline reading", systemImage: "arrow.down.circle")
                }
            }
            if let copy {
                Button(role: .destructive) { model.unsave(id, [item.place.release]) } label: {
                    Label(copy.state == "saved" ? "Remove offline copy" : "Cancel download", systemImage: "trash")
                }
            }
        }
    }
}

struct LookupView: View {
    let model: ReadModel
    let title: String
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                if let match = model.match {
                    Section("Current match") {
                        Text(match.title).font(.inter(17, semibold: true))
                        Text(match.info).font(.inter(13)).foregroundStyle(Palette.muted).lineLimit(6)
                        Button("Clear AniList match") { model.selectMatch(nil); dismiss() }
                    }
                }
                Section {
                    TextField("Title to search", text: $query).onSubmit { model.lookup(query) }
                    Button("Search AniList") { model.lookup(query) }
                        .disabled(query.trimmingCharacters(in: .whitespaces).isEmpty || model.busy)
                } footer: {
                    Text("Optional. Search sends only this text to AniList. Choosing a match also loads its cover from AniList's image host.")
                }
                ForEach(model.results, id: \.id) { result in
                    VStack(alignment: .leading, spacing: 6) {
                        Text(result.title).font(.inter(17, semibold: true))
                        Text(result.info).font(.inter(13)).foregroundStyle(Palette.muted).lineLimit(6)
                        Button("Use this match") { model.selectMatch(result); dismiss() }.buttonStyle(.tonalPill)
                    }
                }
            }
            .navigationTitle("Metadata")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
            .onAppear { query = title }
        }
    }
}
