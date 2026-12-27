import SwiftUI
import XCTest
@testable import Kashkol

/// The boat in the bottom bar. With PICTURES set to a folder, also saves what it looks like;
/// COVERS is a folder of covers for them.
@MainActor
final class VoyageTests: XCTestCase {
    private let environment = ProcessInfo.processInfo.environment

    private func voyage(_ total: Int, now: Date) -> Voyage { Voyage(title: "Sending to Kindle", total: total, canStop: true, now: now) }

    func testNeverFurtherThanIsTrue() {
        let now = Date(timeIntervalSinceReferenceDate: 0)
        func at(_ seconds: Double) -> Date { now.addingTimeInterval(seconds) }
        let one = voyage(1, now: now)
        one.begin("A", cover: nil, now: now)
        var last = 0.0
        for step in 1...100 {
            one.copied(Double(step) / 100, now: at(Double(step)))
            for later in [0.0, 0.1, 0.5] {
                let shown = one.position(at: at(Double(step) + later))
                XCTAssertLessThanOrEqual(shown, Double(step) / 100 + 1e-9)
                XCTAssertGreaterThanOrEqual(shown, last - 1e-9)
                last = shown
            }
        }
        XCTAssertLessThan(one.position(at: at(200)), 1, "copied, but not yet checked")
        XCTAssertFalse(one.arrived)
        one.land(now: at(200))
        one.finish(now: at(200))
        XCTAssertEqual(one.position(at: at(201)), 1)
        XCTAssertEqual(one.ending(at: at(201)), 1)
    }

    /// Reports come far more often than a glide lasts, and the boat still keeps up
    func testKeepsUpWithManyReports() {
        let now = Date(timeIntervalSinceReferenceDate: 0)
        let many = voyage(200, now: now)
        for i in 1...100 {
            many.begin("\(i)", cover: nil, now: now.addingTimeInterval(Double(i) * 0.005))
            many.land(now: now.addingTimeInterval(Double(i) * 0.005))
            XCTAssertLessThanOrEqual(many.position(at: now.addingTimeInterval(Double(i) * 0.005)), many.place)
        }
        // Still coming as the reports do, and there soon after the last
        XCTAssertGreaterThan(many.position(at: now.addingTimeInterval(0.5)), 0.3)
        XCTAssertGreaterThan(many.position(at: now.addingTimeInterval(0.65)), 0.45)
    }

    func testOnlyWhatIsThereCounts() {
        let now = Date(timeIntervalSinceReferenceDate: 0)
        func at(_ seconds: Double) -> Date { now.addingTimeInterval(seconds) }
        let three = voyage(3, now: now)
        three.begin("A", cover: nil, now: now)
        three.land(now: at(1))
        three.begin("B", cover: nil, now: at(1))
        three.copied(0.5, now: at(2))
        XCTAssertEqual(three.place, 0.5, accuracy: 1e-9)
        three.fail(now: at(3))
        XCTAssertEqual(three.place, 1.0 / 3, accuracy: 1e-9)
        XCTAssertNotNil(three.lost)
        three.land(now: at(4))
        three.finish(now: at(5))
        XCTAssertFalse(three.arrived)
        XCTAssertEqual(three.position(at: at(9)), 2.0 / 3, accuracy: 1e-9)
        // Late news changes nothing
        three.copied(1, now: at(9))
        three.land(now: at(9))
        XCTAssertEqual(three.done, 3)
        XCTAssertEqual(three.landed, 2)
    }

    func testAQuickCopyCrossesAfterwards() {
        let now = Date(timeIntervalSinceReferenceDate: 0)
        let quick = voyage(1, now: now)
        quick.begin("A", cover: nil, now: now)
        quick.land(now: now)
        quick.finish(now: now)
        XCTAssertEqual(quick.position(at: now), 0, accuracy: 1e-9)
        XCTAssertEqual(quick.fold(at: now), 0, accuracy: 1e-9)
        let end = now.addingTimeInterval(Voyage.finale)
        XCTAssertEqual(quick.position(at: end), 1)
        XCTAssertEqual(quick.fold(at: end), 1)
        XCTAssertLessThan(Voyage.finale, 0.5)
    }

