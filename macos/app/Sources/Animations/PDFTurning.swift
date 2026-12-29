import PDFKit

/// A coloured box on a page, in page coordinates
struct PageMark: @unchecked Sendable {
    let box: CGRect
    let color: CGColor
}

extension PDFPages: TurnSource {
    var turnView: NSView { view }
    var turnsRightToLeft: Bool { isRightToLeft }
    var turnPaper: NSColor { paperColor.background }
    var pageNow: Int { page }

    var canCurl: Bool {
        appearance.pageTurn == .curl && !appearance.continuous && view.isSettled && view.bounds.width > 50 && !isZoomedWide
    }

    /// Zoomed so far that a sideways swipe has somewhere to scroll. Side by side,
    /// PDFKit's own margins are a few points wider than the window, which is not that.
    var isZoomedWide: Bool {
        guard let scroll = view.scroll, let content = view.pdf.documentView else { return false }
        return (content.frame.width - scroll.contentView.bounds.width) * view.pdf.scaleFactor > 30
    }

    var turnStamp: AnyHashable {
        let at = view.scroll?.contentView.bounds ?? .zero
        return [
            view.bounds.width, view.bounds.height, view.pdf.scaleFactor, at.minX, at.minY, appearance.twoPages, paperColor as AnyHashable,
            highlights as AnyHashable, markedCount, view.pdf.highlightedSelections?.first?.string, view.pdf.currentSelection?.string,
        ] as [AnyHashable]
    }

    /// The pages of the spread that has this one. As in a book, the first is alone.
    private func spread(of index: Int) -> [Int] {
        guard appearance.twoPages else { return [index] }
        if index == 0 { return [0] }
        let first = index % 2 == 1 ? index : index - 1
        return [first, first + 1].filter { $0 < pageCount }
    }

    private var currentIndex: Int? { view.pdf.currentPage.map(document.index(for:)) }

    func neighbour(forward: Bool) -> Int? {
        guard let index = currentIndex else { return nil }
        let shown = spread(of: index)
        let next = forward ? shown[shown.count - 1] + 1 : shown[0] - 1
        guard next >= 0, next < pageCount else { return nil }
        return spread(of: next)[0] + 1
    }

    func turn(to page: Int, forward: Bool) { step(forward: forward) }

    func shownPicture() -> TurnPicture? {
        let placed = view.pdf.visiblePages.compactMap { page -> (CGRect, CGImage)? in
            let box = view.fromTop(page.bounds(for: .cropBox), on: page)
            guard let image = Self.raster(page, size: box.size, scale: backing, marks: searchMarks(document.index(for: page))) else { return nil }
            return (box, image)
        }
        return compose(placed)
    }

    /// A spread scrolled to its bottom, drawn at once
    func endPicture(_ number: Int) -> TurnPicture? {
        let placed = places(spread(of: number - 1), atEnd: true).compactMap { index, box -> (CGRect, CGImage)? in
            document.page(at: index).flatMap { Self.raster($0, size: box.size, scale: backing, marks: searchMarks(index)) }.map { (box, $0) }
        }
        return compose(placed)
    }

    func picture(of number: Int) async -> TurnPicture? {
        guard number >= 1, number <= pageCount else { return nil }
        if let index = currentIndex, spread(of: index) == spread(of: number - 1) {
            // What is selected is only to be had from the view itself
            return view.pdf.currentSelection == nil ? await composed(places(shown: ())) : nil
        }
        return await composed(places(spread(of: number - 1), atEnd: false))
    }

    private var backing: CGFloat { view.window?.backingScaleFactor ?? 2 }

    private func places(shown: Void) -> [(Int, CGRect)] {
        view.pdf.visiblePages.map { (document.index(for: $0), view.fromTop($0.bounds(for: .cropBox), on: $0)) }
    }

    /// Puts a turned page in the middle, where it was drawn. Side by side it could
    /// otherwise stay a few points to one side, wherever the last one was.
    func settleAcross() {
        guard canCurl, let scroll = view.scroll, let content = view.pdf.documentView else { return }
        let clip = scroll.contentView
        clip.scroll(to: CGPoint(x: content.frame.midX - clip.bounds.width / 2, y: clip.bounds.minY))
        scroll.reflectScrolledClipView(clip)
    }

