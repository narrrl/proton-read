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
    @State private var license = false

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
            Section("About") {
                LabeledContent("Proton Read", value: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "")
                Text("Unofficial community app. Not affiliated with Proton AG.").foregroundStyle(Palette.muted)
                Button("Inter typeface license") { license = true }
            }
        }
        .scrollContentBackground(.hidden)
        .background(Palette.page)
        .navigationTitle("Settings")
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
}
