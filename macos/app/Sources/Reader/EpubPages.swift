import AppKit
import Observation

@MainActor @Observable
final class EpubPages: ReaderPages {
    private(set) var pageCount = 0
    private(set) var page = 1
    private(set) var contents: [ContentsEntry] = []
    private(set) var selection: ReaderSelection?
    private(set) var fonts: [String] = []
    private(set) var place: Place
    let isRightToLeft: Bool
    var clickedHighlight: ClickedHighlight?
    var highlights: [Highlight] = [] { didSet { refresh() } }
    var paperColor = PaperColor.light { didSet { if paperColor != oldValue { layOut(after: .zero) } } }

    var appearance: ReaderAppearance {
        get { chosen }
        set {
            var new = newValue
            if !hasFont { (new.font, hasFont) = (Preferences.readerFont(script), true) }
            if new.font != chosen.font { Preferences.setReaderFont(new.font, script) }
            guard new != chosen else { return }
            chosen = new
            layOut(after: .milliseconds(150))
        }
    }

    var appearanceOptions: Set<AppearanceOption> {
        isRightToLeft ? [.font, .fontSize, .margins, .lineSpacing, .pageTurn] : [.font, .fontSize, .margins, .lineSpacing, .columns, .pageTurn]
    }

    private var chosen = ReaderAppearance()
    @ObservationIgnored private var hasFont = false
    @ObservationIgnored private let path: String
    @ObservationIgnored private let language: String
    @ObservationIgnored private let script: EpubScript
    @ObservationIgnored private let domVersion: UInt32?
    @ObservationIgnored private(set) var document: EpubDocument?
    @ObservationIgnored private(set) var view: EpubView!

    @ObservationIgnored private(set) var laidOut: EpubAppearance?
    @ObservationIgnored private var layingOut: Task<Void, Never>?
    @ObservationIgnored private var isLayingOut = false
    @ObservationIgnored private var asked = 0
    @ObservationIgnored private var moves = 0
    @ObservationIgnored private var needsPlace = false
    @ObservationIgnored private var selected: EpubSelection?
    @ObservationIgnored private(set) var found: EpubRange?
    @ObservationIgnored private var drag: (from: CGPoint, to: CGPoint)?
    @ObservationIgnored private var isSelecting = false
    @ObservationIgnored private var wayBack: [Place] = []
    @ObservationIgnored private var isClosed = false

    static func open(_ url: URL, book: Book, format: String, core: LibraryCore) async throws -> EpubPages {
        let id = book.id
        let places = try await offMain { try core.places(bookId: id, format: format) }
        return EpubPages(url, languages: book.languages, title: book.title, domVersion: domVersion(for: places))
    }

    static func domVersion(for places: SavedPlaces) -> UInt32? {
        guard let known = [places.mac, places.koreader].compactMap({ $0 }).first(where: { $0.xpointer != nil }) else { return nil }
        return known.domVersion ?? oldestDomVersion()
    }

    init(_ url: URL, languages: [String], title: String, domVersion: UInt32?) {
        path = url.path
        script = EpubScript(languages: languages, title: title)
        isRightToLeft = script.isRightToLeft
        let code = languages.first.flatMap { Locale.Language(identifier: $0).languageCode?.identifier(.alpha2) }
        language = code ?? (script == .urdu ? "ur" : script == .bengali ? "bn" : "en")
        self.domVersion = domVersion
        place = Place(xpointer: nil, page: nil, progress: 0, domVersion: domVersion, updatedAt: 0)
        view = EpubView(self)
    }

    func makeView() -> NSView { view }

    func close() {
        isClosed = true
        layingOut?.cancel()
        asked += 1
        view.turner.close()
        if let document { EpubEngine.close(document) }
        document = nil
    }

    func layOut(after delay: Duration) {
        guard !isClosed, view.pixels != nil else { return }
        layingOut?.cancel()
        layingOut = Task { [weak self] in
            if delay > .zero { try? await Task.sleep(for: delay) }
            guard !Task.isCancelled, let self, !isLayingOut else { return }
            await layOutNow()
        }
    }

