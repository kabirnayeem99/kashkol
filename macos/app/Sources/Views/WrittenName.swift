import SwiftUI

/// The centre line of one stroke of the name, in the pixels of name-ink.png
struct PenStroke {
    let points: [CGPoint]
    /// Half the width of the pen here, to tell close strokes apart
    let nib: CGFloat

    init(_ nib: CGFloat, _ points: [(CGFloat, CGFloat)]) {
        self.nib = nib
        self.points = points.map { CGPoint(x: $0.0, y: $0.1) }
    }

    /// The word as a pen writes it: the body from the right, the lam, then the marks
    static let name: [PenStroke] = [
        // کشک: down the first kaf, through the teeth of the sheen, up the second kaf
        PenStroke(19, [(511, 109), (501, 124), (492, 162), (485, 212), (477, 244), (464, 262), (449, 267), (437, 263), (428, 278), (415, 283),
                       (408, 274), (398, 283), (385, 291), (373, 285), (352, 304), (335, 316), (318, 319), (306, 309),
                       (302, 280), (302, 245), (305, 208), (309, 188), (317, 176)]),
        // back down to the waw, its head and its tail
        PenStroke(18, [(302, 240), (297, 285), (283, 309), (268, 317)]),
        PenStroke(20, [(272, 320), (260, 297), (246, 290), (235, 298), (229, 316), (229, 330), (240, 336), (255, 330), (270, 321)]),
        PenStroke(22, [(268, 326), (258, 352), (244, 372), (230, 380), (216, 383), (201, 385)]),
        // ل
        PenStroke(18, [(179, 176), (169, 205), (167, 250), (169, 300), (170, 345), (164, 385), (150, 410), (125, 435), (95, 450),
                       (65, 456), (38, 445), (21, 420), (17, 390), (21, 360), (30, 335), (39, 320)]),
        // the slash of the first kaf
        PenStroke(17, [(640, 11), (610, 38), (570, 66), (535, 90), (508, 114), (498, 124)]),
        // the dots of ش
        PenStroke(24, [(431, 188), (419, 204), (408, 214)]),
        PenStroke(24, [(392, 200), (381, 211), (372, 218)]),
        PenStroke(22, [(413, 142), (402, 158), (394, 168)]),
        // and of the second
        PenStroke(17, [(488, 52), (462, 80), (425, 105), (385, 132), (345, 160), (318, 180), (308, 190)]),
    ]

    /// Curves through the points, as points about a pixel and a half apart
    var samples: [CGPoint] {
        var out = [points[0]]
        for i in 0..<points.count - 1 {
            let (a, b) = (points[max(i - 1, 0)], points[i])
            let (c, d) = (points[i + 1], points[min(i + 2, points.count - 1)])
            let steps = max(1, Int(hypot(c.x - b.x, c.y - b.y) / 1.5))
            for step in 1...steps {
                let t = CGFloat(step) / CGFloat(steps)
                func at(_ a: CGFloat, _ b: CGFloat, _ c: CGFloat, _ d: CGFloat) -> CGFloat {
                    let square = 2 * a - 5 * b + 4 * c - d, cube = -a + 3 * b - 3 * c + d
                    return 0.5 * (2 * b + (c - a) * t + square * t * t + cube * t * t * t)
                }
                out.append(CGPoint(x: at(a.x, b.x, c.x, d.x), y: at(a.y, b.y, c.y, d.y)))
            }
        }
        return out
    }
}

/// The painted name, and when the pen reaches each pixel of it
struct NameInk {
    static let shared = NameInk()
    static let duration = 1.5

    let width: Int
    let height: Int
    private(set) var alpha: [UInt8]
    /// From 0 to 1; more than 1 for pixels no stroke comes near
    private(set) var time: [Float]
    private let inked: [Int]

