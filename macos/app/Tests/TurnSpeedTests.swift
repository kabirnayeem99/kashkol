import PDFKit
import XCTest
@testable import Kashkol

/// Time and memory of turning pages in a long book. Set TURN_BOOK to an EPUB,
/// and TURN_NONE to measure without the curl.
@MainActor
final class TurnSpeedTests: XCTestCase {
    func testTurnSpeed() async throws {
        guard let book = ProcessInfo.processInfo.environment["TURN_BOOK"] else { throw XCTSkip("no TURN_BOOK") }
        let folder = FileManager.default.temporaryDirectory.appending(path: "kashkol-speed-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let model = AppModel()
        defer {
            model.quit()
            try? FileManager.default.removeItem(at: folder)
        }
        UserDefaults.standard.removeObject(forKey: "readerAppearance")
        setenv("KASHKOL_LIBRARY", folder.path, 1)
        await model.open(folder, remember: false)
        let id = try XCTUnwrap(model.core).add(file: book).bookId
        await model.reload()
        let openBook = OpenBook(id, model: model)
        await openBook.open()
        let pages = try XCTUnwrap(openBook.pages as? EpubPages)
        let turner = pages.view.turner
        (turner.isSeen, turner.isReduced) = ({ _ in true }, { false })
        if ProcessInfo.processInfo.environment["TURN_NONE"] != nil { pages.appearance.pageTurn = .none }
        let window = NSWindow(contentRect: CGRect(x: 100, y: 100, width: 900, height: 900), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = pages.makeView()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        for _ in 0..<1000 where pages.pageCount == 0 { try await Task.sleep(for: .milliseconds(20)) }
        try await Task.sleep(for: .seconds(1.5))
        func memory() -> Int {
            var info = task_vm_info_data_t()
            var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<integer_t>.size)
            _ = withUnsafeMutablePointer(to: &info) { $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count) } }
            return Int(info.phys_footprint / 1_048_576)
        }
        print("TURN pages", pages.pageCount, "pixels", pages.view.pixels?.size ?? .zero, "memory opened", memory(), "MB")

        // Quick presses: the time until each page is laid and drawn
        var curled = 0
        func turns(_ count: Int, pause: Int) async throws -> (call: Double, shown: Double, slowest: Double) {
            var call = 0.0, shown = 0.0, slowest = 0.0
            for _ in 0..<count {
                let old = pages.place.xpointer
                // For the slow ones, the pages drawn ahead must be there
                if pause > 0 { await turner.finishDrawingAhead() }
                let start = CACurrentMediaTime()
                pages.nextPage()
                if pause > 0 { curled += turner.curlView == nil ? 0 : 1 }
                window.displayIfNeeded()
                CATransaction.flush()
                let called = CACurrentMediaTime() - start
                while pages.place.xpointer == old { try await Task.sleep(for: .microseconds(500)) }
                let all = CACurrentMediaTime() - start
                call += called
                shown += all
                slowest = max(slowest, called)
                if pause > 0 { try await Task.sleep(for: .milliseconds(pause)) }
            }
            return (call / Double(count) * 1000, shown / Double(count) * 1000, slowest * 1000)
        }
        for _ in 0..<2 {
            let fast = try await turns(100, pause: 0)
            print("TURN quick: call ms", fast.call, "shown ms", fast.shown, "slowest call ms", fast.slowest, "memory", memory())
            let slow = try await turns(12, pause: 700)
            print("TURN slow: call ms", slow.call, "shown ms", slow.shown, "slowest call ms", slow.slowest, "memory", memory())
        }
        print("TURN curled", curled, "of 24 slow turns, pictures kept", turner.pagesKept)
        openBook.close()
        try await Task.sleep(for: .seconds(1))
        print("TURN closed memory", memory())
    }
}
