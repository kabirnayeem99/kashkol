import Metal
import PDFKit
import QuartzCore
import SwiftUI
import XCTest
@testable import Kashkol

/// The page curl, the opening of a book and the ink of a finished one. Nothing here
/// waits for an animation: they are posed, or ended at once. With PICTURES set to a
/// folder, saves frames there.
@MainActor
final class TurningTests: XCTestCase {
    private var folder: URL!
    private var model: AppModel!
    private var windows: [NSWindow] = []
    private let environment = ProcessInfo.processInfo.environment

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appending(path: "kashkol-turn-\(UUID().uuidString)")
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

    private func wait(_ what: String, seconds: Double = 20, _ done: () -> Bool) async throws {
        let end = Date.now.addingTimeInterval(seconds)
        while !done() {
            guard Date.now < end else { return XCTFail("\(what) did not happen. \(model.alert?.message ?? "")") }
            try await Task.sleep(for: .milliseconds(20))
        }
    }

    private func save(_ image: CGImage?, _ name: String) throws {
        guard let pictures = environment["PICTURES"] else { return }
        let image = try XCTUnwrap(image, name)
        try NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])?
            .write(to: URL(fileURLWithPath: pictures).appending(path: "\(name).png"))
    }

    // MARK: Books

    private func makeEpub(_ title: String, language: String, paragraph: (Int, Int) -> String) throws -> URL {
        let source = folder.appending(path: UUID().uuidString)
        var files: [String: String] = [:]
        files["META-INF/container.xml"] = #"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#
        let numbers = 0..<3
        files["book.opf"] = #"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="i"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>\#(title)</dc:title><dc:creator>Someone</dc:creator><dc:language>\#(language)</dc:language><dc:identifier id="i">\#(UUID().uuidString)</dc:identifier></metadata><manifest>\#(numbers.map { #"<item id="c\#($0)" href="c\#($0).xhtml" media-type="application/xhtml+xml"/>"# }.joined())</manifest><spine>\#(numbers.map { #"<itemref idref="c\#($0)"/>"# }.joined())</spine></package>"#
        for chapter in numbers {
            let text = "<h1>\(chapter + 1)</h1>" + (1...40).map { "<p>\(paragraph(chapter + 1, $0))</p>" }.joined()
            files["c\(chapter).xhtml"] = #"<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>t</title></head><body>\#(text)</body></html>"#
        }
        files["mimetype"] = "application/epub+zip"
        for (name, text) in files {
            let url = source.appending(path: name)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data(text.utf8).write(to: url)
        }
        let result = folder.appending(path: "in/\(UUID().uuidString).epub")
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

    private func english() throws -> URL {
        try makeEpub("The Lantern Road", language: "en") {
            "In chapter \($0), paragraph \($1), the traveller walked on past the orchard and the old well, and said nothing of what was in the bowl."
        }
    }

    private func urdu() throws -> URL {
        try makeEpub("چراغ کا راستہ", language: "ur") { _, _ in "مسافر باغ اور پرانے کنویں کے پاس سے گزرتا رہا اور اس نے کشکول کی کسی چیز کا ذکر نہ کیا۔" }
    }

    private func makePDF(pages: Int = 12) throws -> URL {
        let url = folder.appending(path: "in/\(UUID().uuidString).pdf")
        var box = CGRect(x: 0, y: 0, width: 400, height: 600)
        let context = try XCTUnwrap(CGContext(url as CFURL, mediaBox: &box, nil))
        for number in 1...pages {
            context.beginPDFPage(nil)
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
            ("Page \(number)" as NSString).draw(at: CGPoint(x: 150, y: 520), withAttributes: [.font: NSFont.boldSystemFont(ofSize: 30)])
            for line in 0..<16 {
                ("The traveller walked on, line \(line + 1) of page \(number)." as NSString)
                    .draw(at: CGPoint(x: 50, y: 470 - line * 26), withAttributes: [.font: NSFont(name: "Palatino", size: 15)!])
            }
            NSGraphicsContext.restoreGraphicsState()
            context.endPDFPage()
        }
        context.closePDF()
        return url
    }

    private func open(_ url: URL, size: CGSize = CGSize(width: 600, height: 760)) async throws -> (OpenBook, any ReaderPages) {
        let core = try XCTUnwrap(model.core, model.alert?.message ?? "")
        let id = try core.add(file: url.path).bookId
        await model.reload()
        let openBook = OpenBook(id, model: model)
        await openBook.open()
        let pages = try XCTUnwrap(openBook.pages, "\(openBook.phase)")
        let window = NSWindow(contentRect: CGRect(origin: .zero, size: size), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = pages.makeView()
        window.orderBack(nil)
        window.layoutIfNeeded()
        windows.append(window)
        return (openBook, pages)
    }

    private func epub(_ url: URL, size: CGSize = CGSize(width: 600, height: 760), columns: Int = 1) async throws -> (OpenBook, EpubPages, PageTurner) {
        let (openBook, any) = try await open(url, size: size)
        let pages = try XCTUnwrap(any as? EpubPages)
        let turner = pages.view.turner
        (turner.isSeen, turner.isReduced) = ({ _ in true }, { false })
        pages.appearance.columns = columns
        try await wait("laying out") { pages.pageCount > 0 && pages.columns == columns && pages.view.snapshot(of: pages.page) != nil }
        return (openBook, pages, turner)
    }

    private func pdf(_ url: URL, two: Bool = false, size: CGSize = CGSize(width: 600, height: 760)) async throws -> (OpenBook, PDFPages, PageTurner) {
        let (openBook, any) = try await open(url, size: size)
        let pages = try XCTUnwrap(any as? PDFPages)
        let turner = pages.view.turner
        (turner.isSeen, turner.isReduced) = ({ _ in true }, { false })
        pages.appearance.continuous = false
        pages.appearance.twoPages = two
        pages.appearance.fit = .page
        try await Task.sleep(for: .milliseconds(100))
        return (openBook, pages, turner)
    }

    private func ready(_ turner: PageTurner, _ source: any TurnSource) async throws {
        // A page shown meanwhile starts the drawing again
        for _ in 0..<20 {
            turner.drawAhead(after: .zero)
            await turner.finishDrawingAhead()
            let wanted = [true, false].compactMap { source.neighbour(forward: $0) }
            if wanted.allSatisfy(turner.pagesKept.contains) { break }
            try await Task.sleep(for: .milliseconds(50))
        }
        for forward in [true, false] {
            if let page = source.neighbour(forward: forward) { XCTAssertTrue(turner.pagesKept.contains(page), "\(page) of \(turner.pagesKept)") }
        }
        XCTAssertLessThanOrEqual(turner.pagesKept.count, 3, "a few pages only")
    }

    /// Fingers that travel `total` points to the right in `steps` events, `every` seconds apart
    private func swipe(_ turner: PageTurner, _ total: CGFloat, steps: Int = 10, every: Double = 0.05, end: Bool = true, from time: Double = 100) {
        turner.swipe(dx: 0, dy: 0, phase: .began, time: time)
        for i in 1...steps { turner.swipe(dx: total / CGFloat(steps), dy: 0, phase: .changed, time: time + Double(i) * every) }
        if end { turner.swipe(dx: 0, dy: 0, phase: .ended, time: time + Double(steps) * every + 0.01) }
    }

    private func frames(_ turner: PageTurner, _ source: any TurnSource, forward: Bool, _ name: String) async throws {
        try await ready(turner, source)
        let way: CGFloat = forward == source.turnsRightToLeft ? 1 : -1
        let start = source.pageNow
        for t in [0.0, 0.25, 0.5, 0.75, 1] {
            // The drag is never let go past where it turns, only posed
            turner.swipe(dx: 0, dy: 0, phase: .began, time: 0)
            turner.swipe(dx: way * 8, dy: 0, phase: .changed, time: 0.1)
            turner.swipe(dx: way * (CGFloat(t) * 520 - 8), dy: 0, phase: .changed, time: 0.2)
            let shown = try XCTUnwrap(turner.progress, "\(name) has no sheet")
            XCTAssertGreaterThanOrEqual(shown, t - 0.01)
            try save(turner.currentFrame(), "\(name)-\(Int(t * 100))")
            turner.stop()
        }
        XCTAssertEqual(source.pageNow, start)
    }

    // MARK: Turning

    func testDraggingInAnEPUB() async throws {
        let (openBook, pages, turner) = try await epub(english())
        pages.go(toPage: 4)
        try await wait("page 4") { pages.view.snapshot(of: 4) != nil && pages.place.xpointer != nil }
        try await ready(turner, pages)
        let place = pages.place

        // Let go early, slowly: nothing changes
        swipe(turner, -150, every: 0.1, end: false)
        XCTAssertEqual(try XCTUnwrap(turner.progress), 150 / 520, accuracy: 0.05)
        XCTAssertEqual(pages.page, 4, "nothing changes under the finger")
        turner.swipe(dx: 0, dy: 0, phase: .ended, time: 102)
        XCTAssertEqual(pages.page, 4)
        turner.finishAnimating()
        XCTAssertNil(turner.curlView)
        XCTAssertEqual(pages.page, 4)
        XCTAssertEqual(pages.place, place)

        // Past the middle
        try await ready(turner, pages)
        swipe(turner, -400, every: 0.1)
        XCTAssertEqual(pages.page, 5, "at once, the curl is only laid over it")
        turner.finishAnimating()
        try await wait("the sheet to go") { turner.curlView == nil }
        try await wait("the place") { pages.place.xpointer != place.xpointer }

        // A quick flick turns from early on, the other way
        try await ready(turner, pages)
        swipe(turner, 130, steps: 4, every: 0.012)
        XCTAssertEqual(pages.page, 4)
        turner.stop()

        // Back and forth ends where it was
        try await ready(turner, pages)
        turner.swipe(dx: 0, dy: 0, phase: .began, time: 0)
        turner.swipe(dx: -400, dy: 0, phase: .changed, time: 0.5)
        turner.swipe(dx: 380, dy: 0, phase: .changed, time: 1)
        turner.swipe(dx: 0, dy: 0, phase: .ended, time: 1.01)
        XCTAssertEqual(pages.page, 4)
        turner.stop()

        // Vertical scrolling is not for dragging
        XCTAssertFalse(turner.swipe(dx: 0, dy: 0, phase: .began, time: 0))
        XCTAssertFalse(turner.swipe(dx: -3, dy: -20, phase: .changed, time: 0.1))
        XCTAssertFalse(turner.swipe(dx: -200, dy: 0, phase: .changed, time: 0.2), "a gesture stays what it started as")
        XCTAssertNil(turner.curlView)
        openBook.close()
    }

    func testKeysResizingAndClosing() async throws {
        let (openBook, pages, turner) = try await epub(english())
        try await ready(turner, pages)
        pages.nextPage()
        XCTAssertEqual(pages.page, 2)
        XCTAssertNotNil(turner.curlView, "a short curl")
        pages.nextPage()
        XCTAssertEqual(pages.page, 3, "a second press ends it")
        XCTAssertNil(turner.curlView)
        for _ in 0..<10 { pages.nextPage() }
        XCTAssertEqual(pages.page, 13)
        XCTAssertNil(turner.curlView, "fast paging has none")
        pages.previousPage()
        XCTAssertEqual(pages.page, 12)

        // Resizing during a curl
        try await Task.sleep(for: .milliseconds(450))
        try await ready(turner, pages)
        pages.nextPage()
        XCTAssertNotNil(turner.curlView)
        windows.last?.setContentSize(CGSize(width: 700, height: 600))
        windows.last?.layoutIfNeeded()
        XCTAssertNil(turner.curlView)
        let count = pages.pageCount
        try await wait("the new size") { pages.pageCount != count }
        try await ready(turner, pages)
        swipe(turner, -200, end: false)
        XCTAssertNotNil(turner.curlView)
        XCTAssertEqual(turner.curlView?.frame.size, pages.view.bounds.size)

        // Another way of moving ends a drag
        pages.go(toPage: 2)
        XCTAssertNil(turner.curlView)
        XCTAssertEqual(pages.page, 2)

        // Closing during a curl
        try await Task.sleep(for: .milliseconds(450))
        try await wait("page 2") { pages.view.snapshot(of: 2) != nil }
        try await ready(turner, pages)
        pages.nextPage()
        XCTAssertNotNil(turner.curlView)
        openBook.close()
        XCTAssertNil(turner.curlView)
        XCTAssertEqual(turner.pagesKept, [])
    }

    func testNoneAndReducedMotion() async throws {
        let (openBook, pages, turner) = try await epub(english())
        try await ready(turner, pages)
        turner.isReduced = { true }
        pages.nextPage()
        XCTAssertEqual(pages.page, 2)
        XCTAssertNil(turner.curlView)
        turner.isReduced = { false }
        pages.appearance.pageTurn = .none
        try await Task.sleep(for: .milliseconds(450))
        turner.drawAhead(after: .zero)
        await turner.finishDrawingAhead()
        XCTAssertEqual(turner.pagesKept, [], "nothing is drawn ahead")
        swipe(turner, -400)
        XCTAssertNil(turner.curlView)
        pages.nextPage()
        XCTAssertNil(turner.curlView)
        openBook.close()

        // Settings saved before there was the choice
        UserDefaults.standard.set(["paper": "sepia", "continuous": false], forKey: "readerAppearance")
        XCTAssertEqual(Preferences.readerAppearance.pageTurn, .curl)
        XCTAssertEqual(Preferences.readerAppearance.paper, .sepia)
        var new = ReaderAppearance()
        new.pageTurn = .none
        Preferences.readerAppearance = new
        XCTAssertEqual(Preferences.readerAppearance.pageTurn, .none)
    }

    func testRightToLeft() async throws {
        let (openBook, pages, turner) = try await epub(urdu())
        XCTAssertTrue(pages.isRightToLeft)
        pages.go(toPage: 3)
        try await wait("page 3") { pages.view.snapshot(of: 3) != nil }
        try await frames(turner, pages, forward: true, "rtl-forward")
        try await frames(turner, pages, forward: false, "rtl-back")
        try await ready(turner, pages)
        // Forwards, the fingers go to the right
        swipe(turner, 400, every: 0.1)
        XCTAssertEqual(pages.page, 4)
        turner.stop()
        try await wait("page 4") { pages.view.snapshot(of: 4) != nil }
        try await ready(turner, pages)
        swipe(turner, -400, every: 0.1)
        XCTAssertEqual(pages.page, 3)
        openBook.close()
    }

    func testTwoColumns() async throws {
        let (openBook, pages, turner) = try await epub(english(), size: CGSize(width: 1100, height: 760), columns: 2)
        let count = pages.pageCount
        XCTAssertGreaterThan(count, 6)
        pages.nextPage()
        XCTAssertEqual(pages.page, 3, "both columns at once")
        turner.stop()
        pages.previousPage()
        XCTAssertEqual(pages.page, 1)
        turner.stop()
        for _ in 0..<count { pages.nextPage() }
        XCTAssertEqual(pages.page, count, "the end is reached")
        XCTAssertTrue(pages.isAtEnd)
        pages.go(toPage: 3)
        try await wait("page 3") { pages.view.snapshot(of: 3) != nil }
        try await frames(turner, pages, forward: true, "two-forward")
        try await frames(turner, pages, forward: false, "two-back")
        try await ready(turner, pages)
        swipe(turner, -400, every: 0.1)
        XCTAssertEqual(pages.page, 5)
        openBook.close()
    }

    func testPicturesOfTurning() async throws {
        for (paper, name) in [(PaperColor.light, "light"), (.dark, "dark")] {
            let (openBook, pages, turner) = try await epub(english())
            pages.paperColor = paper
            pages.go(toPage: 3)
            try await Task.sleep(for: .milliseconds(300))
            try await wait("page 3") { pages.view.snapshot(of: 3) != nil }
            try await frames(turner, pages, forward: true, "epub-\(name)")
            if paper == .light { try await frames(turner, pages, forward: false, "epub-back") }
            openBook.close()
        }
    }

    /// The pages drawn ahead must be what PDFKit then shows
    func testPDF() async throws {
        let url = try makePDF()
        for two in [false, true] {
            let (openBook, pages, turner) = try await pdf(url, two: two, size: CGSize(width: two ? 1000 : 600, height: 760))
            XCTAssertTrue(pages.canCurl)
            pages.go(toPage: 2)
            try await Task.sleep(for: .milliseconds(100))
            let next = try XCTUnwrap(pages.neighbour(forward: true))
            XCTAssertEqual(next, two ? 4 : 3)
            let predicted = pages.places(two ? [next - 1, next] : [next - 1], atEnd: false)
            try await ready(turner, pages)
            let start = pages.page
            try await frames(turner, pages, forward: true, two ? "pdf-two" : "pdf")
            swipe(turner, -100, every: 0.1)
            XCTAssertEqual(pages.page, start, "let go early")
            turner.stop()
            try await ready(turner, pages)
            swipe(turner, -400, every: 0.1)
            XCTAssertEqual(pages.page, next)
            turner.stop()
            try await Task.sleep(for: .milliseconds(100))
            for (index, box) in predicted {
                let page = try XCTUnwrap(pages.document.page(at: index))
                let real = pages.view.fromTop(page.bounds(for: .cropBox), on: page)
                XCTAssertEqual(box.minX, real.minX, accuracy: 1.5, "page \(index + 1) \(two) \(box) \(real)")
                XCTAssertEqual(box.minY, real.minY, accuracy: 1.5, "page \(index + 1) \(two) \(box) \(real)")
                XCTAssertEqual(box.width, real.width, accuracy: 1.5)
            }
            try save(pages.shownPicture()?.image, "pdf-\(two)-mine")
            // A key: the curl stays on although PDFKit tells of the new page in its own time
            try await ready(turner, pages)
            let before = pages.page
            try await Task.sleep(for: .milliseconds(450))
            pages.nextPage()
            XCTAssertNotEqual(pages.page, before)
            try await Task.sleep(for: .milliseconds(50))
            XCTAssertNotNil(turner.curlView)
            turner.stop()
            let shown = try XCTUnwrap(pages.shownPicture())
            XCTAssertGreaterThan(InkScene(page: shown.image, scale: 2, paper: .white, ink: .black).dropCount, 20)
            pages.appearance.continuous = true
            XCTAssertFalse(pages.canCurl)
            openBook.close()
        }
    }

    // MARK: Finishing

    func testInk() async throws {
        for (paper, name) in [(PaperColor.light, "light"), (.dark, "dark")] {
            let (openBook, pages, _) = try await epub(english(), size: CGSize(width: 520, height: 560))
            pages.paperColor = paper
            try await Task.sleep(for: .milliseconds(300))
            try await wait("the page") { pages.view.snapshot(of: 1) != nil }
            let shown = try XCTUnwrap(pages.shownPicture())
            let scale = CGFloat(shown.image.width) / pages.view.bounds.width
            let scene = InkScene(page: shown.image, scale: scale, paper: paper.background, ink: paper.text)
            XCTAssertGreaterThan(scene.dropCount, 40)
            XCTAssertLessThanOrEqual(scene.dropCount, 1000)
            XCTAssertGreaterThan(scene.line.minY, pages.view.bounds.height * 0.6, "the last line")
            for t in [0.0, 0.25, 0.5, 0.75, 1] {
                let frame = Picture.draw(size: pages.view.bounds.size, scale: scale) { context in
                    context.saveGState()
                    context.translateBy(x: 0, y: pages.view.bounds.height)
                    context.scaleBy(x: 1, y: -1)
                    context.draw(shown.image, in: pages.view.bounds)
                    context.restoreGState()
                    scene.draw(t, in: context)
                }
                try save(frame, "ink-\(name)-\(Int(t * 100))")
            }
            let playing = try XCTUnwrap(FinishInk.play(over: pages, isSeen: { _ in true }, isReduced: false))
            XCTAssertNil(playing.hitTest(CGPoint(x: 100, y: 100)), "clicks go through")
            playing.stop()
            XCTAssertNil(playing.superview)
            XCTAssertNil(FinishInk.play(over: pages, isSeen: { _ in true }, isReduced: true))
            openBook.close()
        }
    }

    // MARK: Opening

    private func render(_ layer: CALayer, size: CGSize) throws -> CGImage? {
        let device = try XCTUnwrap(MTLCreateSystemDefaultDevice())
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: Int(size.width), height: Int(size.height), mipmapped: false)
        descriptor.usage = [.renderTarget, .shaderRead]
        let texture = try XCTUnwrap(device.makeTexture(descriptor: descriptor))
        let queue = try XCTUnwrap(device.makeCommandQueue())
        let renderer = CARenderer(mtlTexture: texture, options: [kCARendererMetalCommandQueue: queue])
        let back = CALayer()
        back.frame = CGRect(origin: .zero, size: size)
        back.backgroundColor = NSColor(white: 0.6, alpha: 1).cgColor
        back.addSublayer(layer)
        renderer.layer = back
        renderer.bounds = back.frame
        CATransaction.flush()
        renderer.beginFrame(atTime: CACurrentMediaTime(), timeStamp: nil)
        renderer.addUpdate(renderer.bounds)
        renderer.render()
        renderer.endFrame()
        let done = try XCTUnwrap(queue.makeCommandBuffer())
        done.commit()
        done.waitUntilCompleted()
        let row = Int(size.width) * 4
        var bytes = [UInt8](repeating: 0, count: row * Int(size.height))
        texture.getBytes(&bytes, bytesPerRow: row, from: MTLRegionMake2D(0, 0, Int(size.width), Int(size.height)), mipmapLevel: 0)
        // Layers have y upwards
        var flipped: [UInt8] = []
        for y in stride(from: Int(size.height) - 1, through: 0, by: -1) { flipped += bytes[y * row..<(y + 1) * row] }
        return Picture.image(Data(flipped), width: Int(size.width), height: Int(size.height))
    }

    func testOpeningScene() async throws {
        let size = CGSize(width: 1100, height: 760)
        let cover = try XCTUnwrap(ReaderOpening.plainCover("The Lantern Road"))
        let (openBook, pages, _) = try await epub(english(), size: CGSize(width: 440, height: 600))
        let shown = try XCTUnwrap(pages.shownPicture())
        for right in [false, true] {
            let from = CGRect(x: right ? 140 : 830, y: 90, width: 126, height: 190)
            let to = CGRect(x: right ? 300 : 340, y: 70, width: 440, height: 630)
            let scene = OpeningScene(size: size, from: from, to: to, cover: cover, paper: .white, spineOnRight: right)
            scene.show(shown.image)
            XCTAssertEqual(scene.pose(0).rect, from)
            XCTAssertEqual(scene.pose(1).rect, to)
            XCTAssertEqual(scene.pose(0).angle, 0)
            for t in [0.0, 0.25, 0.5, 0.75, 1] {
                scene.apply(t)
                try save(render(scene.root, size: size), "open-\(right ? "rtl" : "ltr")-\(Int(t * 100))")
            }
        }
        openBook.close()
    }

    /// A cover that is scrolled away, or not in any window, is no place to grow from
    func testShelfPlaces() async throws {
        let id: Int64 = 424_242
        XCTAssertNil(ReaderOpening.shared.shelfPlace(of: id))
        let window = NSWindow(contentRect: CGRect(x: 100, y: 100, width: 300, height: 300), styleMask: [.titled], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        let scroll = NSScrollView(frame: CGRect(x: 0, y: 0, width: 300, height: 300))
        let content = NSView(frame: CGRect(x: 0, y: 0, width: 300, height: 2000))
        scroll.documentView = content
        window.contentView = scroll
        window.orderFront(nil)
        windows.append(window)
        let anchor = ShelfAnchorView(frame: CGRect(x: 20, y: 20, width: 126, height: 190))
        anchor.id = id
        content.addSubview(anchor)
        ReaderOpening.shared.add(anchor)
        content.scroll(CGPoint(x: 0, y: 0))
        if window.isOnActiveSpace { XCTAssertEqual(ReaderOpening.shared.shelfPlace(of: id)?.rect.size, CGSize(width: 126, height: 190)) }
        content.scroll(CGPoint(x: 0, y: 1000))
        XCTAssertNil(ReaderOpening.shared.shelfPlace(of: id), "scrolled away")
        content.scroll(CGPoint(x: 0, y: 0))
        window.orderOut(nil)
        XCTAssertNil(ReaderOpening.shared.shelfPlace(of: id), "hidden")
    }

    func testTheSealOnTheShelf() async throws {
        let core = try XCTUnwrap(model.core)
        var ids: [Int64] = []
        for url in [try english(), try urdu(), try makePDF()] { ids.append(try core.add(file: url.path).bookId) }
        for id in ids.prefix(2) { _ = try core.setReadingStatus(id: id, status: .finished) }
        await model.reload()
        try save(Picture.draw(size: CGSize(width: 40, height: 40), scale: 8) { FinishedSeal.draw(in: $0, rect: CGRect(x: 0, y: 0, width: 40, height: 40)) }, "seal")
        guard environment["PICTURES"] != nil else { return }
        for (scheme, name) in [(ColorScheme.light, "light"), (.dark, "dark")] {
            let view = BookGrid(books: model.books).environment(model).frame(width: 560, height: 320)
                .background(Color(nsColor: .windowBackgroundColor))
            let host = NSHostingView(rootView: view)
            let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 560, height: 320), styleMask: [.titled], backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.appearance = NSAppearance(named: scheme == .dark ? .darkAqua : .aqua)
            window.contentView = host
            window.orderBack(nil)
            windows.append(window)
            try await Task.sleep(for: .milliseconds(700))
            let bitmap = try XCTUnwrap(host.bitmapImageRepForCachingDisplay(in: host.bounds))
            host.cacheDisplay(in: host.bounds, to: bitmap)
            try save(bitmap.cgImage, "shelf-\(name)")
        }
    }
}
