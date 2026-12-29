import AppKit
import Observation

/// What the reader window needs from a book. PDFPages does it for PDFs, and
/// there is one more for the formats that CREngine opens.
///
/// How the window uses it:
/// 1. `makeReaderPages` returns the pages. Everything can be asked from then on,
///    but the view has no size yet.
/// 2. The window sets `appearance`, `paperColor` and `highlights`, calls
///    `go(to: Place)` and then shows `makeView()`. Pages that need the size of
///    the view for this have to remember it, and do it when they get a size.
/// 3. All properties are observed: the window redraws when they change, and
///    saves `place` and `appearance` when they do.
/// 4. `close()` when the window closes. Nothing is called after it.
///
/// The pages never write to the book, and never call the core to save things.
/// That is up to OpenBook.
@MainActor
protocol ReaderPages: AnyObject, Observable {
    var pageCount: Int { get }
    /// Counted from 1
    var page: Int { get }
    /// 0 to 100, counted as KOReader does: the last page is 100
    var progress: Double { get }
    var isAtEnd: Bool { get }
    var place: Place { get }
    var isRightToLeft: Bool { get }

    func nextPage()
    func previousPage()
    func nextScreen()
    func previousScreen()
    var scrolls: Bool { get }
    /// Counted from 1. Numbers outside the book go to the first or last page.
    func go(toPage page: Int)
    func go(to place: Place)
    func go(to entry: ContentsEntry)
    func go(to hit: SearchHit)
    func go(to highlight: Highlight)
    /// Goes to what a search inside all books found, and marks it as `go(to: SearchHit)` does
    func jump(to passage: InsideMatch) async

    var contents: [ContentsEntry] { get }
    func search(_ text: String, found: @escaping @MainActor ([SearchHit]) -> Void) async
    func clearSearch()

    var selection: ReaderSelection? { get }
    func newHighlight(color: String, note: String?) -> NewHighlight?
    func copySelection()
    func clearSelection()
    var highlights: [Highlight] { get set }
    var clickedHighlight: ClickedHighlight? { get set }

    var appearanceOptions: Set<AppearanceOption> { get }
    var appearance: ReaderAppearance { get set }
    var paperColor: PaperColor { get set }
    func changeSize(by steps: Int)
    var fonts: [String] { get }

    /// Back from where a link led
    func goBack()

    func makeView() -> NSView
    /// The view that the keys go to
    var keyView: NSView { get }
    func close()
}

extension ReaderPages {
    var isAtEnd: Bool { pageCount > 0 && page >= pageCount }
    var isRightToLeft: Bool { false }
    var scrolls: Bool { false }
    var fonts: [String] { [] }
    func nextScreen() { nextPage() }
    func previousScreen() { previousPage() }

    var keyView: NSView { makeView() }

    func resetSize() {
        let usual = ReaderAppearance()
        if appearanceOptions.contains(.zoom) { appearance.fit = usual.fit } else { appearance.fontSize = usual.fontSize }
    }

    func nextChapter() {
        if let entry = contents.first(where: { ($0.page ?? 0) > page }) { go(to: entry) }
    }

    /// To the start of this chapter first, as with songs
    func previousChapter() {
        if let entry = contents.last(where: { ($0.page ?? .max) < page }) { go(to: entry) }
    }

    var chapter: ContentsEntry? { contents.last { ($0.page ?? .max) <= page } }
}

struct ContentsEntry: Identifiable, Hashable {
    let id: Int
    let title: String
    let depth: Int
    var page: Int?
    let target: String
}

struct SearchHit: Identifiable, Hashable {
    let id: Int
    let page: Int
    let before: String
    let match: String
    let after: String
    let target: String
}

struct ReaderSelection: Equatable {
    let text: String
    let rect: CGRect
}

struct ClickedHighlight: Equatable {
    let id: Int64
    let rect: CGRect
}

enum ReaderError: LocalizedError {
    case needsPassword
    case unreadable

    var errorDescription: String? {
        switch self {
        case .needsPassword: "The book is locked with a password."
        case .unreadable: "The file is damaged, or is not what its name says."
        }
    }
}

let readerFormats: Set<String> = ["pdf", "epub", "fb2", "mobi"]

@MainActor
func makeReaderPages(for book: Book, file: BookFile, core: LibraryCore, password: String? = nil) async throws -> (any ReaderPages)? {
    let url = URL(fileURLWithPath: file.path)
    switch file.format {
    case "pdf":
        return try await PDFPages.open(url, book: book, password: password)
    case "epub", "fb2", "mobi":
        return try await EpubPages.open(url, book: book, format: file.format, core: core)
    default:
        return nil
    }
}
