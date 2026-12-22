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
    @State private var pages = false
    /// How far the current page is pulled aside. It counts for that page only,
    /// so the next one starts centred in the very frame it appears in.
    @State private var drag: CGFloat = 0
    @State private var dragged: Place?
    @State private var stripZoom: CGFloat = 1
    @State private var stripStart: CGFloat = 1
    /// Pages not loaded yet take the shape of the last one seen, so nothing jumps.
    @State private var stripRatio: CGFloat = 2.0 / 3.0
    /// A turn whose slide is running.
    @State private var pending: Bool?
    @AppStorage("turn") private var turnStyle: TurnStyle = .slide
    @Environment(\.horizontalSizeClass) private var widthClass
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        GeometryReader { geometry in
            let landscape = geometry.size.width > geometry.size.height
            ZStack {
                paper.color.ignoresSafeArea()
                if let gate = model.gate {
                    PdfGate(model: model, gate: gate)
                } else if let page = model.page, let book = model.book {
                    if model.strip { strip(page, width: Int(geometry.size.width * UIScreen.main.scale)) }
                    else { slidingPages(page, book, width: geometry.size.width) }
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
            .onChange(of: geometry.size, initial: true) { _, size in
                let scale = UIScreen.main.scale
                let insets = geometry.safeAreaInsets
                model.setViewport(CGSize(width: (size.width + insets.leading + insets.trailing) * scale,
                                         height: (size.height + insets.top + insets.bottom) * scale))
            }
            .onChange(of: model.loading) { _, loading in
                // The page could not be loaded: bring the old one back.
                if !loading, pending == nil, offset(model.page) != 0 { springBack() }
            }
            .sensoryFeedback(.impact, trigger: model.ending) { $1 != nil }
            .sensoryFeedback(.selection, trigger: model.marks.count)
        }
        .statusBarHidden(!chrome)
        .persistentSystemOverlays(chrome ? .automatic : .hidden)
        .onAppear { UIApplication.shared.isIdleTimerDisabled = keepAwake }
        .onDisappear { UIApplication.shared.isIdleTimerDisabled = false }
        .sheet(isPresented: $contents) { contentsSheet }
        .sheet(isPresented: $pages) {
            if let page = model.page {
                PageGrid(model: model, page: page) { place in pages = false; jump(place) }
                    .presentationDetents([.medium, .large])
            }
        }
        .sheet(isPresented: $display) { displaySheet.presentationDetents([.medium]) }
    }

    private func jump(_ place: Place) {
        if model.strip, let p = model.page, place.release == p.place.release { visible = Int(place.page) }
        else { model.show(place, jump: true) }
    }

    // Turning pages.

    private var slides: Bool { turnStyle == .slide && !reduceMotion }
    private func offset(_ page: Rendered?) -> CGFloat { page?.place == dragged ? drag : 0 }

    /// The current page, and beside it the ones a drag pulls in.
    private func slidingPages(_ page: Rendered, _ book: Book, width: CGFloat) -> some View {
        let span = width + 12
        let shift = offset(page)
        return ZStack {
            if slides, shift != 0 {
                // Forward pulls to the right in right-to-left reading.
                let forward = (shift > 0) == book.rtl
                if let beside = forward ? model.forwardPage : model.backwardPage {
                    Image(decorative: beside.image, scale: 1).resizable().scaledToFit()
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .ignoresSafeArea()
                        .offset(x: shift + (shift > 0 ? -span : span))
                }
            }
            canvas(page, book, span: span).offset(x: shift)
        }
    }

    private func side(_ forward: Bool) -> CGFloat { forward == (model.book?.rtl ?? true) ? 1 : -1 }

    /// Whether a neighbour in this file, or the file before, can slide in.
    private func opens(_ forward: Bool) -> Bool {
        guard let page = model.page, model.ending == nil else { return false }
        return forward ? model.nextPlace?.release == page.place.release : model.previousPlace != nil
    }

    private func springBack() {
        withAnimation(.spring(duration: 0.25)) { drag = 0 }
    }

    private func go(_ forward: Bool, span: CGFloat) {
        if let first = pending {
            // Another turn during the motion: finish the first and turn at once.
            pending = nil
            model.turn(forward: first)
            model.turn(forward: forward)
            return
        }
        guard slides, opens(forward), let place = model.page?.place else {
            model.turn(forward: forward)
            springBack()
            return
        }
        pending = forward
        if dragged != place { dragged = place; drag = 0 }
        withAnimation(.easeOut(duration: 0.18), completionCriteria: .logicallyComplete) {
            drag = side(forward) * span
        } completion: {
            guard pending == forward, dragged == place else { return }
            pending = nil
            model.turn(forward: forward)
            // Still here and not on its way: nothing to turn to after all.
            if model.page?.place == place, !model.loading { springBack() }
        }
    }

    private func pulled(_ x: CGFloat, velocity: CGFloat, ended: Bool, span: CGFloat) {
        guard pending == nil, let place = model.page?.place else { return }
        let forward = (x > 0) == (model.book?.rtl ?? true)
        guard ended else {
            guard slides else { return }
            dragged = place
            // Nothing to pull in: give a little, then resist.
            drag = max(-span, min(span, opens(forward) ? x : x * 0.25))
            return
        }
        let flung = abs(velocity) > 600 && abs(x) > 24
        let returned = abs(velocity) > 600 && (velocity > 0) != (x > 0)
        if (abs(x) >= min(span * 0.22, 96) || flung) && !returned && x != 0 { go(forward, span: span) }
        else { springBack() }
    }

    private func canvas(_ page: Rendered, _ book: Book, span: CGFloat) -> some View {
        PageCanvas(image: page.image, label: page.frame.label, tap: { x in
            if !tapZones || (0.35...0.65).contains(x) { chrome.toggle() }
            else { go((x < 0.35) == book.rtl, span: span) }
        }, drag: { x, velocity, ended in
            pulled(x, velocity: velocity, ended: ended, span: span)
        }, sharper: { await model.sharper(page) })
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
        // Zoomed in, the strip is wider than the screen and scrolls both ways.
        return ScrollView(stripZoom > 1 ? [.vertical, .horizontal] : .vertical) {
            LazyVStack(spacing: CGFloat(stripGap)) {
                ForEach(0..<count, id: \.self) { i in
                    StripPage(model: model, place: Place(release: release, page: UInt32(i)), width: width,
                              ratio: $stripRatio).id(i)
                }
                Button("Finish \(page.frame.releaseLabel)") { model.stripEnd(release: release, count: UInt32(count)) }
                    .buttonStyle(.pill).padding(.vertical, 48)
            }
            .scrollTargetLayout()
            .containerRelativeFrame(.horizontal) { length, _ in length * stripZoom }
        }
        .onTapGesture(count: 2) {
            withAnimation(.snappy) { stripZoom = stripZoom > 1 ? 1 : 2 }
            stripStart = stripZoom
        }
        .simultaneousGesture(MagnifyGesture()
            .onChanged { stripZoom = min(3, max(1, stripStart * $0.magnification)) }
            .onEnded { _ in stripStart = stripZoom })
        .scrollPosition(id: $visible, anchor: .top)
        .ignoresSafeArea()
        .onTapGesture { chrome.toggle() }
        .id(release)
        .onAppear {
            stripRatio = CGFloat(page.image.width) / CGFloat(page.image.height)
            visible = Int(page.frame.index)
        }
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
            if preview != nil {
                SliderPreview(model: model, place: Place(release: page.place.release, page: UInt32(shown)))
            }
            HStack {
                Button { model.refreshBook(); contents = true } label: { Image(systemName: "list.bullet").frame(width: 44, height: 44) }
                    .accessibilityLabel("Contents")
                Button { pages = true } label: { Image(systemName: "square.grid.3x3").frame(width: 44, height: 44) }
                    .accessibilityLabel("All pages")
                Spacer()
                Text("Page \(shown + 1) of \(count)").font(.inter(13, semibold: true)).monospacedDigit()
                Spacer()
                Color.clear.frame(width: 44, height: 1)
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
                    jump(place)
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
                    Picker("Page turn", selection: $turnStyle) {
                        ForEach(TurnStyle.allCases) { Text($0.label).tag($0) }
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
            ContentRows(model: model, tab: tab, book: book) { pick($0.place) }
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
    @Binding var ratio: CGFloat
    @State private var image: CGImage?

    var body: some View {
        Group {
            if let image {
                Image(decorative: image, scale: 1).resizable()
                    .aspectRatio(CGFloat(image.width) / CGFloat(image.height), contentMode: .fit)
                    .accessibilityLabel("Page \(place.page + 1)")
            } else {
                Color.clear.aspectRatio(ratio, contentMode: .fit).overlay { ProgressView() }
            }
        }
        .task(id: place) {
            image = await model.stripImage(place, width: width)
            if let image { ratio = CGFloat(image.width) / CGFloat(image.height) }
        }
    }
}

/// The page under the slider's thumb.
private struct SliderPreview: View {
    let model: ReadModel
    let place: Place
    @State private var image: CGImage?

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 6).fill(Palette.cardHigh)
            if let image { Image(decorative: image, scale: 1).resizable().scaledToFit() }
            else { Text("\(place.page + 1)").font(.display(26)).foregroundStyle(Palette.muted) }
        }
        .frame(width: 112, height: 168).clipShape(RoundedRectangle(cornerRadius: 6))
        .shadow(radius: 6).padding(.top, 10)
        .accessibilityHidden(true)
        .task(id: place) {
            image = await model.thumb(place, load: false)
            guard image == nil else { return }
            // From Drive, wait for the finger to rest: each preview downloads a page.
            try? await Task.sleep(for: .milliseconds(model.previewsAreFree(place.release) ? 40 : 350))
            guard !Task.isCancelled else { return }
            image = await model.thumb(place, load: true)
        }
    }
}

