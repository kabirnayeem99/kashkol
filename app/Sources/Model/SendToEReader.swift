import AppKit

private final class StopFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var stopped = false
    var isSet: Bool { lock.withLock { stopped } }
    func set() { lock.withLock { stopped = true } }
}

extension EReader {
    func file(of book: Book) -> BookFile? {
        for format in kind.formats(koreader: hasKOReader) {
            if let file = book.files.first(where: { $0.format == format && !$0.missing }) { return file }
        }
        return nil
    }

    /// Blocks while the book is copied
    func put(_ book: Book, cancelled: () -> Bool = { false }, progress: (Double) -> Void = { _ in }) throws -> AppModel.Outcome? {
        guard let file = file(of: book) else {
            throw EReaderCopy.Failure("It has no file that \(name) can open.")
        }
        let source = URL(fileURLWithPath: file.path)
        // Kobo knows its own kind of EPUB by the double ending
        let stem = (file.name as NSString).deletingPathExtension
        let ext = file.format == "kepub" ? "kepub.epub" : file.format
        let result = try EReaderCopy.copy(
            source, into: booksFolder, stem: stem, ext: ext, root: root, device: device, cancelled: cancelled, progress: progress)
        var lines: [String] = []
        switch result {
        case .copied: break
        case .alreadyThere: lines.append("Already there")
        case .renamed(let name): lines.append("A different file had its name, so it was saved as “\(name)”")
        }
        if kind == .kindle, !hasKOReader, file.format == "epub" {
            lines.append("The Kindle’s own reader cannot open EPUB. Send it with Send by Email instead.")
            return .init(lines: lines, symbol: "exclamationmark.triangle")
        }
        if lines.isEmpty { return nil }
        if case .alreadyThere = result { return .init(lines: lines, symbol: "equal.circle") }
        return .init(lines: lines, symbol: "info.circle")
    }
}

extension AppModel {
    func send(_ ids: [Int64], to reader: EReader) {
        send(books.filter { ids.contains($0.id) }, to: reader)
    }

    /// Takes the books themselves, as those of a reader window need not be among those listed
    func send(_ chosen: [Book], to reader: EReader) {
        guard !chosen.isEmpty else { return }
        let stop = StopFlag()
        let isFree = job == nil
        let count = Double(chosen.count)
        let voyage = Voyage(title: "Sending to \(reader.name)", total: chosen.count, canStop: true)
        let tell = { @Sendable (news: @escaping @MainActor () -> Void) in
            DispatchQueue.main.async { MainActor.assumeIsolated(news) }
        }
        run("Sending to \(reader.name)", chosen, title: \.title, reportAlways: false) { [weak self] _, book in
            var shown = 0.0
            let progress = { (part: Double) in
                guard part - shown >= 0.01 || part >= 1 else { return }
                shown = part
                tell {
                    voyage.copied(part)
                    if let job = self?.job { job.fraction = (Double(job.done) + part) / count }
                }
            }
            defer { Task { @MainActor in await self?.ereaders.refresh(reader) } }
            tell { voyage.begin(book.title, cover: book.cover) }
            do {
                let outcome = try reader.put(book, cancelled: { stop.isSet }, progress: progress)
                tell { voyage.land() }
                return outcome
            } catch is CancellationError {
                throw KashkolError.Cancelled
            } catch {
                tell { voyage.fail() }
                throw error
            }
        }
        if isFree {
            job?.onCancel = { stop.set() }
            job?.voyage = voyage
        }
    }

    func chooseEReader() {
        choose(files: false, message: "Choose your e-reader’s disk.") { [weak self] urls in
            guard let self, let url = urls.first else { return }
            Task {
                if await self.ereaders.choose(url) { return }
                self.alert = Alert(title: "This is not an e-reader", message: "Choose a disk that is plugged into this Mac, not a folder on the Mac, a network disk, a disk image or a backup disk.")
            }
        }
    }

    func eject(_ reader: EReader) {
        Task {
            do {
                try await ereaders.eject(reader)
                if filter == .ereader(reader.root) { filter = .all }
            } catch {
                show(error, "\(reader.name) could not be ejected")
            }
        }
    }
}
