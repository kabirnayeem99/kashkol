import SwiftUI

struct ShelfSettings: View {
    @AppStorage("showWear") private var showWear = true

    var body: some View {
        Section("Covers") {
            Toggle("Show wear and dust on covers", isOn: $showWear)
        }
    }
}

extension View {
    /// Drawn over a cover; the picture file is never changed
    func wear(_ book: Book, in folder: URL?) -> some View {
        overlay { if let folder { WearOverlay(book: book, folder: folder) } }
    }
}

extension Book {
    /// 0 for a book as new, to 3 for one read to pieces
    var wearLevel: Int {
        var use = (progress ?? 0) / 100
        if status == .finished { use = max(use, 1) }
        use += Double(min(highlightCount, 40)) / 40 * 0.8
        return use < 0.1 ? 0 : use < 0.6 ? 1 : use < 1.2 ? 2 : 3
    }

    private static let rightToLeftLanguages: Set = ["ur", "urd", "ar", "ara", "fa", "fas", "per", "he", "heb", "ps", "pus", "sd", "snd", "ug", "uig"]

    var isRightToLeft: Bool {
        if let first = languages.first, Self.rightToLeftLanguages.contains(first.lowercased()) { return true }
        let letter = title.unicodeScalars.first { $0.properties.isAlphabetic }
        return letter.map { (0x590...0x8FF).contains($0.value) || (0xFB1D...0xFEFF).contains($0.value) } ?? false
    }
}

/// As few views as can be: there is one of these on every cover scrolled into sight
struct WearOverlay: View {
    let book: Book
    let folder: URL

    var body: some View {
        let dust = ShelfDust.shared.level(of: book, in: folder)
        let worn = book.wearLevel
        // Wear and dust are one picture, so that a cover has one layer more and no more
        if worn > 0 || dust > 0, let image = WearArt.cover(
            worn: worn, dust: dust, rightToLeft: worn > 0 && book.isRightToLeft, variant: WearArt.variant(book.uuid)
        ) {
            let picture = Image(decorative: image, scale: 1).resizable().allowsHitTesting(false)
            if dust > 0 {
                picture.modifier(SwipeTarget(id: book.uuid) { direction in ShelfDust.shared.blow([book], in: folder, direction: direction) })
            } else {
                picture
            }
        }
        if let blowing = ShelfDust.shared.blowing[book.uuid], Date.now.timeIntervalSince(blowing.start) < 0.4 {
            BlowingDust(blowing: blowing, variant: WearArt.variant(book.uuid)).allowsHitTesting(false).accessibilityHidden(true)
        }
    }
}

/// A few textures composed once, chosen for each book by its uuid
@MainActor
enum WearArt {
    static let variants = 4
    static let width = 240, height = 360
    private static var made: [Int: CGImage] = [:]

    nonisolated static func variant(_ uuid: String) -> Int {
        Int(uuid.utf8.reduce(UInt64(0xcbf2_9ce4_8422_2325)) { ($0 ^ UInt64($1)) &* 0x100_0000_01b3 } % 4)
    }

    static func worn(_ level: Int, rightToLeft: Bool, variant: Int) -> CGImage {
        cached(level * 100 + (rightToLeft ? 10 : 0) + variant) { wornTexture(level, rightToLeft: rightToLeft, seed: variant) }
    }

    static func dust(_ level: Int, variant: Int) -> CGImage {
        cached(1000 + level * 10 + variant) { dustTexture(level, seed: variant) }
    }

    static func cover(worn level: Int, dust amount: Int, rightToLeft: Bool, variant: Int) -> CGImage? {
        guard amount > 0 else { return level > 0 ? worn(level, rightToLeft: rightToLeft, variant: variant) : nil }
        guard level > 0 else { return dust(amount, variant: variant) }
        return cached(2000 + amount * 1000 + level * 100 + (rightToLeft ? 10 : 0) + variant) {
            let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                                    space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
            let all = CGRect(x: 0, y: 0, width: width, height: height)
            context.draw(worn(level, rightToLeft: rightToLeft, variant: variant), in: all)
            context.draw(dust(amount, variant: variant), in: all)
            return context.makeImage()!
        }
    }

