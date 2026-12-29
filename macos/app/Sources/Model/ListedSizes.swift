import Darwin
import Foundation

/// The lengths of files as the listing of their folder tells them. macOS lists some files
/// that it cannot open, such as Bengali names an e-reader wrote on a FAT disk.
struct ListedSizes {
    private var folders: [URL: [String: Int64]] = [:]

    private static let bufferBytes = 64 * 1024

    mutating func size(of file: URL) -> Int64? {
        let folder = file.deletingLastPathComponent()
        let sizes = folders[folder] ?? Self.read(folder)
        folders[folder] = sizes
        return sizes[file.lastPathComponent]
    }

    static func read(_ folder: URL) -> [String: Int64] {
        let descriptor = open(folder.path, O_RDONLY | O_DIRECTORY)
        guard descriptor >= 0 else { return [:] }
        defer { close(descriptor) }
        var wanted = attrlist()
        wanted.bitmapcount = u_short(ATTR_BIT_MAP_COUNT)
        wanted.commonattr = attrgroup_t(ATTR_CMN_RETURNED_ATTRS) | attrgroup_t(ATTR_CMN_NAME)
        wanted.fileattr = attrgroup_t(ATTR_FILE_DATALENGTH)
        var sizes: [String: Int64] = [:]
        var buffer = [UInt8](repeating: 0, count: bufferBytes)
        while true {
            let count = buffer.withUnsafeMutableBytes { getattrlistbulk(descriptor, &wanted, $0.baseAddress!, $0.count, 0) }
            guard count > 0 else { return sizes }
            buffer.withUnsafeBytes { bytes in
                var entry = 0
                for _ in 0..<count {
                    // Its length, what it holds, then each of those in turn
                    var at = entry + MemoryLayout<UInt32>.size
                    let returned = bytes.loadUnaligned(fromByteOffset: at, as: attribute_set_t.self)
                    at += MemoryLayout<attribute_set_t>.size
                    let name = bytes.loadUnaligned(fromByteOffset: at, as: attrreference_t.self)
                    let start = at + Int(name.attr_dataoffset)
                    // The length counts the NUL at the end
                    let letters = bytes[start..<start + Int(name.attr_length) - 1]
                    at += MemoryLayout<attrreference_t>.size
                    if returned.fileattr & attrgroup_t(ATTR_FILE_DATALENGTH) != 0 {
                        sizes[String(decoding: letters, as: UTF8.self)] = bytes.loadUnaligned(fromByteOffset: at, as: Int64.self)
                    }
                    entry += Int(bytes.loadUnaligned(fromByteOffset: entry, as: UInt32.self))
                }
            }
        }
    }
}
