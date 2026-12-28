import AppKit
import Observation
import PDFKit

enum BrowseFilter: Hashable {
    case all, reading, finished, onHold, unread, duplicates
    case author(String), tag(String), series(String)
    case device, suggestions
    case ereader(URL)
}

struct Alert: Identifiable {
    let id = UUID()
    let title: String
    let message: String
    var reader: Int64?
}

struct Report: Identifiable {
    struct Item: Identifiable {
        let id = UUID()
        let title: String
        var lines: [String]
        var symbol = "checkmark.circle"
    }

    let id = UUID()
    let title: String
    let summary: String
    var items: [Item]
}

@MainActor @Observable
final class AppModel {
    private(set) var core: Kashkol?
    private(set) var folder: URL?
    /// Until these say otherwise, an empty window may only mean that it is too early to tell
    private(set) var isStarting = true
    private(set) var hasLoaded = false
    private(set) var books: [Book] = []
    private(set) var authors: [FacetCount] = []
    private(set) var tags: [FacetCount] = []
    private(set) var series: [FacetCount] = []
    private(set) var duplicateIDs: [Int64] = []
    private(set) var proposals: [Proposal] = []
    fileprivate(set) var device: DeviceState?
    private(set) var job: Job?
    /// What the boat in the bottom bar shows without a job: books going over Wi-Fi, and the
    /// last voyage while its boat lands or turns back
    var wireless: Voyage?
    var departed: Voyage?
    let ereaders = EReaders()
    let hardcover = HardcoverModel()
    /// Books whose reading progress or highlights came from a disk, by disk
    private(set) var takenOver: [URL: Int] = [:]
    /// The server for browsers: its port while it runs, and why it could not start
    var webPort: UInt16?
    var webError: String?

    var selection: Set<Int64> = []
    var filter: BrowseFilter = .all {
        didSet {
            guard filter != oldValue else { return }
            selection = []
            if searchScope == .inside { (query, searchScope) = ("", .library) }
        }
    }
    var query = "" {
        didSet {
            guard query != oldValue else { return }
            guard searchScope == .library else { return searchInside() }
            // These show no books that a search could find
            switch filter {
            case .device, .suggestions, .ereader: if !query.isEmpty { filter = .all }
            default: break
            }
            scheduleReload()
        }
    }
    /// Counts the wishes to have the keys go to the books, or to the search field
    private(set) var focusAsked = 1
    @ObservationIgnored var focusGiven = 0
    private(set) var searchAsked = 0
    var searchScope = SearchScope.library {
        didSet {
            guard searchScope != oldValue else { return }
            scheduleReload()
            searchInside()
        }
    }
    let indexer = Indexer()
    let inside = InsideSearch()
    /// Where the reader of a book is to go once it is open
    @ObservationIgnored var passages: [Int64: InsideHit] = [:]
    var sort = Preferences.sort { didSet { if sort != oldValue { sortChanged() } } }
    var descending = Preferences.descending { didSet { if descending != oldValue { sortChanged() } } }
    var alert: Alert?
    var report: Report?
    var sheet: Sheet?

    private var reloadTask: Task<Void, Never>?
    /// The wait before edits are written into the EPUB files
    @ObservationIgnored var writeTask: Task<Void, Never>?
    private var runningReload: Task<Void, Never>?
    private var watcher: FolderWatcher?
    var bridge: DeviceBridge?

    @ObservationIgnored var showReader: ((Int64) -> Void)?
    @ObservationIgnored var readers: [Int64: ReaderSession] = [:]
    private let changes = DispatchQueue(label: "org.kashkol.changes", qos: .userInitiated)

    var visibleBooks: [Book] {
        switch filter {
        case .all, .device, .suggestions, .ereader: books
        case .reading: books.filter { $0.status == .reading }
        case .finished: books.filter { $0.status == .finished }
        case .onHold: books.filter { $0.status == .onHold }
        case .unread: books.filter { $0.status == .unread }
        case .author(let name): books.filter { $0.authors.contains(name) }
        case .tag(let name): books.filter { $0.tags.contains(name) }
        case .series(let name): books.filter { $0.series == name }
        case .duplicates:
            duplicateIDs.compactMap { id in books.first { $0.id == id } }
        }
    }

    var selectedBooks: [Book] { visibleBooks.filter { selection.contains($0.id) } }

