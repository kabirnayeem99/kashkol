import SwiftUI

enum Sheet: Identifiable {
    case edit([Int64]), delete([Int64]), highlights(Int64)
    case modify([Int64]), resizeCover([Int64]), k2pdfopt([Int64])

    var id: String {
        switch self {
        case .edit(let ids): "edit\(ids)"
        case .delete(let ids): "delete\(ids)"
        case .highlights(let id): "highlights\(id)"
        case .modify(let ids): "modify\(ids)"
        case .resizeCover(let ids): "cover\(ids)"
        case .k2pdfopt(let ids): "k2\(ids)"
        }
    }
}

struct ContentView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openWindow) private var openWindow
    @AppStorage("showDetails") private var showDetails = true

    var body: some View {
        @Bindable var model = model
        Group {
            if model.core == nil {
                WelcomeView()
            } else {
                NavigationSplitView {
                    Sidebar().navigationSplitViewColumnWidth(min: 190, ideal: 220)
                } detail: {
                    detail
                        .safeAreaInset(edge: .bottom, spacing: 0) { JobBar() }
                        .inspector(isPresented: $showDetails) {
                            DetailsView().inspectorColumnWidth(min: 260, ideal: 310, max: 460)
                        }
                        .toolbar { MainToolbar(showDetails: $showDetails) }
                }
                .searchable(text: $model.query, placement: .toolbar, prompt: "Title, author, tag or series")
            }
        }
        .alerts(of: model, reader: nil)
        .onAppear { model.showReader = { openWindow(id: "reader", value: $0) } }
        .sheet(item: $model.sheet) { SheetContent(sheet: $0) }
        .background {
            Color.clear.sheet(item: $model.report) { ReportView(report: $0) }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            Task { await model.reloadProposals() }
        }
    }

    @ViewBuilder private var detail: some View {
        switch model.filter {
        case .device: DeviceView()
        case .suggestions: SuggestionsView()
        default: BrowserView()
        }
    }
}

extension View {
    func alerts(of model: AppModel, reader: Int64?) -> some View {
        let alert = Binding(get: { model.alert.flatMap { $0.reader == reader ? $0 : nil } }, set: { model.alert = $0 })
        return self.alert(item: alert) { SwiftUI.Alert(title: Text($0.title), message: Text($0.message)) }
    }
}

private struct SheetContent: View {
    @Environment(AppModel.self) private var model
    let sheet: Sheet

    var body: some View {
        switch sheet {
        case .edit(let ids): EditView(books: model.books.filter { ids.contains($0.id) })
        case .highlights(let id): HighlightsView(id: id)
        case .modify(let ids): ModifyView(books: model.books.filter { ids.contains($0.id) })
        case .resizeCover(let ids): ResizeCoverView(books: model.books.filter { ids.contains($0.id) })
        case .k2pdfopt(let ids): K2View(books: model.books.filter { ids.contains($0.id) })
        case .delete(let ids): DeleteView(ids: ids)
        }
    }
}

struct WelcomeView: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(spacing: 18) {
            Text("کشکول").font(.system(size: 64, weight: .medium))
            Text("Kashkol keeps your books as plain files in one folder.")
                .font(.title3).foregroundStyle(.secondary)
            Button("Choose a Folder for Your Books…") { chooseLibrary(model) }
                .buttonStyle(.borderedProminent).controlSize(.large)
            Text("You can import your calibre library afterwards. It is copied, never changed.")
                .font(.callout).foregroundStyle(.secondary)
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

struct Sidebar: View {
    @Environment(AppModel.self) private var model
    @AppStorage("authorsOpen") private var authorsOpen = true
    @AppStorage("tagsOpen") private var tagsOpen = false
    @AppStorage("seriesOpen") private var seriesOpen = false

    var body: some View {
        @Bindable var model = model
        List(selection: Binding(get: { model.filter }, set: { if let new = $0 { model.filter = new } })) {
            Section("Library") {
                Label("All Books", systemImage: "books.vertical").badge(model.books.count).tag(BrowseFilter.all)
                Label("Reading", systemImage: "book").badge(count(.reading)).tag(BrowseFilter.reading)
                Label("Unread", systemImage: "book.closed").badge(count(.unread)).tag(BrowseFilter.unread)
                Label("Finished", systemImage: "checkmark.circle").badge(count(.finished)).tag(BrowseFilter.finished)
                Label("On Hold", systemImage: "pause.circle").badge(count(.onHold)).tag(BrowseFilter.onHold)
                if !model.duplicateIDs.isEmpty {
                    Label("Duplicates", systemImage: "square.on.square").badge(model.duplicateIDs.count).tag(BrowseFilter.duplicates)
                }
            }
            Section("KOReader") {
                Label(model.device?.name ?? "Device", systemImage: "ipad.landscape")
                    .badge(model.device?.books.count ?? 0)
                    .tag(BrowseFilter.device)
                    .dropDestination(for: BookID.self) { dropped, _ in
                        model.send(dropped.map(\.id))
                        return true
                    }
                Label("AI Suggestions", systemImage: "sparkles").badge(model.proposals.count).tag(BrowseFilter.suggestions)
            }
            facets("Authors", model.authors, $authorsOpen, "person") { .author($0) }
            facets("Series", model.series, $seriesOpen, "square.stack") { .series($0) }
            facets("Tags", model.tags, $tagsOpen, "tag") { .tag($0) }
        }
    }

