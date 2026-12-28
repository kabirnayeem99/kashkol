import SwiftUI

struct EReaderView: View {
    @Environment(AppModel.self) private var model
    let root: URL

    var body: some View {
        Group {
            if let reader = model.ereaders.list.first(where: { $0.root == root }) {
                connected(reader)
                    .navigationTitle(reader.name)
                    .navigationSubtitle(reader.freeSpace.map { "\($0.formatted(.byteCount(style: .file))) free" } ?? "")
            } else {
                ContentUnavailableView("Not Connected", systemImage: "externaldrive.badge.xmark", description: Text("Plug the e-reader in again."))
                    .navigationTitle("E-reader")
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func connected(_ reader: EReader) -> some View {
        // The same size and format as a file of the library is as good as the same file
        let library = Set(model.books.flatMap(\.files).map { "\($0.format) \($0.size)" })
        return VStack(spacing: 0) {
            HStack(spacing: 12) {
                Text(reader.books.isEmpty ? "No books yet" : "\(amount(reader.books.count)) on \(reader.name)").lineLimit(1)
                if let count = model.takenOver[reader.root], count > 0 {
                    Text("Reading progress of \(amount(count)) updated").foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer()
                Button("Show in Finder") { NSWorkspace.shared.open(reader.booksFolder) }
                Button("Eject", systemImage: "eject") { model.eject(reader) }.disabled(model.job != nil)
            }
            .padding(12)
            Divider()
            Group {
                if reader.books.isEmpty {
                    ContentUnavailableView("Drag Books Here", systemImage: "books.vertical", description: Text("Or choose Send to \(reader.name) in the Book menu."))
                } else {
                    Table(reader.books) {
                        TableColumn("Title") { Text($0.title).help($0.url.lastPathComponent) }
                        TableColumn("Format") { Text($0.format.uppercased()) }.width(70)
                        TableColumn("Size") { Text($0.size.formatted(.byteCount(style: .file))) }.width(80)
                        TableColumn("In Library") { Image(systemName: library.contains("\($0.format) \($0.size)") ? "checkmark" : "minus") }.width(70)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .dropDestination(for: BookID.self) { dropped, _ in
                model.send(dropped.map(\.id), to: reader)
                return true
            }
        }
    }
}

struct EReaderRows: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        ForEach(model.ereaders.list) { reader in
            Label(reader.name, systemImage: "externaldrive")
                .badge(reader.books.count)
                .tag(BrowseFilter.ereader(reader.root))
                .dropDestination(for: BookID.self) { dropped, _ in
                    model.send(dropped.map(\.id), to: reader)
                    return true
                }
                .contextMenu { Button("Eject") { model.eject(reader) }.disabled(model.job != nil) }
        }
    }
}