    /// Where PDFKit will put these pages: fitted, in the middle across, at the top
    /// or at the bottom edge
    func places(_ indexes: [Int], atEnd: Bool) -> [(Int, CGRect)] {
        let pages = indexes.compactMap { document.page(at: $0) }
        guard !pages.isEmpty, pages.count == indexes.count else { return [] }
        let sizes = pages.map { page in
            let box = page.bounds(for: .cropBox).size
            return page.rotation % 180 == 0 ? box : CGSize(width: box.height, height: box.width)
        }
        let margins = view.pdf.pageBreakMargins
        let bar = NSScroller.preferredScrollerStyle == .legacy ? NSScroller.scrollerWidth(for: .regular, scrollerStyle: .legacy) : 0
        let window = CGSize(width: view.bounds.width - bar, height: view.bounds.height)
        let scale: CGFloat
        if appearance.fit == .zoom {
            scale = appearance.zoom
        } else {
            var size = CGSize(width: sizes[0].width + margins.left + margins.right, height: sizes[0].height + margins.top + margins.bottom)
            if appearance.twoPages { size.width *= 2 }
            scale = PDFContainer.scale(page: size, window: window, fit: appearance.fit)
        }
        let columns: CGFloat = appearance.twoPages ? 2 : 1
        let cell = (sizes.map(\.width).max()! + margins.left + margins.right) * scale
        let width = cell * columns
        // Above and below, PDFKit leaves the margins twice over. A turned page is
        // scrolled to its top, so there is no centring even when all of it fits.
        let height = (sizes.map(\.height).max()! + 2 * (margins.top + margins.bottom)) * scale
        // A scroller that is always shown takes its room only where the pages are
        // too tall: without it PDFKit centres them in the whole width.
        let left = ((height > window.height ? window.width : view.bounds.width) - width) / 2
        let top = height > window.height && atEnd ? window.height - height : 0
        return zip(indexes, sizes).map { index, size in
            var column: CGFloat = 0
            // The first page stands alone on the side where the second of a pair would be
            if appearance.twoPages {
                let second = index == 0 || index % 2 == 0
                column = second != isRightToLeft ? 1 : 0
            }
            let (w, h) = (size.width * scale, size.height * scale)
            let x = appearance.twoPages
                ? left + cell * column + (column == 0 ? cell - w - margins.right * scale : margins.left * scale)
                : left + margins.left * scale
            return (index, CGRect(x: x, y: top + (height - h) / 2, width: w, height: h))
        }
    }

    private func searchMarks(_ index: Int) -> [PageMark] {
        guard let page = document.page(at: index) else { return [] }
        return (view.pdf.highlightedSelections ?? []).filter { $0.pages.contains(page) }.map {
            PageMark(box: $0.bounds(for: page), color: ($0.color ?? .yellow).cgColor)
        }
    }

    private func composed(_ places: [(Int, CGRect)]) async -> TurnPicture? {
        var placed: [(CGRect, CGImage)] = []
        for (index, box) in places {
            let marks = highlightMarks(index) + searchMarks(index)
            guard let image = await text.raster(page: index, size: box.size, scale: backing, marks: marks) else { return nil }
            placed.append((box, image))
        }
        return compose(placed)
    }

    /// The pages on the background with the paper colour over it all, as the view does
    private func compose(_ placed: [(CGRect, CGImage)]) -> TurnPicture? {
        guard !placed.isEmpty else { return nil }
        let bounds = CGRect(origin: .zero, size: view.bounds.size)
        let (scale, paper) = (backing, paperColor)
        guard let image = Picture.draw(size: bounds.size, scale: scale, { context in
            context.setFillColor(view.pdf.backgroundColor.cgColor)
            context.fill(bounds)
            for (box, page) in placed {
                context.saveGState()
                context.translateBy(x: box.minX, y: box.maxY)
                context.scaleBy(x: 1, y: -1)
                context.draw(page, in: CGRect(origin: .zero, size: box.size))
                context.restoreGState()
            }
            func over(_ mode: CGBlendMode, _ color: NSColor) {
                context.setBlendMode(mode)
                context.setFillColor(color.cgColor)
                context.fill(bounds)
            }
            switch paper {
            case .light: break
            case .sepia: over(.multiply, paper.background)
            case .dark:
                over(.difference, .white)
                over(.multiply, NSColor(white: 0.86, alpha: 1))
                over(.screen, paper.background)
            }
        }) else { return nil }
        let all = placed.dropFirst().reduce(placed[0].0) { $0.union($1.0) }.intersection(bounds)
        let page = CGRect(x: all.minX * scale, y: all.minY * scale, width: all.width * scale, height: all.height * scale).integral
        return TurnPicture(image: image, page: page, spread: appearance.twoPages)
    }

    nonisolated static func raster(_ page: PDFPage, size: CGSize, scale: CGFloat, marks: [PageMark]) -> CGImage? {
        let (width, height) = (Int((size.width * scale).rounded()), Int((size.height * scale).rounded()))
        // A page zoomed far in would take too much memory for an animation
        guard width > 0, height > 0, width * height < 24_000_000, let context = CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4, space: Picture.space, bitmapInfo: Picture.info
        ) else { return nil }
        context.setFillColor(.white)
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        var box = page.bounds(for: .cropBox).size
        if page.rotation % 180 != 0 { box = CGSize(width: box.height, height: box.width) }
        context.scaleBy(x: CGFloat(width) / box.width, y: CGFloat(height) / box.height)
        page.draw(with: .cropBox, to: context)
        page.transform(context, for: .cropBox)
        context.setBlendMode(.multiply)
        for mark in marks {
            context.setFillColor(mark.color)
            context.fill(mark.box)
        }
        return context.makeImage()
    }
}

extension PDFText {
    func raster(page index: Int, size: CGSize, scale: CGFloat, marks: [PageMark]) -> CGImage? {
        autoreleasepool { open()?.page(at: index).flatMap { PDFPages.raster($0, size: size, scale: scale, marks: marks) } }
    }
}
