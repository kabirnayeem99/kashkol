import Foundation

enum EpubEngine {
    private static let queue = DispatchQueue(label: "org.kashkol.epub", qos: .userInitiated)

    static func run<T>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            queue.async { continuation.resume(with: Result(catching: work)) }
        }
    }

    static func close(_ document: EpubDocument) { queue.async { withExtendedLifetime(document) {} } }

    static func setUp() { _ = ready }

    private static let ready: Void = {
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
            .appending(path: Bundle.main.bundleIdentifier ?? "org.kashkol.Kashkol").appending(path: "Books")
        let patterns = Bundle.main.resourceURL?.appending(path: "hyph").path ?? ""
        setUpEpubReader(cacheFolder: caches.path, hyphenationFolder: patterns, fonts: systemFonts + ownFonts)
    }()

    private static let systemFonts: [String] = {
        let folder = "/System/Library/Fonts/"
        let more = folder + "Supplemental/"
        let files = ["NotoNastaliq.ttc", "DecoTypeNastaleeqUrdu.ttc", "GeezaPro.ttc", "KohinoorBangla.ttc", "Kohinoor.ttc",
                     "Palatino.ttc", "NewYork.ttf", "NewYorkItalic.ttf", "HelveticaNeue.ttc", "Avenir Next.ttc", "Menlo.ttc",
                     "Apple Symbols.ttf", "Hiragino Sans GB.ttc", "ArialHB.ttc"].map { folder + $0 }
            + ["Iowan Old Style.ttc", "Charter.ttc", "Baskerville.ttc", "Seravek.ttc", "Bangla MN.ttc", "Bangla Sangam MN.ttc",
               "Damascus.ttc", "DecoTypeNaskh.ttc", "Georgia.ttf", "Georgia Bold.ttf", "Georgia Italic.ttf", "Georgia Bold Italic.ttf",
               "Times New Roman.ttf", "Times New Roman Bold.ttf", "Times New Roman Italic.ttf", "Times New Roman Bold Italic.ttf"].map { more + $0 }
        return files.filter(FileManager.default.fileExists)
    }()

    private static let ownFonts: [String] = {
        let folders = [FileManager.default.homeDirectoryForCurrentUser.appending(path: "Library/Fonts"), URL(fileURLWithPath: "/Library/Fonts")]
        let files = folders.flatMap { (try? FileManager.default.contentsOfDirectory(at: $0, includingPropertiesForKeys: nil)) ?? [] }
        return Array(files.filter { ["ttf", "otf", "ttc"].contains($0.pathExtension.lowercased()) }.map(\.path).sorted().prefix(400))
    }()
}

enum EpubScript: String, CaseIterable {
    case latin, bengali, urdu, arabic, hebrew, devanagari

    init(languages: [String], title: String) {
        let code = languages.first.flatMap { Locale.Language(identifier: $0).languageCode?.identifier(.alpha2) }
        switch code {
        case "ur": self = .urdu
        case "ar", "fa", "ps", "sd", "ug", "ckb": self = .arabic
        case "he", "yi": self = .hebrew
        case "bn", "as": self = .bengali
        case "hi", "mr", "ne", "sa": self = .devanagari
        case .some: self = .latin
        case nil: self = Self.of(title)
        }
    }

    private static func of(_ title: String) -> EpubScript {
        for scalar in title.unicodeScalars where scalar.properties.isAlphabetic {
            switch scalar.value {
            case 0x0980...0x09FF: return .bengali
            case 0x0900...0x097F: return .devanagari
            case 0x0590...0x05FF: return .hebrew
            case 0x0600...0x06FF: return title.contains(where: { "ٹڈڑںےھہ".contains($0) }) ? .urdu : .arabic
            default: return .latin
            }
        }
        return .latin
    }

    var isRightToLeft: Bool { self == .urdu || self == .arabic || self == .hebrew }

    var fonts: [String] {
        switch self {
        case .latin: ["Iowan Old Style", "Charter", "Georgia", "Palatino", "Baskerville", "New York", "Times New Roman", "Seravek", "Avenir Next", "Helvetica Neue"]
        case .bengali: ["Kohinoor Bangla", "Bangla MN", "Bangla Sangam MN"]
        case .urdu: ["Noto Nastaliq Urdu", "DecoType Nastaleeq Urdu", "Geeza Pro", "Damascus"]
        case .arabic: ["Geeza Pro", "Damascus", "DecoType Naskh", "Noto Nastaliq Urdu"]
        case .hebrew: ["Arial Hebrew", "Times New Roman"]
        case .devanagari: ["Kohinoor Devanagari"]
        }
    }

    var fallbackFonts: [String] {
        let arabic = self == .urdu ? ["Noto Nastaliq Urdu", "Geeza Pro"] : ["Geeza Pro", "Noto Nastaliq Urdu"]
        return [fonts[0]] + (["Iowan Old Style"] + arabic + ["Kohinoor Bangla", "Kohinoor Devanagari", "Arial Hebrew", "Helvetica Neue", "Hiragino Sans GB", "Apple Symbols"])
            .filter { $0 != fonts[0] }
    }

    var spacing: Double { self == .urdu ? 0.77 : 1 }

    static let ofAllFonts = Set(allCases.flatMap(\.fonts) + ["Menlo", "Apple Symbols", "Hiragino Sans GB"])
}

extension Preferences {
    static func readerFont(_ script: EpubScript) -> String? {
        UserDefaults.standard.string(forKey: "readerFont.\(script.rawValue)")
    }

    static func setReaderFont(_ font: String?, _ script: EpubScript) {
        UserDefaults.standard.set(font, forKey: "readerFont.\(script.rawValue)")
    }
}
