import SwiftUI

struct ReaderWindow: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let id: Int64
    @State private var openBook: OpenBook?

    var body: some View {
        ZStack {
            if let openBook { ReaderContent(openBook: openBook) } else { Color.clear }
        }
        .frame(minWidth: 480, minHeight: 400)
        .background { OpeningHook(id: id, book: { [model] in model.books.first { $0.id == id } }, openBook: { openBook }) }
        .alerts(of: model, reader: id)
        .onAppear {
            guard openBook == nil else { return }
            let new = OpenBook(id, model: model)
            openBook = new
            Task {
                await new.open()
                if case .elsewhere = new.phase { dismiss() }
            }
        }
        .onDisappear {
            openBook?.close()
            openBook = nil
        }
    }
}

struct ReaderContent: View {
    let openBook: OpenBook

    var body: some View {
        Group {
            switch openBook.phase {
            // Blank paper until the page is there
            case .loading: Color(nsColor: Preferences.readerAppearance.paper.color.background)
            case .elsewhere: ProgressView().controlSize(.small)
            case .locked(let wrong): PasswordView(openBook: openBook, wasWrong: wrong)
            case .failed(let problem):
                ContentUnavailableView("The book cannot be opened", systemImage: "exclamationmark.triangle", description: Text(problem))
            case .ready(let pages): ReaderView(openBook: openBook, pages: pages)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .navigationTitle(openBook.book?.title ?? "")
        .navigationSubtitle(openBook.book?.authorText ?? "")
    }
}

private struct PasswordView: View {
    let openBook: OpenBook
    let wasWrong: Bool
    @State private var password = ""

    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: "lock").font(.largeTitle).foregroundStyle(.secondary)
            Text("This book is locked").font(.title3)
            SecureField("Password", text: $password).frame(width: 220).onSubmit(unlock)
            if wasWrong { Text("That is not the password.").foregroundStyle(.red) }
            Button("Open", action: unlock).keyboardShortcut(.defaultAction).disabled(password.isEmpty)
        }
        .textFieldStyle(.roundedBorder)
        .padding()
    }

    private func unlock() {
        let text = password
        password = ""
        Task { await openBook.open(password: text) }
    }
}

enum ReaderPanel: String {
    case contents, search, highlights
}

@MainActor @Observable
final class ReaderControls {
    let openBook: OpenBook
    let pages: any ReaderPages
    var panel: ReaderPanel?
    var showsAppearance = false
    var isWriting = false
    var asksPage = false
    /// Kept while the panel is closed
    var query = ""
    private(set) var searches = 0
    private(set) var step = SearchStep()
    /// Whether the panel was opened by a key, and should get the next ones
    private(set) var panelHasKeys = false

    struct SearchStep: Equatable {
        var number = 0
        var forward = true
    }

    init(openBook: OpenBook, pages: any ReaderPages) { (self.openBook, self.pages) = (openBook, pages) }

    func toggle(_ new: ReaderPanel) {
        panelHasKeys = NSApp.currentEvent?.type == .keyDown
        panel = panel == new ? nil : new
    }

    /// The next place found, or the one before
    func findNext(forward: Bool) {
        guard panel == .search, !query.isEmpty else { return find() }
        step = SearchStep(number: step.number + 1, forward: forward)
    }

    func highlight() { if pages.selection != nil { openBook.addHighlight(color: HighlightColor.yellow.rawValue) } }

    func writeNote() { if pages.selection != nil || pages.clickedHighlight != nil { isWriting = true } }

    /// So that the arrows turn pages again
    func giveKeysToPages() { pages.keyView.window?.makeFirstResponder(pages.keyView) }

    func find() {
        panel = .search
        searches += 1
    }

