import SwiftUI

/// A cover loaded through the model's cache, fitted intact into a 2:3 slot, bottom aligned.
struct CoverView: View {
    let model: ReadModel
    let title: Title
    var ribbon: Bool? = nil
    @State private var image: CGImage?

    var body: some View {
        CoverArt(name: title.name, image: image, ribbon: ribbon ?? title.started)
            .task(id: "\(title.key)/\(model.revision)") { image = await model.cover(title) }
    }
}

struct CoverArt: View {
    let name: String
    let image: CGImage?
    var ribbon = false

    var body: some View {
        Color.clear.aspectRatio(2.0 / 3.0, contentMode: .fit)
            .overlay(alignment: .bottom) {
                if let image {
                    Image(decorative: image, scale: 1).resizable().scaledToFit()
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                } else {
                    Spine(name: name)
                }
            }
            .overlay(alignment: .topTrailing) { if ribbon { Ribbon().padding(.trailing, 12) } }
            .accessibilityHidden(true)
    }
}

/// A typographic cloth binding for a title without artwork.
private struct Spine: View {
    let name: String
    var body: some View {
        let cloths = [Palette.accentDim, Palette.cardHigh, Palette.card, Palette.border]
        // Stable across launches, unlike hashValue.
        let cloth = cloths[name.unicodeScalars.reduce(0) { ($0 + Int($1.value)) % 997 } % cloths.count]
        ZStack(alignment: .leading) {
            cloth
            Color.black.opacity(0.18).frame(width: 10)
            VStack(alignment: .leading) {
                Text(name).font(.display(20, relativeTo: .title3)).foregroundStyle(Palette.ink).lineLimit(4)
                Spacer()
                Palette.copper.frame(width: 28, height: 2)
            }.padding(.leading, 20).padding([.trailing, .vertical], 14)
        }
        .clipShape(RoundedRectangle(cornerRadius: 6))
    }
}

/// The copper ribbon tucked into the current cover.
struct Ribbon: View {
    var height: CGFloat = 34
    var body: some View {
        UnevenRoundedRectangle(bottomLeadingRadius: 2, bottomTrailingRadius: 2)
            .fill(Palette.copper).frame(width: 14, height: height)
    }
}

struct ProgressLine: View {
    let percent: Int
    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(Palette.cardHigh)
                Capsule().fill(Palette.copper).frame(width: g.size.width * CGFloat(percent) / 100)
            }
        }
        .frame(height: 3)
        .accessibilityElement()
        .accessibilityLabel("\(percent) percent read")
    }
}

struct SectionHeading: View {
    let text: String
    var body: some View {
        Text(text).font(.inter(17, semibold: true, relativeTo: .headline))
            .frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
    }
}

/// A cover with two caption lines. Tap opens details; the context menu holds the rest.
struct Tile: View {
    let model: ReadModel
    let title: Title
    var namespace: Namespace.ID

    var body: some View {
        Button { model.open(title) } label: {
            VStack(alignment: .leading, spacing: 4) {
                CoverView(model: model, title: title).zoomSource(id: title.key, in: namespace)
                if title.reading { ProgressLine(percent: title.percent).padding(.top, 4) }
                Text(title.name).font(.inter(15, semibold: true, relativeTo: .subheadline)).lineLimit(2)
                    .padding(.top, 4)
                HStack(spacing: 4) {
                    if !title.local, title.saved > 0 {
                        Image(systemName: "arrow.down.circle.fill").imageScale(.small).accessibilityLabel("Saved offline")
                    }
                    Text(title.caption).lineLimit(1)
                }
                .font(.inter(12, relativeTo: .caption)).foregroundStyle(Palette.muted)
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title.name)
        .contextMenu { TitleMenu(model: model, title: title) }
    }
}

struct TitleMenu: View {
    let model: ReadModel
    let title: Title
    var body: some View {
        Button { model.open(title, resume: true) } label: {
            Label(title.started ? "Resume" : "Start reading", systemImage: "book")
        }
        Button { model.open(title) } label: { Label("Details", systemImage: "info.circle") }
        if !title.finished {
            Button { model.markSeries(title, read: true) } label: { Label("Mark as read", systemImage: "checkmark.circle") }
        }
        if title.finished || title.started {
            // Named for what it also does: there is no question afterwards.
            Button { model.markSeries(title, read: false) } label: {
                Label("Mark as unread and forget place", systemImage: "arrow.uturn.backward.circle")
            }
        }
    }
}

/// Placeholder tiles while the shelf loads.
struct SkeletonGrid: View {
    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 112), spacing: 12, alignment: .top)], spacing: 18) {
            ForEach(0..<6, id: \.self) { _ in
                VStack(alignment: .leading, spacing: 8) {
                    RoundedRectangle(cornerRadius: 6).aspectRatio(2.0 / 3.0, contentMode: .fit)
                    RoundedRectangle(cornerRadius: 4).frame(height: 12)
                    RoundedRectangle(cornerRadius: 4).frame(width: 64, height: 10)
                }
                .foregroundStyle(Palette.card)
            }
        }
        .padding(.top, 8)
        .accessibilityElement(children: .ignore).accessibilityLabel("Loading")
    }
}

extension View {
    /// The zoom transition from a cover into its details on iOS 18; nothing earlier.
    @ViewBuilder func zoomSource(id: String, in namespace: Namespace.ID) -> some View {
        if #available(iOS 18.0, *) { matchedTransitionSource(id: id, in: namespace) } else { self }
    }
    @ViewBuilder func zoomDestination(id: String, in namespace: Namespace.ID) -> some View {
        if #available(iOS 18.0, *) { navigationTransition(.zoom(sourceID: id, in: namespace)) } else { self }
    }
}
