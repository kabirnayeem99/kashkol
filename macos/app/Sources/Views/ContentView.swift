import SwiftUI

enum Sheet: Identifiable {
    case edit([Int64]), delete([Int64]), highlights(Int64)
    case cleanUp([Int64]), resizeCover([Int64]), k2pdfopt([Int64])

    var id: String {
        switch self {
        case .edit(let ids): "edit\(ids)"
        case .delete(let ids): "delete\(ids)"
        case .highlights(let id): "highlights\(id)"
        case .cleanUp(let ids): "cleanUp\(ids)"
        case .resizeCover(let ids): "cover\(ids)"
        case .k2pdfopt(let ids): "k2\(ids)"
        }
    }
}

struct ContentView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openWindow) private var openWindow
    @AppStorage("showDetails") private var showDetails = true
    @State private var isSearching = false
    @FocusState private var typesSearch: Bool

    var body: some View {
        @Bindable var model = model
        Group {
            if model.core == nil {
                if model.isStarting { Color.clear } else { WelcomeView() }
            } else {
                NavigationSplitView {
                    Sidebar().navigationSplitViewColumnWidth(min: 190, ideal: 220)
                } detail: {
                    detail
                        .safeAreaInset(edge: .bottom, spacing: 0) { TaskBar() }
                        .inspector(isPresented: $showDetails) {
                            DetailsView().inspectorColumnWidth(min: 260, ideal: 310, max: 460)
                        }
                        .toolbar { MainToolbar(showDetails: $showDetails) }
                }
                .searchable(
                    text: $model.query, isPresented: $isSearching, placement: .toolbar,
                    prompt: model.searchScope == .library ? "Title, author, tag or series" : "Words in your books"
                )
                .searchScopes($model.searchScope, activation: .onSearchPresentation) {
                    Text("Library").tag(SearchScope.library)
                    Text("Inside Books").tag(SearchScope.inside)
                }
                .searchFocused($typesSearch)
                .onSubmit(of: .search) { Task { await model.goToResults() } }
                .onChange(of: model.searchAsked) { (isSearching, typesSearch) = (true, true) }
                .onChange(of: isSearching) { if !isSearching, model.query.isEmpty { model.searchScope = .library } }
            }
        }
        .alerts(of: model, reader: nil)
        .onAppear { model.showReader = { openWindow(id: "reader", value: $0) } }
        .sheet(item: $model.sheet) { SheetContent(sheet: $0) }
        .background {
            Color.clear.sheet(item: $model.report) { ReportView(report: $0) }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            Task { await model.reloadSuggestions() }
        }
    }

    @ViewBuilder private var detail: some View {
        if model.searchScope == .inside {
            InsideView()
        } else {
            switch model.filter {
            case .koreader: EReaderConnectionView()
            case .suggestions: SuggestionsView()
            case .ereader(let root): EReaderView(root: root).id(root)
            default: BrowserView()
            }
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
        case .cleanUp(let ids): CleanUpView(books: model.books.filter { ids.contains($0.id) })
        case .resizeCover(let ids): ResizeCoverView(books: model.books.filter { ids.contains($0.id) })
        case .k2pdfopt(let ids): K2View(books: model.books.filter { ids.contains($0.id) })
        case .delete(let ids): DeleteView(ids: ids)
        }
    }
}

struct WelcomeView: View {
    @Environment(AppModel.self) private var model
    @State private var firstTime: Bool?
    @State private var isDragging = false

