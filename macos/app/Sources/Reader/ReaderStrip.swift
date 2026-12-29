import SwiftUI

struct KoreaderPlaceBar: View {
    let openBook: OpenBook
    let offer: Place

    var body: some View {
        HStack(spacing: 10) {
            Text(offer.progress.map { "KOReader is at \(shownPercent(progress: $0))%." } ?? "KOReader is at another place.")
            Button("Go There", action: openBook.goToOffer)
            Button("Stay Here", action: openBook.stay)
            Spacer()
        }
        .font(.callout)
        .controlSize(.small)
        .padding(.horizontal, 14).padding(.vertical, 6)
        .background(.bar)
        .overlay(alignment: .bottom) { Divider() }
    }
}

struct ReadingLine: View {
    let openBook: OpenBook
    let pages: any ReaderPages
    let askPage: () -> Void
    @State private var dragged: Int?

    private var isDark: Bool { pages.paperColor == .dark }
    private var page: Int { dragged ?? pages.page }
    private var fraction: Double {
        if let dragged { return Self.fraction(page: dragged, of: pages.pageCount) }
        return pages.progress / 100
    }

    var body: some View {
        HStack(spacing: 14) {
            Button(pages.pageCount > 0 ? "Page \(page) of \(pages.pageCount)" : " ", action: askPage)
                .buttonStyle(.plain).disabled(pages.pageCount == 0).help("Go to Page… (⌥⌘G)")
            track
            Text("\(shownPercent(progress: fraction * 100))%")
            if pages.isAtEnd, let book = openBook.book, book.status != .finished {
                Button("Mark as Finished", action: openBook.markFinished).controlSize(.small)
            }
        }
        .font(.caption)
        .monospacedDigit()
        .foregroundStyle(.secondary)
        .padding(.horizontal, 14)
        .frame(height: 28)
        .background(Color(nsColor: pages.paperColor == .light ? .windowBackgroundColor : pages.paperColor.background))
    }

    private var track: some View {
        GeometryReader { space in
            let width = space.size.width
            ZStack(alignment: pages.isRightToLeft ? .trailing : .leading) {
                Capsule().fill(.quaternary).frame(height: 3)
                Capsule().fill(.secondary).frame(width: max(3, width * fraction), height: 3)
            }
            .frame(maxHeight: .infinity)
            .contentShape(Rectangle())
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { dragged = Self.page(at: $0.location.x, width: width, count: pages.pageCount, isRightToLeft: pages.isRightToLeft) }
                    .onEnded { _ in
                        if let dragged { pages.go(toPage: dragged) }
                        dragged = nil
                    }
            )
        }
        .accessibilityElement()
        .accessibilityLabel("Read so far")
        .accessibilityValue("Page \(pages.page) of \(pages.pageCount)")
        .accessibilityAdjustableAction { $0 == .increment ? pages.nextPage() : pages.previousPage() }
    }

    static func fraction(page: Int, of count: Int) -> Double { count > 0 ? Double(page) / Double(count) : 0 }

    static func page(at x: Double, width: Double, count: Int, isRightToLeft: Bool) -> Int? {
        guard count > 0, width > 0 else { return nil }
        let part = min(max(isRightToLeft ? 1 - x / width : x / width, 0), 1)
        return min(max(Int((part * Double(count)).rounded()), 1), count)
    }
}

struct AppearanceView: View {
    let pages: any ReaderPages

    private func setting<T>(_ path: WritableKeyPath<ReaderAppearance, T>) -> Binding<T> {
        Binding(get: { pages.appearance[keyPath: path] }, set: { pages.appearance[keyPath: path] = $0 })
    }

    var body: some View {
        let options = pages.appearanceOptions
        Form {
            Picker("Paper", selection: setting(\.paper)) {
                ForEach(PaperChoice.allCases, id: \.self) { Text($0.title).tag($0) }
            }
            if options.contains(.zoom) {
                Picker("Size", selection: setting(\.fit)) {
                    Text("Fit Width").tag(PageFit.width)
                    Text("Fit Page").tag(PageFit.page)
                    if pages.appearance.fit == .zoom { Text("\(Int((pages.appearance.zoom * 100).rounded()))%").tag(PageFit.zoom) }
                }
                LabeledContent("Zoom") { sizeButtons }
            }
            if options.contains(.continuous) {
                Picker("Pages", selection: setting(\.continuous)) {
                    Text("Scroll").tag(true)
                    Text("One at a Time").tag(false)
                }
            }
            if options.contains(.twoPages) { Toggle("Two Pages Side by Side", isOn: setting(\.twoPages)) }
            if options.contains(.font) {
                Picker("Font", selection: setting(\.font)) {
                    Text("Usual Font").tag(String?.none)
                    ForEach(pages.fonts, id: \.self) { Text($0).tag(String?.some($0)) }
                }
            }
            if options.contains(.fontSize) { LabeledContent("Text Size") { sizeButtons } }
            if options.contains(.margins) { Slider(value: setting(\.margins), in: 0...200) { Text("Margins") } }
            if options.contains(.lineSpacing) { Slider(value: setting(\.lineSpacing), in: 0.8...2.5) { Text("Line Spacing") } }
            if options.contains(.columns) {
                Picker("Columns", selection: setting(\.columns)) {
                    Text("Automatic").tag(0)
                    Text("One").tag(1)
                    Text("Two").tag(2)
                }
            }
            if options.contains(.pageTurn) {
                Picker("Page Turn", selection: setting(\.pageTurn)) {
                    Text("Curl").tag(PageTurn.curl)
                    Text("None").tag(PageTurn.none)
                }
                .disabled(options.contains(.continuous) && pages.appearance.continuous)
            }
        }
        .padding(16)
        .frame(width: 300)
    }

    private var sizeButtons: some View {
        ControlGroup {
            Button("Smaller", systemImage: "minus") { pages.changeSize(by: -1) }
            Button("Larger", systemImage: "plus") { pages.changeSize(by: 1) }
        }
        .fixedSize()
    }
}
