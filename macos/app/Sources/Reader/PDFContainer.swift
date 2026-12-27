import PDFKit

/// The PDF view with the paper colour over it. Works out the size of the pages itself,
/// as PDFKit cannot fit a page when it scrolls.
final class PDFContainer: NSView {
    static let scales: ClosedRange<CGFloat> = 0.1...8

    let pdf = QuietPDFView()
    let turner = PageTurner()
    private let paper = PaperFilter()
    /// Not the view itself, PDFKit would call itself forever
    private let links = PDFLinks()
    private unowned let pages: PDFPages
    private var waiting: (index: Int, y: CGFloat?)? = (0, nil)
    private var fittedSize = CGSize.zero
    private(set) var isFitting = false

    var isSettled: Bool { waiting == nil }
    var scroll: NSScrollView? { pdf.documentView?.enclosingScrollView }

    init(_ pages: PDFPages) {
        self.pages = pages
        super.init(frame: .zero)
        turner.source = pages
        wantsLayer = true
        pdf.pages = pages
        pdf.delegate = links
        pdf.displaysPageBreaks = true
        pdf.pageShadowsEnabled = false
        pdf.displaysRTL = pages.isRightToLeft
        pdf.displaysAsBook = true
        pdf.minScaleFactor = Self.scales.lowerBound
        pdf.maxScaleFactor = Self.scales.upperBound
        pdf.pageBreakMargins = NSEdgeInsets(top: 4, left: 6, bottom: 4, right: 6)
        pdf.document = pages.document
        addSubview(pdf)
        addSubview(paper)
        setPaper()
        setMode()
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }

    override func layout() {
        super.layout()
        pdf.frame = bounds
        paper.frame = bounds
        guard bounds.width > 50, bounds.height > 50, bounds.size != fittedSize else { return }
        fittedSize = bounds.size
        turner.stop()
        defer { turner.drawAhead() }
        fit()
        if let (index, y) = waiting {
            // PDFKit places its pages first
            pdf.layoutDocumentView()
            waiting = nil
            go(index, y: y)
        }
    }

    func go(_ index: Int, y: CGFloat?) {
        guard isSettled else {
            waiting = (index, y)
            return
        }
        guard let page = pages.document.page(at: index) else { return }
        if !pages.appearance.continuous, pdf.currentPage != page {
            pdf.go(to: page)
            fit()
        }
        pdf.go(to: page)
        if let y { scrollToTop(CGPoint(x: page.bounds(for: .cropBox).minX, y: y), on: page) }
    }

    /// Puts a point of a page at the top of the window. PDFKit's own way to go to a
    /// destination ends up elsewhere if the crop box does not begin at zero.
    private func scrollToTop(_ point: CGPoint, on page: PDFPage) {
        guard let content = pdf.documentView else { return }
        let below = pdf.bounds.maxY - pdf.convert(point, from: page).y
        scroll(to: fromTop + content.convert(CGSize(width: 0, height: below), from: pdf).height.magnitude * (below < 0 ? -1 : 1))
    }

    /// The page at a third of the window from the top. PDFKit only finds out some time after scrolling.
    var pageInView: PDFPage? {
        guard pages.appearance.continuous else { return pdf.currentPage }
        return pdf.page(for: CGPoint(x: pdf.bounds.midX, y: pdf.bounds.height * 2 / 3), nearest: true)
    }

    func scrollToTopOfPage() {
        guard !pages.appearance.continuous else { return }
        scrollToEdge(end: false)
    }

    func scrollToEdge(end: Bool) { scroll(to: end ? .greatestFiniteMagnitude : 0) }

    func scrollScreen(forward: Bool) -> Bool {
        guard let clip = scroll?.contentView else { return false }
        let from = fromTop
        scroll(to: from + clip.bounds.height * (forward ? 0.9 : -0.9))
        return abs(fromTop - from) > 1
    }

    var showsEnd: Bool {
        guard pages.appearance.continuous else {
            return pages.document.page(at: pages.pageCount - 1).map(pdf.visiblePages.contains) ?? false
        }
        return isAtEdge(end: true)
    }

    func isAtEdge(end: Bool) -> Bool { end ? fromTop >= longest - 2 : fromTop <= 2 }

    private var longest: CGFloat {
        guard let scroll, let content = pdf.documentView else { return 0 }
        return max(0, content.frame.height - scroll.contentView.bounds.height)
    }

