import Observation
import PDFKit

/// A PDF in the reader window. The file is only read: highlights are put on the
/// pages in memory, and the document is never saved.
@MainActor @Observable
final class PDFPages: ReaderPages {
    let pageCount: Int
    let contents: [ContentsEntry]
    let isRightToLeft: Bool
    let appearanceOptions: Set<AppearanceOption> = [.zoom, .continuous, .twoPages, .pageTurn]

    private(set) var page = 1
    private(set) var selection: ReaderSelection?
    var clickedHighlight: ClickedHighlight?
    var highlights: [Highlight] = [] { didSet { showHighlights() } }
    var appearance = ReaderAppearance() { didSet { if appearance != oldValue { applyAppearance(from: oldValue) } } }
    var paperColor = PaperColor.light { didSet { if paperColor != oldValue { applyPaper() } } }

    @ObservationIgnored let document: PDFDocument
    @ObservationIgnored let text: PDFText
    @ObservationIgnored private(set) var view: PDFContainer!
    @ObservationIgnored private var marks: [(page: PDFPage, annotation: PDFAnnotation)] = []
    var markedCount: Int { marks.count }
    func highlightMarks(_ index: Int) -> [PageMark] {
        guard let page = document.page(at: index) else { return [] }
        return marks.filter { $0.page == page }.map { PageMark(box: $0.annotation.bounds, color: $0.annotation.color.cgColor) }
    }
    @ObservationIgnored private var located: [Int64: [PdfBox]] = [:]
    @ObservationIgnored private var locating: Task<Void, Never>?
    @ObservationIgnored private var selecting: Task<Void, Never>?
    @ObservationIgnored private var lastBounds = CGRect.zero
    @ObservationIgnored private var observers: [NSObjectProtocol] = []

    static func open(_ url: URL, book: Book, password: String?) async throws -> PDFPages {
        let languages = book.languages
        let title = book.title
        let opened = try await offMain {
            guard let document = PDFDocument(url: url) else { throw ReaderError.unreadable }
            if document.isLocked {
                guard let password, document.unlock(withPassword: password) else { throw ReaderError.needsPassword }
            }
            guard document.pageCount > 0 else { throw ReaderError.unreadable }
            return Opened(
                document: document, contents: contents(of: document),
                isRightToLeft: isRightToLeft(document, languages: languages, title: title)
            )
        }
        return PDFPages(opened, text: PDFText(url, password: password))
    }

    private struct Opened: @unchecked Sendable {
        let document: PDFDocument
        let contents: [ContentsEntry]
        let isRightToLeft: Bool
    }

    private init(_ opened: Opened, text: PDFText) {
        document = opened.document
        pageCount = opened.document.pageCount
        contents = opened.contents
        isRightToLeft = opened.isRightToLeft
        self.text = text
        view = PDFContainer(self)
        observe()
    }

    nonisolated static func contents(of document: PDFDocument) -> [ContentsEntry] {
        var entries: [ContentsEntry] = []
        func add(_ outline: PDFOutline, depth: Int) {
            for i in 0..<outline.numberOfChildren where entries.count < 20_000 && depth < 30 {
                guard let child = outline.child(at: i) else { continue }
                let destination = child.destination ?? (child.action as? PDFActionGoTo)?.destination
                let index = destination?.page.map { document.index(for: $0) }.flatMap { $0 == NSNotFound ? nil : $0 }
                var target = index.map(String.init) ?? ""
                if index != nil, let y = destination?.point.y, y.isFinite, y != kPDFDestinationUnspecifiedValue { target += ",\(Double(y))" }
                let title = (child.label ?? "").oneLine.trimmingCharacters(in: .whitespaces)
                entries.append(ContentsEntry(id: entries.count, title: title.isEmpty ? "Untitled" : title, depth: depth, page: index.map { $0 + 1 }, target: target))
                add(child, depth: depth + 1)
            }
        }
        if let root = document.outlineRoot { add(root, depth: 0) }
        return entries
    }

