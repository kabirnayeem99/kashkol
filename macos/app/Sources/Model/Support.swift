import AppKit
import ImageIO

enum Preferences {
    private static var store: UserDefaults { .standard }

    static var libraryPath: String? {
        get { DebugLibrary.isDebug ? nil : store.string(forKey: "libraryPath") }
        set { if !DebugLibrary.isDebug { store.set(newValue, forKey: "libraryPath") } }
    }

    static var wirelessOn: Bool {
        get { store.bool(forKey: "wirelessOn") }
        set { store.set(newValue, forKey: "wirelessOn") }
    }

    static var sshOn: Bool {
        get { store.bool(forKey: "sshOn") }
        set { store.set(newValue, forKey: "sshOn") }
    }

    static var webOn: Bool {
        get { store.bool(forKey: "webOn") }
        set { store.set(newValue, forKey: "webOn") }
    }

    static var sort: SortBy {
        get { store.string(forKey: "sort").flatMap(SortBy.init(savedWord:)) ?? .title }
        set { if !isTest { store.set(newValue.savedWord, forKey: "sort") } }
    }

    static var descending: Bool {
        get { store.bool(forKey: "descending") }
        set { if !isTest { store.set(newValue, forKey: "descending") } }
    }

    static let isTest = ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil

    static var webPort: UInt16? { UInt16(store.string(forKey: "webPort") ?? "") }
    static var webUser: String { store.string(forKey: "webUser").flatMap { $0.isEmpty ? nil : $0 } ?? "kashkol" }
    static var webPassword: String { store.string(forKey: "webPassword") ?? "" }

    /// On until switched off
    static var writeIntoEpubs: Bool { store.object(forKey: "writeIntoEpubs") as? Bool ?? true }

    static var wirelessPort: UInt16? { UInt16(store.string(forKey: "devicePort") ?? "") }
    static var wirelessPassword: String { store.string(forKey: "devicePassword") ?? "" }
    static var k2pdfoptPath: String { store.string(forKey: "k2pdfoptPath") ?? "" }

    static var cleanUpChoices: Set<String> {
        get { store.stringArray(forKey: "modifyActions").map(Set.init) ?? Set(cleanUpActionList.map(\.key)) }
        set { store.set(newValue.sorted(), forKey: "modifyActions") }
    }

    static let cleanUpActionList = allCleanUpActions()
}

/// Debug builds open no other library than the one in KASHKOL_LIBRARY, whatever is asked of
/// them, and never remember one. A newer version of the app changes the database of a library
/// so that the installed app can no longer open it.
enum DebugLibrary {
    #if DEBUG
    static let isDebug = true
    #else
    static let isDebug = false
    #endif

    static var path: String? { getenv("KASHKOL_LIBRARY").map { String(cString: $0) }.flatMap { $0.isEmpty ? nil : $0 } }

    static func mayOpen(_ url: URL) -> Bool {
        guard isDebug else { return true }
        guard let path else { return false }
        func real(_ url: URL) -> String { url.standardizedFileURL.resolvingSymlinksInPath().path }
        return real(url) == real(URL(fileURLWithPath: path))
    }
}

private func allCleanUpActions() -> [CleanUpAction] { cleanUpActions() }

final class FolderWatcher {
    private let source: DispatchSourceFileSystemObject
    private var pending: DispatchWorkItem?

    init?(_ url: URL, changed: @escaping () -> Void) {
        let descriptor = Darwin.open(url.path, O_EVTONLY)
        guard descriptor >= 0 else { return nil }
        source = DispatchSource.makeFileSystemObjectSource(fileDescriptor: descriptor, eventMask: .write, queue: .main)
        source.setEventHandler { [weak self] in
            self?.pending?.cancel()
            let item = DispatchWorkItem(block: changed)
            self?.pending = item
            DispatchQueue.main.asyncAfter(deadline: .now() + 2, execute: item)
        }
        source.setCancelHandler { close(descriptor) }
        source.resume()
    }

    deinit {
        pending?.cancel()
        source.cancel()
    }
}

