import SwiftUI
import UniformTypeIdentifiers

struct BookID: Codable, Transferable {
    let id: Int64

    static var transferRepresentation: some TransferRepresentation {
        CodableRepresentation(contentType: .kashkolBook)
    }
}

extension UTType {
    static let kashkolBook = UTType(exportedAs: "org.kashkol.book")
}

struct BrowserView: View {
    @Environment(AppModel.self) private var model
    @AppStorage("showAsList") private var showAsList = false
    @State private var isDropTarget = false

    var body: some View {
        let books = model.visibleBooks
        Group {
            if books.isEmpty {
                empty
            } else if showAsList {
                BookTable(books: books)
            } else {
                BookGrid(books: books)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .dropDestination(for: URL.self) { urls, _ in
            let new = urls.filter { $0.deletingLastPathComponent().standardizedFileURL != model.folder?.standardizedFileURL }
            model.add(new)
            return !new.isEmpty
        } isTargeted: { isDropTarget = $0 }
        .overlay {
            if isDropTarget {
                RoundedRectangle(cornerRadius: 10).strokeBorder(.tint, lineWidth: 3).padding(4).allowsHitTesting(false)
            }
        }
        .navigationTitle(title)
        .navigationSubtitle(books.count == 1 ? "1 book" : "\(books.count) books")
    }

    @ViewBuilder private var empty: some View {
        if !model.query.isEmpty {
            ContentUnavailableView.search(text: model.query)
        } else if model.filter == .all {
            ContentUnavailableView {
                Label("No Books Yet", systemImage: "books.vertical")
            } description: {
                Text("Drop books here, or bring in your calibre library.")
            } actions: {
                Button("Import from calibre…") { chooseCalibre(model) }.disabled(model.job != nil)
            }
        } else {
            ContentUnavailableView("Nothing Here", systemImage: "tray")
        }
    }

    private var title: String {
        switch model.filter {
        case .all, .device, .suggestions: "All Books"
        case .reading: "Reading"
        case .finished: "Finished"
        case .onHold: "On Hold"
        case .unread: "Unread"
        case .duplicates: "Duplicates"
        case .author(let name), .tag(let name), .series(let name): name
        }
    }
}

struct CoverView: View {
    let title: String
    let cover: String?
    var version: Int64 = 0
    var pixels = 400
    @State private var image: NSImage?

    init(book: Book, pixels: Int = 400) {
        self.init(title: book.title, cover: book.cover, version: book.modifiedAt, pixels: pixels)
    }

    init(title: String, cover: String?, version: Int64 = 0, pixels: Int = 400) {
        self.title = title
        self.cover = cover
        self.version = version
        self.pixels = pixels
    }

    var body: some View {
        ZStack {
            if let image {
                Image(nsImage: image).resizable().scaledToFit()
                    .clipShape(RoundedRectangle(cornerRadius: 4))
                    .shadow(color: .black.opacity(0.25), radius: 3, y: 1)
            } else {
                RoundedRectangle(cornerRadius: 4).fill(.quaternary)
                    .aspectRatio(2 / 3, contentMode: .fit)
                    .overlay {
                        Text(title).font(.callout).multilineTextAlignment(.center).lineLimit(5).padding(8)
                    }
            }
        }
        .task(id: "\(cover ?? "")\(version)") {
            guard let cover else { image = nil; return }
            image = await Covers.shared.image(cover, version: version, pixels: pixels)
        }
        .accessibilityLabel(Text("Cover of \(title)"))
    }
}

struct BookGrid: View {
    @Environment(AppModel.self) private var model
    let books: [Book]
    @State private var anchor: Int64?
    @FocusState private var hasFocus: Bool

    var body: some View {
        ScrollView {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 138, maximum: 180), spacing: 18, alignment: .top)], spacing: 20) {
                ForEach(books, id: \.id) { book in
                    cell(book)
                }
            }
            .padding(18)
        }
        .contentShape(Rectangle())
        .onTapGesture { model.selection = [] }
        .focusable()
        .focusEffectDisabled()
        .focused($hasFocus)
        .onKeyPress(.return) { model.openSelected() }
    }

    private func cell(_ book: Book) -> some View {
        let isSelected = model.selection.contains(book.id)
        return VStack(spacing: 6) {
            CoverView(book: book).frame(height: 190, alignment: .bottom)
            VStack(spacing: 1) {
                Text(book.title).font(.callout.weight(.medium)).lineLimit(2).multilineTextAlignment(.center)
                Text(book.authorText).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            ProgressLine(book: book)
        }
        .padding(8)
        .frame(maxWidth: .infinity)
        .background(isSelected ? AnyShapeStyle(.tint.opacity(0.22)) : AnyShapeStyle(.clear), in: RoundedRectangle(cornerRadius: 8))
        .contentShape(Rectangle())
        .gesture(TapGesture(count: 2).onEnded { model.openBook(book) })
        .simultaneousGesture(TapGesture().onEnded { select(book) })
        .draggable(BookID(id: book.id))
        .contextMenu {
            BookActions(model: model, books: isSelected ? model.selectedBooks : [book])
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
    }

    private func select(_ book: Book) {
        hasFocus = true
        let keys = NSEvent.modifierFlags
        if keys.contains(.command) {
            model.selection.formSymmetricDifference([book.id])
        } else if keys.contains(.shift), let from = books.firstIndex(where: { $0.id == anchor }),
                  let to = books.firstIndex(where: { $0.id == book.id }) {
            model.selection = Set(books[min(from, to)...max(from, to)].map(\.id))
            return
        } else {
            model.selection = [book.id]
        }
        anchor = book.id
    }
}

struct ProgressLine: View {
    let book: Book

    var body: some View {
        if book.isMissing {
            Label("File missing", systemImage: "exclamationmark.triangle").font(.caption2).foregroundStyle(.orange)
        } else if book.status == .finished {
            Label("Finished", systemImage: "checkmark.circle.fill").font(.caption2).foregroundStyle(.green)
        } else if let percent = book.percent {
            ProgressView(value: percent, total: 100).controlSize(.mini).help("\(Int(percent.rounded()))% read")
        }
    }
}

struct BookTable: View {
    @Environment(AppModel.self) private var model
    let books: [Book]

    var body: some View {
        @Bindable var model = model
        Table(of: Book.self, selection: $model.selection) {
            TableColumn("Title") { Text($0.title).help($0.title) }.width(min: 160, ideal: 280)
            TableColumn("Authors") { Text($0.authorText) }.width(min: 100, ideal: 170)
            TableColumn("Series") { Text($0.seriesText ?? "") }
            TableColumn("Tags") { Text($0.tags.joined(separator: ", ")) }
            TableColumn("Formats") { Text($0.formats) }.width(ideal: 80)
            TableColumn("Pages") { Text($0.pages.map(String.init) ?? "").monospacedDigit() }.width(ideal: 50)
            TableColumn("Read") { Text($0.percent.map { "\(Int($0.rounded()))%" } ?? "").monospacedDigit() }.width(ideal: 45)
            TableColumn("Status") { Label($0.status.title, systemImage: $0.status.symbol) }.width(ideal: 90)
        } rows: {
            ForEach(books, id: \.id) { TableRow($0).draggable(BookID(id: $0.id)) }
        }
        .contextMenu(forSelectionType: Int64.self) { ids in
            BookActions(model: model, books: books.filter { ids.contains($0.id) })
        } primaryAction: { ids in
            books.filter { ids.contains($0.id) }.prefix(5).forEach(model.openBook)
        }
        .onKeyPress(.return) { model.openSelected() }
    }
}

private extension AppModel {
    func openSelected() -> KeyPress.Result {
        guard !selectedBooks.isEmpty else { return .ignored }
        selectedBooks.prefix(5).forEach(openBook)
        return .handled
    }
}

extension Book: Identifiable {}
