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
                    Button { model.show(book.resume) } label: {
                        Label(book.resumeLabel.isEmpty ? "Start reading" : "Continue · \(book.resumeLabel)", systemImage: "book.fill")
                            .lineLimit(1).frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.pill).disabled(model.busy)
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
                ContentRows(tab: tab, book: book, marks: model.marks) { model.show($0.place) }
                    .listRowBackground(Palette.page)
            }
            .listStyle(.plain)
            .background(Palette.page)
            .scrollContentBackground(.hidden)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItemGroup(placement: .primaryAction) {
                    Button { lookup = true } label: { Image(systemName: "text.magnifyingglass") }
                        .accessibilityLabel("Find metadata")
                    Menu {
                        Toggle(isOn: Binding(get: { model.strip }, set: { model.setStrip($0) })) {
                            Label("Long strip", systemImage: "rectangle.split.1x2")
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
                if let t = model.opened, t.started { ProgressLine(percent: t.percent).padding(.top, 4) }
            }
        }
    }
}

struct ContentRows: View {
    let tab: ContentsTab
    let book: Book
    let marks: [Item]
    let pick: (Item) -> Void

    var body: some View {
        let rows = switch tab {
        case .chapters: book.contents
        case .volumes: book.volumes
        case .bookmarks: marks
        }
        if rows.isEmpty {
            Text(tab == .bookmarks ? "Bookmark a page while reading to find it here."
                 : "No chapter labels found. Open Volumes to read whole files.")
                .font(.inter(14)).foregroundStyle(Palette.muted)
        }
        ForEach(Array(rows.enumerated()), id: \.offset) { _, item in
            Button { pick(item) } label: {
                HStack(spacing: 14) {
                    ZStack {
                        if tab == .bookmarks { Image(systemName: "bookmark.fill").foregroundStyle(Palette.copper) }
                        else if item.current { Ribbon(height: 22) }
                        else if item.read { Image(systemName: "checkmark").foregroundStyle(Palette.muted) }
                    }.frame(width: 24)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(item.label).font(.inter(15, semibold: item.current))
                            .foregroundStyle(item.read && !item.current ? Palette.muted : Palette.ink)
                        Text(item.detail).font(.inter(12)).foregroundStyle(Palette.muted).lineLimit(1)
                    }
                    Spacer()
                    if item.current && tab != .bookmarks {
                        Text("Reading").font(.inter(12, semibold: true)).foregroundStyle(Palette.copper)
                    }
                }
                .frame(minHeight: 44).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityValue(item.current ? "Reading" : item.read ? "Read" : "")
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
