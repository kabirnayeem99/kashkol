import SwiftUI

/// What is known about a book, below its cover in the details
struct BookFacts: View {
    @Environment(AppModel.self) private var model
    let book: Book
    let custom: [CustomColumnValue]

    var body: some View {
        if hasAbout { about }
        if !book.files.isEmpty { files }
        if !book.identifiers.isEmpty { IdentifierBox(identifiers: book.identifiers) }
    }

    private var published: String? { book.pubdate.map(Self.readable) }

    private var languages: String {
        book.languages.map { Locale.current.localizedString(forIdentifier: $0) ?? $0 }.joined(separator: ", ")
    }

    private var length: String {
        [book.pages.map { $0 == 1 ? "1 page" : "\($0.formatted()) pages" }, book.words.map { "\($0.formatted()) words" }]
            .compactMap { $0 }.joined(separator: ", ")
    }

    private var rows: [(name: String, value: String)] {
        let all = [("Publisher", book.publisher ?? ""), ("Published", published ?? ""), ("Language", languages), ("Length", length)]
            + custom.map { ($0.name, $0.value) }
        return all.filter { !$0.1.isEmpty }
    }

    private var hasAbout: Bool { book.ratingHalfStars != nil || !book.tags.isEmpty || !rows.isEmpty }

    private var about: some View {
        FactBox("About") {
            if let rating = book.ratingHalfStars {
                FactRow("Rating") { Stars(halves: Int(rating)) }
            }
            ForEach(rows, id: \.name) { row in
                FactRow(row.name) { Text(row.value).textSelection(.enabled) }
            }
            if !book.tags.isEmpty {
                FlowLayout(spacing: 6) {
                    ForEach(book.tags, id: \.self) { tag in
                        Button { model.filter = .tag(tag) } label: {
                            Text(tag).font(.caption).lineLimit(1)
                                .padding(.horizontal, 9).padding(.vertical, 4)
                                .background(.quaternary, in: .capsule)
                                .contentShape(.capsule)
                        }
                        .buttonStyle(.plain)
                        .help("Show all books with this tag")
                    }
                }
                .padding(.top, 2)
            }
        }
    }

    private var files: some View {
        FactBox(book.files.count == 1 ? "File" : "Files") {
            ForEach(book.files, id: \.id) { file in
                HStack(spacing: 10) {
                    Text(file.format.uppercased()).font(.caption2.bold()).foregroundStyle(.secondary)
                        .frame(width: 42, height: 26)
                        .background(.quaternary, in: .rect(cornerRadius: 5))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(file.name).lineLimit(1).truncationMode(.middle).help(file.name)
                        HStack(spacing: 6) {
                            Text(Int64(file.size).formatted(.byteCount(style: .file))).foregroundStyle(.secondary)
                            if file.missing { Text("Missing").foregroundStyle(.orange) }
                            if file.hasOriginal { Text("Changed by a tool").foregroundStyle(.secondary) }
                        }
                        .font(.caption)
                    }
                    Spacer(minLength: 0)
                    if !file.missing {
                        Button("Show in Finder", systemImage: "folder") {
                            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: file.path)])
                        }
                        .labelStyle(.iconOnly).buttonStyle(.borderless).help("Show in Finder")
                    }
                }
            }
        }
    }

    /// Dates of which only the year is known are kept as the first of January
    static func readable(_ date: String) -> String {
        let parts = date.prefix(10).split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return date }
        if parts[1] == 1, parts[2] == 1 { return String(parts[0]) }
        guard let day = Calendar(identifier: .gregorian).date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2])) else { return date }
        return day.formatted(date: .long, time: .omitted)
    }
}

/// Those that mean something to a person, and the rest when asked for
private struct IdentifierBox: View {
    let identifiers: [String: String]
    @State private var showsAll = false

    private var known: [Identifier] { Identifier.known.compactMap { kind in identifiers[kind].map { Identifier(kind: kind, value: $0) } } }
    private var others: [Identifier] {
        identifiers.filter { !Identifier.known.contains($0.key) }.sorted { $0.key < $1.key }.map { Identifier(kind: $0.key, value: $0.value) }
    }

