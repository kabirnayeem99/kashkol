import SwiftUI
import UniformTypeIdentifiers

@main
struct KashkolApp: App {
    @NSApplicationDelegateAdaptor private var delegate: AppDelegate
    @State private var model = AppModel()

    var body: some Scene {
        Window("Kashkol", id: "main") {
            ContentView()
                .environment(model)
                .frame(minWidth: 860, minHeight: 500)
                .task {
                    delegate.model = model
                    await model.openLast()
                }
        }
        .defaultSize(width: 1240, height: 780)
        .commands {
            AppCommands(model: model)
        }

        WindowGroup(id: "reader", for: Int64.self) { $id in
            if let id { ReaderWindow(id: id).environment(model) }
        }
        .defaultSize(Preferences.readerWindowSize)
        .restorationBehavior(.disabled)

        Settings { SettingsView().environment(model) }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    @MainActor var model: AppModel?

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    @MainActor func applicationWillTerminate(_ notification: Notification) { model?.quit() }
}

struct AppCommands: Commands {
    let model: AppModel
    @FocusedValue(\.reader) private var reader
    @AppStorage("showAsList") private var showAsList = false
    @AppStorage("showDetails") private var showDetails = true

    private var books: [Book] {
        if let reader { reader.openBook.book.map { [$0] } ?? [] } else { model.selectedBooks }
    }

    var body: some Commands {
        CommandGroup(replacing: .appInfo) { Button("About Kashkol") { AboutView.show() } }
        CommandGroup(replacing: .newItem) {
            Button("Add Books…") { chooseBooks(model) }
                .keyboardShortcut("o")
                .disabled(model.core == nil)
            Button("Import from calibre…") { chooseCalibre(model) }
                .disabled(model.core == nil || model.task != nil)
            Button("Add an E-reader Disk…") { model.chooseEReader() }
                .disabled(model.core == nil)
            Divider()
            Button("Choose Library Folder…") { chooseLibrary(model) }
            Button("Update Library") { Task { await model.scan() } }
                .keyboardShortcut("r")
                .disabled(model.core == nil)
            Button("Write Details into All EPUB Files…") { model.writeIntoEveryEpub() }
                .disabled(model.core == nil || model.task != nil)
        }
        CommandGroup(after: .textEditing) {
            Divider()
            Button("Search Library") { model.search(.library) }
                .keyboardShortcut(reader == nil ? KeyboardShortcut("f") : nil)
                .disabled(model.core == nil || reader != nil)
            Button("Search Inside Books") { model.search(.inside) }
                .keyboardShortcut("f", modifiers: [.command, .shift])
                .disabled(model.core == nil || reader != nil)
        }
        CommandGroup(before: .sidebar) {
            Group {
                Toggle("As Covers", isOn: Binding(get: { !showAsList }, set: { _ in showAsList = false })).keyboardShortcut("1")
                Toggle("As List", isOn: Binding(get: { showAsList }, set: { _ in showAsList = true })).keyboardShortcut("2")
                Menu("Sort By") { SortChoices(model: model) }
                Divider()
                Toggle("Show Details", isOn: $showDetails).keyboardShortcut("i", modifiers: [.command, .option])
            }
            .disabled(model.core == nil || reader != nil)
            Divider()
        }
        CommandMenu("Go") {
            if let reader { ReaderGoItems(controls: reader) } else { LibraryGoItems(model: model) }
        }
        CommandMenu("Book") {
            BookActions(model: model, books: books, isReading: reader != nil)
                .disabled(model.sheet != nil || model.report != nil)
        }
    }
}

private struct LibraryGoItems: View {
    let model: AppModel

    var body: some View {
        let places: [(String, LibraryFilter)] = [
            ("All Books", .all), ("Reading", .reading), ("Unread", .unread), ("Finished", .finished), ("On Hold", .setAside),
            ("KOReader", .koreader), ("AI Suggestions", .suggestions),
        ]
        ForEach(places.enumerated().map { $0 }, id: \.offset) { index, place in
            Button(place.0) { model.filter = place.1 }
                .keyboardShortcut(KeyEquivalent(Character(String(index + 1))), modifiers: [.command, .option])
        }
        .disabled(model.core == nil)
    }
}

struct SortChoices: View {
    @Bindable var model: AppModel

    var body: some View {
        Picker("Sort by", selection: $model.sort) {
            ForEach(SortBy.all, id: \.field) { Text($0.name).tag($0.field) }
        }
        .pickerStyle(.inline)
        Toggle("Descending", isOn: $model.descending)
    }
}

struct BookActions: View {
    let model: AppModel
    let books: [Book]
    var isReading = false

    private var ids: [Int64] { books.map(\.id) }