    func press(_ key: ReaderKey) -> Bool {
        switch key {
        case .nextPage: pages.nextPage()
        case .previousPage: pages.previousPage()
        case .nextScreen: pages.nextScreen()
        case .previousScreen: pages.previousScreen()
        case .first: pages.go(toPage: 1)
        case .last: pages.go(toPage: pages.pageCount)
        case .nextChapter: pages.nextChapter()
        case .previousChapter: pages.previousChapter()
        case .larger: pages.changeSize(by: 1)
        case .copy:
            guard pages.selection != nil else { return false }
            pages.copySelection()
        case .escape: return escape()
        }
        return true
    }

    private func escape() -> Bool {
        if pages.selection != nil || pages.clickedHighlight != nil {
            pages.clearSelection()
            pages.clickedHighlight = nil
        } else if panel != nil {
            panel = nil
        } else {
            return false
        }
        return true
    }
}

struct ReaderView: View {
    let openBook: OpenBook
    let pages: any ReaderPages
    @State private var controls: ReaderControls
    @State private var wantedPage = ""
    @Environment(\.undoManager) private var undo

    init(openBook: OpenBook, pages: any ReaderPages, panel: ReaderPanel? = nil) {
        let controls = ReaderControls(openBook: openBook, pages: pages)
        controls.panel = panel
        self.init(controls)
    }

    init(_ controls: ReaderControls) {
        (openBook, pages) = (controls.openBook, controls.pages)
        _controls = State(initialValue: controls)
    }

