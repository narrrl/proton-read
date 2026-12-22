import SwiftUI

struct SettingsView: View {
    let model: ReadModel
    @AppStorage("theme") private var theme: ThemeMode = .dark
    @AppStorage("defaultRtl") private var defaultRtl = true
    @AppStorage("spread") private var spread: Spread = .auto
    @AppStorage("paper") private var paper: Paper = .black
    @AppStorage("stripGap") private var stripGap = 0
    @AppStorage("tapZones") private var tapZones = true
    @AppStorage("keepAwake") private var keepAwake = true
    @AppStorage("turn") private var turn: TurnStyle = .slide
    @State private var license = false
    @State private var storage: Storage?
    @State private var deleting = false

    var body: some View {
        Form {
            Section("Appearance") {
                Picker("Theme", selection: $theme) {
                    ForEach(ThemeMode.allCases) { Text($0.label).tag($0) }
                }.pickerStyle(.segmented)
            }
            Section {
                Picker("New series read", selection: $defaultRtl) {
                    Text("Left to right").tag(false)
                    Text("Right to left").tag(true)
                }
                Picker("Pages at a time", selection: $spread) {
                    ForEach(Spread.allCases) { Text($0.label).tag($0) }
                }
                Picker("Page turn", selection: $turn) {
                    ForEach(TurnStyle.allCases) { Text($0.label).tag($0) }
                }
                Picker("Page background", selection: $paper) {
                    ForEach(Paper.allCases) { Text($0.label).tag($0) }
                }
                Picker("Long-strip gap", selection: $stripGap) {
                    Text("None").tag(0)
                    Text("Small").tag(8)
                    Text("Large").tag(24)
                }
                Toggle("Tap the edges to turn", isOn: $tapZones)
                Toggle("Keep the screen on", isOn: $keepAwake)
            } header: { Text("Reader") } footer: {
                Text("Auto shows two pages in landscape on wide screens. Covers and landscape pages stay single. With edge taps off, taps show the controls and swipes still turn.")
            }
            offline
            sync
            Section("About") {
                LabeledContent("Proton Read", value: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "")
                Text("Unofficial community app. Not affiliated with Proton AG.").foregroundStyle(Palette.muted)
                Button("Inter typeface license") { license = true }
            }
        }
        .scrollContentBackground(.hidden)
        .background(Palette.page)
        .navigationTitle("Settings")
        .task(id: model.downloads.map(\.state)) { await measure() }
        .confirmationDialog("Delete synced data?", isPresented: $deleting, titleVisibility: .visible) {
            Button("Delete", role: .destructive) { model.deleteSynced() }
        } message: {
            Text("The sync files of all your devices move to Drive's trash. Places and bookmarks stay on each device.")
        }
        .sheet(isPresented: $license) {
            NavigationStack {
                ScrollView {
                    Text((Bundle.main.url(forResource: "Inter-OFL", withExtension: "txt"))
                        .flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? "License text unavailable.")
                        .font(.system(.footnote, design: .monospaced)).padding()
                }
                .navigationTitle("Inter").navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { license = false } } }
            }
        }
    }

    private func measure() async { storage = try? await model.worker.store { $0.storage() } }

    private var offline: some View {
        let count = { (states: [String]) in model.downloads.filter { states.contains($0.state) }.count }
        return Section {
            Toggle("Save over Wi-Fi only", isOn: Binding(get: { model.wifiOnly }, set: { model.setWifiOnly($0) }))
            Button { model.progress = .offline; model.tab = .library } label: {
                LabeledContent("Saved files", value: "\(count(["saved"])), \(sizeLabel(storage?.saved ?? 0))")
            }
            if count(["queued", "running"]) > 0 { Button("Pause saving") { model.pauseDownloads() } }
            else if count(["paused", "failed"]) > 0 { Button("Continue saving") { model.resumeDownloads() } }
            Button {
                model.perform {
                    try await model.worker.change { try $0.clearCache() }
                    await measure()
                    model.say("Cache cleared")
                }
            } label: { LabeledContent("Clear cache", value: sizeLabel(storage?.cache ?? 0)) }
        } header: { Text("Offline reading") } footer: {
            Text("Files are saved while the app is open, and continue the next time. Clearing the cache keeps them.")
        }
    }

    private var sync: some View {
        Section {
            if model.username.isEmpty {
                Button("Sign in to sync across devices") { model.tab = .sources }
            } else {
                Toggle("Sync across devices", isOn: Binding(get: { model.synced != nil }, set: { model.setSync($0) }))
                if let time = model.synced {
                    Button { model.sync(quiet: false) } label: {
                        LabeledContent(model.syncing ? "Syncing…" : "Sync now", value: time == 0 ? "Not yet" :
                            Date(timeIntervalSince1970: Double(time) / 1000).formatted(.relative(presentation: .named)))
                    }
                }
                Button("Delete synced data", role: .destructive) { deleting = true }
            }
        } header: { Text("Sync") } footer: {
            Text("Keeps places, read marks and bookmarks of Drive series in a small encrypted file in your own Drive.")
        }
    }
}