    func testCoversAreCalm() {
        let now = Date(timeIntervalSinceReferenceDate: 0)
        let many = voyage(200, now: now)
        var changes = 0, worn: String?
        for i in 0..<200 {
            let time = now.addingTimeInterval(Double(i) * 0.01)
            many.begin("\(i)", cover: "/nowhere/\(i).jpg", now: time)
            many.land(now: time)
            if many.cover != worn { (worn, changes) = (many.cover, changes + 1) }
        }
        XCTAssertLessThanOrEqual(changes, 3)
        XCTAssertEqual(many.place, 1)
        // A slow book after quick ones gets its own cover soon
        let slow = voyage(2, now: now)
        slow.begin("A", cover: "/a", now: now)
        slow.land(now: now)
        slow.begin("B", cover: "/b", now: now.addingTimeInterval(0.1))
        XCTAssertEqual(slow.cover, "/a")
        slow.copied(0.1, now: now.addingTimeInterval(1))
        XCTAssertEqual(slow.cover, "/b")
    }

    func testWirelessNews() throws {
        let model = AppModel()
        var news = Sending(title: "", cover: nil, total: 2, sent: 0, failed: 0, part: 0, finished: false)
        model.track(news, to: "Kobo")
        let voyage = try XCTUnwrap(model.wireless)
        XCTAssertEqual(voyage.title, "Sending to Kobo")
        (news.title, news.part) = ("A", 0.5)
        model.track(news, to: "Kobo")
        XCTAssertEqual(voyage.place, 0.25, accuracy: 1e-9)
        XCTAssertEqual(voyage.current, "A")
        (news.sent, news.part, news.finished) = (1, 0, true)
        model.track(news, to: "Kobo")
        XCTAssertNil(model.wireless)
        XCTAssertTrue(model.departed === voyage)
        XCTAssertFalse(voyage.arrived)
        // Said again while the device lists its books, then forgotten
        model.track(news, to: "Kobo")
        model.track(nil, to: "Kobo")
        XCTAssertNil(model.wireless)

        // Gone in the middle
        news.finished = false
        model.track(news, to: "Kobo")
        let other = try XCTUnwrap(model.wireless)
        model.track(nil, to: nil)
        XCTAssertNotNil(other.ended)
        XCTAssertFalse(other.arrived)
    }

    // MARK: With a library

    private var folder: URL!
    private var model: AppModel!
    private let files = FileManager.default

    private func open() async throws {
        folder = files.temporaryDirectory.appending(path: "kashkol-voyage-\(UUID().uuidString)")
        try files.createDirectory(at: folder.appending(path: "library"), withIntermediateDirectories: true)
        try files.createDirectory(at: folder.appending(path: "in"), withIntermediateDirectories: true)
        model = AppModel()
        setenv("KASHKOL_LIBRARY", folder.appending(path: "library").path, 1)
        await model.open(folder.appending(path: "library"), remember: false)
        XCTAssertNil(model.alert?.message)
    }

    override func tearDown() async throws {
        model?.quit()
        if let folder { try? files.removeItem(at: folder) }
    }

    private func wait(_ what: String, seconds: Double = 60, _ done: () -> Bool) async throws {
        let end = Date.now.addingTimeInterval(seconds)
        while !done() {
            guard Date.now < end else { return XCTFail("\(what) did not happen. \(model.alert?.message ?? "")") }
            try await Task.sleep(for: .milliseconds(5))
        }
    }

    private func note(_ line: String) {
        print(line)
        guard let pictures = environment["PICTURES"] else { return }
        let url = URL(fileURLWithPath: pictures).appending(path: "notes.txt")
        try? (((try? String(contentsOf: url, encoding: .utf8)) ?? "") + line + "\n").write(to: url, atomically: true, encoding: .utf8)
    }

    private func add(_ count: Int, size: Int = 10) async throws {
        let urls = try (1...count).map { i in
            let url = folder.appending(path: "in/Book \(i) of \(size) - Someone.pdf")
            var data = Data("\(i) \(size) ".utf8)
            data.append(Data(count: max(size - data.count, 0)))
            try data.write(to: url)
            return url
        }
        model.add(urls)
        try await wait("adding") { model.job == nil }
        model.report = nil
    }

