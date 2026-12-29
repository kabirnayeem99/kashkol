import Observation

enum SearchScope: Hashable {
    case library, inside
}

/// The search inside all books, as the main window shows it
@MainActor @Observable
final class SearchInsideBooks {
    struct Found: Identifiable, Sendable {
        let book: Book
        let count: Int
        var hits: [InsideMatch]
        var id: Int64 { book.id }
    }

    private(set) var results: [Found] = []
    /// What the results are for
    private(set) var answered = ""
    /// The books of which all passages are shown
    private(set) var expanded: Set<Int64> = []
    /// The last answer whose sentences are to rise into place
    private(set) var arrival = Arrival()
    @ObservationIgnored private var seen: (text: String, books: [Int64])?
    /// What was typed and is not answered yet, and whether its pause is still going
    @ObservationIgnored private var typed: String?
    @ObservationIgnored private var isPausing = false
    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var asked = 0

    nonisolated static let books = 50, perBook = 3, all = 500

    func search(_ text: String, core: LibraryCore, after delay: Duration = .milliseconds(300), failed: @escaping @MainActor (Error) -> Void) {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else {
            seen = nil
            return clear()
        }
        // A refresh leaves the pause to run out, as the search after it sees the same index
        if delay == .zero, isPausing { return }
        if delay > .zero { (typed, isPausing) = (text, true) }
        task?.cancel()
        asked += 1
        let number = asked
        task = Task {
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled else { return }
            isPausing = false
            if text != answered { expanded = [] }
            let expanded = expanded
            do {
                let found = try await offMain {
                    try core.searchInside(text: text, bookId: nil, maxBooks: UInt32(Self.books), perBook: UInt32(Self.perBook)).compactMap { found -> Found? in
                        guard let book = try? core.book(id: found.bookId) else { return nil }
                        let all = expanded.contains(book.id) ? try Self.all(text, of: book.id, core) : nil
                        return Found(book: book, count: Int(found.count), hits: all ?? found.hits)
                    }
                }
                // An older answer never replaces a newer one
                guard number == asked else { return }
                announce(text, found.map(\.id), typed: typed == text)
                typed = nil
                (results, answered) = (found, text)
            } catch {
                if number == asked { failed(error) }
            }
        }
    }

    /// Only what was typed is announced, not a refresh, and not while the words merely
    /// grow and the same books stay
    private func announce(_ text: String, _ books: [Int64], typed: Bool) {
        let grown = seen.map { text.hasPrefix($0.text) && books == $0.books } ?? false
        if typed, !grown, !books.isEmpty { arrival = Arrival(number: arrival.number + 1, at: .now) }
        seen = (text, books)
    }

    func showAll(_ id: Int64, core: LibraryCore) {
        expanded.insert(id)
        let (text, number) = (answered, asked)
        Task {
            guard let hits = try? await offMain({ try Self.all(text, of: id, core) }), number == asked,
                  expanded.contains(id), let index = results.firstIndex(where: { $0.id == id }) else { return }
            results[index].hits = hits
        }
    }

    func showFewer(_ id: Int64) {
        expanded.remove(id)
        if let index = results.firstIndex(where: { $0.id == id }) { results[index].hits = Array(results[index].hits.prefix(Self.perBook)) }
    }

    func clear() {
        task?.cancel()
        asked += 1
        (results, answered, expanded) = ([], "", [])
        (typed, isPausing) = (nil, false)
    }

    nonisolated private static func all(_ text: String, of id: Int64, _ core: LibraryCore) throws -> [InsideMatch] {
        try core.searchInside(text: text, bookId: id, maxBooks: 1, perBook: UInt32(all)).first?.hits ?? []
    }
}

extension InsideMatch {
    /// The one of the reader's own hits that this is. The text around it says so, and
    /// where that is the same, or nothing fits, the place in the book does.
    func closest(in hits: [SearchHit], to needle: String, pageCount: Int) -> SearchHit? {
        guard let range = matched.range(of: needle) else { return nil }
        func bare(_ text: String) -> [Character] { text.lowercased().filter { $0.isLetter || $0.isNumber }.map { $0 } }
        let ahead = bare(before + matched[..<range.lowerBound])
        let behind = bare(matched[range.upperBound...] + after)
        func score(_ hit: SearchHit) -> (Int, Double) {
            let same = zip(ahead.reversed(), bare(hit.before).reversed()).prefix { $0 == $1 }.count
                + zip(behind, bare(hit.after)).prefix { $0 == $1 }.count
            return (same, -abs(Double(hit.page) / Double(max(pageCount, 1)) * 100 - progress))
        }
        return hits.map { ($0, score($0)) }.max { $0.1 < $1.1 }?.0
    }

    /// What to look for in the reader. A phrase may run over italics or a new
    /// line, which its search does not, so then the longest word has to do.
    var needles: [String] {
        let longest = matched.split(whereSeparator: \.isWhitespace).map(String.init).max { $0.count < $1.count }
        return matched.isEmpty ? [] : [matched] + (longest.map { $0 == matched ? [] : [$0] } ?? [])
    }
}

extension AppModel {
    /// Only what may be changed by typing: the books of the library are not narrowed
    /// while the search looks inside them
    var libraryQuery: String { searchScope == .library ? query : "" }

    func searchInside(after delay: Duration = .milliseconds(300)) {
        guard let core else { return }
        guard searchScope == .inside else { return inside.clear() }
        inside.search(query, core: core, after: delay) { [weak self] in self?.show($0, "The books could not be searched") }
    }

    func indexBooks() {
        guard let core else { return }
        indexer.changed = { [weak self] in self?.searchInside(after: .zero) }
        indexer.update(core)
    }

    /// Opens the book where the passage is
    func open(_ hit: InsideMatch, of book: Book) {
        guard let file = book.fileToRead, readerFormats.contains(file.format), let showReader else { return openInOtherApp(book) }
        passages[book.id] = hit
        showReader(book.id)
        openBooks[book.id]?.takePassage()
    }
}