    private func layOutNow() async {
        isLayingOut = true
        defer { isLayingOut = false }
        while !isClosed, let appearance = wantedAppearance(), appearance != laidOut {
            view.showsProgress = true
            clearSelection()
            asked += 1
            let (path, language, domVersion, open, last) = (path, language, domVersion, document, place)
            let (movesBefore, turnedTo) = (moves, needsPlace ? UInt32(page - 1) : nil)
            do {
                let new = try await EpubEngine.run { () -> LaidOut in
                    EpubEngine.setUp()
                    let document: EpubDocument
                    var wanted = last
                    if let open {
                        document = open
                        if let turnedTo { wanted.xpointer = document.xpointerAtPage(page: turnedTo) }
                        document.setAppearance(appearance: appearance)
                    } else {
                        document = try EpubDocument.open(path: path, appearance: appearance, language: language, domVersion: domVersion)
                    }
                    let count = document.pageCount()
                    return LaidOut(document: document, count: count, place: wanted, page: Self.page(of: wanted, in: document),
                                   contents: document.contents(), fonts: epubFontNames(), domVersion: document.domVersion())
                }
                guard !isClosed else { return EpubEngine.close(new.document) }
                document = new.document
                laidOut = appearance
                pageCount = Int(new.count)
                if moves == movesBefore {
                    if turnedTo != nil { (place.xpointer, needsPlace) = (new.place.xpointer, false) }
                    page = Int(new.page) + 1
                } else {
                    page = min(page, pageCount)
                    if !needsPlace { go(to: place) }
                }
                contents = new.contents.enumerated().map { i, c in
                    ContentsEntry(id: i, title: c.title.isEmpty ? "Untitled" : c.title, depth: max(0, Int(c.depth) - 1), page: Int(c.page) + 1, target: c.xpointer)
                }
                fonts = script.fonts.filter(new.fonts.contains) + new.fonts.filter { !EpubScript.ofAllFonts.contains($0) && !$0.hasPrefix(".") }
                if place.domVersion != new.domVersion { place.domVersion = new.domVersion }
                refresh()
            } catch {
                view.showsProgress = false
                view.problem = error.text
                return
            }
        }
        view.showsProgress = false
    }

    private struct LaidOut: @unchecked Sendable {
        let document: EpubDocument
        let count: UInt32
        let place: Place
        let page: UInt32
        let contents: [EpubChapter]
        let fonts: [String]
        let domVersion: UInt32
    }

    /// By its percentage if the exact place is not there, as in another edition
    nonisolated private static func page(of place: Place, in document: EpubDocument) -> UInt32 {
        let count = max(1, document.pageCount())
        if let exact = place.xpointer.flatMap({ document.pageOfXpointer(xpointer: $0) }) { return min(exact, count - 1) }
        return UInt32(min(max(((place.progress ?? 0) / 100 * Double(count)).rounded() - 1, 0), Double(count - 1)))
    }

    private func wantedAppearance() -> EpubAppearance? {
        guard let pixels = view.pixels else { return nil }
        let (size, scale) = pixels
        func rgb(_ color: NSColor) -> UInt32 {
            let c = color.usingColorSpace(.sRGB) ?? .white
            return [c.redComponent, c.greenComponent, c.blueComponent].reduce(0) { $0 << 8 | UInt32(($1 * 255).rounded()) }
        }
        let wide = switch chosen.columns {
        case 0: size.width / scale >= 1100
        case 1: false
        default: true
        }
        return EpubAppearance(
            font: chosen.font ?? script.fonts[0], fallbackFonts: script.fallbackFonts,
            width: UInt32(size.width), height: UInt32(size.height),
            marginX: UInt32(chosen.margins * scale), marginY: UInt32(36 * scale),
            fontSize: UInt32((chosen.fontSize * scale).rounded()),
            lineSpacing: UInt32((chosen.lineSpacing * script.spacing * 100).rounded()),
            twoColumns: wide && !isRightToLeft, scale: scale,
            bookFonts: chosen.font == nil,
            paper: rgb(paperColor.background), ink: rgb(paperColor.text)
        )
    }

