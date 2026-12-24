import SwiftUI

struct DetailsView: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        let selected = model.selectedBooks
        if selected.count == 1, let book = selected.first {
            BookDetails(book: book).id(book.id)
        } else if selected.count > 1 {
            VStack(spacing: 14) {
                Text("\(selected.count) books selected").font(.title3)
                Button("Edit Details…") { model.sheet = .edit(selected.map(\.id)) }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            ContentUnavailableView("No Book Selected", systemImage: "book.closed")
        }
    }
}

private struct BookDetails: View {
    @Environment(AppModel.self) private var model
    let book: Book
    @State private var custom: [CustomField] = []
    @State private var isDropTarget = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                CoverView(book: book, pixels: 800)
                    .frame(maxWidth: .infinity).frame(height: 260)
                    .overlay {
                        if isDropTarget { RoundedRectangle(cornerRadius: 6).strokeBorder(.tint, lineWidth: 3) }
                    }
                    .dropDestination(for: URL.self) { urls, _ in
                        guard let url = urls.first, let image = try? Data(contentsOf: url) else { return false }
                        model.setCover(book.id, image)
                        return true
                    } isTargeted: { isDropTarget = $0 }
                    .contextMenu {
                        Button("Choose Cover…") {
                            choose(files: true) { urls in
                                if let url = urls.first, let image = try? Data(contentsOf: url) { model.setCover(book.id, image) }
                            }
                        }
                        Button("Remove Cover") { model.setCover(book.id, nil) }.disabled(book.cover == nil)
                    }
                    .help("Drop an image here to change the cover")
                VStack(alignment: .leading, spacing: 3) {
                    Text(book.title).font(.title2.bold())
                    Text(book.authorText).font(.title3).foregroundStyle(.secondary)
                    if let series = book.seriesText { Text(series).foregroundStyle(.secondary) }
                }
                .textSelection(.enabled)
                HStack {
                    Button("Open") { model.openBook(book) }
                    Button("Edit…") { model.sheet = .edit([book.id]) }
                    Button("Send") { model.send([book.id]) }.disabled(!model.deviceIsPresent)
                }
                reading
                facts
                if let description = book.description.map(formattedDescription), !description.characters.isEmpty {
                    Divider()
                    Text(description).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .padding(16)
        }
        .task(id: book.modifiedAt) {
            guard let core = model.core else { return }
            custom = (try? await offMain { try core.customFields(bookId: book.id) }) ?? []
        }
    }

    private var reading: some View {
        GroupBox("Reading") {
            VStack(alignment: .leading, spacing: 8) {
                Picker("Status", selection: Binding(get: { book.status }, set: { model.setStatus([book.id], $0) })) {
                    ForEach(ReadingStatus.all, id: \.self) { Text($0.title).tag($0) }
                }
                if let percent = book.percent {
                    ProgressView(value: percent, total: 100) { Text("\(Int(percent.rounded()))% read").font(.callout) }
                }
                if let stars = book.deviceRating { Text(String(repeating: "★", count: Int(stars))).help("Rated in KOReader") }
                if let review = book.review { Text(review).textSelection(.enabled) }
                if let date = book.lastRead { Text("Last read \(date)").font(.callout).foregroundStyle(.secondary) }
                if book.highlightCount > 0 {
                    Button("\(book.highlightCount) Highlights…") { model.sheet = .highlights(book.id) }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(4)
        }
    }

    private var facts: some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 10, verticalSpacing: 6) {
            fact("Rating", book.rating.map { "\((Double($0) / 2).formatted()) of 5" })
            fact("Tags", book.tags.joined(separator: ", "))
            fact("Published", [book.publisher, book.pubdate].compactMap { $0 }.joined(separator: ", "))
            fact("Languages", book.languages.map { Locale.current.localizedString(forIdentifier: $0) ?? $0 }.joined(separator: ", "))
            fact("Length", [book.pages.map { "\($0) pages" }, book.words.map { "\($0.formatted()) words" }].compactMap { $0 }.joined(separator: ", "))
            fact("Identifiers", book.identifiers.sorted { $0.key < $1.key }.map { "\($0.key): \($0.value)" }.joined(separator: "\n"))
            ForEach(custom, id: \.name) { fact($0.name, $0.value) }
            ForEach(book.files, id: \.id) { file in
                fact(
                    file.format.uppercased(),
                    file.name + "\n" + Int64(file.size).formatted(.byteCount(style: .file))
                        + (file.missing ? ", missing" : "") + (file.hasOriginal ? ", changed by a tool" : "")
                )
            }
        }
        .font(.callout)
    }

    @ViewBuilder private func fact(_ name: String, _ value: String?) -> some View {
        if let value, !value.isEmpty {
            GridRow {
                Text(name).foregroundStyle(.secondary).gridColumnAlignment(.trailing)
                Text(value).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }
}

struct HighlightsView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let id: Int64
    @State private var highlights: [Highlight] = []

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Highlights").font(.title2.bold())
            List(Array(highlights.enumerated()), id: \.offset) { _, item in
                VStack(alignment: .leading, spacing: 5) {
                    Text(item.text)
                    if let note = item.note { Label(note, systemImage: "note.text").foregroundStyle(.secondary) }
                    Text([item.chapter, item.page.map { "page \($0)" }, item.created].compactMap { $0 }.joined(separator: " · "))
                        .font(.caption).foregroundStyle(.secondary)
                }
                .textSelection(.enabled)
                .padding(.vertical, 5)
            }
            HStack {
                Button("Copy All") {
                    NSPasteboard.general.clearContents()
                    let text = highlights.map { [$0.text, $0.note].compactMap { $0 }.joined(separator: "\n") }
                    NSPasteboard.general.setString(text.joined(separator: "\n\n"), forType: .string)
                }
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 580, height: 560)
        .task {
            guard let core = model.core else { return }
            do { highlights = try await offMain { try core.highlights(bookId: id) } } catch {
                dismiss()
                model.show(error, "The highlights could not be read")
            }
        }
    }
}
