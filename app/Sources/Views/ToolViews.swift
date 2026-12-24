import SwiftUI

struct ToolButtons: View {
    let model: AppModel
    let books: [Book]

    var body: some View {
        let ids = books.map(\.id)
        let hasEpub = books.contains { $0.has("epub") }
        let hasPdf = books.contains { $0.has("pdf") }
        Group {
            Button("Modify ePub…", systemImage: "wand.and.stars") { model.sheet = .modify(ids) }.disabled(!hasEpub)
            Button("Quality Check", systemImage: "checkmark.seal") { model.checkQuality(books) }
            Button("Count Pages", systemImage: "number") { model.countPages(books) }.disabled(!hasEpub && !hasPdf)
            Button("Resize Cover…", systemImage: "arrow.up.left.and.arrow.down.right") { model.sheet = .resizeCover(ids) }
                .disabled(!books.contains { $0.cover != nil })
            Button("Insert PDF Cover", systemImage: "doc.badge.plus") { model.insertPdfCover(books) }.disabled(!hasPdf)
            Button("K2pdfopt…", systemImage: "text.magnifyingglass") { model.sheet = .k2pdfopt(ids) }.disabled(!hasPdf)
        }
        .disabled(books.isEmpty || model.job != nil)
    }
}

extension AppModel {
    func checkQuality(_ books: [Book]) {
        run("Quality check", books, title: \.title) { core, book in
            let findings = try core.check(bookId: book.id)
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

struct ModifyView: View {
    @Environment(AppModel.self) private var model
    let books: [Book]
    @State private var enabled = Preferences.modifyActions

    private var epubs: [Book] { books.filter { $0.has("epub") } }
    private var isRightToLeft: Bool {
        epubs.contains { !Set($0.languages).isDisjoint(with: ["urd", "ur", "ara", "ar", "fas", "per", "fa"]) }
    }

    var body: some View {
        ToolSheet(
            title: "Modify ePub", explanation: "Cleans \(amount(epubs.count)). The original files are kept, so you can undo this.",
            action: "Modify", isReady: !enabled.isEmpty, start: start
        ) {
            if enabled.contains("remove_embedded_fonts"), isRightToLeft {
                Label("Urdu, Arabic or Persian books can look wrong without their own fonts. Consider leaving “Remove embedded fonts” off.", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.orange)
            }
            if epubs.contains(where: { ($0.percent ?? 0) > 0 && $0.status != .finished }) {
                Label("You are reading some of these. After sending a changed book again, KOReader may open it at a slightly different place.", systemImage: "book")
                    .foregroundStyle(.secondary)
            }
            ForEach(groups, id: \.self) { group in
                Section(group) {
                    ForEach(Preferences.modifyActionList.filter { $0.group == group }, id: \.key) { action in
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
        Preferences.modifyActionList.map(\.group).reduce(into: []) { if !$0.contains($1) { $0.append($1) } }
    }

    private func start() {
        Preferences.modifyActions = enabled
        let actions = Array(enabled)
        model.run("Modifying books", epubs, title: \.title) { core, book in
            let result = try core.modifyEpub(bookId: book.id, enabled: actions)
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
    @State private var options = K2Options(mode: .reflow, rightToLeft: false, maxColumns: 2, landscape: false, color: false, straighten: false, pages: "")

    private var program: String? {
        Preferences.k2pdfoptPath.isEmpty ? installedK2pdfopt() : Preferences.k2pdfoptPath
    }

    var body: some View {
        let pdfs = books.filter { $0.has("pdf") }
        ToolSheet(
            title: "K2pdfopt", explanation: "Makes \(amount(pdfs.count)) easier to read on a Kindle Paperwhite. This can take many minutes. The original PDF is kept, so you can undo it.",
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
            Picker("Mode", selection: $options.mode) {
                Text("Reflow text").tag(K2Mode.reflow)
                Text("Fit page").tag(K2Mode.fitPage)
                Text("Fit width").tag(K2Mode.fitWidth)
                Text("Two columns").tag(K2Mode.twoColumns)
                Text("Trim margins").tag(K2Mode.trimMargins)
                Text("Copy").tag(K2Mode.copy)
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
