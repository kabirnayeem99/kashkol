import SwiftUI

struct EReaderConnectionView: View {
    @Environment(AppModel.self) private var model
    @State private var selection: Set<String> = []
    @State private var confirmDelete = false
    @AppStorage("showAsList") private var showAsList = false
    @AppStorage("sshHost") private var host = ""

    var body: some View {
        Group {
            if let connection = model.connection {
                if connection.name != nil { connected(connection) } else if connection.overSsh { reaching(connection) } else { waiting(connection) }
            } else {
                ContentUnavailableView {
                    Label("Not Connected", systemImage: "wifi.slash")
                } description: {
                    Text("With Wireless on, KOReader connects to Kashkol from its calibre menu. Quit calibre first, as KOReader would find it instead.\n\nWith SSH, Kashkol connects to KOReader, which only needs its SSH server on.")
                } actions: {
                    HStack {
                        Button("Switch On Wireless") { Task { await model.startWireless() } }
                        if host.isEmpty {
                            SettingsLink { Text("Set Up SSH…") }
                        } else {
                            Button("Connect by SSH") { Task { await model.startSSH() } }
                        }
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .navigationTitle(model.connection?.name ?? "KOReader")
        .navigationSubtitle(model.connection?.freeSpace.map { "\(Int64($0).formatted(.byteCount(style: .file))) free" } ?? "")
    }

    private func waiting(_ connection: ConnectionState) -> some View {
        ContentUnavailableView {
            Label("Waiting for KOReader", systemImage: "wifi")
        } description: {
            VStack(spacing: 8) {
                Text("On your e-reader, open the calibre menu in KOReader and connect to the wireless server. Both have to be on the same Wi-Fi.")
                if connection.otherProgram {
                    Label("Another program, probably calibre, is answering KOReader. Quit it, then switch Wireless off and on.", systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.orange)
                }
                Text("If it does not find Kashkol, enter this address in KOReader: \(localAddress() ?? "the address of this Mac"), port \(String(connection.port ?? 9090)).").font(.callout).textSelection(.enabled)
                if let error = connection.error { Text(error).foregroundStyle(.red) }
            }
        }
    }

    private func reaching(_ connection: ConnectionState) -> some View {
        ContentUnavailableView {
            Label(connection.error == nil ? "Connecting to \(host)" : "Not Connected Yet", systemImage: "wifi")
        } description: {
            VStack(spacing: 8) {
                if let error = connection.error {
                    Text(error.prefix(1).uppercased() + error.dropFirst() + ".").foregroundStyle(.red).textSelection(.enabled)
                } else {
                    ProgressView().controlSize(.small)
                }
            }
        } actions: {
            HStack {
                Button("Stop") { Task { await model.stopEreader() } }.keyboardShortcut(.cancelAction)
                if connection.error != nil {
                    SettingsLink { Text("Settings…") }
                    Button("Try Again") { Task { await model.startSSH() } }.keyboardShortcut(.defaultAction)
                }
            }
        }
    }

    private func connected(_ connection: ConnectionState) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                if connection.phase == .busy {
                    if let progress = connection.progress { ProgressView(value: progress).frame(width: 140) } else { ProgressView().controlSize(.small) }
                    Text(connection.activity).lineLimit(1)
                } else if let report = connection.lastProgressReport {
                    Label(summary(report), systemImage: "checkmark.circle").lineLimit(2)
                        .help((report.updated + report.problems).joined(separator: "\n"))
                }
                Spacer()
                Group {
                    Button("Get Reading Progress") { model.ereaderCommand { try $0.readProgress() } }
                    Button("Remove…") { confirmDelete = true }.disabled(selection.isEmpty)
                }
                .disabled(connection.phase == .busy)
                if connection.overSsh {
                    backupMenu(connection)
                    // Also in the middle of something, as it may be waiting for a sleeping e-reader
                    Button("Disconnect") { Task { await model.stopEreader() } }
                } else {
                    Button("Disconnect") { model.ereaderCommand { try $0.ejectEreader() } }.disabled(connection.phase == .busy)
                }
            }
            .padding(12)
            if let error = connection.error {
                Text(error).foregroundStyle(.red).textSelection(.enabled).padding(.horizontal, 12).padding(.bottom, 10)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            Divider()
            Group {
                if showAsList { table(connection.books) } else { EReaderGrid(books: connection.books, selection: $selection, open: open) }
            }
            .onDeleteCommand { if !selection.isEmpty, connection.phase != .busy { confirmDelete = true } }
            .dropDestination(for: BookID.self) { dropped, _ in
                model.send(dropped.map(\.id))
                return true
            }
        }
        .confirmationDialog("Remove \(amount(selection.count)) from the e-reader?", isPresented: $confirmDelete) {
            Button("Remove", role: .destructive) {
                let paths = Array(selection)
                selection = []
                model.ereaderCommand { try $0.removeFromEreader(paths: paths) }
            }
        } message: {
            Text("They stay in your library.")
        }
    }

    private func backupMenu(_ connection: ConnectionState) -> some View {
        Menu("Backup") {
            Button("Back Up Now") { model.ereaderCommand { try $0.backUpEreader() } }.disabled(connection.phase == .busy)
            if let backup = connection.lastBackup {
                Button("Show in Finder") {
                    NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: backup.folder)])
                }
                Divider()
                Text("Last backup: \(Date(timeIntervalSince1970: TimeInterval(backup.madeAt)).formatted(date: .abbreviated, time: .shortened))")
                if !backup.problems.isEmpty {
                    Text(backup.problems.count == 1 ? "1 file could not be copied" : "\(backup.problems.count) files could not be copied")
                    ForEach(backup.problems.prefix(10), id: \.self) { Text($0) }
                }
            }
        }
        .fixedSize()
        .help("KOReader’s settings, reading progress, highlights and statistics, copied to this Mac once a day")
    }

    private func table(_ books: [EReaderListing]) -> some View {
        Table(of: EReaderListing.self, selection: $selection) {
            TableColumn("Title") { Text($0.title) }
            TableColumn("Authors") { Text($0.authors.joined(separator: ", ")) }
            TableColumn("Size") { Text($0.size.map { Int64($0).formatted(.byteCount(style: .file)) } ?? "") }.width(ideal: 70)
            TableColumn("In Library") { Image(systemName: $0.bookId == nil ? "minus" : "checkmark") }.width(70)
        } rows: {
            ForEach(books) { TableRow($0) }
        }
        .contextMenu(forSelectionType: String.self) { paths in
            Button("Remove from E-reader…") {
                selection = paths
                confirmDelete = true
            }
            .disabled(paths.isEmpty)
        } primaryAction: { paths in
            open(books.filter { paths.contains($0.id) })
        }
    }

    /// The library's own copy, where there is one
    private func open(_ books: [EReaderListing]) {
        let ids = Set(books.compactMap(\.bookId))
        model.openFromShelf(model.books.filter { ids.contains($0.id) })
    }

    private func summary(_ report: ProgressReport) -> String {
        var parts = ["\(amount(report.updated.count)) with new progress"]
        if report.withoutProgress > 0 { parts.append("\(report.withoutProgress) not opened yet") }
        if report.unknown > 0 { parts.append("\(report.unknown) not in the library") }
        if !report.problems.isEmpty { parts.append("\(report.problems.count) could not be read") }
        return parts.joined(separator: ", ")
    }
}

