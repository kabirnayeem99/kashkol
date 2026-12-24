import PDFKit

struct FoldedText {
    let text: NSString
    private let places: [Int32]
    private let originalLength: Int

    init(_ original: String, withoutSpaces: Bool = false) {
        var units: [UInt16] = []
        var places: [Int32] = []
        units.reserveCapacity(original.utf16.count)
        places.reserveCapacity(original.utf16.count)
        var place: Int32 = 0
        var afterSpace = true
        for scalar in original.unicodeScalars {
            defer { place += scalar.value > 0xFFFF ? 2 : 1 }
            if scalar.properties.isWhitespace {
                if !afterSpace, !withoutSpaces {
                    units.append(32)
                    places.append(place)
                }
                afterSpace = true
                continue
            }
            afterSpace = false
            if scalar.value < 0x80 {
                let value = UInt16(scalar.value)
                units.append(65...90 ~= value ? value + 32 : value)
                places.append(place)
                continue
            }
            for part in String(scalar).decomposedStringWithCompatibilityMapping.lowercased().unicodeScalars {
                guard let kept = Self.simple(part) else { continue }
                for unit in String(kept).utf16 {
                    units.append(unit)
                    places.append(place)
                }
            }
        }
        text = String(decoding: units, as: UTF16.self) as NSString
        self.places = places
        originalLength = original.utf16.count
    }

    private static func simple(_ scalar: Unicode.Scalar) -> Unicode.Scalar? {
        switch scalar.value {
        case 0xFFFC, 0x0300...0x036F, 0x064B...0x065F, 0x0670, 0x0640, 0x00AD, 0x200B...0x200F, 0xFEFF: nil
        case 0x064A, 0x0649: "\u{06CC}"
        case 0x0643: "\u{06A9}"
        default: scalar
        }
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

    private func open() -> PDFDocument? {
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
        let needle = FoldedText(highlighted, withoutSpaces: true)
        return FoldedText(text(index).original, withoutSpaces: true).ranges(of: needle, limit: 1).first
    }
}

extension String {
    var oneLine: String { replacing(/\s+/, with: " ") }
}
