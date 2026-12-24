import SwiftUI

enum GridStep {
    case left, right, up, down, pageUp, pageDown, first, last

    init?(_ key: KeyEquivalent) {
        switch key {
        case .leftArrow: self = .left
        case .rightArrow: self = .right
        case .upArrow: self = .up
        case .downArrow: self = .down
        case .pageUp: self = .pageUp
        case .pageDown: self = .pageDown
        case .home: self = .first
        case .end: self = .last
        default: return nil
        }
    }
}

/// Selecting in a grid by mouse and by keys, as in Finder: Shift goes on from the anchor
struct GridSelection<ID: Hashable> {
    private(set) var anchor: ID?
    /// Where the keys go on from
    private(set) var lead: ID?

    mutating func click(_ id: ID, in ids: [ID], _ selection: inout Set<ID>, command: Bool = false, shift: Bool = false) {
        if command {
            selection.formSymmetricDifference([id])
        } else if shift, let anchor, let from = ids.firstIndex(of: anchor), let to = ids.firstIndex(of: id) {
            selection = Set(ids[min(from, to)...max(from, to)])
            lead = id
            return
        } else {
            selection = [id]
        }
        (anchor, lead) = (id, id)
    }

    /// Returns what is to be scrolled to
    mutating func move(_ step: GridStep, in ids: [ID], columns: Int, rows: Int, extend: Bool, _ selection: inout Set<ID>) -> ID? {
        guard !ids.isEmpty else { return nil }
        // Something else may have changed the selection since
        if lead.map({ !selection.contains($0) || !ids.contains($0) }) ?? true { (lead, anchor) = (nil, nil) }
        guard let now = lead.flatMap(ids.firstIndex) ?? ids.firstIndex(where: selection.contains) else {
            let id = step == .last ? ids[ids.count - 1] : ids[0]
            click(id, in: ids, &selection)
            return id
        }
        let target = ids[Self.index(from: now, step, count: ids.count, columns: columns, rows: rows)]
        if extend, anchor.map({ !ids.contains($0) }) ?? true { anchor = ids[now] }
        click(target, in: ids, &selection, shift: extend)
        return target
    }

    static func index(from now: Int, _ step: GridStep, count: Int, columns: Int, rows: Int) -> Int {
        let last = count - 1
        func up(_ rows: Int) -> Int { now - min(rows, now / columns) * columns }
        func down(_ rows: Int) -> Int {
            let left = last / columns - now / columns
            return min(now + min(rows, left) * columns, last)
        }
        return switch step {
        case .left: max(now - 1, 0)
        case .right: min(now + 1, last)
        case .up: up(1)
        case .down: down(1)
        case .pageUp: up(max(rows, 1))
        case .pageDown: down(max(rows, 1))
        case .first: 0
        case .last: last
        }
    }
}

/// Letters typed one after the other find the first title that starts with them
struct TypeSelect {
    private var typed = ""
    private var last = Date.distantPast

    /// A space only counts within a title
    mutating func type(_ text: String, titles: [String], now: Date = .now) -> Int? {
        if now.timeIntervalSince(last) > 1 { typed = "" }
        guard !(typed.isEmpty && text == " ") else { return nil }
        last = now
        typed += text
        return titles.firstIndex { $0.range(of: typed, options: [.anchored, .caseInsensitive, .diacriticInsensitive]) != nil }
    }
}

extension KeyPress {
    var isTyping: Bool {
        modifiers.isDisjoint(with: [.command, .control, .option])
            && characters.unicodeScalars.allSatisfy { CharacterSet.alphanumerics.union(.punctuationCharacters).union(.symbols).contains($0) || $0 == " " }
            && !characters.isEmpty
    }
}

/// Covers in rows, that can be used with the mouse and with the keys
struct KeyedGrid<Item: Identifiable, Cell: View>: View {
    @Environment(\.controlActiveState) private var windowState
    let items: [Item]
    @Binding var selection: Set<Item.ID>
    var focus: FocusState<Bool>.Binding
    let title: (Item) -> String
    let open: ([Item]) -> Void
    @ViewBuilder let cell: (Item) -> Cell

