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
        .navigationSubtitle(!model.hasLoaded ? "" : books.count == 1 ? "1 book" : "\(books.count) books")
    }

    @ViewBuilder private var empty: some View {
        if !model.hasLoaded {
            Color.clear
        } else if !model.query.isEmpty {
            ContentUnavailableView.search(text: model.query)
        } else if model.filter == .all {
            ContentUnavailableView {
                Label { Text("No Books Yet") } icon: { BowlScene(isDragging: isDropTarget) }
            } description: {
                Text("Drop books here, or bring in your calibre library.")
            } actions: {
                Button("Add Books…") { chooseBooks(model) }
                Button("Import from calibre…") { chooseCalibre(model) }.disabled(model.task != nil)
            }
        } else {
            ContentUnavailableView("Nothing Here", systemImage: "tray")
        }
    }

    private var title: String {
        switch model.filter {
        case .all, .koreader, .suggestions, .ereader: "All Books"
        case .reading: "Reading"
        case .finished: "Finished"
        case .setAside: "On Hold"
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
    /// The file of a book in no library, whose cover is taken from inside it
    var file: URL?
    @State private var image: NSImage?

    init(book: Book, pixels: Int = 400) {
        self.init(title: book.title, cover: book.cover, version: book.modifiedAt, pixels: pixels)
    }

    init(title: String, cover: String?, version: Int64 = 0, pixels: Int = 400, file: URL? = nil) {
        self.title = title
        self.cover = cover
        self.version = version
        self.pixels = pixels
        self.file = file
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
        .task(id: "\(cover ?? file?.path ?? "")\(version)") {
            guard let cover else {
                image = if let file { await Covers.shared.image(inside: file, pixels: pixels) } else { nil }
                return
            }
            image = await Covers.shared.image(cover, version: version, pixels: pixels)
        }
        .accessibilityLabel(Text("Cover of \(title)"))
    }
}

struct BookGrid: View {
    static let coverHeight: CGFloat = 190
    @Environment(AppModel.self) private var model
    let books: [Book]
    @AppStorage("showWear") private var showWear = true
    @FocusState private var hasFocus: Bool

    var body: some View {
        @Bindable var model = model
        KeyedGrid(items: books, selection: $model.selection, focus: $hasFocus, title: \.title, open: model.openFromShelf) { cell($0) }
            .blowsDustBySwipe()
            .takesFocus($hasFocus)
    }

    private func cell(_ book: Book) -> some View {
        VStack(spacing: 6) {
            CoverView(book: book).wear(book, in: showWear ? model.folder : nil).modifier(OnShelf(book: book)).frame(height: Self.coverHeight, alignment: .bottom)
            VStack(spacing: 1) {
                Text(book.title).font(.callout.weight(.medium)).lineLimit(2).multilineTextAlignment(.center)
                Text(book.authorText).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            ProgressLine(book: book)
        }
        .frame(maxWidth: .infinity)
        .contentShape(Rectangle())
        .draggable(BookID(id: book.id))
        .contextMenu {
            BookActions(model: model, books: model.selection.contains(book.id) ? model.selectedBooks : [book])
        }
    }
}

extension View {
    /// Books get the keys when the window opens and after a search, but never take them
    /// from the sidebar or a text field otherwise
    func takesFocus(_ focus: FocusState<Bool>.Binding) -> some View { modifier(TakesFocus(focus: focus)) }
}

private struct TakesFocus: ViewModifier {
    @Environment(AppModel.self) private var model
    var focus: FocusState<Bool>.Binding

    func body(content: Content) -> some View {
        content.task(id: model.focusAsked) {
            guard model.focusGiven < model.focusAsked else { return }
            model.focusGiven = model.focusAsked
            focus.wrappedValue = true
        }
    }
}

struct ProgressLine: View {
    let book: Book

    var body: some View {
        if book.isMissing {
            Label("File missing", systemImage: "exclamationmark.triangle").font(.caption2).foregroundStyle(.orange)
        } else if book.status == .finished {
            Label("Finished", systemImage: "checkmark.circle.fill").font(.caption2).foregroundStyle(.green)
        } else if let progress = book.progress {
            ProgressView(value: progress, total: 100).controlSize(.mini).help("\(shownPercent(progress: progress))% read")
        }
    }
}

/// The library sorts, so this only tells it by what
struct SortColumn: SortComparator, Hashable {
    let field: SortBy
    var order: Foundation.SortOrder = .forward

    func compare(_ lhs: Book, _ rhs: Book) -> ComparisonResult { .orderedSame }
}

struct BookTable: View {
    @Environment(AppModel.self) private var model
    let books: [Book]
    @State private var typing = TypeSelect()
    @FocusState private var hasFocus: Bool

    private var order: Binding<[SortColumn]> {
        Binding(get: { [SortColumn(field: model.sort, order: model.descending ? .reverse : .forward)] }, set: { new in
            guard let first = new.first else { return }
            (model.sort, model.descending) = (first.field, first.order == .reverse)
        })
    }

    var body: some View {
        @Bindable var model = model
        ScrollViewReader { scroll in
            Table(of: Book.self, selection: $model.selection, sortOrder: order) {
                TableColumn("Title", sortUsing: SortColumn(field: .title)) { book in
                    Text(book.title).help(book.title).frame(maxWidth: .infinity, alignment: .leading).background(ShelfAnchor(id: book.id, isRow: true))
                }.width(min: 160, ideal: 280)
                TableColumn("Authors", sortUsing: SortColumn(field: .author)) { Text($0.authorText) }.width(min: 100, ideal: 170)
                TableColumn("Series", sortUsing: SortColumn(field: .series)) { Text($0.seriesText ?? "") }
                TableColumn("Tags") { Text($0.tags.joined(separator: ", ")) }
                TableColumn("Formats") { Text($0.formats) }.width(ideal: 80)
                TableColumn("Pages", sortUsing: SortColumn(field: .pages)) { Text($0.pages.map(String.init) ?? "").monospacedDigit() }.width(ideal: 50)
                TableColumn("Read so far", sortUsing: SortColumn(field: .progress)) { Text($0.progress.map { "\(shownPercent(progress: $0))%" } ?? "").monospacedDigit() }.width(ideal: 75)
                TableColumn("Reading Status") { Label($0.status.title, systemImage: $0.status.symbol) }.width(ideal: 90)
            } rows: {
                ForEach(books, id: \.id) { TableRow($0).draggable(BookID(id: $0.id)) }
            }
            .contextMenu(forSelectionType: Int64.self) { ids in
                BookActions(model: model, books: books.filter { ids.contains($0.id) })
            } primaryAction: { ids in
                model.openFromShelf(books.filter { ids.contains($0.id) })
            }
            .focused($hasFocus)
            .onKeyPress(.return) {
                guard !model.selectedBooks.isEmpty else { return .ignored }
                model.openFromShelf(model.selectedBooks)
                return .handled
            }
            .onKeyPress(phases: .down) { press in
                guard press.isTyping else { return .ignored }
                if let index = typing.type(press.characters, titles: books.map(\.title)) {
                    model.selection = [books[index].id]
                    scroll.scrollTo(books[index].id)
                }
                return .handled
            }
            .takesFocus($hasFocus)
        }
    }
}

extension Book: Identifiable {}
