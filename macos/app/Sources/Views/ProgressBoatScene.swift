import SwiftUI

/// One moment of the boat's trip
struct BoatPose {
    /// Along the water, 1 at the e-reader
    var travelled = 0.0
    /// 0 is the cover, 1 the boat
    var fold = 1.0
    /// How far the landing or the turning back has got
    var ending: Double?
    var arrived = false
    /// A boat that is going down where a book was lost, and how far gone it is
    var lost: (travelled: Double, gone: Double)?
}

extension BoatPose {
    @MainActor init(_ boat: ProgressBoat, at now: Date) {
        travelled = boat.position(at: now)
        fold = boat.fold(at: now)
        ending = boat.ending(at: now)
        arrived = boat.arrived
        if let loss = boat.lost {
            let gone = now.timeIntervalSince(loss.since) / ProgressBoat.finale
            if gone < 1 { lost = (loss.at, max(gone, 0)) }
        }
    }

    /// For Reduce Motion and unseen windows: where things are, without any way there
    @MainActor init(still boat: ProgressBoat) {
        travelled = boat.ended != nil && !boat.arrived ? boat.position(at: .distantFuture) : boat.travelled
        arrived = boat.arrived
        ending = boat.ended != nil && boat.arrived ? 1 : nil
    }
}

/// Paints the water, the paper boat and the little e-reader it sails to, in the manner of the
/// app's icon: flat warm paint and an ink line
enum ProgressBoatScene {
    static let size = CGSize(width: 160, height: 26)
    private static let waterline = 20.0, start = 13.0, dock = 129.0

    static func ink(dark: Bool) -> Color { dark ? Color(red: 0.86, green: 0.80, blue: 0.68) : Color(red: 0.14, green: 0.10, blue: 0.07) }

    private struct Paints {
        let ink: Color, wood: Color
        let paper = Color(red: 0.95, green: 0.91, blue: 0.81)

        init(dark: Bool) {
            ink = ProgressBoatScene.ink(dark: dark)
            wood = dark ? Color(red: 0.68, green: 0.49, blue: 0.30) : Color(red: 0.62, green: 0.40, blue: 0.22)
        }
    }

    /// Without the water where that is moved apart from the rest
    static func draw(_ pose: BoatPose, cover: NSImage?, dark: Bool, water: Bool = true, in context: GraphicsContext) {
        let paints = Paints(dark: dark)
        let picture = cover.map { context.resolve(Image(nsImage: $0)) }
        let docked = pose.arrived && (pose.ending ?? (pose.travelled >= 1 ? 1 : 0)) > 0.8
        reader(docked ? picture : nil, docked: docked, paints, context)
        if let lost = pose.lost {
            boat(at: lost.travelled, fold: 1, turning: lost.gone, picture, paints, context)
        }
        boat(at: pose.travelled, fold: pose.fold, turning: pose.arrived ? nil : pose.ending, picture, paints, context)
        guard water else { return }
        context.stroke(waterLine, with: .color(paints.ink.opacity(0.6)), style: StrokeStyle(lineWidth: 0.9, lineCap: .round))
        context.stroke(ripples, with: .color(paints.ink.opacity(0.22)), style: StrokeStyle(lineWidth: 0.8, lineCap: .round))
    }

    static let wave = 2 * Double.pi / 0.21

    /// From a wave before the start, so that it can drift
    static var waterLine: Path {
        var line = Path()
        line.addLines(stride(from: 1 - 32.0, through: 143, by: 2).map { CGPoint(x: $0, y: waterline + 0.5 + sin($0 * 0.21) * 0.8) })
        return line
    }

    /// A few short strokes further down, as a brush would leave them
    static var ripples: Path {
        var path = Path()
        for x in [18.0, 49, 77, 112] {
            path.move(to: CGPoint(x: x, y: 23.8))
            path.addQuadCurve(to: CGPoint(x: x + 9, y: 23.8), control: CGPoint(x: x + 4.5, y: 22.8))
        }
        return path
    }

    private static func reader(_ cover: GraphicsContext.ResolvedImage?, docked: Bool, _ paints: Paints, _ context: GraphicsContext) {
        let body = Path(roundedRect: CGRect(x: 144, y: 3, width: 13, height: 19.5), cornerRadius: 2.5)
        context.fill(body, with: .color(paints.wood))
        context.stroke(body, with: .color(paints.ink.opacity(0.85)), lineWidth: 0.8)
        let screen = CGRect(x: 146, y: 5, width: 9, height: 13)
        context.fill(Path(screen), with: .color(paints.paper))
        if let cover {
            var inside = context
            inside.clip(to: Path(screen))
            inside.draw(cover, in: filling(screen, with: cover.size))
        } else {
            for (i, width) in [6.0, 6.5, docked ? 6.5 : 4].enumerated() {
                let y = 8 + Double(i) * 3
                context.fill(Path(CGRect(x: 147.2, y: y, width: width, height: 0.9)), with: .color(.black.opacity(0.4)))
            }
        }
        context.fill(Path(ellipseIn: CGRect(x: 149.5, y: 19.3, width: 2, height: 2)), with: .color(.black.opacity(0.45)))
    }

