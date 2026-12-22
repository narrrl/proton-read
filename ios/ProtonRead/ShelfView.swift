import SwiftUI

struct ShelfView: View {
    let model: ReadModel
    let addFiles: () -> Void
    @Namespace private var zoom

    var body: some View {
        let shelves = Shelves(model.titles)
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                if !model.loaded {
                    SkeletonGrid()
                } else if model.titles.isEmpty {
                    ContentUnavailableView {
                        Label("Open your first volume", systemImage: "book.closed")
                    } description: {
                        Text("Read CBZ, ZIP and PDF files from Proton Drive, a public share link, or Files on this device.")
                    } actions: {
                        Button("Add a Drive folder") { model.openSources("drive") }.buttonStyle(.pill)
                        Button("Paste a share link") { model.openSources("link") }.buttonStyle(.tonalPill)
                        Button("Open files", action: addFiles).buttonStyle(.tonalPill)
                    }
                    .padding(.top, 40)
                } else {
                    if let hero = shelves.hero { Hero(model: model, title: hero, namespace: zoom) }
                    if !shelves.reading.isEmpty {
                        SectionHeading(text: "Reading")
                        ScrollView(.horizontal, showsIndicators: false) {
                            LazyHStack(alignment: .top, spacing: 12) {
                                ForEach(shelves.reading) { Tile(model: model, title: $0, namespace: zoom).frame(width: 112) }
                            }
                        }
                    }
                    if !shelves.recent.isEmpty {
                        SectionHeading(text: shelves.hero == nil ? "Recently added" : "Up next on your shelf")
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 112), spacing: 12, alignment: .top)], spacing: 18) {
                            ForEach(shelves.recent) { Tile(model: model, title: $0, namespace: zoom) }
                        }
                    }
                    if shelves.hero == nil, shelves.recent.isEmpty {
                        ContentUnavailableView {
                            Label("All caught up", systemImage: "checkmark.circle")
                        } description: {
                            Text("Every series here is finished.")
                        } actions: {
                            Button("Show finished series") { model.progress = .finished; model.tab = .library }.buttonStyle(.tonalPill)
                        }.padding(.top, 40)
                    }
                }
            }
            .padding(.horizontal, 16).padding(.bottom, 24)
        }
        .background(Palette.page)
        .navigationTitle("Shelf")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button(action: addFiles) { Image(systemName: "plus") }.accessibilityLabel("Import files")
            }
        }
        .refreshable { await model.rescan() }
        .navigationDestination(isPresented: Binding(
            get: { model.detailsTab == .shelf && model.book != nil },
            set: { if !$0 { model.closeDetails() } })) {
            DetailsView(model: model).zoomDestination(id: model.opened?.key ?? "", in: zoom)
        }
    }
}

/// The current book: its cover, its exact place and one action to resume.
private struct Hero: View {
    let model: ReadModel
    let title: Title
    let namespace: Namespace.ID

    var body: some View {
        HStack(alignment: .bottom, spacing: 16) {
            Button { model.open(title) } label: {
                CoverView(model: model, title: title).frame(width: 120).zoomSource(id: title.key, in: namespace)
            }.buttonStyle(.plain).accessibilityLabel("Details for \(title.name)")
            VStack(alignment: .leading, spacing: 6) {
                Text("Continue reading").font(.inter(12, semibold: true, relativeTo: .caption)).foregroundStyle(Palette.copper)
                Text(title.name).font(.display(26)).lineLimit(3)
                Text(title.resumeLabel).font(.inter(13, relativeTo: .footnote)).foregroundStyle(Palette.muted).lineLimit(2)
                ProgressLine(percent: title.percent).padding(.top, 6)
                Button { model.open(title, resume: true) } label: {
                    Label("Continue", systemImage: "book.fill")
                }.buttonStyle(.pill).padding(.top, 8).disabled(model.busy)
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 12))
    }
}
