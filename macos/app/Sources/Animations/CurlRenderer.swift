import Metal
import QuartzCore
import simd

/// Where the sheet is at a given progress from 0, flat, to 1, turned. Lengths are
/// in pixels, with the spine on the left: right-to-left is the same, mirrored.
struct CurlShape: Equatable {
    /// Where the paper leaves the table, at half the height
    var fold: Double
    var radius: Double
    /// How far the fold leans, so that the lower corner leads
    var angle: Double

    init(progress: Double, sheet: CGRect, spread: Bool) {
        let p = min(max(progress, 0), 1)
        let width = sheet.width
        let bend = sin(.pi * p)
        radius = width * 0.11 * (spread ? bend : max(bend, p * 0.6))
        fold = sheet.maxX - p * (width + (spread ? 0 : radius))
        let room = 2 * max(0, fold - sheet.minX) / max(sheet.height, 1)
        angle = min(0.13 * bend, atan(room * 0.9))
    }
}

private struct CurlUniforms {
    var size: SIMD2<Float>
    var sheetMin: SIMD2<Float>
    var sheetMax: SIMD2<Float>
    var fold: Float
    var radius: Float
    var angle: Float
    var lift: Float
    var flap: Float
    var mirrored: Int32
    var spread: Int32
    var paper: SIMD4<Float>
}

/// The two pictures of a turn and how to draw them
struct CurlFaces {
    let old: MTLTexture
    let new: MTLTexture
    /// The turning sheet in pixels, from the top left, not mirrored
    let sheet: CGRect
    let spread: Bool
    /// The spine is on the right
    let mirrored: Bool
    let paper: SIMD4<Float>
}

final class CurlRenderer: @unchecked Sendable {
    static let shared = CurlRenderer()

    let device: MTLDevice
    private let queue: MTLCommandQueue
    private let pipeline: MTLRenderPipelineState

    private init?() {
        guard let device = MTLCreateSystemDefaultDevice(), let queue = device.makeCommandQueue(),
              let library = try? device.makeLibrary(source: Self.source, options: nil) else { return nil }
        let descriptor = MTLRenderPipelineDescriptor()
        descriptor.vertexFunction = library.makeFunction(name: "curlCorner")
        descriptor.fragmentFunction = library.makeFunction(name: "curlPage")
        descriptor.colorAttachments[0].pixelFormat = .bgra8Unorm
        guard let pipeline = try? device.makeRenderPipelineState(descriptor: descriptor) else { return nil }
        (self.device, self.queue, self.pipeline) = (device, queue, pipeline)
    }

