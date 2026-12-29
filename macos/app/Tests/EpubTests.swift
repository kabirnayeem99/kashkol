import SwiftUI
import XCTest
@testable import Kashkol

/// Books laid out by CREngine, in a library made for the test. With PICTURES set
/// to a folder and EPUBS to one with books, also saves what those look like.
@MainActor
final class EpubTests: XCTestCase {
    private var folder: URL!
    private var model: AppModel!
    private var windows: [NSWindow] = []
    private let environment = ProcessInfo.processInfo.environment

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appending(path: "kashkol-epub-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder.appending(path: "in"), withIntermediateDirectories: true)
        for key in ["readerAppearance"] + EpubScript.allCases.map({ "readerFont.\($0.rawValue)" }) { UserDefaults.standard.removeObject(forKey: key) }
        let keeper = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 1, height: 1), styleMask: [.borderless], backing: .buffered, defer: false)
        keeper.isReleasedWhenClosed = false
        keeper.orderBack(nil)
        windows = [keeper]
        model = AppModel()
        let library = folder.appending(path: "library", directoryHint: .isDirectory)
        setenv("KASHKOL_LIBRARY", library.path, 1)
        await model.open(library, remember: false)
    }

    override func tearDown() async throws {
        windows.dropFirst().forEach { $0.orderOut(nil) }
        model.quit()
        try FileManager.default.removeItem(at: folder)
    }

    private func makeEpub(_ title: String, language: String, chapters: [String], extra: [String: String] = [:]) throws -> URL {
        let source = folder.appending(path: UUID().uuidString)
        var files = extra
        files["META-INF/container.xml"] = #"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#
        let numbers = chapters.indices
        files["book.opf"] = #"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="i"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>\#(title)</dc:title><dc:creator>Someone</dc:creator><dc:language>\#(language)</dc:language><dc:identifier id="i">\#(UUID().uuidString)</dc:identifier></metadata><manifest><item id="n" href="toc.ncx" media-type="application/x-dtbncx+xml"/>\#(numbers.map { #"<item id="c\#($0)" href="c\#($0).xhtml" media-type="application/xhtml+xml"/>"# }.joined())</manifest><spine toc="n">\#(numbers.map { #"<itemref idref="c\#($0)"/>"# }.joined())</spine></package>"#
        files["toc.ncx"] = #"<?xml version="1.0"?><ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><navMap>\#(numbers.map { #"<navPoint id="p\#($0)" playOrder="\#($0 + 1)"><navLabel><text>Chapter \#($0 + 1)</text></navLabel><content src="c\#($0).xhtml"/></navPoint>"# }.joined())</navMap></ncx>"#
        for (i, chapter) in chapters.enumerated() {
            files["c\(i).xhtml"] = #"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>\#(i)</title></head><body>\#(chapter)</body></html>"#
        }
        for (name, text) in files {
            let url = source.appending(path: name)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data(text.utf8).write(to: url)
        }
        let result = folder.appending(path: "in/\(UUID().uuidString).epub")
        for arguments in [["-q", "-X", "-0", result.path, "mimetype"], ["-q", "-X", "-r", result.path, ".", "-x", "mimetype"]] {
            if arguments.contains("-0") { try Data("application/epub+zip".utf8).write(to: source.appending(path: "mimetype")) }
            let zip = Process()
            zip.executableURL = URL(fileURLWithPath: "/usr/bin/zip")
            zip.arguments = arguments
            zip.currentDirectoryURL = source
            try zip.run()
            zip.waitUntilExit()
            XCTAssertEqual(zip.terminationStatus, 0)
        }
        return result
    }

    private func english() throws -> URL {
        let chapters = (1...3).map { chapter in
            "<h1>Chapter \(chapter)</h1>" + (1...60).map { "<p>This is paragraph number\($0)of\(chapter), with enough words in it to fill a line or two of the page in the window.</p>" }.joined()
        }
        return try makeEpub("An English Book", language: "en", chapters: chapters)
    }

    private func openBook(_ url: URL) async throws -> Book {
        let core = try XCTUnwrap(model.core, model.alert?.message ?? "")
        let id = try core.add(file: url.path).bookId
        await model.reload()
        return try XCTUnwrap(model.books.first { $0.id == id })
    }

    private func openForReading(_ book: Book, seconds: Double = 10) async throws -> (OpenBook, EpubPages) {
        let openBook = OpenBook(book.id, model: model)
        await openBook.open()
        let pages = try XCTUnwrap(openBook.pages as? EpubPages, "\(openBook.phase)")
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 600, height: 500), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = pages.makeView()
        window.layoutIfNeeded()
        windows.append(window)
        try await wait("laying out", seconds: seconds) { pages.pageCount > 0 }
        return (openBook, pages)
    }

    private func wait(_ what: String, seconds: Double = 10, _ done: () -> Bool) async throws {
        let end = Date.now.addingTimeInterval(seconds)
        while !done() {
            guard Date.now < end else { return XCTFail("\(what) did not happen. \(model.alert?.message ?? "")") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private func turn(_ pages: EpubPages, to number: Int) async throws {
        let old = pages.place.xpointer
        pages.go(toPage: number)
        try await wait("turning to \(number)") { pages.place.xpointer != old }
    }

    func testOpeningTurningAndPlaces() async throws {
        let book = try await openBook(english())
        let core = try XCTUnwrap(model.core)
        var (openBook, pages) = try await openForReading(book)
        XCTAssertGreaterThan(pages.pageCount, 6)
        XCTAssertEqual(pages.page, 1)
        XCTAssertFalse(pages.isRightToLeft)
        XCTAssertEqual(pages.contents.map(\.title), ["Chapter 1", "Chapter 2", "Chapter 3"])
        XCTAssertTrue(pages.fonts.contains("Iowan Old Style"))
        XCTAssertNil(pages.place.xpointer, "nobody moved yet")

        try await turn(pages, to: 4)
        let place = try XCTUnwrap(pages.place.xpointer)
        XCTAssertTrue(place.contains("DocFragment[1]") && place.contains("/p["), place)
        let before = pages.pageCount

        pages.appearance.fontSize = 30
        try await wait("larger text") { pages.pageCount > before }
        XCTAssertEqual(pages.place.xpointer, place)
        XCTAssertGreaterThan(pages.page, 4)
        let larger = pages.pageCount

        pages.go(toPage: pages.contents[1].page ?? 0)
        pages.appearance.fontSize = 24
        try await wait("chapter 2") { pages.place.xpointer?.contains("DocFragment[2]") == true && pages.pageCount < larger }
        XCTAssertEqual(pages.page, pages.contents[1].page)
        pages.appearance.fontSize = 30
        try await wait("the larger text again") { pages.pageCount == larger }
        pages.go(to: Place(xpointer: place, page: nil, progress: 0, domVersion: pages.place.domVersion, updatedAt: 0))
        windows.last?.setContentSize(CGSize(width: 900, height: 800))
        windows.last?.layoutIfNeeded()
        try await wait("a larger window") { pages.pageCount < larger }
        XCTAssertEqual(pages.place.xpointer, place)

        openBook.close()
        try await wait("saving") { (try? core.places(bookId: book.id, format: "epub").mac?.xpointer) == place }
        XCTAssertNotNil(try core.places(bookId: book.id, format: "epub").mac?.domVersion)
        (openBook, pages) = try await openForReading(book)
        XCTAssertEqual(pages.place.xpointer, place)
        XCTAssertGreaterThan(pages.page, 1)
        openBook.close()
    }

    func testContentsSearchAndHighlights() async throws {
        let book = try await openBook(english())
        var (openBook, pages) = try await openForReading(book)
        pages.go(to: pages.contents[2])
        try await wait("chapter 3") { pages.page == pages.contents[2].page }

        var hits: [SearchHit] = []
        await pages.search("number40of2") { hits += $0 }
        XCTAssertEqual(hits.map(\.match), ["number40of2"])
        pages.go(to: hits[0])
        try await wait("the match") { pages.page == hits[0].page }
        pages.clearSearch()

        let place = pages.place.xpointer
        pages.go(toPage: 2)
        try await wait("page 2") { pages.place.xpointer != place }
        for y in stride(from: 60.0, to: 300, by: 12) where pages.selection == nil {
            pages.select(from: CGPoint(x: 200, y: y), to: CGPoint(x: 200, y: y), isDone: true)
            try await Task.sleep(for: .milliseconds(100))
        }
        let selection = try XCTUnwrap(pages.selection)
        XCTAssertFalse(selection.text.isEmpty)
        XCTAssertGreaterThan(selection.rect.width, 3)
        openBook.addHighlight(color: "yellow", note: "A note")
        try await wait("the highlight") { openBook.highlights.count == 1 }
        XCTAssertEqual(openBook.highlights[0].text, selection.text)
        XCTAssertNotNil(openBook.highlights[0].start)
        openBook.close()

        (openBook, pages) = try await openForReading(book)
        try await wait("the highlight again") { pages.highlights.count == 1 }
        pages.go(to: pages.highlights[0])
        try await wait("its page") { pages.page == 2 }
        openBook.close()
    }

    func testRightToLeftAndFonts() async throws {
        let text = (1...80).map { "<p>یہ اردو کی کتاب کا پیراگراف نمبر \($0) ہے اور اس میں کچھ الفاظ ہیں۔</p>" }.joined()
        let (openBook, pages) = try await openForReading(openBook(makeEpub("اردو کتاب", language: "ur", chapters: [text])), seconds: 30)
        XCTAssertTrue(pages.isRightToLeft)
        XCTAssertFalse(pages.appearanceOptions.contains(.columns))
        XCTAssertEqual(pages.fonts.first, "Noto Nastaliq Urdu")
        pages.appearance.font = "Geeza Pro"
        XCTAssertEqual(Preferences.readerFont(.urdu), "Geeza Pro")
        XCTAssertNil(Preferences.readerFont(.latin))
        openBook.close()
    }

    func testScripts() {
        XCTAssertEqual(EpubScript(languages: ["bn-BD"], title: ""), .bengali)
        XCTAssertEqual(EpubScript(languages: ["urd"], title: ""), .urdu)
        XCTAssertEqual(EpubScript(languages: [], title: "اردو کہانیاں"), .urdu)
        XCTAssertEqual(EpubScript(languages: [], title: "প্রজেক্ট"), .bengali)
        XCTAssertEqual(EpubScript(languages: ["en"], title: ""), .latin)
        let koreader = Place(xpointer: "/body", page: nil, progress: 5, domVersion: nil, updatedAt: 1)
        XCTAssertNil(EpubPages.domVersion(for: SavedPlaces(mac: nil, koreader: nil)))
        XCTAssertEqual(EpubPages.domVersion(for: SavedPlaces(mac: nil, koreader: koreader)), 20171225)
    }

    func testFB2() async throws {
        let url = folder.appending(path: "in/book.fb2")
        let text = (1...80).map { "<p>Line number\($0) of a book in another format.</p>" }.joined()
        try Data(#"<?xml version="1.0" encoding="utf-8"?><FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><description><title-info><book-title>Other</book-title><lang>en</lang></title-info></description><body><section><title><p>First</p></title>\#(text)</section></body></FictionBook>"#.utf8).write(to: url)
        let (openBook, pages) = try await openForReading(openBook(url))
        XCTAssertGreaterThan(pages.pageCount, 2)
        var hits: [SearchHit] = []
        await pages.search("number70") { hits += $0 }
        XCTAssertEqual(hits.count, 1)
        openBook.close()
    }

    func testDamagedBook() async throws {
        let url = folder.appending(path: "in/bad.epub")
        try Data("not a book".utf8).write(to: url)
        let pages = EpubPages(url, languages: ["en"], title: "Bad", domVersion: nil)
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 600, height: 500), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = pages.makeView()
        window.layoutIfNeeded()
        windows.append(window)
        try await wait("the message") { pages.view.problem != nil }
        pages.close()
    }

    func testPictures() async throws {
        guard let pictures = environment["PICTURES"], let books = environment["EPUBS"] else { throw XCTSkip("no PICTURES and EPUBS") }
        for (i, url) in try FileManager.default.contentsOfDirectory(at: URL(fileURLWithPath: books), includingPropertiesForKeys: nil).filter({ readerFormats.subtracting(["pdf"]).contains($0.pathExtension) }).enumerated() {
            let (openBook, pages) = try await openForReading(openBook(url), seconds: 60)
            for (name, color) in [("light", PaperColor.light), ("dark", .dark)] {
                pages.paperColor = color
                try await turn(pages, to: pages.pageCount / 3 + (color == .dark ? 1 : 0))
                try await Task.sleep(for: .milliseconds(400))
                pages.select(from: CGPoint(x: 150, y: 150), to: CGPoint(x: 400, y: 230), isDone: true)
                try await Task.sleep(for: .milliseconds(400))
                let view = pages.view!
                let bitmap = try XCTUnwrap(view.bitmapImageRepForCachingDisplay(in: view.bounds))
                view.cacheDisplay(in: view.bounds, to: bitmap)
                try bitmap.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: pictures).appending(path: "epub-\(i)-\(name).png"))
            }
            let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 1200, height: 800), styleMask: [.titled], backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.contentView = NSHostingView(rootView: ReaderContent(openBook: openBook).environment(model))
            window.orderBack(nil)
            windows.append(window)
            try await Task.sleep(for: .seconds(url.lastPathComponent.contains("Byte") || pages.isRightToLeft ? 6 : 2))
            let whole = try XCTUnwrap(window.contentView)
            let picture = try XCTUnwrap(whole.bitmapImageRepForCachingDisplay(in: whole.bounds))
            whole.cacheDisplay(in: whole.bounds, to: picture)
            try picture.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: pictures).appending(path: "window-\(i).png"))
            openBook.close()
        }
    }
}
