import PDFKit

/// A box of a highlight in a PDF, as it is saved: in points, counted from a corner of the crop box.
/// Those made here count from the bottom left and say so with `origin`. KOReader counts from
/// the top left of the page as it is shown, and has no `origin`.
struct PDFRect: Codable, Equatable {
    /// From 1
    var page: Int
    var x: Double
    var y: Double
    var w: Double
    var h: Double
    var origin: String?

    init(page: Int, x: Double, y: Double, w: Double, h: Double, origin: String? = nil) {
        (self.page, self.x, self.y, self.w, self.h, self.origin) = (page, x, y, w, h, origin)
    }

    /// From a rectangle in PDFKit's coordinates
    init(_ rect: CGRect, page: Int, crop: CGRect) {
        func round(_ x: CGFloat) -> Double { (Double(x) * 100).rounded() / 100 }
        self.init(
            page: page, x: round(rect.minX - crop.minX), y: round(rect.minY - crop.minY),
            w: round(rect.width), h: round(rect.height), origin: "bottom"
        )
    }

    /// In PDFKit's coordinates, where the page is not turned yet
    func rect(crop: CGRect, rotation: Int) -> CGRect {
        guard origin != "bottom" else { return CGRect(x: crop.minX + x, y: crop.minY + y, width: w, height: h) }
        switch ((rotation % 360) + 360) % 360 {
        case 90: return CGRect(x: crop.minX + y, y: crop.minY + x, width: h, height: w)
        case 180: return CGRect(x: crop.maxX - x - w, y: crop.minY + y, width: w, height: h)
        case 270: return CGRect(x: crop.maxX - y - h, y: crop.maxY - x - w, width: h, height: w)
        default: return CGRect(x: crop.minX + x, y: crop.maxY - y - h, width: w, height: h)
        }
    }

    static func json(_ rects: [PDFRect]) -> String? {
        guard !rects.isEmpty, let data = try? JSONEncoder().encode(rects) else { return nil }
        return String(decoding: data, as: UTF8.self)
    }

    static func list(_ json: String?) -> [PDFRect] {
        guard let json, let all = try? JSONDecoder().decode([PDFRect].self, from: Data(json.utf8)) else { return [] }
        return all.filter { $0.page > 0 && $0.w > 0 && $0.h > 0 && $0.x.isFinite && $0.y.isFinite }
    }
}