    func openLast() async {
        defer { isStarting = false }
        guard ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil else { return }
        ereaders.foundReadingData = { [weak self] reader in Task { await self?.takeOver(reader) } }
        ereaders.start()
        if let path = DebugLibrary.path {
            await open(URL(fileURLWithPath: path), remember: false)
            if let id = ProcessInfo.processInfo.environment["KASHKOL_BOOK"].flatMap(Int64.init) { showReader?(id) }
        } else if let path = Preferences.libraryPath {
            guard FileManager.default.fileExists(atPath: path) else {
                alert = Alert(title: "The library is not there", message: "\(path) cannot be found. If it is on another disk, connect it, then choose the folder again.")
                return
            }
            await open(URL(fileURLWithPath: path))
        }
    }

    func open(_ url: URL, remember: Bool = true) async {
        guard DebugLibrary.mayOpen(url) else {
            alert = Alert(title: "This is a test build", message: "It only opens the folder in KASHKOL_LIBRARY, so that it can never change your real library.")
            return
        }
        do {
            let path = url.path
            let opened = try await offMain { try Kashkol.open(folder: path) }
            await closeWeb()
            indexer.stop()
            inside.clear()
            passages = [:]
            core = opened
            folder = url
            if remember { Preferences.libraryPath = path }
            watcher = FolderWatcher(url) { [weak self] in
                Task { await self?.rescan(quietly: true) }
            }
            await reload()
            // Those plugged in before there was a library to take it into
            for reader in ereaders.list where reader.hasReadingData {
                Task { await takeOver(reader) }
            }
            await rescan(quietly: true)
            hardcover.use(opened)
            if Preferences.sshOn, SSH.isSetUp { await startSSH() } else if Preferences.wirelessOn { await startDevice() }
            if Preferences.webOn { await startWeb() }
        } catch {
            show(error, "The library could not be opened")
        }
    }

    private func sortChanged() {
        (Preferences.sort, Preferences.descending) = (sort, descending)
        scheduleReload()
    }

    func search(_ scope: SearchScope) {
        searchScope = scope
        searchAsked += 1
    }

    /// Return in the search field goes on to what was found
    func goToResults() async {
        if searchScope == .library {
            await reload()
            guard let first = visibleBooks.first else { return }
            if selectedBooks.isEmpty { selection = [first.id] }
        }
        focusAsked += 1
    }

    private func scheduleReload() {
        reloadTask?.cancel()
        reloadTask = Task {
            try? await Task.sleep(for: .milliseconds(150))
            if !Task.isCancelled { await reload() }
        }
    }

    /// Reading places, highlights and marks from an e-reader that is a disk.
    /// It is only read, and what cannot be read is left for another time.
    private func takeOver(_ reader: EReader) async {
        guard let core else { return }
        let root = reader.root.path
        guard let summary = try? await offMain({ try core.syncEreader(root: root) }) else { return }
        takenOver[reader.root] = summary.updated.count
        if !summary.updated.isEmpty {
            await reload()
            indexBooks()
            hardcover.send()
        }
    }

    /// One at a time, so that an older result never replaces a newer one
    func reload() async {
        let previous = runningReload
        let task = Task {
            await previous?.value
            await load()
        }
        runningReload = task
        await task.value
    }

    private func load() async {
        guard let core else { return }
        let (text, sort, descending) = (libraryQuery, sort, descending)
        do {
            let found = try await offMain {
                (
                    books: try core.search(text: text, sort: sort, descending: descending),
                    authors: try core.facet(facet: .author),
                    tags: try core.facet(facet: .tag),
                    series: try core.facet(facet: .series),
                    duplicates: try core.duplicates(),
                    proposals: try core.proposals()
                )
            }
            guard text == libraryQuery, sort == self.sort, descending == self.descending else { return }
            books = found.books
            hasLoaded = true
            (authors, tags, series) = (found.authors, found.tags, found.series)
            duplicateIDs = found.duplicates.flatMap { $0 }
            proposals = found.proposals
            selection.formIntersection(books.map(\.id))
        } catch {
            show(error, "The library could not be read")
        }
    }

    func rescan(quietly: Bool = false) async {
        guard let core else { return }
        do {
            let before = try await offMain { try Self.allIDs(core) }
            let result = try await offMain { try core.rescan() }
            if result.added + result.renamed + result.changed + result.returned > 0 || !quietly {
                let known = Set(books.map(\.id))
                await reload()
                if result.added > 0, libraryQuery.isEmpty {
                    let new = books.filter { !known.contains($0.id) && $0.cover == nil && $0.has("pdf") }
                    try await offMain { for book in new { try setFirstPageAsCover(core, book: book) } }
                    if !new.isEmpty { await reload() }
                }
                if result.added > 0 { await writeNew(since: before) }
            }
            if !quietly {
                var lines = result.missing.map { "Missing: \($0)" }
                lines += result.problems
                report = Report(
                    title: "Library checked",
                    summary: "\(result.added) added, \(result.renamed) renamed, \(result.missing.count) missing",
                    items: lines.map { .init(title: $0, lines: [], symbol: "exclamationmark.triangle") }
                )
            }
        } catch {
            if !quietly { show(error, "The folder could not be checked") }
        }
        indexBooks()
    }

