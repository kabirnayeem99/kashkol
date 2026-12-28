import SwiftUI

struct DeviceView: View {
    @Environment(AppModel.self) private var model
    @State private var selection: Set<String> = []
    @State private var confirmDelete = false
    @AppStorage("showAsList") private var showAsList = false
    @AppStorage("sshHost") private var host = ""

    var body: some View {
        Group {
            if let device = model.device {
                if device.name != nil { connected(device) } else if device.overSsh { reaching(device) } else { waiting(device) }
            } else {
                ContentUnavailableView {
                    Label("Not Connected", systemImage: "wifi.slash")
                } description: {
                    Text("With Wireless on, KOReader connects to Kashkol from its calibre menu. Quit calibre first, as KOReader would find it instead.\n\nWith SSH, Kashkol connects to KOReader, which only needs its SSH server on.")
                } actions: {
                    HStack {
                        Button("Switch On Wireless") { Task { await model.startDevice() } }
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
        .navigationTitle(model.device?.name ?? "KOReader")
        .navigationSubtitle(model.device?.freeSpace.map { "\(Int64($0).formatted(.byteCount(style: .file))) free" } ?? "")
    }

    private func waiting(_ device: DeviceState) -> some View {
        ContentUnavailableView {
            Label("Waiting for KOReader", systemImage: "wifi")
        } description: {
            VStack(spacing: 8) {
                Text("On your e-reader, open the calibre menu in KOReader and connect to the wireless server. Both have to be on the same Wi-Fi.")
                if device.otherProgram {
                    Label("Another program, probably calibre, is answering KOReader. Quit it, then switch Wireless off and on.", systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.orange)
                }
                Text("If it does not find Kashkol, enter this address in KOReader: \(localAddress() ?? "the address of this Mac"), port \(String(device.port ?? 9090)).").font(.callout).textSelection(.enabled)
                if let error = device.error { Text(error).foregroundStyle(.red) }
            }
        }
    }

    private func reaching(_ device: DeviceState) -> some View {
        ContentUnavailableView {
            Label(device.error == nil ? "Connecting to \(host)" : "Not Connected Yet", systemImage: "wifi")
        } description: {
            VStack(spacing: 8) {
                if let error = device.error {
                    Text(error.prefix(1).uppercased() + error.dropFirst() + ".").foregroundStyle(.red).textSelection(.enabled)
                } else {
                    ProgressView().controlSize(.small)
                }
            }
        } actions: {
            HStack {
                Button("Stop") { Task { await model.stopDevice() } }.keyboardShortcut(.cancelAction)
                if device.error != nil {
                    SettingsLink { Text("Settings…") }
                    Button("Try Again") { Task { await model.startSSH() } }.keyboardShortcut(.defaultAction)
                }
            }
        }
    }

    private func connected(_ device: DeviceState) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                if device.phase == .busy {
                    if let progress = device.progress { ProgressView(value: progress).frame(width: 140) } else { ProgressView().controlSize(.small) }
                    Text(device.activity).lineLimit(1)
                } else if let sync = device.lastSync {
                    Label(summary(sync), systemImage: "checkmark.circle").lineLimit(2)
                        .help((sync.updated + sync.problems).joined(separator: "\n"))
                }
                Spacer()
                Group {
                    Button("Sync Progress") { model.deviceCommand { try $0.syncReading() } }
                    Button("Remove…") { confirmDelete = true }.disabled(selection.isEmpty)
                }
                .disabled(device.phase == .busy)
                if device.overSsh {
                    backupMenu(device)
                    // Also in the middle of something, as it may be waiting for a sleeping e-reader
                    Button("Disconnect") { Task { await model.stopDevice() } }
                } else {
                    Button("Disconnect") { model.deviceCommand { try $0.ejectDevice() } }.disabled(device.phase == .busy)
                }
            }
            .padding(12)
            if let error = device.error {
                Text(error).foregroundStyle(.red).textSelection(.enabled).padding(.horizontal, 12).padding(.bottom, 10)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            Divider()
            Group {
                if showAsList { table(device.books) } else { DeviceGrid(books: device.books, selection: $selection, open: open) }
            }
            .onDeleteCommand { if !selection.isEmpty, device.phase != .busy { confirmDelete = true } }
            .dropDestination(for: BookID.self) { dropped, _ in
                model.send(dropped.map(\.id))
                return true
            }
        }
        .confirmationDialog("Remove \(amount(selection.count)) from the device?", isPresented: $confirmDelete) {
            Button("Remove", role: .destructive) {
                let paths = Array(selection)
                selection = []
                model.deviceCommand { try $0.deleteFromDevice(paths: paths) }
            }
        } message: {
            Text("They stay in your library.")
        }
    }

    private func backupMenu(_ device: DeviceState) -> some View {
        Menu("Backup") {
            Button("Back Up Now") { model.deviceCommand { try $0.backUpDevice() } }.disabled(device.phase == .busy)
            if let backup = device.lastBackup {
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

    private func table(_ books: [DeviceBook]) -> some View {
        Table(of: DeviceBook.self, selection: $selection) {
            TableColumn("Title") { Text($0.title) }
            TableColumn("Authors") { Text($0.authors.joined(separator: ", ")) }
            TableColumn("Size") { Text($0.size.map { Int64($0).formatted(.byteCount(style: .file)) } ?? "") }.width(ideal: 70)
            TableColumn("In Library") { Image(systemName: $0.bookId == nil ? "minus" : "checkmark") }.width(70)
        } rows: {
            ForEach(books) { TableRow($0) }
        }
        .contextMenu(forSelectionType: String.self) { paths in
            Button("Remove from Device…") {
                selection = paths
                confirmDelete = true
            }
            .disabled(paths.isEmpty)
        } primaryAction: { paths in
            open(books.filter { paths.contains($0.id) })
        }
    }

    /// The library's own copy, where there is one
    private func open(_ books: [DeviceBook]) {
        let ids = Set(books.compactMap(\.bookId))
        model.openFromShelf(model.books.filter { ids.contains($0.id) })
    }

    private func summary(_ sync: SyncSummary) -> String {
        var parts = ["\(amount(sync.updated.count)) with new progress"]
        if sync.withoutProgress > 0 { parts.append("\(sync.withoutProgress) not opened yet") }
        if sync.unknown > 0 { parts.append("\(sync.unknown) not in the library") }
        if !sync.problems.isEmpty { parts.append("\(sync.problems.count) could not be read") }
        return parts.joined(separator: ", ")
    }
}

private struct DeviceGrid: View {
    let books: [DeviceBook]
    @Binding var selection: Set<String>
    let open: ([DeviceBook]) -> Void
    @FocusState private var hasFocus: Bool

    var body: some View {
        KeyedGrid(items: books, selection: $selection, focus: $hasFocus, title: \.title, open: open) { cell($0) }
    }

    private func cell(_ book: DeviceBook) -> some View {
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

extension DeviceBook: Identifiable { public var id: String { path } }

struct SuggestionsView: View {
    @Environment(AppModel.self) private var model
    @State private var selected: String?
    @State private var asksAboutAll = false

    /// Goes on to the next one, so that they can be decided one after the other
    private func decide(_ id: String?, accept: Bool) -> KeyPress.Result {
        guard let id, let index = model.proposals.firstIndex(where: { $0.id == id }), !accept || model.proposals[index].bookExists else { return .ignored }
        selected = (model.proposals.dropFirst(index + 1).first ?? model.proposals.prefix(index).last)?.id
        model.decide([id], accept: accept)
        return .handled
    }

    var body: some View {
        Group {
            if model.proposals.isEmpty {
                ContentUnavailableView("No Suggestions", systemImage: "sparkles", description: Text("Changes that AI agents suggest wait here until you accept them. See Settings to connect an agent."))
            } else {
                List(model.proposals, id: \.id, selection: $selected) { proposal in
                    VStack(alignment: .leading, spacing: 8) {
                        Text(proposal.bookTitle).font(.headline)
                        Text(proposal.reason).foregroundStyle(.secondary)
                        if let address = proposal.hardcoverUrl, let url = URL(string: address) {
                            HStack {
                                Text("This book on Hardcover:")
                                Link(address, destination: url)
                            }
                        }
                        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 12, verticalSpacing: 5) {
                            ForEach(proposal.changes, id: \.field) { change in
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
                            Button("Accept") { _ = decide(proposal.id, accept: true) }.disabled(!proposal.bookExists).help("Return")
                            Button("Reject") { _ = decide(proposal.id, accept: false) }.help("Delete")
                            if !proposal.bookExists { Text("This book was deleted").foregroundStyle(.orange) }
                        }
                    }
                    .padding(.vertical, 8)
                }
                .onKeyPress(.return) { decide(selected, accept: true) }
                .onDeleteCommand { _ = decide(selected, accept: false) }
                .toolbar { Button("Accept All") { asksAboutAll = true } }
                .confirmationDialog("Accept all \(model.proposals.count { $0.bookExists }) suggestions?", isPresented: $asksAboutAll) {
                    Button("Accept All") { model.decide(model.proposals.filter(\.bookExists).map(\.id), accept: true) }
                } message: {
                    Text("The details of these books change at once.")
                }
            }
        }
        .navigationTitle("AI Suggestions")
        .task {
            while !Task.isCancelled {
                await model.reloadProposals()
                try? await Task.sleep(for: .seconds(3))
            }
        }
    }
}
