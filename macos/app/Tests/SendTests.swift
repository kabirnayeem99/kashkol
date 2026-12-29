import SwiftUI
import XCTest
@testable import Kashkol

/// E-readers are folders made for the test: no disk of this Mac is looked at, and no message opens
@MainActor
final class SendTests: XCTestCase {
    private var folder: URL!
    private var model: AppModel!
    private let files = FileManager.default

    override func setUp() async throws {
        folder = files.temporaryDirectory.appending(path: "kashkol-send-\(UUID().uuidString)")
        try files.createDirectory(at: folder.appending(path: "library"), withIntermediateDirectories: true)
        model = AppModel()
        setenv("KASHKOL_LIBRARY", folder.appending(path: "library").path, 1)
        await model.open(folder.appending(path: "library"), remember: false)
        XCTAssertNil(model.alert?.message)
        model.add([
            try write("source/دیوانِ غالب - مرزا غالب.pdf", "urdu"),
            try write("source/গীতাঞ্জলি - রবীন্দ্রনাথ ঠাকুর.pdf", "bengali"),
            try write("source/Emma - Jane Austen.epub", "not really an epub"),
            try write("source/Emma - Jane Austen.azw3", "for the Kindle"),
            try write("source/Old Book - Anon.mobi", "mobi only"),
        ])
        try await finishTask()
        model.report = nil
    }

    override func tearDown() async throws {
        model.quit()
        try files.removeItem(at: folder)
    }

    private func write(_ path: String, _ text: String) throws -> URL {
        let url = folder.appending(path: path)
        try files.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(text.utf8).write(to: url)
        return url
    }

    private func make(_ disk: String, _ folders: [String]) throws -> URL {
        let root = folder.appending(path: disk)
        for path in [""] + folders { try files.createDirectory(at: root.appending(path: path), withIntermediateDirectories: true) }
        return root
    }

    private func names(_ url: URL) throws -> [String] { try files.contentsOfDirectory(atPath: url.path).sorted() }