    private func refresh() {
        let moved = needsPlace
        guard let document, !isClosed else { return }
        asked += 1
        let (question, number, shown) = (asked, UInt32(page - 1), highlights.filter { $0.start != nil && $0.end != nil })
        let ranges = shown.map { EpubRange(start: $0.start ?? "", end: $0.end ?? "") } + (found.map { [$0] } ?? [])
        let hasFound = found != nil
        Task {
            guard let (picture, place, boxes) = try? await EpubEngine.run({
                (document.draw(page: number), moved ? document.xpointerAtPage(page: number) : nil, document.boxes(page: number, ranges: ranges))
            }), question == asked else { return }
            if let place {
                needsPlace = false
                self.place = Place(xpointer: place, page: nil, progress: progress, domVersion: document.domVersion(), updatedAt: 0)
            }
            var marks: [EpubView.Mark] = []
            for (highlight, boxes) in zip(shown, boxes) where !boxes.isEmpty {
                marks.append(.init(id: highlight.id, color: HighlightColor.rgb(highlight.color), boxes: boxes.map(view.points)))
            }
            if hasFound, let last = boxes.last { marks.append(.init(id: nil, color: [1, 0.6, 0.2], boxes: last.map(view.points))) }
            view.show(picture, of: Int(number) + 1, marks: marks, paper: paperColor)
        }
    }

    var progress: Double { pageCount == 0 ? place.progress ?? 0 : Double(page) / Double(pageCount) * 100 }

    /// With two columns a step is both, as one more is the same spread again
    func nextPage() {
        guard page < pageCount else { return }
        let number = min((page - 1) / columns * columns + columns + 1, pageCount)
        guard neighbour(forward: true) != nil else { return go(toPage: number) }
        view.turner.turn(to: number, forward: true) { go(toPage: number) }
    }

    func previousPage() {
        guard page > 1 else { return }
        let number = max((page - 1) / columns * columns - columns + 1, 1)
        guard neighbour(forward: false) != nil else { return go(toPage: number) }
        view.turner.turn(to: number, forward: false) { go(toPage: number) }
    }

    func go(toPage number: Int) {
        guard pageCount > 0 else { return }
        view.turner.moved()
        page = min(max(number, 1), pageCount)
        clearSelection()
        moves += 1
        needsPlace = true
        refresh()
    }

    func go(to place: Place) {
        view.turner.moved()
        self.place = Place(xpointer: place.xpointer, page: nil, progress: place.progress, domVersion: place.domVersion, updatedAt: 0)
        moves += 1
        needsPlace = false
        let move = moves
        guard let document else { return }
        Task {
            guard let number = try? await EpubEngine.run({ Self.page(of: place, in: document) }), !isClosed, move == moves else { return }
            page = Int(number) + 1
            clearSelection()
            refresh()
        }
    }

    func go(to entry: ContentsEntry) { go(toPlace: entry.target, otherwise: entry.page ?? page) }

    func go(to hit: SearchHit) {
        guard let range = Self.range(of: hit) else { return }
        found = range
        go(toPlace: range.start, otherwise: hit.page)
    }

    nonisolated private static func range(of hit: SearchHit) -> EpubRange? {
        let ends = hit.target.components(separatedBy: "\u{1f}")
        return ends.count == 2 ? EpubRange(start: ends[0], end: ends[1]) : nil
    }

    nonisolated private static func hits(_ matches: [EpubMatch]) -> [SearchHit] {
        func line(_ text: String) -> String { text.replacingOccurrences(of: "\n", with: " ") }
        return matches.enumerated().map { i, m in
            SearchHit(id: i, page: Int(m.page) + 1, before: line(m.before), match: line(m.text), after: line(m.after), target: "\(m.start)\u{1f}\(m.end)")
        }
    }

    func go(to highlight: Highlight) {
        guard let start = highlight.start else { return }
        go(toPlace: start, otherwise: page)
    }

    private func go(toPlace place: String, otherwise other: Int) {
        guard let document else { return }
        Task {
            let number = try? await EpubEngine.run { document.pageOfXpointer(xpointer: place) }
            guard !isClosed else { return }
            go(toPage: number.map { Int($0) + 1 } ?? other)
        }
    }

    func search(_ text: String, found: @escaping @MainActor ([SearchHit]) -> Void) async {
        guard let document, let all = try? await EpubEngine.run({ document.search(text: text, max: 1000) }), !Task.isCancelled else { return }
        found(Self.hits(all))
    }

