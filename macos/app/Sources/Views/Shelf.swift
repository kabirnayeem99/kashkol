import SwiftUI

/// The empty library: the paper bowl of the icon, with a few scraps of coloured paper rising from it.
/// Core Animation moves the scraps, so the app itself does nothing while they drift.
struct BowlScene: NSViewRepresentable {
    var isDragging = false

    static let size = CGSize(width: 380, height: 252)

    func makeNSView(context: Context) -> BowlView { BowlView() }
    func updateNSView(_ view: BowlView, context: Context) { view.isDragging = isDragging }
    func sizeThatFits(_ suggestion: ProposedViewSize, nsView: BowlView, context: Context) -> CGSize? { Self.size }
    static func dismantleNSView(_ view: BowlView, coordinator: ()) { view.stop() }
}

final class BowlView: NSView {
    struct Scrap {
        let point: CGPoint
        let turn: Double
        let opacity: Float
    }

    static let scrapCount = 9
    /// The part of the height a scrap rises through, and the width they are spread over
    private static let scrapsFrom = 0.5
    private static let scrapsTo = 0.95
    private static let scrapsWidth = 250.0
    private static let scrapSway = 8.0
    private static let bowlWidth: CGFloat = 232
    /// The inks of the logo that show on a light and on a dark window
    private static let inks = [
        NSColor(srgbRed: 1, green: 0.72, blue: 0.11, alpha: 1), NSColor(srgbRed: 1, green: 0.30, blue: 0.21, alpha: 1),
        NSColor(srgbRed: 0.23, green: 0.33, blue: 0.93, alpha: 1), NSColor(srgbRed: 1, green: 0.52, blue: 0.68, alpha: 1),
    ]
    static let maxTilt = 5 * CGFloat.pi / 180
    /// How long the scraps go on after the window stops being the key one
    static let patience: TimeInterval = 20

    let bowl = CALayer()
    private(set) var scraps: [CAShapeLayer] = []
    private(set) var isDrifting = false
    private var rest: DispatchWorkItem?
    private var follow: Timer?
    private var observers: [NSObjectProtocol] = []
    private var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

    var isDragging = false {
        didSet {
            guard isDragging != oldValue else { return }
            follow?.invalidate()
            follow = nil
            guard isDragging, !reduceMotion else { return tilt(to: 0) }
            // Only asks where the pointer is, so the drop itself is left alone
            let timer = Timer(timeInterval: 1.0 / 30, repeats: true) { [weak self] _ in self?.followPointer() }
            RunLoop.main.add(timer, forMode: .common)
            follow = timer
            followPointer()
        }
    }

    init() {
        super.init(frame: NSRect(origin: .zero, size: BowlScene.size))
        wantsLayer = true
        let size = BowlScene.size
        let image = NSImage(named: "bowl")?.cgImage(forProposedRect: nil, context: nil, hints: nil)
        bowl.contents = image
        let shape = image.map { CGFloat($0.height) / CGFloat($0.width) } ?? 1
        bowl.anchorPoint = CGPoint(x: 0.5, y: 0.1)
        bowl.bounds = CGRect(x: 0, y: 0, width: Self.bowlWidth, height: Self.bowlWidth * shape)
        bowl.position = CGPoint(x: size.width / 2, y: 6 + bowl.bounds.height * 0.1)
        for index in 0..<Self.scrapCount {
            let scrap = CAShapeLayer()
            scrap.path = Self.torn(side: 7 + CGFloat(index % 3) * 2.5, leaning: CGFloat(index % 4) * 0.12)
            scrap.fillColor = Self.inks[index % Self.inks.count].cgColor
            layer?.addSublayer(scrap)
            scraps.append(scrap)
        }
        // In front, so that the scraps come out of it
        layer?.addSublayer(bowl)
        show(phase: 0)
    }

    required init?(coder: NSCoder) { nil }

    deinit { observers.forEach(NotificationCenter.default.removeObserver) }

    override var intrinsicContentSize: NSSize { BowlScene.size }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// A small piece of paper with four uneven sides, around its own middle
    private static func torn(side: CGFloat, leaning: CGFloat) -> CGPath {
        let path = CGMutablePath()
        let half = side / 2
        path.addLines(between: [
            CGPoint(x: -half, y: -half * (0.7 + leaning)), CGPoint(x: half * (0.8 + leaning), y: -half),
            CGPoint(x: half, y: half * (0.9 - leaning)), CGPoint(x: -half * (0.6 + leaning), y: half),
        ])
        path.closeSubpath()
        return path
    }

    override func viewDidMoveToWindow() {
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        guard let window else { return stop() }
        let names = [NSWindow.didChangeOcclusionStateNotification, NSWindow.didMiniaturizeNotification,
                     NSWindow.didDeminiaturizeNotification, NSWindow.didBecomeKeyNotification, NSWindow.didResignKeyNotification]
        observers = names.map { name in
            NotificationCenter.default.addObserver(forName: name, object: window, queue: .main) { [weak self] _ in self?.attend() }
        }
        attend()
    }