    nonisolated static func isRightToLeft(_ document: PDFDocument, languages: [String], title: String) -> Bool {
        var preferences: CGPDFDictionaryRef?
        var direction: UnsafePointer<CChar>?
        if let catalog = document.documentRef?.catalog, CGPDFDictionaryGetDictionary(catalog, "ViewerPreferences", &preferences),
           let preferences, CGPDFDictionaryGetName(preferences, "Direction", &direction), let direction, String(cString: direction) == "R2L" {
            return true
        }
        guard let language = languages.first else { return title.isRightToLeft }
        return Locale.Language(identifier: language).characterDirection == .rightToLeft
    }

    private func observe() {
        func on(_ name: Notification.Name, _ object: Any?, _ action: @escaping @MainActor (PDFPages) -> Void) {
            observers.append(NotificationCenter.default.addObserver(forName: name, object: object, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { if let self { action(self) } }
            })
        }
        on(.PDFViewPageChanged, view.pdf) { $0.pageChanged() }
        on(.PDFViewSelectionChanged, view.pdf) { $0.selectionChanged() }
        on(.PDFViewScaleChanged, view.pdf) { $0.scaleChanged() }
        if let clip = view.scroll?.contentView {
            clip.postsBoundsChangedNotifications = true
            on(NSView.boundsDidChangeNotification, clip) {
                $0.updatePage()
                $0.scrolled()
            }
        }
    }

    func makeView() -> NSView { view }
    var keyView: NSView { view.pdf }

    func goBack() { if view.pdf.canGoBack { view.pdf.goBack(nil) } }

    func close() {
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        locating?.cancel()
        selecting?.cancel()
        view.turner.close()
        view.pdf.document = nil
    }

    var progress: Double { Double(page) / Double(pageCount) * 100 }
    var place: Place { Place(xpointer: nil, page: UInt32(page), progress: progress, domVersion: nil, updatedAt: 0) }
    var scrolls: Bool { appearance.continuous }

    private func pageChanged() {
        view.turner.moved()
        updatePage()
        if !appearance.continuous { view.fit() }
        selectionChanged()
        view.turner.pageShown()
    }

    private func updatePage() {
        guard view.isSettled, let current = view.pageInView else { return }
        var now = document.index(for: current) + 1
        if now < pageCount, view.showsEnd { now = pageCount }
        if now != page { page = now }
    }

    func go(toPage number: Int) { go(index: number - 1) }

    func go(to place: Place) {
        go(index: place.page.map { Int($0) - 1 } ?? Int(((place.progress ?? 0) / 100 * Double(pageCount)).rounded()) - 1)
    }

    func go(to entry: ContentsEntry) {
        let parts = entry.target.split(separator: ",")
        guard let index = parts.first.flatMap({ Int($0) }) else { return }
        go(index: index, y: parts.count > 1 ? Double(parts[1]).map { CGFloat($0) } : nil)
    }

    func go(to hit: SearchHit) {
        let parts = hit.target.split(separator: ",").compactMap { Int($0) }
        guard parts.count == 3, let target = document.page(at: parts[0]),
              let found = target.selection(for: NSRange(location: parts[1], length: parts[2])) else { return go(toPage: hit.page) }
        found.color = view.color([1, 0.6, 0.2], on: paperColor)
        view.pdf.highlightedSelections = [found]
        show(found.bounds(for: target), index: parts[0])
    }

    func clearSearch() { view.pdf.highlightedSelections = nil }

    func jump(to passage: InsideMatch) async {
        let number = passage.page.map { Int($0) } ?? Int(passage.progress / 100 * Double(pageCount)) + 1
        let index = min(max(number - 1, 0), pageCount - 1)
        for needle in passage.needles {
            let hits = await text.hits(needle, page: index, firstID: 0)
            if let hit = passage.closest(in: hits, to: needle, pageCount: pageCount) { return go(to: hit) }
        }
        go(toPage: number)
    }

    func go(to highlight: Highlight) {
        guard let first = rects(of: highlight).first, let target = document.page(at: first.page - 1) else {
            if let page = highlight.page { go(toPage: Int(page)) }
            return
        }
        show(first.rect(crop: target.bounds(for: .cropBox), rotation: target.rotation), index: first.page - 1)
    }

