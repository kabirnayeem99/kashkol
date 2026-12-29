import AppKit
import SwiftUI

struct ToolButtons: View {
    let model: AppModel
    let books: [Book]

    var body: some View {
        let ids = books.map(\.id)
        let hasEpub = books.contains { $0.has("epub") }
        let hasPdf = books.contains { $0.has("pdf") }
        Group {
            Button("Clean Up EPUB…", systemImage: "wand.and.stars") { model.sheet = .cleanUp(ids) }.disabled(!hasEpub)
            Button("Write Details into EPUB", systemImage: "square.and.arrow.down") { model.writeIntoEpubs(books) }.disabled(!hasEpub)
            Button("Check Book Files", systemImage: "checkmark.seal") { model.checkQuality(books) }
            Button("Count Pages", systemImage: "number") { model.countPages(books) }.disabled(!hasEpub && !hasPdf)
            Button("Resize Cover…", systemImage: "arrow.up.left.and.arrow.down.right") { model.sheet = .resizeCover(ids) }
                .disabled(!books.contains { $0.cover != nil })
            Button("Insert PDF Cover", systemImage: "doc.badge.plus") { model.insertPdfCover(books) }.disabled(!hasPdf)
            Button("Reflow PDF…", systemImage: "text.magnifyingglass") { model.sheet = .k2pdfopt(ids) }.disabled(!hasPdf)
        }
        .disabled(books.isEmpty || model.task != nil)
    }
}

extension AppModel {
    func checkQuality(_ books: [Book]) {
        run("Checking book files", books, title: \.title) { core, book in
            let findings = try core.checkBook(bookId: book.id)
            if findings.isEmpty { return Outcome(lines: ["No problems found"]) }
            let worst = findings.contains { $0.severity == .error }
            return Outcome(
                lines: findings.map { finding in finding.message + (finding.file.map { " (\($0))" } ?? "") },
                symbol: worst ? "xmark.octagon" : "exclamationmark.triangle"
            )
        }
    }

    func countPages(_ books: [Book]) {
        run("Counting pages", books.filter { $0.has("epub") || $0.has("pdf") }, title: \.title) { core, book in
            let counted = try core.countPages(bookId: book.id)
            let words = counted.words.map { ", \($0.formatted()) words" } ?? ""
            return Outcome(lines: ["\(counted.pages ?? 0) pages\(words)"])
        }
    }

    func insertPdfCover(_ books: [Book]) {
        run("Inserting covers", books.filter { $0.has("pdf") }, title: \.title) { core, book in
            _ = try core.insertPdfCover(bookId: book.id)
            return Outcome(lines: ["The cover is now the first page"])
        }
    }

    func restoreOriginals(_ books: [Book]) {
        run("Undoing changes to files", books.filter(\.hasOriginals), title: \.title) { core, book in
            _ = try core.restoreOriginals(bookId: book.id)
            return Outcome(lines: ["The original file is back"])
        }
    }
}

/// What the fields written into an EPUB are made of, to tell whether an edit concerns the file
private struct DetailsToWrite: Equatable {
    let title: String
    let authors, tags, languages: [String]
    let series, description, publisher, pubdate: String?
    let seriesIndex: Double?

    init(_ book: Book) {
        (title, authors, tags, languages) = (book.title, book.authors, book.tags, book.languages)
        (series, description, publisher, pubdate) = (book.series, book.description, book.publisher, book.pubdate)
        seriesIndex = book.seriesIndex
    }
}

extension AppModel {
    /// The books whose written details differ after `change`
    nonisolated static func changedForFiles(_ core: LibraryCore, _ ids: [Int64], by change: () throws -> Void) throws -> [Book] {
        let before = try ids.map { DetailsToWrite(try core.book(id: $0)) }
        try change()
        return try zip(ids, before).compactMap { id, old in
            let book = try core.book(id: id)
            return DetailsToWrite(book) == old ? nil : book
        }
    }