    func texture(_ image: CGImage) -> MTLTexture? {
        let (width, height) = (image.width, image.height)
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: width, height: height, mipmapped: false)
        guard let texture = device.makeTexture(descriptor: descriptor) else { return nil }
        let region = MTLRegionMake2D(0, 0, width, height)
        // Pictures drawn here are laid out as the texture is, and need no drawing again
        if image.bitmapInfo.rawValue == Picture.info || image.bitmapInfo.rawValue == Picture.opaque, image.bitsPerPixel == 32, image.colorSpace?.name == CGColorSpace.sRGB,
           let data = image.dataProvider?.data, let bytes = CFDataGetBytePtr(data) {
            texture.replace(region: region, mipmapLevel: 0, withBytes: bytes, bytesPerRow: image.bytesPerRow)
            return texture
        }
        guard let context = CGContext(
            data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4, space: Picture.space, bitmapInfo: Picture.info
        ) else { return nil }
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        guard let data = context.data else { return nil }
        texture.replace(region: region, mipmapLevel: 0, withBytes: data, bytesPerRow: width * 4)
        return texture
    }

    private func encode(_ faces: CurlFaces, progress: Double, into target: MTLTexture) -> MTLCommandBuffer? {
        let size = SIMD2(Float(target.width), Float(target.height))
        var sheet = faces.sheet
        if faces.mirrored { sheet.origin.x = Double(target.width) - sheet.maxX }
        let shape = CurlShape(progress: progress, sheet: sheet, spread: faces.spread)
        var uniforms = CurlUniforms(
            size: size, sheetMin: SIMD2(Float(sheet.minX), Float(sheet.minY)), sheetMax: SIMD2(Float(sheet.maxX), Float(sheet.maxY)),
            fold: Float(shape.fold), radius: Float(shape.radius), angle: Float(shape.angle),
            lift: Float(Motion.smooth(0, 0.12, progress) * (1 - Motion.smooth(0.86, 1, progress))),
            flap: faces.spread ? 1 : Float(1 - Motion.smooth(0.72, 1, progress)),
            mirrored: faces.mirrored ? 1 : 0, spread: faces.spread ? 1 : 0, paper: faces.paper
        )
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = target
        pass.colorAttachments[0].loadAction = .dontCare
        pass.colorAttachments[0].storeAction = .store
        guard let buffer = queue.makeCommandBuffer(), let encoder = buffer.makeRenderCommandEncoder(descriptor: pass) else { return nil }
        encoder.setRenderPipelineState(pipeline)
        encoder.setFragmentBytes(&uniforms, length: MemoryLayout<CurlUniforms>.stride, index: 0)
        encoder.setFragmentTexture(faces.old, index: 0)
        encoder.setFragmentTexture(faces.new, index: 1)
        encoder.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
        encoder.endEncoding()
        return buffer
    }

    /// In step with the Core Animation transaction, so that the first frame covers
    /// the view at the same moment as it changes beneath
    func draw(_ faces: CurlFaces, progress: Double, in layer: CAMetalLayer) {
        guard let drawable = layer.nextDrawable(), let buffer = encode(faces, progress: progress, into: drawable.texture) else { return }
        buffer.commit()
        buffer.waitUntilScheduled()
        drawable.present()
    }

    /// One frame as a picture, for tests
    func picture(_ faces: CurlFaces, progress: Double) -> CGImage? {
        let (width, height) = (faces.old.width, faces.old.height)
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .bgra8Unorm, width: width, height: height, mipmapped: false)
        descriptor.usage = [.renderTarget, .shaderRead]
        guard let target = device.makeTexture(descriptor: descriptor), let buffer = encode(faces, progress: progress, into: target) else { return nil }
        buffer.commit()
        buffer.waitUntilCompleted()
        var bytes = [UInt8](repeating: 0, count: width * height * 4)
        target.getBytes(&bytes, bytesPerRow: width * 4, from: MTLRegionMake2D(0, 0, width, height), mipmapLevel: 0)
        return Picture.image(Data(bytes), width: width, height: height)
    }

    /// A sheet wrapped around a cylinder, worked out backwards for every pixel
    private static let source = """
    #include <metal_stdlib>
    using namespace metal;

    struct Uniforms {
        float2 size, sheetMin, sheetMax;
        float fold, radius, angle, lift, flap;
        int mirrored, spread;
        float4 paper;
    };

    struct Corner { float4 position [[position]]; };

    vertex Corner curlCorner(uint i [[vertex_id]]) {
        return { float4(i == 1 ? 3 : -1, i == 2 ? 3 : -1, 0, 1) };
    }

    static float3 look(texture2d<float> picture, float2 p, constant Uniforms &u) {
        constexpr sampler s(filter::linear, address::clamp_to_edge);
        if (u.mirrored) p.x = u.size.x - p.x;
        return picture.sample(s, p / u.size).rgb;
    }

    // How far outside the sheet, negative inside
    static float outside(float2 p, constant Uniforms &u) {
        float2 d = max(u.sheetMin - p, p - u.sheetMax);
        return length(max(d, 0.0)) + min(max(d.x, d.y), 0.0);
    }

    fragment float4 curlPage(Corner in [[stage_in]], constant Uniforms &u [[buffer(0)]],
                             texture2d<float> old [[texture(0)]], texture2d<float> fresh [[texture(1)]]) {
        float2 p = in.position.xy;
        if (u.mirrored) p.x = u.size.x - p.x;
        float2 n = float2(cos(u.angle), sin(u.angle));
        float r = max(u.radius, 0.001);
        float d = dot(p - float2(u.fold, (u.sheetMin.y + u.sheetMax.y) / 2), n);
        float unit = u.sheetMax.x - u.sheetMin.x;

        bool stays = u.spread && p.x < u.sheetMin.x;
        float3 color = look(stays ? old : fresh, p, u);
        if (!stays) {
            // The shadow of the roll on the page below
            float near = exp(-max(d - r * 0.6, 0.0) / (unit * 0.035 + r * 0.5)) * smoothstep(-r, 0.0, d);
            float beyond = max(max(u.sheetMin.y - p.y, p.y - u.sheetMax.y), 0.0);
            color *= 1 - 0.3 * u.lift * near * exp(-beyond / 6);
        }

        float front = clamp(0.5 - outside(p, u), 0.0, 1.0);
        if (d <= 0) {
            color = mix(color, look(old, p, u), front);
        } else if (d < r) {
            float theta = asin(d / r);
            float2 q = p + n * (r * theta - d);
            float cover = clamp(0.5 - outside(q, u), 0.0, 1.0);
            color = mix(color, look(old, q, u) * (1 - 0.22 * u.lift * (1 - cos(theta))), cover);
        }

        if (d < r) {
            float theta = d > 0 ? M_PI_F - asin(d / r) : M_PI_F;
            float s = d > 0 ? r * theta : M_PI_F * r - d;
            float2 q = p + n * (s - d);
            float out = outside(q, u);
            // The shadow of the turned part on what it lies over
            color *= 1 - 0.2 * u.lift * u.flap * exp(-max(out, 0.0) / (unit * 0.025 + 1)) * step(0.0, out);
            float cover = clamp(0.5 - out, 0.0, 1.0) * u.flap;
            if (cover > 0) {
                // The other side of a spread is the next page. Of a single page, the
                // ink shows through, very faintly and mirrored by the turn itself
                float3 back = u.spread ? look(fresh, float2(2 * u.sheetMin.x - q.x, q.y), u)
                                       : mix(u.paper.rgb, look(old, q, u), 0.11);
                float ridge = pow(abs(sin(theta)), 2.0);
                float shade = 0.985 - 0.12 * ridge;
                float light = dot(u.paper.rgb, float3(0.3, 0.6, 0.1));
                // On dark paper a shade is not seen, a little light is
                back = light < 0.3 ? back + u.lift * (0.035 + 0.045 * ridge)
                                   : back * mix(1.0, shade, u.lift);
                color = mix(color, back, cover);
            }
        }
        return float4(color, 1);
    }
    """
}

