import SwiftUI

struct SearchHelpButton: View {
    @Environment(AppModel.self) private var model
    @State private var isShown = false

    var body: some View {
        Button("Search Words", systemImage: "questionmark.circle") { isShown.toggle() }
            .help("What you can type in the search field")
            .popover(isPresented: $isShown, arrowEdge: .bottom) {
                SearchHelp { example in
                    model.searchScope = .library
                    switch model.filter {
                    case .koreader, .suggestions, .ereader: model.filter = .all
                    default: break
                    }
                    model.query = example
                    isShown = false
                }
            }
    }
}

struct SearchHelp: View {
    static let sections: [(title: String, rows: [(what: String, example: String)])] = [
        ("Words", [
            ("In one field", "author:iqbal"),
            ("Several words", "title:\"war and peace\""),
            ("The whole value", "tag:=poetry"),
            ("Also", "series:dune publisher:penguin"),
            ("In the description", "description:istanbul"),
        ]),
        ("Combine", [
            ("Either", "tag:poetry or tag:drama"),
            ("Leave out", "tag:horror not author:stoker"),
            ("Group", "(tag:poetry or tag:drama) rating:>=4"),
        ]),
        ("The book", [
            ("Language", "language:urdu"),
            ("File format", "format:pdf"),
            ("ISBN", "isbn:978"),
            ("Without a cover", "cover:false"),
        ]),
        ("Reading", [
            ("Reading Status", "status:\"on hold\""),
            ("Read so far", "progress:>50"),
            ("With highlights", "highlights:true"),
            ("Read since", "last_read:>=30daysago"),
        ]),
        ("Numbers and dates", [
            ("Stars", "rating:>=4"),
            ("Length", "pages:<200"),
            ("Published", "pubdate:<1900"),
            ("Added", "added:>2026-01-01"),
        ]),
    ]

    let use: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ScrollView {
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 14, verticalSpacing: 4) {
                    ForEach(Self.sections, id: \.title) { section in
                        Text(section.title).font(.headline).padding(.top, 6).gridCellColumns(2)
                        ForEach(section.rows, id: \.example) { row in
                            GridRow {
                                Text(row.what).foregroundStyle(.secondary)
                                Button(row.example) { use(row.example) }
                                    .buttonStyle(.link).font(.callout.monospaced())
                            }
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            Divider()
            Text("field:true and field:false find books with and without a value. Your own columns are #label:.")
                .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
        .padding(16)
        .frame(width: 440, height: 500)
    }
}