    /// The page is set here together with its place, so that both are right when this returns
    func jump(to passage: InsideMatch) async {
        // The first layout has to wait until the view has a size
        for _ in 0..<600 where !isClosed && view.problem == nil && (document == nil || isLayingOut) {
            try? await Task.sleep(for: .milliseconds(50))
        }
        guard let document, !isClosed else { return }
        moves += 1
        let (move, count) = (moves, pageCount)
        let unmarked = Place(xpointer: nil, page: nil, progress: passage.progress, domVersion: place.domVersion, updatedAt: 0)
        let answer = try? await EpubEngine.run { () -> (EpubRange?, UInt32, String) in
            var range: EpubRange?
            var number: UInt32?
            for needle in passage.needles where range == nil {
                // Far more than the search panel shows: a common word comes often
                let hits = Self.hits(document.search(text: needle, max: 20_000))
                if let hit = passage.closest(in: hits, to: needle, pageCount: count) {
                    range = Self.range(of: hit)
                    number = range.flatMap { document.pageOfXpointer(xpointer: $0.start) }
                }
            }
            let shown = number ?? Self.page(of: unmarked, in: document)
            return (range, shown, document.xpointerAtPage(page: shown))
        }
        guard let (range, number, start) = answer, !isClosed, move == moves else { return }
        view.turner.moved()
        clearSelection()
        found = range
        page = min(Int(number) + 1, max(pageCount, 1))
        needsPlace = false
        place = Place(xpointer: start, page: nil, progress: progress, domVersion: document.domVersion(), updatedAt: 0)
        refresh()
    }

    func clearSearch() {
        guard found != nil else { return }
        found = nil
        refresh()
    }

    func select(from: CGPoint, to: CGPoint, isDone: Bool) {
        guard document != nil else { return }
        drag = (from, to)
        guard !isSelecting else { return }
        isSelecting = true
        Task {
            while let (from, to) = drag, let document {
                drag = nil
                let (question, number) = (asked, UInt32(page - 1))
                let (a, b) = (view.pixel(from), view.pixel(to))
                let new = try? await EpubEngine.run { () -> (EpubSelection, [EpubRect])? in
                    guard let s = document.select(page: number, x0: a.x, y0: a.y, x1: b.x, y1: b.y) else { return nil }
                    return (s, document.boxes(page: number, ranges: [EpubRange(start: s.start, end: s.end)])[0])
                }
                guard question == asked else { break }
                selected = new?.0
                view.selected = new?.1.map(view.points) ?? []
            }
            isSelecting = false
            finishSelecting()
        }
    }

    func finishSelecting() {
        guard !isSelecting, !view.isDragging else { return }
        guard let selected, let first = view.selected.first else { return selection = nil }
        selection = ReaderSelection(text: selected.text, rect: view.selected.dropFirst().reduce(first) { $0.union($1) })
    }

    func clearSelection() {
        drag = nil
        selected = nil
        if !view.selected.isEmpty { view.selected = [] }
        if selection != nil { selection = nil }
        if clickedHighlight != nil { clickedHighlight = nil }
    }

    func copySelection() {
        guard let selected else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(selected.text, forType: .string)
    }

    func newHighlight(color: String, note: String?) -> NewHighlight? {
        guard let selected else { return nil }
        return NewHighlight(
            text: selected.text, note: note, chapter: chapter?.title, page: Int64(page),
            start: selected.start, end: selected.end, rects: nil, color: color
        )
    }

    func clicked(_ point: CGPoint) {
        guard let document else { return }
        let (number, at) = (UInt32(page - 1), view.pixel(point))
        Task {
            guard let (link, target) = try? await EpubEngine.run({ () -> (String, UInt32?)? in
                guard let link = document.linkAt(page: number, x: at.x, y: at.y) else { return nil }
                return (link, document.pageOfLink(link: link))
            }), !isClosed else { return }
            if let target {
                wayBack.append(place)
                view.showsWayBack = true
                go(toPage: Int(target) + 1)
            } else if let url = URL(string: link), ["http", "https", "mailto"].contains(url.scheme?.lowercased()) {
                NSWorkspace.shared.open(url)
            }
        }
    }

    func goBack() {
        if let last = wayBack.popLast() { go(to: last) }
        view.showsWayBack = !wayBack.isEmpty
    }

    func changeSize(by steps: Int) { appearance.fontSize = min(max((appearance.fontSize + Double(steps) * 1.5).rounded(), 9), 60) }
}
