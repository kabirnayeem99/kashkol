import PDFKit

/// Text folded as the library's search folds it, with the way back to the places in it
struct FoldedText {
    let text: NSString
    private let places: [UInt32]
    private let originalLength: Int

    /// `exact` for finding marked words again: punctuation counts, spaces do not
    init(_ original: String, exact: Bool = false) {
        let folded = foldSearchText(text: original, exact: exact)
        text = folded.text as NSString
        places = folded.places
        originalLength = original.utf16.count
    }

    func ranges(of needle: FoldedText, limit: Int = .max) -> [NSRange] {
        guard needle.text.length > 0 else { return [] }
        var found: [NSRange] = []
        var from = 0
        while found.count < limit {
            let range = text.range(of: needle.text as String, options: .literal, range: NSRange(location: from, length: text.length - from))
            guard range.location != NSNotFound else { break }
            let start = Int(places[range.location])
            let last = Int(places[NSMaxRange(range) - 1])
            found.append(NSRange(location: start, length: min(last + 1, originalLength) - start))
            from = NSMaxRange(range)
        }
        return found
    }
}

/// Reads the text of a PDF in the background, from a second copy of the document in memory,
/// so that the one on screen is never in use by two threads
actor PDFText {
    private let url: URL
    private let password: String?
    private var document: PDFDocument?
    private var pages: [Int: (original: String, folded: FoldedText)] = [:]

    init(_ url: URL, password: String?) { (self.url, self.password) = (url, password) }

    func open() -> PDFDocument? {
        if document == nil {
            document = PDFDocument(url: url)
            if let password { document?.unlock(withPassword: password) }
        }
        return document
    }

    private func text(_ index: Int) -> (original: String, folded: FoldedText) {
        if let known = pages[index] { return known }
        let text = autoreleasepool { open()?.page(at: index)?.string ?? "" }
        let both = (text, FoldedText(text))
        pages[index] = both
        return both
    }

    func hits(_ query: String, page index: Int, firstID: Int) -> [SearchHit] {
        let needle = FoldedText(query.trimmingCharacters(in: .whitespacesAndNewlines))
        let (original, folded) = text(index)
        let whole = original as NSString
        return folded.ranges(of: needle).enumerated().map { number, range in
            let start = max(0, range.location - 50)
            let end = min(whole.length, NSMaxRange(range) + 70)
            func part(_ from: Int, _ to: Int) -> String {
                whole.substring(with: whole.rangeOfComposedCharacterSequences(for: NSRange(location: from, length: to - from))).oneLine
            }
            return SearchHit(
                id: firstID + number, page: index + 1,
                before: (start > 0 ? "…" : "") + (range.location > start ? part(start, range.location) : ""),
                match: whole.substring(with: range).oneLine,
                after: (end > NSMaxRange(range) ? part(NSMaxRange(range), end) : "") + (end < whole.length ? "…" : ""),
                target: "\(index),\(range.location),\(range.length)"
            )
        }
    }

    func range(of highlighted: String, page index: Int) -> NSRange? {
        let needle = FoldedText(highlighted, exact: true)
        return FoldedText(text(index).original, exact: true).ranges(of: needle, limit: 1).first
    }
}

extension String {
    var oneLine: String { replacing(/\s+/, with: " ") }
}
