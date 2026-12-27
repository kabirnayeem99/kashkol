import Foundation
import Observation

/// Dust settles on a book that was not opened for a year. When it was blown off is kept
/// by the book's uuid in .library/blown-dust.json, beside the database and not in it.
@MainActor @Observable
final class ShelfDust {
    static let shared = ShelfDust()

    struct Blowing { let direction: Double; let start: Date; let level: Int }

    private(set) var blowing: [String: Blowing] = [:]
    private var changes = 0
    @ObservationIgnored private var blown: [URL: [String: Double]] = [:]

    static func file(in folder: URL) -> URL { folder.appending(path: ".library/blown-dust.json") }

    func blownAt(_ uuid: String, in folder: URL) -> Double? {
        _ = changes
        return read(folder)[uuid]
    }

    private func read(_ folder: URL) -> [String: Double] {
        if let known = blown[folder] { return known }
        let data = try? Data(contentsOf: Self.file(in: folder))
        let found = data.flatMap { try? JSONDecoder().decode([String: Double].self, from: $0) } ?? [:]
        blown[folder] = found
        return found
    }

    func level(of book: Book, in folder: URL, now: Date = .now) -> Int {
        Self.level(lastRead: book.lastRead, addedAt: book.addedAt, blownAt: blownAt(book.uuid, in: folder), now: now)
    }

    /// 0 for none, then 1 after a year to 4 after two
    nonisolated static func level(lastRead: String?, addedAt: Int64, blownAt: Double?, now: Date) -> Int {
        let opened = lastRead.flatMap(day)?.timeIntervalSince1970 ?? Double(addedAt)
        let days = (now.timeIntervalSince1970 - max(opened, blownAt ?? 0)) / 86400
        guard days >= 365 else { return 0 }
        return min(4, 1 + Int((days - 365) / 365 * 3))
    }

    nonisolated private static func day(_ text: String) -> Date? {
        let parts = text.prefix(10).split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return nil }
        return Calendar(identifier: .gregorian).date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2]))
    }

    /// The books are clean at once; the grains fly only for the eye
    func blow(_ books: [Book], in folder: URL, direction: Double = 1, now: Date = .now) {
        var all = read(folder)
        let dusty = books.filter { level(of: $0, in: folder, now: now) > 0 }
        guard !dusty.isEmpty else { return }
        for book in dusty {
            let level = level(of: book, in: folder, now: now)
            all[book.uuid] = now.timeIntervalSince1970
            blowing[book.uuid] = Blowing(direction: direction, start: now, level: level)
        }
        blown[folder] = all
        changes += 1
        // Failing to write only means that the dust is back next time
        try? JSONEncoder().encode(all).write(to: Self.file(in: folder), options: .atomic)
        Task {
            try? await Task.sleep(for: .milliseconds(450))
            for book in dusty where blowing[book.uuid]?.start == now { blowing[book.uuid] = nil }
        }
    }
}
