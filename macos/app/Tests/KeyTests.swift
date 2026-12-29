import SwiftUI
import XCTest
@testable import Kashkol

/// SwiftUI gives keys only to the front window. This one says it is that, without
/// taking the keyboard from whoever is using the Mac.
private final class FrontWindow: NSWindow {
    override var isKeyWindow: Bool { true }
    override var isMainWindow: Bool { true }
}

/// Presses keys in real windows, which are never really in front
@MainActor
final class KeyTests: XCTestCase {
    private var folder: URL!
    private var model: AppModel!
    private var windows: [NSWindow] = []
    private let environment = ProcessInfo.processInfo.environment

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appending(path: "kashkol-keys-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        UserDefaults.standard.removeObject(forKey: "readerAppearance")
        model = AppModel()
        setenv("KASHKOL_LIBRARY", folder.path, 1)
        await model.open(folder, remember: false)
        model.add([URL(fileURLWithPath: try XCTUnwrap(environment["SAMPLES"], "set TEST_RUNNER_SAMPLES"))])
        try await wait("adding") { model.task == nil && model.books.count == 9 }
    }

    override func tearDown() async throws {
        windows.forEach { $0.orderOut(nil) }
        model.quit()
        try FileManager.default.removeItem(at: folder)
    }

    private func wait(_ what: String, seconds: Double = 4, _ done: () -> Bool) async throws {
        let end = Date.now.addingTimeInterval(seconds)
        while !done() {
            guard Date.now < end else { return XCTFail("\(what) did not happen. \(model.alert?.message ?? "")") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private func show<V: View>(_ view: V, width: CGFloat = 760, height: CGFloat = 640) -> NSWindow {
        let window = FrontWindow(contentViewController: NSHostingController(rootView: view.environment(model).background(Color(nsColor: .windowBackgroundColor))))
        window.isReleasedWhenClosed = false
        window.setContentSize(CGSize(width: width, height: height))
        window.orderBack(nil)
        NotificationCenter.default.post(name: NSWindow.didBecomeKeyNotification, object: window)
        windows.append(window)
        return window
    }

    private func press(_ code: UInt16, _ text: String, _ modifiers: NSEvent.ModifierFlags = [], in window: NSWindow, reader: Bool = false) throws {
        let isArrow = (123...126).contains(code)
        let event = try XCTUnwrap(NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: isArrow ? modifiers.union([.numericPad, .function]) : modifiers,
            timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
            context: nil, characters: text, charactersIgnoringModifiers: text, isARepeat: false, keyCode: code
        ))
        // The reader listens to the app, everything else to the window
        guard reader else { return window.sendEvent(event) }
        NSApp.postEvent(event, atStart: false)
        // Nothing else fetches it while a test runs
        while let next = NSApp.nextEvent(matching: .any, until: .distantPast, inMode: .default, dequeue: true) { NSApp.sendEvent(next) }
    }

    /// As the menu finds who is to do it
    private func selectAll(in window: NSWindow) {
        let action = #selector(NSResponder.selectAll(_:))
        for responder in sequence(first: window.firstResponder, next: { $0?.nextResponder }) {
            guard let responder else { return }
            let target = responder.responds(to: action) ? responder : responder.supplementalTarget(forAction: action, sender: nil)
            if let target, NSApp.sendAction(action, to: target, from: nil) { return }
        }
    }

    private func picture(_ name: String, _ window: NSWindow) throws {
        guard let pictures = environment["PICTURES"], let view = window.contentView else { return }
        let bitmap = try XCTUnwrap(view.bitmapImageRepForCachingDisplay(in: view.bounds))
        view.cacheDisplay(in: view.bounds, to: bitmap)
        try bitmap.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: pictures).appending(path: "\(name).png"))
    }

    private let left = (UInt16(123), "\u{F702}"), right = (UInt16(124), "\u{F703}"), down = (UInt16(125), "\u{F701}"), up = (UInt16(126), "\u{F700}")

