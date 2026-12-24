import Foundation
import Observation

@MainActor @Observable
final class ReaderSession {
    enum Phase {
        case loading
        case locked(wrongPassword: Bool)
        case ready(any ReaderPages)
        case failed(String)
        case elsewhere
    }

    let id: Int64
    private(set) var phase = Phase.loading
    private(set) var book: Book?
    private(set) var highlights: [Highlight] = []
    private(set) var offer: Place?

    @ObservationIgnored private let model: AppModel
    @ObservationIgnored private var core: Kashkol?
    @ObservationIgnored private var format = ""
    @ObservationIgnored private var saved: Place?
    @ObservationIgnored private var waiting: Task<Void, Never>?
    @ObservationIgnored private var toldAboutSaving = false
    @ObservationIgnored private var isClosed = false
    @ObservationIgnored private var changes = 0
    @ObservationIgnored private var newestShown = 0

    static let delay = Duration.milliseconds(1200)

    init(_ id: Int64, model: AppModel) { (self.id, self.model) = (id, model) }

    var pages: (any ReaderPages)? {
        if case .ready(let pages) = phase { pages } else { nil }
    }

    func open(password: String? = nil) async {
        guard pages == nil, let core = core ?? model.core else { return }
        self.core = core
        let id = id
        do {
            let book = try await offMain { try core.book(id: id) }
            self.book = book
            guard let file = book.fileToRead else {
                phase = .failed("The file of “\(book.title)” is no longer in the library folder.")
                return
            }
            format = file.format
            guard let pages = try await makeReaderPages(for: book, file: file, core: core, password: password) else {
                model.openInOtherApp(book)
                phase = .elsewhere
                return
            }
            let format = format
            let (places, highlights) = try await offMain { (try core.places(bookId: id, format: format), try core.highlights(bookId: id)) }
            guard !isClosed else { return pages.close() }
            let opening = OpeningPlace(places)
            pages.appearance = Preferences.readerAppearance
            pages.paperColor = pages.appearance.paper.color
            if let start = opening.start { pages.go(to: start) }
            offer = opening.offer
            saved = pages.place
            model.readers[id] = self
            phase = .ready(pages)
            show(highlights)
        } catch ReaderError.needsPassword {
            phase = .locked(wrongPassword: password != nil)
        } catch {
            phase = .failed(error.text)
        }
    }

    func close() {
        guard !isClosed else { return }
        isClosed = true
        saveNow()
        if model.readers[id] === self { model.readers[id] = nil }
        pages?.close()
    }

    func placeChanged() {
        waiting?.cancel()
        waiting = Task { [weak self] in
            try? await Task.sleep(for: Self.delay)
            if !Task.isCancelled { self?.saveNow() }
        }
    }

    func saveNow(always: Bool = false) {
        waiting?.cancel()
        guard let core, let place = pages?.place, always || saved.map({ !$0.isSameSpot(as: place) }) ?? true else { return }
        saved = place
        let (id, format, number) = (id, format, nextChange())
        let result = model.inOrder { try core.savePlace(bookId: id, format: format, place: place) }
        Task {
            do { update(try await result.value, number) } catch {
                saved = nil
                if !toldAboutSaving { model.show(error, "Your place could not be saved", reader: id) }
                toldAboutSaving = true
            }
        }
    }

    func goToOffer() {
        guard let offer else { return }
        self.offer = nil
        pages?.go(to: offer)
        saveNow(always: true)
    }

    func stay() {
        offer = nil
        saveNow(always: true)
    }

    func markFinished() {
        guard let core else { return }
        saveNow()
        let (id, number) = (id, nextChange())
        let result = model.inOrder { try core.setReading(id: id, status: .finished) }
        Task {
            do { update(try await result.value, number) } catch { model.show(error, "The status could not be saved", reader: id) }
        }
    }

    private func nextChange() -> Int {
        changes += 1
        return changes
    }

    private func update(_ new: Book, _ number: Int) {
        guard number > newestShown else { return }
        newestShown = number
        book = new
        if let core { model.replace(new, from: core) }
    }

    func addHighlight(color: String, note: String? = nil) {
        guard let core, let new = pages?.newHighlight(color: color, note: note) else { return }
        pages?.clearSelection()
        let id = id
        changeHighlights("The highlight could not be saved") { _ = try core.addHighlight(bookId: id, highlight: new) }
    }

    func updateHighlight(_ highlight: Int64, note: String? = nil, color: String? = nil) {
        guard let core else { return }
        changeHighlights("The highlight could not be changed") { _ = try core.updateHighlight(id: highlight, note: note, color: color) }
    }

    func deleteHighlight(_ highlight: Int64) {
        guard let core else { return }
        pages?.clickedHighlight = nil
        changeHighlights("The highlight could not be deleted") { try core.deleteHighlight(id: highlight) }
    }

    private func changeHighlights(_ problem: String, _ change: @escaping @Sendable () throws -> Void) {
        guard let core else { return }
        let (id, number) = (id, nextChange())
        let changed = model.inOrder(change)
        let read = model.inOrder { (try core.highlights(bookId: id), try core.book(id: id)) }
        Task {
            do { try await changed.value } catch { model.show(error, problem, reader: id) }
            guard let (highlights, book) = try? await read.value else { return }
            if number > newestShown { show(highlights) }
            update(book, number)
        }
    }

    private func show(_ new: [Highlight]) {
        highlights = new.enumerated().sorted { ($0.element.page ?? 0, $0.offset) < ($1.element.page ?? 0, $1.offset) }.map(\.element)
        pages?.highlights = highlights
    }
}