/// Every page of the open file. Drive pages not here yet stay numbers until asked for.
private struct PageGrid: View {
    let model: ReadModel
    let page: Rendered
    let pick: (Place) -> Void
    @State private var asked = false

    var body: some View {
        let release = page.place.release
        let free = model.previewsAreFree(release)
        NavigationStack {
            ScrollViewReader { scroll in
                ScrollView {
                    if !free {
                        Text("Previews of pages you have not read download them from Drive.")
                            .font(.inter(12)).foregroundStyle(Palette.muted)
                    }
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 88), spacing: 8)], spacing: 8) {
                        ForEach(0..<Int(page.frame.count), id: \.self) { i in
                            let place = Place(release: release, page: UInt32(i))
                            Button { pick(place) } label: {
                                PageThumb(model: model, place: place, load: free || asked,
                                          current: place == page.place || place == page.partner,
                                          marked: model.marks.contains { $0.place == place })
                            }
                            .buttonStyle(.plain).accessibilityLabel("Page \(i + 1)").id(i)
                        }
                    }.padding(16)
                }
                .onAppear { scroll.scrollTo(Int(page.frame.index), anchor: .center) }
            }
            .navigationTitle(page.frame.releaseLabel).navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if !free, !asked { ToolbarItem(placement: .primaryAction) { Button("Load previews") { asked = true } } }
            }
        }
    }
}

