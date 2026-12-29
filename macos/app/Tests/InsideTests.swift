import PDFKit
import SwiftUI
import XCTest
@testable import Kashkol

/// Searching inside the books of a library made for the test. With PICTURES set to a
/// folder, also saves what it looks like. REAL is a folder of books to try as well.
@MainActor
final class InsideTests: XCTestCase {
    private var folder: URL!
    private var model: AppModel!
    private var windows: [NSWindow] = []
    private var sessions: [Int64: OpenBook] = [:]
    private let environment = ProcessInfo.processInfo.environment

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appending(path: "kashkol-inside-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder.appending(path: "in"), withIntermediateDirectories: true)
        for key in ["readerAppearance", "indexing"] + EpubScript.allCases.map({ "readerFont.\($0.rawValue)" }) { UserDefaults.standard.removeObject(forKey: key) }
        _ = window(CGSize(width: 1, height: 1), NSView())
        model = AppModel()
        let library = folder.appending(path: "library", directoryHint: .isDirectory)
        setenv("KASHKOL_LIBRARY", library.path, 1)
        await model.open(library, remember: false)
        XCTAssertNil(model.alert?.message)
        // What ContentView does: a new window, or the one that is there
        model.showReader = { [weak self] id in self?.showReader(id) }
    }

    override func tearDown() async throws {
        sessions.values.forEach { $0.close() }
        windows.forEach { $0.orderOut(nil) }
        model.quit()
        try FileManager.default.removeItem(at: folder)
    }