    private func count(_ status: ReadingStatus) -> Int { model.books.count { $0.status == status } }

    @ViewBuilder private func facets(
        _ title: String, _ values: [FacetCount], _ isOpen: Binding<Bool>, _ symbol: String, filter: @escaping (String) -> BrowseFilter
    ) -> some View {
        if !values.isEmpty {
            Section(title, isExpanded: isOpen) {
                ForEach(values, id: \.value) { item in
                    Label(item.value, systemImage: symbol).badge(Int(item.books)).tag(filter(item.value))
                }
            }
        }
    }
}

struct MainToolbar: ToolbarContent {
    @Environment(AppModel.self) private var model
    @AppStorage("showAsList") private var showAsList = false
    @Binding var showDetails: Bool

    var body: some ToolbarContent {
        @Bindable var model = model
        ToolbarItemGroup(placement: .primaryAction) {
            Button("Add Books", systemImage: "plus") { choose(files: true) { model.add($0) } }
                .help("Add books, or drop them on the window")
            Menu("Tools", systemImage: "wrench.and.screwdriver") { ToolButtons(model: model, books: model.selectedBooks) }
                .help("Tools for the selected books")
            Button("Send to KOReader", systemImage: "paperplane") { model.send(model.selectedBooks.map(\.id)) }
                .disabled(model.selection.isEmpty || !model.deviceIsPresent)
                .help("Send the selected books to KOReader")
            WirelessButton()
            Menu("Sort", systemImage: "arrow.up.arrow.down") {
                Picker("Sort by", selection: $model.sort) {
                    Text("Title").tag(SortField.title)
                    Text("Author").tag(SortField.author)
                    Text("Series").tag(SortField.series)
                    Text("Date Added").tag(SortField.added)
                    Text("Published").tag(SortField.pubdate)
                    Text("Rating").tag(SortField.rating)
                    Text("Last Read").tag(SortField.lastRead)
                    Text("Progress").tag(SortField.percent)
                    Text("Pages").tag(SortField.pages)
                }
                .pickerStyle(.inline)
                Toggle("Descending", isOn: $model.descending)
            }
            Picker("View", selection: $showAsList) {
                Label("Covers", systemImage: "square.grid.2x2").tag(false)
                Label("List", systemImage: "list.bullet").tag(true)
            }
            .pickerStyle(.segmented)
            Button("Details", systemImage: "sidebar.right") { showDetails.toggle() }
        }
    }
}

struct WirelessButton: View {
    @Environment(AppModel.self) private var model

    private var symbol: String {
        if model.device == nil { return "wifi.slash" }
        return model.deviceIsPresent ? "checkmark.icloud" : "wifi"
    }

    private var status: String {
        guard let device = model.device else { return "Wireless is off. Click to let KOReader connect." }
        return device.name.map { "\($0) is connected. Click to switch off." } ?? "Waiting for KOReader. Click to switch off."
    }

    var body: some View {
        Button("Wireless", systemImage: symbol) {
            Task {
                if model.device == nil {
                    await model.startDevice()
                    model.filter = .device
                } else {
                    await model.stopDevice()
                }
            }
        }
        .help(status)
    }
}

struct JobBar: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        if let job = model.job {
            HStack(spacing: 12) {
                if job.total > 0 {
                    ProgressView(value: Double(job.done), total: Double(job.total)).frame(width: 160)
                } else {
                    ProgressView().controlSize(.small)
                }
                Text(job.title).fontWeight(.medium)
                Text(job.current).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                Spacer()
                if job.total > 0 { Text("\(job.done) / \(job.total)").monospacedDigit().foregroundStyle(.secondary) }
                Button(job.isCancelled ? "Stopping…" : "Stop") { job.cancel() }.disabled(job.isCancelled)
            }
            .padding(.horizontal, 16).padding(.vertical, 9)
            .background(.bar)
            .overlay(alignment: .top) { Divider() }
        }
    }
}

struct ReportView: View {
    @Environment(\.dismiss) private var dismiss
    let report: Report

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(report.title).font(.title2.bold())
            Text(report.summary).foregroundStyle(.secondary).textSelection(.enabled)
            if !report.items.isEmpty {
                List(report.items) { item in
                    VStack(alignment: .leading, spacing: 4) {
                        Label(item.title, systemImage: item.symbol).fontWeight(item.lines.isEmpty ? .regular : .medium)
                        ForEach(Array(item.lines.enumerated()), id: \.offset) { _, line in
                            Text(line).font(.callout).foregroundStyle(.secondary).padding(.leading, 26)
                        }
                    }
                    .textSelection(.enabled)
                    .padding(.vertical, 2)
                }
                .frame(minHeight: 160, maxHeight: 420)
            }
            HStack {
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 560)
    }
}