    func add(_ urls: [URL]) {
        let files = urls.flatMap(Self.filesIn)
        guard !files.isEmpty else { return }
        run(
            "Adding books", files, title: \.lastPathComponent, reportAlways: false,
            then: { [weak self] _ in self?.writeEdited([]) }
        ) { core, file in
            let result = try core.add(file: file.path)
            if result.kind == .newBook, file.pathExtension.lowercased() == "pdf" {
                try setFirstPageAsCover(core, book: core.book(id: result.bookId))
            }
            if result.kind != .duplicate, Preferences.writeIntoEpubs {
                core.markForWriting(bookIds: [result.bookId])
            }
            switch result.kind {
            case .duplicate: return .init(lines: ["Already in the library"], symbol: "equal.circle")
            default: return result.warning.map { .init(lines: [$0], symbol: "exclamationmark.triangle") }
            }
        }
    }

    private static func filesIn(_ url: URL) -> [URL] {
        var isFolder: ObjCBool = false
        FileManager.default.fileExists(atPath: url.path, isDirectory: &isFolder)
        guard isFolder.boolValue else { return [url] }
        let known = Set(bookFormats())
        let files = FileManager.default.enumerator(at: url, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles, .skipsPackageDescendants])
        return (files?.allObjects as? [URL] ?? []).filter { known.contains($0.pathExtension.lowercased()) }
    }

    func update(_ ids: [Int64], _ change: @escaping @Sendable (Book) -> BookUpdate) async -> Bool {
        guard let core else { return false }
        do {
            let edited = try await offMain {
                try Self.changedForFiles(core, ids) {
                    for id in ids { _ = try core.update(id: id, update: change(core.book(id: id))) }
                }
            }
            await reload()
            writeEdited(edited.map(\.id))
            return true
        } catch {
            await reload()
            show(error, "The changes could not be saved")
            return false
        }
    }

    func setStatus(_ ids: Set<Int64>, _ status: ReadingStatus) {
        perform("The status could not be saved") { core in
            for id in ids { _ = try core.setReading(id: id, status: status) }
        }
    }

    func setCover(_ id: Int64, _ image: Data?) {
        guard let core else { return }
        Task {
            do {
                let book = try await offMain { try core.setCover(id: id, image: image) }
                await reload()
                // A book keeps its own cover when the library has none
                if image != nil { writeEdited([book.id]) }
            } catch {
                await reload()
                show(error, "The cover could not be changed")
            }
        }
    }

    func delete(_ ids: Set<Int64>) {
        // The next book, so that the keys go on from the same place
        let shown = visibleBooks
        let next = shown.lastIndex { ids.contains($0.id) }.flatMap { last in
            shown[(last + 1)...].first ?? shown[..<last].last { !ids.contains($0.id) }
        }
        selection = Set(next.map { [$0.id] } ?? [])
        perform("The books could not be deleted") { core in
            for id in ids { _ = try core.delete(id: id) }
        }
    }

    func openBook(_ book: Book) {
        guard let file = book.fileToRead else { return missing(book) }
        passages[book.id] = nil
        if readerFormats.contains(file.format), let showReader {
            showReader(book.id)
        } else {
            NSWorkspace.shared.open(URL(fileURLWithPath: file.path))
        }
    }

    func openInOtherApp(_ book: Book) {
        guard let file = book.fileToRead else { return missing(book) }
        NSWorkspace.shared.open(URL(fileURLWithPath: file.path))
    }

    private func missing(_ book: Book) {
        alert = Alert(title: "The file is missing", message: "The file of “\(book.title)” is no longer in the library folder.")
    }

    func replace(_ book: Book, from core: Kashkol) {
        guard core === self.core, let index = books.firstIndex(where: { $0.id == book.id }), books[index] != book else { return }
        books[index] = book
    }

    func inOrder<T>(_ work: @escaping @Sendable () throws -> T) -> Task<T, Error> {
        let (stream, continuation) = AsyncThrowingStream<T, Error>.makeStream()
        changes.async {
            do {
                continuation.yield(try work())
                continuation.finish()
            } catch { continuation.finish(throwing: error) }
        }
        return Task {
            for try await value in stream { return value }
            throw CancellationError()
        }
    }

    func showInFinder(_ books: [Book]) {
        let urls = books.flatMap(\.files).filter { !$0.missing }.map { URL(fileURLWithPath: $0.path) }
        NSWorkspace.shared.activateFileViewerSelecting(urls)
    }

    func reloadProposals() async {
        guard let core else { return }
        if let found = try? await offMain({ try core.proposals() }), found.map(\.id) != proposals.map(\.id) {
            proposals = found
        }
    }

    func decide(_ ids: [String], accept: Bool) {
        guard let core else { return }
        let concerned = proposals.filter { ids.contains($0.id) }.compactMap(\.bookId)
        Task {
            var edited: [Book] = []
            do {
                edited = try await offMain {
                    try Self.changedForFiles(core, Array(Set(concerned))) {
                        for id in ids {
                            if accept { try core.acceptProposal(id: id) } else { try core.rejectProposal(id: id) }
                        }
                    }
                }
            } catch {
                show(error, "The suggestion could not be handled")
            }
            await reload()
            indexBooks()
            writeEdited(edited.map(\.id))
            // A book of Hardcover may have been accepted
            hardcover.send()
        }
    }

    func startDevice() async {
        guard let core else { return }
        let bridge = DeviceBridge(self)
        self.bridge = bridge
        let (port, password) = (Preferences.devicePort, Preferences.devicePassword)
        do {
            try await offMain { try core.startDevice(port: port, password: password, observer: bridge) }
            (Preferences.wirelessOn, Preferences.sshOn) = (true, false)
        } catch {
            Preferences.wirelessOn = false
            show(error, "Wireless connections could not be switched on")
        }
    }

    func stopDevice() async {
        (Preferences.wirelessOn, Preferences.sshOn) = (false, false)
        guard let core else { return }
        try? await offMain { core.stopDevice() }
        device = nil
        track(nil, to: nil)
    }

    var deviceIsReady: Bool { device?.phase == .connected }
    var deviceIsPresent: Bool { device?.name != nil }

    func send(_ ids: [Int64]) {
        guard deviceIsPresent else {
            alert = Alert(title: "No device is connected", message: "Connect by SSH, or switch on Wireless and connect from the calibre menu in KOReader.")
            return
        }
        deviceCommand { try $0.sendToDevice(bookIds: ids) }
    }

    func deviceCommand(_ command: @escaping @Sendable (Kashkol) throws -> Void) {
        guard let core else { return }
        Task {
            do { try await offMain { try command(core) } } catch { show(error, "The device did not do that") }
        }
    }

    func quit() {
        indexer.stop()
        indexer.wait(seconds: 5)
        for reader in readers.values { reader.saveNow() }
        let done = DispatchSemaphore(value: 0)
        changes.async { done.signal() }
        _ = done.wait(timeout: .now() + 5)
        guard let core else { return }
        // What was edited a moment ago; a file is replaced as a whole, so giving up is safe
        DispatchQueue.global().async {
            _ = core.writeMarked()
            done.signal()
        }
        _ = done.wait(timeout: .now() + 5)
        DispatchQueue.global().async {
            core.stopDevice()
            core.stopWeb()
            done.signal()
        }
        _ = done.wait(timeout: .now() + 2)
    }

    func show(_ error: Error, _ title: String, reader: Int64? = nil) {
        alert = Alert(title: title, message: error.text, reader: reader)
    }

    private func perform(_ problem: String, _ work: @escaping @Sendable (Kashkol) throws -> Void) {
        guard let core else { return }
        Task {
            do { try await offMain { try work(core) } } catch { show(error, problem) }
            await reload()
            indexBooks()
        }
    }

    struct Outcome: Sendable {
        var lines: [String]
        var symbol = "checkmark.circle"
    }

    func run<Item: Sendable>(
        _ title: String, _ items: [Item], title name: @escaping (Item) -> String, reportAlways: Bool = true,
        cancel token: CancelToken? = nil, then: (@MainActor (_ stopped: Bool) -> Void)? = nil,
        _ work: @escaping @Sendable (Kashkol, Item) throws -> Outcome?
    ) {
        guard let core else { return }
        guard job == nil else {
            alert = Alert(title: "Please wait", message: "“\(job?.title ?? "")” is still running.")
            return
        }
        let job = Job(title: title, total: items.count, token: token)
        self.job = job
        Task {
            var results: [Report.Item] = []
            var failures = 0
            for item in items where !job.isCancelled {
                job.current = name(item)
                do {
                    if let outcome = try await offMain({ try work(core, item) }) {
                        results.append(.init(title: name(item), lines: outcome.lines, symbol: outcome.symbol))
                    }
                } catch KashkolError.Cancelled {
                    break
                } catch {
                    failures += 1
                    results.append(.init(title: name(item), lines: [error.text], symbol: "xmark.octagon"))
                }
                job.done += 1
            }
            await reload()
            indexBooks()
            if let voyage = job.voyage {
                voyage.finish()
                departed = voyage
            }
            self.job = nil
            if reportAlways || !results.isEmpty {
                var summary = "\(job.done) of \(items.count) done"
                if failures > 0 { summary += ", \(failures) failed" }
                if job.isCancelled { summary += ", then stopped" }
                report = Report(title: title, summary: summary, items: results)
            }
            then?(job.isCancelled)
        }
    }

    func importCalibre(_ url: URL) {
        guard let core, job == nil else { return }
        let job = Job(title: "Importing from calibre", total: 0, token: nil)
        self.job = job
        let observer = ImportBridge(job)
        Task {
            let before = try? await offMain { try Self.allIDs(core) }
            do {
                let r = try await offMain { try core.importCalibre(folder: url.path, observer: observer) }
                report = Report(
                    title: r.cancelled ? "Import stopped" : "Import finished",
                    summary: "\(amount(r.booksImported)) imported, \(r.booksAlreadyImported) were already there, \(r.filesCopied) files copied. Your calibre library was not changed.",
                    items: r.problems.map { .init(title: $0, lines: [], symbol: "exclamationmark.triangle") }
                )
            } catch {
                show(error, "The import stopped")
            }
            await reload()
            indexBooks()
            self.job = nil
            if let before { await writeNew(since: before) }
        }
    }
}