    private func attend() {
        rest?.cancel()
        rest = nil
        guard let window, window.occlusionState.contains(.visible), !window.isMiniaturized else { return drift(false) }
        drift(true)
        guard !window.isKeyWindow else { return }
        let item = DispatchWorkItem { [weak self] in self?.drift(false) }
        rest = item
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.patience, execute: item)
    }

    func stop() {
        rest?.cancel()
        isDragging = false
        drift(false)
    }

    /// Where a scrap of paper is at a phase from 0 to 1 of its round, how far it has turned, and how much of it shows
    static func scrap(_ index: Int, at phase: Double) -> Scrap {
        func random(_ salt: Int) -> Double {
            let x = sin(Double(index * 97 + salt * 41) * 12.9898) * 43758.5453
            return x - floor(x)
        }
        let p = (phase + Double(index) / Double(scrapCount)).truncatingRemainder(dividingBy: 1)
        let size = BowlScene.size
        let y = size.height * (scrapsFrom + (scrapsTo - scrapsFrom) * p)
        let across = Double(index) / Double(scrapCount - 1) - 0.5
        let x = size.width * 0.5 + across * scrapsWidth * (0.7 + 0.5 * p) + scrapSway * sin(2 * .pi * (p + random(4)))
        // Fades in and out, so that the end of a round does not show
        return Scrap(point: CGPoint(x: x, y: y), turn: .pi * (random(3) + 0.6 * sin(2 * .pi * p)), opacity: Float(min(1, 1.6 * sin(.pi * p))))
    }

    func show(phase: Double) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for (index, layer) in scraps.enumerated() {
            let scrap = Self.scrap(index, at: phase)
            layer.position = scrap.point
            layer.opacity = scrap.opacity
            layer.transform = CATransform3DMakeRotation(scrap.turn, 0, 0, 1)
        }
        CATransaction.commit()
    }

    func drift(_ on: Bool) {
        guard on != isDrifting, !(on && reduceMotion) else { return }
        isDrifting = on
        for (index, layer) in scraps.enumerated() {
            guard on else {
                if let seen = layer.presentation() {
                    CATransaction.begin()
                    CATransaction.setDisableActions(true)
                    (layer.position, layer.opacity, layer.transform) = (seen.position, seen.opacity, seen.transform)
                    CATransaction.commit()
                }
                layer.removeAllAnimations()
                continue
            }
            let steps = (0...40).map { Self.scrap(index, at: Double($0) / 40) }
            let path = CAKeyframeAnimation(keyPath: "position")
            path.values = steps.map { NSValue(point: $0.point) }
            let fade = CAKeyframeAnimation(keyPath: "opacity")
            fade.values = steps.map(\.opacity)
            let turn = CAKeyframeAnimation(keyPath: "transform.rotation.z")
            turn.values = steps.map(\.turn)
            let group = CAAnimationGroup()
            group.animations = [path, fade, turn]
            group.duration = 16 + Double(index % 7) * 2
            group.repeatCount = .infinity
            group.preferredFrameRateRange = CAFrameRateRange(minimum: 8, maximum: 30, preferred: 20)
            layer.add(group, forKey: "drift")
        }
    }

    static func tiltAngle(pointer x: CGFloat, centre: CGFloat, reach: CGFloat) -> CGFloat {
        -maxTilt * max(-1, min(1, (x - centre) / max(reach, 1)))
    }

    private func followPointer() {
        guard let window else { return }
        let x = convert(window.mouseLocationOutsideOfEventStream, from: nil).x
        tilt(to: Self.tiltAngle(pointer: x, centre: bounds.midX, reach: bounds.width / 2))
    }

    func tilt(to angle: CGFloat) {
        CATransaction.begin()
        CATransaction.setAnimationDuration(0.25)
        bowl.transform = CATransform3DMakeRotation(angle, 0, 0, 1)
        CATransaction.commit()
    }

    static func image(_ bytes: [UInt8], width: Int, height: Int) -> CGImage? {
        CGDataProvider(data: Data(bytes) as CFData).flatMap {
            CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
                    space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                    provider: $0, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        }
    }
}

func smooth(_ from: Double, _ to: Double, _ x: Double) -> Double {
    let t = max(0, min(1, (x - from) / (to - from)))
    return t * t * (3 - 2 * t)
}

/// Takes no drop, only tells whether something is being dragged over it
struct DragWatcher: NSViewRepresentable {
    @Binding var isDragging: Bool

    func makeNSView(context: Context) -> NSView {
        let view = View()
        view.registerForDraggedTypes([.fileURL])
        view.changed = { isDragging = $0 }
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {}

    private final class View: NSView {
        var changed: (Bool) -> Void = { _ in }
        override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
            changed(true)
            return []
        }
        override func draggingExited(_ sender: NSDraggingInfo?) { changed(false) }
        override func draggingEnded(_ sender: NSDraggingInfo) { changed(false) }
    }
}
