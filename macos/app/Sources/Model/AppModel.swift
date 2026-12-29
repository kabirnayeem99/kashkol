import AppKit
import Observation
import PDFKit

enum LibraryFilter: Hashable {
    case all, reading, finished, setAside, unread, duplicates
    case author(String), tag(String), series(String)
    case koreader, suggestions
    case ereader(URL)
}

struct Alert: Identifiable {
    let id = UUID()
    let title: String
    let message: String
    var reader: Int64?
}

struct TaskReport: Identifiable {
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
    private(set) var core: LibraryCore?
    private(set) var folder: URL?
    /// Until these say otherwise, an empty window may only mean that it is too early to tell
    private(set) var isStarting = true
    private(set) var hasLoaded = false
    private(set) var books: [Book] = []
    private(set) var authors: [BookGroupCount] = []
    private(set) var tags: [BookGroupCount] = []
    private(set) var series: [BookGroupCount] = []
    private(set) var duplicateIDs: [Int64] = []
    private(set) var suggestions: [Suggestion] = []
    fileprivate(set) var connection: ConnectionState?
    private(set) var task: LongTask?
    /// What the boat in the bottom bar shows without a task: books going over Wi-Fi, and the
    /// last trip while its boat lands or turns back
    var wireless: ProgressBoat?
    var departed: ProgressBoat?
    let ereaders = EReaders()
    let hardcover = HardcoverModel()
    /// Books whose reading progress or highlights came from a disk, by disk
    private(set) var takenOver: [URL: Int] = [:]
    /// The books on each e-reader that is a disk, with those of the library they are
    private(set) var usbListings: [URL: [EReaderListing]] = [:]
    /// The server for browsers: its port while it runs, and why it could not start
    var webPort: UInt16?
    var webError: String?

