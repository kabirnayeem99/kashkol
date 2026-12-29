import CryptoKit
import Foundation

/// Puts a book on an e-reader that mounts as a disk, which may be full, old, FAT formatted, or
/// pulled out at any moment. Nothing there is ever overwritten.
enum EReaderCopy {
    enum Outcome: Equatable {
        case copied(String), alreadyThere(String), renamed(String)
    }

    struct Failure: LocalizedError, Equatable {
        let errorDescription: String?

        init(_ text: String) { errorDescription = text }

        static let disconnected = Failure("The e-reader was disconnected before the book was on it. Your library is unchanged.")
    }

    /// E-readers limit names to 255 bytes, which also keeps them within the 255 UTF-16 units of FAT
    /// and exFAT. Some room is left for what e-readers add to names.
    static let maxNameBytes = 230
    private static let partPrefix = ".kashkol-"
    private static let chunk = 1 << 20

    static func fileName(_ stem: String, ext: String, number: Int = 1) -> String {
        let suffix = (number > 1 ? " (\(number))" : "") + "." + ext.lowercased()
        var clean = ""
        for scalar in stem.precomposedStringWithCanonicalMapping.unicodeScalars {
            switch scalar {
            case "*", "?", "\"": continue
            case "/", "\\", ":", "<", ">", "|": clean.append(" ")
            // Direction marks; the joiners stay, Urdu and Bengali need them
            case "\u{200B}", "\u{200E}", "\u{200F}", "\u{202A}"..."\u{202E}", "\u{2066}"..."\u{2069}", "\u{FEFF}": continue
            default: clean.unicodeScalars.append(scalar.properties.generalCategory == .control ? " " : scalar)
            }
        }
        func trimmed(_ text: String) -> String {
            text.trimmingCharacters(in: CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: ".")))
        }
        clean = trimmed(clean.split(whereSeparator: \.isWhitespace).joined(separator: " "))
        let budget = maxNameBytes - suffix.utf8.count
        while clean.utf8.count > budget {
            // Whole letters with their marks, unless one alone is too long
            if clean.count > 1 { clean.removeLast() } else { clean.unicodeScalars.removeLast() }
        }
        clean = trimmed(clean)
        return (clean.isEmpty ? "Book" : clean) + suffix
    }

    /// `root` is where the e-reader is mounted and `device` what was mounted there, so that nothing
    /// is written elsewhere if it has gone since.
    static func copy(
        _ source: URL, into folder: URL, stem: String, ext: String, root: URL, device: dev_t,
        cancelled: () -> Bool = { false }, progress: (Double) -> Void = { _ in }
    ) throws -> Outcome {
        func connected() -> Bool { deviceID(root) == device }
        do {
            guard connected() else { throw Failure.disconnected }
            return try place(source, into: folder, stem: stem, ext: ext, cancelled: cancelled, progress: progress)
        } catch let error as POSIXError {
            if !connected() || [.ENXIO, .EIO, .ENODEV, .EBADF].contains(error.code) { throw Failure.disconnected }
            if [.ENOSPC, .EDQUOT].contains(error.code) { throw Failure("The e-reader is full.") }
            if error.code == .EROFS { throw Failure("The e-reader cannot be written to.") }
            throw Failure("The book could not be put on the e-reader: \(String(cString: strerror(error.code.rawValue))).")
        } catch {
            if !(error is CancellationError), !connected() { throw Failure.disconnected }
            throw error
        }
    }

    static func deviceID(_ url: URL) -> dev_t? {
        var info = stat()
        return stat(url.path, &info) == 0 ? info.st_dev : nil
    }

    private static func place(
        _ source: URL, into folder: URL, stem: String, ext: String, cancelled: () -> Bool, progress: (Double) -> Void
    ) throws -> Outcome {
        // What an earlier copy left behind when the e-reader was pulled out
        for name in (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        where name.hasPrefix(partPrefix) && name.hasSuffix(".part") {
            remove(folder.appending(path: name))
        }
        let size = try FileManager.default.attributesOfItem(atPath: source.path)[.size] as? Int64 ?? 0
        var sourceHash: SHA256.Digest?

        var number = 1
        let target: URL
        while true {
            let name = fileName(stem, ext: ext, number: number)
            let candidate = folder.appending(path: name)
            var info = stat()
            if lstat(candidate.path, &info) != 0 {
                guard errno == ENOENT else { throw posix() }
                target = candidate
                break
            }
            if info.st_mode & S_IFMT == S_IFREG, info.st_size == size {
                let wanted = try sourceHash ?? hash(source, cancelled: cancelled)
                sourceHash = wanted
                if try hash(candidate, cancelled: cancelled) == wanted { return .alreadyThere(name) }
            }
            number += 1
            guard number < 100 else { throw Failure("There are too many files named like this book on the e-reader.") }
        }

        var system = statfs()
        guard statfs(folder.path, &system) == 0 else { throw posix() }
        let free = Int64(system.f_bavail) * Int64(system.f_bsize)
        guard free >= size + Int64(chunk) else {
            let style = ByteCountFormatStyle(style: .file)
            throw Failure("There is not enough room on the e-reader: the book needs \(size.formatted(style)), \(free.formatted(style)) are free.")
        }

        let part = folder.appending(path: partPrefix + UUID().uuidString.prefix(8) + ".part")
        defer { remove(part) }
        let written = try write(source, to: part, size: size, cancelled: cancelled) { progress($0 * 0.6) }
        var read: Int64 = 0
        let found = try hash(part, uncached: true, cancelled: cancelled) {
            read += Int64($0)
            progress(0.6 + 0.4 * Double(read) / Double(max(size, 1)))
        }
        guard read == size, found == written, sourceHash.map({ $0 == written }) ?? true else {
            throw Failure("What arrived on the e-reader differs from the book, so it was removed. Try again, and check the e-reader’s disk if it happens twice.")
        }
        try rename(part, to: target)
        // macOS keeps its own notes about files in ._ files on FAT disks
        unlink(appleDouble(target).path)
        let name = target.lastPathComponent
        return number > 1 ? .renamed(name) : .copied(name)
    }

    private static func write(_ source: URL, to part: URL, size: Int64, cancelled: () -> Bool, progress: (Double) -> Void) throws -> SHA256.Digest {
        let input = try FileHandle(forReadingFrom: source)
        defer { try? input.close() }
        let output = open(part.path, O_WRONLY | O_CREAT | O_EXCL, 0o644)
        guard output >= 0 else { throw posix() }
        var isOpen = true
        defer { if isOpen { close(output) } }
        var hasher = SHA256()
        var done: Int64 = 0
        while let data = try input.read(upToCount: chunk), !data.isEmpty {
            if cancelled() { throw CancellationError() }
            try data.withUnsafeBytes { bytes in
                var at = 0
                while at < bytes.count {
                    let n = Darwin.write(output, bytes.baseAddress! + at, bytes.count - at)
                    if n < 0, errno != EINTR { throw posix() }
                    at += max(n, 0)
                }
            }
            hasher.update(data: data)
            done += Int64(data.count)
            progress(Double(done) / Double(max(size, 1)))
        }
        // Not every disk knows the full kind
        if fcntl(output, F_FULLFSYNC) != 0, fsync(output) != 0 { throw posix() }
        isOpen = false
        guard close(output) == 0 else { throw posix() }
        return hasher.finalize()
    }

    private static func hash(_ url: URL, uncached: Bool = false, cancelled: () -> Bool, read: (Int) -> Void = { _ in }) throws -> SHA256.Digest {
        let file = open(url.path, O_RDONLY)
        guard file >= 0 else { throw posix() }
        defer { close(file) }
        // So that what the disk holds is read, not what is still in memory
        if uncached { _ = fcntl(file, F_NOCACHE, 1) }
        var hasher = SHA256()
        var buffer = [UInt8](repeating: 0, count: chunk)
        while true {
            if cancelled() { throw CancellationError() }
            let n = buffer.withUnsafeMutableBytes { Darwin.read(file, $0.baseAddress, $0.count) }
            if n == 0 { return hasher.finalize() }
            guard n > 0 else {
                if errno == EINTR { continue }
                throw posix()
            }
            buffer.withUnsafeBytes { hasher.update(bufferPointer: UnsafeRawBufferPointer(rebasing: $0[..<n])) }
            read(n)
        }
    }

    private static func rename(_ from: URL, to: URL) throws {
        if renamex_np(from.path, to.path, UInt32(RENAME_EXCL)) == 0 { return }
        // FAT and exFAT cannot refuse to overwrite by themselves
        guard errno == ENOTSUP else { throw posix() }
        var info = stat()
        guard lstat(to.path, &info) != 0 else { throw POSIXError(.EEXIST) }
        guard Darwin.rename(from.path, to.path) == 0 else { throw posix() }
    }

    private static func appleDouble(_ url: URL) -> URL {
        url.deletingLastPathComponent().appending(path: "._" + url.lastPathComponent)
    }

    private static func remove(_ url: URL) {
        unlink(url.path)
        unlink(appleDouble(url).path)
    }

    private static func posix() -> POSIXError { POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO) }
}