    private static func cached(_ key: Int, _ make: () -> CGImage) -> CGImage {
        if let image = made[key] { return image }
        let image = make()
        made[key] = image
        return image
    }

    private static func random(_ x: Int, _ y: Int, _ seed: Int) -> Double {
        var n = UInt64(truncatingIfNeeded: x &* 374_761_393 &+ y &* 668_265_263 &+ seed &* 2_246_822_519)
        n = (n ^ (n >> 13)) &* 1_274_126_177
        return Double((n ^ (n >> 16)) & 0xffff) / 65535
    }

    /// Smooth noise from 0 to 1 with features about `cell` pixels wide
    private static func noise(_ x: Double, _ y: Double, _ cell: Double, _ seed: Int) -> Double {
        let (u, v) = (x / cell, y / cell)
        let (i, j) = (Int(u.rounded(.down)), Int(v.rounded(.down)))
        let (s, t) = (smooth(0, 1, u - Double(i)), smooth(0, 1, v - Double(j)))
        let top = random(i, j, seed) * (1 - s) + random(i + 1, j, seed) * s
        let bottom = random(i, j + 1, seed) * (1 - s) + random(i + 1, j + 1, seed) * s
        return top * (1 - t) + bottom * t
    }

    /// Colours laid over one another, the cover's rounded corners left free
    private static func texture(_ paint: (Double, Double, (Double, Double, Double, Double) -> Void) -> Void) -> CGImage {
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        let radius = 7.0
        for y in 0..<height {
            for x in 0..<width {
                let (px, py) = (Double(x) + 0.5, Double(y) + 0.5)
                let cx = max(radius - px, px - (Double(width) - radius), 0), cy = max(radius - py, py - (Double(height) - radius), 0)
                let inside = max(0, min(1, radius - hypot(cx, cy) + 0.5))
                var (r, g, b, a) = (0.0, 0.0, 0.0, 0.0)
                paint(px, py) { cr, cg, cb, ca in
                    let k = max(0, min(1, ca))
                    (r, g, b, a) = (cr * k + r * (1 - k), cg * k + g * (1 - k), cb * k + b * (1 - k), k + a * (1 - k))
                }
                let i = (y * width + x) * 4
                bytes[i] = UInt8(r * inside * 255)
                bytes[i + 1] = UInt8(g * inside * 255)
                bytes[i + 2] = UInt8(b * inside * 255)
                bytes[i + 3] = UInt8(a * inside * 255)
            }
        }
        return BowlView.image(bytes, width: width, height: height)!
    }

    private static func wornTexture(_ level: Int, rightToLeft: Bool, seed: Int) -> CGImage {
        let strength = Double(level) / 3
        let (w, h) = (Double(width), Double(height))
        return texture { x, y, lay in
            let edge = min(x, w - x, y, h - y)
            let corner = min(hypot(x, y), hypot(w - x, y), hypot(x, h - y), hypot(w - x, h - y))
            let rough = noise(x, y, 7, seed) * 0.6 + noise(x, y, 2.5, seed + 9) * 0.4
            let patch = noise(x, y, 45, seed + 3)
            // Lighter edges, more where they were patchy to begin with, most at the corners
            let reach = (3.5 + 6 * strength) * (0.25 + 1.5 * rough * patch)
            lay(0.94, 0.89, 0.77, smooth(reach, 0, edge) * (0.35 + 0.4 * strength) * (0.5 + rough))
            let turned = (13 + 17 * strength) * (0.35 + 1.3 * rough)
            lay(0.93, 0.87, 0.74, smooth(turned, turned * 0.25, corner) * (0.3 + 0.45 * strength) * smooth(0.2, 0.7, rough + patch * 0.3))
            // The crease where the cover has been folded back, beside the spine
            let from = rightToLeft ? w - x : x
            let line = 13 + 1.5 * noise(0, y, 40, seed + 5)
            let worn = 0.45 + 0.55 * noise(0, y, 17, seed + 7)
            lay(0.1, 0.06, 0.03, smooth(2.2, 0.4, abs(from - line)) * (0.10 + 0.20 * strength) * worn)
            lay(1, 0.96, 0.87, smooth(2.0, 0.3, abs(from - line - 2.6)) * (0.12 + 0.28 * strength) * worn)
        }
    }