    private func show(_ rect: CGRect, index: Int) {
        guard let target = document.page(at: index) else { return }
        if view.isSettled, view.pdf.visiblePages.contains(target),
           view.pdf.bounds.insetBy(dx: 0, dy: 20).contains(view.pdf.convert(rect, from: target)) { return }
        go(index: index, y: rect.maxY + 90)
    }

    private func go(index wanted: Int, y: CGFloat? = nil) {
        let index = min(max(wanted, 0), pageCount - 1)
        view.turner.moved()
        if page != index + 1 { page = index + 1 }
        view.go(index, y: y)
        updatePage()
    }

    func nextPage() {
        guard view.pdf.canGoToNextPage else { return view.scrollToEdge(end: true) }
        curl(forward: true)
    }

    func previousPage() { previousPage(toEnd: false) }

    /// Scrolling up arrives at the bottom of the page before
    func previousPage(toEnd: Bool) {
        guard view.pdf.canGoToPreviousPage else { return view.scrollToEdge(end: false) }
        curl(forward: false, toEnd: toEnd)
    }

    private func curl(forward: Bool, toEnd: Bool = false) {
        func change() {
            step(forward: forward)
            if toEnd { view.scrollToEdge(end: true) }
        }
        guard canCurl, let number = neighbour(forward: forward) else { return change() }
        view.turner.turn(to: number, forward: forward, showing: toEnd ? { self.endPicture(number) } : nil, change)
    }

    func step(forward: Bool) {
        if forward { view.pdf.goToNextPage(nil) } else { view.pdf.goToPreviousPage(nil) }
        view.scrollToTopOfPage()
        settleAcross()
        view.turner.pageShown()
    }

    func nextScreen() { if !view.scrollScreen(forward: true) { nextPage() } }

    func previousScreen() {
        if view.scrollScreen(forward: false) { return }
        guard view.pdf.canGoToPreviousPage else { return }
        previousPage(toEnd: !appearance.continuous)
    }

    func search(_ query: String, found: @escaping @MainActor ([SearchHit]) -> Void) async {
        var count = 0
        for index in 0..<pageCount {
            guard !Task.isCancelled else { return }
            let hits = await text.hits(query, page: index, firstID: count)
            guard !Task.isCancelled else { return }
            count += hits.count
            if !hits.isEmpty { found(hits) }
        }
    }

    /// The small menu would stay behind. PDFKit also tells of moves that are none.
    private func scrolled() {
        guard let now = view.scroll?.contentView.bounds, now != lastBounds else { return }
        lastBounds = now
        if !appearance.continuous { view.turner.drawAhead() }
        if clickedHighlight != nil { clickedHighlight = nil }
        selectionChanged()
    }

    private func selectionChanged() {
        if selection != nil { selection = nil }
        selecting?.cancel()
        guard view.pdf.currentSelection != nil else { return }
        selecting = Task { [weak self] in
            repeat {
                try? await Task.sleep(for: .milliseconds(180))
                if Task.isCancelled { return }
            } while NSEvent.pressedMouseButtons != 0
            self?.updateSelection()
        }
    }

    private func updateSelection() {
        guard let selected = view.pdf.currentSelection, let text = selected.string?.oneLine.trimmingCharacters(in: .whitespaces), !text.isEmpty else { return }
        let visible = Set(view.pdf.visiblePages)
        guard let shown = selected.pages.first(where: visible.contains) else { return }
        selection = ReaderSelection(text: text, rect: view.fromTop(selected.bounds(for: shown), on: shown))
    }

    func newHighlight(color: String, note: String?) -> NewHighlight? {
        guard let selected = view.pdf.currentSelection, let text = selected.string?.oneLine.trimmingCharacters(in: .whitespaces), !text.isEmpty else { return nil }
        let rects = rects(of: selected)
        guard let first = rects.first else { return nil }
        let chapter = contents.last { ($0.page ?? .max) <= first.page }?.title
        return NewHighlight(
            text: text, note: note, chapter: chapter, page: Int64(first.page),
            start: nil, end: nil, rects: PdfBox.json(rects), color: color
        )
    }

