import SwiftUI

struct EReaderView: View {
    @Environment(AppModel.self) private var model
    @AppStorage("showAsList") private var showAsList = false
    @State private var selection: Set<String> = []
    let root: URL

    var body: some View {
        Group {
            if let ereader = model.ereaders.list.first(where: { $0.root == root }) {
                connected(ereader)
                    .navigationTitle(ereader.name)
                    .navigationSubtitle(ereader.freeSpace.map { "\($0.formatted(.byteCount(style: .file))) free" } ?? "")
            } else {
                ContentUnavailableView("Not Connected", systemImage: "externaldrive.badge.xmark", description: Text("Plug the e-reader in again."))
                    .navigationTitle("E-reader")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func connected(_ ereader: EReader) -> some View {
        let books = model.usbListings[ereader.root] ?? ereader.plainListings
        return VStack(spacing: 0) {
            HStack(spacing: 12) {
                Text(ereader.books.isEmpty ? "No books yet" : "\(amount(ereader.books.count)) on \(ereader.name)").lineLimit(1)
                if let count = model.takenOver[ereader.root], count > 0 {
                    Text("Reading progress of \(amount(count)) updated").foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer()
                Button("Show in Finder") { NSWorkspace.shared.open(ereader.booksFolder) }
                Button("Eject", systemImage: "eject") { model.eject(ereader) }.disabled(model.task != nil)
            }
            .padding(12)
            Divider()
            Group {
                if ereader.books.isEmpty {
                    ContentUnavailableView("Drag Books Here", systemImage: "books.vertical", description: Text("Or choose Send to \(ereader.name) in the Book menu."))
                } else {
                    EReaderBooks(books: books, showAsList: showAsList, selection: $selection, root: ereader.root)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .dropDestination(for: BookID.self) { dropped, _ in
                model.send(dropped.map(\.id), to: ereader)
                return true
            }
        }
        .task(id: ereader.books) { await model.identifyBooks(on: ereader) }
    }
}

struct EReaderRows: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        ForEach(model.ereaders.list) { ereader in
            Label(ereader.name, systemImage: "externaldrive")
                .badge(ereader.books.count)
                .tag(LibraryFilter.ereader(ereader.root))
                .dropDestination(for: BookID.self) { dropped, _ in
                    model.send(dropped.map(\.id), to: ereader)
                    return true
                }
                .contextMenu { Button("Eject") { model.eject(ereader) }.disabled(model.task != nil) }
        }
    }
}
