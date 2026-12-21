import SwiftUI
import UIKit

/// Two pages side by side: a wide window in landscape, or whenever the reader asks.
func showsSpreads(_ spread: Spread, landscape: Bool, regularWidth: Bool) -> Bool {
    switch spread {
    case .single: false
    case .double: true
    case .auto: landscape && regularWidth
    }
}

struct ReaderView: View {
    @Bindable var model: ReadModel
    @AppStorage("paper") private var paper: Paper = .black
    @AppStorage("spread") private var spreadSetting: Spread = .auto
    @AppStorage("tapZones") private var tapZones = true
    @AppStorage("keepAwake") private var keepAwake = true
    @AppStorage("stripGap") private var stripGap = 0
    @State private var chrome = true
    @State private var contents = false
    @State private var display = false
    @State private var preview: Double?
    @State private var visible: Int?
    @Environment(\.horizontalSizeClass) private var widthClass
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { geometry in
            let landscape = geometry.size.width > geometry.size.height
            ZStack {
                paper.color.ignoresSafeArea()
                if let page = model.page, let book = model.book {
                    if model.strip { strip(page, width: Int(geometry.size.width * UIScreen.main.scale)) }
                    else { canvas(page, book) }
                } else {
                    ProgressView().tint(paper.dark ? .white : .black)
                }
                if model.loading && model.page != nil {
                    ProgressView().tint(paper.dark ? .white : .black)
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing).padding(24)
                }
                if let card = model.ending { endCard(card) }
            }
            .overlay(alignment: .top) { if chrome { topBar.transition(.move(edge: .top).combined(with: .opacity)) } }
            .overlay(alignment: .bottom) { if chrome, let page = model.page { bottomBar(page).transition(.move(edge: .bottom).combined(with: .opacity)) } }
            .animation(reduceMotion ? nil : .easeOut(duration: 0.18), value: chrome)
            .onChange(of: showsSpreads(spreadSetting, landscape: landscape, regularWidth: widthClass == .regular), initial: true) { _, on in
                model.setSpreads(on)
            }
        }
        .statusBarHidden(!chrome)
        .persistentSystemOverlays(chrome ? .automatic : .hidden)
        .onAppear { UIApplication.shared.isIdleTimerDisabled = keepAwake }
        .onDisappear { UIApplication.shared.isIdleTimerDisabled = false }
        .sheet(isPresented: $contents) { contentsSheet }
        .sheet(isPresented: $display) { displaySheet.presentationDetents([.medium]) }
    }

    private func canvas(_ page: Rendered, _ book: Book) -> some View {
        PageCanvas(image: page.image, label: page.frame.label) { x in
            if !tapZones || (0.35...0.65).contains(x) { chrome.toggle() }
            else { model.turn(forward: (x < 0.35) == book.rtl) }
        } swipe: { rightward in
            model.turn(forward: rightward == book.rtl)
        }
        .ignoresSafeArea()
        .id(page.partner == nil ? "\(page.place.release)/\(page.place.page)" : "\(page.place.release)/\(page.place.page)+")
        .transition(.opacity)
        .animation(model.crossfade && !reduceMotion ? .easeInOut(duration: 0.12) : nil, value: page)
        .accessibilityAction(named: "Next page") { model.turn(forward: true) }
        .accessibilityAction(named: "Previous page") { model.turn(forward: false) }
    }

    private func strip(_ page: Rendered, width: Int) -> some View {
        let release = page.place.release
        let count = Int(page.frame.count)
        return ScrollView {
            LazyVStack(spacing: CGFloat(stripGap)) {
                ForEach(0..<count, id: \.self) { i in
                    StripPage(model: model, place: Place(release: release, page: UInt32(i)), width: width).id(i)
                }
                Button("Finish \(page.frame.releaseLabel)") { model.stripEnd(release: release, count: UInt32(count)) }
                    .buttonStyle(.pill).padding(.vertical, 48)
            }
            .scrollTargetLayout()
        }
        .scrollPosition(id: $visible, anchor: .top)
        .ignoresSafeArea()
        .onTapGesture { chrome.toggle() }
        .id(release)
        .onAppear { visible = Int(page.frame.index) }
        .onChange(of: visible) { _, i in
            if let i, i < count { model.track(Place(release: release, page: UInt32(i))) }
        }
    }

    private var topBar: some View {
        let marked = model.page.map { p in model.marks.contains { $0.place == p.place || $0.place == p.partner } } ?? false
        return HStack(spacing: 4) {
            Button { model.closeReader() } label: { Image(systemName: "chevron.backward").frame(width: 44, height: 44) }
                .accessibilityLabel("Back")
            VStack(alignment: .leading, spacing: 2) {
                Text(model.match?.title ?? model.book?.series ?? "").font(.inter(15, semibold: true)).lineLimit(1)
                if let p = model.page {
                    Text([p.frame.releaseLabel, p.frame.label].filter { !$0.isEmpty }.joined(separator: " · "))
                        .font(.inter(12)).foregroundStyle(Palette.muted).lineLimit(1)
                }
            }
            Spacer()
            Button { model.toggleDirection() } label: { Image(systemName: "arrow.left.arrow.right").frame(width: 44, height: 44) }
                .accessibilityLabel(model.book?.rtl == true ? "Reading right to left. Switch to left to right" : "Reading left to right. Switch to right to left")
            Button { model.bookmark() } label: {
                Image(systemName: marked ? "bookmark.fill" : "bookmark").frame(width: 44, height: 44)
                    .foregroundStyle(marked ? Palette.copper : Palette.ink)
            }.accessibilityLabel(marked ? "Remove bookmark" : "Bookmark this page")
        }
        .padding(.horizontal, 8)
        .background(.ultraThinMaterial)
    }

    private func bottomBar(_ page: Rendered) -> some View {
        let count = Int(page.frame.count)
        let index = model.strip ? min(visible ?? Int(page.frame.index), count - 1) : Int(page.frame.index)
        let shown = preview.map { Int($0.rounded()) } ?? index
        return VStack(spacing: 4) {
            HStack {
                Button { contents = true } label: { Image(systemName: "list.bullet").frame(width: 44, height: 44) }
                    .accessibilityLabel("Contents")
                Spacer()
                Text("Page \(shown + 1) of \(count)").font(.inter(13, semibold: true)).monospacedDigit()
                Spacer()
                Button { display = true } label: { Image(systemName: "textformat.size").frame(width: 44, height: 44) }
                    .accessibilityLabel("Display settings")
            }
            if count > 1 {
                Slider(value: Binding(get: { preview ?? Double(index) }, set: { preview = $0 }),
                       in: 0...Double(count - 1)) { editing in
                    guard !editing, let value = preview else { return }
                    preview = nil
                    let target = Int(value.rounded())
                    guard target != index else { return }
                    if model.strip { visible = target }
                    else { model.show(Place(release: page.place.release, page: UInt32(target)), jump: true) }
                }
                .tint(Palette.copper)
                .environment(\.layoutDirection, model.book?.rtl == true ? .rightToLeft : .leftToRight)
                .accessibilityLabel("Page navigator")
            }
        }
        .padding(.horizontal, 12).padding(.bottom, 4)
        .background(.ultraThinMaterial)
    }

    private func endCard(_ card: EndCard) -> some View {
        VStack(spacing: 10) {
            Ribbon(height: 28)
            Text("End of \(model.page?.frame.releaseLabel ?? "file")").font(.display(22, relativeTo: .title2))
                .multilineTextAlignment(.center)
            Text(card.next != nil ? "Next: \(card.label.isEmpty ? "the following file" : card.label)" : "You are all caught up.")
                .font(.inter(14)).foregroundStyle(Palette.muted).multilineTextAlignment(.center)
            if card.next != nil {
                Button("Continue reading") { model.turn(forward: true) }.buttonStyle(.pill).padding(.top, 6)
            }
            Button("Back to contents") { model.closeReader() }.buttonStyle(.tonalPill)
            Button("Stay on this page") { model.ending = nil }.font(.inter(14)).padding(.top, 2)
        }
        .padding(24).frame(maxWidth: 380)
        .background(Palette.cardHigh, in: RoundedRectangle(cornerRadius: 16))
        .shadow(radius: 12)
        .padding(24)
    }

    private var contentsSheet: some View {
        NavigationStack {
            if let book = model.book {
                ContentsSheet(model: model, book: book) { place in
                    contents = false
                    if model.strip, let p = model.page, place.release == p.place.release { visible = Int(place.page) }
                    else { model.show(place, jump: true) }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private var displaySheet: some View {
        NavigationStack {
            Form {
                Picker("Direction", selection: Binding(get: { model.book?.rtl ?? false },
                                                       set: { if $0 != model.book?.rtl { model.toggleDirection() } })) {
                    Text("Left to right").tag(false)
                    Text("Right to left").tag(true)
                }.pickerStyle(.segmented)
                Picker("Layout", selection: Binding(get: { model.strip }, set: { model.setStrip($0) })) {
                    Text("Pages").tag(false)
                    Text("Long strip").tag(true)
                }.pickerStyle(.segmented)
                if !model.strip {
                    Picker("Pages at a time", selection: $spreadSetting) {
                        ForEach(Spread.allCases) { Text($0.label).tag($0) }
                    }
                }
                Picker("Background", selection: $paper) {
                    ForEach(Paper.allCases) { Text($0.label).tag($0) }
                }
            }
            .navigationTitle("Display").navigationBarTitleDisplayMode(.inline)
        }
    }
}

private struct ContentsSheet: View {
    let model: ReadModel
    let book: Book
    let pick: (Place) -> Void
    @State private var tab: ContentsTab = .chapters

    var body: some View {
        List {
            Picker("Contents", selection: $tab) {
                ForEach(ContentsTab.allCases) { Text($0.rawValue).tag($0) }
            }.pickerStyle(.segmented).listRowSeparator(.hidden)
            ContentRows(tab: tab, book: book, marks: model.marks) { pick($0.place) }
        }
        .listStyle(.plain)
        .navigationTitle("Contents").navigationBarTitleDisplayMode(.inline)
        .onAppear { tab = ContentsTab.initial(book) }
    }
}

private struct StripPage: View {
    let model: ReadModel
    let place: Place
    let width: Int
    @State private var image: CGImage?

    var body: some View {
        Group {
            if let image {
                Image(decorative: image, scale: 1).resizable()
                    .aspectRatio(CGFloat(image.width) / CGFloat(image.height), contentMode: .fit)
                    .accessibilityLabel("Page \(place.page + 1)")
            } else {
                Color.clear.aspectRatio(2.0 / 3.0, contentMode: .fit).overlay { ProgressView() }
            }
        }
        .task(id: place) { image = await model.stripImage(place, width: width) }
    }
}
