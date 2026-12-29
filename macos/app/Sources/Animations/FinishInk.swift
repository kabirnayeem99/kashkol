import AppKit
import QuartzCore

/// When a book is finished, the last line of the page lifts off as ink, gathers
/// and dries into the seal that the book then wears on the shelf
struct InkScene {
    static let seconds = 1.2

    /// A dot of ink of the line: where it starts, where it goes in the pool, how late, how big
    private struct Drop {
        let from: CGPoint
        let to: CGPoint
        let delay: Double
        let size: CGFloat
    }

    let line: CGRect
    let center: CGPoint
    private let radius: CGFloat = 34
    private let paper: NSColor
    private let ink: NSColor
    private let original: CGImage?
    private let drops: [Drop]

    /// From a picture of the page, at `scale` pixels per point. Coordinates are in points, y down.
    init(page: CGImage, scale: CGFloat, paper: NSColor, ink: NSColor) {
        (self.paper, self.ink) = (paper, ink)
        let size = CGSize(width: CGFloat(page.width) / scale, height: CGFloat(page.height) / scale)
        let found = Self.lastLine(page, scale: scale, paper: paper)
        line = found.line
        original = found.line.isEmpty ? nil : page.cropping(to: found.line.applying(.init(scaleX: scale, y: scale)).integral)
        let above = (found.line.isEmpty ? size.height * 0.6 : found.line.minY) - 80
        center = CGPoint(x: size.width / 2, y: max(above, min(size.height / 2, 70)))
        var random = SystemRandomNumberGenerator()
        let center = center
        let radius = radius
        drops = found.dots.map { dot in
            let a = Double.random(in: 0..<2 * .pi, using: &random)
            let r = radius * 0.86 * CGFloat(Double.random(in: 0...1, using: &random).squareRoot())
            return Drop(
                from: dot, to: CGPoint(x: center.x + r * cos(a), y: center.y + r * sin(a)),
                delay: Double.random(in: 0...0.12, using: &random) + 0.1 * abs(dot.x - found.line.midX) / max(found.line.width, 1),
                size: CGFloat(Double.random(in: 0.8...1.35, using: &random)))
        }
    }

    var dropCount: Int { drops.count }

    /// The lowest row of writing: its box, and points of its ink
    static func lastLine(_ page: CGImage, scale: CGFloat, paper: NSColor) -> (line: CGRect, dots: [CGPoint]) {
        let (width, height) = (page.width, page.height)
        var pixels = [UInt8](repeating: 0, count: width * height)
        guard let context = CGContext(data: &pixels, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width,
                                      space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return (.zero, []) }
        context.draw(page, in: CGRect(x: 0, y: 0, width: width, height: height))
        // Paper is what most of the page is
        var counts = [Int](repeating: 0, count: 256)
        for i in stride(from: 0, to: pixels.count, by: 7) { counts[Int(pixels[i])] += 1 }
        let ground = counts.indices.max { counts[$0] < counts[$1] } ?? 255
        func isInk(_ x: Int, _ y: Int) -> Bool { abs(Int(pixels[y * width + x]) - ground) > 90 }
        // Not the very edges, where scans have shadows
        let columns = width / 20..<width - width / 20
        func isWritten(_ y: Int) -> Bool {
            var found = 0
            for x in stride(from: columns.lowerBound, to: columns.upperBound, by: 2) where isInk(x, y) { found += 1 }
            return found > 1 && found < columns.count * 2 / 5
        }
        let gap = Int(3 * scale)
        var y = height - 1 - Int(4 * scale)
        while y >= 0 {
            while y >= 0, !isWritten(y) { y -= 1 }
            guard y >= 0 else { break }
            let bottom = y
            var top = y
            while y >= 0, top - y <= gap {
                if isWritten(y) { top = y }
                y -= 1
            }
            let tall = CGFloat(bottom - top + 1) / scale
            // A rule or a speck is no line, and neither is a picture
            guard tall >= 5, tall <= 70 else { continue }
            var (left, right) = (width, 0)
            for row in top...bottom {
                for x in columns where isInk(x, row) { (left, right) = (min(left, x), max(right, x)) }
            }
            guard right > left else { continue }
            var dots: [CGPoint] = []
            var step = max(2, Int(1.6 * scale))
            repeat {
                dots = []
                for row in stride(from: top, through: bottom, by: step) {
                    for x in stride(from: left, through: right, by: step) where isInk(x, row) {
                        dots.append(CGPoint(x: CGFloat(x) / scale, y: CGFloat(row) / scale))
                    }
                }
                step += 1
            } while dots.count > 1000
            let line = CGRect(x: CGFloat(left) / scale, y: CGFloat(top) / scale, width: CGFloat(right - left + 1) / scale, height: tall)
            return (line.insetBy(dx: -2, dy: -2), dots)
        }
        return (.zero, [])
    }