actor Covers {
    static let shared = Covers()
    private let cache = NSCache<NSString, NSImage>()

    init() { cache.countLimit = 1500 }

    func image(_ path: String, version: Int64, pixels: Int) -> NSImage? {
        let key = "\(path)|\(version)|\(pixels)" as NSString
        if let image = cache.object(forKey: key) { return image }
        guard let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil) else { return nil }
        return keep(source, as: key, pixels: pixels)
    }

    /// The cover in the file of a book that is in no library
    func image(inside file: URL, pixels: Int) -> NSImage? {
        let key = "\(file.path)|inside|\(pixels)" as NSString
        if let image = cache.object(forKey: key) { return image }
        guard let cover = coverInFile(path: file.path), let source = CGImageSourceCreateWithData(cover as CFData, nil) else { return nil }
        return keep(source, as: key, pixels: pixels)
    }

    private func keep(_ source: CGImageSource, as key: NSString, pixels: Int) -> NSImage? {
        let options = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: pixels,
        ] as CFDictionary
        guard let thumbnail = CGImageSourceCreateThumbnailAtIndex(source, 0, options) else { return nil }
        let image = NSImage(cgImage: thumbnail, size: .zero)
        cache.setObject(image, forKey: key)
        return image
    }
}

extension Book {
    var authorText: String { authors.isEmpty ? "Unknown" : authors.joined(separator: ", ") }

    var seriesText: String? {
        series.map { name in seriesIndex.map { "\(name) \(seriesNumberText(number: $0))" } ?? name }
    }

    var isMissing: Bool { !files.isEmpty && files.allSatisfy(\.missing) }
    var hasOriginals: Bool { files.contains(where: \.hasOriginal) }
    var formats: String { files.map { $0.format.uppercased() }.joined(separator: " ") }

    /// The one the reader takes, else one for another app
    var fileToRead: BookFile? {
        let best = bestBookFile(files: files, accepted: Array(readerFormats))
        return files.first { $0.id == best } ?? files.first { !$0.missing }
    }

    func has(_ format: String) -> Bool { files.contains { $0.format == format && !$0.missing } }
}

extension ReadingStatus {
    static let all: [ReadingStatus] = [.unread, .reading, .finished, .setAside]

    var title: String {
        switch self {
        case .unread: "Unread"
        case .reading: "Reading"
        case .finished: "Finished"
        case .setAside: "On hold"
        }
    }

    var symbol: String {
        switch self {
        case .unread: "book.closed"
        case .reading: "book"
        case .finished: "checkmark.circle"
        case .setAside: "pause.circle"
        }
    }
}

extension String {
    var listItems: [String] {
        split(whereSeparator: { ",،;؛".contains($0) }).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }
}

extension SortBy {
    /// `saved` is what the settings hold: it stays when the shown `name` changes
    static let all: [(field: SortBy, name: String, saved: String)] = [
        (.title, "Title", "Title"), (.author, "Author", "Author"), (.series, "Series", "Series"),
        (.added, "Date Added", "Date Added"), (.pubdate, "Published", "Published"), (.rating, "Rating", "Rating"),
        (.lastRead, "Last Read", "Last Read"), (.progress, "Read so far", "Progress"), (.pages, "Pages", "Pages"),
    ]

    var savedWord: String? { Self.all.first { $0.field == self }?.saved }

    init?(savedWord: String) {
        guard let found = Self.all.first(where: { $0.saved == savedWord }) else { return nil }
        self = found.field
    }
}

func amount(_ n: some BinaryInteger) -> String { n == 1 ? "1 book" : "\(n) books" }

func localAddress() -> String? {
    var first: UnsafeMutablePointer<ifaddrs>?
    guard getifaddrs(&first) == 0 else { return nil }
    defer { freeifaddrs(first) }
    var found: [String: String] = [:]
    for item in sequence(first: first, next: { $0?.pointee.ifa_next }) {
        guard let interface = item?.pointee, let address = interface.ifa_addr, address.pointee.sa_family == UInt8(AF_INET) else { continue }
        var text = [CChar](repeating: 0, count: Int(NI_MAXHOST))
        if getnameinfo(address, socklen_t(address.pointee.sa_len), &text, socklen_t(text.count), nil, 0, NI_NUMERICHOST) == 0 {
            found[String(cString: interface.ifa_name)] = String(cString: text)
        }
    }
    return found.filter { $0.key.hasPrefix("en") }.min { $0.key < $1.key }?.value
}
