import SwiftUI

struct ReaderPanels: View {
    let controls: ReaderControls

    var body: some View {
        switch controls.panel {
        case .contents: ContentsPanel(pages: controls.pages)
        case .search: SearchPanel(controls: controls)
        case .highlights: HighlightsPanel(session: controls.session, pages: controls.pages)
        case nil: Color.clear
        }
    }
}

private struct ContentsPanel: View {
    let pages: any ReaderPages

    var body: some View {
        let current = pages.chapter?.id
        ScrollViewReader { scroll in
            List(pages.contents) { entry in
                Button { pages.go(to: entry) } label: {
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
            .onAppear { if let current { scroll.scrollTo(current, anchor: .center) } }
        }
    }
}

private struct SearchPanel: View {
    let controls: ReaderControls
    @State private var query = ""
    @State private var hits: [SearchHit] = []
    @State private var current: Int?
    @State private var isSearching = false
    @FocusState private var isTyping: Bool

    private static let limit = 1000

    var body: some View {
        VStack(spacing: 0) {
            TextField("Search in this book", text: $query)
                .textFieldStyle(.roundedBorder)
                .focused($isTyping)
                .onSubmit(next)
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
        .task(id: wanted) { await search() }
    }

    private var wanted: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var list: some View {
        ScrollViewReader { scroll in
            List(hits) { hit in
                Button { go(to: hit) } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("\(Text(hit.before))\(Text(hit.match).bold())\(Text(hit.after))").lineLimit(4).natural(hit.before + hit.match)
                        Text("Page \(hit.page)").font(.caption).foregroundStyle(.secondary)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .padding(.vertical, 2)
                .listRowBackground(hit.id == current ? RoundedRectangle(cornerRadius: 6).fill(.quaternary) : nil)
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

    private func next() {
        guard !hits.isEmpty else { return }
        if let current, let index = hits.firstIndex(where: { $0.id == current }) {
            go(to: hits[(index + 1) % hits.count])
        } else {
            go(to: hits.first { $0.page >= controls.pages.page } ?? hits[0])
        }
    }

    private func go(to hit: SearchHit) {
        current = hit.id
        controls.pages.go(to: hit)
    }
}

private struct HighlightsPanel: View {
    let session: ReaderSession
    let pages: any ReaderPages

    var body: some View {
        if session.highlights.isEmpty {
            ContentUnavailableView("No Highlights", systemImage: "highlighter", description: Text("Select text in the book to highlight it."))
        } else {
            List(session.highlights, id: \.id) { HighlightRow(session: session, pages: pages, highlight: $0) }
        }
    }
}

private struct HighlightRow: View {
    let session: ReaderSession
    let pages: any ReaderPages
    let highlight: Highlight
    @State private var isWriting = false

    private var about: String {
        [highlight.chapter, highlight.page.map { "page \($0)" }, highlight.fromDevice ? "KOReader" : nil].compactMap { $0 }.joined(separator: " · ")
    }

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            RoundedRectangle(cornerRadius: 2).fill(HighlightColor.color(highlight.color)).frame(width: 4)
            VStack(alignment: .leading, spacing: 4) {
                Button { pages.go(to: highlight) } label: {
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
                session.updateHighlight(highlight.id, note: note)
                isWriting = false
            } cancel: { isWriting = false }
            .padding(8)
        }
    }

    @ViewBuilder private var actions: some View {
        Button(highlight.note == nil ? "Add Note…" : "Edit Note…") { isWriting = true }
        Menu("Colour") {
            ForEach(HighlightColor.choices, id: \.self) { color in
                Button(color.title) { session.updateHighlight(highlight.id, color: color.rawValue) }
            }
        }
        Button("Copy") {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString([highlight.text, highlight.note].compactMap { $0 }.joined(separator: "\n"), forType: .string)
        }
        Divider()
        Button("Delete", role: .destructive) { session.deleteHighlight(highlight.id) }
    }
}