    private static func mix(_ a: NSColor, _ b: NSColor, _ t: Double) -> CGColor {
        let (a, b) = (a.usingColorSpace(.sRGB)!, b.usingColorSpace(.sRGB)!)
        return CGColor(srgbRed: a.redComponent + (b.redComponent - a.redComponent) * t,
                       green: a.greenComponent + (b.greenComponent - a.greenComponent) * t,
                       blue: a.blueComponent + (b.blueComponent - a.blueComponent) * t, alpha: 1)
    }

    /// Over the page, in a context whose y goes down
    func draw(_ progress: Double, in context: CGContext) {
        let fade = 1 - Motion.smooth(0.9, 1, progress)
        context.saveGState()
        context.setAlpha(fade)
        // The paper where the line was, until all has faded
        if !line.isEmpty {
            context.setFillColor(paper.cgColor)
            context.fill(line)
            // The line itself gives way to its ink
            let still = 1 - Motion.smooth(0.08, 0.27, progress)
            if still > 0, let original {
                context.saveGState()
                context.setAlpha(still * fade)
                context.translateBy(x: line.minX, y: line.maxY)
                context.scaleBy(x: 1, y: -1)
                context.draw(original, in: CGRect(origin: .zero, size: line.size))
                context.restoreGState()
            }
        }
        let pressed = Motion.smooth(0.6, 0.74, progress)
        let wet = Motion.smooth(0.02, 0.14, progress) * (1 - Motion.smooth(0.64, 0.76, progress))
        if wet > 0 {
            let path = CGMutablePath()
            for drop in drops {
                let t = Motion.smooth(0, 1, (progress - 0.06 - drop.delay) / 0.42)
                // Up first, then across
                let lift = CGFloat(sin(.pi * t)) * 26
                let p = CGPoint(x: drop.from.x + (drop.to.x - drop.from.x) * t, y: drop.from.y + (drop.to.y - drop.from.y) * t - lift)
                let r = drop.size * (1.5 + 2.8 * Motion.smooth(0.55, 1, t))
                path.addEllipse(in: CGRect(x: p.x - r, y: p.y - r, width: 2 * r, height: 2 * r), transform: .identity)
            }
            // One path, so that drops that meet run together
            context.setAlpha(wet * fade)
            context.addPath(path)
            context.setFillColor(Self.mix(ink, FinishedSeal.coral, Motion.smooth(0.44, 0.66, progress)))
            context.fillPath()
        }
        if pressed > 0 {
            let size = radius * 2 * (1.16 - 0.16 * Motion.easeOut(pressed))
            FinishedSeal.draw(in: context, rect: CGRect(x: center.x - size / 2, y: center.y - size / 2, width: size, height: size), alpha: pressed * fade)
        }
        context.restoreGState()
    }
}

/// Lies over the page while the ink moves. A click or a key ends it, and reaches what it was meant for.
final class FinishInk: NSView {
    private let scene: InkScene
    private var progress = 0.0
    private let tween = Tween()
    private var monitor: Any?

    private init(_ scene: InkScene, frame: CGRect) {
        self.scene = scene
        super.init(frame: frame)
        wantsLayer = true
        autoresizingMask = [.width, .height]
    }

    @available(*, unavailable) required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        scene.draw(progress, in: context)
    }

    @discardableResult
    static func play(over pages: any ReaderPages, isSeen: @MainActor (NSWindow?) -> Bool = Motion.isSeen, isReduced: Bool = Motion.isReduced) -> FinishInk? {
        guard let source = pages as? any TurnSource else { return nil }
        let host = source.turnView
        source.turnView.subviews.compactMap { $0 as? FinishInk }.forEach { $0.stop() }
        guard !isReduced, isSeen(host.window), let picture = source.shownPicture() else { return nil }
        let scale = CGFloat(picture.image.width) / max(host.bounds.width, 1)
        let paper = pages.paperColor
        let view = FinishInk(InkScene(page: picture.image, scale: scale, paper: paper.background, ink: paper.text), frame: host.bounds)
        host.addSubview(view)
        view.monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .leftMouseDown, .rightMouseDown, .scrollWheel]) { [weak view] event in
            view?.stop()
            return event
        }
        view.tween.run(in: view, seconds: InkScene.seconds) { [weak view] t in
            view?.progress = t
            view?.needsDisplay = true
        } done: { [weak view] in
            view?.stop()
        }
        return view
    }

    func stop() {
        tween.cancel()
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        removeFromSuperview()
    }

    override func viewWillMove(toWindow window: NSWindow?) {
        super.viewWillMove(toWindow: window)
        guard window == nil else { return }
        tween.cancel()
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}
