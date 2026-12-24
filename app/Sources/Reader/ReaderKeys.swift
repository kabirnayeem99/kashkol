import SwiftUI

enum ReaderKey: Equatable {
    case nextPage, previousPage, nextScreen, previousScreen, first, last, nextChapter, previousChapter, larger, copy, escape

    init?(code: UInt16, modifiers: NSEvent.ModifierFlags, characters: String = "", isRightToLeft: Bool, scrolls: Bool) {
        let modifiers = modifiers.intersection([.command, .shift, .option, .control])
        switch (code, modifiers) {
        case (123, []): self = isRightToLeft ? .nextPage : .previousPage
        case (124, []): self = isRightToLeft ? .previousPage : .nextPage
        case (125, []) where !scrolls: self = .nextPage
        case (126, []) where !scrolls: self = .previousPage
        case (49, []), (121, []): self = .nextScreen
        case (49, .shift), (116, []): self = .previousScreen
        case (115, []): self = .first
        case (119, []): self = .last
        case (123, .option): self = isRightToLeft ? .nextChapter : .previousChapter
        case (124, .option): self = isRightToLeft ? .previousChapter : .nextChapter
        case (53, []): self = .escape
        // The plus without Shift. With it, the menu has it.
        case (_, .command) where characters == "=": self = .larger
        case (_, .command) where characters == "c": self = .copy
        default: return nil
        }
    }
}

struct ReaderWindowHook: NSViewRepresentable {
    let key: (NSEvent) -> Bool
    let closed: () -> Void

    func makeNSView(context: Context) -> HookView { HookView() }

    func updateNSView(_ view: HookView, context: Context) { (view.key, view.closed) = (key, closed) }

    final class HookView: NSView {
        var key: (NSEvent) -> Bool = { _ in false }
        var closed: () -> Void = {}
        private var monitor: Any?
        private var observers: [NSObjectProtocol] = []

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewWillMove(toWindow newWindow: NSWindow?) {
            super.viewWillMove(toWindow: newWindow)
            stop()
        }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window else { return }
            restoreSize(of: window)
            monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
                guard let self, let window = self.window, event.window === window, window.attachedSheet == nil,
                      !(window.firstResponder is NSText) else { return event }
                return key(event) ? nil : event
            }
            let center = NotificationCenter.default
            observers = [
                center.addObserver(forName: NSWindow.willCloseNotification, object: window, queue: .main) { [weak self] _ in
                    MainActor.assumeIsolated { self?.closed() }
                },
                center.addObserver(forName: NSWindow.didEndLiveResizeNotification, object: window, queue: .main) { [weak window] _ in
                    MainActor.assumeIsolated {
                        guard let window, !window.styleMask.contains(.fullScreen) else { return }
                        Preferences.readerWindowSize = window.frame.size
                    }
                },
            ]
        }

        /// Where a new reader window goes: the size it had, about where it is
        static func frame(for window: NSWindow) -> CGRect {
            guard let screen = window.screen ?? .main else { return window.frame }
            let area = screen.visibleFrame
            var frame = window.frame
            let size = Preferences.readerWindowSize
            frame.size = CGSize(width: min(size.width, area.width), height: min(size.height, area.height))
            frame.origin.x = min(max(window.frame.midX - frame.width / 2, area.minX), area.maxX - frame.width)
            frame.origin.y = min(max(window.frame.maxY - frame.height, area.minY), area.maxY - frame.height)
            return frame
        }

        private func restoreSize(of window: NSWindow) {
            window.isRestorable = false
            let frame = Self.frame(for: window)
            // SwiftUI sets its own size after this
            DispatchQueue.main.async { window.setFrame(frame, display: true) }
        }

        private func stop() {
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
            observers.forEach(NotificationCenter.default.removeObserver)
            observers = []
        }
    }
}