@MainActor @Observable
final class Job {
    let title: String
    var total: Int
    var done = 0
    var current = ""
    /// How far the whole job is, if more is known than the count
    var fraction: Double?
    /// Set for a job that sends books to a reader
    var voyage: Voyage?
    @ObservationIgnored var onCancel: (() -> Void)?
    private(set) var isCancelled = false
    private let token: CancelToken?

    init(title: String, total: Int, token: CancelToken?) {
        (self.title, self.total, self.token) = (title, total, token)
    }

    func cancel() {
        isCancelled = true
        token?.cancel()
        onCancel?()
    }
}

final class DeviceBridge: DeviceObserver, @unchecked Sendable {
    private weak var model: AppModel?

    init(_ model: AppModel) { self.model = model }

    func deviceChanged(state: DeviceState) {
        DispatchQueue.main.async { [weak model] in
            MainActor.assumeIsolated {
                model?.device = state.phase == .off ? nil : state
                model?.track(state.sending, to: state.name)
                if !state.overSsh, let address = state.address { SSH.suggest(address) }
            }
        }
    }

    func libraryChanged() {
        DispatchQueue.main.async { [weak model] in
            Task { @MainActor in
                await model?.reload()
                model?.indexBooks()
                model?.hardcover.send()
            }
        }
    }
}

