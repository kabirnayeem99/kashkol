import SwiftUI
import XCTest
@testable import Kashkol

/// Does what the buttons do, on a library made for the test. With PICTURES set
/// to a folder, also saves what the views look like there.
/// SAMPLES is a folder of EPUBs and PDFs, KOREADER_CALIBRE_PLUGIN as for the Rust tests.
@MainActor
final class AppTests: XCTestCase {
    private var folder: URL!
    private var model: AppModel!
    private let environment = ProcessInfo.processInfo.environment

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appending(path: "kashkol-app-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        model = AppModel()
        let samples = try XCTUnwrap(environment["SAMPLES"], "set TEST_RUNNER_SAMPLES")
        // Debug builds open nothing else
        setenv("KASHKOL_LIBRARY", folder.path, 1)
        await model.open(folder, remember: false)
        XCTAssertNil(model.alert?.message)
        model.add([URL(fileURLWithPath: samples)])
        try await finishTask()
    }

    override func tearDown() async throws {
        model.quit()
        try FileManager.default.removeItem(at: folder)
    }

    private func wait(_ what: String, seconds: Double = 20, _ done: () -> Bool) async throws {
        let end = Date.now.addingTimeInterval(seconds)
        while !done() {
            guard Date.now < end else { return XCTFail("\(what) did not happen. \(model.alert?.message ?? "") \(model.connection?.error ?? "")") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private func finishTask() async throws { try await wait("the end of \(model.task?.title ?? "")") { model.task == nil } }

    private func picture<V: View>(_ name: String, _ view: V, width: CGFloat, height: CGFloat) async throws {
        guard let folder = environment["PICTURES"] else { return }
        let host = NSHostingView(rootView: view.environment(model).frame(width: width, height: height).background(Color(nsColor: .windowBackgroundColor)))
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: height), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        window.orderBack(nil)
        try await Task.sleep(for: .milliseconds(500))
        let bitmap = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: bitmap)
        try bitmap.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: folder).appending(path: "\(name).png"))
        window.close()
    }

    private func book(_ title: String) throws -> Book { try XCTUnwrap(model.books.first { $0.title == title }, title) }

    func testBrowseEditAndDelete() async throws {
        XCTAssertEqual(model.books.count, 9)
        let pdf = try XCTUnwrap(model.books.first { $0.has("pdf") })
        XCTAssertNotNil(pdf.cover, "the first page is the cover")
        XCTAssertEqual(Set(try FileManager.default.contentsOfDirectory(atPath: folder.path)).count, 10, "nine files and .library")

        model.query = "غالب"
        try await wait("search") { model.books.count == 1 }
        model.query = ""
        try await wait("search") { model.books.count == 9 }
        model.filter = .author("Ada Finch")
        XCTAssertEqual(model.visibleBooks.map(\.title), ["The Lantern Road", "The River Road"])

        let ids = model.visibleBooks.map(\.id)
        model.selection = Set(ids)
        var saved = await model.update(ids) { DetailsChange(tags: $0.tags + ["Travel"], ratingHalfStars: 9) }
        XCTAssertTrue(saved)
        XCTAssertEqual(try book("The River Road").tags, ["Fiction", "Travel"])
        XCTAssertEqual(try book("The River Road").ratingHalfStars, 9)
        saved = await model.update([ids[0]]) { _ in DetailsChange(title: "نیا نام") }
        XCTAssertTrue(saved)
        XCTAssertEqual(try book("نیا نام").files[0].name, "نیا نام - Ada Finch.epub")

        model.setStatus([ids[1]], .finished)
        try await wait("status") { model.books.contains { $0.status == .finished } }
        try await picture("details", DetailsView(), width: 320, height: 760)
        model.selection = [ids[1]]
        try await picture("details-one", DetailsView(), width: 320, height: 760)
        saved = await model.update([ids[1]]) { _ in
            DetailsChange(
                tags: ["Horror & Supernatural", "Fantasy", "Thriller", "Fiction", "Travel"], ratingHalfStars: 7, publisher: "Pocket Star", pubdate: "2006-01-01",
                identifiers: ["amazon": "1416524517", "ff": "k/stephen-king/cell", "goodreads": "10567", "isbn": "9781416524519", "mobi-asin": "B000FCKNYG", "uuid": "a4f029a6-4756-4908-9bea-9d20bfd03401"]
            )
        }
        XCTAssertTrue(saved)
        for width in [260, 320] { try await picture("details-facts-\(width)", DetailsView(), width: CGFloat(width), height: 1150) }
        XCTAssertEqual(["2006-01-01", "1999", "x"].map(BookFacts.readable), ["2006", "1999", "x"])
        XCTAssertTrue(BookFacts.readable("2006-03-09").contains("2006") && BookFacts.readable("2006-03-09") != "2006-03-09")
        XCTAssertEqual(Identifier(kind: "goodreads", value: "10567").url?.absoluteString, "https://www.goodreads.com/book/show/10567")
        XCTAssertNil(Identifier(kind: "uuid", value: "a").url)
        saved = await model.update([ids[1]]) { _ in DetailsChange(tags: ["Fiction", "Travel"], ratingHalfStars: 9) }
        try await picture("edit", EditView(books: [try book("The River Road")]), width: 540, height: 680)
        try await picture("edit-many", EditView(books: model.visibleBooks), width: 540, height: 480)
        try await picture("welcome", WelcomeView(), width: 800, height: 500)
        try await picture("settings", SettingsView(), width: 560, height: 620)
        model.filter = .all
        try await picture("table", BookTable(books: model.visibleBooks), width: 1000, height: 400)

        model.delete([ids[0]])
        try await wait("delete") { model.books.count == 8 }

        let source = URL(fileURLWithPath: environment["SAMPLES"]!).appending(path: "book2.epub")
        try FileManager.default.copyItem(at: source, to: folder.appending(path: "dropped.epub"))
        try await wait("folder watching") { model.books.count == 9 }
    }

    func testTools() async throws {
        let before = try Data(contentsOf: URL(fileURLWithPath: book("Notes on Tea").files[0].path))
        let all = Preferences.cleanUpActionList.map(\.key)
        model.run("Clean up", [try book("Notes on Tea")], title: \.title) { core, book in
            .init(lines: try core.cleanUpEpub(bookId: book.id, enabled: all).changes)
        }
        try await finishTask()
        XCTAssertFalse(try XCTUnwrap(model.report).items[0].lines.isEmpty)
        XCTAssertTrue(try book("Notes on Tea").hasOriginals)
        XCTAssertNotEqual(try Data(contentsOf: URL(fileURLWithPath: book("Notes on Tea").files[0].path)), before)
        try await picture("report", ReportView(report: model.report!), width: 560, height: 400)
        model.restoreOriginals([try book("Notes on Tea")])
        try await finishTask()
        XCTAssertFalse(try book("Notes on Tea").hasOriginals)
        XCTAssertEqual(try Data(contentsOf: URL(fileURLWithPath: book("Notes on Tea").files[0].path)), before)

        model.countPages(model.books)
        try await finishTask()
        XCTAssertTrue(model.books.allSatisfy { ($0.pages ?? 0) > 0 })
        model.checkQuality(model.books)
        try await finishTask()
        XCTAssertEqual(model.report?.items.count, 9)
        XCTAssertFalse(try XCTUnwrap(model.report).summary.contains("failed"))
        model.insertPdfCover(model.books)
        try await finishTask()
        XCTAssertEqual(model.report?.summary, "1 of 1 done")

        let id = try book("Salt and Paper").id
        model.run("Resize", [id], title: { _ in "" }) { core, id in
            .init(lines: [try core.resizeCover(bookId: id, width: 450, height: 680, keepAspectRatio: true, onlyShrink: false) ? "yes" : "no"])
        }
        try await finishTask()
        XCTAssertEqual(model.report?.items[0].lines, ["yes"])
        try await picture("clean-up", CleanUpView(books: model.books), width: 520, height: 640)
        try await picture("k2pdfopt", K2View(books: model.books), width: 520, height: 560)
        try await picture("cover", ResizeCoverView(books: model.books), width: 520, height: 330)
    }

    func testAgentSuggestions() async throws {
        let agent = Process()
        agent.executableURL = Bundle.main.bundleURL.appending(path: "Contents/MacOS/kashkol-mcp")
        agent.arguments = [folder.path]
        let (input, output) = (Pipe(), Pipe())
        (agent.standardInput, agent.standardOutput) = (input, output)
        try agent.run()
        let id = try book("Notes on Tea").id
        let messages = [
            #"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
            #"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            #"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        ]
        input.fileHandleForWriting.write(Data((messages.joined(separator: "\n") + "\n").utf8))
        let change: [String: Any] = ["book_id": id, "reason": "The tags were too broad", "changes": ["tags": ["Tea", "Essays"], "publisher": "Test Press"]]
        let call: [String: Any] = ["jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": ["name": "suggest_changes", "arguments": change]]
        input.fileHandleForWriting.write(try JSONSerialization.data(withJSONObject: call) + Data("\n".utf8))
        try input.fileHandleForWriting.close()
        let answer = String(decoding: try output.fileHandleForReading.readToEnd() ?? Data(), as: UTF8.self)
        agent.waitUntilExit()

        await model.reloadSuggestions()
        XCTAssertEqual(model.suggestions.count, 1, answer)
        XCTAssertEqual(try book("Notes on Tea").tags, ["Essays"], "nothing changes before the user agrees")
        try await picture("suggestions", SuggestionsView(), width: 700, height: 300)
        model.decide(model.suggestions.map(\.id), accept: true)
        try await wait("accepting") { model.suggestions.isEmpty }
        XCTAssertEqual(try book("Notes on Tea").publisher, "Test Press")
        XCTAssertEqual(Set(try book("Notes on Tea").tags), ["Tea", "Essays"])
    }

    func testEreader() async throws {
        guard let plugin = environment["KOREADER_CALIBRE_PLUGIN"] else { throw XCTSkip("KOREADER_CALIBRE_PLUGIN is not set") }
        let defaults = UserDefaults.standard
        let old = (defaults.string(forKey: "devicePort"), defaults.bool(forKey: "wirelessOn"))
        defaults.set("19090", forKey: "devicePort")
        defer {
            defaults.set(old.0, forKey: "devicePort")
            defaults.set(old.1, forKey: "wirelessOn")
        }
        try await picture("device-off", EReaderConnectionView(), width: 700, height: 360)
        await model.startWireless()
        try await wait("waiting") { model.connection?.phase == .waiting }
        try await picture("device-waiting", EReaderConnectionView(), width: 700, height: 360)

        let inbox = folder.appending(path: ".library/test-inbox")
        try FileManager.default.createDirectory(at: inbox, withIntermediateDirectories: true)
        let koreader = Process()
        koreader.executableURL = URL(fileURLWithPath: "/opt/homebrew/bin/luajit")
        koreader.arguments = [environment["KOREADER_LUA"]!, plugin, inbox.path, "19090", ""]
        try koreader.run()
        defer { koreader.terminate() }
        try await wait("connecting") { model.ereaderIsReady }
        let ids = [try book("The River Road").id, try book("آبِ گم").id]
        model.send(ids)
        try await wait("sending") { model.ereaderIsReady && model.connection?.books.count == 2 }

        // What KOReader writes when a book was read
        let path = try XCTUnwrap(model.connection?.books.first { $0.bookId == ids[1] }).path
        let sidecar = inbox.appending(path: (path as NSString).deletingPathExtension + ".sdr")
        try FileManager.default.createDirectory(at: sidecar, withIntermediateDirectories: true)
        let lua = #"return { ["percent_finished"] = 0.42, ["summary"] = { ["status"] = "reading", ["rating"] = 4 }, ["annotations"] = { [1] = { ["text"] = "ایک جملہ", ["note"] = "اچھا", ["page"] = "/body/p[1]", ["pos0"] = "/body/p[1]", ["pos1"] = "/body/p[2]", ["drawer"] = "lighten", ["pageno"] = 3, ["chapter"] = "One", ["datetime"] = "2026-12-01 10:00:00" } } }"#
        try lua.write(to: sidecar.appending(path: "metadata.epub.lua"), atomically: true, encoding: .utf8)
        model.ereaderCommand { try $0.readProgress() }
        try await wait("syncing") { model.books.contains { $0.progress != nil } }
        let read = try book("آبِ گم")
        XCTAssertEqual(try XCTUnwrap(read.progress), 42, accuracy: 0.01)
        XCTAssertEqual(read.status, .reading)
        XCTAssertEqual(read.highlightCount, 1)
        try await wait("idle") { model.ereaderIsReady }
        try await picture("device", EReaderConnectionView(), width: 800, height: 360)
        try await picture("highlights", HighlightsView(id: read.id), width: 580, height: 560)
        try await picture("grid", BookGrid(books: model.visibleBooks), width: 760, height: 560)

        model.ereaderCommand { try $0.removeFromEreader(paths: [path]) }
        try await wait("removing") { model.connection?.books.count == 1 && model.ereaderIsReady }
        XCTAssertEqual(model.books.count, 9, "the library keeps it")
        model.ereaderCommand { try $0.ejectEreader() }
        try await wait("disconnecting") { !model.ereaderIsPresent }
    }

    /// The rest of it is tested in Rust, against the SSHKey server that KOReader has
    func testSSH() async throws {
        let defaults = UserDefaults.standard
        let keys = ["sshHost", "sshPort", "sshUser", "sshKey", "sshFolder", "sshOn", "wirelessOn"]
        let old = keys.map { defaults.object(forKey: $0) }
        keys.forEach(defaults.removeObject)
        try? FileManager.default.removeItem(at: SSHKey.folder)
        defer {
            for (key, value) in zip(keys, old) { defaults.set(value, forKey: key) }
            try? FileManager.default.removeItem(at: SSHKey.folder)
        }
        XCTAssertFalse(SSHKey.isSetUp)
        await model.startSSH()
        XCTAssertNil(model.connection)
        defaults.set(" 127.0.0.1 ", forKey: "sshHost")
        defaults.set("1", forKey: "sshPort")
        XCTAssertEqual(SSHKey.settings.host, "127.0.0.1")
        XCTAssertEqual(SSHKey.settings.user, "root")
        try await picture("ssh-off", EReaderConnectionView(), width: 700, height: 360)
        await model.startSSH()
        XCTAssertTrue(Preferences.sshOn && !Preferences.wirelessOn)
        try await wait("failing") { model.connection?.error != nil }
        XCTAssertTrue(try XCTUnwrap(model.connection).overSsh)
        XCTAssertFalse(model.ereaderIsPresent)
        try await picture("ssh-failed", EReaderConnectionView(), width: 700, height: 360)
        try await picture("ssh-settings", Form { SSHSettings() }.formStyle(.grouped), width: 560, height: 620)
        await model.stopEreader()
        XCTAssertNil(model.connection)
        XCTAssertFalse(Preferences.sshOn)
        try await picture("ssh-sidebar", Sidebar(), width: 240, height: 420)
    }

    /// CALIBRE is a copy of a calibre library, LARGE a Kashkol library with many books
    func testImportAndLargeLibrary() async throws {
        if let calibre = environment["CALIBRE"] {
            model.importCalibre(URL(fileURLWithPath: calibre))
            try await wait("import", seconds: 60) { model.task == nil && model.report?.title == "Import finished" }
            XCTAssertGreaterThan(model.books.count, 9)
            print("IMPORTED", model.report?.summary ?? "")
        }
        guard let large = environment["LARGE"] else { return }
        let other = AppModel()
        setenv("KASHKOL_LIBRARY", large, 1)
        await other.open(URL(fileURLWithPath: large), remember: false)
        XCTAssertNil(other.alert?.message)
        let start = Date.now
        await other.reload()
        print("RELOAD", other.books.count, "books in", Date.now.timeIntervalSince(start), "s")
        other.quit()
    }
}