    var body: some View {
        FactBox("Identifiers") {
            ForEach(known, id: \.kind, content: row)
            if known.isEmpty || showsAll { ForEach(others, id: \.kind, content: row) }
            if !known.isEmpty, !others.isEmpty {
                Button(showsAll ? "Show Fewer" : "Show \(others.count) More") { showsAll.toggle() }
                    .buttonStyle(.link).font(.caption)
            }
        }
    }

    private func row(_ item: Identifier) -> some View {
        FactRow(item.name) {
            Group {
                if let url = item.url {
                    Link(item.value, destination: url).help(url.absoluteString)
                } else {
                    Text(item.value).textSelection(.enabled).help(item.value)
                }
            }
            .monospacedDigit().lineLimit(1).truncationMode(.middle)
        }
        .contextMenu {
            Button("Copy") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(item.value, forType: .string)
            }
        }
    }
}

struct Identifier {
    static let known = ["isbn", "goodreads", "amazon", "mobi-asin", "google", "doi"]
    let kind: String
    let value: String

    var name: String {
        switch kind {
        case "isbn": "ISBN"
        case "goodreads": "Goodreads"
        case "amazon": "Amazon"
        case "mobi-asin": "Kindle"
        case "google": "Google Books"
        case "doi", "uuid", "uri", "url": kind.uppercased()
        default: kind
        }
    }

    /// The page of the book, only opened when clicked
    var url: URL? {
        let start: String? = switch kind {
        case "isbn": "https://openlibrary.org/isbn/"
        case "goodreads": "https://www.goodreads.com/book/show/"
        case "amazon", "mobi-asin": "https://www.amazon.com/dp/"
        case "google": "https://books.google.com/books?id="
        case "doi": "https://doi.org/"
        default: nil
        }
        let plain = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-._/()"))
        guard let start, let end = value.addingPercentEncoding(withAllowedCharacters: plain) else { return nil }
        return URL(string: start + end)
    }
}

private struct FactBox<Content: View>: View {
    let title: String
    @ViewBuilder let content: Content

    init(_ title: String, @ViewBuilder content: () -> Content) {
        self.title = title
        self.content = content()
    }

    var body: some View {
        GroupBox(title) {
            VStack(alignment: .leading, spacing: 9) { content }
                .font(.callout)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(4)
        }
    }
}

private struct FactRow<Value: View>: View {
    let name: String
    @ViewBuilder let value: Value

    init(_ name: String, @ViewBuilder value: () -> Value) {
        self.name = name
        self.value = value()
    }

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text(name).foregroundStyle(.secondary).lineLimit(1).layoutPriority(1)
            Spacer(minLength: 0)
            value.multilineTextAlignment(.trailing)
        }
        .accessibilityElement(children: .combine)
    }
}

private struct Stars: View {
    let halves: Int

    var body: some View {
        HStack(spacing: 2) {
            ForEach(0 ..< 5, id: \.self) { star in
                let isLit = halves > star * 2
                Image(systemName: halves >= star * 2 + 2 ? "star.fill" : isLit ? "star.leadinghalf.filled" : "star")
                    .foregroundStyle(isLit ? AnyShapeStyle(.yellow) : AnyShapeStyle(.tertiary))
            }
        }
        .imageScale(.small)
        .accessibilityElement()
        .accessibilityLabel("\((Double(halves) / 2).formatted()) of 5 stars")
        .help("\((Double(halves) / 2).formatted()) of 5")
    }
}

/// Goes on in the next line when a line is full
private struct FlowLayout: Layout {
    let spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        arrange(subviews, width: proposal.width ?? .infinity).size
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, frame) in zip(subviews, arrange(subviews, width: bounds.width).frames) {
            view.place(at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY), proposal: ProposedViewSize(frame.size))
        }
    }

    private func arrange(_ subviews: Subviews, width: CGFloat) -> (size: CGSize, frames: [CGRect]) {
        var (x, y, line, widest): (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
        let frames = subviews.map { view in
            var size = view.sizeThatFits(.unspecified)
            size.width = min(size.width, width)
            if x > 0, x + size.width > width { (x, y, line) = (0, y + line + spacing, 0) }
            let frame = CGRect(origin: CGPoint(x: x, y: y), size: size)
            x += size.width + spacing
            line = max(line, size.height)
            widest = max(widest, frame.maxX)
            return frame
        }
        return (CGSize(width: widest, height: y + line), frames)
    }
}
