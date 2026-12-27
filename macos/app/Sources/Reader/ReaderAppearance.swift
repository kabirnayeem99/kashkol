import AppKit
import Observation

struct ReaderAppearance: Codable, Equatable {
    var paper = PaperChoice.automatic

    var fit = PageFit.width
    var zoom = 1.0
    var continuous = true
    var twoPages = false

    var font: String?
    /// In points
    var fontSize = 19.0
    /// Left and right, in points
    var margins = 48.0
    var lineSpacing = 1.3
    var columns = 0

    var pageTurn = PageTurn.curl
}

enum AppearanceOption: Hashable {
    case zoom, continuous, twoPages
    case font, fontSize, margins, lineSpacing, columns
    case pageTurn
}

enum PageFit: String, Codable { case width, page, zoom }

enum PaperChoice: String, Codable, CaseIterable {
    case automatic, light, sepia, dark

    var title: String {
        switch self {
        case .automatic: "Automatic"
        case .light: "Light"
        case .sepia: "Sepia"
        case .dark: "Dark"
        }
    }

    @MainActor var color: PaperColor {
        switch self {
        case .automatic: SystemAppearance.shared.isDark ? .dark : .light
        case .light: .light
        case .sepia: .sepia
        case .dark: .dark
        }
    }
}

enum PaperColor {
    case light, sepia, dark

    var background: NSColor {
        switch self {
        case .light: .white
        case .sepia: NSColor(srgbRed: 0.96, green: 0.925, blue: 0.85, alpha: 1)
        case .dark: NSColor(srgbRed: 0.11, green: 0.11, blue: 0.115, alpha: 1)
        }
    }

    var text: NSColor {
        switch self {
        case .light: .black
        case .sepia: NSColor(srgbRed: 0.24, green: 0.18, blue: 0.11, alpha: 1)
        case .dark: NSColor(srgbRed: 0.85, green: 0.85, blue: 0.84, alpha: 1)
        }
    }
}

@MainActor @Observable
final class SystemAppearance {
    static let shared = SystemAppearance()
    private(set) var isDark = false
    @ObservationIgnored private var watching: NSKeyValueObservation?

    private init() {
        isDark = Self.current
        watching = NSApp.observe(\.effectiveAppearance) { [weak self] _, _ in
            DispatchQueue.main.async { MainActor.assumeIsolated { self?.isDark = Self.current } }
        }
    }

    private static var current: Bool { NSApp.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua }
}

extension Preferences {
    static var readerAppearance: ReaderAppearance {
        get {
            guard let saved = UserDefaults.standard.dictionary(forKey: "readerAppearance"),
                  let usual = try? JSONSerialization.jsonObject(with: JSONEncoder().encode(ReaderAppearance())) as? [String: Any],
                  let data = try? JSONSerialization.data(withJSONObject: usual.merging(saved) { $1 }) else { return ReaderAppearance() }
            return (try? JSONDecoder().decode(ReaderAppearance.self, from: data)) ?? ReaderAppearance()
        }
        set {
            guard let data = try? JSONEncoder().encode(newValue) else { return }
            UserDefaults.standard.set(try? JSONSerialization.jsonObject(with: data), forKey: "readerAppearance")
        }
    }

    static var readerWindowSize: CGSize {
        get {
            let size = UserDefaults.standard.array(forKey: "readerWindowSize") as? [Double] ?? []
            return size.count == 2 ? CGSize(width: size[0], height: size[1]) : CGSize(width: 920, height: 1000)
        }
        set { UserDefaults.standard.set([newValue.width, newValue.height], forKey: "readerWindowSize") }
    }
}