private struct PageThumb: View {
    let model: ReadModel
    let place: Place
    let load: Bool
    let current: Bool
    let marked: Bool
    @State private var image: CGImage?

    var body: some View {
        Color.clear.aspectRatio(2.0 / 3.0, contentMode: .fit)
            .background(Palette.cardHigh)
            .overlay {
                if let image { Image(decorative: image, scale: 1).resizable().scaledToFit() }
                else { Text("\(place.page + 1)").font(.inter(16, semibold: true)).foregroundStyle(Palette.muted) }
            }
            .overlay(alignment: .bottom) {
                if image != nil {
                    Text("\(place.page + 1)").font(.inter(11, semibold: true)).foregroundStyle(.white)
                        .padding(.horizontal, 8).padding(.vertical, 2)
                        .background(.black.opacity(0.6), in: Capsule()).padding(4)
                }
            }
            .overlay(alignment: .topTrailing) { if marked { Ribbon(height: 22).padding(.trailing, 8) } }
            .clipShape(RoundedRectangle(cornerRadius: 6))
            .overlay { if current { RoundedRectangle(cornerRadius: 6).stroke(Palette.copper, lineWidth: 2) } }
            .task(id: load) { image = await model.thumb(place, load: load) }
    }
}

/// A PDF in Drive opens from a complete copy: say so, and how large it is.
private struct PdfGate: View {
    let model: ReadModel
    let gate: Gate

    var body: some View {
        let release = gate.place.release
        let row = model.download(release)
        let waiting = row?.state == "queued" || row?.state == "running"
        let volumes = model.book?.volumes ?? []
        VStack(spacing: 12) {
            Text(volumes.indices.contains(Int(release)) ? volumes[Int(release)].label : "PDF")
                .font(.display(22, relativeTo: .title2)).multilineTextAlignment(.center)
            Text(message(row)).font(.inter(14)).foregroundStyle(Palette.muted).multilineTextAlignment(.center)
            if waiting, let row {
                ProgressView(value: row.size > 0 ? Double(row.done) / Double(row.size) : 0).tint(Palette.copper)
                if model.wifiOnly && row.state == "queued" {
                    Button("Use mobile data") { model.setWifiOnly(false) }.buttonStyle(.tonalPill)
                }
            } else if let id = model.opened?.remoteId {
                Button("Download and open") { model.save(id, [release]) }.buttonStyle(.pill)
            }
            Button("Not now") { if model.page == nil { model.closeReader() } else { model.gate = nil } }
                .font(.inter(14))
        }
        .padding(24).frame(maxWidth: 380)
        .background(Palette.cardHigh, in: RoundedRectangle(cornerRadius: 16))
        .padding(24)
    }

    private func message(_ row: DownloadRow?) -> String {
        switch row?.state {
        case "failed": row?.error ?? ""
        case "running": "\(sizeLabel(row?.done ?? 0)) of \(sizeLabel(row?.size ?? 0))"
        case "queued": model.wifiOnly ? "Waiting for Wi-Fi" : "Waiting"
        default: "A PDF is downloaded once, then opens from this device."
        }
    }
}
