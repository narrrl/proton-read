import SwiftUI
import UIKit

/// The suite's colours, as Proton Stream and the Android client resolve them.
/// Violet marks actions. Copper marks reading state only: the ribbon on a
/// current cover, a saved page, the current chapter.
enum Palette {
    private static func dynamic(_ dark: UInt32, _ light: UInt32) -> Color {
        Color(UIColor { $0.userInterfaceStyle == .light ? UIColor(hex: light) : UIColor(hex: dark) })
    }
    static let page = dynamic(0x100E17, 0xFAF9FC)
    static let surface = dynamic(0x17141F, 0xFFFFFF)
    static let card = dynamic(0x1E1A29, 0xF3F0F9)
    static let cardHigh = dynamic(0x2E283D, 0xE9E4F3)
    static let border = dynamic(0x2E283D, 0xDDD7EA)
    static let ink = dynamic(0xF4F2FA, 0x1B1340)
    static let muted = dynamic(0xAAA4BD, 0x5F5873)
    static let accent = Color(UIColor(hex: 0x6D4AFF))
    static let accentInk = dynamic(0xA395FF, 0x5636DB)
    static let accentDim = dynamic(0x412C9B, 0xE4DCFF)
    static let copper = dynamic(0xD69B77, 0xA35F37)
    static let danger = dynamic(0xE5858B, 0xB4233C)
}

extension UIColor {
    convenience init(hex: UInt32) {
        self.init(red: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
                  blue: CGFloat(hex & 0xFF) / 255, alpha: 1)
    }
}

/// Inter, scaled with Dynamic Type. Display Bold for the large title lines.
extension Font {
    static func inter(_ size: CGFloat, semibold: Bool = false, relativeTo style: Font.TextStyle = .body) -> Font {
        .custom(semibold ? "Inter-SemiBold" : "Inter-Regular", size: size, relativeTo: style)
    }
    static func display(_ size: CGFloat, relativeTo style: Font.TextStyle = .largeTitle) -> Font {
        .custom("InterDisplay-Bold", size: size, relativeTo: style)
    }
}

enum ThemeMode: String, CaseIterable, Identifiable {
    case system, dark, light
    var id: String { rawValue }
    var label: String { rawValue.capitalized }
    var scheme: ColorScheme? {
        switch self {
        case .system: nil
        case .dark: .dark
        case .light: .light
        }
    }
}

/// The colour behind a page, independent of the app theme.
enum Paper: String, CaseIterable, Identifiable {
    case black, charcoal, warm, white
    var id: String { rawValue }
    var label: String { self == .warm ? "Warm paper" : rawValue.capitalized }
    var color: Color {
        switch self {
        case .black: .black
        case .charcoal: Color(UIColor(hex: 0x1C1A22))
        case .warm: Color(UIColor(hex: 0xF4ECD8))
        case .white: .white
        }
    }
    var dark: Bool { self == .black || self == .charcoal }
}

/// How a page turn looks. Reduce Motion also means none.
enum TurnStyle: String, CaseIterable, Identifiable {
    case slide, none
    var id: String { rawValue }
    var label: String { self == .slide ? "Slide" : "None" }
}

enum Spread: String, CaseIterable, Identifiable {
    case auto, single, double
    var id: String { rawValue }
    var label: String { rawValue.capitalized }
}

/// Pill buttons, filled in violet, as across the suite.
struct PillButtonStyle: ButtonStyle {
    var prominent = true
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.inter(15, semibold: true, relativeTo: .headline))
            .padding(.horizontal, 20).frame(minHeight: 48)
            .foregroundStyle(prominent ? Color.white : Palette.ink)
            .background(prominent ? Palette.accent : Palette.accentDim, in: Capsule())
            .opacity(enabled ? (configuration.isPressed ? 0.8 : 1) : 0.45)
    }
}

extension ButtonStyle where Self == PillButtonStyle {
    static var pill: PillButtonStyle { PillButtonStyle() }
    static var tonalPill: PillButtonStyle { PillButtonStyle(prominent: false) }
}
