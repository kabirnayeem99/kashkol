import AppKit
import PDFKit
import SwiftUI

/// Where the covers are on screen, for the animation that opens and closes a book
@MainActor
final class ReaderOpening {
    static let shared = ReaderOpening()

    static let seconds = 0.4
    static let fade = 0.09

    private let anchors = NSHashTable<ShelfAnchorView>.weakObjects()
    private var fromShelf: (id: Int64, at: Date)?
    private var running: (window: NSWindow?, overlay: NSWindow, monitor: Any?)?
    private var open: [Int64: WeakWindow] = [:]
    var isReduced: () -> Bool = { Motion.isReduced }

    private struct WeakWindow { weak var window: NSWindow? }

    func add(_ anchor: ShelfAnchorView) { anchors.add(anchor) }

    /// Said right before a book is opened by clicking it on the shelf
    func willOpenFromShelf(_ id: Int64) {
        guard open[id]?.window?.isVisible != true else { return }
        fromShelf = (id, .now)
    }

    /// The cover's place on screen, nil unless all of it can be seen
    func shelfPlace(of id: Int64) -> (rect: CGRect, window: NSWindow)? {
        for anchor in anchors.allObjects where anchor.id == id {
            guard let window = anchor.window, window.isVisible, !window.isMiniaturized, window.isOnActiveSpace,
                  !window.styleMask.contains(.fullScreen), !anchor.isHiddenOrHasHiddenAncestor else { continue }
            let bounds = anchor.cover
            let seen = anchor.visibleRect.intersection(bounds)
            guard bounds.width > 4, bounds.height > 4, seen.width * seen.height > 0.9 * bounds.width * bounds.height else { continue }
            return (window.convertToScreen(anchor.convert(bounds, to: nil)), window)
        }
        return nil
    }

