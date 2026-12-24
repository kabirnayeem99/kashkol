import AppKit
import QuartzCore

enum PageTurn: String, Codable { case curl, none }

/// A page or spread as the view shows it
struct TurnPicture {
    /// The whole view
    let image: CGImage
    /// Where the paper is in it, in pixels from the top left
    let page: CGRect
    let spread: Bool
}

/// What the curl needs from a book
@MainActor
protocol TurnSource: AnyObject {
    var turnView: NSView { get }
    var turnsRightToLeft: Bool { get }
    var canCurl: Bool { get }
    var turnPaper: NSColor { get }
    var pageNow: Int { get }
    /// Changes whenever a page drawn ahead is no longer right
    var turnStamp: AnyHashable { get }
    /// The page that turning gives, nil at either end
    func neighbour(forward: Bool) -> Int?
    /// What is on screen, at once
    func shownPicture() -> TurnPicture?
    /// Draws a page before it is wanted, in the background
    func picture(of page: Int) async -> TurnPicture?
    func turn(to page: Int, forward: Bool)
}

/// Turns pages with a curl. The book changes page at once, or when a drag is let go
/// past the middle, and the curl is only laid over it.
@MainActor
final class PageTurner {
    enum Phase { case began, changed, ended, cancelled }

    weak var source: (any TurnSource)?
    var isSeen: (NSWindow?) -> Bool = Motion.isSeen
    var isReduced: () -> Bool = { Motion.isReduced }

    private let tween = Tween()
    private var view: CurlView?
    private var turning: Turn?
    private var drawn: [Int: (stamp: AnyHashable, picture: TurnPicture)] = [:]
    private var ahead: Task<Void, Never>?
    private var lastTurn = Date.distantPast
    private var isTurning = false
    private var waitsForPage = false
    private var hasArrived = false

    /// How far the sheet on screen is turned, nil when there is none
    var progress: Double? { turning?.shown }
    var pagesKept: [Int] { drawn.keys.sorted() }
    var curlView: NSView? { view }

    private struct Turn {
        let faces: CurlFaces
        /// Going back over a single page, the sheet comes down instead of lifting
        let comesBack: Bool
        var shown = 0.0
    }

    /// For keys, clicks and scrolling: a short curl, or none when they come fast
    func turn(to page: Int, forward: Bool, showing picture: (() -> TurnPicture?)? = nil, _ change: () -> Void) {
        let quick = Date.now.timeIntervalSince(lastTurn) < 0.35 || Self.isRepeat
        lastTurn = .now
        stop()
        guard !quick, let turn = make(page, forward: forward, showing: picture), show(turn) else { return change() }
        perform(change)
        tween.run(in: source!.turnView, seconds: 0.3) { [weak self] t in
            self?.move(to: Motion.smooth(0, 1, t) * 0.5 + t * 0.5)
        } done: { [weak self] in
            self?.arrived()
        }
    }

    private static var isRepeat: Bool {
        guard let event = NSApp.currentEvent, event.type == .keyDown else { return false }
        return event.isARepeat
    }

    private func perform(_ change: () -> Void) {
        isTurning = true
        waitsForPage = true
        change()
        isTurning = false
    }

    /// The page changed by some other way
    func moved() { if !isTurning { stop() } }

    /// The view has drawn its page
    func pageShown() {
        waitsForPage = false
        if hasArrived { remove() }
        drawAhead()
    }

    func stop() {
        tween.cancel()
        drag = nil
        if gesture == .drag { gesture = .other }
        remove()
    }

    func close() {
        stop()
        ahead?.cancel()
        ahead = nil
        drawn = [:]
    }

    private func remove() {
        view?.removeFromSuperview()
        view = nil
        turning = nil
        hasArrived = false
    }