    /// After an edit, or for new books, if the setting says so. Waits a moment, so that
    /// several quick edits make one write, and tries again what failed before.
    func writeEdited(_ ids: [Int64]) {
        guard Preferences.writeIntoEpubs, let core else { return }
        core.markForWriting(bookIds: ids)
        writeTask?.cancel()
        writeTask = Task {
            try? await Task.sleep(for: .seconds(1.5))
            // A running task goes first
            while task != nil, !Task.isCancelled { try? await Task.sleep(for: .milliseconds(300)) }
            guard !Task.isCancelled else { return }
            let problems = (try? await offMain { core.writeMarked() }) ?? []
            await reload()
            indexBooks()
            guard !problems.isEmpty else { return }
            var lines = problems.prefix(8).map { "“\($0.title)”: \($0.reason)" }
            if problems.count > 8 { lines.append("and \(problems.count - 8) more") }
            alert = Alert(
                title: "Not every EPUB file was changed",
                message: lines.joined(separator: "\n")
                    + "\n\nYour changes are saved in the library. Kashkol tries again at the next edit, or with Write Details into All EPUB Files.")
        }
    }

    /// The ids of all books, to tell afterwards which are new
    nonisolated static func allIDs(_ core: LibraryCore) throws -> Set<Int64> {
        Set(try core.search(text: "", sort: .title, descending: false).map(\.id))
    }

    func writeNew(since known: Set<Int64>) async {
        guard let core, let now = try? await offMain({ try Self.allIDs(core) }) else { return }
        let new = now.subtracting(known)
        if !new.isEmpty { writeEdited(Array(new)) }
    }

    func writeIntoEveryEpub() {
        guard let core else { return }
        Task {
            do {
                writeIntoEpubs(try await offMain { try core.search(text: "", sort: .title, descending: false) })
            } catch {
                show(error, "The library could not be read")
            }
        }
    }

    /// First looks at what there is to do, then asks, then writes
    func writeIntoEpubs(_ books: [Book]) {
        let epubs = books.filter { $0.has("epub") }
        guard !epubs.isEmpty, task == nil else { return }
        let plan = WritePlan()
        run(
            "Looking at the books", epubs, title: \.title, reportAlways: false,
            then: { [weak self] stopped in if !stopped { self?.ask(plan) } }
        ) { core, book in
            do {
                if let preview = try core.previewCleanUp(bookId: book.id), preview.changes {
                    plan.add(book, originals: preview.originalBytes)
                }
            } catch {
                // Named in the report of the writing
                plan.add(failed: book)
            }
            return nil
        }
    }

    private func ask(_ plan: WritePlan) {
        let (books, failed, originals, largest) = plan.found
        guard !books.isEmpty else {
            if failed.isEmpty {
                alert = Alert(title: "Nothing to write", message: "The EPUB files already have the library’s details and covers.")
            } else {
                write(failed)
            }
            return
        }
        // The first originals are kept, and a change makes copies of a file for a moment
        let needed = Int64(originals) + 3 * Int64(largest) + 100_000_000
        let values = try? folder?.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey])
        let free = values?.volumeAvailableCapacityForImportantUsage ?? 0
        let style = ByteCountFormatStyle(style: .file)
        if free > 0, free < needed {
            alert = Alert(
                title: "There is not enough room",
                message: "Writing into \(amount(books.count)) needs \(needed.formatted(style)) of disk space, \(free.formatted(style)) are free. No file was changed.")
            return
        }
        let question = NSAlert()
        question.messageText = "Write details into the EPUB files of \(amount(books.count))?"
        question.informativeText = "This needs \(needed.formatted(style)) of disk space, as the first original of every file is kept."
        question.addButton(withTitle: "Write")
        question.addButton(withTitle: "Cancel")
        if question.runModal() == .alertFirstButtonReturn { write(books + failed) }
    }

    private func write(_ books: [Book]) {
        run("Writing into EPUB files", books, title: \.title) { core, book in
            guard let done = try core.writeDetailsIntoEpub(bookId: book.id) else { return nil }
            let warnings = done.warnings.map { "Note: \($0)" }
            if !done.changed { return warnings.isEmpty ? nil : .init(lines: warnings, symbol: "exclamationmark.triangle") }
            return .init(lines: done.changes + warnings)
        }
    }
}

