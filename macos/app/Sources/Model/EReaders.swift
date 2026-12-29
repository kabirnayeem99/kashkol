import AppKit
import DiskArbitration
import Observation

enum EReaderKind {
    case kindle, kobo, pocketBook, other

    /// What a disk with these folders is, if it is surely an e-reader. Looks only at `root`.
    static func of(_ root: URL) -> EReaderKind? {
        if isFolder(root, ".kobo") { return .kobo }
        if isFolder(root, "system/config"), isFolder(root, "applications") || isFolder(root, "system/profiles") { return .pocketBook }
        if isFolder(root, "documents"), isFolder(root, "system") { return .kindle }
        return nil
    }

    func booksFolder(on root: URL) -> URL {
        switch self {
        case .kindle: root.appending(path: "documents")
        case .kobo: root
        case .pocketBook, .other: ["Books", "books"].first { isFolder(root, $0) }.map { root.appending(path: $0) } ?? root
        }
    }

    static func hasKOReader(_ root: URL) -> Bool {
        ["koreader", ".adds/koreader", "applications/koreader"].contains { isFolder(root, $0) }
    }

    /// The formats the e-reader can open, the best first
    func formats(koreader: Bool) -> [String] {
        switch self {
        case .kindle:
            koreader ? ["epub", "azw3", "mobi", "pdf", "azw", "fb2", "djvu", "cbz", "cbr"] : ["azw3", "kfx", "mobi", "azw", "pdf", "epub"]
        case .kobo:
            ["kepub", "epub", "pdf", "mobi", "cbz", "cbr"] + (koreader ? ["azw3", "azw", "fb2", "djvu"] : [])
        case .pocketBook, .other:
            ["epub", "pdf", "fb2", "mobi", "azw3", "azw", "djvu", "cbz", "cbr"]
        }
    }
}

private func isFolder(_ root: URL, _ path: String) -> Bool {
    var folder: ObjCBool = false
    return FileManager.default.fileExists(atPath: root.appending(path: path).path, isDirectory: &folder) && folder.boolValue
}

/// What macOS says about a mounted disk
struct VolumeTraits: Equatable {
    var isLocal = false
    var isStartupDisk = false
    var isRemovable = false
    var isInternal = true
    var isDiskImage = false
    var isTimeMachine = false

    var mayBeEReader: Bool {
        isLocal && !isStartupDisk && !isDiskImage && !isTimeMachine && (isRemovable || !isInternal)
    }

    static func of(_ volume: URL) -> VolumeTraits {
        var traits = VolumeTraits()
        let values = try? volume.resourceValues(forKeys: [.volumeIsLocalKey, .volumeIsRootFileSystemKey, .volumeIsRemovableKey, .volumeIsInternalKey])
        traits.isLocal = values?.volumeIsLocal ?? false
        traits.isStartupDisk = values?.volumeIsRootFileSystem ?? false
        traits.isRemovable = values?.volumeIsRemovable ?? false
        traits.isInternal = values?.volumeIsInternal ?? !traits.isRemovable
        if let session = DASessionCreate(nil), let disk = DADiskCreateFromVolumePath(nil, session, volume as CFURL),
           let description = DADiskCopyDescription(disk) as? [String: Any] {
            traits.isDiskImage = description[kDADiskDescriptionDeviceProtocolKey as String] as? String == "Virtual Interface"
        }
        // Only now look at what is on it, and only if it could be an e-reader at all
        if traits.mayBeEReader {
            traits.isTimeMachine = ["Backups.backupdb", "backup_manifest.plist"].contains {
                FileManager.default.fileExists(atPath: volume.appending(path: $0).path)
            }
        }
        return traits
    }
}

struct EReaderBook: Identifiable, Equatable, Sendable {
    let url: URL
    let size: Int64
    var id: URL { url }
    var title: String { url.deletingPathExtension().lastPathComponent.replacingOccurrences(of: ".kepub", with: "") }
    var format: String { url.lastPathComponent.lowercased().hasSuffix(".kepub.epub") ? "kepub" : url.pathExtension.lowercased() }
}

struct EReader: Identifiable, Equatable, Sendable {
    let root: URL
    let name: String
    let kind: EReaderKind
    let device: dev_t
    var hasKOReader = false
    /// Kashkol runs on it, and noted something there
    var hasKashkol = false
    var freeSpace: Int64?
    var books: [EReaderBook] = []

    /// KOReader or Kashkol may have noted how far books are read
    var hasReadingData: Bool { hasKashkol || (kind == .kindle && hasKOReader) }

    var id: URL { root }
    var booksFolder: URL { kind.booksFolder(on: root) }

