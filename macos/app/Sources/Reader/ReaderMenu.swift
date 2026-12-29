import SwiftUI

struct ReaderMenu: View {
    @Bindable var controls: ReaderControls
    @State private var size = CGSize(width: 220, height: 36)

    private var openBook: OpenBook { controls.openBook }
    private var pages: any ReaderPages { controls.pages }
    private var isWriting: Bool {
        get { controls.isWriting }
        nonmutating set { controls.isWriting = newValue }
    }
    private var clicked: Highlight? { pages.clickedHighlight.flatMap { click in openBook.highlights.first { $0.id == click.id } } }
    private var rect: CGRect? { clicked == nil ? pages.selection?.rect : pages.clickedHighlight?.rect }

    var body: some View {
        GeometryReader { space in
            if let rect {
                content
                    .padding(6)
                    .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
                    .overlay { RoundedRectangle(cornerRadius: 10).strokeBorder(.separator) }
                    .shadow(color: .black.opacity(0.2), radius: 8, y: 2)
                    .fixedSize()
                    .onGeometryChange(for: CGSize.self) { $0.size } action: { size = $0 }
                    .offset(Self.offset(menu: size, around: rect, in: space.size))
            }
        }
        .onChange(of: rect) { isWriting = false }
    }

    /// Above the text, below it if there is no room, and never outside the window
    static func offset(menu: CGSize, around rect: CGRect, in space: CGSize) -> CGSize {
        let above = rect.minY - menu.height - 8
        let y = above >= 6 ? above : min(rect.maxY + 8, space.height - menu.height - 6)
        let x = min(max(rect.midX - menu.width / 2, 6), max(6, space.width - menu.width - 6))
        return CGSize(width: x, height: max(6, y))
    }

    @ViewBuilder private var content: some View {
        if isWriting {
            NoteEditor(note: clicked?.note ?? "") { note in
                if let clicked {
                    openBook.updateHighlight(clicked.id, note: note)
                    pages.clickedHighlight = nil
                } else {
                    openBook.addHighlight(color: HighlightColor.yellow.rawValue, note: note)
                }
                isWriting = false
            } cancel: { isWriting = false }
        } else {
            VStack(alignment: .leading, spacing: 6) {
                if let note = clicked?.note { Text(note).lineLimit(8).natural(note).frame(width: 220).padding(4) }
                buttons
            }
        }
    }

    private var buttons: some View {
        HStack(spacing: 8) {
            ColorButtons(current: clicked?.color) { color in
                if let clicked {
                    openBook.updateHighlight(clicked.id, color: color)
                    pages.clickedHighlight = nil
                } else {
                    openBook.addHighlight(color: color)
                }
            }
            Divider().frame(height: 18)
            Button(clicked?.note == nil ? "Add Note" : "Edit Note", systemImage: "square.and.pencil") { isWriting = true }
            Button("Copy", systemImage: "doc.on.doc") {
                if let clicked {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(clicked.text, forType: .string)
                    pages.clickedHighlight = nil
                } else {
                    pages.copySelection()
                    pages.clearSelection()
                }
            }
            if let clicked {
                Button("Delete Highlight", systemImage: "trash") { openBook.deleteHighlight(clicked.id) }
            }
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .padding(.horizontal, 4)
    }
}

struct ColorButtons: View {
    var current: String?
    let choose: (String) -> Void

    var body: some View {
        ForEach(HighlightColor.choices, id: \.self) { color in
            Button { choose(color.rawValue) } label: {
                Circle().fill(HighlightColor.color(color.rawValue))
                    .overlay { Circle().strokeBorder(.primary.opacity(current == color.rawValue ? 0.7 : 0.15), lineWidth: current == color.rawValue ? 2 : 1) }
                    .frame(width: 18, height: 18)
            }
            .buttonStyle(.plain)
            .help(color.title)
            .accessibilityLabel(color.title)
        }
    }
}

struct NoteEditor: View {
    @State var note: String
    let save: (String) -> Void
    let cancel: () -> Void
    @FocusState private var isFocused: Bool

    var body: some View {
        VStack(alignment: .trailing, spacing: 8) {
            TextEditor(text: $note)
                .font(.body)
                .natural(note)
                .scrollContentBackground(.hidden)
                .focused($isFocused)
                .frame(width: 260, height: 90)
                .padding(4)
                .background(.background, in: RoundedRectangle(cornerRadius: 6))
            HStack {
                Button("Cancel", action: cancel).keyboardShortcut(.cancelAction)
                Button("Save") { save(note) }.keyboardShortcut(.return)
            }
            .controlSize(.small)
        }
        .padding(4)
        .onAppear { isFocused = true }
    }
}