    private var fromTop: CGFloat {
        guard let scroll, let content = pdf.documentView else { return 0 }
        let y = scroll.contentView.bounds.minY - content.frame.minY
        return content.isFlipped ? y : longest - y
    }

    private func scroll(to wanted: CGFloat) {
        guard let scroll, let content = pdf.documentView else { return }
        let new = min(max(wanted, 0), longest)
        let y = content.frame.minY + (content.isFlipped ? new : longest - new)
        scroll.contentView.scroll(to: CGPoint(x: scroll.contentView.bounds.minX, y: y))
        scroll.reflectScrolledClipView(scroll.contentView)
    }

    func fromTop(_ rect: CGRect, on page: PDFPage) -> CGRect {
        let here = pdf.convert(rect, from: page)
        return CGRect(x: here.minX, y: bounds.height - here.maxY, width: here.width, height: here.height)
    }

    func setMode() {
        let index = pages.page - 1
        isFitting = true
        pdf.displayMode = switch (pages.appearance.continuous, pages.appearance.twoPages) {
        case (true, false): .singlePageContinuous
        case (true, true): .twoUpContinuous
        case (false, false): .singlePage
        case (false, true): .twoUp
        }
        isFitting = false
        fit()
        if isSettled { go(index, y: nil) }
    }

    func fit() {
        guard bounds.width > 50, let page = pdf.currentPage ?? pages.document.page(at: 0) else { return }
        let scale: CGFloat
        if pages.appearance.fit == .zoom {
            scale = pages.appearance.zoom
        } else {
            var size = page.bounds(for: .cropBox).size
            if page.rotation % 180 != 0 { size = CGSize(width: size.height, height: size.width) }
            let margins = pdf.pageBreakMargins
            size.width += margins.left + margins.right
            size.height += margins.top + margins.bottom
            if pages.appearance.twoPages { size.width *= 2 }
            let bar = NSScroller.preferredScrollerStyle == .legacy ? NSScroller.scrollerWidth(for: .regular, scrollerStyle: .legacy) : 0
            scale = Self.scale(page: size, window: CGSize(width: bounds.width - bar, height: bounds.height), fit: pages.appearance.fit)
        }
        guard abs(scale - pdf.scaleFactor) > 0.0005 else { return }
        var top: (page: PDFPage, point: CGPoint)?
        let corner = CGPoint(x: pdf.bounds.midX, y: pdf.bounds.maxY)
        if isSettled, pages.appearance.continuous, let page = pdf.page(for: corner, nearest: true) {
            top = (page, pdf.convert(corner, to: page))
        }
        isFitting = true
        pdf.scaleFactor = min(max(scale, Self.scales.lowerBound), Self.scales.upperBound)
        if let top { scrollToTop(top.point, on: top.page) }
        isFitting = false
    }

    static func scale(page: CGSize, window: CGSize, fit: PageFit) -> CGFloat {
        guard page.width > 0, page.height > 0 else { return 1 }
        let wide = window.width / page.width
        return fit == .page ? min(wide, window.height / page.height) : wide
    }

    func setPaper() {
        paper.color = pages.paperColor
        pdf.backgroundColor = switch pages.paperColor {
        case .light: NSColor(white: 0.93, alpha: 1)
        case .sepia: NSColor(white: 0.95, alpha: 1)
        case .dark: .white
        }
    }

    func color(_ rgb: SIMD3<Double>, on paper: PaperColor) -> NSColor {
        let drawn = paper == .dark ? 1 - rgb * 0.42 : rgb
        return NSColor(srgbRed: drawn.x, green: drawn.y, blue: drawn.z, alpha: 1)
    }
}

/// Colours everything under it. The window server does the work, so it costs
/// nothing while scrolling.
final class PaperFilter: NSView {
    var color = PaperColor.light { didSet { if color != oldValue { update() } } }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer?.sublayers?.forEach { $0.frame = bounds }
        CATransaction.commit()
    }

    private func update() {
        layer?.sublayers?.forEach { $0.removeFromSuperlayer() }
        switch color {
        case .light: break
        case .sepia: add("multiplyBlendMode", color.background)
        case .dark:
            add("differenceBlendMode", .white)
            add("multiplyBlendMode", NSColor(white: 0.86, alpha: 1))
            add("screenBlendMode", color.background)
        }
    }

    private func add(_ mode: String, _ color: NSColor) {
        let new = CALayer()
        new.backgroundColor = color.cgColor
        new.compositingFilter = mode
        new.frame = bounds
        layer?.addSublayer(new)
    }
}