    private static func dustTexture(_ level: Int, seed: Int) -> CGImage {
        let strength = 0.4 + 0.2 * Double(level - 1)
        return texture { x, y, lay in
            let down = y / Double(height)
            let settled = 0.25 + 0.75 * pow(1 - down, 1.8)
            let uneven = 0.45 + 1.1 * (noise(x, y, 55, seed) * 0.65 + noise(x, y, 14, seed + 1) * 0.35)
            lay(0.66, 0.62, 0.55, 0.34 * strength * settled * uneven)
            // Fluff collected along the top
            lay(0.72, 0.69, 0.62, smooth(13 * noise(x, 0, 23, seed + 2) + 3, 0, y) * 0.5 * strength)
            // What makes it powder and not a veil
            lay(0.86, 0.83, 0.76, 0.16 * strength * settled * uneven * random(Int(x), Int(y), seed + 14))
            // A few larger specks: at most one to a cell of five pixels
            let (i, j) = (Int(x / 5), Int(y / 5))
            if random(i, j, seed + 4) < 0.07 * settled * uneven {
                let cx = (Double(i) + 0.2 + 0.6 * random(i, j, seed + 8)) * 5, cy = (Double(j) + 0.2 + 0.6 * random(i, j, seed + 10)) * 5
                let size = 0.4 + 0.7 * pow(random(i, j, seed + 12), 2)
                let light = random(i, j, seed + 6) > 0.4
                lay(light ? 0.9 : 0.42, light ? 0.87 : 0.38, light ? 0.79 : 0.32, smooth(size + 0.7, size - 0.5, hypot(x - cx, y - cy)) * 0.4 * strength)
            }
        }
    }
}

/// The grains on their way off the cover, at a progress from 0 to 1
struct DustGrains: View {
    let progress: Double
    let direction: Double
    let variant: Int
    /// Room around the cover for the grains to fly into
    static let margin: CGFloat = 60

    var body: some View {
        Canvas { context, size in
            let cover = CGSize(width: size.width - 2 * Self.margin, height: size.height - 2 * Self.margin)
            var random = SeededRandom(seed: UInt64(variant) &+ 1)
            let fade = pow(max(0, 1 - progress), 1.1)
            for index in 0..<260 {
                let x = Double.random(in: 0...1, using: &random), y = pow(Double.random(in: 0...1, using: &random), 1.5)
                let speed = Double.random(in: 40...150, using: &random), rise = Double.random(in: -28...20, using: &random)
                // The side the breath comes from leaves first
                let late = 0.3 * (direction > 0 ? x : 1 - x)
                let t = max(0, progress - late * 0.5) / (1 - late * 0.5)
                let at = CGPoint(x: Self.margin + x * cover.width + direction * speed * t * (0.4 + t),
                                 y: Self.margin + y * cover.height + rise * t)
                let side = (index % 9 == 0 ? 1.9 : 1.1) * (1 - 0.4 * t)
                let colour = index % 3 == 0 ? Color(red: 0.45, green: 0.40, blue: 0.33) : Color(red: 0.80, green: 0.76, blue: 0.67)
                let grain = CGRect(x: at.x, y: at.y, width: side * (1 + 1.6 * t), height: side)
                context.fill(Path(ellipseIn: grain), with: .color(colour.opacity(0.65 * fade)))
            }
        }
        .padding(-Self.margin)
    }
}

private struct SeededRandom: RandomNumberGenerator {
    var seed: UInt64
    mutating func next() -> UInt64 {
        seed &+= 0x9e37_79b9_7f4a_7c15
        var z = seed
        z = (z ^ (z >> 30)) &* 0xbf58_476d_1ce4_e5b9
        z = (z ^ (z >> 27)) &* 0x94d0_49bb_1331_11eb
        return z ^ (z >> 31)
    }
}