    func testMovingInAGrid() {
        func at(_ now: Int, _ step: GridStep, rows: Int = 2) -> Int { GridSelection<Int>.index(from: now, step, count: 11, columns: 4, rows: rows) }
        XCTAssertEqual([at(0, .left), at(0, .right), at(10, .right), at(3, .right)], [0, 1, 10, 4])
        XCTAssertEqual([at(1, .up), at(5, .up), at(5, .down), at(7, .down), at(9, .down)], [1, 1, 9, 10, 9])
        XCTAssertEqual([at(1, .pageDown), at(9, .pageUp), at(5, .pageUp), at(5, .pageUp, rows: 0)], [9, 1, 1, 1])
        XCTAssertEqual([at(5, .first), at(5, .last)], [0, 10])

        let ids = Array(0..<11)
        var (marks, chosen) = (GridSelection<Int>(), Set<Int>())
        XCTAssertEqual(marks.move(.right, in: ids, columns: 4, rows: 2, extend: false, &chosen), 0, "the first one, if there is none")
        _ = marks.move(.right, in: ids, columns: 4, rows: 2, extend: false, &chosen)
        _ = marks.move(.down, in: ids, columns: 4, rows: 2, extend: true, &chosen)
        XCTAssertEqual(chosen, Set(1...5))
        _ = marks.move(.left, in: ids, columns: 4, rows: 2, extend: true, &chosen)
        XCTAssertEqual(chosen, Set(1...4))
        _ = marks.move(.first, in: ids, columns: 4, rows: 2, extend: true, &chosen)
        XCTAssertEqual(chosen, [0, 1])
        marks.click(8, in: ids, &chosen, command: true)
        XCTAssertEqual(chosen, [0, 1, 8])
        marks.click(6, in: ids, &chosen, shift: true)
        XCTAssertEqual(chosen, [6, 7, 8])
        // Selected from outside, as after a book was deleted
        chosen = [3]
        XCTAssertEqual(marks.move(.right, in: ids, columns: 4, rows: 2, extend: true, &chosen), 4)
        XCTAssertEqual(chosen, [3, 4])
        XCTAssertNil(marks.move(.right, in: [], columns: 4, rows: 2, extend: false, &chosen))
    }

    func testTypingATitle() {
        XCTAssertEqual([100, 760, 1000].map { KeyedGrid<Book, EmptyView>.columns(in: $0) }, [1, 4, 6])
        var typing = TypeSelect()
        let (titles, now) = (["Dune", "Émile", "آبِ گم", "The Road", "The Sea"], Date.now)
        XCTAssertEqual(typing.type("e", titles: titles, now: now), 1)
        XCTAssertEqual(typing.type("t", titles: titles, now: now + 2), 3, "after a pause it starts again")
        for letter in ["h", "e", " "] { XCTAssertEqual(typing.type(letter, titles: titles, now: now + 2), 3) }
        XCTAssertEqual(typing.type("s", titles: titles, now: now + 2.5), 4)
        XCTAssertNil(typing.type(" ", titles: titles, now: now + 9))
        XCTAssertEqual(typing.type("آ", titles: titles, now: now + 20), 2)
        XCTAssertEqual(ReaderView.page("۱۲"), 12)
        XCTAssertEqual(ReaderView.page(" ১০৫ "), 105)
        XCTAssertNil(ReaderView.page("12a"))
        XCTAssertNil(ReaderView.page(""))
    }

    func testCovers() async throws {
        var opened: [Int64] = []
        model.showReader = { opened.append($0) }
        let window = show(BookGrid(books: model.visibleBooks))
        let ids = model.visibleBooks.map(\.id)
        try await wait("the focus") { model.focusGiven == 1 && window.firstResponder !== window }
        try await Task.sleep(for: .milliseconds(200))
        try press(down.0, down.1, in: window)
        try await wait("the first book") { model.selection == [ids[0]] }
        try press(right.0, right.1, in: window)
        try await wait("right") { model.selection == [ids[1]] }
        let columns = 4
        try press(down.0, down.1, in: window)
        try await wait("down") { model.selection == [ids[1 + columns]] }
        try press(right.0, right.1, .shift, in: window)
        try await wait("shift") { model.selection == [ids[1 + columns], ids[2 + columns]] }
        try picture("keys-grid", window)
        try press(119, "\u{F72B}", .function, in: window)
        try await wait("End") { model.selection == [ids[8]] }
        try press(36, "\r", in: window)
        try await wait("opening") { opened == [ids[8]] }
        try press(53, "\u{1b}", in: window)
        try await wait("Escape") { model.selection.isEmpty }
        selectAll(in: window)
        try await wait("all") { model.selection.count == 9 }
        let wanted = try XCTUnwrap(model.visibleBooks.first { $0.title.first?.isASCII == true && $0.title.first?.isLetter == true })
        let letter = String(try XCTUnwrap(wanted.title.first)).lowercased()
        try press(0, letter, in: window)
        try await wait("typing") { model.selectedBooks.count == 1 && model.selectedBooks[0].title.lowercased().hasPrefix(letter) }
    }

    func testListAndDelete() async throws {
        let window = show(BookTable(books: model.visibleBooks), width: 1000)
        try await wait("the focus") { model.focusGiven == 1 && window.firstResponder is NSTableView }
        try press(down.0, down.1, in: window)
        try await wait("a row") { model.selection.count == 1 }
        let table = try XCTUnwrap(window.firstResponder as? NSTableView)
        XCTAssertEqual(table.tableColumns.filter { $0.sortDescriptorPrototype != nil }.count, 5)
        try picture("keys-table", window)

        let shown = model.visibleBooks
        model.selection = [shown[3].id]
        model.delete([shown[3].id])
        XCTAssertEqual(model.selection, [shown[4].id], "the next one")
        try await wait("deleting") { model.books.count == 8 }
        XCTAssertEqual(model.selection, [shown[4].id])
        model.delete([shown[8].id])
        try await wait("deleting") { model.books.count == 7 }
    }

