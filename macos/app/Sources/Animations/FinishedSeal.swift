import SwiftUI

/// The mark on a finished book: a small seal in dark red ink with a kaf, pressed a little unevenly
enum FinishedSeal {
    static let red = NSColor(srgbRed: 0.46, green: 0.09, blue: 0.07, alpha: 1)

    /// A circle that wobbles, always the same way
    private static func outline(_ center: CGPoint, _ radius: CGFloat, rough: CGFloat) -> CGPath {
        let path = CGMutablePath()
        for i in 0..<96 {
            let a = Double(i) / 96 * 2 * .pi
            let wobble = 0.030 * sin(3 * a + 0.7) + 0.022 * sin(5 * a + 2.1) + 0.012 * sin(11 * a + 4) + 0.007 * sin(23 * a)
            let r = radius * (1 + wobble * rough)
            let p = CGPoint(x: center.x + r * cos(a), y: center.y + r * sin(a))
            if i == 0 { path.move(to: p) } else { path.addLine(to: p) }
        }
        path.closeSubpath()
        return path
    }

    /// Into a context whose y goes down
    static func draw(in context: CGContext, rect: CGRect, alpha: CGFloat = 1) {
        let center = CGPoint(x: rect.midX, y: rect.midY)
        let radius = min(rect.width, rect.height) / 2 * 0.93
        context.saveGState()
        context.setAlpha(alpha)
        context.beginTransparencyLayer(auxiliaryInfo: nil)
        context.addPath(outline(center, radius, rough: 1))
        context.setFillColor(red.cgColor)
        context.fillPath()

        // Where the ink lay thick, and where it barely took
        context.saveGState()
        context.addPath(outline(center, radius, rough: 1))
        context.clip()
        for (x, y, r, dark, a) in [(-0.45, 0.35, 0.55, true, 0.35), (0.5, 0.5, 0.4, true, 0.28), (0.35, -0.45, 0.45, false, 0.16), (-0.55, -0.4, 0.22, false, 0.14)] {
            context.setFillColor(NSColor(srgbRed: dark ? 0.2 : 0.78, green: dark ? 0.02 : 0.32, blue: dark ? 0.02 : 0.24, alpha: a).cgColor)
            context.addPath(outline(CGPoint(x: center.x + radius * x, y: center.y + radius * y), radius * r, rough: 3))
            context.fillPath()
        }
        context.restoreGState()
        context.addPath(outline(center, radius * 0.97, rough: 1))
        context.setStrokeColor(NSColor(srgbRed: 0.23, green: 0.04, blue: 0.03, alpha: 0.85).cgColor)
        context.setLineWidth(radius * 0.09)
        context.strokePath()

        let cream = NSColor(srgbRed: 0.96, green: 0.9, blue: 0.78, alpha: 1)
        context.addPath(outline(center, radius * 0.76, rough: 0.7))
        context.setStrokeColor(cream.withAlphaComponent(0.7).cgColor)
        context.setLineWidth(radius * 0.055)
        context.setLineDash(phase: 0, lengths: [radius * 2.4, radius * 0.12, radius * 1.5, radius * 0.09])
        context.strokePath()
        context.setLineDash(phase: 0, lengths: [])

        let font = NSFont(name: "GeezaPro-Bold", size: radius) ?? .boldSystemFont(ofSize: radius)
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: "ک", attributes: [.font: font]))
        let glyphs = CTLineGetImageBounds(line, nil)
        let size = radius * 0.94 / max(glyphs.width, glyphs.height, 1)
        context.translateBy(x: center.x, y: center.y)
        context.scaleBy(x: size, y: -size)
        context.translateBy(x: -glyphs.midX, y: -glyphs.midY)
        context.textPosition = .zero
        context.setFillColor(cream.cgColor)
        context.setStrokeColor(cream.cgColor)
        context.setTextDrawingMode(.fill)
        for run in CTLineGetGlyphRuns(line) as! [CTRun] {
            let count = CTRunGetGlyphCount(run)
            var glyphs = [CGGlyph](repeating: 0, count: count)
            var positions = [CGPoint](repeating: .zero, count: count)
            CTRunGetGlyphs(run, CFRange(), &glyphs)
            CTRunGetPositions(run, CFRange(), &positions)
            let face = (CTRunGetAttributes(run) as NSDictionary)[kCTFontAttributeName as String] as! CTFont
            CTFontDrawGlyphs(face, glyphs, positions, count, context)
        }
        context.endTransparencyLayer()
        context.restoreGState()
    }

    @MainActor static let image: NSImage = {
        let size = CGSize(width: 32, height: 32)
        let drawn = Picture.draw(size: size, scale: 4) { draw(in: $0, rect: CGRect(origin: .zero, size: size)) }
        return drawn.map { NSImage(cgImage: $0, size: size) } ?? NSImage()
    }()
}

/// Over a cover on the shelf: where it is, for opening, and the seal if it is finished.
/// The seal hangs off the lower outer corner, away from the title.
struct OnShelf: ViewModifier {
    let book: Book

    func body(content: Content) -> some View {
        let isRightToLeft = EpubScript(languages: book.languages, title: book.title).isRightToLeft
        content
            .background(ShelfAnchor(id: book.id))
            .overlay(alignment: isRightToLeft ? .bottomLeading : .bottomTrailing) {
                if book.status == .finished, !book.isMissing {
                    Image(nsImage: FinishedSeal.image).resizable().interpolation(.high).frame(width: 30, height: 30)
                        .shadow(color: .black.opacity(0.3), radius: 1.5, y: 1)
                        .offset(x: isRightToLeft ? -8 : 8, y: 7)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
    }
}