private struct EReaderGrid: View {
    let books: [EReaderListing]
    @Binding var selection: Set<String>
    let open: ([EReaderListing]) -> Void
    @FocusState private var hasFocus: Bool

    var body: some View {
        KeyedGrid(items: books, selection: $selection, focus: $hasFocus, title: \.title, open: open) { cell($0) }
    }

    private func cell(_ book: EReaderListing) -> some View {
        VStack(spacing: 6) {
            CoverView(title: book.title, cover: book.cover).frame(height: 190, alignment: .bottom)
            VStack(spacing: 1) {
                Text(book.title).font(.callout.weight(.medium)).lineLimit(2).multilineTextAlignment(.center)
                Text(book.authors.joined(separator: ", ")).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            if book.bookId == nil {
                Label("Not in library", systemImage: "questionmark.circle").font(.caption2).foregroundStyle(.secondary)
            }
        }
    }
}

extension EReaderListing: Identifiable { public var id: String { path } }

struct SuggestionsView: View {
    @Environment(AppModel.self) private var model
    @State private var selected: String?
    @State private var asksAboutAll = false

    /// Goes on to the next one, so that they can be decided one after the other
    private func decide(_ id: String?, accept: Bool) -> KeyPress.Result {
        guard let id, let index = model.suggestions.firstIndex(where: { $0.id == id }), !accept || model.suggestions[index].bookExists else { return .ignored }
        selected = (model.suggestions.dropFirst(index + 1).first ?? model.suggestions.prefix(index).last)?.id
        model.decide([id], accept: accept)
        return .handled
    }

    var body: some View {
        Group {
            if model.suggestions.isEmpty {
                ContentUnavailableView("No Suggestions", systemImage: "sparkles", description: Text("Changes that AI agents suggest wait here until you accept them. See Settings to connect an agent."))
            } else {
                List(model.suggestions, id: \.id, selection: $selected) { suggestion in
                    VStack(alignment: .leading, spacing: 8) {
                        Text(suggestion.bookTitle).font(.headline)
                        Text(suggestion.reason).foregroundStyle(.secondary)
                        if let address = suggestion.hardcoverUrl, let url = URL(string: address) {
                            HStack {
                                Text("This book on Hardcover:")
                                Link(address, destination: url)
                            }
                        }
                        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 5) {
                            ForEach(suggestion.changes, id: \.field) { change in
                                GridRow {
                                    Text(change.field).foregroundStyle(.secondary)
                                    Text(change.before.isEmpty ? "Empty" : change.before).strikethrough().foregroundStyle(.secondary).lineLimit(4)
                                    Image(systemName: "arrow.right").foregroundStyle(.secondary)
                                    Text(change.after.isEmpty ? "Empty" : change.after).lineLimit(8)
                                }
                            }
                        }
                        .textSelection(.enabled)
                        HStack {
                            Button("Accept") { _ = decide(suggestion.id, accept: true) }.disabled(!suggestion.bookExists).help("Return")
                            Button("Reject") { _ = decide(suggestion.id, accept: false) }.help("Delete")
                            if !suggestion.bookExists { Text("This book was deleted").foregroundStyle(.orange) }
                        }
                    }
                    .padding(.vertical, 8)
                }
                .onKeyPress(.return) { decide(selected, accept: true) }
                .onDeleteCommand { _ = decide(selected, accept: false) }
                .toolbar { Button("Accept All") { asksAboutAll = true } }
                .confirmationDialog("Accept all \(model.suggestions.count { $0.bookExists }) suggestions?", isPresented: $asksAboutAll) {
                    Button("Accept All") { model.decide(model.suggestions.filter(\.bookExists).map(\.id), accept: true) }
                } message: {
                    Text("The details of these books change at once.")
                }
            }
        }
        .navigationTitle("AI Suggestions")
        .task {
            while !Task.isCancelled {
                await model.reloadSuggestions()
                try? await Task.sleep(for: .seconds(3))
            }
        }
    }
}
