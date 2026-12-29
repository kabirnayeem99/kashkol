import AppKit

/// The message that Send by Email opens. Kashkol never sends it itself.
struct EmailDraft: Equatable {
    var recipients: [String]
    var subject: String
    var items: [URL] = []
    /// What the user should know before it opens
    var notes: [String] = []

    static let mailLimit: UInt64 = 25_000_000
    static let kindleLimit: UInt64 = 200_000_000

    init(_ books: [Book], address: String) {
        recipients = address.listItems
        subject = books.count == 1 ? books[0].title : amount(books.count)
        let isKindle = recipients.contains { $0.lowercased().contains("@kindle.") || $0.lowercased().hasSuffix("@free.kindle.com") }
        var size: UInt64 = 0
        for book in books {
            let files = book.files.filter { !$0.missing }
            let preferred = ["epub", "kepub", "pdf", "azw3", "mobi"].lazy.compactMap { format in files.first { $0.format == format } }.first
            guard let file = preferred ?? files.first else {
                notes.append("“\(book.title)” is left out, as its file is missing.")
                continue
            }
            // A kepub.epub goes as the EPUB its name says it is
            if isKindle, !["epub", "pdf"].contains(file.url.pathExtension.lowercased()) {
                notes.append("“\(book.title)” is left out: Send to Kindle takes EPUB and PDF, not \(file.format.uppercased()).")
                continue
            }
            items.append(file.url)
            size += file.size
        }
        if size > Self.mailLimit {
            var note = "The attachments are \(Int64(size).formatted(.byteCount(style: .file))). Many mail services stop at about 25 MB."
            if isKindle {
                note += size > Self.kindleLimit
                    ? " Send to Kindle takes no more than 200 MB, even on its website."
                    : " Send to Kindle’s website takes up to 200 MB."
            }
            notes.append(note)
        }
    }
}

extension AppModel {
    func email(_ books: [Book]) {
        let draft = EmailDraft(books, address: UserDefaults.standard.string(forKey: "sendEmail") ?? "")
        let notes = draft.notes.joined(separator: "\n\n")
        guard !draft.items.isEmpty else {
            alert = Alert(title: "There is nothing to send", message: notes)
            return
        }
        if !draft.notes.isEmpty {
            let question = NSAlert()
            question.messageText = "Before you send"
            question.informativeText = notes
            question.addButton(withTitle: "Open Message")
            question.addButton(withTitle: "Cancel")
            guard question.runModal() == .alertFirstButtonReturn else { return }
        }
        guard let service = NSSharingService(named: .composeEmail), service.canPerform(withItems: draft.items) else {
            alert = Alert(title: "No mail app is set up", message: "Add your account in the Mail app, or choose another mail app as the default in its settings, then try again. You can also attach the file yourself: choose Show in Finder.")
            return
        }
        service.recipients = draft.recipients
        service.subject = draft.subject
        service.perform(withItems: draft.items)
    }
}

private extension BookFile {
    var url: URL { URL(fileURLWithPath: path) }
}