/// What a look at the books found, filled off the main thread
private final class WritePlan: @unchecked Sendable {
    private let lock = NSLock()
    private var books: [Book] = []
    private var failed: [Book] = []
    private var originals: UInt64 = 0
    private var largest: UInt64 = 0

    func add(_ book: Book, originals bytes: UInt64) {
        lock.withLock {
            books.append(book)
            originals += bytes
            largest = max(largest, book.files.filter { $0.format == "epub" }.map(\.size).max() ?? 0)
        }
    }

    func add(failed book: Book) { lock.withLock { failed.append(book) } }

    var found: ([Book], [Book], UInt64, UInt64) { lock.withLock { (books, failed, originals, largest) } }
}

private struct ToolSheet<Content: View>: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    let explanation: String
    let action: String
    var isReady = true
    let start: () -> Void
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 4) {
                Text(title).font(.title2.bold())
                Text(explanation).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            .padding([.horizontal, .top], 20)
            Form { content }.formStyle(.grouped)
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button(action) {
                    dismiss()
                    start()
                }
                .keyboardShortcut(.defaultAction).disabled(!isReady)
            }
            .padding(20)
        }
        .frame(width: 520)
    }
}

struct CleanUpView: View {
    @Environment(AppModel.self) private var model
    let books: [Book]
    @State private var enabled = Preferences.cleanUpChoices

    private var epubs: [Book] { books.filter { $0.has("epub") } }
    private var isRightToLeft: Bool {
        epubs.contains { !Set($0.languages).isDisjoint(with: ["urd", "ur", "ara", "ar", "fas", "per", "fa"]) }
    }

    var body: some View {
        ToolSheet(
            title: "Clean Up EPUB", explanation: "Cleans \(amount(epubs.count)). The original files are kept, so you can undo this.",
            action: "Clean Up", isReady: !enabled.isEmpty, start: start
        ) {
            if enabled.contains("remove_embedded_fonts"), isRightToLeft {
                Label("Urdu, Arabic or Persian books can look wrong without their own fonts. Consider leaving “Remove embedded fonts” off.", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.orange)
            }
            if epubs.contains(where: { ($0.progress ?? 0) > 0 && $0.status != .finished }) {
                Label("You are reading some of these. After sending a changed book again, KOReader may open it at a slightly different place.", systemImage: "book")
                    .foregroundStyle(.secondary)
            }
            ForEach(groups, id: \.self) { group in
                Section(group) {
                    ForEach(Preferences.cleanUpActionList.filter { $0.group == group }, id: \.key) { action in
                        Toggle(action.title, isOn: Binding(
                            get: { enabled.contains(action.key) },
                            set: { if $0 { enabled.insert(action.key) } else { enabled.remove(action.key) } }
                        ))
                    }
                }
            }
        }
        .frame(height: 640)
    }

    private var groups: [String] {
        Preferences.cleanUpActionList.map(\.group).reduce(into: []) { if !$0.contains($1) { $0.append($1) } }
    }

    private func start() {
        Preferences.cleanUpChoices = enabled
        let actions = Array(enabled)
        model.run("Cleaning up books", epubs, title: \.title) { core, book in
            let result = try core.cleanUpEpub(bookId: book.id, enabled: actions)
            let warnings = result.warnings.map { "Not done: \($0)" }
            if !result.changed { return .init(lines: ["Nothing to change"] + warnings) }
            var lines = Array(result.changes.prefix(12))
            if result.changes.count > 12 { lines.append("and \(result.changes.count - 12) more changes") }
            return .init(lines: lines + warnings)
        }
    }
}

