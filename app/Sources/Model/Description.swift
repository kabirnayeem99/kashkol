import SwiftUI

func formattedDescription(_ html: String) -> AttributedString {
    guard html.range(of: #"</?[a-zA-Z][^>]*>|&#?\w+;"#, options: .regularExpression) != nil else {
        return AttributedString(html.trimmingCharacters(in: .whitespacesAndNewlines))
    }
    var writer = DescriptionWriter()
    writer.keepsLines = html.range(of: #"</?[a-zA-Z][^>]*>"#, options: .regularExpression) == nil
    var rest = html[...]
    while let start = rest.range(of: #"<(!--|[a-zA-Z/!?])"#, options: .regularExpression) {
        writer.add(text: rest[..<start.lowerBound])
        rest = rest[start.lowerBound...]
        let isComment = rest.hasPrefix("<!--")
        guard let end = rest.range(of: isComment ? "-->" : ">") else {
            return writer.finish()
        }
        let tag = rest[..<end.upperBound]
        rest = rest[end.upperBound...]
        if isComment { continue }
        let isEnd = tag.hasPrefix("</")
        let name = tag.dropFirst(isEnd ? 2 : 1).prefix { $0.isLetter || $0.isNumber }.lowercased()
        if !isEnd, name == "style" || name == "script" {
            guard let close = rest.range(of: "</\(name)", options: .caseInsensitive) else { return writer.finish() }
            rest = rest[close.lowerBound...]
        } else {
            writer.add(tag: name, isEnd: isEnd)
        }
    }
    writer.add(text: rest)
    return writer.finish()
}

private struct DescriptionWriter {
    var keepsLines = false
    private var ans = AttributedString()
    private var breaks = 0
    private var needsSpace = false
    private var marker = ""
    private var bold = 0, italic = 0, underline = 0
    private var lists: [Int?] = []

    mutating func add(tag: String, isEnd: Bool) {
        let step = isEnd ? -1 : 1
        switch tag {
        case "b", "strong": bold = max(0, bold + step)
        case "i", "em", "cite": italic = max(0, italic + step)
        case "u": underline = max(0, underline + step)
        case "h1", "h2", "h3", "h4", "h5", "h6":
            bold = max(0, bold + step)
            breaks = max(breaks, 2)
        case "br": breaks = min(breaks + 1, 2)
        case "p", "div", "blockquote", "hr", "table": breaks = max(breaks, 2)
        case "tr": breaks = max(breaks, 1)
        case "td", "th": needsSpace = true
        case "ul", "ol":
            if !isEnd { lists.append(tag == "ol" ? 0 : nil) } else if !lists.isEmpty { lists.removeLast() }
            breaks = max(breaks, lists.count > (isEnd ? 0 : 1) ? 1 : 2)
        case "li":
            breaks = max(breaks, 1)
            guard !isEnd else { return }
            if let last = lists.last, let number = last {
                lists[lists.count - 1] = number + 1
                marker = "\(number + 1). "
            } else {
                marker = "•  "
            }
        default: break
        }
    }

    mutating func add(text raw: Substring) {
        var text = decodeEntities(String(raw))
        if !keepsLines {
            if text.first?.isWhitespace == true { needsSpace = true }
            let endsWithSpace = text.last?.isWhitespace == true
            text = text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
            if text.isEmpty { return }
            defer { needsSpace = endsWithSpace }
            if !ans.characters.isEmpty {
                if breaks > 0 { ans += AttributedString(String(repeating: "\n", count: breaks)) }
                else if needsSpace { ans += AttributedString(" ") }
            }
            if !marker.isEmpty { ans += AttributedString(marker) }
            breaks = 0
            marker = ""
            append(text)
        } else {
            append(text)
        }
    }

    private mutating func append(_ text: String) {
        var piece = AttributedString(text)
        var style: InlinePresentationIntent = []
        if bold > 0 { style.insert(.stronglyEmphasized) }
        if italic > 0 { style.insert(.emphasized) }
        if !style.isEmpty { piece.inlinePresentationIntent = style }
        if underline > 0 { piece[AttributeScopes.SwiftUIAttributes.UnderlineStyleAttribute.self] = .single }
        ans += piece
    }

    func finish() -> AttributedString { ans }
}

private let entities = [
    "amp": "&", "lt": "<", "gt": ">", "quot": "\"", "apos": "'", "nbsp": "\u{a0}", "mdash": "—", "ndash": "–",
    "lsquo": "‘", "rsquo": "’", "ldquo": "“", "rdquo": "”", "hellip": "…", "bull": "•", "middot": "·",
    "eacute": "é", "egrave": "è", "aacute": "á", "agrave": "à", "ccedil": "ç", "ouml": "ö", "uuml": "ü", "auml": "ä",
    "copy": "©", "trade": "™", "reg": "®",
]

private func decodeEntities(_ text: String) -> String {
    guard text.contains("&") else { return text }
    return text.replacing(#/&(#[xX][0-9a-fA-F]{1,6}|#[0-9]{1,7}|[a-zA-Z]+);/#) { match in
        let name = match.1
        guard name.hasPrefix("#") else { return entities[String(name)] ?? String(match.0) }
        let isHex = name.dropFirst().first?.lowercased() == "x"
        let code = isHex ? UInt32(name.dropFirst(2), radix: 16) : UInt32(name.dropFirst())
        return code.flatMap(Unicode.Scalar.init).map { String(Character($0)) } ?? String(match.0)
    }
}
