import SwiftUI

struct InsideView: View {
    @Environment(AppModel.self) private var model
    @State private var selected: String?
    @FocusState private var hasFocus: Bool

    /// The rows of all books are in one list, so their names must not meet.
    /// A new arrival makes new rows, which rise.
    fileprivate static func row(_ arrival: Int, _ book: Int64, _ index: Int) -> String { "\(arrival) \(book) \(index)" }

    private func openSelected() -> KeyPress.Result {
        let inside = model.inside
        for found in inside.results {
            for (index, hit) in found.hits.enumerated() where Self.row(inside.arrival.number, found.id, index) == selected {
                model.open(hit, of: found.book)
                return .handled
            }
        }
        return .ignored
    }

    private var wanted: String { model.query.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        VStack(spacing: 0) {
            if let progress = model.indexer.progress {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("Reading \(progress.done) of \(amount(progress.total))").monospacedDigit()
                }
                .font(.callout).foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16).padding(.vertical, 6)
                Divider()
            }
            content.frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .navigationTitle("Inside Books")
        .navigationSubtitle(subtitle)
    }

    private var subtitle: String {
        let count = model.inside.results.count
        if wanted.isEmpty || count == 0 { return "" }
        return count >= SearchInsideBooks.books ? "The first \(count) books" : amount(count)
    }

    @ViewBuilder private var content: some View {
        let inside = model.inside
        if wanted.isEmpty {
            ContentUnavailableView(
                "Search Inside Books", systemImage: "text.magnifyingglass",
                description: Text("Type words to find them in the text of your books. Put them in quotes to find them next to each other.")
            )
        } else if !inside.results.isEmpty {
            // Where each book's sentences start among all of them
            let starts = inside.results.reduce(into: [0]) { $0.append($0.last! + $1.hits.count) }
            List(selection: $selected) {
                ForEach(Array(inside.results.enumerated()), id: \.element.id) { index, found in
                    Section { InsideBookResult(found: found, start: starts[index]) { selected = $0 } }
                }
            }
            .listStyle(.inset)
            .focused($hasFocus)
            .onKeyPress(.return) { openSelected() }
            .takesFocus($hasFocus)
            .onChange(of: hasFocus) {
                if hasFocus, selected == nil, let first = inside.results.first { selected = Self.row(inside.arrival.number, first.id, 0) }
            }
        } else if inside.answered == wanted {
            ContentUnavailableView(
                "Nothing Found", systemImage: "magnifyingglass",
                description: Text(model.indexer.progress == nil
                    ? "Scanned pages are only pictures, so they have no text to search in."
                    : "Some books are still being read. Scanned pages are only pictures, so they have no text to search in.")
            )
        } else {
            ProgressView().controlSize(.small)
        }
    }
}

private struct InsideBookResult: View {
    @Environment(AppModel.self) private var model
    let found: SearchInsideBooks.Found
    let start: Int
    let select: (String) -> Void

    private struct Row: Identifiable {
        let id: String
        let order: Int
        let hit: InsideMatch
    }

    var body: some View {
        let book = found.book
        HStack(spacing: 12) {
            CoverView(book: book, pixels: 160).frame(width: 40, height: 58)
            VStack(alignment: .leading, spacing: 2) {
                Text(book.title).font(.headline).lineLimit(2)
                Text(book.authorText).foregroundStyle(.secondary).lineLimit(1)
                Text(found.count == 1 ? "1 passage" : "\(found.count) passages").font(.caption).foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 4)
        .selectionDisabled()
        .contextMenu { BookActions(model: model, books: [book]) }
        let arrival = model.inside.arrival
        ForEach(found.hits.enumerated().map { Row(id: InsideView.row(arrival.number, book.id, $0.offset), order: start + $0.offset, hit: $0.element) }) { row in
            InsideHitRow(hit: row.hit) {
                select(row.id)
                model.open(row.hit, of: book)
            }
                .modifier(RiseIn(order: row.order, since: arrival.at))
        }
        if model.inside.expanded.contains(book.id) {
            if found.count > SearchInsideBooks.all {
                Text("Only the first \(SearchInsideBooks.all) are shown.").font(.caption).foregroundStyle(.secondary).selectionDisabled()
            }
            Button("Show Fewer") { model.inside.showFewer(book.id) }.buttonStyle(.link).padding(.leading, 52).selectionDisabled()
        } else if found.count > found.hits.count {
            Button("Show All \(found.count)") {
                if let core = model.core { model.inside.showAll(book.id, core: core) }
            }
            .buttonStyle(.link).padding(.leading, 52).selectionDisabled()
        }
    }
}

private struct InsideHitRow: View {
    let hit: InsideMatch
    let open: () -> Void

    private var place: String {
        if let page = hit.page { return "Page \(page)" }
        if !hit.chapter.isEmpty { return hit.chapter }
        return hit.progress < 1 ? "At the start" : "\(shownPercent(progress: hit.progress))%"
    }

    var body: some View {
        Button(action: open) {
            VStack(alignment: .leading, spacing: 2) {
                Text("\(Text(hit.before))\(Text(hit.matched).bold().customAttribute(MatchedWord()))\(Text(hit.after))")
                    .lineLimit(5)
                Text(place).font(.caption).foregroundStyle(.secondary)
            }
            .natural(hit.matched + hit.before)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.vertical, 3).padding(.leading, 52)
    }
}