private final class ImportBridge: ImportObserver, @unchecked Sendable {
    private let job: Job
    private let lock = NSLock()
    private var stop = false

    init(_ job: Job) { self.job = job }

    func importProgress(done: UInt32, total: UInt32, title: String) -> Bool {
        DispatchQueue.main.async { [self] in
            MainActor.assumeIsolated {
                job.done = Int(done)
                job.total = Int(total)
                job.current = title
                let cancelled = job.isCancelled
                lock.withLock { stop = cancelled }
            }
        }
        return lock.withLock { !stop }
    }
}

extension Error {
    var text: String {
        if let error = self as? KashkolError, case .Failed(let message) = error { return message }
        return localizedDescription
    }
}

/// The core blocks, so keep it off Swift's own small pool of threads
func offMain<T>(_ work: @escaping @Sendable () throws -> T) async throws -> T {
    try await withCheckedThrowingContinuation { continuation in
        DispatchQueue.global(qos: .userInitiated).async {
            continuation.resume(with: Result(catching: work))
        }
    }
}

func setFirstPageAsCover(_ core: Kashkol, book: Book) throws {
    guard book.cover == nil, let file = book.files.first(where: { $0.format == "pdf" }),
          let page = PDFDocument(url: URL(fileURLWithPath: file.path))?.page(at: 0) else { return }
    let image = page.thumbnail(of: CGSize(width: 900, height: 1200), for: .cropBox)
    guard let tiff = image.tiffRepresentation,
          let jpeg = NSBitmapImageRep(data: tiff)?.representation(using: .jpeg, properties: [.compressionFactor: 0.85]) else { return }
    _ = try core.setCover(id: book.id, image: jpeg)
}
