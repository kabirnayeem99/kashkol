struct OpeningPlace {
    let start: Place?
    let offer: Place?

    init(_ places: SavedPlaces) {
        start = places.mac ?? places.koreader
        if let mac = places.mac, let koreader = places.koreader, koreader.updatedAt > mac.updatedAt, !koreader.isSamePlace(as: mac) {
            offer = koreader
        } else {
            offer = nil
        }
    }
}

extension Place {
    /// The percentage only counts if nothing else is known, as it also changes with the font
    func isSamePlace(as other: Place) -> Bool {
        if xpointer == nil, page == nil, other.xpointer == nil, other.page == nil { return progress == other.progress }
        return xpointer == other.xpointer && page == other.page
    }
}