    private func arrived() {
        // The view may still be drawing the new page
        guard waitsForPage else { return remove() }
        hasArrived = true
        let mine = view
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self, weak mine] in
            if let self, let mine, view === mine, !tween.isRunning { remove() }
        }
    }

    // MARK: Drawing ahead

    /// The pages on both sides, once the reader rests
    func drawAhead(after delay: Duration = .milliseconds(200)) {
        ahead?.cancel()
        ahead = Task { [weak self] in
            if delay > .zero { try? await Task.sleep(for: delay) }
            guard !Task.isCancelled, let self, let source else { return }
            guard source.canCurl, !isReduced(), isSeen(source.turnView.window) else { return drawn = [:] }
            _ = await Task.detached { CurlRenderer.shared }.value
            let wanted = [source.pageNow, source.neighbour(forward: true), source.neighbour(forward: false)].compactMap { $0 }
            let stamp = source.turnStamp
            drawn = drawn.filter { wanted.contains($0.key) && $0.value.stamp == stamp }
            for page in wanted where drawn[page] == nil {
                let picture = await source.picture(of: page)
                guard !Task.isCancelled, stamp == source.turnStamp else { return }
                if let picture { drawn[page] = (stamp, picture) }
            }
        }
    }

    func finishDrawingAhead() async { await ahead?.value }

    private func kept(_ page: Int) -> TurnPicture? {
        guard let known = drawn[page], known.stamp == source?.turnStamp else { return nil }
        return known.picture
    }

    // MARK: The sheet

    private func make(_ page: Int, forward: Bool, showing picture: (() -> TurnPicture?)?) -> Turn? {
        guard let source, source.canCurl, !isReduced(), isSeen(source.turnView.window), let renderer = CurlRenderer.shared,
              let target = picture?() ?? kept(page), let current = kept(source.pageNow) ?? source.shownPicture(),
              current.image.width == target.image.width, current.image.height == target.image.height else { return nil }
        let spread = current.spread
        let comesBack = !spread && !forward
        let (old, new) = comesBack ? (target, current) : (current, target)
        guard let oldTexture = renderer.texture(old.image), let newTexture = renderer.texture(new.image) else { return nil }
        let rtl = source.turnsRightToLeft
        let onRight = spread ? forward != rtl : !rtl
        var sheet = old.page
        if spread {
            let middle = CGFloat(old.image.width) / 2
            sheet = CGRect(x: onRight ? middle : sheet.minX, y: sheet.minY, width: onRight ? sheet.maxX - middle : middle - sheet.minX, height: sheet.height)
        }
        let c = source.turnPaper.usingColorSpace(.sRGB) ?? .white
        let paper = SIMD4(Float(c.redComponent), Float(c.greenComponent), Float(c.blueComponent), 1)
        return Turn(faces: CurlFaces(old: oldTexture, new: newTexture, sheet: sheet, spread: spread, mirrored: !onRight, paper: paper), comesBack: comesBack)
    }

    private func show(_ turn: Turn) -> Bool {
        guard let source, let renderer = CurlRenderer.shared else { return false }
        let host = source.turnView
        let new = CurlView(renderer.device, frame: host.bounds, pixels: CGSize(width: turn.faces.old.width, height: turn.faces.old.height))
        // Under anything that floats over the page, such as the way back from a link
        if let button = host.subviews.first(where: { $0 is NSButton }) {
            host.addSubview(new, positioned: .below, relativeTo: button)
        } else {
            host.addSubview(new)
        }
        view = new
        turning = turn
        move(to: 0)
        return true
    }

    private func move(to t: Double) {
        guard var turn = turning, let view, let renderer = CurlRenderer.shared else { return }
        turn.shown = t
        turning = turn
        renderer.draw(turn.faces, progress: turn.comesBack ? 1 - t : t, in: view.metal)
    }

    /// The frame that would be on screen, for tests
    func currentFrame() -> CGImage? {
        turning.flatMap { CurlRenderer.shared?.picture($0.faces, progress: $0.comesBack ? 1 - $0.shown : $0.shown) }
    }

    func finishAnimating() { tween.finish() }

    // MARK: The trackpad

    private enum Gesture { case undecided, drag, other }

    private struct Drag {
        let page: Int
        let forward: Bool
        /// The sign of the finger movement that turns
        let sign: CGFloat
        let distance: CGFloat
        var travel: CGFloat = 0
        var samples: [(time: TimeInterval, progress: Double)] = []

        var progress: Double { min(max(Double(travel * sign / distance), 0), 1) }
    }

    private var gesture: Gesture?
    private var drag: Drag?
    private var sum = CGSize.zero

    /// True if the event belongs to a dragged page and nothing else is to be done with it
    func scroll(_ event: NSEvent) -> Bool {
        guard event.hasPreciseScrollingDeltas else { return false }
        // The glide after the fingers are up
        if event.momentumPhase != [] { return gesture == .drag || gesture == .other && turnedByDrag }
        let phase: Phase
        switch event.phase {
        case .began, .mayBegin: phase = .began
        case .changed: phase = .changed
        case .ended: phase = .ended
        case .cancelled: phase = .cancelled
        default: return false
        }
        // With "natural" scrolling off, the deltas run against the fingers
        let way: CGFloat = event.isDirectionInvertedFromDevice ? 1 : -1
        return swipe(dx: event.scrollingDeltaX * way, dy: event.scrollingDeltaY * way, phase: phase, time: event.timestamp)
    }

    private var turnedByDrag = false

    /// A two-finger movement: `dx` is how far the fingers went to the right
    @discardableResult
    func swipe(dx: CGFloat, dy: CGFloat, phase: Phase, time: TimeInterval) -> Bool {
        if phase == .began {
            if drag != nil || tween.isRunning { stop() }
            (gesture, sum, turnedByDrag) = (.undecided, .zero, false)
            // Should they not be there, for a window that was hidden until now
            if let source, [true, false].contains(where: { source.neighbour(forward: $0).map { kept($0) == nil } ?? false }) { drawAhead(after: .zero) }
        }
        switch gesture {
        case .undecided:
            sum.width += dx
            sum.height += dy
            if phase == .ended || phase == .cancelled { gesture = nil }
            guard phase != .ended, phase != .cancelled, max(abs(sum.width), abs(sum.height)) > 6 else { return false }
            gesture = .other
            guard abs(sum.width) > abs(sum.height), begin(sum.width) else { return false }
            gesture = .drag
            pull(by: sum.width, time: time)
            return true
        case .drag:
            if phase == .ended || phase == .cancelled {
                release(cancelled: phase == .cancelled, time: time)
                gesture = .other
            } else {
                pull(by: dx, time: time)
            }
            return true
        case .other:
            return turnedByDrag
        case nil:
            return false
        }
    }

    private func begin(_ dx: CGFloat) -> Bool {
        guard let source else { return false }
        stop()
        let forward = (dx < 0) != source.turnsRightToLeft
        guard let page = source.neighbour(forward: forward), let turn = make(page, forward: forward, showing: nil), show(turn) else { return false }
        let width = turn.faces.sheet.width / (source.turnView.window?.backingScaleFactor ?? 2)
        drag = Drag(page: page, forward: forward, sign: dx < 0 ? -1 : 1, distance: min(max(width, 220), 520))
        turnedByDrag = true
        return true
    }

    private func pull(by dx: CGFloat, time: TimeInterval) {
        guard var drag else { return }
        drag.travel += dx
        drag.samples = drag.samples.suffix(5) + [(time, drag.progress)]
        self.drag = drag
        move(to: drag.progress)
    }

    private func release(cancelled: Bool, time: TimeInterval) {
        guard let drag else { return }
        self.drag = nil
        let t = drag.progress
        let recent = drag.samples.filter { time - $0.time < 0.12 }
        var speed = 0.0
        if let first = recent.first, let last = recent.last, last.time > first.time {
            speed = (last.progress - first.progress) / (last.time - first.time)
        }
        let turns = !cancelled && (speed > 1.2 && t > 0.03 || t > 0.5 && speed > -0.6)
        if turns {
            lastTurn = .now
            perform { source?.turn(to: drag.page, forward: drag.forward) }
        }
        guard let view else { return }
        let end = turns ? 1.0 : 0.0
        tween.run(in: view, seconds: 0.1 + 0.22 * abs(end - t)) { [weak self] part in
            self?.move(to: t + (end - t) * Motion.easeOut(part))
        } done: { [weak self] in
            if turns { self?.arrived() } else { self?.remove() }
        }
    }
}

/// Lies over the page only while a sheet moves, and lets every click through
final class CurlView: NSView {
    let metal = CAMetalLayer()

    init(_ device: MTLDevice, frame: CGRect, pixels: CGSize) {
        super.init(frame: frame)
        metal.device = device
        metal.pixelFormat = .bgra8Unorm
        metal.colorspace = Picture.space
        metal.drawableSize = pixels
        metal.presentsWithTransaction = true
        metal.isOpaque = true
        wantsLayer = true
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }

    override func makeBackingLayer() -> CALayer { metal }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}