    var selection: Set<Int64> = []
    var filter: LibraryFilter = .all {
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
            case .koreader, .suggestions, .ereader: if !query.isEmpty { filter = .all }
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
    let indexer = SearchIndexer()
    let inside = SearchInsideBooks()
    /// Where the reader of a book is to go once it is open
    @ObservationIgnored var passages: [Int64: InsideMatch] = [:]
    var sort = Preferences.sort { didSet { if sort != oldValue { sortChanged() } } }
    var descending = Preferences.descending { didSet { if descending != oldValue { sortChanged() } } }
    var alert: Alert?
    var report: TaskReport?
    var sheet: Sheet?

    private var reloadTask: Task<Void, Never>?
    /// The wait before edits are written into the EPUB files
    @ObservationIgnored var writeTask: Task<Void, Never>?
    private var runningReload: Task<Void, Never>?
    private var watcher: FolderWatcher?
    var bridge: EReaderBridge?

    @ObservationIgnored var showReader: ((Int64) -> Void)?
    @ObservationIgnored var openBooks: [Int64: OpenBook] = [:]
    private let changes = DispatchQueue(label: "org.kashkol.changes", qos: .userInitiated)

    var visibleBooks: [Book] {
        switch filter {
        case .all, .koreader, .suggestions, .ereader: books
        case .reading: books.filter { $0.status == .reading }
        case .finished: books.filter { $0.status == .finished }
        case .setAside: books.filter { $0.status == .setAside }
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
        ereaders.foundReadingData = { [weak self] ereader in Task { await self?.takeOver(ereader) } }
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
            let opened = try await offMain { try LibraryCore.open(folder: path) }
            await closeWeb()
            indexer.stop()
            inside.clear()
            passages = [:]
            core = opened
            folder = url
            if remember { Preferences.libraryPath = path }
            watcher = FolderWatcher(url) { [weak self] in
                Task { await self?.scan(quietly: true) }
            }
            await reload()
            // Those plugged in before there was a library to take it into
            for ereader in ereaders.list where ereader.hasReadingData {
                Task { await takeOver(ereader) }
            }
            await scan(quietly: true)
            hardcover.use(opened)
            if Preferences.sshOn, SSHKey.isSetUp { await startSSH() } else if Preferences.wirelessOn { await startWireless() }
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

    /// Looks the books of an e-reader that is a disk up in the library
    func identifyBooks(on ereader: EReader) async {
        guard let core else { return }
        let (root, paths) = (ereader.root.path, ereader.books.map(\.path))
        guard let found = try? await offMain({ try core.listUsbBooks(root: root, paths: paths) }), !Task.isCancelled else { return }
        usbListings[ereader.root] = found.sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
    }

    /// Reading places, highlights and marks from an e-reader that is a disk.
    /// It is only read, and what cannot be read is left for another time.
    private func takeOver(_ ereader: EReader) async {
        guard let core else { return }
        let root = ereader.root.path
        guard let report = try? await offMain({ try core.readProgressFromUsb(root: root) }) else { return }
        takenOver[ereader.root] = report.updated.count
        if !report.updated.isEmpty {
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
                    authors: try core.groups(group: .author),
                    tags: try core.groups(group: .tag),
                    series: try core.groups(group: .series),
                    duplicates: try core.duplicates(),
                    suggestions: try core.suggestions()
                )
            }
            guard text == libraryQuery, sort == self.sort, descending == self.descending else { return }
            books = found.books
            hasLoaded = true
            (authors, tags, series) = (found.authors, found.tags, found.series)
            duplicateIDs = found.duplicates.flatMap { $0 }
            suggestions = found.suggestions
            selection.formIntersection(books.map(\.id))
        } catch {
            show(error, "The library could not be read")
        }
    }

    func scan(quietly: Bool = false) async {
        guard let core else { return }
        do {
            let before = try await offMain { try Self.allIDs(core) }
            let result = try await offMain { try core.scan() }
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
                report = TaskReport(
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

    func update(_ ids: [Int64], _ change: @escaping @Sendable (Book) -> DetailsChange) async -> Bool {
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
            for id in ids { _ = try core.setReadingStatus(id: id, status: status) }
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

    func replace(_ book: Book, from core: LibraryCore) {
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

    func reloadSuggestions() async {
        guard let core else { return }
        if let found = try? await offMain({ try core.suggestions() }), found.map(\.id) != suggestions.map(\.id) {
            suggestions = found
        }
    }

    func decide(_ ids: [String], accept: Bool) {
        guard let core else { return }
        let concerned = suggestions.filter { ids.contains($0.id) }.compactMap(\.bookId)
        Task {
            var edited: [Book] = []
            do {
                edited = try await offMain {
                    try Self.changedForFiles(core, Array(Set(concerned))) {
                        for id in ids {
                            if accept { try core.acceptSuggestion(id: id) } else { try core.rejectSuggestion(id: id) }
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

    func startWireless() async {
        guard let core else { return }
        let bridge = EReaderBridge(self)
        self.bridge = bridge
        let (port, password) = (Preferences.wirelessPort, Preferences.wirelessPassword)
        do {
            try await offMain { try core.startWireless(port: port, password: password, observer: bridge) }
            (Preferences.wirelessOn, Preferences.sshOn) = (true, false)
        } catch {
            Preferences.wirelessOn = false
            show(error, "Wireless connections could not be switched on")
        }
    }

    func stopEreader() async {
        (Preferences.wirelessOn, Preferences.sshOn) = (false, false)
        guard let core else { return }
        try? await offMain { core.stopEreader() }
        connection = nil
        track(nil, to: nil)
    }

    var ereaderIsReady: Bool { connection?.phase == .connected }
    var ereaderIsPresent: Bool { connection?.name != nil }

    func send(_ ids: [Int64]) {
        guard ereaderIsPresent else {
            alert = Alert(title: "No e-reader is connected", message: "Connect by SSH, or switch on Wireless and connect from the calibre menu in KOReader.")
            return
        }
        ereaderCommand { try $0.sendToEreader(bookIds: ids) }
    }

    func ereaderCommand(_ command: @escaping @Sendable (LibraryCore) throws -> Void) {
        guard let core else { return }
        Task {
            do { try await offMain { try command(core) } } catch { show(error, "The e-reader did not do that") }
        }
    }

    func quit() {
        indexer.stop()
        indexer.wait(seconds: 5)
        for reader in openBooks.values { reader.saveNow() }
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
            core.stopEreader()
            core.stopWeb()
            done.signal()
        }
        _ = done.wait(timeout: .now() + 2)
    }

    func show(_ error: Error, _ title: String, reader: Int64? = nil) {
        alert = Alert(title: title, message: error.text, reader: reader)
    }

    private func perform(_ problem: String, _ work: @escaping @Sendable (LibraryCore) throws -> Void) {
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
        _ work: @escaping @Sendable (LibraryCore, Item) throws -> Outcome?
    ) {
        guard let core else { return }
        guard task == nil else {
            alert = Alert(title: "Please wait", message: "“\(task?.title ?? "")” is still running.")
            return
        }
        let task = LongTask(title: title, total: items.count, token: token)
        self.task = task
        Task {
            var results: [TaskReport.Item] = []
            var failures = 0
            for item in items where !task.isCancelled {
                task.current = name(item)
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
                task.done += 1
            }
            await reload()
            indexBooks()
            if let boat = task.boat {
                boat.finish()
                departed = boat
            }
            self.task = nil
            if reportAlways || !results.isEmpty {
                var summary = "\(task.done) of \(items.count) done"
                if failures > 0 { summary += ", \(failures) failed" }
                if task.isCancelled { summary += ", then stopped" }
                report = TaskReport(title: title, summary: summary, items: results)
            }
            then?(task.isCancelled)
        }
    }

    func importCalibre(_ url: URL) {
        guard let core, task == nil else { return }
        let task = LongTask(title: "Importing from calibre", total: 0, token: nil)
        self.task = task
        let observer = ImportBridge(task)
        Task {
            let before = try? await offMain { try Self.allIDs(core) }
            do {
                let r = try await offMain { try core.importCalibre(folder: url.path, observer: observer) }
                report = TaskReport(
                    title: r.cancelled ? "Import stopped" : "Import finished",
                    summary: "\(amount(r.booksImported)) imported, \(r.booksAlreadyImported) were already there, \(r.filesCopied) files copied. Your calibre library was not changed.",
                    items: r.problems.map { .init(title: $0, lines: [], symbol: "exclamationmark.triangle") }
                )
            } catch {
                show(error, "The import stopped")
            }
            await reload()
            indexBooks()
            self.task = nil
            if let before { await writeNew(since: before) }
        }
    }
}

@MainActor @Observable
final class LongTask {
    let title: String
    var total: Int
    var done = 0
    var current = ""
    /// How far the whole task is, if more is known than the count
    var fraction: Double?
    /// Set for a task that sends books to an e-reader
    var boat: ProgressBoat?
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

final class EReaderBridge: EReaderObserver, @unchecked Sendable {
    private weak var model: AppModel?

    init(_ model: AppModel) { self.model = model }

    func ereaderChanged(state: ConnectionState) {
        DispatchQueue.main.async { [weak model] in
            MainActor.assumeIsolated {
                model?.connection = state.phase == .off ? nil : state
                model?.track(state.sending, to: state.name)
                if !state.overSsh, let address = state.address { SSHKey.suggest(address) }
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
    private let task: LongTask
    private let lock = NSLock()
    private var stop = false

    init(_ task: LongTask) { self.task = task }

    func importProgress(done: UInt32, total: UInt32, title: String) -> Bool {
        DispatchQueue.main.async { [self] in
            MainActor.assumeIsolated {
                task.done = Int(done)
                task.total = Int(total)
                task.current = title
                let cancelled = task.isCancelled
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

func setFirstPageAsCover(_ core: LibraryCore, book: Book) throws {
    guard book.cover == nil, let file = book.files.first(where: { $0.format == "pdf" }),
          let page = PDFDocument(url: URL(fileURLWithPath: file.path))?.page(at: 0) else { return }
    let image = page.thumbnail(of: CGSize(width: 900, height: 1200), for: .cropBox)
    guard let tiff = image.tiffRepresentation,
          let jpeg = NSBitmapImageRep(data: tiff)?.representation(using: .jpeg, properties: [.compressionFactor: 0.85]) else { return }
    _ = try core.setCover(id: book.id, image: jpeg)
}