    private func finishTask() async throws {
        let end = Date.now.addingTimeInterval(20)
        while model.task != nil {
            guard Date.now < end else { return XCTFail("the job did not end") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private func book(_ start: String) throws -> Book { try XCTUnwrap(model.books.first { $0.title.hasPrefix(start) }, start) }

    func testDetection() throws {
        XCTAssertEqual(EReaderKind.of(try make("kindle", ["documents", "system"])), .kindle)
        XCTAssertEqual(EReaderKind.of(try make("kobo", [".kobo"])), .kobo)
        XCTAssertEqual(EReaderKind.of(try make("pocketbook", ["system/config", "applications", "documents"])), .pocketBook)
        XCTAssertNil(EReaderKind.of(try make("stick", ["documents", "Books"])))
        XCTAssertNil(EReaderKind.of(try make("empty", [])))
        _ = try write("file/.kobo", "not a folder")
        XCTAssertNil(EReaderKind.of(folder.appending(path: "file")))

        let kindle = folder.appending(path: "kindle")
        XCTAssertEqual(EReaderKind.kindle.booksFolder(on: kindle).lastPathComponent, "documents")
        XCTAssertEqual(EReaderKind.kobo.booksFolder(on: kindle), kindle)
        let withKashkol = try make("with Kashkol", ["documents", "system", "books", "kashkol"])
        XCTAssertEqual(EReaderKind.kindle.booksFolder(on: withKashkol).lastPathComponent, "books")
        XCTAssertEqual(EReaderKind.other.booksFolder(on: folder.appending(path: "stick")).lastPathComponent, "Books")
        XCTAssertFalse(EReaderKind.hasKOReader(kindle))
        XCTAssertTrue(EReaderKind.hasKOReader(try make("jailbroken", ["koreader"])))

        let usb = VolumeTraits(isLocal: true, isRemovable: true, isInternal: false)
        XCTAssertTrue(usb.mayBeEReader)
        for change: (inout VolumeTraits) -> Void in [
            { $0.isLocal = false }, { $0.isStartupDisk = true }, { $0.isDiskImage = true }, { $0.isTimeMachine = true },
            { $0.isRemovable = false; $0.isInternal = true },
        ] {
            var other = usb
            change(&other)
            XCTAssertFalse(other.mayBeEReader, "\(other)")
        }
    }

    func testFileNames() {
        XCTAssertEqual(EReaderCopy.fileName("دیوانِ غالب: \"نیا\"?", ext: "EPUB"), "دیوانِ غالب نیا.epub")
        XCTAssertEqual(EReaderCopy.fileName("  .a/b\\c|d<e>f*. ", ext: "pdf", number: 2), "a b c d e f (2).pdf")
        XCTAssertEqual(EReaderCopy.fileName("...", ext: "pdf"), "Book.pdf")
        XCTAssertTrue(EReaderCopy.fileName("می\u{200C}خواہم", ext: "pdf").unicodeScalars.contains("\u{200C}"))
        for long in [String(repeating: "ک", count: 300), String(repeating: "ক্ষি", count: 100), String(repeating: "😀", count: 100), "a" + String(repeating: "\u{301}", count: 400)] {
            for number in [1, 12] {
                let name = EReaderCopy.fileName(long, ext: "kepub.epub", number: number)
                XCTAssertLessThanOrEqual(name.utf8.count, EReaderCopy.maxNameBytes)
                XCTAssertLessThanOrEqual(name.utf16.count, 255)
                XCTAssertGreaterThan(name.utf8.count, 200)
                XCTAssertTrue(name.hasSuffix(number > 1 ? " (12).kepub.epub" : ".kepub.epub"))
            }
        }
    }

    func testCopyNeverOverwrites() throws {
        let source = try write("one.pdf", String(repeating: "x", count: 3_000_000))
        let root = try make("disk", ["documents"])
        let documents = root.appending(path: "documents")
        let device = try XCTUnwrap(EReaderCopy.deviceID(root))
        func copy(cancelled: () -> Bool = { false }, device other: dev_t? = nil) throws -> EReaderCopy.Outcome {
            var last = 0.0
            let result = try EReaderCopy.copy(source, into: documents, stem: "کتاب", ext: "pdf", root: root, device: other ?? device, cancelled: cancelled) {
                XCTAssertGreaterThanOrEqual($0, last)
                last = $0
            }
            if case .alreadyThere = result {} else { XCTAssertEqual(last, 1, accuracy: 0.001) }
            return result
        }
        XCTAssertEqual(try copy(), .copied("کتاب.pdf"))
        XCTAssertEqual(try copy(), .alreadyThere("کتاب.pdf"))
        // The same size, other contents
        let theirs = Data(repeating: 1, count: 3_000_000)
        try theirs.write(to: documents.appending(path: "کتاب.pdf"))
        XCTAssertEqual(try copy(), .renamed("کتاب (2).pdf"))
        XCTAssertEqual(try copy(), .alreadyThere("کتاب (2).pdf"))
        XCTAssertEqual(try Data(contentsOf: documents.appending(path: "کتاب.pdf")), theirs)
        XCTAssertEqual(try Data(contentsOf: documents.appending(path: "کتاب (2).pdf")), try Data(contentsOf: source))
        XCTAssertEqual(try names(documents), ["کتاب (2).pdf", "کتاب.pdf"])

        try files.removeItem(at: documents.appending(path: "کتاب.pdf"))
        try files.removeItem(at: documents.appending(path: "کتاب (2).pdf"))
        var asked = 0
        XCTAssertThrowsError(try copy(cancelled: { asked += 1; return asked > 2 })) { XCTAssertTrue($0 is CancellationError) }
        XCTAssertEqual(try names(documents), [], "nothing is left of a stopped copy")
        XCTAssertThrowsError(try copy(device: device + 1)) { XCTAssertEqual($0 as? EReaderCopy.Failure, .disconnected) }
        _ = try write("disk/documents/.kashkol-12345678.part", "left by a pulled out reader")
        XCTAssertEqual(try copy(), .copied("کتاب.pdf"))
        XCTAssertEqual(try names(documents), ["کتاب.pdf"])
    }

    func testWhichFile() throws {
        let emma = try book("Emma"), old = try book("Old Book")
        func format(_ kind: EReaderKind, koreader: Bool = false, _ book: Book) -> String? {
            var ereader = EReader(root: folder, name: "", kind: kind, device: 0)
            ereader.hasKOReader = koreader
            return ereader.file(of: book)?.format
        }
        XCTAssertEqual(format(.kindle, emma), "azw3")
        XCTAssertEqual(format(.kindle, koreader: true, emma), "epub")
        XCTAssertEqual(format(.kobo, emma), "epub")
        XCTAssertNil(format(.kindle, BookFixture.without(old, "mobi")))
        XCTAssertEqual(format(.kindle, old), "mobi")
    }

    func testSendToAReader() async throws {
        let root = try make("Kindle", ["documents", "system"])
        let ereader = try XCTUnwrap(EReader.read(root, name: "Kindle", kind: .kindle))
        model.ereaders.put(ereader)
        _ = try write("Kindle/documents/Old Book - Anon.mobi", "somebody else's")

        model.send(model.books.map(\.id), to: ereader)
        XCTAssertNotNil(model.task)
        try await finishTask()
        XCTAssertNil(model.alert?.message)
        let documents = root.appending(path: "documents")
        XCTAssertEqual(try names(documents), [
            "Emma - Jane Austen.azw3", "Old Book - Anon (2).mobi", "Old Book - Anon.mobi",
            "دیوانِ غالب - مرزا غالب.pdf", "গীতাঞ্জলি - রবীন্দ্রনাথ ঠাকুর.pdf",
        ].sorted())
        XCTAssertEqual(model.report?.items.map(\.title), ["Old Book"])
        for _ in 0..<100 where model.ereaders.list[0].books.count < 5 { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertEqual(model.ereaders.list[0].books.count, 5)

        model.report = nil
        model.send([try book("Emma").id], to: ereader)
        try await finishTask()
        XCTAssertEqual(model.report?.items.first?.lines, ["Already there"])

        model.filter = .ereader(root)
        XCTAssertEqual(model.visibleBooks.count, 4)
        try await picture("ereader", EReaderView(root: root), width: 760, height: 360)
        try await picture("sidebar", Sidebar(), width: 230, height: 420)
    }

    func testBooksOfBothFoldersAreListed() async throws {
        let root = try make("Kindle", ["documents", "system", "books", "kashkol"])
        _ = try write("Kindle/documents/Old Book - Anon.mobi", "mobi only")
        _ = try write("Kindle/books/Shelf/Emma - Jane Austen.azw3", "for the Kindle")
        _ = try write("Kindle/books/Shelf/Emma - Jane Austen.sdr/notes.pdf", "not a book")
        _ = try write("Kindle/books/New - Somebody.pdf", "not in the library")
        let ereader = try XCTUnwrap(EReader.read(root, name: "Kindle", kind: .kindle))
        XCTAssertEqual(Set(ereader.books.map(\.path)), ["books/New - Somebody.pdf", "books/Shelf/Emma - Jane Austen.azw3", "documents/Old Book - Anon.mobi"])
        model.ereaders.put(ereader)
        await model.identifyBooks(on: ereader)
        let found = try XCTUnwrap(model.usbListings[root])
        XCTAssertEqual(found.map(\.title), ["Emma", "New", "Old Book"])
        XCTAssertEqual(found.map { $0.bookId != nil }, [true, false, true])
        try await picture("ereader-both", EReaderView(root: root), width: 760, height: 360)
    }

    func testKOReaderIsListedOnlyWhileItIsThere() async throws {
        XCTAssertFalse(model.ereaderIsPresent)
        try await picture("sidebar-alone", Sidebar(), width: 230, height: 420)
    }

    func testEpubOnAKindleIsWarnedAbout() async throws {
        let emma = BookFixture.without(try book("Emma"), "azw3")
        let root = try make("Kindle", ["documents", "system"])
        let ereader = try XCTUnwrap(EReader.read(root, name: "Kindle", kind: .kindle))
        let outcome = try ereader.put(emma)
        XCTAssertTrue(outcome?.lines.first?.contains("cannot open EPUB") == true)
        let kobo = try XCTUnwrap(EReader.read(try make("Kobo", [".kobo"]), name: "Kobo", kind: .kobo))
        XCTAssertNil(try kobo.put(emma))
    }

    func testEmail() throws {
        let emma = try book("Emma"), old = try book("Old Book")
        let draft = EmailDraft([emma], address: "me@kindle.com")
        XCTAssertEqual(draft.recipients, ["me@kindle.com"])
        XCTAssertEqual(draft.subject, "Emma")
        XCTAssertEqual(draft.items.map(\.lastPathComponent), ["Emma - Jane Austen.epub"])
        XCTAssertEqual(draft.notes, [])

        let both = EmailDraft([emma, old], address: "me@kindle.com, you@example.org")
        XCTAssertEqual(both.recipients, ["me@kindle.com", "you@example.org"])
        XCTAssertEqual(both.subject, "2 books")
        XCTAssertEqual(both.items.count, 1)
        XCTAssertTrue(both.notes.first?.contains("not MOBI") == true)

        let plain = EmailDraft([emma, old], address: "")
        XCTAssertEqual(plain.recipients, [])
        XCTAssertEqual(plain.items.map(\.pathExtension), ["epub", "mobi"])
        XCTAssertEqual(plain.notes, [])

        var big = emma
        for i in big.files.indices { big.files[i].size = 30_000_000 }
        XCTAssertTrue(EmailDraft([big], address: "me@kindle.com").notes.first?.contains("25 MB") == true)
        for i in big.files.indices { big.files[i].size = 300_000_000 }
        XCTAssertTrue(EmailDraft([big], address: "me@kindle.com").notes.first?.contains("no more than 200 MB") == true)
    }

    func testSearchWords() async throws {
        for example in SearchHelp.sections.flatMap(\.rows).map(\.example) {
            model.query = example
            await model.reload()
            XCTAssertNil(model.alert?.message, example)
        }
        model.query = "format:mobi or format:azw3"
        await model.reload()
        XCTAssertEqual(Set(model.books.map(\.title)), ["Emma", "Old Book"])
        try await picture("search-words", SearchHelp { _ in }, width: 440, height: 500)
        try await picture("email-settings", Form { EmailSettings() }.formStyle(.grouped), width: 560, height: 180)
    }

    private func picture<V: View>(_ name: String, _ view: V, width: CGFloat, height: CGFloat) async throws {
        guard let folder = ProcessInfo.processInfo.environment["PICTURES"] else { return }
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
}

private enum BookFixture {
    static func without(_ book: Book, _ format: String) -> Book {
        var book = book
        book.files.removeAll { $0.format == format }
        return book
    }
}
