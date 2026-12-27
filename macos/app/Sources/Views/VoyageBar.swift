import SwiftUI

/// The bottom bar for books going over Wi-Fi, which are no job, and for the moment in which
/// the boat of a finished voyage lands or turns back
struct VoyageBar: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        if let voyage = model.wireless ?? model.departed, -(voyage.ended?.timeIntervalSinceNow ?? 0) < Voyage.finale + 0.2 {
            HStack(spacing: 12) {
                BoatStrip(voyage: voyage, fraction: Double(voyage.done) / Double(max(voyage.total, 1)))
                Text(voyage.title).fontWeight(.medium)
                Text(voyage.current).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                Spacer()
                Text("\(voyage.done) / \(voyage.total)").monospacedDigit().foregroundStyle(.secondary)
                // Keeps the number where it was
                if voyage.canStop { Button("Stop") {}.hidden() }
            }
            .padding(.horizontal, 16).padding(.vertical, 9)
            .background(.bar)
            .overlay(alignment: .top) { Divider() }
            .task(id: voyage.ended) {
                guard voyage.ended != nil else { return }
                try? await Task.sleep(for: .seconds(Voyage.finale + 0.05))
                if !Task.isCancelled, model.departed === voyage { model.departed = nil }
            }
        }
    }
}

/// The water with the boat on it, where the progress bar of other jobs is
struct BoatStrip: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var colorScheme
    let voyage: Voyage
    let fraction: Double
    /// Until the window says otherwise, so that the first moment is not the last one
    @State private var isSeen = true
    /// Up to when all movement has been drawn
    @State private var drawn = Date.distantPast

    var body: some View {
        Group {
            if !isSeen || reduceMotion {
                canvas(BoatPose(still: voyage))
            } else if voyage.busyUntil > drawn {
                // Only while something moves: left in place, it goes on costing every frame
                TimelineView(.periodic(from: voyage.started, by: 1 / 30)) { _ in canvas(BoatPose(voyage, at: .now)) }
            } else {
                canvas(BoatPose(voyage, at: .now))
            }
        }
        .overlay { Water(moves: !reduceMotion, dark: colorScheme == .dark, isSeen: $isSeen) }
        .frame(width: BoatScene.size.width, height: BoatScene.size.height)
        .padding(.vertical, -3)
        .opacity(reduceMotion && voyage.ended != nil ? 0 : 1)
        .animation(reduceMotion ? .easeIn(duration: Voyage.finale) : nil, value: voyage.ended != nil)
        .accessibilityRepresentation { ProgressView(value: min(fraction, 1)) }
        .task(id: voyage.busyUntil) {
            let until = voyage.busyUntil
            try? await Task.sleep(for: .seconds(max(until.timeIntervalSinceNow, 0) + 0.05))
            if !Task.isCancelled { drawn = until }
        }
    }

    private func canvas(_ pose: BoatPose) -> some View {
        let (picture, dark) = (voyage.picture, colorScheme == .dark)
        return Canvas { context, _ in BoatScene.draw(pose, cover: picture, dark: dark, water: false, in: context) }
    }
}

/// The water, which the window server moves at a low frame rate without the app's help. It
/// stands still, and says so, when nothing of the window can be seen.
struct Water: NSViewRepresentable {
    var moves: Bool
    let dark: Bool
    @Binding var isSeen: Bool

    func makeNSView(context: Context) -> Surface { Surface() }

    func updateNSView(_ view: Surface, context: Context) {
        view.seen = { if isSeen != $0 { isSeen = $0 } }
        (view.moves, view.dark) = (moves, dark)
    }

    final class Surface: NSView {
        var seen: ((Bool) -> Void)?
        var moves = false { didSet { if moves != oldValue { stir() } } }
        var dark = false { didSet { colour() } }
        private let line = CAShapeLayer(), ripples = CAShapeLayer(), banks = CALayer()
        private var isShown = false

        override var isFlipped: Bool { true }

        override init(frame: NSRect) {
            super.init(frame: frame)
            wantsLayer = true
            banks.frame = CGRect(x: 1, y: 0, width: 142, height: BoatScene.size.height)
            banks.bounds.origin.x = 1
            banks.masksToBounds = true
            line.path = BoatScene.waterLine.cgPath
            line.lineWidth = 0.9
            ripples.path = BoatScene.ripples.cgPath
            ripples.lineWidth = 0.8
            for shape in [line, ripples] {
                shape.fillColor = nil
                shape.lineCap = .round
                banks.addSublayer(shape)
            }
            layer?.addSublayer(banks)
            colour()
        }

        required init?(coder: NSCoder) { nil }

        /// Clicks go to what is underneath
        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            let center = NotificationCenter.default
            center.removeObserver(self)
            if let window {
                for name in [NSWindow.didChangeOcclusionStateNotification, NSWindow.didMiniaturizeNotification, NSWindow.didDeminiaturizeNotification] {
                    center.addObserver(self, selector: #selector(look), name: name, object: window)
                }
            }
            look()
        }

        @objc private func look() {
            DispatchQueue.main.async { [self] in
                isShown = window.map { $0.occlusionState.contains(.visible) && !$0.isMiniaturized } ?? false
                seen?(isShown)
                stir()
            }
        }

        private func colour() {
            let ink = NSColor(BoatScene.ink(dark: dark))
            line.strokeColor = ink.withAlphaComponent(0.6).cgColor
            ripples.strokeColor = ink.withAlphaComponent(0.22).cgColor
        }

        var isStirring: Bool { line.animation(forKey: "stir") != nil }

        private func stir() {
            guard moves, isShown else {
                line.removeAllAnimations()
                return ripples.removeAllAnimations()
            }
            guard !isStirring else { return }
            func drift(_ from: Double, _ to: Double, _ duration: Double, back: Bool) -> CABasicAnimation {
                let drift = CABasicAnimation(keyPath: "transform.translation.x")
                (drift.fromValue, drift.toValue, drift.duration, drift.autoreverses) = (from, to, duration, back)
                drift.repeatCount = .infinity
                drift.preferredFrameRateRange = CAFrameRateRange(minimum: 8, maximum: 15, preferred: 10)
                return drift
            }
            // One wave further, where it looks as it did
            line.add(drift(0, BoatScene.wave, 4.8, back: false), forKey: "stir")
            ripples.add(drift(-2, 2, 5, back: true), forKey: "stir")
        }
    }
}
