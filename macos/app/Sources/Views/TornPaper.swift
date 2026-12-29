import SwiftUI

/// A sheet of the logo's paper with its lower edge torn off by hand
struct TornPaper: View {
    /// How far the white inside of the paper shows below the tear
    private static let deckle: CGFloat = 3

    var body: some View {
        ZStack {
            TornEdge(waves: TornEdge.under).fill(Color(nsColor: Self.inside))
            TornEdge(waves: TornEdge.over).fill(Color(nsColor: Self.blue)).padding(.bottom, Self.deckle)
        }
        .accessibilityHidden(true)
    }

    /// The blue behind the bowl in the app's icon, which has one for each appearance
    private static let blue = NSColor(name: nil) {
        $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? night : day
    }

    /// The torn edge: white, and quieter on a dark window
    private static let inside = NSColor(name: nil) {
        $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? moonlit : .white
    }

    private static let moonlit = NSColor(srgbRed: 0.80, green: 0.78, blue: 0.74, alpha: 1)
    private static let day = NSColor(srgbRed: 0.208, green: 0.278, blue: 0.878, alpha: 1)
    private static let night = NSColor(srgbRed: 0.090, green: 0.115, blue: 0.375, alpha: 1)
}

/// A rectangle whose lower edge is torn: a few waves of unequal length, the same each time
struct TornEdge: Shape {
    struct Wave {
        let height: CGFloat
        let length: CGFloat
        let start: CGFloat
    }

    static let over = [
        Wave(height: 1.6, length: 97, start: 0.4), Wave(height: 1.1, length: 31, start: 2.1),
        Wave(height: 0.6, length: 11.3, start: 0.9), Wave(height: 0.45, length: 4.7, start: 1.7),
    ]
    static let under = [
        Wave(height: 1.7, length: 83, start: 0.7), Wave(height: 1.2, length: 27, start: 0.2),
        Wave(height: 0.7, length: 9.1, start: 2.6), Wave(height: 0.45, length: 4.1, start: 0.3),
    ]
    private static let step: CGFloat = 1

    let waves: [Wave]

    /// How far the paper is torn off at `x`, never less than nothing
    func depth(at x: CGFloat) -> CGFloat {
        waves.reduce(0) { $0 + $1.height * (1 + sin(x / $1.length * 2 * .pi + $1.start)) }
    }

    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.move(to: rect.origin)
        path.addLine(to: CGPoint(x: rect.maxX, y: rect.minY))
        for x in stride(from: rect.maxX, through: rect.minX, by: -Self.step) {
            path.addLine(to: CGPoint(x: x, y: rect.maxY - depth(at: x - rect.minX)))
        }
        path.closeSubpath()
        return path
    }
}