    private func reader() throws -> (EReader, URL) {
        let root = folder.appending(path: "Kindle-\(UUID().uuidString.prefix(4))")
        for path in ["documents", "system"] { try files.createDirectory(at: root.appending(path: path), withIntermediateDirectories: true) }
        let reader = try XCTUnwrap(EReader.read(root, name: "Kindle", kind: .kindle))
        model.ereaders.put(reader)
        return (reader, root.appending(path: "documents"))
    }

    private func height<V: View>(_ view: V) -> CGFloat {
        NSHostingView(rootView: view.environment(model).frame(width: 800)).fittingSize.height
    }

    func testTwoHundredSmallBooks() async throws {
        try await open()
        try await add(200)
        let (reader, documents) = try reader()
        model.send(model.books.map(\.id), to: reader)
        let voyage = try XCTUnwrap(model.job?.voyage)
        let sending = height(JobBar())
        var last = 0.0, covers = Set<String>()
        let started = Date.now
        while model.job != nil {
            XCTAssertLessThanOrEqual(voyage.place, Double(voyage.done) / 200 + 0.005)
            XCTAssertGreaterThanOrEqual(voyage.place, last)
            last = voyage.place
            covers.insert(voyage.current)
            try await Task.sleep(for: .milliseconds(5))
        }
        let took = Date.now.timeIntervalSince(started)
        note("200 books sent in \(took) s, \(covers.count) titles seen while watching")
        XCTAssertEqual(try files.contentsOfDirectory(atPath: documents.path).count, 200)
        XCTAssertEqual(voyage.landed, 200)
        XCTAssertNotNil(voyage.ended)
        XCTAssertTrue(model.departed === voyage)
        // Another job may start while the boat is still landing
        model.send([model.books[0].id], to: reader)
        XCTAssertNotNil(model.job)
        try await wait("the second job") { model.job == nil }

        // The bar is no more than a few points taller than that of other jobs
        model.add([folder.appending(path: "in")])
        let adding = height(JobBar())
        try await wait("adding") { model.job == nil }
        note("height of the bar: adding \(adding), sending \(sending)")
        XCTAssertLessThanOrEqual(sending, adding + 3)
    }

    func testAFailureInTheMiddle() async throws {
        try await open()
        try await add(5)
        let (reader, documents) = try reader()
        let books = model.books
        try files.removeItem(atPath: books[2].files[0].path)
        model.send(books, to: reader)
        let voyage = try XCTUnwrap(model.job?.voyage)
        try await wait("sending") { model.job == nil }
        try await wait("the news") { voyage.done == 5 }
        XCTAssertEqual(try files.contentsOfDirectory(atPath: documents.path).count, 4)
        XCTAssertEqual([voyage.landed, voyage.failed], [4, 1])
        XCTAssertNotNil(voyage.lost)
        XCTAssertFalse(voyage.arrived)
        XCTAssertEqual(voyage.place, 0.8, accuracy: 1e-9)
        XCTAssertLessThanOrEqual(voyage.position(at: .distantFuture), 0.8)
        XCTAssertEqual(model.report?.items.map(\.title), [books[2].title], "the message stays")
    }

    func testACancelInTheMiddle() async throws {
        try await open()
        try await add(3, size: 60_000_000)
        let (reader, documents) = try reader()
        model.send(model.books, to: reader)
        let job = try XCTUnwrap(model.job), voyage = try XCTUnwrap(job.voyage)
        try await wait("the second book") { voyage.landed == 1 && voyage.part > 0.1 }
        XCTAssertLessThan(voyage.place, 2.0 / 3)
        job.cancel()
        try await wait("stopping") { model.job == nil }
        let there = try files.contentsOfDirectory(atPath: documents.path).count
        XCTAssertEqual(voyage.landed, there)
        XCTAssertNotNil(voyage.ended)
        XCTAssertFalse(voyage.arrived)
        XCTAssertLessThan(voyage.position(at: .distantFuture), 1)
    }

    // MARK: Cost

    private func used() -> Double {
        var usage = rusage()
        getrusage(RUSAGE_SELF, &usage)
        return [usage.ru_utime, usage.ru_stime].reduce(0) { $0 + Double($1.tv_sec) + Double($1.tv_usec) / 1e6 }
    }