struct ResizeCoverView: View {
    @Environment(AppModel.self) private var model
    let books: [Book]
    @AppStorage("coverWidth") private var width = 450
    @AppStorage("coverHeight") private var height = 680
    @AppStorage("coverKeepShape") private var keepShape = true
    @AppStorage("coverOnlyShrink") private var onlyShrink = false

    var body: some View {
        let withCover = books.filter { $0.cover != nil }
        ToolSheet(
            title: "Resize Cover", explanation: "Changes the covers of \(amount(withCover.count)) in the library. This cannot be undone.",
            action: "Resize", isReady: (1...10000).contains(width) && (1...10000).contains(height)
        ) {
            let (w, h, keep, shrink) = (UInt32(width), UInt32(height), keepShape, onlyShrink)
            model.run("Resizing covers", withCover, title: \.title) { core, book in
                let changed = try core.resizeCover(bookId: book.id, width: w, height: h, keepAspectRatio: keep, onlyShrink: shrink)
                return .init(lines: [changed ? "Resized" : "Already the right size"])
            }
        } content: {
            TextField("Width", value: $width, format: .number.grouping(.never))
            TextField("Height", value: $height, format: .number.grouping(.never))
            Toggle("Keep the shape", isOn: $keepShape)
            Toggle("Only make smaller", isOn: $onlyShrink)
        }
    }
}

struct K2View: View {
    @Environment(AppModel.self) private var model
    let books: [Book]
    @State private var options = ReflowOptions(mode: .reflow, rightToLeft: false, maxColumns: 2, landscape: false, color: false, straighten: false, pages: "")

    private var program: String? {
        Preferences.k2pdfoptPath.isEmpty ? installedK2pdfopt() : Preferences.k2pdfoptPath
    }

    var body: some View {
        let pdfs = books.filter { $0.has("pdf") }
        ToolSheet(
            title: "Reflow PDF", explanation: "Makes \(amount(pdfs.count)) easier to read on a Kindle Paperwhite. This can take many minutes. The original PDF is kept, so you can undo it.",
            action: "Convert", isReady: program != nil
        ) {
            let (options, program, token) = (options, program ?? "", CancelToken())
            model.run("Converting PDFs", pdfs, title: \.title, cancel: token) { core, book in
                _ = try core.k2pdfopt(bookId: book.id, program: program, options: options, cancel: token)
                return .init(lines: ["Converted"])
            }
        } content: {
            if program == nil {
                Label("The program k2pdfopt is not installed. Get it from willus.com, then choose it in Settings.", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.orange)
            }
            Picker("Page layout", selection: $options.mode) {
                Text("Reflow text").tag(ReflowMode.reflow)
                Text("Fit page").tag(ReflowMode.fitPage)
                Text("Fit width").tag(ReflowMode.fitWidth)
                Text("Two columns").tag(ReflowMode.twoColumns)
                Text("Trim margins").tag(ReflowMode.trimMargins)
                Text("Copy").tag(ReflowMode.copy)
            }
            Toggle("Right to left, for Urdu, Arabic and Persian", isOn: $options.rightToLeft)
            Stepper("Columns: at most \(options.maxColumns)", value: $options.maxColumns, in: 1...4)
            Toggle("Landscape", isOn: $options.landscape)
            Toggle("Keep colours", isOn: $options.color)
            Toggle("Straighten scanned pages", isOn: $options.straighten)
            TextField("Pages", text: $options.pages, prompt: Text("All, or such as 1-20,25"))
        }
        .onAppear {
            options.rightToLeft = !pdfs.isEmpty && pdfs.allSatisfy { !Set($0.languages).isDisjoint(with: ["urd", "ur", "ara", "ar", "fas", "per", "fa"]) }
        }
    }
}
