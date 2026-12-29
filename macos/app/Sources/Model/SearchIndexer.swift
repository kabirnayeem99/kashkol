import Observation
import PDFKit

/// Gives the text of the books to the search index, one book at a time in the background
@MainActor @Observable
final class SearchIndexer {
    private(set) var progress: (done: Int, total: Int)?
    /// The index may have changed
    @ObservationIgnored var changed: (() -> Void)?
    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var flag = StopFlag()
    @ObservationIgnored private var isAsked = false

    nonisolated private static let queue = DispatchQueue(label: "org.kashkol.index", qos: .utility, autoreleaseFrequency: .workItem)
    /// The book in hand and how often it was started. One that takes the app down is given up.
    nonisolated private static let marker = "indexing"

    /// Reads what is new. Call it whenever files may have changed.
    func update(_ core: LibraryCore) {
        isAsked = true
        guard task == nil else { return }
        let flag = flag
        task = Task { [weak self] in
            while let self, !flag.isSet, isAsked {
                isAsked = false
                await readAll(core, flag)
            }
            guard !flag.isSet else { return }
            self?.task = nil
            self?.progress = nil
        }
    }

    func stop() {
        guard task != nil else { return }
        flag.set()
        flag = StopFlag()
        (task, progress, isAsked) = (nil, nil, false)
        UserDefaults.standard.removeObject(forKey: Self.marker)
    }

    /// For quitting: lets what is being written come to an end
    func wait(seconds: Double) {
        let done = DispatchSemaphore(value: 0)
        Self.queue.async(qos: .userInteractive, flags: .enforceQoS) { done.signal() }
        _ = done.wait(timeout: .now() + seconds)
    }

    private func readAll(_ core: LibraryCore, _ flag: StopFlag) async {
        guard let unindexed = try? await Self.inBackground({ try core.booksToIndex() }), !flag.isSet else { return }
        for (number, toIndex) in unindexed.enumerated() {
            progress = (number, unindexed.count)
            await Self.read(toIndex, core, flag)
            guard !flag.isSet else { return }
            // Reading PDFs leaves much memory behind that is free but not given back
            if number % 20 == 19 || number == unindexed.count - 1 { Self.queue.async { malloc_zone_pressure_relief(nil, 0) } }
        }
        progress = nil
        changed?()
    }

    /// A book that cannot be read is left for another time and never stops the others
    nonisolated private static func read(_ toIndex: BookToIndex, _ core: LibraryCore, _ flag: StopFlag) async {
        let defaults = UserDefaults.standard
        let last = defaults.stringArray(forKey: marker) ?? []
        let tries = last.first == toIndex.sha256 ? Int(last.last ?? "") ?? 0 : 0
        let format = tries < 2 ? toIndex.format : ""
        defaults.set([toIndex.sha256, String(tries + 1)], forKey: marker)
        switch format {
        case "epub", "kepub":
            try? await inBackground { try core.indexEpub(sha256: toIndex.sha256, path: toIndex.path) }
        case "pdf":
            try? await inBackground {
                guard let sections = pdfText(toIndex.path, flag) else { return }
                try core.indexText(sha256: toIndex.sha256, sections: sections)
            }
        case "fb2", "mobi":
            guard let sections = await engineText(toIndex.path, flag) else { break }
            try? await inBackground { try core.indexText(sha256: toIndex.sha256, sections: sections) }
        default:
            try? await inBackground { try core.indexText(sha256: toIndex.sha256, sections: []) }
        }
        if !flag.isSet { defaults.removeObject(forKey: marker) }
    }

    /// Nil if it was stopped or the file is not there, empty if there is no text to be had
    nonisolated private static func pdfText(_ path: String, _ flag: StopFlag) -> [TextSection]? {
        guard FileManager.default.isReadableFile(atPath: path) else { return nil }
        guard let document = PDFDocument(url: URL(fileURLWithPath: path)), !document.isLocked else { return [] }
        var sections: [TextSection] = []
        for index in 0..<document.pageCount {
            guard !flag.isSet else { return nil }
            autoreleasepool {
                if let text = document.page(at: index)?.string, !text.isEmpty {
                    sections.append(TextSection(chapter: "", page: UInt32(index + 1), text: text))
                }
            }
        }
        return sections
    }

    /// CREngine has one queue, which open books use too, so the work goes there in small pieces
    nonisolated private static func engineText(_ path: String, _ flag: StopFlag) async -> [TextSection]? {
        guard FileManager.default.isReadableFile(atPath: path) else { return nil }
        let appearance = EpubAppearance(
            font: EpubScript.latin.fonts[0], fallbackFonts: EpubScript.latin.fallbackFonts,
            width: 1200, height: 1600, marginX: 0, marginY: 0, fontSize: 24, lineSpacing: 100,
            twoColumns: false, scale: 1, bookFonts: false, paper: 0xFFFFFF, ink: 0
        )
        let opened = try? await EpubEngine.run { () -> (EpubDocument, Int, [EpubChapter]) in
            EpubEngine.setUp()
            let document = try EpubDocument.open(path: path, appearance: appearance, language: "en", domVersion: nil)
            return (document, Int(document.pageCount()), document.contents())
        }
        guard let (document, count, contents) = opened else { return [] }
        defer { EpubEngine.close(document) }
        var sections: [TextSection] = []
        for start in stride(from: 0, to: count, by: 10) {
            guard !flag.isSet else { return nil }
            let pages = start..<min(start + 10, count)
            guard let texts = try? await EpubEngine.run({ pages.map { document.pageText(page: UInt32($0)) } }) else { return nil }
            for (page, text) in zip(pages, texts) {
                let chapter = contents.last { $0.page <= page }?.title ?? ""
                if sections.last?.chapter == chapter {
                    sections[sections.count - 1].text += "\n" + text
                } else {
                    sections.append(TextSection(chapter: chapter, page: nil, text: text))
                }
            }
        }
        return sections
    }

    nonisolated private static func inBackground<T>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            queue.async { continuation.resume(with: Result(catching: work)) }
        }
    }
}

private final class StopFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var stopped = false

    var isSet: Bool { lock.withLock { stopped } }
    func set() { lock.withLock { stopped = true } }
}
