import SwiftUI

enum HighlightColor: String, CaseIterable {
    case yellow, green, blue, pink
    case red, orange, purple, cyan, olive, gray

    static let choices: [HighlightColor] = [.yellow, .green, .blue, .pink]

    var title: String { rawValue.capitalized }

    var rgb: SIMD3<Double> {
        switch self {
        case .yellow: [1, 0.88, 0.32]
        case .green: [0.58, 0.88, 0.55]
        case .blue: [0.55, 0.78, 1]
        case .pink: [1, 0.66, 0.8]
        case .red: [1, 0.52, 0.47]
        case .orange: [1, 0.72, 0.38]
        case .purple: [0.82, 0.66, 1]
        case .cyan: [0.5, 0.92, 0.93]
        case .olive: [0.79, 0.83, 0.42]
        case .gray: [0.78, 0.78, 0.78]
        }
    }

    static func rgb(_ text: String?) -> SIMD3<Double> {
        guard let text = text?.lowercased() else { return HighlightColor.yellow.rgb }
        if let known = HighlightColor(rawValue: text) { return known.rgb }
        if text.hasPrefix("#"), text.count == 7, let number = Int(text.dropFirst(), radix: 16) {
            return [Double(number >> 16), Double(number >> 8 & 255), Double(number & 255)] / 255
        }
        return HighlightColor.yellow.rgb
    }

    static func color(_ text: String?) -> Color {
        let rgb = rgb(text)
        return Color(.sRGB, red: rgb.x, green: rgb.y, blue: rgb.z)
    }
}

extension String {
    var isRightToLeft: Bool {
        for scalar in unicodeScalars where scalar.properties.isAlphabetic {
            switch scalar.value {
            case 0x0590...0x08FF, 0xFB1D...0xFDFF, 0xFE70...0xFEFF, 0x10800...0x10FFF, 0x1E800...0x1EFFF: return true
            default: return false
            }
        }
        return false
    }
}

extension View {
    func natural(_ text: String) -> some View {
        multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
            .environment(\.layoutDirection, text.isRightToLeft ? .rightToLeft : .leftToRight)
    }
}
