import SwiftUI
import XCTest
@testable import Kashkol

/// The sentences that rise out of their books. With PICTURES set to a folder, and BOOKS to one
/// with a few books, also saves what they look like on the way.
@MainActor
final class WordsRiseTests: XCTestCase {
    private var folder: URL!
    private var model: AppModel!
    private let environment = ProcessInfo.processInfo.environment

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appending(path: "kashkol-rise-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder.appending(path: "library"), withIntermediateDirectories: true)
        UserDefaults.standard.removeObject(forKey: "indexing")
        model = AppModel()
        setenv("KASHKOL_LIBRARY", folder.appending(path: "library").path, 1)
        await model.open(folder.appending(path: "library"), remember: false)
        XCTAssertNil(model.alert?.message)
    }

    override func tearDown() async throws {
        model.quit()
        try FileManager.default.removeItem(at: folder)
    }

    private func wait(_ what: String, seconds: Double = 90, _ done: () -> Bool) async throws {
        let end = Date.now.addingTimeInterval(seconds)
        while !done() {
            guard Date.now < end else { return XCTFail("\(what) did not happen. \(model.alert?.message ?? "")") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private func add(_ files: [URL]) async throws {
        model.add(files)
        try await wait("adding") { model.task == nil }
        model.report = nil
        let core = try XCTUnwrap(model.core)
        try await wait("indexing") { model.indexer.progress == nil && (try? core.booksToIndex().isEmpty) == true }
    }

    private func search(_ text: String) async throws {
        model.searchScope = .inside
        model.query = text
        try await wait("searching for \(text)") { model.inside.answered == text }
    }

    private func text(_ name: String, _ lines: [String]) throws -> URL {
        let url = folder.appending(path: "\(name) - Someone.fb2")
        try Data("""
        <?xml version="1.0" encoding="utf-8"?><FictionBook xmlns="http://www.gribuser.ru/xml/fictionbook/2.0"><description><title-info><book-title>\(name)</book-title></title-info></description><body>\(lines.map { "<section><p>\($0)</p>" + String(repeating: "<p>The road went on and on between the hills.</p>", count: 100) + "</section>" }.joined())</body></FictionBook>
        """.utf8).write(to: url)
        return url
    }

    func testEverySentenceIsInPlaceInTime() {
        for order in 0..<30 {
            XCTAssertEqual(Rise(progress: 1, order: order), Rise(progress: 1, order: 0))
            XCTAssertEqual(Rise(progress: 1, order: order).offset, .zero)
            XCTAssertEqual(Rise(progress: 1, order: order).rest, 1)
        }
        // The matched word is inked before the rest
        let early = Rise(progress: 0.25, order: 0)
        XCTAssertGreaterThan(early.word, early.rest)
        XCTAssertGreaterThan(early.offset.height, 0)
        // One after the other, and those further down do not move at all
        XCTAssertGreaterThan(Rise(progress: 0.4, order: 0).rest, Rise(progress: 0.4, order: 3).rest)
        XCTAssertEqual(Rise(progress: 0, order: Rise.shown).rest, 1)
        XCTAssertLessThanOrEqual(Rise.duration, 0.35)
    }

    func testOnlyANewAnswerToTypingArrives() async throws {
        try await add([
            text("One", ["The lighthouse keeper slept.", "A light in the window.", "Light rain fell.", "A lighter load.", "Light again."]),
            text("Two", ["No lamp was lit but the lighthouse light."]),
        ])
        var number: Int { model.inside.arrival.number }
        try await search("ligh")
        XCTAssertEqual(number, 1)
        // The words grow and the same books stay
        try await search("light")
        XCTAssertEqual(model.inside.results.count, 2)
        XCTAssertEqual(number, 1)
        // The index has changed
        model.searchInside(after: .zero)
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(number, 1)
        model.inside.showAll(try XCTUnwrap(model.inside.results.first { $0.count > 3 }).id, core: model.core!)
        try await wait("all") { model.inside.results.contains { $0.hits.count > 3 } }
        XCTAssertEqual(number, 1)
        // Away and back
        model.searchScope = .library
        try await search("light")
        XCTAssertEqual(number, 1)
        // Fewer books is a new answer
        try await search("lighter")
        XCTAssertEqual(number, 2)
        try await search("rain")
        XCTAssertEqual(number, 3)
        // Nothing to rise
        try await search("rainbow")
        XCTAssertEqual(number, 3)
        // Emptied and typed again
        model.query = ""
        try await search("rain")
        XCTAssertEqual(number, 4)
        // The index changes during the pause after typing
        model.query = "lighthouse"
        model.searchInside(after: .zero)
        XCTAssertEqual(model.inside.answered, "rain", "not before the pause is over")
        try await search("lighthouse")
        XCTAssertEqual(number, 5)
    }

    func testPictures() async throws {
        guard let pictures = environment["PICTURES"], let books = environment["BOOKS"] else { throw XCTSkip("no PICTURES and BOOKS") }
        let demo = URL(fileURLWithPath: books)
        try await add(["ghalib.epub", "arthur-conan-doyle_the-hound-of-the-baskervilles.epub", "jerome-k-jerome_three-men-in-a-boat.epub"].map { demo.appending(path: $0) })
        let covers = demo.deletingLastPathComponent().appending(path: "covers")
        for book in model.books {
            let file = book.files[0].name
            let name = file.contains("غالب") ? "ghalib" : file.contains("Hound") ? "arthur-conan-doyle_the-hound-of-the-baskervilles" : "jerome-k-jerome_three-men-in-a-boat"
            model.setCover(book.id, try Data(contentsOf: covers.appending(path: "\(name).jpg")))
        }
        try await wait("covers") { model.books.allSatisfy { $0.cover != nil } }
        for (language, words) in [("english", "night"), ("urdu", "دل")] {
            try await search(words)
            XCTAssertFalse(model.inside.results.isEmpty, words)
            for dark in [false, true] {
                for quarter in 0...4 {
                    let host = NSHostingView(rootView: InsideView().environment(model).environment(\.riseProgress, Double(quarter) / 4)
                        .frame(width: 640, height: 520).background(Color(nsColor: .windowBackgroundColor)))
                    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 640, height: 520), styleMask: [.titled], backing: .buffered, defer: false)
                    window.isReleasedWhenClosed = false
                    window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
                    window.contentView = host
                    window.orderBack(nil)
                    try await Task.sleep(for: .milliseconds(600))
                    let bitmap = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
                    host.cacheDisplay(in: host.bounds, to: bitmap)
                    try bitmap.representation(using: .png, properties: [:])?.write(
                        to: URL(fileURLWithPath: pictures).appending(path: "rise-\(language)-\(dark ? "dark" : "light")-\(quarter).png"))
                    window.close()
                }
            }
        }
    }
}
