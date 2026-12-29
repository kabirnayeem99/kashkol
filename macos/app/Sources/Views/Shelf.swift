import SwiftUI

/// The empty library: the painted bowl of the icon in a shaft of light, with a little dust.
/// Core Animation moves the dust, so the app itself does nothing while it drifts.
struct BowlScene: NSViewRepresentable {
    var picture = "bowl-named"
    var isDragging = false

    static let size = CGSize(width: 380, height: 252)

    func makeNSView(context: Context) -> BowlView { BowlView(picture: picture) }
    func updateNSView(_ view: BowlView, context: Context) { view.isDragging = isDragging }
    func sizeThatFits(_ suggestion: ProposedViewSize, nsView: BowlView, context: Context) -> CGSize? { Self.size }
    static func dismantleNSView(_ view: BowlView, coordinator: ()) { view.stop() }
}

final class BowlView: NSView {
    static let moteCount = 22
    static let maxTilt = 5 * CGFloat.pi / 180
    /// How long the dust goes on after the window stops being the key one
    static let patience: TimeInterval = 20

    private let light = CALayer()
    private let ground = CALayer()
    let bowl = CALayer()
    private(set) var motes: [CALayer] = []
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

    init(picture: String) {
        super.init(frame: NSRect(origin: .zero, size: BowlScene.size))
        wantsLayer = true
        let size = BowlScene.size
        light.frame = CGRect(origin: .zero, size: size)
        light.contents = Self.shaft
        ground.frame = CGRect(x: size.width / 2 - 90, y: 3, width: 180, height: 28)
        ground.contents = Self.shadow
        let image = NSImage(named: picture)
        bowl.contents = image?.cgImage(forProposedRect: nil, context: nil, hints: nil)
        bowl.anchorPoint = CGPoint(x: 0.5, y: 0.1)
        bowl.bounds = CGRect(x: 0, y: 0, width: 204, height: 204 * 394 / 520)
        bowl.position = CGPoint(x: size.width / 2, y: 14 + bowl.bounds.height * 0.1)
        for child in [light, ground, bowl] { layer?.addSublayer(child) }
        for index in 0..<Self.moteCount {
            let mote = CALayer()
            let side = 2.4 + CGFloat(index % 4) * 0.8
            mote.bounds = CGRect(x: 0, y: 0, width: side, height: side)
            mote.contents = Self.speck
            layer?.addSublayer(mote)
            motes.append(mote)
        }
        show(phase: 0)
        colour()
    }

    required init?(coder: NSCoder) { nil }

    deinit { observers.forEach(NotificationCenter.default.removeObserver) }

    override var intrinsicContentSize: NSSize { BowlScene.size }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func viewDidChangeEffectiveAppearance() { colour() }

    private var isDark: Bool { effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua }

    private func colour() {
        light.opacity = isDark ? 0.55 : 0.4
        ground.opacity = isDark ? 1 : 0.7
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

    /// Where a speck of dust is at a phase from 0 to 1 of its round, and how bright
    static func mote(_ index: Int, at phase: Double) -> (point: CGPoint, opacity: Float) {
        func random(_ salt: Int) -> Double {
            let x = sin(Double(index * 97 + salt * 41) * 12.9898) * 43758.5453
            return x - floor(x)
        }
        let p = (phase + random(1)).truncatingRemainder(dividingBy: 1)
        let size = BowlScene.size
        let y = size.height * (0.96 - 0.46 * (random(2) * 0.5 + p * 0.5))
        let x = shaftCentre(y) + (random(3) - 0.5) * 110 + 9 * sin(2 * .pi * (p + random(4)))
        // Fades in and out, so that the end of a round does not show
        let bright = sin(.pi * p) * (0.45 + 0.55 * random(5))
        return (CGPoint(x: x, y: y + 4 * sin(4 * .pi * (p + random(6)))), Float(bright))
    }

    func show(phase: Double) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for (index, layer) in motes.enumerated() {
            let mote = Self.mote(index, at: phase)
            (layer.position, layer.opacity) = (mote.point, reduceMotion ? 0 : mote.opacity)
        }
        CATransaction.commit()
    }

    func drift(_ on: Bool) {
        guard on != isDrifting, !(on && reduceMotion) else { return }
        isDrifting = on
        for (index, layer) in motes.enumerated() {
            guard on else {
                if let seen = layer.presentation() {
                    CATransaction.begin()
                    CATransaction.setDisableActions(true)
                    (layer.position, layer.opacity) = (seen.position, seen.opacity)
                    CATransaction.commit()
                }
                layer.removeAllAnimations()
                continue
            }
            let steps = (0...40).map { Self.mote(index, at: Double($0) / 40) }
            let path = CAKeyframeAnimation(keyPath: "position")
            path.values = steps.map { NSValue(point: $0.point) }
            let fade = CAKeyframeAnimation(keyPath: "opacity")
            fade.values = steps.map(\.opacity)
            let group = CAAnimationGroup()
            group.animations = [path, fade]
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

    private static func shaftCentre(_ y: CGFloat) -> CGFloat {
        BowlScene.size.width * 0.5 - (y - BowlScene.size.height * 0.4) * 0.55
    }

    private static func painted(width: Int, height: Int, _ colour: (Double, Double) -> (Double, Double, Double, Double)) -> CGImage? {
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        for y in 0..<height {
            for x in 0..<width {
                let (r, g, b, a) = colour(Double(x) + 0.5, Double(height - y) - 0.5)
                let i = (y * width + x) * 4
                for (k, v) in [r * a, g * a, b * a, a].enumerated() { bytes[i + k] = UInt8(max(0, min(255, v * 255))) }
            }
        }
        return image(bytes, width: width, height: height)
    }

    static func image(_ bytes: [UInt8], width: Int, height: Int) -> CGImage? {
        CGDataProvider(data: Data(bytes) as CFData).flatMap {
            CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
                    space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                    provider: $0, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
        }
    }

    private static let shaft = painted(width: Int(BowlScene.size.width), height: Int(BowlScene.size.height)) { x, y in
        let height = BowlScene.size.height
        let half = 66 + (height - y) * 0.24
        let across = max(0, 1 - pow((x - shaftCentre(y)) / half, 2))
        // Nothing at the edges of the picture, so that no edge of the light is ever cut
        let along = smooth(height * 0.05, height * 0.45, y) * smooth(height, height * 0.72, y)
        return (0.97, 0.71, 0.28, 0.46 * pow(across, 1.5) * along)
    }

    private static let shadow = painted(width: 180, height: 28) { x, y in
        let d = hypot((x - 90) / 90, (y - 14) / 14)
        return (0.16, 0.09, 0.04, 0.4 * pow(max(0, 1 - d), 1.3))
    }

    private static let speck = painted(width: 12, height: 12) { x, y in
        (0.76, 0.53, 0.22, smooth(6, 2, hypot(x - 6, y - 6)))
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