    var body: some View {
        VStack(spacing: 18) {
            BowlScene(picture: "bowl-plain", isDragging: isDragging).padding(.bottom, -14)
            if let firstTime { WrittenName(write: firstTime, height: 76) } else { Color.clear.frame(height: 76) }
            Text("Kashkol keeps your books as plain files in one folder.")
                .font(.title3).foregroundStyle(.secondary)
            Button("Choose a Folder for Your Books…") { chooseLibrary(model) }
                .buttonStyle(.borderedProminent).controlSize(.large).keyboardShortcut(.defaultAction)
            Text("You can import your calibre library afterwards. It is copied, never changed.")
                .font(.callout).foregroundStyle(.secondary)
        }
        .padding(.horizontal, 40)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(DragWatcher(isDragging: $isDragging))
        .onAppear { if firstTime == nil { firstTime = WrittenName.takeFirstTime() } }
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
                Label("All Books", systemImage: "books.vertical").badge(model.books.count).tag(LibraryFilter.all)
                Label("Reading", systemImage: "book").badge(count(.reading)).tag(LibraryFilter.reading)
                Label("Unread", systemImage: "book.closed").badge(count(.unread)).tag(LibraryFilter.unread)
                Label("Finished", systemImage: "checkmark.circle").badge(count(.finished)).tag(LibraryFilter.finished)
                Label("On Hold", systemImage: "pause.circle").badge(count(.setAside)).tag(LibraryFilter.setAside)
                if !model.duplicateIDs.isEmpty {
                    Label("Duplicates", systemImage: "square.on.square").badge(model.duplicateIDs.count).tag(LibraryFilter.duplicates)
                }
                Label("AI Suggestions", systemImage: "sparkles").badge(model.suggestions.count).tag(LibraryFilter.suggestions)
            }
            if hasEReaders {
                Section("E-readers") {
                    if showsKOReader {
                        Label(model.connection?.name ?? "KOReader", systemImage: "ipad.landscape")
                            .badge(model.connection?.books.count ?? 0)
                            .tag(LibraryFilter.koreader)
                            .dropDestination(for: BookID.self) { dropped, _ in
                                model.send(dropped.map(\.id))
                                return true
                            }
                    }
                    EReaderRows()
                }
            }
            groupSection("Authors", model.authors, $authorsOpen, "person") { .author($0) }
            groupSection("Series", model.series, $seriesOpen, "square.stack") { .series($0) }
            groupSection("Tags", model.tags, $tagsOpen, "tag") { .tag($0) }
        }
    }

    private var showsKOReader: Bool { model.ereaderIsPresent || model.filter == .koreader }
    private var hasEReaders: Bool { showsKOReader || !model.ereaders.list.isEmpty }

    private func count(_ status: ReadingStatus) -> Int { model.books.count { $0.status == status } }

    @ViewBuilder private func groupSection(
        _ title: String, _ values: [BookGroupCount], _ isOpen: Binding<Bool>, _ symbol: String, filter: @escaping (String) -> LibraryFilter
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
            Button("Add Books", systemImage: "plus") { chooseBooks(model) }
                .help("Add books, or drop them on the window")
            SearchHelpButton()
            Menu("Tools", systemImage: "wrench.and.screwdriver") { ToolButtons(model: model, books: model.selectedBooks) }
                .help("Tools for the selected books")
            Button("Send to KOReader", systemImage: "paperplane") { model.send(model.selectedBooks.map(\.id)) }
                .disabled(model.selection.isEmpty || !model.ereaderIsPresent)
                .help("Send the selected books to KOReader")
            WirelessButton()
            Menu("Sort", systemImage: "arrow.up.arrow.down") {
                SortChoices(model: model)
            }
            .help("Sort the books")
            Picker("View", selection: $showAsList) {
                Label("Covers", systemImage: "square.grid.2x2").tag(false)
                Label("List", systemImage: "list.bullet").tag(true)
            }
            .pickerStyle(.segmented)
            .help("Covers or a list")
            Button("Details", systemImage: "sidebar.right") { showDetails.toggle() }
                .help(showDetails ? "Hide the details" : "Show the details")
        }
    }
}

struct WirelessButton: View {
    @Environment(AppModel.self) private var model
    @AppStorage("sshHost") private var host = ""

    private var symbol: String {
        if model.connection == nil { return "wifi.slash" }
        return model.ereaderIsPresent ? "checkmark.icloud" : "wifi"
    }

    private var status: String {
        guard let connection = model.connection else { return "Wireless is off. Click to let KOReader connect." }
        if connection.overSsh { return "\(connection.name.map { "\($0) is connected" } ?? "Connecting") by SSH. Click to disconnect." }
        return connection.name.map { "\($0) is connected. Click to switch off." } ?? "Waiting for KOReader. Click to switch off."
    }

    var body: some View {
        if model.connection == nil, !host.isEmpty {
            Menu("Wireless", systemImage: symbol) {
                Button("Connect by SSH") { connect { await model.startSSH() } }
                Button("Switch On Wireless") { connect { await model.startWireless() } }
            }
            .help("Connect to KOReader by SSH, or let it connect")
        } else {
            Button("Wireless", systemImage: symbol) {
                if model.connection == nil { connect { await model.startWireless() } } else { Task { await model.stopEreader() } }
            }
            .help(status)
        }
    }

    private func connect(_ start: @escaping () async -> Void) {
        Task {
            await start()
            model.filter = .koreader
        }
    }
}

struct TaskBar: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        if let task = model.task {
            HStack(spacing: 12) {
                if let boat = task.boat {
                    BoatStrip(boat: boat, fraction: task.fraction ?? Double(task.done) / Double(max(task.total, 1)))
                } else if task.total > 0 {
                    ProgressView(value: task.fraction ?? Double(task.done) / Double(task.total)).frame(width: 160)
                } else {
                    ProgressView().controlSize(.small)
                }
                Text(task.title).fontWeight(.medium)
                Text(task.current).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                Spacer()
                if task.total > 0 { Text("\(task.done) / \(task.total)").monospacedDigit().foregroundStyle(.secondary) }
                Button(task.isCancelled ? "Stopping…" : "Stop") { task.cancel() }.keyboardShortcut(".").disabled(task.isCancelled)
            }
            .padding(.horizontal, 16).padding(.vertical, 9)
            .background(.bar)
            .overlay(alignment: .top) { Divider() }
        } else {
            ProgressBoatBar()
        }
    }
}

struct ReportView: View {
    @Environment(\.dismiss) private var dismiss
    let report: TaskReport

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
                DoneButton { dismiss() }
            }
        }
        .padding(20)
        .frame(width: 560)
    }
}
