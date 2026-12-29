import SwiftUI

struct EReaderView: View {
    @Environment(AppModel.self) private var model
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
        // The same size and format as a file of the library is as good as the same file
        let library = Set(model.books.flatMap(\.files).map { "\($0.format) \($0.size)" })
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
                    Table(ereader.books) {
                        TableColumn("Title") { Text($0.title).help($0.url.lastPathComponent) }
                        TableColumn("Format") { Text($0.format.uppercased()) }.width(70)
                        TableColumn("Size") { Text($0.size.formatted(.byteCount(style: .file))) }.width(80)
                        TableColumn("In Library") { Image(systemName: library.contains("\($0.format) \($0.size)") ? "checkmark" : "minus") }.width(70)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .dropDestination(for: BookID.self) { dropped, _ in
                model.send(dropped.map(\.id), to: ereader)
                return true
            }
        }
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