    /// A reader window has been made and is not yet on screen. The animation starts
    /// here and now, as the render server can carry it on while the book loads.
    func appeared(_ window: NSWindow, id: Int64, book: @MainActor () -> Book?, session: @escaping @MainActor () -> ReaderSession?) {
        let wanted = fromShelf.map { $0.id == id && $0.at.timeIntervalSinceNow > -2 } ?? false
        fromShelf = nil
        open[id] = WeakWindow(window: window)
        finish()
        window.animationBehavior = .none
        // Not quite nothing, so that it still takes clicks
        window.alphaValue = 0.001
        let frame = ReaderWindowHook.HookView.frame(for: window)
        var overlay: NSWindow?
        if wanted, !isReduced(), !window.styleMask.contains(.fullScreen), let place = shelfPlace(of: id), !place.window.styleMask.contains(.fullScreen),
           let book = book(), Self.opensHere(book), let screen = window.screen ?? place.window.screen, let cover = coverImage(book) {
            overlay = swingOpen(window, to: frame, on: screen, book: book, cover: cover, from: place.rect, session: session)
        }
        DispatchQueue.main.async { [self] in
            // SwiftUI sets its own size after this
            window.setFrame(frame, display: true)
            if overlay == nil { fadeIn(window) }
        }
        // Whatever goes wrong, the window is not to stay unseen
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) { [weak window] in window?.alphaValue = 1 }
    }

    /// A locked or damaged PDF has a question or a message to show, not pages
    static func opensHere(_ book: Book) -> Bool {
        guard let file = book.fileToRead, readerFormats.contains(file.format) else { return false }
        guard file.format == "pdf" else { return true }
        return PDFDocument(url: URL(fileURLWithPath: file.path)).map { !$0.isLocked && $0.pageCount > 0 } ?? false
    }

    private func fadeIn(_ window: NSWindow) {
        NSAnimationContext.runAnimationGroup { context in
            context.duration = isReduced() ? 0.12 : 0.2
            window.animator().alphaValue = 1
        }
    }

    private func swingOpen(
        _ window: NSWindow, to frame: CGRect, on screen: NSScreen, book: Book, cover: CGImage, from: CGRect,
        session: @escaping @MainActor () -> ReaderSession?
    ) -> NSWindow {
        let overlay = Self.overlay(on: screen)
        let scene = scene(overlay, to: frame, book: book, cover: cover, from: from, pages: nil)
        scene.apply(0)
        overlay.orderFront(nil)
        running = (window, overlay, watch())
        scene.animate(seconds: Self.seconds, backwards: false) { [weak self] in
            guard let self, running?.overlay === overlay else { return }
            window.alphaValue = 1
            NSAnimationContext.runAnimationGroup { context in
                context.duration = Self.fade
                overlay.animator().alphaValue = 0
            } completionHandler: {
                MainActor.assumeIsolated { if self.running?.overlay === overlay { self.finish() } }
            }
        }
        CATransaction.flush()
        // The page goes onto the paper as soon as there is one
        Task {
            while running?.overlay === overlay {
                let now = session()
                switch now?.phase {
                case .locked, .failed, .elsewhere: return finish()
                default: break
                }
                if let pages = now?.pages {
                    if let pages = pages as? EpubPages, pages.view.problem != nil { return finish() }
                    if let shown = Self.shown(pages, in: window) { return scene.show(shown) }
                }
                try? await Task.sleep(for: .milliseconds(15))
            }
        }
        return overlay
    }

    /// The window is closing: the same backwards, or a plain fade
    func closing(_ window: NSWindow, id: Int64, session: ReaderSession?) {
        open[id] = nil
        finish()
        // Quitting, or nothing to go back to
        guard window.isVisible, window.alphaValue > 0.5, window.occlusionState.contains(.visible), window.isOnActiveSpace,
              let screen = window.screen, NSApp.windows.contains(where: { $0 !== window && $0.isVisible && $0.canBecomeMain }) else { return }
        window.animationBehavior = .none
        let overlay = Self.overlay(on: screen)
        let place = isReduced() || window.styleMask.contains(.fullScreen) ? nil : shelfPlace(of: id)
        if let place, let book = session?.book, let cover = coverImage(book) {
            let scene = scene(overlay, to: window.frame, book: book, cover: cover, from: place.rect, pages: session?.pages)
            if let shown = Self.shown(session?.pages, in: window) { scene.show(shown) }
            scene.apply(1)
            overlay.orderFront(nil)
            running = (nil, overlay, watch())
            scene.animate(seconds: Self.seconds, backwards: true) { [weak self] in
                if self?.running?.overlay === overlay { self?.finish() }
            }
        } else {
            guard let shown = Self.shown(session?.pages, in: window) else { return }
            let root = CALayer()
            let page = CALayer()
            page.frame = window.frame.offsetBy(dx: -screen.frame.minX, dy: -screen.frame.minY)
            page.backgroundColor = paper(session?.pages).cgColor
            page.cornerRadius = 8
            page.contents = shown
            page.masksToBounds = true
            root.addSublayer(page)
            overlay.contentView?.layer?.addSublayer(root)
            overlay.orderFront(nil)
            running = (nil, overlay, watch())
            NSAnimationContext.runAnimationGroup { context in
                context.duration = isReduced() ? 0.12 : 0.2
                overlay.animator().alphaValue = 0
            } completionHandler: {
                MainActor.assumeIsolated { if self.running?.overlay === overlay { self.finish() } }
            }
        }
    }

    /// Ends whatever is moving, leaving the windows as they should be
    func finish() {
        guard let running else { return }
        self.running = nil
        running.window?.alphaValue = 1
        if let monitor = running.monitor { NSEvent.removeMonitor(monitor) }
        running.overlay.orderOut(nil)
    }

    private func watch() -> Any? {
        NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .leftMouseDown, .rightMouseDown, .scrollWheel]) { [weak self] event in
            self?.finish()
            return event
        }
    }

    /// Small enough to read at once, so that nothing waits for it
    private func coverImage(_ book: Book) -> CGImage? {
        let options = [
            kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 800,
        ] as CFDictionary
        let source = book.cover.flatMap { CGImageSourceCreateWithURL(URL(fileURLWithPath: $0) as CFURL, nil) }
        return source.flatMap { CGImageSourceCreateThumbnailAtIndex($0, 0, options) } ?? Self.plainCover(book.title)
    }

    /// For books without one, like the grey board on the shelf
    static func plainCover(_ title: String) -> CGImage? {
        let size = CGSize(width: 200, height: 300)
        return Picture.draw(size: size, scale: 2) { context in
            context.setFillColor(NSColor(srgbRed: 0.55, green: 0.5, blue: 0.43, alpha: 1).cgColor)
            context.fill(CGRect(origin: .zero, size: size))
            let style = NSMutableParagraphStyle()
            style.alignment = .center
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: true)
            (title as NSString).draw(in: CGRect(x: 16, y: 90, width: 168, height: 150), withAttributes: [
                .font: NSFont.systemFont(ofSize: 18, weight: .medium), .foregroundColor: NSColor.white, .paragraphStyle: style,
            ])
            NSGraphicsContext.restoreGraphicsState()
        }
    }

    private func paper(_ pages: (any ReaderPages)?) -> NSColor {
        (pages?.paperColor ?? Preferences.readerAppearance.paper.color).background
    }

    /// The open window as it will look, as far as that is its pages on paper
    static func shown(_ pages: (any ReaderPages)?, in window: NSWindow) -> CGImage? {
        guard let pages, let source = pages as? any TurnSource, source.turnView.window === window, let picture = source.shownPicture() else { return nil }
        let view = source.turnView
        let size = window.frame.size
        let rect = view.convert(view.bounds, to: nil)
        return Picture.draw(size: size, scale: window.backingScaleFactor) { context in
            context.setFillColor(pages.paperColor.background.cgColor)
            context.fill(CGRect(origin: .zero, size: size))
            context.translateBy(x: rect.minX, y: size.height - rect.minY)
            context.scaleBy(x: 1, y: -1)
            context.draw(picture.image, in: CGRect(origin: .zero, size: rect.size))
        }
    }

    private func scene(_ overlay: NSWindow, to frame: CGRect, book: Book, cover: CGImage, from: CGRect, pages: (any ReaderPages)?) -> OpeningScene {
        let origin = overlay.frame.origin
        let scene = OpeningScene(
            size: overlay.frame.size, from: from.offsetBy(dx: -origin.x, dy: -origin.y), to: frame.offsetBy(dx: -origin.x, dy: -origin.y),
            cover: cover, paper: paper(pages),
            spineOnRight: pages?.isRightToLeft ?? EpubScript(languages: book.languages, title: book.title).isRightToLeft
        )
        overlay.contentView?.layer?.addSublayer(scene.root)
        return scene
    }

    /// A clear window over the whole screen that lets every click through
    private static func overlay(on screen: NSScreen) -> NSWindow {
        let window = NSPanel(contentRect: screen.frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = false
        window.ignoresMouseEvents = true
        window.animationBehavior = .none
        window.level = .floating
        window.collectionBehavior = [.transient, .ignoresCycle, .fullScreenAuxiliary]
        let view = NSView(frame: CGRect(origin: .zero, size: screen.frame.size))
        view.wantsLayer = true
        window.contentView = view
        return window
    }
}

