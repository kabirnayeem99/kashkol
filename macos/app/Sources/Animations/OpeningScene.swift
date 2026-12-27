import AppKit
import QuartzCore

/// A cover growing from its place on the shelf and swinging open on its spine
/// into a page, as layers that can be posed at any progress from 0 to 1.
/// Closing is the same, backwards.
@MainActor
struct OpeningScene {
    let root = CALayer()
    private let page = CALayer()
    private let contents = CALayer()
    private let cover = CALayer()
    private let inside = CALayer()
    private let from: CGRect
    private let to: CGRect
    private let spineOnRight: Bool

    /// Rectangles in the root layer, y upwards
    init(size: CGSize, from: CGRect, to: CGRect, cover image: CGImage, paper: NSColor, spineOnRight: Bool) {
        (self.from, self.to, self.spineOnRight) = (from, to, spineOnRight)
        root.frame = CGRect(origin: .zero, size: size)
        page.backgroundColor = paper.cgColor
        page.cornerRadius = 8
        page.shadowOpacity = 0.3
        page.shadowRadius = 14
        page.shadowOffset = CGSize(width: 0, height: -5)
        page.addSublayer(contents)
        cover.contents = image
        cover.contentsGravity = .resize
        cover.cornerRadius = 4
        cover.masksToBounds = true
        // The endpaper on the inside of the board
        inside.backgroundColor = NSColor(srgbRed: 0.78, green: 0.66, blue: 0.47, alpha: 1).cgColor
        inside.cornerRadius = 4
        inside.borderWidth = 3
        inside.borderColor = NSColor(srgbRed: 0.42, green: 0.14, blue: 0.1, alpha: 1).cgColor
        for layer in [cover, inside] { layer.anchorPoint = CGPoint(x: spineOnRight ? 1 : 0, y: 0.5) }
        for layer in [page, cover, inside] { root.addSublayer(layer) }
    }

    /// Puts the picture of the open window on the paper, also while it moves
    func show(_ image: CGImage) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        contents.contents = image
        contents.cornerRadius = page.cornerRadius
        contents.masksToBounds = true
        CATransaction.commit()
    }

    struct Pose {
        let rect: CGRect
        /// How far the board is swung open, in radians
        let angle: Double
        let coverOpacity: Double
    }

    func pose(_ progress: Double) -> Pose {
        let grow = Motion.smooth(0, 0.8, progress)
        let rect = CGRect(
            x: from.minX + (to.minX - from.minX) * grow, y: from.minY + (to.minY - from.minY) * grow,
            width: from.width + (to.width - from.width) * grow, height: from.height + (to.height - from.height) * grow
        )
        let swing = Motion.smooth(0.2, 1, progress)
        return Pose(rect: rect, angle: swing * .pi * 0.94, coverOpacity: 1 - Motion.smooth(0.6, 0.97, progress))
    }

    private func transform(_ angle: Double) -> CATransform3D {
        var t = CATransform3DIdentity
        t.m34 = -1 / 1800
        // The free edge comes towards the reader
        return CATransform3DRotate(t, spineOnRight ? angle : -angle, 0, 1, 0)
    }

    func apply(_ progress: Double) {
        let pose = pose(progress)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        page.frame = pose.rect
        page.opacity = Float(Motion.smooth(0, 0.12, progress))
        // Its picture fades in once it is nearly its full size
        contents.opacity = Float(Motion.smooth(0.3, 0.7, progress))
        contents.frame = CGRect(origin: .zero, size: pose.rect.size)
        let spine = CGPoint(x: spineOnRight ? pose.rect.maxX : pose.rect.minX, y: pose.rect.midY)
        for layer in [cover, inside] {
            layer.bounds = CGRect(origin: .zero, size: pose.rect.size)
            layer.position = spine
            layer.transform = transform(pose.angle)
        }
        let isOutside = pose.angle < .pi / 2
        cover.opacity = isOutside ? Float(pose.coverOpacity) : 0
        inside.opacity = isOutside ? 0 : Float(pose.coverOpacity)
        CATransaction.commit()
    }

    /// The same as `apply` over time, run by the render server, so that it stays
    /// smooth while the book loads on the main thread
    func animate(seconds: Double, backwards: Bool, done: @escaping @MainActor () -> Void) {
        let steps = 30
        let values = (0...steps).map { step -> [CALayer: [String: Any]] in
            apply(backwards ? 1 - Double(step) / Double(steps) : Double(step) / Double(steps))
            var all: [CALayer: [String: Any]] = [:]
            for layer in [page, contents, cover, inside] {
                all[layer] = [
                    "position": NSValue(point: layer.position), "bounds": NSValue(rect: layer.bounds),
                    "transform": NSValue(caTransform3D: layer.transform), "opacity": layer.opacity,
                ]
            }
            return all
        }
        CATransaction.begin()
        CATransaction.setCompletionBlock { MainActor.assumeIsolated { done() } }
        for layer in [page, contents, cover, inside] {
            for key in ["position", "bounds", "transform", "opacity"] {
                let animation = CAKeyframeAnimation(keyPath: key)
                animation.values = values.compactMap { $0[layer]?[key] }
                animation.duration = seconds
                animation.calculationMode = .linear
                layer.add(animation, forKey: key)
            }
        }
        CATransaction.commit()
    }
}
