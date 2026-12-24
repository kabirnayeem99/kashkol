import SwiftUI

struct ReaderWindow: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let id: Int64
    @State private var session: ReaderSession?

    var body: some View {
        ZStack {
            if let session { ReaderContent(session: session) } else { Color.clear }
        }
        .frame(minWidth: 480, minHeight: 400)
        .alerts(of: model, reader: id)
        .onAppear {
            guard session == nil else { return }
            let new = ReaderSession(id, model: model)
            session = new
            Task {
                await new.open()
                if case .elsewhere = new.phase { dismiss() }
            }
        }
        .onDisappear {
            session?.close()
            session = nil
        }
    }
}

struct ReaderContent: View {
    let session: ReaderSession

    var body: some View {
        Group {
            switch session.phase {
            case .loading, .elsewhere: ProgressView().controlSize(.small)
            case .locked(let wrong): PasswordView(session: session, wasWrong: wrong)
            case .failed(let problem):
                ContentUnavailableView("The book cannot be opened", systemImage: "exclamationmark.triangle", description: Text(problem))
            case .ready(let pages): ReaderView(session: session, pages: pages)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .navigationTitle(session.book?.title ?? "")
        .navigationSubtitle(session.book?.authorText ?? "")
    }
}

private struct PasswordView: View {
    let session: ReaderSession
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
        Task { await session.open(password: text) }
    }
}

enum ReaderPanel: String {
    case contents, search, highlights
}

@MainActor @Observable
final class ReaderControls {
    let session: ReaderSession
    let pages: any ReaderPages
    var panel: ReaderPanel?
    var showsAppearance = false
    private(set) var searches = 0

    init(session: ReaderSession, pages: any ReaderPages) { (self.session, self.pages) = (session, pages) }

    func toggle(_ new: ReaderPanel) { panel = panel == new ? nil : new }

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
    let session: ReaderSession
    let pages: any ReaderPages
    @State private var controls: ReaderControls

    init(session: ReaderSession, pages: any ReaderPages, panel: ReaderPanel? = nil) {
        (self.session, self.pages) = (session, pages)
        let controls = ReaderControls(session: session, pages: pages)
        controls.panel = panel
        _controls = State(initialValue: controls)
    }

    var body: some View {
        VStack(spacing: 0) {
            if let offer = session.offer { OfferBar(session: session, offer: offer) }
            PagesView(view: pages.makeView())
                .overlay(alignment: .topLeading) { ReaderMenu(session: session, pages: pages) }
                .clipped()
            ProgressStrip(session: session, pages: pages)
        }
        .inspector(isPresented: Binding(get: { controls.panel != nil }, set: { if !$0 { controls.panel = nil } })) {
            ReaderPanels(controls: controls).inspectorColumnWidth(min: 240, ideal: 300, max: 460)
        }
        .toolbar { ReaderToolbar(controls: controls) }
        .background { ReaderWindowHook(key: pressed, closed: session.close) }
        .focusedSceneValue(\.reader, controls)
        .preferredColorScheme(pages.paperColor == .dark ? .dark : .light)
        .onChange(of: pages.place) { session.placeChanged() }
        .onChange(of: pages.appearance) { _, new in Preferences.readerAppearance = new }
        .onChange(of: pages.appearance.paper.color) { _, new in pages.paperColor = new }
        .onChange(of: controls.panel) { old, _ in if old == .search { pages.clearSearch() } }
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

    func makeNSView(context: Context) -> NSView {
        DispatchQueue.main.async { [weak view] in view?.window?.makeFirstResponder(view) }
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {}
}

private struct ReaderToolbar: ToolbarContent {
    @Bindable var controls: ReaderControls

    var body: some ToolbarContent {
        ToolbarItemGroup(placement: .primaryAction) {
            button("Contents", "list.bullet", .contents).disabled(controls.pages.contents.isEmpty)
            button("Search", "magnifyingglass", .search)
            button("Highlights", "highlighter", .highlights)
            Button("Appearance", systemImage: "textformat.size") { controls.showsAppearance.toggle() }
                .help("Size and paper")
                .popover(isPresented: $controls.showsAppearance, arrowEdge: .bottom) { AppearanceView(pages: controls.pages) }
        }
    }

    private func button(_ title: String, _ symbol: String, _ panel: ReaderPanel) -> some View {
        Toggle(title, systemImage: symbol, isOn: Binding(get: { controls.panel == panel }, set: { _ in
            if panel == .search, controls.panel != .search { controls.find() } else { controls.toggle(panel) }
        }))
        .help(title)
    }
}

extension FocusedValues {
    @Entry var reader: ReaderControls?
}

struct ReaderCommands: Commands {
    @FocusedValue(\.reader) private var controls

    var body: some Commands {
        CommandMenu("Go") {
            let pages = controls?.pages
            Group {
                Button("Next Page") { pages?.nextPage() }
                Button("Previous Page") { pages?.previousPage() }
                Button("First Page") { pages?.go(toPage: 1) }
                Button("Last Page") { if let pages { pages.go(toPage: pages.pageCount) } }
                Divider()
                Button("Find in Book") { controls?.find() }.keyboardShortcut(controls == nil ? nil : KeyboardShortcut("f"))
                Button("Contents") { controls?.toggle(.contents) }.keyboardShortcut(controls == nil ? nil : KeyboardShortcut("t"))
                Button("Highlights") { controls?.toggle(.highlights) }
                Divider()
                Button("Larger") { pages?.changeSize(by: 1) }.keyboardShortcut(controls == nil ? nil : KeyboardShortcut("+"))
                Button("Smaller") { pages?.changeSize(by: -1) }.keyboardShortcut(controls == nil ? nil : KeyboardShortcut("-"))
            }
            .disabled(controls == nil)
        }
    }
}
