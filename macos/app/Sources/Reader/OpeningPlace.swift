struct OpeningPlace {
    let start: Place?
    let offer: Place?

    init(_ places: Places) {
        start = places.mac ?? places.device
        if let mac = places.mac, let device = places.device, device.updatedAt > mac.updatedAt, !device.isSameSpot(as: mac) {
            offer = device
        } else {
            offer = nil
        }
    }
}

extension Place {
    /// The percentage only counts if nothing else is known, as it also changes with the font
    func isSameSpot(as other: Place) -> Bool {
        if place == nil, page == nil, other.place == nil, other.page == nil { return percent == other.percent }
        return place == other.place && page == other.page
    }
}
