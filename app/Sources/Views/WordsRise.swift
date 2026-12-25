import SwiftUI

/// An answer to what was typed, and when it came
struct Arrival: Equatable {
    var number = 0
    var at = Date.distantPast
}

/// Marks the words that were searched for
struct MatchedWord: TextAttribute {}

/// Where one sentence is while the sentences of an answer rise out of their books: a few points
/// up from the side of the cover, the matched words inked first and the rest after them
struct Rise: Equatable {
    static let duration = 0.34, each = 0.2, step = 0.02
    /// Only the sentences that can be seen at first
    static let shown = 12

    var offset = CGSize.zero
    var word = 1.0, rest = 1.0

    /// `progress` is that of all the sentences together, `order` the place of this one among them
    init(progress: Double, order: Int) {
        let t = min(max((progress * Self.duration - Double(min(order, 7)) * Self.step) / Self.each, 0), 1)
        guard order < Self.shown, t < 1 else { return }
        let left = pow(1 - t, 3)
        offset = CGSize(width: -8 * left, height: 7 * left)
        word = min(t / 0.3, 1)
        rest = min(max((t - 0.3) / 0.7, 0), 1)
    }
}

private struct InkFirst: TextRenderer {
    let word: Double, rest: Double

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        for line in layout {
            for run in line {
                var ink = context
                ink.opacity *= run[MatchedWord.self] == nil ? rest : word
                ink.draw(run)
            }
        }
    }
}

private struct Rising: ViewModifier, Animatable {
    var progress: Double
    let order: Int
    let plain: Bool

    var animatableData: Double {
        get { progress }
        set { progress = newValue }
    }

    func body(content: Content) -> some View {
        let rise = Rise(progress: plain ? 1 : progress, order: order)
        content
            .textRenderer(InkFirst(word: rise.word, rest: rise.rest))
            .offset(rise.offset)
            .opacity(plain ? progress : 1)
    }
}

/// Lets a sentence rise if it is there when its answer arrives, not when it is scrolled to,
/// asked for later or come back to. It can be read and clicked all along.
struct RiseIn: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// For pictures of one moment
    @Environment(\.riseProgress) private var frozen
    private let order: Int
    private let since: Date
    @State private var progress: Double

    init(order: Int, since: Date) {
        (self.order, self.since) = (order, since)
        _progress = State(initialValue: order < Rise.shown && Self.isNew(since) ? 0 : 1)
    }

    private static func isNew(_ since: Date) -> Bool { -since.timeIntervalSinceNow < 0.25 }

    func body(content: Content) -> some View {
        content
            .modifier(Rising(progress: frozen ?? progress, order: order, plain: reduceMotion))
            .onAppear {
                guard progress < 1 else { return }
                if Self.isNew(since) {
                    withAnimation(.linear(duration: reduceMotion ? 0.2 : Rise.duration)) { progress = 1 }
                } else {
                    progress = 1
                }
            }
    }
}

extension EnvironmentValues {
    @Entry var riseProgress: Double?
}