    /// Processor time in percent of one core over some seconds, during which `tick` may tell news
    private func load(_ seconds: Double, every: Double = 1, _ tick: (Int) -> Void = { _ in }) async throws -> Double {
        let (before, start) = (used(), Date.now)
        for i in 0..<Int(seconds / every) {
            tick(i)
            try await Task.sleep(for: .seconds(every))
        }
        return (used() - before) / Date.now.timeIntervalSince(start) * 100
    }

    private func surface(in view: NSView) -> Water.Surface? {
        view as? Water.Surface ?? view.subviews.lazy.compactMap { self.surface(in: $0) }.first
    }

    func testCost() async throws {
        try await open()
        let host = NSHostingView(rootView: VStack { Spacer(); JobBar() }.environment(model).frame(width: 800, height: 120))
        let window = NSWindow(contentRect: NSRect(x: 80, y: 80, width: 800, height: 120), styleMask: [.titled, .miniaturizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        window.orderFrontRegardless()
        defer { window.close() }
        try await Task.sleep(for: .seconds(2))
        let empty = try await load(3)
        // One large slow book, made up
        var news = Sending(title: "A Large Slow Book", cover: nil, total: 1, sent: 0, failed: 0, part: 0, finished: false)
        model.track(news, to: "Kobo")
        try await Task.sleep(for: .seconds(1))
        let slow = try await load(8) { i in
            news.part = Double(i + 1) / 20
            model.track(news, to: "Kobo")
        }
        try await Task.sleep(for: .seconds(3))
        let still = try await load(8)
        let seen = window.occlusionState.contains(.visible)
        func pixels() throws -> Data {
            let bitmap = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
            host.cacheDisplay(in: host.bounds, to: bitmap)
            return try XCTUnwrap(bitmap.representation(using: .png, properties: [:]))
        }
        let water = try XCTUnwrap(surface(in: host))
        XCTAssertEqual(water.isStirring, seen)
        // What it looks like: the layer is not part of the pictures of the whole bar
        if let pictures = environment["PICTURES"], let layer = water.layer {
            let bitmap = try XCTUnwrap(NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: 640, pixelsHigh: 104, bitsPerSample: 8,
                samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
            let context = try XCTUnwrap(NSGraphicsContext(bitmapImageRep: bitmap)).cgContext
            context.translateBy(x: 0, y: 104)
            context.scaleBy(x: 4, y: -4)
            context.setFillColor(.white)
            context.fill([CGRect(x: 0, y: 0, width: 160, height: 26)])
            layer.render(in: context)
            try bitmap.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: pictures).appending(path: "water-layer.png"))
        }
        window.orderOut(nil)
        try await Task.sleep(for: .seconds(1))
        let hidden = try await load(3)
        XCTAssertFalse(water.isStirring, "hidden")
        window.orderFrontRegardless()
        window.miniaturize(nil)
        try await Task.sleep(for: .seconds(2))
        XCTAssertFalse(water.isStirring, "miniaturised")
        window.deminiaturize(nil)
        window.orderFrontRegardless()
        (news.sent, news.part, news.finished) = (1, 0, true)
        model.track(news, to: "Kobo")
        model.track(nil, to: "Kobo")
        try await Task.sleep(for: .seconds(2))
        XCTAssertNil(model.departed, "the bar is gone")
        let after = try await load(3)
        XCTAssertNil(surface(in: host), "no water once the bar is gone")
        let line = "processor, % of a core: no bar \(empty), slow book, news each second \(slow), the same without news \(still) (window seen: \(seen)), hidden \(hidden), ended \(after)"
        print(line)
        // Waiting on a slow copy, only the water moves, and that costs the app nothing
        if seen { XCTAssertLessThan(still, 3) }
        if let pictures = environment["PICTURES"] { try line.write(toFile: pictures + "/cost.txt", atomically: true, encoding: .utf8) }
    }

    // MARK: Pictures

    private func save<V: View>(_ name: String, dark: Bool, scale: CGFloat, _ view: V) throws {
        let renderer = ImageRenderer(content: view.background(Color(white: dark ? 0.17 : 0.95)).environment(\.colorScheme, dark ? .dark : .light))
        renderer.scale = scale
        let image = try XCTUnwrap(renderer.cgImage)
        let data = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])
        try data?.write(to: URL(fileURLWithPath: environment["PICTURES"]!).appending(path: "\(name).png"))
    }

    private var covers: [(String, String)] {
        get throws {
            let folder = try XCTUnwrap(environment["COVERS"])
            return [("urdu", folder + "/ghalib.jpg"), ("english", folder + "/arthur-conan-doyle_the-hound-of-the-baskervilles.jpg")]
        }
    }

    func testBoatPictures() throws {
        guard environment["PICTURES"] != nil, environment["COVERS"] != nil else { throw XCTSkip("no PICTURES and COVERS") }
        let quarters = [0, 0.25, 0.5, 0.75, 1]
        let rows: [(String, (Double) -> BoatPose)] = [
            ("fold", { BoatPose(fold: $0) }),
            ("way", { BoatPose(place: $0) }),
            ("land", { BoatPose(place: 0.85 + 0.15 * $0, ending: $0, arrived: true) }),
            ("back", { BoatPose(place: 0.5, ending: $0) }),
            ("lost", { BoatPose(place: 0.5, lost: $0 < 1 ? (0.5, $0) : nil) }),
            ("quick", { BoatPose(place: $0, fold: min($0 / 0.4, 1), ending: $0, arrived: true) }),
        ]
        for (language, path) in try covers {
            let cover = try XCTUnwrap(NSImage(contentsOfFile: path))
            for dark in [false, true] {
                let sheet = VStack(alignment: .leading, spacing: 4) {
                    ForEach(rows.indices, id: \.self) { row in
                        HStack(spacing: 10) {
                            Text(rows[row].0).font(.system(size: 9)).frame(width: 30, alignment: .leading)
                            ForEach(quarters, id: \.self) { t in
                                Canvas { context, _ in BoatScene.draw(rows[row].1(t), cover: cover, dark: dark, in: context) }
                                    .frame(width: BoatScene.size.width, height: BoatScene.size.height)
                                    .border(.gray.opacity(0.2), width: 0.5)
                            }
                        }
                    }
                }
                .padding(8)
                try save("boat-\(language)-\(dark ? "dark" : "light")", dark: dark, scale: 4, sheet)
            }
        }
    }

    /// The whole bar as it stands in a window, at the sizes of both kinds of screen
    func testBarPictures() async throws {
        guard environment["PICTURES"] != nil, environment["COVERS"] != nil else { throw XCTSkip("no PICTURES and COVERS") }
        try await open()
        for (language, path) in try covers {
            var news = Sending(title: language == "urdu" ? "دیوانِ غالب" : "The Hound of the Baskervilles", cover: path, total: 7, sent: 3, failed: 0, part: 0.5, finished: false)
            model.track(news, to: "Kobo")
            try await Task.sleep(for: .seconds(1))
            for dark in [false, true] {
                let host = NSHostingView(rootView: JobBar().environment(model).frame(width: 720))
                host.frame = NSRect(x: 0, y: 0, width: 720, height: host.fittingSize.height)
                let window = NSWindow(contentRect: host.frame, styleMask: [.titled], backing: .buffered, defer: false)
                window.isReleasedWhenClosed = false
                window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
                window.contentView = host
                window.orderFrontRegardless()
                try await Task.sleep(for: .seconds(1))
                for scale in [1, 2] {
                    let bitmap = try XCTUnwrap(NSBitmapImageRep(
                        bitmapDataPlanes: nil, pixelsWide: 720 * scale, pixelsHigh: Int(host.bounds.height) * scale, bitsPerSample: 8,
                        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
                    bitmap.size = host.bounds.size
                    host.cacheDisplay(in: host.bounds, to: bitmap)
                    try bitmap.representation(using: .png, properties: [:])?.write(
                        to: URL(fileURLWithPath: environment["PICTURES"]!).appending(path: "bar-\(language)-\(dark ? "dark" : "light")-\(scale)x.png"))
                }
                window.close()
            }
            (news.finished, news.sent) = (true, 7)
            model.track(news, to: "Kobo")
            model.track(nil, to: "Kobo")
            model.departed = nil
        }
    }
}
