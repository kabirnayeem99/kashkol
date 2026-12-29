import PDFKit
import SwiftUI
import XCTest
@testable import Kashkol

@MainActor
final class ReaderTests: XCTestCase {
    private var folder: URL!
    private var model: AppModel!
    private var windows: [NSWindow] = []
    private static let keeper: NSWindow = {
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 1, height: 1), styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.orderBack(nil)
        return window
    }()

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appending(path: "kashkol-reader-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder.appending(path: "in"), withIntermediateDirectories: true)
        UserDefaults.standard.removeObject(forKey: "readerAppearance")
        _ = Self.keeper
        model = AppModel()
    }

    override func tearDown() async throws {
        windows.forEach { $0.orderOut(nil) }
        model.quit()
        try FileManager.default.removeItem(at: folder)
    }

    private func makePDF(pages: Int = 12, password: String? = nil) throws -> URL {
        let first = 10
        var objects: [Int: String] = [
            1: "<</Type/Catalog/Pages 2 0 R/Outlines 4 0 R>>",
            2: "<</Type/Pages/Count \(pages)/MediaBox[0 0 400 600]/Kids[\((0..<pages).map { "\(first + $0 * 2) 0 R" }.joined(separator: " "))]>>",
            3: "<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>",
            4: "<</Type/Outlines/First 5 0 R/Last 6 0 R/Count 2>>",
            5: "<</Title(Beginning)/Parent 4 0 R/Next 6 0 R/Dest[\(first) 0 R/XYZ 0 600 0]>>",
            6: "<</Title(Middle  part)/Parent 4 0 R/Prev 5 0 R/First 7 0 R/Last 7 0 R/Count 1/Dest[\(first + 10) 0 R/XYZ 0 300 0]>>",
            7: "<</Title(Inside)/Parent 6 0 R/Dest[\(first + 14) 0 R/Fit]>>",
            8: "<<>>", 9: "<<>>",
        ]
        for number in 1...pages {
            var text = "BT /F 18 Tf 40 500 Td 24 TL (This is page number \(number) of the book.) Tj"
            if number == 3 { text += #" T* (The Quick brown fox jumps) Tj T* (over the lazy caf\351 dog.) Tj"# }
            text += " ET"
            let object = first + (number - 1) * 2
            objects[object] = "<</Type/Page/Parent 2 0 R/Resources<</Font<</F 3 0 R>>>>/Contents \(object + 1) 0 R>>"
            objects[object + 1] = "<</Length \(text.utf8.count)>>stream\n\(text)\nendstream"
        }
        var file = "%PDF-1.5\n"
        var table = "xref\n0 \(objects.count + 1)\n0000000000 65535 f \n"
        for (number, object) in objects.sorted(by: { $0.key < $1.key }) {
            table += String(format: "%010d 00000 n \n", file.utf8.count)
            file += "\(number) 0 obj\n\(object)\nendobj\n"
        }
        let start = file.utf8.count
        file += table + "trailer<</Root 1 0 R/Size \(objects.count + 1)>>\nstartxref\n\(start)\n%%EOF\n"
        let url = folder.appending(path: "in/\(UUID().uuidString).pdf")
        try Data(file.utf8).write(to: url)
        guard let password else { return url }
        let locked = url.deletingPathExtension().appendingPathExtension("locked.pdf")
        let options: [PDFDocumentWriteOption: Any] = [.userPasswordOption: password, .ownerPasswordOption: password]
        XCTAssertTrue(try XCTUnwrap(PDFDocument(url: url)).write(to: locked, withOptions: options))
        return locked
    }

    private func openBook(_ url: URL) async throws -> Book {
        let library = folder.appending(path: "library", directoryHint: .isDirectory)
        setenv("KASHKOL_LIBRARY", library.path, 1)
        await model.open(library, remember: false)
        let core = try XCTUnwrap(model.core, model.alert?.message ?? "")
        let id = try core.add(file: url.path).bookId
        await model.reload()
        return try XCTUnwrap(model.books.first { $0.id == id })
    }

    private func openForReading(_ book: Book) async throws -> (OpenBook, PDFPages) {
        let openBook = OpenBook(book.id, model: model)
        await openBook.open()
        let pages = try XCTUnwrap(openBook.pages as? PDFPages, "\(openBook.phase)")
        show(pages)
        return (openBook, pages)
    }

    private func show(_ pages: PDFPages) {
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 500, height: 450), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = pages.makeView()
        window.layoutIfNeeded()
        windows.append(window)
    }

    private func wait(_ what: String, _ done: () -> Bool) async throws {
        let end = Date.now.addingTimeInterval(10)
        while !done() {
            guard Date.now < end else { return XCTFail("\(what) did not happen. \(model.alert?.message ?? "")") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private func place(_ page: UInt32?, at time: Int64 = 0, text: String? = nil, progress: Double = 0) -> Place {
        Place(xpointer: text, page: page, progress: progress, domVersion: nil, updatedAt: time)
    }

    func testDebugBuildsOpenOnlyTheTestLibrary() async throws {
        let real = folder.appending(path: "real", directoryHint: .isDirectory)
        let other = folder.appending(path: "other", directoryHint: .isDirectory)
        UserDefaults.standard.set(real.path, forKey: "libraryPath")
        defer { UserDefaults.standard.removeObject(forKey: "libraryPath") }
        for allowed in [nil, "", other.path] {
            if let allowed { setenv("KASHKOL_LIBRARY", allowed, 1) } else { unsetenv("KASHKOL_LIBRARY") }
            for remember in [true, false] {
                model.alert = nil
                await model.open(real, remember: remember)
                XCTAssertNil(model.core)
                XCTAssertNotNil(model.alert)
            }
        }
        XCTAssertFalse(FileManager.default.fileExists(atPath: real.path), "nothing was even made there")
        XCTAssertNil(Preferences.libraryPath, "one that is remembered does not count")
        unsetenv("KASHKOL_LIBRARY")
        await model.openLast()
        XCTAssertNil(model.core)

        setenv("KASHKOL_LIBRARY", other.path, 1)
        await model.open(other)
        XCTAssertNotNil(model.core)
        XCTAssertEqual(UserDefaults.standard.string(forKey: "libraryPath"), real.path, "never written")
    }

    func testWhichPlaceWins() {
        func opening(_ mac: Place?, _ koreader: Place?) -> OpeningPlace { OpeningPlace(SavedPlaces(mac: mac, koreader: koreader)) }
        XCTAssertNil(opening(nil, nil).start)
        XCTAssertEqual(opening(nil, place(7, at: 5)).start?.page, 7)
        XCTAssertNil(opening(nil, place(7, at: 5)).offer, "it is there already")
        XCTAssertEqual(opening(place(3, at: 9), place(7, at: 5)).start?.page, 3)
        XCTAssertNil(opening(place(3, at: 9), place(7, at: 5)).offer, "the Mac is newer")
        XCTAssertEqual(opening(place(3, at: 5), place(7, at: 9)).start?.page, 3, "never jumps by itself")
        XCTAssertEqual(opening(place(3, at: 5), place(7, at: 9)).offer?.page, 7)
        XCTAssertNil(opening(place(7, at: 5), place(7, at: 9)).offer, "the same page")
        // Another font gives another percentage at the same place
        XCTAssertNil(opening(place(nil, at: 5, text: "/a", progress: 40), place(nil, at: 9, text: "/a", progress: 41)).offer)
        XCTAssertNotNil(opening(place(nil, at: 5, text: "/a", progress: 40), place(nil, at: 9, text: "/b", progress: 40)).offer)
    }

    func testSavingPlaces() async throws {
        let book = try await openBook(makePDF())
        let core = try XCTUnwrap(model.core)
        let file = try Data(contentsOf: URL(fileURLWithPath: book.files[0].path))
        var (openBook, pages) = try await openForReading(book)
        XCTAssertEqual(pages.page, 1)
        openBook.saveNow()
        _ = try await model.inOrder {}.value
        XCTAssertNil(try core.places(bookId: book.id, format: "pdf").mac, "only looked at")

        pages.go(toPage: 6)
        openBook.placeChanged()
        pages.nextPage()
        openBook.placeChanged()
        XCTAssertNil(try core.places(bookId: book.id, format: "pdf").mac, "waits a little")
        try await wait("saving") { (try? core.places(bookId: book.id, format: "pdf").mac?.page) == 7 }
        try await wait("the library") { model.books.first?.progress != nil }
        XCTAssertEqual(try XCTUnwrap(model.books[0].progress), 7.0 / 12 * 100, accuracy: 0.01)
        XCTAssertEqual(model.books[0].status, .reading)

        pages.go(toPage: 9)
        openBook.close()
        XCTAssertTrue(model.openBooks.isEmpty)
        try await wait("saving") { (try? core.places(bookId: book.id, format: "pdf").mac?.page) == 9 }

        (openBook, pages) = try await openForReading(book)
        XCTAssertEqual(pages.page, 9)
        XCTAssertNil(openBook.offer)
        pages.go(toPage: 12)
        XCTAssertTrue(pages.isAtEnd)
        XCTAssertEqual(pages.progress, 100)
        model.quit()
        XCTAssertEqual(try core.places(bookId: book.id, format: "pdf").mac?.page, 12)
        XCTAssertEqual(try core.book(id: book.id).status, .reading, "not finished by itself")
        openBook.markFinished()
        try await wait("finishing") { model.books[0].status == .finished }
        openBook.close()
        XCTAssertEqual(try Data(contentsOf: URL(fileURLWithPath: book.files[0].path)), file, "the book is never written")
    }

    func testHighlights() async throws {
        let book = try await openBook(makePDF())
        let file = try Data(contentsOf: URL(fileURLWithPath: book.files[0].path))
        let (openBook, pages) = try await openForReading(book)
        let page = try XCTUnwrap(pages.document.page(at: 2))
        let range = (page.string! as NSString).range(of: "brown")
        let end = (page.string! as NSString).range(of: "lazy")
        pages.view.pdf.setCurrentSelection(page.selection(for: NSUnionRange(range, end)), animate: false)
        openBook.addHighlight(color: "green", note: "ایک نوٹ")
        try await wait("adding") { openBook.highlights.count == 1 }
        let made = openBook.highlights[0]
        XCTAssertEqual(made.text, "brown fox jumps over the lazy")
        XCTAssertEqual(made.page, 3)
        XCTAssertEqual(made.chapter, "Beginning")
        XCTAssertEqual(PdfBox.list(made.rects).count, 2, "one box for each line")
        let marks = page.annotations.compactMap { $0 as? HighlightMark }
        XCTAssertEqual(marks.count, 2)
        XCTAssertTrue(marks[0].bounds.insetBy(dx: -1, dy: -1).contains(page.selection(for: range)!.bounds(for: page)))
        XCTAssertTrue(pages.clicked(CGPoint(x: marks[0].bounds.midX, y: marks[0].bounds.midY), on: page))
        XCTAssertEqual(pages.clickedHighlight?.id, made.id)
        try await wait("the library") { model.books[0].highlightCount == 1 }

        openBook.updateHighlight(made.id, color: "pink")
        try await wait("the colour") { openBook.highlights[0].color == "pink" }
        XCTAssertEqual(openBook.highlights[0].note, "ایک نوٹ")
        openBook.updateHighlight(made.id, note: "")
        try await wait("the note") { openBook.highlights[0].note == nil }
        openBook.deleteHighlight(made.id)
        try await wait("deleting") { openBook.highlights.isEmpty }
        XCTAssertTrue(page.annotations.allSatisfy { !($0 is HighlightMark) })
        openBook.close()
        XCTAssertEqual(try Data(contentsOf: URL(fileURLWithPath: book.files[0].path)), file, "the book is never written")
    }

    func testKoreaderHighlightWithoutBoxes() async throws {
        let book = try await openBook(makePDF())
        let core = try XCTUnwrap(model.core)
        _ = try core.addHighlight(bookId: book.id, highlight: NewHighlight(
            text: "quickbrown fox jumps over", note: nil, chapter: nil, page: 3, start: nil, end: nil, rects: "[]", color: "olive"
        ))
        let (openBook, pages) = try await openForReading(book)
        let page = try XCTUnwrap(pages.document.page(at: 2))
        try await wait("finding it") { page.annotations.contains { $0 is HighlightMark } }
        XCTAssertEqual(page.annotations.count { $0 is HighlightMark }, 2)
        openBook.close()
    }

    func testBoxesAsJSON() throws {
        let crop = CGRect(x: 10, y: 20, width: 400, height: 600)
        let rect = CGRect(x: 60, y: 520, width: 100, height: 12)
        let mine = PdfBox(rect, page: 4, crop: crop)
        XCTAssertEqual([mine.x, mine.y], [50, 500])
        let back = PdfBox.list(PdfBox.json([mine]))
        XCTAssertEqual(back, [mine])
        XCTAssertEqual(back[0].rect(crop: crop, rotation: 0), rect)
        // KOReader counts from the top left of the page as it is shown
        let koreader = PdfBox.list(#"[{"page":4,"x":50,"y":88,"w":100,"h":12}]"#)
        XCTAssertEqual(koreader[0].rect(crop: crop, rotation: 0), rect)
        XCTAssertEqual(PdfBox(page: 1, x: 5, y: 7, w: 30, h: 10).rect(crop: crop, rotation: 90), CGRect(x: 17, y: 25, width: 10, height: 30))
        XCTAssertEqual(PdfBox(page: 1, x: 5, y: 7, w: 30, h: 10).rect(crop: crop, rotation: 180), CGRect(x: 375, y: 27, width: 30, height: 10))
        XCTAssertEqual(PdfBox(page: 1, x: 5, y: 7, w: 30, h: 10).rect(crop: crop, rotation: 270), CGRect(x: 393, y: 585, width: 10, height: 30))
        for bad in [nil, "", "[]", "{}", #"[{"page":0,"x":1,"y":1,"w":1,"h":1}]"#, #"[{"page":1,"x":1,"y":1,"w":0,"h":1}]"#] {
            XCTAssertTrue(PdfBox.list(bad).isEmpty)
        }
    }

    func testClickingAndKeys() async throws {
        let book = try await openBook(makePDF())
        let core = try XCTUnwrap(model.core)
        _ = try core.update(id: book.id, update: DetailsChange(languages: ["ur"]))
        _ = try core.addHighlight(bookId: book.id, highlight: NewHighlight(
            text: "Quick brown", note: nil, chapter: nil, page: 3, start: nil, end: nil, rects: nil, color: "blue"
        ))
        let openBook = OpenBook(book.id, model: model)
        await openBook.open()
        let pages = try XCTUnwrap(openBook.pages as? PDFPages)
        XCTAssertTrue(pages.isRightToLeft)
        let window = NSWindow(contentViewController: NSHostingController(rootView: ReaderView(openBook: openBook, pages: pages).environment(model)))
        window.isReleasedWhenClosed = false
        window.setContentSize(CGSize(width: 700, height: 600))
        window.orderBack(nil)
        windows.append(window)
        try await wait("the first layout") { pages.view.isSettled }

        func press(_ code: UInt16, _ modifiers: NSEvent.ModifierFlags = [], _ text: String = "") throws {
            let event = try XCTUnwrap(NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: modifiers, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                context: nil, characters: text, charactersIgnoringModifiers: text, isARepeat: false, keyCode: code
            ))
            NSApp.postEvent(event, atStart: false)
        }
        try press(123)
        try await wait("left goes forward") { pages.page == 2 }
        try press(124)
        try await wait("right goes back") { pages.page == 1 }
        try press(119)
        try await wait("End") { pages.isAtEnd }
        try press(115)
        try await wait("Home") { pages.page == 1 }

        pages.go(toPage: 3)
        let page = try XCTUnwrap(pages.document.page(at: 2))
        try await wait("finding the highlight") { page.annotations.contains { $0 is HighlightMark } }
        try await Task.sleep(for: .milliseconds(400))
        func mouse(_ type: NSEvent.EventType, _ point: CGPoint) throws -> NSEvent {
            try XCTUnwrap(NSEvent.mouseEvent(
                with: type, location: pages.view.pdf.convert(pages.view.pdf.convert(point, from: page), to: nil), modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
            ))
        }
        let mark = try XCTUnwrap(page.annotations.first { $0 is HighlightMark }).bounds
        let middle = CGPoint(x: mark.midX, y: mark.midY)
        func send(_ events: [NSEvent]) throws {
            let frame = try XCTUnwrap(window.contentView?.superview)
            let target = try XCTUnwrap(frame.hitTest(frame.convert(events[0].locationInWindow, from: nil)))
            XCTAssertTrue(target.isDescendant(of: pages.view.pdf), "nothing lies over the page: \(target)")
            events.dropFirst().forEach { NSApp.postEvent($0, atStart: false) }
            target.mouseDown(with: events[0])
        }
        try send([try mouse(.leftMouseDown, middle), try mouse(.leftMouseUp, middle)])
        try await wait("clicking the highlight") { pages.clickedHighlight != nil }
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(pages.clickedHighlight?.id, openBook.highlights[0].id, "the menu stays")
        try press(53)
        try await wait("Escape") { pages.clickedHighlight == nil }

        let word = page.selection(for: (page.string! as NSString).range(of: "fox jumps"))!.bounds(for: page)
        try send([
            try mouse(.leftMouseDown, CGPoint(x: word.minX + 1, y: word.midY)), try mouse(.leftMouseDragged, CGPoint(x: word.midX, y: word.midY)),
            try mouse(.leftMouseDragged, CGPoint(x: word.maxX - 1, y: word.midY)), try mouse(.leftMouseUp, CGPoint(x: word.maxX - 1, y: word.midY)),
        ])
        try await wait("selecting") { pages.selection?.text == "fox jumps" }
        openBook.close()
    }

    func testContentsAndSearch() async throws {
        let book = try await openBook(makePDF())
        let (openBook, pages) = try await openForReading(book)
        XCTAssertEqual(pages.contents.map(\.title), ["Beginning", "Middle part", "Inside"])
        XCTAssertEqual(pages.contents.map(\.depth), [0, 0, 1])
        XCTAssertEqual(pages.contents.map(\.page), [1, 6, 8])
        pages.go(to: pages.contents[2])
        XCTAssertEqual(pages.page, 8)
        XCTAssertEqual(pages.chapter?.title, "Inside")

        func search(_ text: String) async -> [SearchHit] {
            var hits: [SearchHit] = []
            await pages.search(text) { hits += $0 }
            return hits
        }
        var hits = await search("page NUMBER")
        XCTAssertEqual(hits.map(\.page), Array(1...12))
        XCTAssertEqual(hits.map(\.id), Array(0..<12))
        XCTAssertEqual(hits[0].before, "This is ")
        hits = await search("jumps over the lazy cafe")
        XCTAssertEqual(hits.map(\.match), ["jumps over the lazy café"], "over a line break, without the accent")
        pages.go(to: hits[0])
        XCTAssertEqual(pages.page, 3)
        XCTAssertEqual(pages.view.pdf.highlightedSelections?.first?.string?.oneLine, "jumps over the lazy café")
        pages.clearSearch()
        XCTAssertNil(pages.view.pdf.highlightedSelections)
        hits = await search("nowhere")
        XCTAssertTrue(hits.isEmpty)
        openBook.close()
    }

    func testMovingInAllModes() async throws {
        let book = try await openBook(makePDF())
        let (openBook, pages) = try await openForReading(book)
        for (continuous, two) in [(true, false), (false, false), (true, true), (false, true)] {
            pages.appearance.continuous = continuous
            pages.appearance.twoPages = two
            for fit in [PageFit.width, .page] {
                pages.appearance.fit = fit
                let mode = "scrolling \(continuous), two \(two), \(fit)"
                pages.go(toPage: 5)
                XCTAssertTrue([4, 5].contains(pages.page), mode)
                let before = pages.page
                pages.nextPage()
                XCTAssertGreaterThan(pages.page, before, mode)
                pages.previousPage()
                XCTAssertEqual(pages.page, before, mode)
                pages.go(toPage: 1)
                var steps = 0
                while !pages.isAtEnd, steps < 100 {
                    pages.nextScreen()
                    steps += 1
                }
                XCTAssertTrue(pages.isAtEnd, "Space reaches the end, \(mode)")
                XCTAssertEqual(pages.progress, 100, mode)
                while pages.page > 1, steps < 200 {
                    pages.previousScreen()
                    steps += 1
                }
                XCTAssertEqual(pages.page, 1, mode)
            }
        }
        pages.changeSize(by: 1)
        XCTAssertEqual(pages.appearance.fit, .zoom)
        XCTAssertEqual(pages.view.pdf.scaleFactor, pages.appearance.zoom, accuracy: 0.001)
        pages.go(toPage: 99)
        XCTAssertEqual(pages.page, 12)
        pages.appearance = ReaderAppearance()
        pages.go(toPage: 6)
        windows[0].setContentSize(CGSize(width: 800, height: 700))
        windows[0].layoutIfNeeded()
        XCTAssertEqual(pages.page, 6)
        openBook.close()
    }

    func testLockedPDF() async throws {
        let book = try await openBook(makePDF(password: "secret"))
        let openBook = OpenBook(book.id, model: model)
        await openBook.open()
        guard case .locked(false) = openBook.phase else { return XCTFail("\(openBook.phase)") }
        await openBook.open(password: "wrong")
        guard case .locked(true) = openBook.phase else { return XCTFail("\(openBook.phase)") }
        await openBook.open(password: "secret")
        let pages = try XCTUnwrap(openBook.pages as? PDFPages)
        var hits = 0
        await pages.search("fox") { hits += $0.count }
        XCTAssertEqual(hits, 1, "the search has the password too")
        openBook.close()
    }

    func testDamagedAndMissingFiles() async throws {
        let book = try await openBook(makePDF())
        try Data("nothing".utf8).write(to: URL(fileURLWithPath: book.files[0].path))
        let openBook = OpenBook(book.id, model: model)
        await openBook.open()
        guard case .failed = openBook.phase else { return XCTFail("\(openBook.phase)") }
        openBook.close()
        let gone = OpenBook(999, model: model)
        await gone.open()
        guard case .failed = gone.phase else { return XCTFail("\(gone.phase)") }
    }

    /// Saves pictures of the window in the folder READER_PICTURES, with the books of the library READER_LIBRARY.
    /// The window server takes them, as only it knows the paper colours.
    func testLooks() async throws {
        let environment = ProcessInfo.processInfo.environment
        guard let pictures = environment["READER_PICTURES"], let library = environment["READER_LIBRARY"] else { throw XCTSkip("READER_PICTURES is not set") }
        setenv("KASHKOL_LIBRARY", library, 1)
        await model.open(URL(fileURLWithPath: library), remember: false)

        func snap(_ name: String, _ window: NSWindow) async throws {
            let picture = URL(fileURLWithPath: pictures).appending(path: "\(name).png")
            try Data().write(to: URL(fileURLWithPath: pictures).appending(path: "\(window.windowNumber).\(name)"))
            try await wait("the picture") { FileManager.default.fileExists(atPath: picture.path) }
        }
        func look(_ name: String, book: Int64, panel: ReaderPanel? = nil, paper: PaperChoice = .light, _ change: (PDFPages) async throws -> Void = { _ in }) async throws {
            let openBook = OpenBook(book, model: model)
            let start = Date.now
            await openBook.open()
            print("OPENED", name, Date.now.timeIntervalSince(start))
            let pages = try XCTUnwrap(openBook.pages as? PDFPages, "\(openBook.phase)")
            pages.appearance = ReaderAppearance()
            pages.appearance.paper = paper
            pages.paperColor = paper.color
            let host = NSHostingController(rootView: ReaderView(openBook: openBook, pages: pages, panel: panel).environment(model))
            let window = NSWindow(contentViewController: host)
            window.isReleasedWhenClosed = false
            window.setContentSize(CGSize(width: panel == nil ? 700 : 1000, height: 800))
            window.orderBack(nil)
            windows.append(window)
            try await Task.sleep(for: .seconds(1))
            try await change(pages)
            try await Task.sleep(for: .seconds(1.5))
            try await snap(name, window)
            window.orderOut(nil)
            openBook.close()
        }
        func select(_ text: String, _ pages: PDFPages) throws {
            let page = try XCTUnwrap(pages.view.pdf.currentPage)
            let range = try XCTUnwrap(FoldedText(page.string ?? "").ranges(of: FoldedText(text)).first)
            pages.view.pdf.setCurrentSelection(page.selection(for: range), animate: false)
        }
        try await look("highlights", book: 1, panel: .highlights)
        try await look("highlights-dark", book: 1, panel: .highlights, paper: .dark)
        try await look("selection-sepia", book: 1, paper: .sepia) { try select("One of the important lessons of this hadith", $0) }
        try await look("selection-dark", book: 1, paper: .dark) { try select("One of the important lessons of this hadith", $0) }
        try await look("found", book: 1, panel: .search, paper: .dark) { pages in
            var hits: [SearchHit] = []
            await pages.search("obstacle on our way") { hits += $0 }
            pages.go(to: try XCTUnwrap(hits.first))
            @MainActor func field(_ view: NSView) -> NSTextField? {
                if let field = view as? NSTextField, field.isEditable { return field }
                return view.subviews.compactMap { field($0) }.first
            }
            let window = try XCTUnwrap(windows.last)
            window.makeFirstResponder(try XCTUnwrap(field(try XCTUnwrap(window.contentView?.superview))))
            try XCTUnwrap(window.firstResponder as? NSTextView).insertText("way to allah", replacementRange: NSRange(location: NSNotFound, length: 0))
        }
        try await look("note", book: 1, panel: .highlights) { pages in
            let page = try XCTUnwrap(pages.document.page(at: 60))
            let mark = try XCTUnwrap(page.annotations.first { $0 is HighlightMark })
            XCTAssertTrue(pages.clicked(CGPoint(x: mark.bounds.midX, y: mark.bounds.midY), on: page))
        }
        try await look("note-dark", book: 1, paper: .dark) { pages in
            let page = try XCTUnwrap(pages.document.page(at: 60))
            let mark = try XCTUnwrap(page.annotations.first { $0 is HighlightMark })
            XCTAssertTrue(pages.clicked(CGPoint(x: mark.bounds.midX, y: mark.bounds.midY), on: page))
            let form = NSWindow(contentViewController: NSHostingController(rootView: AppearanceView(pages: pages)))
            form.isReleasedWhenClosed = false
            form.orderBack(nil)
            windows.append(form)
            try await Task.sleep(for: .milliseconds(500))
            try await snap("appearance", form)
            form.orderOut(nil)
        }
        try await look("contents", book: 3, panel: .contents)
        try await look("scan-two", book: 5, paper: .sepia) {
            $0.appearance.fit = .page
            $0.appearance.twoPages = true
            $0.appearance.continuous = false
            $0.go(toPage: 60)
        }
        try await look("last", book: 6) { $0.go(toPage: 419) }
        try await look("crop", book: 2) { pages in
            pages.go(toPage: 61)
            try select("sowing", pages)
            let new = try XCTUnwrap(pages.newHighlight(color: "pink", note: nil))
            pages.clearSelection()
            pages.highlights = [Highlight(id: 1, fromKoreader: false, fromKashkol: false, text: new.text, note: nil, chapter: nil, page: 61, created: nil, start: nil, end: nil, rects: new.rects, color: "pink")]
        }
    }

    func testSpeed() async throws {
        guard let library = ProcessInfo.processInfo.environment["READER_LIBRARY"] else { throw XCTSkip("READER_LIBRARY is not set") }
        setenv("KASHKOL_LIBRARY", library, 1)
        await model.open(URL(fileURLWithPath: library), remember: false)
        for paper in [PaperColor.light, .dark] {
            for id: Int64 in [4, 5] {
                let start = Date.now
                let (openBook, pages) = try await openForReading(try XCTUnwrap(model.books.first { $0.id == id }))
                windows.last?.setContentSize(CGSize(width: 1000, height: 900))
                windows.last?.orderBack(nil)
                pages.paperColor = paper
                print("SPEED flipped", pages.view.pdf.documentView!.isFlipped, pages.view.scroll!.contentView.bounds, pages.view.pdf.documentView!.frame, pages.view.pdf.scaleFactor)
                print("SPEED open", id, Date.now.timeIntervalSince(start))
                var slowest = 0.0, total = 0.0
                let clip = try XCTUnwrap(pages.view.scroll?.contentView)
                for _ in 0..<400 {
                    let before = Date.now
                    clip.scroll(to: CGPoint(x: clip.bounds.minX, y: clip.bounds.minY + (pages.view.pdf.documentView!.isFlipped ? 60 : -60)))
                    windows.last?.displayIfNeeded()
                    CATransaction.flush()
                    let took = Date.now.timeIntervalSince(before)
                    slowest = max(slowest, took)
                    total += took
                    try await Task.sleep(for: .milliseconds(8))
                }
                print("SPEED scroll", id, paper, "mean ms", total / 400 * 1000, "slowest ms", slowest * 1000, "page", pages.page, clip.bounds.minY, clip === pages.view.scroll?.contentView, pages.view.pdf.currentPage.map { pages.document.index(for: $0) } as Any)
                let jump = Date.now
                pages.go(toPage: 800)
                windows.last?.displayIfNeeded()
                print("SPEED jump", Date.now.timeIntervalSince(jump), "page", pages.page)
                openBook.close()
            }
        }
    }

    func testKeys() {
        func key(_ code: UInt16, _ modifiers: NSEvent.ModifierFlags = [], rtl: Bool = false, scrolls: Bool = false, _ text: String = "") -> ReaderKey? {
            ReaderKey(code: code, modifiers: modifiers.union([.numericPad, .function]), characters: text, isRightToLeft: rtl, scrolls: scrolls)
        }
        XCTAssertEqual(key(123), .previousPage)
        XCTAssertEqual(key(124), .nextPage)
        XCTAssertEqual(key(123, rtl: true), .nextPage, "the left arrow goes forward in Urdu")
        XCTAssertEqual(key(124, rtl: true), .previousPage)
        XCTAssertEqual(key(125, rtl: true), .nextPage)
        XCTAssertNil(key(125, scrolls: true))
        XCTAssertEqual(key(49), .nextScreen)
        XCTAssertEqual(key(49, .shift), .previousScreen)
        XCTAssertEqual(key(115), .first)
        XCTAssertEqual(key(119), .last)
        XCTAssertEqual(key(8, .command, "c"), .copy)
        XCTAssertNil(key(124, .command))
        XCTAssertNil(key(124, .shift), "makes the selection longer")
    }

    func testDirections() {
        let document = PDFDocument()
        func isRTL(_ languages: [String], _ title: String = "") -> Bool { PDFPages.isRightToLeft(document, languages: languages, title: title) }
        XCTAssertTrue(isRTL(["ur"]))
        XCTAssertTrue(isRTL(["urd"]))
        XCTAssertTrue(isRTL([], "سفر در سفر"))
        XCTAssertFalse(isRTL(["bn"], "রবীন্দ্র রচনাবলী"))
        XCTAssertFalse(isRTL(["eng"], "سفر"))
        XCTAssertTrue("12. سفر".isRightToLeft)
        XCTAssertFalse("রবীন্দ্র سفر".isRightToLeft)
        XCTAssertEqual(ReadingLine.page(at: 25, width: 100, count: 200, isRightToLeft: false), 50)
        XCTAssertEqual(ReadingLine.page(at: 25, width: 100, count: 200, isRightToLeft: true), 150)
        XCTAssertEqual(ReadingLine.page(at: -5, width: 100, count: 200, isRightToLeft: false), 1)
    }

    func testFoldedText() {
        func find(_ needle: String, in text: String) -> String? {
            FoldedText(text).ranges(of: FoldedText(needle)).first.map { (text as NSString).substring(with: $0) }
        }
        XCTAssertEqual(find("آب گم", in: "کتاب آبِ گم ہے"), "آبِ گم")
        XCTAssertEqual(find("کتاب", in: "ﮐﺘﺎﺏ"), "ﮐﺘﺎﺏ", "forms of letters that PDFs use")
        XCTAssertEqual(find("কি", in: "কু কি"), "কি", "vowel signs count in Bengali")
        XCTAssertEqual(find("office", in: "the oﬃce"), "oﬃce")
        XCTAssertNil(find("", in: "text"))
        XCTAssertEqual(find("dont", in: "I don’t know"), "don’t")
        XCTAssertEqual(find("مدرسہ", in: "ایک مدرسة"), "مدرسة")
        XCTAssertEqual(find("e mail", in: "an e-mail"), "e-mail")
        let marked = "the end. 😀 Then"
        let range = FoldedText(marked, exact: true).ranges(of: FoldedText("end.\nThen", exact: true))
        XCTAssertEqual(range, [])
        XCTAssertEqual(FoldedText(marked, exact: true).ranges(of: FoldedText("the\nend.", exact: true)), [NSRange(location: 0, length: 8)])
    }

    func testAppearanceIsRemembered() {
        var appearance = ReaderAppearance()
        appearance.paper = .sepia
        appearance.zoom = 1.5
        Preferences.readerAppearance = appearance
        XCTAssertEqual(Preferences.readerAppearance, appearance)
        UserDefaults.standard.set(["paper": "dark"], forKey: "readerAppearance")
        XCTAssertEqual(Preferences.readerAppearance.paper, .dark, "settings from an older version")
        XCTAssertEqual(Preferences.readerAppearance.fontSize, ReaderAppearance().fontSize)
    }

    func testMenuStaysInTheWindow() {
        let menu = CGSize(width: 200, height: 40)
        let space = CGSize(width: 500, height: 400)
        XCTAssertEqual(ReaderMenu.offset(menu: menu, around: CGRect(x: 200, y: 200, width: 100, height: 20), in: space), CGSize(width: 150, height: 152))
        XCTAssertEqual(ReaderMenu.offset(menu: menu, around: CGRect(x: 0, y: 10, width: 20, height: 20), in: space), CGSize(width: 6, height: 38))
        XCTAssertEqual(ReaderMenu.offset(menu: menu, around: CGRect(x: 400, y: 0, width: 100, height: 400), in: space), CGSize(width: 294, height: 354))
    }
}
