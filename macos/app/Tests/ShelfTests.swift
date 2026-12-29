import SwiftUI
import XCTest
@testable import Kashkol

/// The bowl of the empty library, the name that writes itself, and books that age.
/// With PICTURES set, saves them at fixed points of their animations.
@MainActor
final class ShelfTests: XCTestCase {
    private var folder: URL!
    private var model: AppModel!
    private let environment = ProcessInfo.processInfo.environment

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appending(path: "kashkol-shelf-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        model = AppModel()
        setenv("KASHKOL_LIBRARY", folder.path, 1)
    }

    override func tearDown() async throws {
        model.quit()
        try FileManager.default.removeItem(at: folder)
    }

    private func openLibrary() async {
        await model.open(folder, remember: false)
        XCTAssertNil(model.alert?.message)
    }

    private func window<V: View>(_ view: V, width: CGFloat, height: CGFloat, dark: Bool = false) -> (NSWindow, NSView) {
        let host = NSHostingView(rootView: view.environment(model).frame(width: width, height: height).background(Color(nsColor: .windowBackgroundColor)))
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: width, height: height), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
        window.contentView = host
        window.orderBack(nil)
        return (window, host)
    }

    private func save(_ name: String, _ bitmap: NSBitmapImageRep) throws {
        guard let folder = environment["PICTURES"] else { return }
        try bitmap.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: folder).appending(path: "\(name).png"))
    }

    private func picture<V: View>(_ name: String, _ view: V, width: CGFloat, height: CGFloat, dark: Bool = false, wait: Int = 500,
                                  prepare: (NSView) -> Void = { _ in }) async throws {
        guard environment["PICTURES"] != nil else { return }
        let (window, host) = window(view, width: width, height: height, dark: dark)
        try await Task.sleep(for: .milliseconds(wait))
        prepare(host)
        try await Task.sleep(for: .milliseconds(400))
        let bitmap = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
        host.cacheDisplay(in: host.bounds, to: bitmap)
        try save(dark ? "\(name)-dark" : name, bitmap)
        window.close()
    }

    private func bowls(in view: NSView) -> [BowlView] {
        (view as? BowlView).map { [$0] } ?? view.subviews.flatMap { bowls(in: $0) }
    }

    private func sample(_ n: Int, title: String = "A Book", cover: String? = nil, progress: Double? = nil, status: ReadingStatus = .unread,
                        highlights: UInt32 = 0, lastRead: String? = nil, added: Date = .now, languages: [String] = []) -> Book {
        Book(id: Int64(n), uuid: "uuid-\(n)", title: title, authors: ["Ada Finch"], tags: [], series: nil, seriesIndex: nil, ratingHalfStars: nil,
             publisher: nil, pubdate: nil, languages: languages, description: nil, identifiers: [:], cover: cover, files: [], pages: nil,
             words: nil, addedAt: Int64(added.timeIntervalSince1970), modifiedAt: 0, progress: progress, status: status, koreaderStars: nil,
             review: nil, lastRead: lastRead, highlightCount: highlights)
    }

    private func paintCover(_ n: Int, _ title: String, _ colour: NSColor) throws -> String {
        let rep = try XCTUnwrap(NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 400, pixelsHigh: 600, bitsPerSample: 8, samplesPerPixel: 4,
                                                 hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
        colour.setFill()
        NSRect(x: 0, y: 0, width: 400, height: 600).fill()
        let light = (colour.usingColorSpace(.sRGB)?.brightnessComponent ?? 0) > 0.7
        let style = NSMutableParagraphStyle()
        style.alignment = .center
        (title as NSString).draw(in: NSRect(x: 30, y: 330, width: 340, height: 220), withAttributes: [
            .font: NSFont.boldSystemFont(ofSize: 54), .foregroundColor: light ? NSColor.black : .white, .paragraphStyle: style,
        ])
        NSGraphicsContext.restoreGraphicsState()
        let file = folder.appending(path: "cover\(n).png")
        try rep.representation(using: .png, properties: [:])?.write(to: file)
        return file.path
    }

    private static let colours: [NSColor] = [
        NSColor(srgbRed: 0.55, green: 0.13, blue: 0.11, alpha: 1), NSColor(srgbRed: 0.95, green: 0.93, blue: 0.88, alpha: 1),
        NSColor(srgbRed: 0.10, green: 0.28, blue: 0.32, alpha: 1), NSColor(srgbRed: 0.08, green: 0.08, blue: 0.09, alpha: 1),
    ]

    // MARK: The empty library

    func testNoBowlWhileTheLibraryIsStillOpening() async throws {
        XCTAssertTrue(model.isStarting)
        XCTAssertFalse(model.hasLoaded)
        let (starting, start) = window(ContentView(), width: 1000, height: 600)
        let (loading, load) = window(BrowserView(), width: 700, height: 500)
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertTrue(bowls(in: start).isEmpty, "the welcome screen must not flash")
        XCTAssertTrue(bowls(in: load).isEmpty, "nor the empty library")

        await model.openLast()
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(bowls(in: start).count, 1, "with no library, the welcome")
        starting.close()
        loading.close()

        await openLibrary()
        XCTAssertTrue(model.hasLoaded)
        let (empty, browser) = window(BrowserView(), width: 700, height: 500)
        try await Task.sleep(for: .milliseconds(300))
        XCTAssertEqual(bowls(in: browser).count, 1)
        empty.close()
    }

    func testBowlPicturesAndRest() async throws {
        let view = BowlView(picture: "bowl-named")
        XCTAssertNotNil(view.bowl.contents)
        view.drift(true)
        XCTAssertEqual(view.motes.count, BowlView.moteCount)
        if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            XCTAssertNotNil(view.motes[0].animation(forKey: "drift"))
        }
        view.stop()
        XCTAssertFalse(view.isDrifting)
        XCTAssertTrue(view.motes.allSatisfy { $0.animationKeys() == nil })
        XCTAssertLessThan(BowlView.tiltAngle(pointer: 300, centre: 100, reach: 100), 0, "clockwise, to the right")
        XCTAssertEqual(abs(BowlView.tiltAngle(pointer: -900, centre: 100, reach: 100)), BowlView.maxTilt, accuracy: 0.0001)

        guard environment["PICTURES"] != nil else { return }
        for dark in [false, true] {
            await openLibrary()
            try await picture("empty", BrowserView(), width: 700, height: 500, dark: dark)
            try await picture("welcome-done", WelcomeView(), width: 860, height: 500, dark: dark, wait: 1900)
        }
        for (number, phase) in [0, 0.25, 0.5, 0.75, 1].enumerated() {
            try await picture("dust-\(number)", BowlScene(), width: 420, height: 280) { host in
                let bowl = self.bowls(in: host)[0]
                bowl.drift(false)
                bowl.show(phase: phase)
                bowl.tilt(to: -BowlView.maxTilt * phase)
            }
        }
    }

    /// What the app itself spends while the dust drifts; the compositing is the window server's
    func testDustCostsNextToNothing() async throws {
        let (window, host) = window(BowlScene(), width: 420, height: 280)
        window.orderFront(nil)
        try await Task.sleep(for: .seconds(2))
        let view = bowls(in: host)[0]
        func spent() async throws -> Double {
            func cpu() -> Double {
                var use = rusage()
                getrusage(RUSAGE_SELF, &use)
                return Double(use.ru_utime.tv_sec + use.ru_stime.tv_sec) + Double(use.ru_utime.tv_usec + use.ru_stime.tv_usec) / 1e6
            }
            let start = cpu()
            try await Task.sleep(for: .seconds(5))
            return (cpu() - start) / 5 * 100
        }
        // Twice in turn and the lower of each: whatever else is going on in the process only adds
        var (still, drifting) = (Double.infinity, Double.infinity)
        for _ in 0..<2 {
            view.drift(false)
            still = min(still, try await spent())
            view.drift(true)
            drifting = min(drifting, try await spent())
        }
        print(String(format: "DUST CPU still %.2f%%, drifting %.2f%%, visible %d", still, drifting, window.occlusionState.contains(.visible) ? 1 : 0))
        XCTAssertLessThan(drifting - still, 3)
        window.close()
    }

    // MARK: The name

    func testEveryPixelOfTheNameIsWritten() throws {
        let ink = NameInk.shared
        XCTAssertEqual(ink.width, 650)
        let inked = ink.alpha.indices.filter { ink.alpha[$0] > 0 }
        XCTAssertGreaterThan(inked.count, 20000)
        let missed = inked.filter { ink.time[$0] > 0.988 && ink.alpha[$0] > 128 && ink.time[$0] > 1 }
        XCTAssertEqual(missed.count, 0, "\(missed.prefix(20).map { "(\($0 % ink.width), \($0 / ink.width))" })")
        let faint = inked.filter { ink.time[$0] > 1 }
        XCTAssertEqual(faint.count, 0, "faint pixels no stroke reaches")

        func shown(_ p: Double) throws -> Int {
            let data = try XCTUnwrap(ink.image(at: p)?.dataProvider?.data) as Data
            return stride(from: 3, to: data.count, by: 4).reduce(0) { $0 + Int(data[$1]) }
        }
        let steps = try [0, 0.25, 0.5, 0.75, 1].map(shown)
        XCTAssertEqual(steps[0], 0)
        XCTAssertEqual(steps, steps.sorted())
        XCTAssertEqual(steps[4], ink.alpha.reduce(0) { $0 + Int($1) }, "exactly the painted name")

        let store = try XCTUnwrap(UserDefaults(suiteName: "kashkol-test-name"))
        store.removePersistentDomain(forName: "kashkol-test-name")
        XCTAssertTrue(WrittenName.takeFirstTime(store))
        XCTAssertFalse(WrittenName.takeFirstTime(store))
        store.removePersistentDomain(forName: "kashkol-test-name")
    }

    func testNamePictures() async throws {
        guard environment["PICTURES"] != nil else { return }
        for dark in [false, true] {
            let row = HStack(spacing: 24) {
                ForEach([0, 0.25, 0.5, 0.75, 1], id: \.self) { p in
                    VStack {
                        InkPicture(progress: p).frame(width: 260, height: 192)
                        Text("\(Int(p * 100))%")
                    }
                }
            }
            try await picture("name", row, width: 1420, height: 240, dark: dark)
            try await picture("about", AboutView(), width: 340, height: 340, dark: dark, wait: 1900)
        }
        let steps = VStack(spacing: 4) {
            ForEach(0..<3, id: \.self) { line in
                HStack(spacing: 4) {
                    ForEach(1...4, id: \.self) { n in InkPicture(progress: Double(line * 4 + n) / 12).frame(width: 260, height: 192).border(.gray) }
                }
            }
        }
        try await picture("name-twelve", steps, width: 1060, height: 590)
    }

    // MARK: Old books

    func testAgeAndDust() async throws {
        await openLibrary()
        let now = Date.now
        func ago(_ days: Double) -> Date { now.addingTimeInterval(-days * 86400) }
        func level(_ days: Double) -> Int { ShelfDust.level(lastRead: nil, addedAt: Int64(ago(days).timeIntervalSince1970), blownAt: nil, now: now) }
        XCTAssertEqual([10, 364, 366, 500, 620, 731, 4000].map(level), [0, 0, 1, 2, 3, 4, 4])
        XCTAssertEqual(ShelfDust.level(lastRead: "2001-02-03", addedAt: Int64(now.timeIntervalSince1970), blownAt: nil, now: now), 4, "last read counts before added")
        XCTAssertEqual(ShelfDust.level(lastRead: "2001-02-03", addedAt: 0, blownAt: ago(30).timeIntervalSince1970, now: now), 0)
        XCTAssertEqual(ShelfDust.level(lastRead: "2001-02-03", addedAt: 0, blownAt: ago(400).timeIntervalSince1970, now: now), 1, "it gathers again")

        let old = sample(1, added: ago(900)), new = sample(2)
        let dust = ShelfDust()
        XCTAssertEqual(dust.level(of: old, in: folder), 4)
        dust.blow([old, new], in: folder, direction: -1)
        XCTAssertEqual(dust.level(of: old, in: folder), 0, "clean at once")
        XCTAssertEqual(dust.blowing[old.uuid]?.direction, -1)
        XCTAssertNil(dust.blowing[new.uuid])
        XCTAssertEqual(ShelfDust().level(of: old, in: folder), 0, "remembered")
        let written = try JSONDecoder().decode([String: Double].self, from: Data(contentsOf: ShelfDust.file(in: folder)))
        XCTAssertEqual(Array(written.keys), [old.uuid])

        XCTAssertEqual(sample(1).wearLevel, 0)
        XCTAssertEqual(sample(1, progress: 30, status: .reading).wearLevel, 1)
        XCTAssertEqual(sample(1, progress: 80, status: .reading).wearLevel, 2)
        XCTAssertEqual(sample(1, status: .finished).wearLevel, 2)
        XCTAssertEqual(sample(1, status: .finished, highlights: 30).wearLevel, 3)
        XCTAssertTrue(sample(1, title: "آبِ گم").isRightToLeft)
        XCTAssertTrue(sample(1, languages: ["urd"]).isRightToLeft)
        XCTAssertFalse(sample(1, title: "গল্পগুচ্ছ", languages: ["ben"]).isRightToLeft)
        XCTAssertEqual(WearArt.variant("abc"), WearArt.variant("abc"))
        XCTAssertEqual(Set((0..<100).map { WearArt.variant("uuid-\($0)") }).count, WearArt.variants)
    }

    func testSwipeIsNotScrolling() {
        func told(_ moves: [(CGFloat, CGFloat)], natural: Bool = true) -> [Double] {
            var gesture = SwipeGesture()
            return moves.enumerated().compactMap { gesture.feed(dx: $1.0, dy: $1.1, phase: $0 == 0 ? .began : .changed, natural: natural) }
        }
        XCTAssertEqual(told([(2, 0), (30, 3), (30, 2), (30, 0)]), [1], "once a gesture")
        XCTAssertEqual(told([(-30, 1), (-30, 1)]), [-1])
        XCTAssertEqual(told([(30, 0), (30, 0)], natural: false), [-1], "the way the fingers went")
        XCTAssertEqual(told([(0, 30), (10, 40), (20, 60), (50, 10)]), [], "scrolling down")
        XCTAssertEqual(told([(30, 28), (30, 28)]), [], "slantwise")
    }

    func testSwipeFindsTheDustyCover() async throws {
        await openLibrary()
        SwipeTargets.all = [:]
        let books = [sample(1, added: .now.addingTimeInterval(-900 * 86400)), sample(2)]
        let (window, _) = window(BookGrid(books: books), width: 700, height: 500)
        try await Task.sleep(for: .milliseconds(500))
        XCTAssertEqual(Array(SwipeTargets.all.keys), ["uuid-1"], "only the dusty one")
        let frame = try XCTUnwrap(SwipeTargets.all["uuid-1"]).frame
        XCTAssertGreaterThan(frame.height, 100)
        try XCTUnwrap(SwipeTargets.at(CGPoint(x: frame.midX, y: frame.midY)))(1)
        XCTAssertEqual(ShelfDust.shared.level(of: books[0], in: folder), 0)
        try await Task.sleep(for: .milliseconds(700))
        XCTAssertNil(SwipeTargets.all["uuid-1"])
        window.close()
    }

    func testCoverPictures() async throws {
        guard environment["PICTURES"] != nil else { return }
        await openLibrary()
        let titles = ["The River Road", "Notes on Tea", "آبِ گم", "গল্পগুচ্ছ"]
        let covers = try titles.indices.map { try paintCover($0, titles[$0], Self.colours[$0]) }
        let old = Date.now.addingTimeInterval(-900 * 86400)
        for dark in [false, true] {
            let grid = VStack(spacing: 14) {
                ForEach(0..<8, id: \.self) { row in
                    HStack(spacing: 18) {
                        ForEach(0..<4, id: \.self) { n in
                            let book = self.sample(row * 4 + n, title: titles[n], cover: covers[n],
                                              status: [.unread, .reading, .finished, .finished][row % 4],
                                              highlights: row % 4 == 3 ? 30 : 0,
                                              added: row < 4 ? .now : old.addingTimeInterval(Double(3 - row % 4) * 170 * 86400))
                            let read = row % 4 == 1 ? self.sample(row * 4 + n, title: titles[n], cover: covers[n], progress: 30, added: .now) : book
                            CoverView(book: row == 1 ? read : book).wear(row == 1 ? read : book, in: self.folder).frame(width: 140, height: 210)
                        }
                    }
                }
            }
            try await picture("covers", grid, width: 660, height: 1810, dark: dark, wait: 1500)
        }
        let blow = HStack(spacing: 100) {
            ForEach([0, 0.25, 0.5, 0.75, 1], id: \.self) { p in
                CoverView(book: self.sample(0, title: titles[0], cover: covers[0]))
                    .overlay { BlownCover(progress: p, direction: 1, level: 4, variant: 1) }
                    .frame(width: 140, height: 210)
            }
        }
        try await picture("blow", blow, width: 1200, height: 280, wait: 1000)
        try await picture("blow", blow, width: 1200, height: 280, dark: true, wait: 1000)
        try await picture("settings-shelf", SettingsView(), width: 560, height: 700)
    }

    /// The grid of 548 covers, scrolled from end to end, with and without the wear
    func testScrollingWith548Covers() async throws {
        await openLibrary()
        let covers = try (0..<12).map { try paintCover($0, "Book \($0)", Self.colours[$0 % 4]) }
        let old = Date.now.addingTimeInterval(-900 * 86400)
        // Far more worn and dusty than a real library
        let books = (0..<548).map { n in
            sample(n, title: "Book \(n)", cover: covers[n % 12], progress: n % 3 == 0 ? nil : Double(n % 100), status: n % 4 == 0 ? .finished : .reading,
                   highlights: UInt32(n % 40), added: n % 2 == 0 ? old : .now)
        }
        // Imported lately, one in ten of them read
        let typical = (0..<548).map { n in sample(n, title: "Book \(n)", cover: covers[n % 12], status: n % 10 == 0 ? .finished : .unread) }
        let defaults = UserDefaults.standard
        let before = defaults.object(forKey: "showWear")
        defer { defaults.set(before, forKey: "showWear") }

        func footprint() -> Double {
            var info = task_vm_info_data_t()
            var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
            _ = withUnsafeMutablePointer(to: &info) {
                $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count) }
            }
            return Double(info.phys_footprint) / 1_048_576
        }
        func scrollView(_ view: NSView) -> NSScrollView? { view as? NSScrollView ?? view.subviews.lazy.compactMap(scrollView).first }

        func instructions() -> Double {
            var info = rusage_info_v4()
            _ = withUnsafeMutablePointer(to: &info) {
                $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(getpid(), RUSAGE_INFO_V4, $0) }
            }
            return Double(info.ri_instructions)
        }
        func pass(wear: Bool, books: [Book]) async throws -> (million: Double, megabytes: Double) {
            defaults.set(wear, forKey: "showWear")
            let start = footprint()
            let (window, host) = window(BookGrid(books: books), width: 1240, height: 780)
            defer { window.close() }
            for _ in 0..<100 where scrollView(host) == nil { try await Task.sleep(for: .milliseconds(100)) }
            try await Task.sleep(for: .milliseconds(700))
            let scroll = try XCTUnwrap(scrollView(host))
            let height = scroll.documentView?.frame.height ?? 0
            var spent = 0.0, frames = 0, most = 0.0
            // Once to load the covers, then timed: what the main thread does for a step of scrolling
            for round in 0..<3 {
                for step in 0..<40 {
                    let began = instructions() / 1e6
                    scroll.contentView.scroll(to: NSPoint(x: 0, y: (height - 780) * CGFloat(step) / 39))
                    scroll.reflectScrolledClipView(scroll.contentView)
                    host.layoutSubtreeIfNeeded()
                    host.displayIfNeeded()
                    CATransaction.flush()
                    if round > 0 { (spent, frames) = (spent + instructions() / 1e6 - began, frames + 1) }
                    try await Task.sleep(for: .milliseconds(round == 0 ? 20 : 1))
                    most = max(most, footprint())
                }
            }
            return (spent / Double(max(frames, 1)), most - start)
        }

        _ = try await pass(wear: false, books: books)
        // Millions of instructions for a step of scrolling, which a busy machine does not change much
        for (name, library, most) in [("typical", typical, 1.1), ("all worn", books, 1.25)] {
            var plain: [Double] = [], worn: [Double] = [], grown = (0.0, 0.0)
            for _ in 0..<3 {
                let off = try await pass(wear: false, books: library), on = try await pass(wear: true, books: library)
                plain.append(off.million)
                worn.append(on.million)
                grown = (max(grown.0, off.megabytes), max(grown.1, on.megabytes))
            }
            let (off, on) = (plain.sorted()[1], worn.sorted()[1])
            print(String(format: "SCROLL %@: without %.1f, with %.1f million instructions a step (%+.0f%%), memory grew by up to %.0f and %.0f MB",
                         name, off, on, (on / off - 1) * 100, grown.0, grown.1))
            XCTAssertLessThan(on / off, most, "\(name): drawing got much dearer")
        }

        var began = CACurrentMediaTime()
        for level in 1...3 { for variant in 0..<4 { for rtl in [false, true] { _ = WearArt.worn(level, rightToLeft: rtl, variant: variant) } } }
        print(String(format: "TEXTURES all 24 worn in %.0f ms", (CACurrentMediaTime() - began) * 1000))
        began = CACurrentMediaTime()
        _ = NameInk.shared.image(at: 0.5)
        print(String(format: "NAME one frame in %.1f ms", (CACurrentMediaTime() - began) * 1000))
    }
}