    func testSearchLeadsToTheBooks() async throws {
        model.filter = .suggestions
        model.query = "غالب"
        XCTAssertEqual(model.filter, .all, "or nothing would be seen of it")
        await model.goToResults()
        XCTAssertEqual(model.selectedBooks.count, 1)
        XCTAssertEqual(model.focusAsked, 2)
        model.query = "no such book"
        await model.goToResults()
        XCTAssertEqual(model.focusAsked, 2, "the keys stay in the search field")
    }

    func testMenus() async throws {
        try await wait("the menus") { NSApp.mainMenu?.items.count ?? 0 > 4 }
        var (lines, keys): ([String], [String: [String]]) = ([], [:])
        func read(_ menu: NSMenu, _ path: String) {
            menu.delegate?.menuNeedsUpdate?(menu)
            for item in menu.items where !item.isSeparatorItem {
                let name = path + item.title
                if !item.keyEquivalent.isEmpty, !item.isHidden {
                    let modifiers = item.keyEquivalentModifierMask.intersection([.command, .shift, .option, .control]).rawValue
                    keys["\(modifiers) \(item.keyEquivalent)", default: []].append(name)
                }
                lines.append("\(name)  \(item.keyEquivalentModifierMask.rawValue >> 17) \(item.keyEquivalent.debugDescription)")
                if let submenu = item.submenu { read(submenu, name + " > ") }
            }
        }
        read(try XCTUnwrap(NSApp.mainMenu), "")
        if let pictures = environment["PICTURES"] { try lines.joined(separator: "\n").write(toFile: pictures + "/menus.txt", atomically: true, encoding: .utf8) }
        for (key, names) in keys where names.count > 1 { XCTFail("\(key) is used twice: \(names)") }
    }

    func testReaderKeys() async throws {
        let book = try XCTUnwrap(model.books.first { $0.has("epub") && $0.title.first?.isASCII == true })
        let openBook = OpenBook(book.id, model: model)
        await openBook.open()
        let pages = try XCTUnwrap(openBook.pages as? EpubPages)
        let controls = ReaderControls(openBook: openBook, pages: pages)
        let window = show(ReaderView(controls), width: 900, height: 420)
        try await wait("the pages") { pages.pageCount > 1 && window.firstResponder === pages.view }
        controls.find()
        try await wait("the search field") { window.firstResponder is NSText }
        for letter in "words" { try press(0, String(letter), in: window) }
        try await Task.sleep(for: .seconds(1.5))
        try press(down.0, down.1, in: window)
        try await wait("the first hit") { pages.found != nil }
        let first = pages.found
        try press(down.0, down.1, in: window)
        try await wait("the next hit") { pages.found != first }
        try await Task.sleep(for: .milliseconds(300))
        try picture("keys-search", window)
        try press(up.0, up.1, in: window)
        try await wait("back to the first hit") { pages.found == first }
        try press(53, "\u{1b}", in: window)
        try await wait("the page has the keys") { window.firstResponder === pages.view }
        pages.go(toPage: 1)
        try press(right.0, right.1, in: window, reader: true)
        try await wait("turning") { pages.page > 1 }

        if pages.contents.count > 1 {
            pages.go(toPage: 1)
            pages.nextChapter()
            XCTAssertGreaterThan(pages.page, 1)
            pages.previousChapter()
        }
        let size = pages.appearance.fontSize
        try press(24, "=", .command, in: window, reader: true)
        try await wait("larger text") { pages.appearance.fontSize > size }
        pages.resetSize()
        XCTAssertEqual(pages.appearance.fontSize, size)

        // Deleting a highlight can be undone
        let core = try XCTUnwrap(model.core)
        let undo = UndoManager()
        openBook.undo = undo
        _ = try core.addHighlight(bookId: book.id, highlight: NewHighlight(
            text: "kept", note: "a note", chapter: nil, page: 1, start: nil, end: nil, rects: nil, color: "blue"))
        openBook.updateHighlight(try core.highlights(bookId: book.id)[0].id, color: "green")
        try await wait("the highlight") { openBook.highlights.count == 1 }
        openBook.deleteHighlight(openBook.highlights[0].id)
        try await wait("deleting") { openBook.highlights.isEmpty }
        undo.undo()
        try await wait("undoing") { openBook.highlights.first?.note == "a note" && openBook.highlights.first?.color == "green" }
        openBook.close()
    }
}
