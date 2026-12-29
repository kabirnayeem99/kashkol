import AppKit

final class EpubView: NSView {
    struct Mark {
        let id: Int64?
        let color: SIMD3<Double>
        let boxes: [CGRect]
    }

    private unowned let pages: EpubPages
    let turner = PageTurner()
    private var image: CGImage?
    private var drawn = Data()
    private var shownPage = 0
    private var imageScale: CGFloat = 1
    private var marks: [Mark] = []
    private var paper = PaperColor.light
    var selected: [CGRect] = [] { didSet { needsDisplay = true } }

    private let progress = NSProgressIndicator()
    private let message = NSTextField(wrappingLabelWithString: "")
    private let back = NSButton(title: "Back", target: nil, action: nil)

    init(_ pages: EpubPages) {
        self.pages = pages
        super.init(frame: .zero)
        turner.source = pages
        wantsLayer = true
        progress.style = .spinning
        progress.controlSize = .regular
        progress.isDisplayedWhenStopped = false
        message.alignment = .center
        message.isHidden = true
        back.image = NSImage(systemSymbolName: "arrow.uturn.backward", accessibilityDescription: nil)
        back.imagePosition = .imageLeading
        back.bezelStyle = .push
        back.toolTip = "Back to where the link was"
        back.isHidden = true
        back.target = self
        back.action = #selector(goBack)
        for view in [progress, message, back] { addSubview(view) }
        setAccessibilityLabel("Page")
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    /// The size in pixels of the screen, nil before there is one
    var pixels: (size: CGSize, scale: Double)? {
        guard bounds.width > 100, bounds.height > 100 else { return nil }
        let scale = window?.backingScaleFactor ?? 2
        return (CGSize(width: (bounds.width * scale).rounded(), height: (bounds.height * scale).rounded()), scale)
    }

    private var lastSize = CGSize.zero

    override func layout() {
        super.layout()
        progress.sizeToFit()
        progress.setFrameOrigin(CGPoint(x: bounds.midX - progress.frame.width / 2, y: bounds.midY - progress.frame.height / 2))
        let width = min(420, bounds.width - 60)
        let height = message.sizeThatFits(CGSize(width: width, height: 1000)).height
        message.frame = CGRect(x: bounds.midX - width / 2, y: bounds.midY - height / 2, width: width, height: height)
        back.sizeToFit()
        back.setFrameOrigin(CGPoint(x: 12, y: bounds.height - back.frame.height - 10))
        guard bounds.size != lastSize, bounds.width > 100 else { return }
        turner.stop()
        pages.layOut(after: lastSize == .zero ? .milliseconds(60) : .milliseconds(250))
        lastSize = bounds.size
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        if image != nil { pages.layOut(after: .milliseconds(100)) }
    }

    func pixel(_ point: CGPoint) -> (x: Int32, y: Int32) { (Int32(clamping: Int(point.x * imageScale)), Int32(clamping: Int(point.y * imageScale))) }

    func points(_ box: EpubRect) -> CGRect {
        let scale = pixels?.scale ?? 2
        return CGRect(x: Double(box.x) / scale, y: Double(box.y) / scale, width: Double(box.width) / scale, height: Double(box.height) / scale)
    }

    var showsProgress = false {
        didSet {
            guard showsProgress != oldValue else { return }
            guard showsProgress else {
                progress.stopAnimation(nil)
                isDimmed = false
                return
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak self] in
                if let self, showsProgress {
                    progress.startAnimation(nil)
                    isDimmed = true
                }
            }
        }
    }

    private var isDimmed = false { didSet { if isDimmed != oldValue { needsDisplay = true } } }

    var problem: String? {
        didSet {
            message.stringValue = problem ?? ""
            message.isHidden = problem == nil
            needsLayout = true
        }
    }

    var showsWayBack = false { didSet { back.isHidden = !showsWayBack } }

    @objc private func goBack() { pages.goBack() }

    func show(_ picture: EpubPageImage, of number: Int, marks: [Mark], paper: PaperColor) {
        guard let new = Picture.image(picture.pixels, width: Int(picture.width), height: Int(picture.height), info: Picture.opaque) else { return }
        (image, drawn) = (new, picture.pixels)
        shownPage = number
        imageScale = pixels?.scale ?? 2
        (self.marks, self.paper) = (marks, paper)
        needsDisplay = true
        turner.pageShown()
    }

    /// What is on screen, nil if that is not yet the page asked about
    func snapshot(of number: Int) -> CGImage? {
        guard image != nil, shownPage == number else { return nil }
        return snapshot(drawn, marks: marks, selected: selected, paper: paper)
    }

    /// Another page, as it would look
    func snapshot(_ picture: EpubPageImage, marks: [Mark], paper: PaperColor) -> CGImage? {
        snapshot(picture.pixels, marks: marks, selected: [], paper: paper)
    }