/// Pictures of pages: BGRA in sRGB, the first row at the top
enum Picture {
    static let space = CGColorSpace(name: CGColorSpace.sRGB)!
    static let info = CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue

    static func image(_ data: Data, width: Int, height: Int, info: UInt32 = Picture.info) -> CGImage? {
        guard let provider = CGDataProvider(data: data as CFData) else { return nil }
        return CGImage(
            width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4, space: space,
            bitmapInfo: CGBitmapInfo(rawValue: info), provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent
        )
    }

    /// The layout of CREngine's pictures, whose fourth byte means nothing
    static let opaque = CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.noneSkipFirst.rawValue

    /// Draws with the origin at the top left, in points. `over` pixels of the same
    /// size are copied first: drawn as an image, CoreGraphics would hold on to a
    /// copy of every page for long after.
    static func draw(size: CGSize, scale: CGFloat, over: Data? = nil, _ paint: (CGContext) -> Void) -> CGImage? {
        let (width, height) = (Int((size.width * scale).rounded()), Int((size.height * scale).rounded()))
        guard width > 0, height > 0, over.map({ $0.count == width * height * 4 }) ?? true else { return nil }
        let info = over == nil ? Picture.info : opaque
        var pixels = over ?? Data(count: width * height * 4)
        let drawn = pixels.withUnsafeMutableBytes { bytes -> Bool in
            guard let context = CGContext(
                data: bytes.baseAddress, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4, space: space, bitmapInfo: info
            ) else { return false }
            context.translateBy(x: 0, y: CGFloat(height))
            context.scaleBy(x: scale, y: -scale)
            paint(context)
            return true
        }
        return drawn ? image(pixels, width: width, height: height, info: info) : nil
    }
}
