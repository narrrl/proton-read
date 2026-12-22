import SwiftUI
import WebKit

/// The Sources tab: signing in to Proton, Drive folders and public share links.
struct SourcesView: View {
    @Bindable var model: ReadModel

    private enum Screen: Equatable { case sources, login, mailbox, code, link, folders }

    @State private var screen: Screen = .sources
    @State private var path: [SourceRow] = []
    @State private var folders: [SourceRow] = []
    @State private var label = ""
    @State private var link = ""
    @State private var user = ""
    @State private var password = ""
    @State private var answer = ""
    @State private var challenge: Challenge?
    @State private var removing: SourceRow?
    @State private var signingOut = false

    var body: some View {
        content
            .scrollContentBackground(.hidden)
            .background(Palette.page)
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(screen == .sources ? .large : .inline)
            .navigationBarBackButtonHidden()
            .toolbar {
                if screen != .sources {
                    ToolbarItem(placement: .topBarLeading) {
                        Button(action: back) { Image(systemName: "chevron.backward") }
                            .accessibilityLabel("Back").disabled(model.busy)
                    }
                }
                if model.busy {
                    ToolbarItem(placement: .primaryAction) { ProgressView() }
                }
            }
            .onAppear(perform: follow)
            .onChange(of: model.sourcesIntent) { follow() }
            .sheet(item: $challenge) { pending in
                Verification(url: pending.url) { token in
                    challenge = nil
                    signIn(token)
                } cancel: { challenge = nil }
            }
            .confirmationDialog(removing.map { "Remove \($0.name)?" } ?? "Sign out?",
                                isPresented: Binding(get: { removing != nil || signingOut },
                                                     set: { if !$0 { removing = nil; signingOut = false } }),
                                titleVisibility: .visible) {
                if let target = removing {
                    Button("Remove", role: .destructive) {
                        let id = target.id
                        model.updateCatalogs("Source removed") { try $0.remove(id: id) }
                    }
                } else {
                    Button("Sign out", role: .destructive) {
                        model.updateCatalogs("Signed out") { try $0.logout() }
                    }
                }
            } message: {
                Text("This clears the local catalog, reading positions, bookmarks and offline copies for "
                     + (removing == nil ? "all account folders. Public shares stay available." : "this source.")
                     + " Drive files stay untouched.")
            }
    }

    private var title: String {
        switch screen {
        case .sources: "Sources"
        case .login: "Sign in to Proton"
        case .mailbox: "Unlock mailbox"
        case .code: "Two-factor authentication"
        case .link: "Public share"
        case .folders: path.last?.name ?? "Proton Drive"
        }
    }

    @ViewBuilder private var content: some View {
        switch screen {
        case .sources: sourceList
        case .folders: folderList
        case .link: linkForm
        case .login, .mailbox, .code: signInForm
        }
    }

    // The list of sources and the account.