    var body: some View {
        VStack(spacing: 0) {
            if let offer = openBook.offer { KoreaderPlaceBar(openBook: openBook, offer: offer) }
            PagesView(view: pages.makeView(), keyView: pages.keyView)
                .overlay(alignment: .topLeading) { ReaderMenu(controls: controls) }
                .clipped()
            ReadingLine(openBook: openBook, pages: pages) { controls.asksPage = true }
        }
        .inspector(isPresented: Binding(get: { controls.panel != nil }, set: { if !$0 { controls.panel = nil } })) {
            ReaderPanels(controls: controls).inspectorColumnWidth(min: 240, ideal: 300, max: 460)
        }
        .toolbar { ReaderToolbar(controls: controls) }
        .background { ReaderWindowHook(key: pressed, closed: openBook.close) }
        .focusedSceneValue(\.reader, controls)
        .preferredColorScheme(pages.paperColor == .dark ? .dark : .light)
        .onChange(of: pages.place) { openBook.placeChanged() }
        .onChange(of: pages.appearance) { _, new in Preferences.readerAppearance = new }
        .onChange(of: pages.appearance.paper.color) { _, new in pages.paperColor = new }
        .onChange(of: controls.panel) { old, new in
            if old == .search { pages.clearSearch() }
            if new == nil { controls.giveKeysToPages() }
        }
        .onChange(of: controls.asksPage) { if controls.asksPage { wantedPage = "" } }
        .onAppear { openBook.undo = undo }
        .onChange(of: undo) { openBook.undo = undo }
        .alert("Go to Page", isPresented: $controls.asksPage) {
            TextField("Page", text: $wantedPage, prompt: Text("\(pages.page)"))
            Button("Go") { if let page = Self.page(wantedPage) { pages.go(toPage: page) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("From 1 to \(pages.pageCount)")
        }
    }

    /// Digits of any script, as Urdu and Bengali keyboards type their own
    static func page(_ text: String) -> Int? {
        let digits = text.trimmingCharacters(in: .whitespaces).map(\.wholeNumberValue)
        guard !digits.isEmpty, digits.count < 10, digits.allSatisfy({ $0.map { $0 < 10 } ?? false }) else { return nil }
        return digits.reduce(0) { $0 * 10 + ($1 ?? 0) }
    }

    private func pressed(_ event: NSEvent) -> Bool {
        guard let key = ReaderKey(
            code: event.keyCode, modifiers: event.modifierFlags, characters: event.charactersIgnoringModifiers ?? "",
            isRightToLeft: pages.isRightToLeft, scrolls: pages.scrolls
        ) else { return false }
        if event.window?.firstResponder is NSTableView, [125, 126].contains(event.keyCode) { return false }
        return controls.press(key)
    }
}

private struct PagesView: NSViewRepresentable {
    let view: NSView
    let keyView: NSView

    func makeNSView(context: Context) -> NSView {
        DispatchQueue.main.async { [weak keyView] in keyView?.window?.makeFirstResponder(keyView) }
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {}
}

private struct ReaderToolbar: ToolbarContent {
    @Bindable var controls: ReaderControls

    var body: some ToolbarContent {
        ToolbarItemGroup(placement: .primaryAction) {
            button("Contents", "list.bullet", .contents, "⌘T").disabled(controls.pages.contents.isEmpty)
            button("Search", "magnifyingglass", .search, "⌘F")
            button("Highlights", "highlighter", .highlights, "⇧⌘T")
            Button("Appearance", systemImage: "textformat.size") { controls.showsAppearance.toggle() }
                .help("Size and paper (⇧⌘A)")
                .popover(isPresented: $controls.showsAppearance, arrowEdge: .bottom) { AppearanceView(pages: controls.pages) }
        }
    }

    private func button(_ title: String, _ symbol: String, _ panel: ReaderPanel, _ keys: String) -> some View {
        Toggle(title, systemImage: symbol, isOn: Binding(get: { controls.panel == panel }, set: { _ in
            if panel == .search, controls.panel != .search { controls.find() } else { controls.toggle(panel) }
        }))
        .help("\(title) (\(keys))")
    }
}

extension FocusedValues {
    @Entry var reader: ReaderControls?
}

/// The Go menu while a reader window is in front
struct ReaderGoItems: View {
    let controls: ReaderControls

    var body: some View {
        let pages = controls.pages
        Button("Next Page") { pages.nextPage() }
        Button("Previous Page") { pages.previousPage() }
        Button("Next Chapter") { pages.nextChapter() }.disabled(pages.contents.isEmpty)
        Button("Previous Chapter") { pages.previousChapter() }.disabled(pages.contents.isEmpty)
        Button("First Page") { pages.go(toPage: 1) }
        Button("Last Page") { pages.go(toPage: pages.pageCount) }
        Button("Go to Page…") { controls.asksPage = true }.keyboardShortcut("g", modifiers: [.command, .option])
        Button("Back") { pages.goBack() }.keyboardShortcut("[")
        if controls.openBook.offer != nil { Button("Go to KOReader’s Place") { controls.openBook.goToOffer() } }
        Divider()
        Button("Find in Book") { controls.find() }.keyboardShortcut("f")
        Button("Find Next") { controls.findNext(forward: true) }.keyboardShortcut("g")
        Button("Find Previous") { controls.findNext(forward: false) }.keyboardShortcut("g", modifiers: [.command, .shift])
        Divider()
        Button("Contents") { controls.toggle(.contents) }.keyboardShortcut("t").disabled(pages.contents.isEmpty)
        Button("Highlights") { controls.toggle(.highlights) }.keyboardShortcut("t", modifiers: [.command, .shift])
        Button("Highlight Selected Text") { controls.highlight() }
            .keyboardShortcut("h", modifiers: [.command, .shift]).disabled(pages.selection == nil)
        Button("Add Note…") { controls.writeNote() }
            .keyboardShortcut("n", modifiers: [.command, .shift]).disabled(pages.selection == nil && pages.clickedHighlight == nil)
        Divider()
        Button("Larger") { pages.changeSize(by: 1) }.keyboardShortcut("+")
        Button("Smaller") { pages.changeSize(by: -1) }.keyboardShortcut("-")
        Button("Usual Size") { pages.resetSize() }.keyboardShortcut("0")
        Button("Appearance") { controls.showsAppearance.toggle() }.keyboardShortcut("a", modifiers: [.command, .shift])
    }
}
