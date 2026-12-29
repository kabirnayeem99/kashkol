import SwiftUI

/// The books on an e-reader, however it is connected, as covers or a list like the library's
struct EReaderBooks: View {
    @Environment(AppModel.self) private var model
    let books: [EReaderListing]
    let showAsList: Bool
    @Binding var selection: Set<String>
    /// Where the e-reader is a disk, whose files hold the covers of books that are not in the library
    var root: URL?
    var remove: ((Set<String>) -> Void)?
    @FocusState private var hasFocus: Bool

    private static let coverGap: CGFloat = 6
    private static let formatWidth: CGFloat = 60
    private static let sizeWidth: CGFloat = 70
    private static let inLibraryWidth: CGFloat = 70

    var body: some View {
        if showAsList { table } else { grid }
    }

    private var grid: some View {
        KeyedGrid(items: books, selection: $selection, focus: $hasFocus, title: \.title, open: open) { cell($0) }
    }

    private func cell(_ book: EReaderListing) -> some View {
        VStack(spacing: Self.coverGap) {
            CoverView(title: book.title, cover: book.cover, file: book.bookId == nil ? root?.appending(path: book.path) : nil)
                .frame(height: BookGrid.coverHeight, alignment: .bottom)
            VStack(spacing: 1) {
                Text(book.title).font(.callout.weight(.medium)).lineLimit(2).multilineTextAlignment(.center)
                Text(book.authors.joined(separator: ", ")).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            if book.bookId == nil {
                Label("Not in library", systemImage: "questionmark.circle").font(.caption2).foregroundStyle(.secondary)
            }
        }
    }

    private var table: some View {
        Table(of: EReaderListing.self, selection: $selection) {
            TableColumn("Title") { Text($0.title).help($0.path) }
            TableColumn("Authors") { Text($0.authors.joined(separator: ", ")) }
            TableColumn("Format") { Text(($0.path as NSString).pathExtension.uppercased()) }.width(ideal: Self.formatWidth)
            TableColumn("Size") { Text($0.size.map { Int64($0).formatted(.byteCount(style: .file)) } ?? "") }.width(ideal: Self.sizeWidth)
            TableColumn("In Library") { Image(systemName: $0.bookId == nil ? "minus" : "checkmark") }.width(Self.inLibraryWidth)
        } rows: {
            ForEach(books) { TableRow($0) }
        }
        .contextMenu(forSelectionType: String.self) { paths in
            if let remove { Button("Remove from E-reader…") { remove(paths) }.disabled(paths.isEmpty) }
        } primaryAction: { paths in
            open(books.filter { paths.contains($0.id) })
        }
    }

    /// The library's own copy, where there is one
    private func open(_ books: [EReaderListing]) {
        let ids = Set(books.compactMap(\.bookId))
        model.openFromShelf(model.books.filter { ids.contains($0.id) })
    }
}

extension EReaderListing: Identifiable { public var id: String { path } }