    @State private var marks = GridSelection<Item.ID>()
    @State private var typing = TypeSelect()

    private static var spacing: CGFloat { 18 }
    private static var padding: CGFloat { 18 }
    private static var narrowest: CGFloat { 138 }
    private static var rowHeight: CGFloat { 280 }

    static func columns(in width: CGFloat) -> Int { max(1, Int((width - 2 * padding + spacing) / (narrowest + spacing))) }

    var body: some View {
        GeometryReader { space in
            let columns = Self.columns(in: space.size.width)
            ScrollViewReader { scroll in
                ScrollView {
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(minimum: 0, maximum: 180), spacing: Self.spacing, alignment: .top), count: columns), spacing: 20) {
                        ForEach(items) { frame($0) }
                    }
                    .padding(Self.padding)
                }
                .contentShape(Rectangle())
                .onTapGesture {
                    focus.wrappedValue = true
                    selection = []
                }
                .focusable()
                .focusEffectDisabled()
                .focused(focus)
                .onKeyPress(keys: [.leftArrow, .rightArrow, .upArrow, .downArrow, .pageUp, .pageDown, .home, .end], phases: [.down, .repeat]) { press in
                    guard press.modifiers.isDisjoint(with: [.command, .option, .control]), let step = GridStep(press.key) else { return .ignored }
                    let target = marks.move(
                        step, in: items.map(\.id), columns: columns, rows: Int(space.size.height / Self.rowHeight),
                        extend: press.modifiers.contains(.shift), &selection
                    )
                    if let target { scroll.scrollTo(target) }
                    return .handled
                }
                .onKeyPress(.return) { openSelected() }
                .onKeyPress(.escape) {
                    guard !selection.isEmpty else { return .ignored }
                    selection = []
                    return .handled
                }
                .onKeyPress(phases: .down) { press in
                    guard press.isTyping else { return .ignored }
                    if let index = typing.type(press.characters, titles: items.map(title)) {
                        marks.click(items[index].id, in: items.map(\.id), &selection)
                        scroll.scrollTo(items[index].id)
                    }
                    return .handled
                }
                .onCommand(#selector(NSResponder.selectAll(_:))) { selection = Set(items.map(\.id)) }
            }
        }
    }

    private func openSelected() -> KeyPress.Result {
        let chosen = items.filter { selection.contains($0.id) }
        guard !chosen.isEmpty else { return .ignored }
        open(chosen)
        return .handled
    }

    private func frame(_ item: Item) -> some View {
        let isSelected = selection.contains(item.id)
        // Grey while the keys go elsewhere, as in every list
        let isActive = focus.wrappedValue && windowState != .inactive
        return cell(item)
            .padding(8)
            .frame(maxWidth: .infinity)
            .background(
                !isSelected ? AnyShapeStyle(.clear) : isActive ? AnyShapeStyle(.tint.opacity(0.22)) : AnyShapeStyle(.primary.opacity(0.1)),
                in: RoundedRectangle(cornerRadius: 8)
            )
            .contentShape(Rectangle())
            .gesture(TapGesture(count: 2).onEnded { open([item]) })
            .simultaneousGesture(TapGesture().onEnded {
                focus.wrappedValue = true
                let keys = NSEvent.modifierFlags
                marks.click(item.id, in: items.map(\.id), &selection, command: keys.contains(.command), shift: keys.contains(.shift))
            })
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction(named: "Open") { open([item]) }
    }
}

/// Text fields have their own use for some keys that are also in the menus, such as
/// Command-Delete. True if the key was for the text, which has then got it.
@MainActor
func isForText(_ command: Selector) -> Bool {
    guard NSApp.currentEvent?.type == .keyDown, let text = NSApp.keyWindow?.firstResponder as? NSTextView, text.isEditable else { return false }
    text.doCommand(by: command)
    return true
}

/// Return and Escape both close it
struct DoneButton: View {
    let action: () -> Void

    var body: some View {
        Button("Done", action: action)
            .keyboardShortcut(.defaultAction)
            .background {
                Button("", action: action).keyboardShortcut(.cancelAction).opacity(0).accessibilityHidden(true)
            }
    }
}
