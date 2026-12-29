import AppKit
import Observation

/// Books on their way to an e-reader, as the paper boat in the bottom bar shows them. Everything
/// the boat does follows from this and the time, so that no view has to keep count.
@MainActor @Observable
final class ProgressBoat {
    let title: String
    let canStop: Bool
    private(set) var total: Int
    private(set) var current = ""
    /// The cover the boat is made of
    private(set) var cover: String?
    var picture: NSImage?
    /// Books that are on the e-reader, copied and checked
    private(set) var landed = 0
    private(set) var failed = 0
    /// How much of the book that is going has been copied
    private(set) var bookProgress = 0.0
    private(set) var ended: Date?
    /// Where a book was lost on the way, while others go on
    private(set) var lost: (at: Double, since: Date)?
    let started: Date
    private var from = 0.0
    private var since: Date
    @ObservationIgnored private var coverSince = Date.distantPast
    @ObservationIgnored private var next: String?

    /// How long a move between two places takes, how long the boat takes to land or turn back,
    /// how long it takes to fold, and how often the cover may change
    nonisolated static let glide = 0.3, finale = 0.45, folding = 0.4, coverPause = 0.8

    init(title: String, total: Int, canStop: Bool, now: Date = .now) {
        (self.title, self.total, self.canStop, started, since) = (title, total, canStop, now, now)
    }

    var done: Int { landed + failed }
    var arrived: Bool { landed >= total }

    /// How far the boat may be. Only books that are there count in full, and the one that is
    /// going stops short of its mark until it has been checked.
    var travelled: Double { (Double(landed) + min(bookProgress, 0.96)) / Double(max(total, 1)) }

    /// 0 to 1 while the boat lands or turns back
    func ending(at now: Date) -> Double? {
        ended.map { min(max(now.timeIntervalSince($0) / Self.finale, 0), 1) }
    }

    func position(at now: Date) -> Double {
        let target = ended != nil && !arrived ? from : travelled
        let time = ended == nil ? Self.glide : Self.finale * 0.85
        let t = min(max(now.timeIntervalSince(since) / time, 0), 1)
        // Quick from the start, as news may come many times in one glide
        return from + (target - from) * (1 - (1 - t) * (1 - t))
    }

    func fold(at now: Date) -> Double {
        var fold = now.timeIntervalSince(started) / Self.folding
        // A copy that was over at once folds on the way
        if let ended { fold = max(fold, now.timeIntervalSince(ended) / (Self.finale * 0.4)) }
        return min(max(fold, 0), 1)
    }

    /// Until when something moves and has to be drawn
    var busyUntil: Date {
        max(since.addingTimeInterval(Self.finale), started.addingTimeInterval(Self.folding), lost?.since.addingTimeInterval(Self.finale) ?? .distantPast)
    }

    private func move(_ now: Date, _ change: () -> Void) {
        let old = travelled
        let here = position(at: now)
        change()
        guard travelled != old || ended != nil else { return }
        // A step of a point or two is taken at once, so that a long copy is not drawn all along
        (from, since) = ended == nil && abs(travelled - here) < 0.025 ? (travelled, .distantPast) : (here, now)
    }

    private func changeCover(_ now: Date) {
        guard next != cover, now.timeIntervalSince(coverSince) >= Self.coverPause else { return }
        (cover, coverSince) = (next, now)
        guard let cover else { return picture = nil }
        Task {
            let image = await Covers.shared.image(cover, version: 0, pixels: 80)
            if cover == self.cover { picture = image }
        }
    }

    func begin(_ name: String, cover: String?, now: Date = .now) {
        guard ended == nil else { return }
        (current, next) = (name, cover)
        move(now) { bookProgress = 0 }
        changeCover(now)
    }

    func copied(_ bookProgress: Double, now: Date = .now) {
        guard ended == nil else { return }
        move(now) { self.bookProgress = min(max(bookProgress, 0), 1) }
        changeCover(now)
    }

    /// What is known altogether, as the wireless side tells it
    func count(landed: Int, failed: Int, bookProgress: Double, now: Date = .now) {
        guard ended == nil else { return }
        if failed > self.failed, landed + failed < total { lost = (position(at: now), now) }
        move(now) { (self.landed, self.failed, self.bookProgress) = (landed, failed, min(max(bookProgress, 0), 1)) }
        changeCover(now)
    }

    func land(now: Date = .now) { count(landed: landed + 1, failed: failed, bookProgress: 0, now: now) }

    func fail(now: Date = .now) { count(landed: landed, failed: failed + 1, bookProgress: 0, now: now) }

    /// Nothing more will come. Whatever is not there by now does not arrive.
    func finish(now: Date = .now) {
        guard ended == nil else { return }
        move(now) { ended = now }
    }
}

extension AppModel {
    /// Follows what the wireless side says it is sending
    func track(_ sending: Sending?, to name: String?) {
        if let sending {
            // The last word is repeated until the e-reader is at rest again
            guard !sending.finished || wireless != nil else { return }
            let boat = wireless ?? ProgressBoat(title: "Sending to \(name ?? "KOReader")", total: Int(sending.total), canStop: false)
            if wireless == nil { wireless = boat }
            if !sending.title.isEmpty, sending.title != boat.current { boat.begin(sending.title, cover: sending.cover) }
            boat.count(landed: Int(sending.sent), failed: Int(sending.failed), bookProgress: sending.progress)
            if !sending.finished { return }
        }
        guard let boat = wireless else { return }
        boat.finish()
        (departed, wireless) = (boat, nil)
    }
}
