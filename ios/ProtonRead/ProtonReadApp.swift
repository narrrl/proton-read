import SwiftUI
import UniformTypeIdentifiers

@main
struct ProtonReadApp: App {
    @AppStorage("theme") private var theme: ThemeMode = .dark
    var body: some Scene {
        WindowGroup {
            RootView()
                .preferredColorScheme(theme.scheme)
                .tint(Palette.accentInk)
                .font(.inter(15))
        }
    }
}

/// Shelf, Library, Sources and Settings, with the reader over everything.
struct RootView: View {
    @State private var model = ReadModel()
    @State private var naming = false
    @State private var importing = false
    @State private var series = ""

    var body: some View {
        TabView(selection: $model.tab) {
            NavigationStack { ShelfView(model: model) { naming = true } }
                .tabItem { Label("Shelf", systemImage: "books.vertical") }.tag(AppTab.shelf)
            NavigationStack { LibraryView(model: model) }
                .tabItem { Label("Library", systemImage: "square.grid.2x2") }.tag(AppTab.library)
            NavigationStack { SourcesView(model: model) }
                .tabItem { Label("Sources", systemImage: "cloud") }.tag(AppTab.sources)
            NavigationStack { SettingsView(model: model) }
                .tabItem { Label("Settings", systemImage: "gearshape") }.tag(AppTab.settings)
        }
        .background(Palette.page)
        .overlay(alignment: .bottom) { Overlays(model: model).padding(.bottom, 56) }
        .fullScreenCover(isPresented: Binding(get: { model.reading }, set: { if !$0 { model.closeReader() } })) {
            ReaderView(model: model)
                .overlay(alignment: .bottom) { Overlays(model: model).padding(.bottom, 120) }
        }
        .task { model.load() }
        .alert("Proton Read", isPresented: Binding(get: { model.problem != nil }, set: { if !$0 { model.problem = nil } })) {
            Button("OK") { model.problem = nil }
        } message: { Text(model.problem ?? "") }
        .alert("Import a series", isPresented: $naming) {
            TextField("Series name", text: $series)
            Button("Choose files") { importing = true }
                .disabled(series.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Choose CBZ or ZIP files from one series. Reuse a name to add volumes. Copies stay on this device.")
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.data], allowsMultipleSelection: true) { result in
            if let urls = try? result.get(), !urls.isEmpty { model.add(urls, to: series) }
        }
    }
}

/// Import progress and short notices with an optional action.
private struct Overlays: View {
    let model: ReadModel
    var body: some View {
        VStack(spacing: 10) {
            if case let (done, total)? = model.importStatus {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Importing \(done + 1) of \(total)").font(.inter(15, semibold: true))
                    ProgressView(value: Double(done) + 0.5, total: Double(total)).tint(Palette.accent)
                }
                .padding(16).frame(maxWidth: 420)
                .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
            }
            if let toast = model.toast {
                HStack(spacing: 12) {
                    Text(toast.text).font(.inter(14))
                    if let action = toast.action {
                        Button(action) { model.toast = nil; toast.perform?() }
                            .font(.inter(14, semibold: true)).foregroundStyle(Palette.accentInk)
                    }
                }
                .padding(.horizontal, 18).padding(.vertical, 12)
                .background(.regularMaterial, in: Capsule())
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .padding(.horizontal, 16)
        .animation(.snappy, value: model.toast?.id)
    }
}