    private func window(_ size: CGSize, _ view: NSView) -> NSWindow {
        let window = NSWindow(contentRect: CGRect(origin: .zero, size: size), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = view
        window.orderBack(nil)
        windows.append(window)
        return window
    }

    private func showReader(_ id: Int64) {
        guard sessions[id] == nil else { return }
        let openBook = OpenBook(id, model: model)
        sessions[id] = openBook
        Task {
            await openBook.open()
            if let pages = openBook.pages { window(CGSize(width: 600, height: 500), pages.makeView()).layoutIfNeeded() }
        }
    }

    private func wait(_ what: String, seconds: Double = 20, _ done: () -> Bool) async throws {
        let end = Date.now.addingTimeInterval(seconds)
        while !done() {
            guard Date.now < end else { return XCTFail("\(what) did not happen. \(model.alert?.message ?? "")") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private func add(_ files: [URL]) async throws {
        model.add(files)
        try await wait("adding", seconds: 60) { model.task == nil }
        try await indexed()
    }

    private func indexed(seconds: Double = 60) async throws {
        let core = try XCTUnwrap(model.core)
        try await wait("indexing", seconds: seconds) { model.indexer.progress == nil && (try? core.booksToIndex().isEmpty) == true }
    }

    private func search(_ text: String) async throws -> [SearchInsideBooks.Found] {
        model.searchScope = .inside
        model.query = text
        try await wait("searching for \(text)") { model.inside.answered == text }
        return model.inside.results
    }

    private func makeEpub(_ title: String, language: String, chapters: [String]) throws -> URL {
        let source = folder.appending(path: UUID().uuidString)
        let numbers = chapters.indices
        var files = [
            "mimetype": "application/epub+zip",
            "META-INF/container.xml": #"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
            "book.opf": #"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="i"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>\#(title)</dc:title><dc:creator>Someone</dc:creator><dc:language>\#(language)</dc:language><dc:identifier id="i">\#(UUID().uuidString)</dc:identifier></metadata><manifest><item id="n" href="toc.ncx" media-type="application/x-dtbncx+xml"/>\#(numbers.map { #"<item id="c\#($0)" href="c\#($0).xhtml" media-type="application/xhtml+xml"/>"# }.joined())</manifest><spine toc="n">\#(numbers.map { #"<itemref idref="c\#($0)"/>"# }.joined())</spine></package>"#,
            "toc.ncx": #"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><navMap>\#(numbers.map { #"<navPoint id="p\#($0)" playOrder="\#($0 + 1)"><navLabel><text>Chapter \#($0 + 1)</text></navLabel><content src="c\#($0).xhtml"/></navPoint>"# }.joined())</navMap></ncx>"#,
        ]
        for (i, chapter) in chapters.enumerated() {
            files["c\(i).xhtml"] = #"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>\#(i)</title></head><body>\#(chapter)</body></html>"#
        }
        for (name, text) in files {
            let url = source.appending(path: name)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data(text.utf8).write(to: url)
        }
        let result = folder.appending(path: "in/\(title).epub")
        for arguments in [["-q", "-X", "-0", result.path, "mimetype"], ["-q", "-X", "-r", result.path, ".", "-x", "mimetype"]] {
            let zip = Process()
            zip.executableURL = URL(fileURLWithPath: "/usr/bin/zip")
            zip.arguments = arguments
            zip.currentDirectoryURL = source
            try zip.run()
            zip.waitUntilExit()
        }
        return result
    }

    /// Three chapters; "lighthouse" comes once in the second and once in the third, and the
    /// common word "page" everywhere
    private func english() throws -> URL {
        let chapters = (1...3).map { chapter in
            "<h1>Chapter \(chapter)</h1>" + (1...60).map { line in
                var text = "This is paragraph \(line) of chapter \(chapter), with enough words in it to fill a line or two of the page in the window."
                if chapter == 2, line == 40 { text += " The old lighthouse stood there." }
                if chapter == 3, line == 30 { text += " A <i>second</i> lighthouse, and a zebra crossing." }
                return "<p>\(text)</p>"
            }.joined()
        }
        return try makeEpub("An English Book", language: "en", chapters: chapters)
    }

    private func makePDF() throws -> URL {
        let url = folder.appending(path: "in/A Printed Book.pdf")
        var box = CGRect(x: 0, y: 0, width: 400, height: 600)
        let context = try XCTUnwrap(CGContext(url as CFURL, mediaBox: &box, nil))
        for page in 1...12 {
            context.beginPDFPage(nil)
            NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
            var lines = ["This is page number \(page) of the printed book."]
            if page == 3 { lines += ["The keeper of the lighthouse", "slept until noon."] }
            if page == 9 { lines.append("Nobody saw the albatross.") }
            for (i, line) in lines.enumerated() {
                NSAttributedString(string: line, attributes: [.font: NSFont(name: "Helvetica", size: 18)!]).draw(at: CGPoint(x: 40, y: 500 - 28 * i))
            }
            NSGraphicsContext.current = nil
            context.endPDFPage()
        }
        context.closePDF()
        return url
    }

    private func makeFB2() throws -> URL {
        let url = folder.appending(path: "in/A Fiction Book.fb2")
        let filler = String(repeating: "<p>The road went on and on between the hills.</p>", count: 200)
        try Data("""
        <?xml version="1.0" encoding="utf-8"?><FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><description><title-info><book-title>A Fiction Book</book-title><lang>en</lang></title-info></description><body><section><title><p>Setting Out</p></title>\(filler)</section><section><title><p>Coming Home</p></title>\(filler)<p>At last a porcupine came out to greet them.</p></section></body></FictionBook>
        """.utf8).write(to: url)
        return url
    }

    private func urdu() throws -> URL {
        let paragraph = "<p>یہ ایک پرانی کہانی ہے جو ہم نے اپنے بزرگوں سے سنی تھی اور آج تک یاد ہے۔</p>"
        return try makeEpub("اردو کتاب", language: "ur", chapters: [
            String(repeating: paragraph, count: 30),
            String(repeating: paragraph, count: 10) + "<p>بادشاہ نے كتاب کھولی اور دیر تک پڑھتا رہا۔</p>" + String(repeating: paragraph, count: 10),
        ])
    }

    /// The scope bar is the only way in, so see that the window has it
    func testMainWindow() async throws {
        try await add([english()])
        let host = NSHostingController(rootView: ContentView().environment(model))
        host.sceneBridgingOptions = [.toolbars, .title]
        let window = NSWindow(contentViewController: host)
        window.isReleasedWhenClosed = false
        window.setContentSize(CGSize(width: 1100, height: 600))
        window.makeKeyAndOrderFront(nil)
        windows.append(window)
        try await wait("the search field") { window.toolbar?.items.contains { $0 is NSSearchToolbarItem } == true }
        NSApp.activate(ignoringOtherApps: true)
        (window.toolbar?.items.first { $0 is NSSearchToolbarItem } as? NSSearchToolbarItem)?.beginSearchInteraction()
        try await Task.sleep(for: .seconds(1))
        model.searchScope = .inside
        model.query = "lighthouse"
        try await Task.sleep(for: .seconds(1))
        XCTAssertEqual(model.inside.results.count, 1)
        try await save("window", try XCTUnwrap(window.contentView?.superview))
    }

    func testIndexingAndSearching() async throws {
        let scan = URL(fileURLWithPath: try XCTUnwrap(environment["SAMPLES"], "set TEST_RUNNER_SAMPLES")).appending(path: "scan.pdf")
        let damaged = folder.appending(path: "in/Damaged.epub")
        try Data("not a zip".utf8).write(to: damaged)
        let badPDF = folder.appending(path: "in/Broken.pdf")
        try Data("not a PDF".utf8).write(to: badPDF)
        let text = folder.appending(path: "in/Notes.azw3")
        try Data("lighthouse".utf8).write(to: text)
        try await add([english(), makePDF(), makeFB2(), urdu(), scan, damaged, badPDF, text])
        XCTAssertEqual(model.books.count, 8, model.report?.items.map(\.title).joined() ?? "")

        var found = try await search("lighthouse")
        XCTAssertEqual(found.map(\.book.title), ["An English Book", "A Printed Book"])
        XCTAssertEqual(found.map(\.count), [2, 1])
        XCTAssertEqual(found[0].hits.map(\.chapter), ["Chapter 2", "Chapter 3"])
        XCTAssertEqual(found[1].hits[0].page, 3)
        XCTAssertEqual(model.books.count, 8, "the library is not narrowed")
        try await picture("inside", InsideView(), width: 760, height: 620)

        found = try await search("porcupine")
        XCTAssertEqual(found.map(\.book.title), ["A Fiction Book"])
        XCTAssertEqual(found.first?.hits.first?.chapter, "Coming Home")
        found = try await search("کتاب کھولی")
        XCTAssertEqual(found.first?.hits.first?.matched, "كتاب کھولی")
        try await picture("inside-urdu", InsideView(), width: 760, height: 420)
        found = try await search("paragraph window")
        XCTAssertGreaterThan(found[0].count, 3)
        XCTAssertEqual(found[0].hits.count, 3)
        model.inside.showAll(found[0].id, core: model.core!)
        try await wait("all of one book") { model.inside.results[0].hits.count == found[0].count }
        model.inside.showFewer(found[0].id)
        XCTAssertEqual(model.inside.results[0].hits.count, 3)
        found = try await search("xylophone")
        XCTAssertEqual(found.count, 0)
        try await picture("inside-nothing", InsideView(), width: 760, height: 420)

        // Typing on: only the last answer counts
        model.query = "lighthouse"
        model.query = "albatross"
        try await wait("the newest answer") { model.inside.answered == "albatross" }
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(model.inside.results.map(\.book.title), ["A Printed Book"])

        // A deleted book is gone from the results
        model.delete([model.inside.results[0].id])
        try await wait("deleting") { model.inside.results.isEmpty }
        model.filter = .reading
        XCTAssertEqual(model.searchScope, .library)
        XCTAssertEqual(model.query, "")
    }

    private func savedPage(_ book: Book, _ format: String) throws -> Place? {
        try XCTUnwrap(model.core).places(bookId: book.id, format: format).mac
    }

    private func text(of pages: EpubPages) async throws -> String {
        var words: [String] = []
        let size = pages.view.bounds.size
        pages.select(from: CGPoint(x: 1, y: 1), to: CGPoint(x: size.width - 1, y: size.height - 1), isDone: true)
        try await wait("selecting") { pages.selection != nil }
        words.append(pages.selection?.text ?? "")
        pages.clearSelection()
        return words.joined()
    }

    private func reader(_ book: Book) async throws -> OpenBook {
        try await wait("the reader of \(book.title)") { sessions[book.id]?.pages != nil }
        return try XCTUnwrap(sessions[book.id])
    }

    func testOpeningAHitInAnEpub() async throws {
        try await add([english()])
        var found = try await search("lighthouse")
        let book = found[0].book
        model.open(found[0].hits[0], of: book)
        let openBook = try await reader(book)
        let pages = try XCTUnwrap(openBook.pages as? EpubPages)
        try await wait("the hit") { pages.page > 1 }
        openBook.saveNow()
        var shown = try await text(of: pages)
        XCTAssertTrue(shown.contains("old lighthouse"), shown)
        XCTAssertNil(try savedPage(book, "epub"), "looking something up saves no place")
        XCTAssertNil(openBook.offer)

        // Reading on from there does
        pages.nextPage()
        try await wait("the next page") { pages.place.progress == pages.progress }
        try await Task.sleep(for: .milliseconds(300))
        openBook.saveNow()
        try await wait("saving") { (try? savedPage(book, "epub")) != nil }
        let kept = try XCTUnwrap(savedPage(book, "epub"))

        // The window is open: a hit in italics, and a common word far down the book
        found = try await search("second lighthouse")
        let first = pages.page
        model.open(found[0].hits[0], of: book)
        try await wait("the second hit") { pages.page > first }
        try await Task.sleep(for: .milliseconds(500))
        shown = try await text(of: pages)
        XCTAssertTrue(shown.contains("second lighthouse"), shown)
        try await save("reader-hit", pages.view)

        found = try await search("\"of chapter 2, with\"")
        model.inside.showAll(book.id, core: model.core!)
        try await wait("all") { model.inside.results[0].hits.count == found[0].count }
        let hit = model.inside.results[0].hits[model.inside.results[0].hits.count / 2]
        let before = pages.page
        model.open(hit, of: book)
        try await wait("a hit among many") { pages.page != before }
        try await Task.sleep(for: .milliseconds(500))
        shown = try await text(of: pages)
        XCTAssertTrue(shown.contains("of chapter 2, with"), shown)

        // Nothing like it in the book: to the percentage
        var lost = hit
        (lost.matched, lost.progress) = ("not in the book at all", 100)
        model.open(lost, of: book)
        try await wait("the end") { pages.page == pages.pageCount }

        openBook.close()
        sessions[book.id] = nil
        XCTAssertEqual(try savedPage(book, "epub")?.xpointer, kept.xpointer, "the place is where it was left")

        // Opened as usual, it starts there, without the jump
        model.openBook(book)
        let again = try await reader(book)
        try await wait("laying out") { (again.pages?.pageCount ?? 0) > 0 }
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(again.pages?.place.xpointer, kept.xpointer)
    }

    func testOpeningAHitInAPdf() async throws {
        try await add([makePDF()])
        let found = try await search("keeper lighthouse")
        let book = found[0].book
        model.open(found[0].hits[0], of: book)
        let openBook = try await reader(book)
        let pages = try XCTUnwrap(openBook.pages as? PDFPages)
        try await wait("the hit") { pages.view.pdf.highlightedSelections != nil }
        XCTAssertEqual(pages.page, 3)
        XCTAssertEqual(pages.view.pdf.highlightedSelections?.first?.string?.lowercased(), "keeper")
        openBook.saveNow()
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertNil(try savedPage(book, "pdf"))

        pages.go(toPage: 6)
        openBook.saveNow()
        try await wait("saving") { (try? savedPage(book, "pdf"))??.page == 6 }
        let other = try await search("albatross")
        model.open(other[0].hits[0], of: book)
        try await wait("the other hit") { pages.page == 9 }
        openBook.close()
        sessions[book.id] = nil
        XCTAssertEqual(try savedPage(book, "pdf")?.page, 6)
    }

    private func picture<V: View>(_ name: String, _ view: V, width: CGFloat, height: CGFloat) async throws {
        guard environment["PICTURES"] != nil else { return }
        let host = NSHostingView(rootView: view.environment(model).frame(width: width, height: height).background(Color(nsColor: .windowBackgroundColor)))
        let window = window(CGSize(width: width, height: height), host)
        try await Task.sleep(for: .milliseconds(700))
        try await save(name, host)
        window.orderOut(nil)
    }

    private func save(_ name: String, _ view: NSView) async throws {
        guard let folder = environment["PICTURES"] else { return }
        let bitmap = try XCTUnwrap(view.bitmapImageRepForCachingDisplay(in: view.bounds))
        view.cacheDisplay(in: view.bounds, to: bitmap)
        try bitmap.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: folder).appending(path: "\(name).png"))
    }

    private func note(_ line: String) {
        print(line)
        guard let folder = environment["PICTURES"] else { return }
        let url = URL(fileURLWithPath: folder).appending(path: "real.txt")
        let old = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
        try? (old + line + "\n").write(to: url, atomically: true, encoding: .utf8)
    }

    /// The text of real books: what is found opens at a page that shows it
    func testRealBooks() async throws {
        guard let real = environment["REAL"] else { throw XCTSkip("no REAL") }
        let files = try FileManager.default.contentsOfDirectory(at: URL(fileURLWithPath: real), includingPropertiesForKeys: nil)
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
        let start = Date.now
        model.add(files)
        try await wait("adding", seconds: 120) { model.task == nil }
        model.searchScope = .inside
        model.query = "the"
        if model.indexer.progress != nil { try await picture("real-reading", InsideView(), width: 760, height: 420) }
        try await indexed(seconds: 120)
        let index = model.folder!.appending(path: ".library/search.db")
        let size = ["", "-wal"].reduce(0) { $0 + ((try? FileManager.default.attributesOfItem(atPath: index.path + $1)[.size] as? Int) ?? 0) }
        note("added and indexed \(model.books.count) books in \(Date.now.timeIntervalSince(start)) s, index \(size / 1000) KB, files \(files.reduce(0) { $0 + ((try? $1.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0) } / 1000) KB")

        for (number, query) in (environment["WORDS"] ?? "the").split(separator: "|").map(String.init).enumerated() {
            let clock = Date.now
            let found = try await search(query)
            note("\(query): \(found.map { "\($0.book.title) \($0.count)" }.prefix(6)) in \(Date.now.timeIntervalSince(clock)) s")
            guard let first = found.first else { continue }
            try await picture("real-\(number)-results", InsideView(), width: 760, height: 620)
            // Not the first hit of the book, which could be right by chance
            let hit = first.hits[first.hits.count - 1]
            note("  hit at \(hit.progress)% \(hit.chapter) page \(hit.page ?? 0): \(hit.before)[\(hit.matched)]\(hit.after)")
            let opened = Date.now
            sessions[first.id]?.close()
            sessions[first.id] = nil
            model.open(hit, of: first.book)
            let openBook = try await reader(first.book)
            if let pages = openBook.pages as? EpubPages {
                try await wait("the hit", seconds: 60) { pages.pageCount > 0 && (hit.progress < 3 || pages.page > 1) }
                try await Task.sleep(for: .milliseconds(1500))
                let shown = try await text(of: pages)
                note("  opened page \(pages.page) of \(pages.pageCount) after \(Date.now.timeIntervalSince(opened)) s, shows the word: \(shown.contains(hit.matched))")
                try await save("real-\(number)-reader", pages.view)
            } else if let pages = openBook.pages as? PDFPages {
                try await wait("the hit", seconds: 30) { pages.view.pdf.highlightedSelections != nil }
                try await Task.sleep(for: .milliseconds(800))
                note("  opened page \(pages.page) of \(pages.pageCount), marked \(pages.view.pdf.highlightedSelections?.first?.string ?? "nothing")")
                try await save("real-\(number)-reader", pages.view)
            }
        }
    }
}