/// The cover as it is while the dust leaves it
struct BlownCover: View {
    let progress: Double
    let direction: Double
    let level: Int
    let variant: Int

    var body: some View {
        ZStack {
            Image(decorative: WearArt.dust(level, variant: variant), scale: 1).resizable()
                .opacity(max(0, 1 - progress * 2.2))
                .offset(x: direction * 14 * progress)
            DustGrains(progress: progress, direction: direction, variant: variant)
        }
    }
}

private struct BlowingDust: View {
    let blowing: ShelfDust.Blowing
    let variant: Int
    @State private var faded = false

    var body: some View {
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            Image(decorative: WearArt.dust(blowing.level, variant: variant), scale: 1).resizable()
                .opacity(faded ? 0 : 1)
                .onAppear { withAnimation(.easeOut(duration: 0.25)) { faded = true } }
        } else {
            TimelineView(.animation) { context in
                BlownCover(progress: min(1, context.date.timeIntervalSince(blowing.start) / 0.4),
                           direction: blowing.direction, level: blowing.level, variant: variant)
            }
        }
    }
}

/// Tells a sideways swipe of two fingers from scrolling
struct SwipeGesture {
    private var across: CGFloat = 0, along: CGFloat = 0
    private var told = false

    /// +1 or -1 once, when the fingers have clearly gone right or left
    mutating func feed(dx: CGFloat, dy: CGFloat, phase: NSEvent.Phase, natural: Bool) -> Double? {
        if phase.contains(.began) { self = SwipeGesture() }
        guard phase.contains(.began) || phase.contains(.changed), !told else { return nil }
        across += natural ? dx : -dx
        along += abs(dy)
        guard abs(across) > 40, abs(across) > 2 * along else { return nil }
        told = true
        return across > 0 ? 1 : -1
    }
}

/// Where the dusty covers lie in the grid. One view under the whole grid watches for swipes,
/// as a view of the system on every dusty cover made scrolling slower.
@MainActor
enum SwipeTargets {
    nonisolated static let space = "covers"
    static var all: [String: (frame: CGRect, swiped: (Double) -> Void)] = [:]

    static func at(_ point: CGPoint) -> ((Double) -> Void)? {
        all.values.first { $0.frame.contains(point) }?.swiped
    }
}

struct SwipeTarget: ViewModifier {
    let id: String
    let swiped: (Double) -> Void

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(SwipeTargets.space)) } action: { SwipeTargets.all[id] = ($0, swiped) }
            .onDisappear { SwipeTargets.all[id] = nil }
    }
}

extension View {
    /// For the grid: lets two fingers blow the dust off its covers. Scroll events are always passed on.
    func blowsDustBySwipe() -> some View {
        background(SwipeWatch()).coordinateSpace(.named(SwipeTargets.space))
    }
}

struct SwipeWatch: NSViewRepresentable {
    func makeNSView(context: Context) -> Watcher { Watcher() }
    func updateNSView(_ view: Watcher, context: Context) {}

    final class Watcher: NSView {
        private var monitor: Any?
        private var gesture = SwipeGesture()
        private var target: ((Double) -> Void)?

        override var isFlipped: Bool { true }
        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func viewDidMoveToWindow() {
            if window == nil {
                monitor.map(NSEvent.removeMonitor)
                monitor = nil
            } else if monitor == nil {
                monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { [weak self] event in
                    self?.watch(event)
                    return event
                }
            }
        }

        private func watch(_ event: NSEvent) {
            // A mouse wheel has no phase, and the coasting after a swipe only a momentum phase
            guard !event.phase.isEmpty, event.window === window else { return }
            if event.phase.contains(.began) {
                let point = convert(event.locationInWindow, from: nil)
                target = visibleRect.contains(point) ? SwipeTargets.at(point) : nil
            }
            if let direction = gesture.feed(dx: event.scrollingDeltaX, dy: event.scrollingDeltaY, phase: event.phase,
                                            natural: event.isDirectionInvertedFromDevice) {
                target?(direction)
            }
        }
    }
}
