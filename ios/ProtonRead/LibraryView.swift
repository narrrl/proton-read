import SwiftUI

struct LibraryView: View {
    @Bindable var model: ReadModel
    @Namespace private var zoom
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        let shown = filterTitles(model.titles, query: model.query, progress: model.progress, source: model.source,
                                 sort: model.sort)
        // Large type does not fit two caption lines under a narrow cover: use the list.
        let list = !model.grid || typeSize.isAccessibilitySize
        Group {
            if shown.isEmpty {
                ContentUnavailableView {
                    Label(model.titles.isEmpty ? "Your library is empty" : "Nothing matches", systemImage: "magnifyingglass")
                } description: {
                    Text(model.titles.isEmpty ? "Import files from the Shelf." : "Try another search or clear the filters.")
                } actions: {
                    if !model.titles.isEmpty {
                        Button("Clear filters") { model.query = ""; model.progress = .all; model.source = "" }.buttonStyle(.tonalPill)
                    }
                }
            } else if list {
                List(shown) { t in
                    Button { model.open(t) } label: {
                        HStack(spacing: 14) {
                            CoverView(model: model, title: t).frame(width: 52).zoomSource(id: t.key, in: zoom)
                            VStack(alignment: .leading, spacing: 4) {
                                Text(t.name).font(.inter(15, semibold: true)).lineLimit(2)
                                Text(t.caption).font(.inter(13)).foregroundStyle(Palette.muted)
                                if !t.sourceName.isEmpty, !model.sources.isEmpty {
                                    Text(t.sourceName).font(.inter(12)).foregroundStyle(Palette.muted).lineLimit(1)
                                }
                                if t.reading { ProgressLine(percent: t.percent).frame(maxWidth: 220) }
                            }
                            Spacer()
                            if t.reading { Text("\(t.percent)%").font(.inter(12, semibold: true)).foregroundStyle(Palette.copper) }
                        }
                    }
                    .buttonStyle(.plain)
                    .contextMenu { TitleMenu(model: model, title: t) }
                    .listRowBackground(Palette.page)
                }
                .listStyle(.plain)
                .refreshable { await model.rescan() }
            } else {
                ScrollView {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 112), spacing: 12, alignment: .top)], spacing: 18) {
                        ForEach(shown) { Tile(model: model, title: $0, namespace: zoom) }
                    }.padding(16)
                }
                .refreshable { await model.rescan() }
            }
        }
        .safeAreaInset(edge: .top) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(ProgressFilter.allCases) { filter in
                        let on = model.progress == filter
                        Button(filter.rawValue) { model.progress = filter }
                            .font(.inter(13, semibold: on)).buttonStyle(.plain)
                            .padding(.horizontal, 14).padding(.vertical, 8)
                            .background(on ? Palette.accentDim : Palette.card, in: Capsule())
                            .accessibilityAddTraits(on ? .isSelected : [])
                    }
                }.padding(.horizontal, 16)
            }
            .padding(.bottom, 8)
            .frame(maxWidth: .infinity)
            .background(Palette.page)
        }
        .background(Palette.page)
        .navigationTitle("Library")
        .searchable(text: $model.query, prompt: "Search titles")
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                if !model.sources.isEmpty {
                    Menu {
                        Picker("Source", selection: $model.source) {
                            Text("All sources").tag("")
                            Text("On this device").tag(localSource)
                            ForEach(model.sources, id: \.id) { Text($0.name).tag($0.id) }
                        }
                    } label: {
                        Image(systemName: model.source.isEmpty
                              ? "line.3.horizontal.decrease.circle" : "line.3.horizontal.decrease.circle.fill")
                    }.accessibilityLabel("Source")
                }
                Menu {
                    Picker("Sort", selection: $model.sort) {
                        ForEach(SortOrder.allCases) { Text($0.rawValue).tag($0) }
                    }
                } label: { Image(systemName: "arrow.up.arrow.down") }.accessibilityLabel("Sort")
                Button { model.grid.toggle() } label: {
                    Image(systemName: model.grid ? "list.bullet" : "square.grid.2x2")
                }.accessibilityLabel(model.grid ? "Show as list" : "Show as grid")
            }
        }
        .navigationDestination(isPresented: Binding(
            get: { model.detailsTab == .library && model.book != nil },
            set: { if !$0 { model.closeDetails() } })) {
            DetailsView(model: model).zoomDestination(id: model.opened?.key ?? "", in: zoom)
        }
    }
}