/// Marks where a book's cover is
struct ShelfAnchor: NSViewRepresentable {
    let id: Int64
    /// A row of the list has no cover: a small one is made at its start
    var isRow = false

    func makeNSView(context: Context) -> ShelfAnchorView {
        let view = ShelfAnchorView()
        ReaderOpening.shared.add(view)
        return view
    }

    func updateNSView(_ view: ShelfAnchorView, context: Context) { (view.id, view.isRow) = (id, isRow) }
}

final class ShelfAnchorView: NSView {
    var id: Int64 = 0
    var isRow = false

    var cover: CGRect { isRow ? CGRect(x: bounds.minX, y: bounds.minY, width: min(bounds.width, bounds.height * 2 / 3), height: bounds.height) : bounds }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

/// In the reader window from the first moment, before it is on screen
struct OpeningHook: NSViewRepresentable {
    let id: Int64
    let book: @MainActor () -> Book?
    let session: @MainActor () -> ReaderSession?

    func makeNSView(context: Context) -> HookView { HookView() }

    func updateNSView(_ view: HookView, context: Context) { (view.id, view.book, view.session) = (id, book, session) }

    final class HookView: NSView {
        var id: Int64 = 0
        var book: @MainActor () -> Book? = { nil }
        var session: @MainActor () -> ReaderSession? = { nil }
        private var observer: NSObjectProtocol?
        private var hasAppeared = false

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let observer { NotificationCenter.default.removeObserver(observer) }
            observer = nil
            guard let window, ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil else { return }
            observer = NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: window, queue: .main) { [weak self, weak window] _ in
                MainActor.assumeIsolated {
                    if let self, let window { ReaderOpening.shared.closing(window, id: self.id, session: self.session()) }
                }
            }
            // The first time only: a window moved between tabs is not opening
            guard !hasAppeared else { return }
            hasAppeared = true
            ReaderOpening.shared.appeared(window, id: id, book: { [weak self] in self?.book() }) { [weak self] in self?.session() }
        }
    }
}

extension AppModel {
    /// By a click on the shelf, so that the book can come from its cover
    func openFromShelf(_ books: [Book]) { books.prefix(5).forEach(openFromShelf) }

    func openFromShelf(_ book: Book) {
        ReaderOpening.shared.willOpenFromShelf(book.id)
        openBook(book)
    }
}
