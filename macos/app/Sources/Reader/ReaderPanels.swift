import SwiftUI

struct ReaderPanels: View {
    let controls: ReaderControls

    var body: some View {
        switch controls.panel {
        case .contents: ContentsPanel(controls: controls)
        case .search: BookSearchPanel(controls: controls)
        case .highlights: HighlightsPanel(controls: controls)
        case nil: Color.clear
        }
    }
}

private struct ContentsPanel: View {
    let controls: ReaderControls
    @State private var selected: Int?
    @FocusState private var hasFocus: Bool

    private var pages: any ReaderPages { controls.pages }

    /// Going up and down the list goes there in the book too, as in Preview
    private func go(to id: Int?) {
        selected = id
        if let entry = pages.contents.first(where: { $0.id == id }) { pages.go(to: entry) }
    }

    var body: some View {
        let current = pages.chapter?.id
        ScrollViewReader { scroll in
            List(pages.contents, selection: Binding(get: { selected }, set: { go(to: $0) })) { entry in
                Button { go(to: entry.id) } label: {
                    HStack(alignment: .firstTextBaseline) {
                        Text(entry.title)
                            .fontWeight(entry.id == current ? .semibold : .regular)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        if let page = entry.page { Text("\(page)").foregroundStyle(.secondary).monospacedDigit() }
                    }
                    .padding(.leading, CGFloat(entry.depth) * 14)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .natural(entry.title)
            }
            .focused($hasFocus)
            .onKeyPress(.return) {
                go(to: selected)
                return .handled
            }
            .onAppear {
                if let current { scroll.scrollTo(current, anchor: .center) }
                if controls.panelHasKeys { (selected, hasFocus) = (current, true) }
            }
        }
    }
}

private struct BookSearchPanel: View {
    @Bindable var controls: ReaderControls
    @State private var hits: [SearchHit] = []
    @State private var current: Int?
    @State private var isSearching = false
    @FocusState private var isTyping: Bool

    private static let limit = 1000

    var body: some View {
        VStack(spacing: 0) {
            TextField("Search in this book", text: $controls.query)
                .textFieldStyle(.roundedBorder)
                .focused($isTyping)
                .onSubmit { next(forward: !NSEvent.modifierFlags.contains(.shift)) }
                .onKeyPress(.downArrow) { step(forward: true) }
                .onKeyPress(.upArrow) { step(forward: false) }
                .onExitCommand { controls.panel = nil }
                .padding(10)
            if !hits.isEmpty {
                Text(hits.count >= Self.limit ? "The first \(Self.limit) places" : hits.count == 1 ? "1 place" : "\(hits.count) places")
                    .font(.caption).foregroundStyle(.secondary)
            }
            if hits.isEmpty, !isSearching, !wanted.isEmpty {
                ContentUnavailableView("Nothing Found", systemImage: "magnifyingglass", description: Text("Pages that are only scanned pictures have no text to search in."))
            } else {
                list
            }
        }
        .overlay(alignment: .bottom) { if isSearching { ProgressView().controlSize(.small).padding() } }
        .task(id: controls.searches) { isTyping = true }
        .onChange(of: controls.step) { next(forward: controls.step.forward) }
        .task(id: wanted) { await search() }
    }

    private var wanted: String { controls.query.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var list: some View {
        ScrollViewReader { scroll in
            List(hits, selection: Binding(get: { current }, set: { id in
                if let hit = hits.first(where: { $0.id == id }) { go(to: hit) }
            })) { hit in
                Button { go(to: hit) } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("\(Text(hit.before))\(Text(hit.match).bold())\(Text(hit.after))").lineLimit(4).natural(hit.before + hit.match)
                        Text("Page \(hit.page)").font(.caption).foregroundStyle(.secondary)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .padding(.vertical, 2)
            }
            .onChange(of: current) { _, new in scroll.scrollTo(new) }
        }
    }

    private func search() async {
        (hits, current) = ([], nil)
        controls.pages.clearSearch()
        guard !wanted.isEmpty else { return }
        isSearching = true
        try? await Task.sleep(for: .milliseconds(300))
        guard !Task.isCancelled else { return }
        let work = Task {
            await controls.pages.search(wanted) { new in
                if hits.count < Self.limit { hits += new.prefix(Self.limit - hits.count) }
            }
        }
        await withTaskCancellationHandler { await work.value } onCancel: { work.cancel() }
        if !Task.isCancelled { isSearching = false }
    }

    private func step(forward: Bool) -> KeyPress.Result {
        guard !hits.isEmpty else { return .ignored }
        next(forward: forward)
        return .handled
    }

    private func next(forward: Bool) {
        guard !hits.isEmpty else { return }
        if let current, let index = hits.firstIndex(where: { $0.id == current }) {
            go(to: hits[(index + (forward ? 1 : hits.count - 1)) % hits.count])
        } else {
            let page = controls.pages.page
            go(to: forward ? hits.first { $0.page >= page } ?? hits[0] : hits.last { $0.page <= page } ?? hits[hits.count - 1])
        }
    }

    private func go(to hit: SearchHit) {
        current = hit.id
        controls.pages.go(to: hit)
    }
}

private struct HighlightsPanel: View {
    let controls: ReaderControls
    @State private var selected: Int64?
    @FocusState private var hasFocus: Bool

