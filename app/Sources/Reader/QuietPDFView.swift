import PDFKit

/// PDFKit's view without the things that belong to the window here, and
/// with swiping through single pages
final class QuietPDFView: PDFView {
    weak var pages: PDFPages?
    private var swiped = CGFloat.zero
    private var turned = false
    private var lastTurn = Date.distantPast

    override func mouseDown(with event: NSEvent) {
        pages?.clickedHighlight = nil
        pages?.view.turner.stop()
        let start = event.locationInWindow
        super.mouseDown(with: event)
        // PDFKit can follow the mouse itself until it is up
        if NSEvent.pressedMouseButtons == 0 {
            let last = NSApp.currentEvent
            clicked(from: start, to: last?.type == .leftMouseUp ? last?.locationInWindow ?? start : start, event)
            downAt = nil
        } else {
            downAt = start
        }
    }

    private var downAt: CGPoint?

    override func mouseUp(with event: NSEvent) {
        super.mouseUp(with: event)
        if let start = downAt { clicked(from: start, to: event.locationInWindow, event) }
        downAt = nil
    }

    private func clicked(from start: CGPoint, to end: CGPoint, _ event: NSEvent) {
        guard event.clickCount == 1, hypot(end.x - start.x, end.y - start.y) < 3, currentSelection?.string?.isEmpty ?? true else { return }
        let point = convert(start, from: nil)
        guard !areaOfInterest(for: point).contains(.linkArea), let page = page(for: point, nearest: false) else { return }
        _ = pages?.clicked(convert(point, to: page), on: page)
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        guard currentSelection != nil else { return nil }
        let menu = NSMenu()
        menu.addItem(withTitle: "Copy", action: #selector(copy(_:)), keyEquivalent: "").target = self
        return menu
    }

    override func selectAll(_ sender: Any?) {
        guard let page = currentPage else { return }
        setCurrentSelection(page.selection(for: page.bounds(for: .cropBox)), animate: false)
    }

    override func scrollWheel(with event: NSEvent) {
        guard let pages, !pages.appearance.continuous, !event.modifierFlags.contains(.command) else { return super.scrollWheel(with: event) }
        if pages.view.turner.scroll(event) { return }
        if event.phase == .began || event.phase == .mayBegin { (swiped, turned) = (0, false) }
        let isSideways = abs(event.scrollingDeltaX) > abs(event.scrollingDeltaY)
        let delta = isSideways ? event.scrollingDeltaX * (pages.isRightToLeft ? -1 : 1) : event.scrollingDeltaY
        guard delta != 0 else { return }
        let forward = delta < 0
        let canScroll = isSideways ? pages.view.isWide && !pages.canCurl : !pages.view.isAtEdge(end: forward)
        if canScroll, swiped == 0 {
            turned = true
            return super.scrollWheel(with: event)
        }
        if event.hasPreciseScrollingDeltas {
            guard !turned, event.momentumPhase == [] else { return }
            swiped += delta
            guard abs(swiped) > 40 else { return }
            turned = true
        } else {
            guard Date.now.timeIntervalSince(lastTurn) > 0.2 else { return }
        }
        lastTurn = .now
        swiped = 0
        if forward {
            pages.nextPage()
        } else {
            pages.previousPage(toEnd: !isSideways)
        }
    }
}

final class PDFLinks: NSObject, PDFViewDelegate {
    func pdfViewWillClick(onLink sender: PDFView, with url: URL) {
        if ["http", "https", "mailto"].contains(url.scheme?.lowercased()) { NSWorkspace.shared.open(url) }
    }
}

extension PDFContainer {
    var isWide: Bool {
        guard let scroll, let content = pdf.documentView else { return false }
        return content.frame.width > scroll.contentView.bounds.width + 2
    }
}