    private init() {
        let source = NSImage(named: "name-ink")?.cgImage(forProposedRect: nil, context: nil, hints: nil)
        let (width, height) = (source?.width ?? 1, source?.height ?? 1)
        (self.width, self.height) = (width, height)
        var grey = [UInt8](repeating: 0, count: width * height)
        grey.withUnsafeMutableBytes { buffer in
            let context = CGContext(data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width,
                                    space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue)
            if let source { context?.draw(source, in: CGRect(x: 0, y: 0, width: width, height: height)) }
        }
        let alpha = grey
        var time = [Float](repeating: 2, count: width * height)

        // A stroke takes time by its length, a dot not less than a short stroke,
        // and the pen is lifted before the lam and before each mark
        let strokes = PenStroke.name.map(\.samples)
        let lifted: Set<Int> = [4, 5, 6, 7, 8, 9]
        let lengths = strokes.map { s in max(55, zip(s, s.dropFirst()).reduce(0) { $0 + hypot($1.1.x - $1.0.x, $1.1.y - $1.0.y) }) }
        let lift: CGFloat = 55
        let total = lengths.reduce(0, +) + lift * CGFloat(lifted.count)
        var best = [CGFloat](repeating: .infinity, count: width * height)
        var owner = [Int](repeating: 0, count: width * height)
        var start: CGFloat = 0
        // A stroke inks only the piece it runs through, so that no dot takes a bit of the slash beside it
        let pieces = Self.pieces(alpha, width: width)
        for (number, samples) in strokes.enumerated() {
            let under = samples.map { pieces[Int($0.y) * width + Int($0.x)] }.filter { $0 > 0 }
            let piece = Dictionary(grouping: under) { $0 }.max { $0.value.count < $1.value.count }?.key
            if lifted.contains(number) { start += lift }
            let nib = PenStroke.name[number].nib
            let reach = nib * 2
            for (k, p) in samples.enumerated() {
                let t = Float((start + lengths[number] * CGFloat(k) / CGFloat(max(1, samples.count - 1))) / total)
                for y in max(0, Int(p.y - reach))...max(0, min(height - 1, Int(p.y + reach))) {
                    for x in max(0, Int(p.x - reach))...max(0, min(width - 1, Int(p.x + reach))) {
                        let i = y * width + x
                        guard alpha[i] > 0, pieces[i] == piece else { continue }
                        let d = hypot(CGFloat(x) - p.x, CGFloat(y) - p.y) / nib
                        // Where a later stroke passes a place again, the first time counts
                        if d < best[i] - (owner[i] == number ? 0 : 0.4) { (best[i], time[i], owner[i]) = (d, t, number) }
                    }
                }
            }
            start += lengths[number]
        }
        (self.alpha, self.time) = (alpha, time)
        inked = alpha.indices.filter { alpha[$0] > 0 }
    }

    /// A number for each piece of ink that touches no other, its soft rim with it
    static func pieces(_ alpha: [UInt8], width: Int) -> [Int] {
        var piece = [Int](repeating: 0, count: alpha.count)
        var count = 0
        func around(_ i: Int) -> [Int] {
            [i - 1, i + 1, i - width, i + width].filter { $0 >= 0 && $0 < alpha.count }
        }
        for start in alpha.indices where alpha[start] > 96 && piece[start] == 0 {
            count += 1
            piece[start] = count
            var open = [start]
            while let i = open.popLast() {
                for n in around(i) where alpha[n] > 96 && piece[n] == 0 {
                    piece[n] = count
                    open.append(n)
                }
            }
        }
        var rim = alpha.indices.filter { piece[$0] > 0 }
        while !rim.isEmpty {
            rim = rim.flatMap { i in
                around(i).filter { n in
                    guard alpha[n] > 0, piece[n] == 0 else { return false }
                    piece[n] = piece[i]
                    return true
                }
            }
        }
        return piece
    }

    /// The name as far as it is written, black, to be tinted
    func image(at progress: Double) -> CGImage? {
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        let p = Float(progress), edge: Float = 0.006
        for i in inked {
            let shown = progress >= 1 ? 1 : max(0, min(1, (p - time[i]) / edge))
            bytes[i * 4 + 3] = UInt8(Float(alpha[i]) * shown)
        }
        return BowlView.image(bytes, width: width, height: height)
    }

    static let whole = shared.image(at: 1)
}

struct InkPicture: View {
    let progress: Double