    private var openBook: OpenBook { controls.openBook }
    private var pages: any ReaderPages { controls.pages }

    private func go(to id: Int64?) {
        selected = id
        if let highlight = openBook.highlights.first(where: { $0.id == id }) { pages.go(to: highlight) }
    }

    private func deleteSelected() {
        guard let index = openBook.highlights.firstIndex(where: { $0.id == selected }) else { return }
        let id = openBook.highlights[index].id
        selected = (openBook.highlights.dropFirst(index + 1).first ?? openBook.highlights.prefix(index).last)?.id
        openBook.deleteHighlight(id)
    }

    var body: some View {
        if openBook.highlights.isEmpty {
            ContentUnavailableView("No Highlights", systemImage: "highlighter", description: Text("Select text in the book to highlight it."))
        } else {
            List(openBook.highlights, id: \.id, selection: Binding(get: { selected }, set: { go(to: $0) })) { highlight in
                HighlightRow(openBook: openBook, highlight: highlight) { go(to: highlight.id) }
            }
            .focused($hasFocus)
            .onKeyPress(.return) {
                go(to: selected)
                return .handled
            }
            .onDeleteCommand(perform: deleteSelected)
            .onAppear { if controls.panelHasKeys { (selected, hasFocus) = (openBook.highlights.first?.id, true) } }
        }
    }
}

private struct HighlightRow: View {
    let openBook: OpenBook
    let highlight: Highlight
    let go: () -> Void
    @State private var isWriting = false

    private var about: String {
        [highlight.chapter, highlight.page.map { "page \($0)" }, highlight.fromKoreader ? "KOReader" : highlight.fromKashkol ? "Kindle" : nil].compactMap { $0 }.joined(separator: " · ")
    }

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            RoundedRectangle(cornerRadius: 2).fill(HighlightColor.color(highlight.color)).frame(width: 4)
            VStack(alignment: .leading, spacing: 4) {
                Button(action: go) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(highlight.text).lineLimit(6).natural(highlight.text)
                        if let note = highlight.note { Text(note).foregroundStyle(.secondary).natural(note) }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                HStack {
                    Text(about).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    Spacer()
                    Menu("Change", systemImage: "ellipsis") { actions }
                        .menuStyle(.borderlessButton).menuIndicator(.hidden).labelStyle(.iconOnly).fixedSize()
                }
            }
        }
        .padding(.vertical, 4)
        .contextMenu { actions }
        .popover(isPresented: $isWriting, arrowEdge: .leading) {
            NoteEditor(note: highlight.note ?? "") { note in
                openBook.updateHighlight(highlight.id, note: note)
                isWriting = false
            } cancel: { isWriting = false }
            .padding(8)
        }
    }

    @ViewBuilder private var actions: some View {
        Button(highlight.note == nil ? "Add Note…" : "Edit Note…") { isWriting = true }
        Menu("Colour") {
            ForEach(HighlightColor.choices, id: \.self) { color in
                Button(color.title) { openBook.updateHighlight(highlight.id, color: color.rawValue) }
            }
        }
        Button("Copy") {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString([highlight.text, highlight.note].compactMap { $0 }.joined(separator: "\n"), forType: .string)
        }
        Divider()
        Button("Delete", role: .destructive) { openBook.deleteHighlight(highlight.id) }
    }
}
