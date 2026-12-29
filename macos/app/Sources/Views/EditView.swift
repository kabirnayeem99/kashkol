import SwiftUI

struct EditView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let books: [Book]
    @State private var form = Form()
    @State private var isSaving = false

    struct Form: Equatable {
        var title = "", authors = "", tags = "", series = "", seriesIndex = ""
        var publisher = "", pubdate = "", languages = "", identifiers = "", description = ""
        var rating = -1

        init() {}

        init(_ b: Book) {
            title = b.title
            authors = b.authors.joined(separator: " & ")
            tags = b.tags.joined(separator: ", ")
            series = b.series ?? ""
            seriesIndex = b.seriesIndex.map { String(format: "%g", $0) } ?? ""
            publisher = b.publisher ?? ""
            pubdate = b.pubdate ?? ""
            languages = b.languages.joined(separator: ", ")
            identifiers = b.identifiers.sorted { $0.key < $1.key }.map { "\($0.key):\($0.value)" }.joined(separator: ", ")
            description = b.description ?? ""
            rating = Int(b.ratingHalfStars ?? 0)
        }
    }

    private var isSingle: Bool { books.count == 1 }
    private var original: Form { isSingle ? Form(books[0]) : Form() }
    private var hasBadNumber: Bool {
        if form.seriesIndex.isEmpty { return !original.seriesIndex.isEmpty && !form.series.isEmpty }
        return Double(form.seriesIndex) == nil
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(isSingle ? "Edit Details" : "Edit \(books.count) Books").font(.title2.bold()).padding([.horizontal, .top], 20)
            if !isSingle {
                Text("Only what you fill in changes. Tags are added to those the books have.")
                    .foregroundStyle(.secondary).padding(.horizontal, 20).padding(.top, 4)
            }
            SwiftUI.Form {
                Section {
                    if isSingle { TextField("Title", text: $form.title) }
                    TextField("Authors", text: $form.authors, prompt: Text("Separate with &"))
                    TextField(isSingle ? "Tags" : "Add tags", text: $form.tags, prompt: Text("Separate with commas"))
                    TextField("Series", text: $form.series)
                    if isSingle { TextField("Number in series", text: $form.seriesIndex) }
                    Picker("Rating", selection: $form.rating) {
                        if !isSingle { Text("No change").tag(-1) }
                        Text("None").tag(0)
                        ForEach(1..<11) { Text("\((Double($0) / 2).formatted()) stars").tag($0) }
                    }
                }
                Section {
                    TextField("Publisher", text: $form.publisher)
                    if isSingle { TextField("Published", text: $form.pubdate, prompt: Text("YYYY-MM-DD")) }
                    TextField("Languages", text: $form.languages, prompt: Text("Codes, such as urd, eng"))
                    if isSingle { TextField("Identifiers", text: $form.identifiers, prompt: Text("isbn:9780000000000")) }
                }
                if isSingle {
                    Section("Description") {
                        TextEditor(text: $form.description).font(.body).frame(minHeight: 110)
                    }
                }
            }
            .formStyle(.grouped)
            HStack {
                if hasBadNumber { Text("The book needs a number in the series").foregroundStyle(.red) }
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Save") { save() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(isSaving || hasBadNumber || form == original || (isSingle && form.title.isEmpty))
            }
            .padding(20)
        }
        .frame(width: 540, height: isSingle ? 680 : 480)
        .onAppear { form = original }
    }

    private func save() {
        isSaving = true
        let (new, old, single) = (form, original, isSingle)
        Task {
            let saved = await model.update(books.map(\.id)) { Self.update(new, old, for: $0, single: single) }
            isSaving = false
            if saved { dismiss() }
        }
    }

    nonisolated private static func update(_ new: Form, _ old: Form, for book: Book, single: Bool) -> DetailsChange {
        func changed(_ field: KeyPath<Form, String>) -> String? { new[keyPath: field] == old[keyPath: field] ? nil : new[keyPath: field] }
        let authors = changed(\.authors).map { $0.split(whereSeparator: { "&;".contains($0) }).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty } }
        var tags = changed(\.tags)?.listItems
        if !single, let added = tags { tags = book.tags + added.filter { !book.tags.contains($0) } }
        let identifiers = changed(\.identifiers).map { text in
            Dictionary(text.listItems.compactMap { item -> (String, String)? in
                let parts = item.split(separator: ":", maxSplits: 1).map(String.init)
                return parts.count == 2 ? (parts[0], parts[1]) : nil
            }, uniquingKeysWith: { $1 })
        }
        return DetailsChange(
            title: changed(\.title), authors: authors, tags: tags, series: changed(\.series),
            seriesIndex: changed(\.seriesIndex).flatMap(Double.init),
            ratingHalfStars: new.rating == old.rating ? nil : UInt8(new.rating),
            publisher: changed(\.publisher), pubdate: changed(\.pubdate),
            languages: changed(\.languages)?.listItems, description: changed(\.description), identifiers: identifiers
        )
    }
}

struct DeleteView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let ids: [Int64]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(ids.count == 1 ? "Delete this book?" : "Delete \(ids.count) books?").font(.title2.bold())
            Text("The files move to the hidden folder .library/trash inside your library. Copies on an e-reader stay there.")
                .foregroundStyle(.secondary)
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Delete", role: .destructive) {
                    model.delete(Set(ids))
                    dismiss()
                }
                // Not Return, which is pressed too easily
                .keyboardShortcut(.delete)
                .help("Command-Delete")
            }
        }
        .padding(20)
        .frame(width: 420)
    }
}
