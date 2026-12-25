import AppKit
import QuartzCore

enum Motion {
    static var isReduced: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

    /// Whether anyone would see it move
    @MainActor static func isSeen(_ window: NSWindow?) -> Bool {
        guard let window else { return false }
        return window.isVisible && !window.isMiniaturized && window.occlusionState.contains(.visible)
    }

    static func smooth(_ from: Double, _ to: Double, _ value: Double) -> Double {
        let t = min(max((value - from) / (to - from), 0), 1)
        return t * t * (3 - 2 * t)
    }

    static func easeOut(_ t: Double) -> Double { 1 - pow(1 - min(max(t, 0), 1), 3) }
}

/// Calls `step` with 0 to 1 once a frame for a while. Its display link lives only
/// that long, and it ends early if the window can no longer be seen.
@MainActor
final class Tween: NSObject {
    private var link: CADisplayLink?
    private var start = 0.0
    private var duration = 0.0
    private var step: (Double) -> Void = { _ in }
    private var done: () -> Void = {}
    private var observer: NSObjectProtocol?

    var isRunning: Bool { link != nil }

    func run(in view: NSView, seconds: Double, step: @escaping (Double) -> Void, done: @escaping () -> Void) {
        cancel()
        (duration, self.step, self.done) = (seconds, step, done)
        start = CACurrentMediaTime()
        let link = view.displayLink(target: self, selector: #selector(tick))
        link.add(to: .main, forMode: .common)
        self.link = link
        if let window = view.window {
            observer = NotificationCenter.default.addObserver(forName: NSWindow.didChangeOcclusionStateNotification, object: window, queue: .main) { [weak self, weak window] _ in
                MainActor.assumeIsolated { if !Motion.isSeen(window) { self?.finish() } }
            }
        }
        // A display that is asleep or gone sends no frames
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds + 0.3) { [weak self, weak link] in
            if let self, let link, self.link === link { finish() }
        }
    }

    @objc private func tick() {
        let t = (CACurrentMediaTime() - start) / duration
        if t >= 1 { finish() } else { step(t) }
    }

    func finish() {
        guard link != nil else { return }
        let (step, done) = (step, done)
        cancel()
        step(1)
        done()
    }

    func cancel() {
        link?.invalidate()
        link = nil
        if let observer { NotificationCenter.default.removeObserver(observer) }
        observer = nil
        (step, done) = ({ _ in }, {})
    }
}
