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
    @State private var custom: [CustomColumnValue] = []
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
                        Button("Choose Cover…") { chooseCover(model, of: book.id) }
                        Button("Remove Cover") { model.setCover(book.id, nil) }.disabled(book.cover == nil)
                    }
                    .help("Drop an image here to change the cover, or right-click to choose one")
                VStack(alignment: .leading, spacing: 3) {
                    Text(book.title).font(.title2.bold())
                    Text(book.authorText).font(.title3).foregroundStyle(.secondary)
                    if let series = book.seriesText { Text(series).foregroundStyle(.secondary) }
                }
                .textSelection(.enabled)
                HStack {
                    Button("Open") { model.openFromShelf(book) }
                    Button("Edit…") { model.sheet = .edit([book.id]) }
                    Button("Send") { model.send([book.id]) }.disabled(!model.ereaderIsPresent)
                }
                reading
                BookFacts(book: book, custom: custom)
                if let description = book.description.map(formattedDescription), !description.characters.isEmpty {
                    Divider()
                    Text(description).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .padding(16)
        }
        .task(id: book.modifiedAt) {
            guard let core = model.core else { return }
            custom = (try? await offMain { try core.customColumnValues(bookId: book.id) }) ?? []
        }
    }

    private var reading: some View {
        GroupBox("Reading") {
            VStack(alignment: .leading, spacing: 8) {
                Picker("Reading Status", selection: Binding(get: { book.status }, set: { model.setStatus([book.id], $0) })) {
                    ForEach(ReadingStatus.all, id: \.self) { Text($0.title).tag($0) }
                }
                if let progress = book.progress {
                    ProgressView(value: progress, total: 100) { Text("\(shownPercent(progress: progress))% read").font(.callout) }
                }
                if let stars = book.koreaderStars { Text(String(repeating: "★", count: Int(stars))).help("Rated in KOReader") }
                if let review = book.review { Text(review).textSelection(.enabled) }
                if let date = book.lastRead { Text("Last read \(date)").font(.callout).foregroundStyle(.secondary) }
                if book.highlightCount > 0 {
                    Button(book.highlightCount == 1 ? "1 Highlight…" : "\(book.highlightCount) Highlights…") { model.sheet = .highlights(book.id) }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(4)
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
                DoneButton { dismiss() }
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