    var body: some View {
        if let image = progress >= 1 ? NameInk.whole : NameInk.shared.image(at: progress) {
            Image(decorative: image, scale: 1).renderingMode(.template).resizable().scaledToFit()
                .foregroundStyle(Color(nsColor: Self.ink))
        }
    }

    static let ink = NSColor(name: nil) {
        $0.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            ? NSColor(srgbRed: 0.95, green: 0.90, blue: 0.80, alpha: 1)
            : NSColor(srgbRed: 0.09, green: 0.07, blue: 0.06, alpha: 1)
    }
}

/// کشکول, writing itself once if `write` says so. A click or a key finishes it, and goes where it was going.
struct WrittenName: View {
    let write: Bool
    var height: CGFloat = 88

    @State private var start: Date?
    @State private var done: Bool
    @State private var faded = false
    @State private var monitor: Any?

    init(write: Bool, height: CGFloat = 88) {
        self.write = write
        self.height = height
        _done = State(initialValue: !write)
    }

    /// Whether this is the first welcome this Mac ever shows, which it is only once
    static func takeFirstTime(_ store: UserDefaults = .standard) -> Bool {
        defer { store.set(true, forKey: "nameWritten") }
        return !store.bool(forKey: "nameWritten")
    }

    private var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

    var body: some View {
        Group {
            if done || reduceMotion {
                InkPicture(progress: 1).opacity(write && reduceMotion && !faded ? 0 : 1)
            } else {
                TimelineView(.animation) { context in
                    InkPicture(progress: start.map { context.date.timeIntervalSince($0) / NameInk.duration } ?? 0)
                }
            }
        }
        .aspectRatio(CGFloat(NameInk.shared.width) / CGFloat(NameInk.shared.height), contentMode: .fit)
        .frame(height: height)
        .accessibilityElement()
        .accessibilityLabel(Text("کشکول"))
        .accessibilityAddTraits(.isHeader)
        .task {
            guard !done else { return }
            if reduceMotion {
                withAnimation(.easeIn(duration: 0.25)) { faded = true }
                return
            }
            start = .now
            monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown, .keyDown]) { event in
                finish()
                return event
            }
            try? await Task.sleep(for: .seconds(NameInk.duration))
            finish()
        }
        .onDisappear(perform: finish)
    }

    private func finish() {
        done = true
        monitor.map(NSEvent.removeMonitor)
        monitor = nil
    }
}

struct AboutView: View {
    static let source = URL(string: "https://github.com/kabirnayeem99/kashkol")!
    static let developerSite = URL(string: "https://kabirnayeem99.github.io")!

    var body: some View {
        VStack(spacing: 10) {
            Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 96, height: 96)
            WrittenName(write: true, height: 76)
            Text("Kashkol").font(.title2.bold())
            Text(Self.version).font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
            VStack(spacing: 2) {
                Text("Developed by Naimul Kabir")
                Link("kabirnayeem99.github.io", destination: Self.developerSite)
            }
            .font(.callout)
            Text("Free software under the GNU Affero General Public License v3").font(.caption).foregroundStyle(.secondary)
            Link("github.com/kabirnayeem99/kashkol", destination: Self.source).font(.caption)
        }
        .padding(.horizontal, 28).padding(.top, 8).padding(.bottom, 22)
        .frame(width: 340)
    }

    static var version: String {
        let info = Bundle.main.infoDictionary
        return "Version \(info?["CFBundleShortVersionString"] as? String ?? "?") (\(info?["CFBundleVersion"] as? String ?? "?"))"
    }

    private static var window: NSWindow?

    /// A new window each time it was closed, so that the name is written again
    @MainActor static func show() {
        if window?.isVisible != true {
            let new = NSWindow(contentViewController: NSHostingController(rootView: AboutView()))
            new.styleMask = [.titled, .closable]
            new.title = "About Kashkol"
            new.titleVisibility = .hidden
            new.titlebarAppearsTransparent = true
            new.isReleasedWhenClosed = false
            new.center()
            window = new
        }
        window?.makeKeyAndOrderFront(nil)
    }
}