    private var sourceList: some View {
        List {
            Section {
                VStack(alignment: .leading, spacing: 12) {
                    HStack(spacing: 12) {
                        Image(systemName: "person.crop.circle").font(.title2).foregroundStyle(Palette.accentInk)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(model.username.isEmpty ? "Proton Drive" : model.username)
                                .font(.inter(15, semibold: true)).lineLimit(1)
                            Text(model.username.isEmpty ? "Sign in to add folders and device backups" : "Signed in")
                                .font(.inter(13)).foregroundStyle(Palette.muted)
                        }
                        Spacer()
                        if !model.username.isEmpty {
                            Button("Sign out") { signingOut = true }
                                .font(.inter(14, semibold: true)).disabled(model.busy)
                        }
                    }
                    Button(action: openDrive) {
                        Label(model.username.isEmpty ? "Sign in to Proton Drive" : "Browse Drive and devices",
                              systemImage: "cloud").frame(maxWidth: .infinity)
                    }.buttonStyle(.pill).disabled(model.busy)
                    Button { screen = .link } label: {
                        Label("Add a public share link", systemImage: "link").frame(maxWidth: .infinity)
                    }.buttonStyle(.tonalPill).disabled(model.busy)
                }
                .padding(.vertical, 6)
                .listRowBackground(Palette.card)
            } footer: {
                Text("Each source includes the CBZ, ZIP and PDF files in a folder and its subfolders. Drive files are never changed.")
            }
            if !model.sources.isEmpty {
                Section("Your sources") {
                    ForEach(model.sources, id: \.id) { source in
                        SourceItem(model: model, source: source) { removing = source }
                    }
                }
            }
        }
        .refreshable { await model.rescan() }
    }

    // Browsing Drive for a folder to add.

    private var folderList: some View {
        List {
            if !path.isEmpty {
                Section {
                    Text(path.map(\.name).joined(separator: " / ")).font(.inter(13)).foregroundStyle(Palette.muted)
                    TextField("Source name", text: $label).autocorrectionDisabled()
                    Button {
                        let folder = path[path.count - 1].id
                        let name = label.trimmingCharacters(in: .whitespacesAndNewlines)
                        model.updateCatalogs("Source added. Its series are on your shelf.", then: reset) {
                            _ = try $0.addFolder(label: name, folder: folder)
                        }
                    } label: { Text("Add this folder").frame(maxWidth: .infinity) }
                    .buttonStyle(.pill)
                    .disabled(model.busy || label.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
            Section {
                if folders.isEmpty, !model.busy {
                    Text("No subfolders here. Add this folder to scan its files.").foregroundStyle(Palette.muted)
                }
                ForEach(folders, id: \.id) { folder in
                    Button { browse(path + [folder]) } label: {
                        HStack(spacing: 12) {
                            Image(systemName: icon(folder.kind)).foregroundStyle(Palette.accentInk)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(folder.name).font(.inter(15)).foregroundStyle(Palette.ink)
                                Text(folder.kind).font(.inter(12)).foregroundStyle(Palette.muted)
                            }
                            Spacer()
                            Image(systemName: "chevron.forward").font(.footnote).foregroundStyle(Palette.muted)
                        }
                    }
                    .disabled(model.busy)
                }
            }
        }
    }

    // A public share link.

    private var linkForm: some View {
        Form {
            Section {
                TextField("Source name (optional)", text: $label).autocorrectionDisabled()
                SecureField("Share link", text: $link)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                SecureField("Share password (optional)", text: $password)
            } footer: {
                Text("Paste the full Proton Drive link, including the part after #. No account is needed.")
            }
            Button {
                let url = link.trimmingCharacters(in: .whitespacesAndNewlines)
                let secret = password
                let name = label.trimmingCharacters(in: .whitespacesAndNewlines)
                model.updateCatalogs("Share added. Its series are on your shelf.", then: reset) {
                    _ = try $0.addLink(label: name, url: url, password: secret)
                }
            } label: { Text("Add share").frame(maxWidth: .infinity) }
            .buttonStyle(.pill)
            .disabled(model.busy || link.trimmingCharacters(in: .whitespaces).isEmpty)
            .listRowBackground(Color.clear)
        }
    }

    // Signing in: password, then the mailbox password or an authenticator code if the account asks.

    private var signInForm: some View {
        Form {
            Section {
                switch screen {
                case .login:
                    TextField("Proton email or username", text: $user)
                        .textContentType(.username).keyboardType(.emailAddress)
                        .textInputAutocapitalization(.never).autocorrectionDisabled()
                    SecureField("Password", text: $password).textContentType(.password)
                case .code:
                    SecureField("Authenticator code", text: $answer)
                        .textContentType(.oneTimeCode).keyboardType(.numberPad)
                default:
                    SecureField("Mailbox password", text: $answer)
                }
            } footer: {
                switch screen {
                case .login:
                    Text("Unofficial community app. The iOS Keychain protects your session. Your password is never saved.")
                case .code: Text("Enter the code from your authenticator app.")
                default: Text("This account uses a separate mailbox password.")
                }
            }
            .disabled(model.busy)
            Button { signIn(answer) } label: { Text("Continue").frame(maxWidth: .infinity) }
                .buttonStyle(.pill)
                .disabled(model.busy || (screen == .login
                    ? user.trimmingCharacters(in: .whitespaces).isEmpty || password.isEmpty
                    : answer.isEmpty))
                .listRowBackground(Color.clear)
        }
    }

    // Actions.

    private func icon(_ kind: String) -> String { SourceItem.icon(kind) }

    private func follow() {
        guard let intent = model.sourcesIntent else { return }
        model.sourcesIntent = nil
        if intent == "link" { reset(); screen = .link } else { openDrive() }
    }

    private func openDrive() {
        if model.username.isEmpty { screen = .login } else { browse([]) }
    }

    private func browse(_ next: [SourceRow]) {
        model.folders(next.last?.id ?? "") { rows in
            folders = rows
            path = next
            label = next.last?.name ?? ""
            screen = .folders
        }
    }

    private func reset() {
        password = ""; answer = ""; link = ""; label = ""
        challenge = nil
        path = []
        folders = []
        screen = .sources
    }

    private func back() {
        switch screen {
        case .sources: break
        case .folders where !path.isEmpty: browse(Array(path.dropLast()))
        case .login, .mailbox, .code: model.cancelLogin(); reset()
        default: reset()
        }
    }

    private func signIn(_ response: String) {
        let secret = password
        let address = user.trimmingCharacters(in: .whitespacesAndNewlines)
        answer = ""
        model.login(user: address, password: secret, answer: response) { step in
            if step.hasPrefix("https://verify.proton.me/"), let url = URL(string: step) {
                challenge = Challenge(url: url)
                return
            }
            password = ""
            switch step {
            case "done":
                model.say("Signed in. Choose a folder to add.")
                reset()
                browse([])
            case "mailbox": screen = .mailbox
            case "code": screen = .code
            default: model.problem = "Unexpected sign-in step: \(step)"
            }
        } failed: {
            if screen == .code { screen = .login }
        }
    }
}

private struct SourceItem: View {
    let model: ReadModel
    let source: SourceRow
    let remove: () -> Void

    static func icon(_ kind: String) -> String {
        let k = kind.lowercased()
        if k.contains("device") { return "desktopcomputer" }
        if k.contains("share") || k.contains("link") { return "link" }
        return "folder"
    }

    var body: some View {
        let count = model.titles.filter { $0.source == source.id }.count
        Button(action: view) {
            HStack(spacing: 12) {
                Image(systemName: Self.icon(source.kind)).foregroundStyle(Palette.accentInk)
                VStack(alignment: .leading, spacing: 2) {
                    Text(source.name).font(.inter(15)).foregroundStyle(Palette.ink)
                    Text("\(source.kind) · \(count) series").font(.inter(12)).foregroundStyle(Palette.muted)
                }
                Spacer()
            }
        }
        .disabled(model.busy)
        .contextMenu { actions }
        .swipeActions { Button("Remove", role: .destructive, action: remove) }
        .overlay(alignment: .trailing) {
            Menu { actions } label: { Image(systemName: "ellipsis.circle") }
                .accessibilityLabel("Actions for \(source.name)")
        }
    }

    @ViewBuilder private var actions: some View {
        Button(action: view) { Label("View in Library", systemImage: "eye") }
        Button {
            let id = source.id
            model.updateCatalogs("\(source.name) refreshed") { _ = try $0.refresh(id: id) }
        } label: { Label("Scan for changes", systemImage: "arrow.clockwise") }
        Button(role: .destructive, action: remove) { Label("Remove", systemImage: "trash") }
    }

    private func view() {
        model.source = source.id
        model.tab = .library
    }
}

/// A pending human verification page.
private struct Challenge: Identifiable {
    let url: URL
    var id: String { url.absoluteString }
}

/// Proton's human verification page. Its answer comes back through postMessage.
private struct Verification: View {
    let url: URL
    let solved: (String) -> Void
    let cancel: () -> Void

    var body: some View {
        NavigationStack {
            VerificationPage(url: url, answered: solved)
                .navigationTitle("Verification").navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel", action: cancel) } }
        }
    }
}

private struct VerificationPage: UIViewRepresentable {
    let url: URL
    let answered: (String) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(onSolved: answered) }

    func makeUIView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        // Forward the page's own messages, and only those, to the app.
        let script = WKUserScript(source: """
            window.addEventListener('message', e => {
              if (e.origin === location.origin) window.webkit.messageHandlers.readVerification.postMessage(JSON.stringify(e.data))
            })
            """, injectionTime: .atDocumentEnd, forMainFrameOnly: true)
        config.userContentController.addUserScript(script)
        config.userContentController.add(context.coordinator, name: "readVerification")
        let web = WKWebView(frame: .zero, configuration: config)
        web.navigationDelegate = context.coordinator
        context.coordinator.web = web
        web.load(URLRequest(url: url))
        return web
    }

    func updateUIView(_ web: WKWebView, context: Context) {}

    static func dismantleUIView(_ web: WKWebView, coordinator: Coordinator) {
        web.configuration.userContentController.removeScriptMessageHandler(forName: "readVerification")
    }

    @MainActor
    final class Coordinator: NSObject, WKScriptMessageHandler, WKNavigationDelegate {
        let onSolved: (String) -> Void
        weak var web: WKWebView?
        private var answered = false

        init(onSolved: @escaping (String) -> Void) { self.onSolved = onSolved }

        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            guard !answered, let text = message.body as? String, text.count <= 32768,
                  message.frameInfo.isMainFrame,
                  web?.url?.absoluteString.hasPrefix("https://verify.proton.me/") == true,
                  solved(message: text) else { return }
            answered = true
            onSolved(text)
        }

        // Stay on Proton's own HTTPS pages.
        func webView(_ webView: WKWebView,
                     decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
            let url = action.request.url
            let allowed = url?.scheme == "https" && (url?.host?.hasSuffix(".proton.me") ?? false)
            return allowed ? .allow : .cancel
        }
    }
}