    /// Nil if the picture is not of the view's size, as right after a change of it
    private func snapshot(_ page: Data, marks: [Mark], selected: [CGRect], paper: PaperColor) -> CGImage? {
        guard let scale = pixels?.scale else { return nil }
        return Picture.draw(size: bounds.size, scale: scale, over: page) { paint($0, marks, selected, paper) }
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        guard let image else {
            context.setFillColor(pages.paperColor.background.cgColor)
            return context.fill(bounds)
        }
        context.setFillColor(paper.background.cgColor)
        context.fill(bounds)
        let size = CGSize(width: CGFloat(image.width) / imageScale, height: CGFloat(image.height) / imageScale)
        context.saveGState()
        context.translateBy(x: 0, y: size.height)
        context.scaleBy(x: 1, y: -1)
        context.interpolationQuality = .none
        context.draw(image, in: CGRect(origin: .zero, size: size))
        context.restoreGState()
        paint(context, marks, selected, paper)
        if isDimmed {
            context.setBlendMode(.normal)
            context.setFillColor(paper.background.withAlphaComponent(0.75).cgColor)
            context.fill(bounds)
        }
    }

    /// The highlights and the selection, over the page
    private func paint(_ context: CGContext, _ marks: [Mark], _ selected: [CGRect], _ paper: PaperColor) {
        context.saveGState()
        context.setBlendMode(paper == .dark ? .screen : .multiply)
        func fill(_ boxes: [CGRect], _ rgb: SIMD3<Double>) {
            let c = paper == .dark ? rgb * 0.42 : rgb
            context.setFillColor(CGColor(srgbRed: c.x, green: c.y, blue: c.z, alpha: 1))
            boxes.forEach { context.fill($0) }
        }
        for mark in marks { fill(mark.boxes, mark.color) }
        fill(selected, [0.68, 0.82, 1])
        context.restoreGState()
    }

    private var downAt: CGPoint?
    private(set) var isDragging = false
    private var edge: CGFloat { max(40, min(pages.appearance.margins, bounds.width / 3) - 6) }

    override func resetCursorRects() {
        addCursorRect(bounds.insetBy(dx: edge, dy: 0), cursor: .iBeam)
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        turner.stop()
        let point = convert(event.locationInWindow, from: nil)
        let hadSelection = pages.selection != nil || pages.clickedHighlight != nil
        pages.clearSelection()
        if event.clickCount == 2 {
            downAt = nil
            pages.select(from: point, to: point, isDone: true)
        } else {
            downAt = hadSelection && event.clickCount == 1 ? nil : point
            dragStart = point
        }
    }

    private var dragStart = CGPoint.zero

    override func mouseDragged(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        guard isDragging || hypot(point.x - dragStart.x, point.y - dragStart.y) > 3 else { return }
        isDragging = true
        downAt = nil
        pages.select(from: dragStart, to: point, isDone: false)
    }

    override func mouseUp(with event: NSEvent) {
        if isDragging {
            isDragging = false
            pages.finishSelecting()
        } else if let point = downAt, event.clickCount == 1 {
            click(point)
        }
        downAt = nil
    }

    private func click(_ point: CGPoint) {
        if let mark = marks.last(where: { $0.id != nil && $0.boxes.contains { $0.insetBy(dx: -1, dy: -1).contains(point) } }), let id = mark.id,
           let box = mark.boxes.first(where: { $0.insetBy(dx: -1, dy: -1).contains(point) }) {
            pages.clickedHighlight = ClickedHighlight(id: id, rect: box)
        } else if point.x < edge {
            turn(forward: pages.isRightToLeft)
        } else if point.x > bounds.width - edge {
            turn(forward: !pages.isRightToLeft)
        } else {
            pages.clicked(point)
        }
    }

    private func turn(forward: Bool) { if forward { pages.nextPage() } else { pages.previousPage() } }

    override func menu(for event: NSEvent) -> NSMenu? {
        guard pages.selection != nil else { return nil }
        let menu = NSMenu()
        menu.addItem(withTitle: "Copy", action: #selector(copy(_:)), keyEquivalent: "").target = self
        return menu
    }

    @objc func copy(_ sender: Any?) { pages.copySelection() }

    private var swiped = CGFloat.zero
    private var turned = false
    private var lastTurn = Date.distantPast

    override func scrollWheel(with event: NSEvent) {
        if turner.scroll(event) { return }
        if event.phase == .began || event.phase == .mayBegin { (swiped, turned) = (0, false) }
        let isSideways = abs(event.scrollingDeltaX) > abs(event.scrollingDeltaY)
        let delta = isSideways ? event.scrollingDeltaX * (pages.isRightToLeft ? -1 : 1) : event.scrollingDeltaY
        guard delta != 0 else { return }
        if event.hasPreciseScrollingDeltas {
            guard !turned, event.momentumPhase == [] else { return }
            swiped += delta
            guard abs(swiped) > 40 else { return }
            turned = true
        } else {
            guard Date.now.timeIntervalSince(lastTurn) > 0.2 else { return }
        }
        lastTurn = .now
        turn(forward: delta < 0)
    }
}