    /// `turning`, 0 to 1, brings the boat about and takes it away
    private static func boat(
        at travelled: Double, fold: Double, turning: Double?,
        _ cover: GraphicsContext.ResolvedImage?, _ paints: Paints, _ context: GraphicsContext
    ) {
        var context = context
        var x = start + (dock - start) * travelled
        var heading = 1.0
        if let turning {
            x -= 14 * smooth(turning)
            heading = cos(.pi * smooth(turning / 0.6))
            context.opacity = 1 - smooth((turning - 0.4) / 0.6)
        }
        guard context.opacity > 0 else { return }
        context.translateBy(x: x, y: waterline + 0.5)
        // Never quite edge on, where there would be nothing to see
        context.scaleBy(x: abs(heading) < 0.15 ? (heading < 0 ? -0.15 : 0.15) : heading, y: 1)

        let corners = smooth(fold / 0.6), open = smooth((fold - 0.3) / 0.7)
        func point(_ a: (Double, Double), _ b: (Double, Double), _ t: Double) -> CGPoint {
            CGPoint(x: a.0 + (b.0 - a.0) * t, y: a.1 + (b.1 - a.1) * t)
        }
        func between(_ a: CGPoint, _ b: CGPoint, _ t: Double) -> CGPoint { point((a.x, a.y), (b.x, b.y), t) }

        // The top of the cover folds to a peak, the bottom opens into a hull
        let left = point((-6.5, -6), (-7.5, -5), open), right = point((6.5, -6), (8, -5), open)
        let peak = point((0, -19), (1, -17.5), open)
        let topLeft = between(CGPoint(x: -6.5, y: -19), between(left, peak, 0.5), corners)
        let topRight = between(CGPoint(x: 6.5, y: -19), between(right, peak, 0.5), corners)
        var sail = Path()
        sail.addLines([left, topLeft, peak, topRight, right])
        sail.closeSubpath()

        // Both ends rise like those of a kashkol, the front one higher
        let stern = point((-6.5, -6), (-12.5, -8), open), bow = point((6.5, -6), (13, -10), open)
        let keelBack = point((-6.5, 0), (-6, 1.5), open), keelFront = point((6.5, 0), (6, 1.5), open)
        let rim = point((0, -6), (0, -2.5), open)
        var hull = Path()
        hull.move(to: stern)
        hull.addQuadCurve(to: keelBack, control: between(between(stern, keelBack, 0.5), CGPoint(x: -10.5, y: 0.5), open))
        hull.addLine(to: keelFront)
        hull.addQuadCurve(to: bow, control: between(between(keelFront, bow, 0.5), CGPoint(x: 11.5, y: 0), open))
        hull.addQuadCurve(to: stern, control: rim)
        hull.closeSubpath()

        let area = CGRect(x: -6.5 - 6.5 * open, y: -19, width: 13 + 13 * open, height: 19 + 2 * open)
        func paint(_ shape: Path, shade: Double) {
            var inside = context
            inside.clip(to: shape)
            if let cover {
                inside.draw(cover, in: filling(area, with: cover.size))
            } else {
                inside.fill(shape, with: .color(paints.paper))
            }
            inside.fill(shape, with: .color(.black.opacity(shade)))
        }
        let edge = StrokeStyle(lineWidth: 0.8, lineJoin: .round)
        paint(sail, shade: 0)
        var half = Path()
        half.addLines([left, peak, between(left, right, 0.54)])
        half.closeSubpath()
        var side = context
        side.clip(to: sail)
        side.fill(half, with: .color(.black.opacity(0.24 * open)))
        context.stroke(sail, with: .color(paints.ink.opacity(0.85)), style: edge)

        // The turned in corners show the back of the paper for a moment
        let flap = 1 - smooth((corners - 0.65) / 0.35)
        if corners > 0, flap > 0 {
            for (top, mirror) in [(topLeft, -1.0), (topRight, 1.0)] {
                var ear = Path()
                ear.addLines([top, peak, CGPoint(x: mirror * (6.5 - 5.5 * corners), y: -19 + 8 * corners)])
                ear.closeSubpath()
                context.fill(ear, with: .color(paints.paper.opacity(flap)))
                context.stroke(ear, with: .color(paints.ink.opacity(0.6 * flap)), style: edge)
            }
        }

        paint(hull, shade: 0.12 * open)
        var lip = Path()
        lip.move(to: bow)
        lip.addQuadCurve(to: stern, control: rim)
        context.stroke(lip, with: .color(paints.paper.opacity(open)), style: StrokeStyle(lineWidth: 1.4, lineCap: .round))
        context.stroke(hull, with: .color(paints.ink.opacity(0.85)), style: edge)
    }

    private static func filling(_ area: CGRect, with size: CGSize) -> CGRect {
        let scale = max(area.width / max(size.width, 1), area.height / max(size.height, 1))
        let (width, height) = (size.width * scale, size.height * scale)
        return CGRect(x: area.midX - width / 2, y: area.midY - height / 2, width: width, height: height)
    }

    private static func smooth(_ t: Double) -> Double {
        let t = min(max(t, 0), 1)
        return t * t * (3 - 2 * t)
    }
}
