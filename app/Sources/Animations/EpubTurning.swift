import AppKit

extension EpubPages: TurnSource {
    var turnView: NSView { view }
    var turnsRightToLeft: Bool { isRightToLeft }
    var canCurl: Bool { appearance.pageTurn == .curl && view.pixels != nil && pageCount > 0 }
    var turnPaper: NSColor { paperColor.background }
    var pageNow: Int { page }
    /// Columns on screen, so that two pages are one step
    var columns: Int { laidOut?.twoColumns == true ? 2 : 1 }

    var turnStamp: AnyHashable {
        [laidOut as AnyHashable, highlights as AnyHashable, found as AnyHashable, paperColor as AnyHashable, view.bounds.size.width, view.bounds.size.height]
    }

    func neighbour(forward: Bool) -> Int? {
        let first = (page - 1) / columns * columns
        if forward { return first + columns < pageCount ? first + columns + 1 : nil }
        return first > 0 ? first - columns + 1 : nil
    }

    func turn(to page: Int, forward: Bool) { go(toPage: page) }

    private func turnPicture(_ image: CGImage) -> TurnPicture {
        TurnPicture(image: image, page: CGRect(x: 0, y: 0, width: image.width, height: image.height), spread: columns == 2)
    }

    func shownPicture() -> TurnPicture? { view.snapshot(of: page).map(turnPicture) }

    func picture(of number: Int) async -> TurnPicture? {
        // The page on screen is at hand as it is, with what is selected on it
        guard number != page, let document, let pixels = view.pixels, number >= 1, number <= pageCount else { return nil }
        let shown = highlights.filter { $0.start != nil && $0.end != nil }
        let ranges = shown.map { EpubRange(start: $0.start ?? "", end: $0.end ?? "") } + (found.map { [$0] } ?? [])
        let (index, hasFound, paper) = (UInt32(number - 1), found != nil, paperColor)
        guard let (picture, boxes) = try? await EpubEngine.run({ (document.draw(page: index), document.boxes(page: index, ranges: ranges)) }),
              picture.width == UInt32(pixels.size.width), picture.height == UInt32(pixels.size.height) else { return nil }
        var marks: [EpubView.Mark] = []
        for (highlight, boxes) in zip(shown, boxes) where !boxes.isEmpty {
            marks.append(.init(id: highlight.id, color: HighlightColor.rgb(highlight.color), boxes: boxes.map(view.points)))
        }
        if hasFound, let last = boxes.last { marks.append(.init(id: nil, color: [1, 0.6, 0.2], boxes: last.map(view.points))) }
        return view.snapshot(picture, marks: marks, paper: paper).map(turnPicture)
    }
}
