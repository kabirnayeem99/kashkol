import SwiftUI

struct DeviceView: View {
    @Environment(AppModel.self) private var model
    @State private var selection: Set<String> = []
    @State private var confirmDelete = false
    @AppStorage("showAsList") private var showAsList = false

    var body: some View {
        Group {
            if let device = model.device {
                if device.name != nil { connected(device) } else { waiting(device) }
            } else {
                ContentUnavailableView {
                    Label("Wireless Is Off", systemImage: "wifi.slash")
                } description: {
                    Text("Switch it on to let KOReader connect to Kashkol. Quit calibre first, as KOReader would find it instead.")
                } actions: {
                    Button("Switch On Wireless") { Task { await model.startDevice() } }.buttonStyle(.borderedProminent)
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
                Button("Sync Progress") { model.deviceCommand { try $0.syncReading() } }
                Button("Remove…") { confirmDelete = true }.disabled(selection.isEmpty)
                Button("Disconnect") { model.deviceCommand { try $0.ejectDevice() } }
            }
            .disabled(device.phase == .busy)
            .padding(12)
            if let error = device.error {
                Text(error).foregroundStyle(.red).textSelection(.enabled).padding(.horizontal, 12).padding(.bottom, 10)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            Divider()
            Group {
                if showAsList { table(device.books) } else { DeviceGrid(books: device.books, selection: $selection) }
            }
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

    private func table(_ books: [DeviceBook]) -> some View {
        Table(of: DeviceBook.self, selection: $selection) {
            TableColumn("Title") { Text($0.title) }
            TableColumn("Authors") { Text($0.authors.joined(separator: ", ")) }
            TableColumn("Size") { Text($0.size.map { Int64($0).formatted(.byteCount(style: .file)) } ?? "") }.width(ideal: 70)
            TableColumn("In Library") { Image(systemName: $0.bookId == nil ? "minus" : "checkmark") }.width(70)
        } rows: {
            ForEach(books) { TableRow($0) }
        }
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

    var body: some View {
        ScrollView {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 138, maximum: 180), spacing: 18, alignment: .top)], spacing: 20) {
                ForEach(books) { cell($0) }
            }
            .padding(18)
        }
        .contentShape(Rectangle())
        .onTapGesture { selection = [] }
    }

    private func cell(_ book: DeviceBook) -> some View {
        let isSelected = selection.contains(book.id)
        return VStack(spacing: 6) {
            CoverView(title: book.title, cover: book.cover).frame(height: 190, alignment: .bottom)
            VStack(spacing: 1) {
                Text(book.title).font(.callout.weight(.medium)).lineLimit(2).multilineTextAlignment(.center)
                Text(book.authors.joined(separator: ", ")).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            if book.bookId == nil {
                Label("Not in library", systemImage: "questionmark.circle").font(.caption2).foregroundStyle(.secondary)
            }
        }
        .padding(8)
        .frame(maxWidth: .infinity)
        .background(isSelected ? AnyShapeStyle(.tint.opacity(0.22)) : AnyShapeStyle(.clear), in: RoundedRectangle(cornerRadius: 8))
        .contentShape(Rectangle())
        .onTapGesture {
            if NSEvent.modifierFlags.contains(.command) { selection.formSymmetricDifference([book.id]) } else { selection = [book.id] }
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
    }
}

extension DeviceBook: Identifiable { public var id: String { path } }

struct SuggestionsView: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        Group {
            if model.proposals.isEmpty {
                ContentUnavailableView("No Suggestions", systemImage: "sparkles", description: Text("Changes that AI agents suggest wait here until you accept them. See Settings to connect an agent."))
            } else {
                List(model.proposals, id: \.id) { proposal in
                    VStack(alignment: .leading, spacing: 8) {
                        Text(proposal.bookTitle).font(.headline)
                        Text(proposal.reason).foregroundStyle(.secondary)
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
                            Button("Accept") { model.decide([proposal.id], accept: true) }.disabled(!proposal.bookExists)
                            Button("Reject") { model.decide([proposal.id], accept: false) }
                            if !proposal.bookExists { Text("This book was deleted").foregroundStyle(.orange) }
                        }
                    }
                    .padding(.vertical, 8)
                }
                .toolbar {
                    Button("Accept All") { model.decide(model.proposals.filter(\.bookExists).map(\.id), accept: true) }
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