    var body: some View {
        Group {
            Button("Open") { if !isForText(#selector(NSResponder.moveToEndOfDocument(_:))) { model.openFromShelf(books) } }
                .keyboardShortcut(.downArrow)
                .disabled(isReading)
            Button("Open in Other App") { books.prefix(5).forEach(model.openInOtherApp) }
            Button("Show in Finder") { model.showInFinder(books) }
            Button("Edit Details…") { model.sheet = .edit(ids) }
                .keyboardShortcut("e")
                .disabled(isReading)
            Button("Choose Cover…") { if let book = books.first { chooseCover(model, of: book.id) } }
                .disabled(books.count != 1)
            Divider()
            Button("Send to KOReader") { model.send(ids) }
                .keyboardShortcut("d")
                .disabled(!model.ereaderIsPresent)
            ForEach(model.ereaders.list) { ereader in
                Button("Send to \(ereader.name)") { model.send(books, to: ereader) }
            }
            Button("Send by Email…") { model.email(books) }
            Menu("Reading Status") {
                ForEach(ReadingStatus.all, id: \.self) { status in
                    Button(status.title, systemImage: status.symbol) {
                        if isReading, status == .finished, books.first?.status != .finished { ids.first.flatMap { model.openBooks[$0] }?.celebrate() }
                        model.setStatus(Set(ids), status)
                    }
                }
            }
            Button("Blow Off Dust") { if let folder = model.folder { ShelfDust.shared.blow(books, in: folder) } }
                .disabled(!books.contains { book in model.folder.map { ShelfDust.shared.level(of: book, in: $0) > 0 } ?? false })
            Divider()
            Menu("Tools") { ToolButtons(model: model, books: books) }
                .disabled(isReading)
            Button("Restore Original File…") { restoreOriginalFiles(model, books) }
                .disabled(isReading || !books.contains(where: \.hasOriginals))
            Divider()
            Button("Delete…", role: .destructive) { if !isForText(#selector(NSResponder.deleteToBeginningOfLine(_:))) { model.sheet = .delete(ids) } }
                .keyboardShortcut(.delete)
                .disabled(isReading)
        }
        .disabled(books.isEmpty)
    }
}

@MainActor
func choose(files: Bool, types: [UTType] = [], folders: Bool = true, message: String = "", then use: @escaping ([URL]) -> Void) {
    let panel = NSOpenPanel()
    panel.canChooseFiles = files
    panel.canChooseDirectories = folders
    panel.allowedContentTypes = types
    panel.canCreateDirectories = !files
    panel.allowsMultipleSelection = files
    panel.message = message
    if panel.runModal() == .OK { use(panel.urls) }
}

@MainActor
func chooseBooks(_ model: AppModel) {
    choose(files: true, types: bookFormats().compactMap { UTType(filenameExtension: $0) }, message: "Choose books, or folders with books in them.") { model.add($0) }
}

@MainActor
func chooseCover(_ model: AppModel, of id: Int64) {
    choose(files: true, types: [.image], folders: false) { urls in
        guard let url = urls.first else { return }
        do { model.setCover(id, try Data(contentsOf: url)) } catch { model.show(error, "The picture could not be read") }
    }
}

@MainActor
func restoreOriginalFiles(_ model: AppModel, _ books: [Book]) {
    let changed = books.filter(\.hasOriginals)
    let question = NSAlert()
    question.messageText = changed.count == 1
        ? "Restore the original file of “\(changed[0].title)”?"
        : "Restore the original files of \(amount(changed.count))?"
    question.informativeText = "Changes made to the file are undone. What you edited stays in the library, and is written into the file again when you next edit the book."
    question.addButton(withTitle: "Restore")
    question.addButton(withTitle: "Cancel")
    if question.runModal() == .alertFirstButtonReturn { model.restoreOriginals(changed) }
}

@MainActor
func chooseLibrary(_ model: AppModel) {
    choose(files: false, message: "Choose the folder for your books. A new, empty folder is best.") { urls in
        guard let url = urls.first else { return }
        let isLibrary = FileManager.default.fileExists(atPath: url.appending(path: ".library/library.db").path)
        let contents = (try? FileManager.default.contentsOfDirectory(at: url, includingPropertiesForKeys: nil, options: .skipsHiddenFiles)) ?? []
        if !isLibrary, !contents.isEmpty {
            let question = NSAlert()
            question.messageText = "This folder is not empty"
            question.informativeText = "Books and documents directly in “\(url.lastPathComponent)” will become part of the library, and are renamed when you edit them. A new folder is safer."
            question.addButton(withTitle: "Cancel")
            question.addButton(withTitle: "Use This Folder")
            guard question.runModal() == .alertSecondButtonReturn else { return }
        }
        Task { await model.open(url) }
    }
}

@MainActor
func chooseCalibre(_ model: AppModel) {
    choose(files: false, message: "Choose your calibre library, the folder that has metadata.db in it. It is only read, never changed.") { urls in
        if let url = urls.first { model.importCalibre(url) }
    }
}