    func rects(of selection: PDFSelection) -> [PdfBox] {
        selection.selectionsByLine().flatMap { line in
            line.pages.compactMap { page in
                let box = line.bounds(for: page)
                guard box.width > 0.5, box.height > 0.5 else { return nil }
                return PdfBox(box, page: document.index(for: page) + 1, crop: page.bounds(for: .cropBox))
            }
        }
    }

    func copySelection() { view.pdf.copy(nil) }

    func clearSelection() {
        view.pdf.clearSelection()
        selection = nil
        clickedHighlight = nil
    }

    private func rects(of highlight: Highlight) -> [PdfBox] {
        let saved = PdfBox.list(highlight.rects).filter { $0.page <= pageCount }
        return saved.isEmpty ? located[highlight.id] ?? [] : saved
    }

    private func showHighlights() {
        for (page, annotation) in marks { page.removeAnnotation(annotation) }
        marks = []
        var unknown: [Highlight] = []
        for highlight in highlights {
            let rects = rects(of: highlight)
            if rects.isEmpty, located[highlight.id] == nil { unknown.append(highlight) }
            for rect in rects {
                guard let page = document.page(at: rect.page - 1) else { continue }
                let box = rect.rect(crop: page.bounds(for: .cropBox), rotation: page.rotation)
                let mark = HighlightMark(bounds: box, forType: .highlight, withProperties: nil)
                mark.highlightID = highlight.id
                mark.color = view.color(HighlightColor.rgb(highlight.color), on: paperColor)
                page.addAnnotation(mark)
                marks.append((page, mark))
            }
        }
        locate(unknown)
    }

    /// Looks for the text of highlights that KOReader gave no usable boxes
    private func locate(_ unknown: [Highlight]) {
        locating?.cancel()
        guard !unknown.isEmpty else { return }
        locating = Task { [weak self, text] in
            var foundSome = false
            for highlight in unknown {
                guard let number = highlight.page, number > 0, number <= self?.pageCount ?? 0 else { continue }
                let range = await text.range(of: highlight.text, page: Int(number) - 1)
                guard !Task.isCancelled, let self else { return }
                let selection = range.flatMap { self.document.page(at: Int(number) - 1)?.selection(for: $0) }
                located[highlight.id] = selection.map { self.rects(of: $0) } ?? []
                foundSome = foundSome || selection != nil
            }
            if foundSome { self?.showHighlights() }
        }
    }

    func clicked(_ point: CGPoint, on page: PDFPage) -> Bool {
        guard let mark = marks.last(where: { $0.page == page && $0.annotation.bounds.insetBy(dx: -1, dy: -1).contains(point) }),
              let id = (mark.annotation as? HighlightMark)?.highlightID else { return false }
        clickedHighlight = ClickedHighlight(id: id, rect: view.fromTop(mark.annotation.bounds, on: page))
        return true
    }

    private func applyAppearance(from old: ReaderAppearance) {
        if (appearance.continuous, appearance.twoPages) != (old.continuous, old.twoPages) { view.setMode() }
        if (appearance.fit, appearance.zoom) != (old.fit, old.zoom) { view.fit() }
        view.turner.stop()
        view.turner.drawAhead()
    }

    private func applyPaper() {
        view.setPaper()
        showHighlights()
        view.turner.drawAhead()
    }

    private func scaleChanged() {
        guard view.isSettled, !view.isFitting else { return }
        appearance.zoom = view.pdf.scaleFactor
        appearance.fit = .zoom
    }

    func changeSize(by steps: Int) {
        var new = appearance
        new.zoom = min(max(view.pdf.scaleFactor * pow(1.15, Double(steps)), PDFContainer.scales.lowerBound), PDFContainer.scales.upperBound)
        new.fit = .zoom
        appearance = new
    }
}

final class HighlightMark: PDFAnnotation {
    var highlightID: Int64 = 0

    /// Flat boxes, the ones PDFKit draws are rounded and stick out
    override func draw(with box: PDFDisplayBox, in context: CGContext) {
        context.saveGState()
        page?.transform(context, for: box)
        context.setBlendMode(.multiply)
        context.setFillColor(color.cgColor)
        context.fill(bounds)
        context.restoreGState()
    }
}
