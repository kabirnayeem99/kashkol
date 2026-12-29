import SwiftUI

/// The mark on a finished book: a small round of coral paper with the kaf of the logo, cut by hand
enum FinishedSeal {
    static let coral = NSColor(srgbRed: 1, green: 0.30, blue: 0.21, alpha: 1)

    private static let picture = NSImage(named: "seal")?.cgImage(forProposedRect: nil, context: nil, hints: nil)

    /// Into a context whose y goes down
    static func draw(in context: CGContext, rect: CGRect, alpha: CGFloat = 1) {
        guard let picture else { return }
        context.saveGState()
        context.setAlpha(alpha)
        context.interpolationQuality = .high
        context.translateBy(x: rect.minX, y: rect.maxY)
        context.scaleBy(x: 1, y: -1)
        context.draw(picture, in: CGRect(origin: .zero, size: rect.size))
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