    /// Reads the disk, so not for the main thread
    static func read(_ root: URL, name: String, kind: EReaderKind) -> EReader? {
        guard let device = EReaderCopy.deviceID(root) else { return nil }
        var ereader = EReader(root: root, name: name, kind: kind, device: device)
        ereader.hasKOReader = EReaderKind.hasKOReader(root)
        ereader.hasKashkol = kind == .kindle && isFolder(root, "kashkol/data/store")
        var system = statfs()
        if statfs(root.path, &system) == 0 { ereader.freeSpace = Int64(system.f_bavail) * Int64(system.f_bsize) }
        let formats = Set(bookFormats())
        let files = FileManager.default.enumerator(
            at: ereader.booksFolder, includingPropertiesForKeys: [.fileSizeKey, .isRegularFileKey],
            options: [.skipsHiddenFiles, .skipsPackageDescendants])
        while let url = files?.nextObject() as? URL, ereader.books.count < 5000 {
            // Kindles keep notes about each book in a .sdr folder
            if url.pathExtension == "sdr" { files?.skipDescendants() }
            guard formats.contains(url.pathExtension.lowercased()),
                  let values = try? url.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey]), values.isRegularFile == true else { continue }
            ereader.books.append(EReaderBook(url: url, size: Int64(values.fileSize ?? 0)))
        }
        ereader.books.sort { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
        return ereader
    }
}

/// The e-readers that are plugged in
@MainActor @Observable
final class EReaders {
    private(set) var list: [EReader] = []
    @ObservationIgnored private var observers: [NSObjectProtocol] = []
    /// Called once when an e-reader that may have reading data appears
    @ObservationIgnored var foundReadingData: ((EReader) -> Void)?

    /// Not called in tests, which never look at the disks of this Mac
    func start() {
        guard observers.isEmpty else { return }
        let center = NSWorkspace.shared.notificationCenter
        for name in [NSWorkspace.didMountNotification, NSWorkspace.didUnmountNotification, NSWorkspace.didRenameVolumeNotification] {
            observers.append(center.addObserver(forName: name, object: nil, queue: .main) { [weak self] note in
                let volume = note.userInfo?[NSWorkspace.volumeURLUserInfoKey] as? URL
                let old = note.userInfo?[NSWorkspace.oldVolumeURLUserInfoKey] as? URL
                MainActor.assumeIsolated {
                    if let old { self?.remove(old) }
                    guard let volume else { return }
                    if note.name == NSWorkspace.didUnmountNotification {
                        self?.remove(volume)
                    } else {
                        Task { await self?.notice(volume) }
                    }
                }
            })
        }
        let volumes = FileManager.default.mountedVolumeURLs(includingResourceValuesForKeys: nil, options: .skipHiddenVolumes) ?? []
        for volume in volumes { Task { await notice(volume) } }
    }

    private func notice(_ volume: URL) async {
        let found = try? await offMain { () -> EReader? in
            guard VolumeTraits.of(volume).mayBeEReader, let kind = EReaderKind.of(volume) else { return nil }
            return EReader.read(volume, name: volumeName(volume), kind: kind)
        }
        if let ereader = found { appeared(ereader) }
    }

    /// A disk the user says is an e-reader. False if it cannot be one.
    func choose(_ folder: URL) async -> Bool {
        let found = try? await offMain { () -> EReader? in
            guard let volume = try folder.resourceValues(forKeys: [.volumeURLKey]).volume,
                  VolumeTraits.of(volume).mayBeEReader else { return nil }
            return EReader.read(volume, name: volumeName(volume), kind: EReaderKind.of(volume) ?? .other)
        }
        guard let ereader = found else { return false }
        appeared(ereader)
        return true
    }

    private func appeared(_ ereader: EReader) {
        let isNew = !list.contains { $0.root.path == ereader.root.path }
        put(ereader)
        if isNew, ereader.hasReadingData { foundReadingData?(ereader) }
    }

    func put(_ ereader: EReader) {
        if let index = list.firstIndex(where: { $0.root.path == ereader.root.path }) {
            list[index] = ereader
        } else {
            list.append(ereader)
        }
    }

    func remove(_ root: URL) { list.removeAll { $0.root.path == root.path } }

    func refresh(_ ereader: EReader) async {
        let found = try? await offMain { EReader.read(ereader.root, name: ereader.name, kind: ereader.kind) }
        guard list.contains(where: { $0.root == ereader.root }) else { return }
        if let new = found, new.device == ereader.device { put(new) }
    }

    func eject(_ ereader: EReader) async throws {
        let root = ereader.root
        try await offMain { try NSWorkspace.shared.unmountAndEjectDevice(at: root) }
        remove(root)
    }
}

private func volumeName(_ volume: URL) -> String {
    (try? volume.resourceValues(forKeys: [.volumeNameKey]).volumeName) ?? volume.lastPathComponent
}
