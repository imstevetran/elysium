// Elysium's SwiftUI host (decision 33). The app's components run in its
// native core (Rust); this draws what they show with SwiftUI's own views
// and sends what the user does back. The same file serves every app.

import SwiftUI
import CoreText
#if os(iOS)
import UIKit
#else
import AppKit
#endif

@_silgen_name("ely_ui_start")
func ely_ui_start() -> UnsafeMutablePointer<CChar>?
@_silgen_name("ely_ui_event")
func ely_ui_event(_ id: UInt32, _ event: UnsafePointer<CChar>, _ value: UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>?
@_silgen_name("ely_ui_free")
func ely_ui_free(_ text: UnsafeMutablePointer<CChar>?)

/// A value the core sent: JSON.
enum Value: Decodable, Equatable {
    case null, bool(Bool), number(Double), text(String), list([Value]), record([String: Value])

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null }
        else if let b = try? c.decode(Bool.self) { self = .bool(b) }
        else if let n = try? c.decode(Double.self) { self = .number(n) }
        else if let t = try? c.decode(String.self) { self = .text(t) }
        else if let l = try? c.decode([Value].self) { self = .list(l) }
        else { self = .record(try c.decode([String: Value].self)) }
    }

    var text: String? {
        switch self {
        case .text(let t): return t
        case .number(let n): return n == n.rounded() && abs(n) < 1e15 ? String(Int(n)) : String(n)
        case .bool(let b): return b ? "true" : "false"
        default: return nil
        }
    }
    var number: Double? { if case .number(let n) = self { return n } else { return nil } }
    var bool: Bool? { if case .bool(let b) = self { return b } else { return nil } }
}

/// One view the core shows.
struct Node: Decodable, Identifiable {
    let id: Int
    let key: String
    let type: String
    let args: [String: Value]
    let values: [String]
    let events: [String]
    let children: [Node]

    func text(_ name: String) -> String? { args[name]?.text }
    func number(_ name: String) -> CGFloat? { args[name]?.number.map { CGFloat($0) } }
    func bool(_ name: String) -> Bool? { args[name]?.bool }
    var shown: String { values.joined() }
}

private struct Answer: Decodable {
    let theme: ThemeSet?
    let tree: Node?
    let error: String?
    let out: String?
    let history: History?
    let section: String?
    let jump: Bool?
    let effects: [Effect]?
}

/// Something the core asks the host to do (share.file, clipboard): a file
/// to share (its name and bytes in base64), text or a PNG to copy.
private struct Effect: Decodable {
    let share: String?
    let bytes: String?
    let copy: String?
    let copyPicture: String?
}

/// Do what the core asked: on a phone the share sheet and the pasteboard;
/// on a Mac the Downloads folder and the pasteboard.
private func perform(_ e: Effect) {
    if let text = e.copy {
        #if os(iOS)
        UIPasteboard.general.string = text
        #else
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #endif
    }
    if let b64 = e.copyPicture, let png = Data(base64Encoded: b64) {
        #if os(iOS)
        UIPasteboard.general.setData(png, forPasteboardType: "public.png")
        #else
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setData(png, forType: .png)
        #endif
    }
    if let name = e.share, let data = Data(base64Encoded: e.bytes ?? "") {
        #if os(iOS)
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(name)
        guard (try? data.write(to: url)) != nil else { return }
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        guard var top = scene?.windows.first(where: { $0.isKeyWindow })?.rootViewController ?? scene?.windows.first?.rootViewController else { return }
        while let shown = top.presentedViewController { top = shown }
        let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
        // On an iPad the sheet points at the middle of the screen.
        sheet.popoverPresentationController?.sourceView = top.view
        sheet.popoverPresentationController?.sourceRect = CGRect(x: top.view.bounds.midX, y: top.view.bounds.midY, width: 0, height: 0)
        sheet.popoverPresentationController?.permittedArrowDirections = []
        top.present(sheet, animated: true)
        #else
        let dir = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first ?? FileManager.default.temporaryDirectory
        let stem = (name as NSString).deletingPathExtension, ext = (name as NSString).pathExtension
        var url = dir.appendingPathComponent(name)
        var n = 2
        while FileManager.default.fileExists(atPath: url.path) {
            url = dir.appendingPathComponent(ext.isEmpty ? "\(stem) (\(n))" : "\(stem) (\(n)).\(ext)")
            n += 1
        }
        try? data.write(to: url)
        #endif
    }
}

/// One of a theme's values: a colour or a font's name, or a number (its corners).
struct ThemeValue: Decodable {
    let text: String?
    let number: Double?

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        text = try? c.decode(String.self)
        number = try? c.decode(Double.self)
    }
}

/// `theme { primary: "#1F3A5F" }` and `theme dark { ... }`: the app's
/// colours by role, its font and its corners.
struct ThemeSet: Decodable {
    let light: [String: ThemeValue]?
    let dark: [String: ThemeValue]?

    func has(_ role: String) -> Bool { light?[role] != nil || dark?[role] != nil }
    var font: String? { dark?["font"]?.text ?? light?["font"]?.text }
    var headingFont: String? { dark?["headingFont"]?.text ?? light?["headingFont"]?.text }
    var radius: Double? { light?["radius"]?.number ?? dark?["radius"]?.number }
}

nonisolated(unsafe) var appTheme = ThemeSet(light: nil, dark: nil)

/// A role's colour, in the light or dark theme as the system is.
func role(_ name: String) -> Color? {
    let light = appTheme.light?[name]?.text.flatMap(plainColor)
    let dark = appTheme.dark?[name]?.text.flatMap(plainColor) ?? light
    guard let light, let dark else { return dark }
    #if os(iOS)
    let l = UIColor(light), d = UIColor(dark)
    return Color(uiColor: UIColor { $0.userInterfaceStyle == .dark ? d : l })
    #else
    let l = NSColor(light), d = NSColor(dark)
    return Color(nsColor: NSColor(name: nil) { $0.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? d : l })
    #endif
}

/// Time travel (a development build): which recorded change is showing.
struct History: Decodable {
    let at: Int
    let of: Int
    let label: String
}

/// The screen: the tree the core showed last.
@MainActor
final class Screen: ObservableObject {
    @Published var tree: Node?
    @Published var error: String?
    @Published var history: History?
    /// nav.go("/pricing#plans"): the section to scroll to, once (counted, so
    /// the same section asked for again scrolls again).
    @Published var seek: Seek?
    private var seeks = 0

    init() {
        take(ely_ui_start())
    }

    /// `value` is JSON: `null`, `true`, `"text"`, `0.5`.
    func send(_ node: Node, _ event: String, _ value: String = "null") {
        guard node.events.contains(event) else { return }
        take(ely_ui_event(UInt32(node.id), event, value))
    }

    func send(_ node: Node, _ event: String, text: String) {
        let json = (try? JSONEncoder().encode(text)).flatMap { String(data: $0, encoding: .utf8) } ?? "null"
        send(node, event, json)
    }

    /// `$back`, `$forward`: step through the recorded changes.
    func travel(_ step: String) {
        take(ely_ui_event(0, step, "null"))
    }

    /// The window's shape, for screen.width(), safeArea(), keyboardHeight()
    /// and fold(): its size and insets in points, the keyboard, the hinge.
    private var area = CGSize.zero
    private var insets = EdgeInsets()
    private var keyboard: CGFloat = 0
    private var hinge: (state: String, angle: Double)? = nil
    private var hinges: [CGRect] = []
    private var sent = ""

    /// The safe content's size and the insets around it (the bottom one has
    /// the keyboard in it while it shows).
    func resize(_ s: CGSize, _ e: EdgeInsets) {
        area = s
        insets = e
        report()
    }

    func keyboardFrame(_ top: CGFloat, screenHeight: CGFloat) {
        keyboard = max(0, screenHeight - top)
        report()
    }

    func hinged(_ state: String?, _ angle: Double, _ folds: [CGRect]) {
        hinge = state.map { ($0, angle) }
        hinges = folds
        report()
    }

    private func report() {
        guard area.width > 0 else { return }
        let w = area.width + insets.leading + insets.trailing
        let h = area.height + insets.top + insets.bottom
        let bottom = max(0, insets.bottom - keyboard)
        var fold = "{\"state\":\"none\"}"
        if let hinge {
            let rects = hinges.map { "{\"x\":\(Double($0.minX)),\"y\":\(Double($0.minY)),\"w\":\(Double($0.width)),\"h\":\(Double($0.height))}" }
            let panels = hinge.state == "closed" ? 1 : hinges.count + 1
            fold = "{\"state\":\"\(hinge.state)\",\"angle\":\(hinge.angle),\"panels\":\(panels),\"hinges\":[\(rects.joined(separator: ","))]}"
        }
        let json = "{\"w\":\(Double(w)),\"h\":\(Double(h)),\"keyboard\":\(Double(keyboard)),\"safe\":{\"top\":\(Double(insets.top)),\"bottom\":\(Double(bottom)),\"left\":\(Double(insets.leading)),\"right\":\(Double(insets.trailing))},\"fold\":\(fold)}"
        guard json != sent else { return }
        sent = json
        take(ely_ui_event(0, "$size", json))
    }

    private func take(_ reply: UnsafeMutablePointer<CChar>?) {
        guard let reply else { return }
        let json = String(cString: reply)
        ely_ui_free(reply)
        guard let answer = try? JSONDecoder().decode(Answer.self, from: Data(json.utf8)) else {
            error = "the core sent something that isn't a screen"
            return
        }
        if let out = answer.out, !out.isEmpty { print(out, terminator: "") }
        if let t = answer.theme { appTheme = t }
        if let tree = answer.tree { self.tree = tree; error = nil }
        history = answer.history
        if let e = answer.error { error = e }
        if let s = answer.section {
            seeks += 1
            seek = Seek(name: s, n: seeks, jump: answer.jump ?? false)
        }
        for e in answer.effects ?? [] {
            perform(e)
        }
    }
}

struct Seek: Equatable {
    let name: String
    let n: Int
    /// nav.jumpTo: there at once, not smoothly.
    var jump = false
}

/// A scroll area that scrolls to a view with anchor="..." when nav asks for it.
struct Seeking<Content: View>: View {
    @ObservedObject var screen: Screen
    let content: Content
    init(_ screen: Screen, @ViewBuilder _ content: () -> Content) {
        self.screen = screen
        self.content = content()
    }
    var body: some View {
        ScrollViewReader { proxy in
            content.onChange(of: screen.seek) { _, s in
                guard let s else { return }
                if s.jump {
                    proxy.scrollTo("anchor:" + s.name, anchor: .top)
                } else {
                    withAnimation { proxy.scrollTo("anchor:" + s.name, anchor: .top) }
                }
            }
        }
    }
}

/// anchor="pricing": the place nav.go("/#pricing") scrolls to.
private struct AnchorId: ViewModifier {
    let name: String?
    @ViewBuilder func body(content: Content) -> some View {
        if let name { content.id("anchor:" + name) } else { content }
    }
}

private let named: [String: Color] = [
    "red": .red, "green": .green, "blue": .blue, "black": .black, "white": .white, "grey": .gray, "gray": .gray,
    "orange": .orange, "yellow": .yellow, "purple": .purple, "pink": .pink, "teal": .teal, "transparent": .clear,
]

func color(_ v: String?) -> Color? {
    guard let v else { return nil }
    // "surface/50": a colour or role at 50% opacity.
    if let slash = v.lastIndex(of: "/"), slash > v.startIndex,
       let pct = Double(v[v.index(after: slash)...].trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "%", with: "")) {
        let base = v[..<slash].trimmingCharacters(in: .whitespaces)
        return color(base)?.opacity(min(max(pct / 100, 0), 1))
    }
    if appTheme.has(v) { return role(v) }
    return plainColor(v)
}

/// A colour's name or its hex code (`#1F3A5F`), as a Color.
func plainColor(_ v: String) -> Color? {
    if let c = named[v.lowercased()] { return c }
    var hex = v.hasPrefix("#") ? String(v.dropFirst()) : v
    if hex.count == 3 { hex = hex.map { "\($0)\($0)" }.joined() }
    // #rrggbbaa: its opacity last, as in CSS.
    if hex.count == 8, let n = UInt32(hex, radix: 16) {
        let r = Double((n >> 24) & 255) / 255
        let g = Double((n >> 16) & 255) / 255
        let b = Double((n >> 8) & 255) / 255
        return Color(red: r, green: g, blue: b).opacity(Double(n & 255) / 255)
    }
    guard hex.count == 6, let n = UInt32(hex, radix: 16) else { return nil }
    return Color(red: Double((n >> 16) & 255) / 255, green: Double((n >> 8) & 255) / 255, blue: Double(n & 255) / 255)
}

/// A font's name for `.custom`: a family as it is, or a file the app carries
/// ("assets/fonts/Geist.ttf"), registered once and named by its PostScript name.
nonisolated(unsafe) var fontFiles: [String: String] = [:]
func fontName(_ name: String) -> String {
    let lower = name.lowercased()
    guard lower.hasSuffix(".ttf") || lower.hasSuffix(".otf") else { return name }
    if let known = fontFiles[name] { return known }
    var found = name
    if let url = Bundle.main.resourceURL?.appendingPathComponent(name),
       let data = CGDataProvider(url: url as CFURL), let font = CGFont(data) {
        CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil)
        found = (font.postScriptName as String?) ?? name
    }
    fontFiles[name] = found
    return found
}

extension View {
    /// A Screen's bar with its title, or none (showTitle={false}).
    @ViewBuilder func titleBar(_ shown: Bool) -> some View {
        #if os(iOS)
        toolbar(shown ? .automatic : .hidden, for: .navigationBar)
        #else
        toolbar(shown ? .automatic : .hidden, for: .windowToolbar)
        #endif
    }
}

/// padding={12}, or by side as in CSS: "12 20" (top and bottom, then the
/// sides), "12 20 8" (top, sides, bottom), "12 20 8 4" (top, right, bottom, left).
func sides(_ v: String?) -> EdgeInsets {
    let n = (v ?? "").split(separator: " ").compactMap { Double($0.replacingOccurrences(of: "px", with: "")) }.map { CGFloat($0) }
    switch n.count {
    case 1: return EdgeInsets(top: n[0], leading: n[0], bottom: n[0], trailing: n[0])
    case 2: return EdgeInsets(top: n[0], leading: n[1], bottom: n[0], trailing: n[1])
    case 3: return EdgeInsets(top: n[0], leading: n[1], bottom: n[2], trailing: n[1])
    case 4: return EdgeInsets(top: n[0], leading: n[3], bottom: n[2], trailing: n[1])
    default: return EdgeInsets()
    }
}

/// A variable font at a weight, by its `wght` axis; nil for a font of one weight.
func varied(_ name: String, size: CGFloat, weight: CGFloat) -> Font? {
    let wght = 0x77676874
    let base = CTFontCreateWithName(name as CFString, size, nil)
    guard let axes = CTFontCopyVariationAxes(base) as? [[String: Any]] else { return nil }
    let key = kCTFontVariationAxisIdentifierKey as String
    guard axes.contains(where: { ($0[key] as? Int) == wght }) else { return nil }
    let desc = CTFontDescriptorCreateCopyWithVariation(CTFontCopyFontDescriptor(base), wght as CFNumber, min(1000, max(1, weight)))
    return Font(CTFontCreateWithFontDescriptor(desc, size, nil))
}

/// A picture from the app's `assets` folder, which the build puts in the app.
func bundled(_ path: String) -> Image? {
    guard let file = Bundle.main.resourceURL?.appendingPathComponent(path).path else { return nil }
    #if os(iOS)
    return UIImage(contentsOfFile: file).map { Image(uiImage: $0) }
    #else
    return NSImage(contentsOfFile: file).map { Image(nsImage: $0) }
    #endif
}

/// Draws one view and what it holds.
/// Whether a view is already inside something that scrolls.
private struct ScrollingKey: EnvironmentKey { static let defaultValue = false }
extension EnvironmentValues {
    var scrolling: Bool {
        get { self[ScrollingKey.self] }
        set { self[ScrollingKey.self] = newValue }
    }
}

/// What a view's parent asks of it: to fill the room across a Column (or
/// a Row) with align="stretch" or a Grid's cell, and along a Row (or a
/// Column) with `grow`. SwiftUI views keep their own size unless told.
struct Parent: Equatable {
    var row = false
    var stretch = false
    var cell = false
    /// fill: its views share its height (a component given grow).
    var fill = false
}
private struct ParentKey: EnvironmentKey { static let defaultValue = Parent() }
extension EnvironmentValues {
    var parent: Parent {
        get { self[ParentKey.self] }
        set { self[ParentKey.self] = newValue }
    }
}

struct NodeView: View {
    let node: Node
    @ObservedObject var screen: Screen
    @Environment(\.scrolling) private var scrolling
    @Environment(\.parent) private var parent

    var body: some View {
        styled(content)
    }

    /// A Link's text (in Text's type, underlined unless underline={false}),
    /// or the views it holds (a picture, a pill).
    @ViewBuilder private var linkLabel: some View {
        if node.children.isEmpty {
            Text(node.shown)
                .font(textFont)
                .kerning(CGFloat(node.number("letterSpacing") ?? 0))
                .underline(node.bool("underline") != false)
                .foregroundStyle(color(node.text("color")) ?? role("primary") ?? .accentColor)
        } else {
            VStack(alignment: .leading, spacing: 0) { kids }
        }
    }

    /// A Button's label, or the views it holds (an icon and a label).
    @ViewBuilder private var buttonLabel: some View {
        if node.children.isEmpty {
            Text(node.text("label") ?? node.values.first ?? "").font(typeFont)
                .kerning(CGFloat(node.number("letterSpacing") ?? 0))
                .lineLimit(node.number("lines").map { max(1, Int($0)) })
        } else {
            HStack(spacing: 8) { kids }
        }
    }

    /// size, weight and font on a Button or a TextField (nil: the system's).
    private var typeFont: Font? {
        // tabular={true}: every digit as wide.
        guard let f = typeFace else { return node.bool("tabular") == true ? Font.body.monospacedDigit() : nil }
        return node.bool("tabular") == true ? f.monospacedDigit() : f
    }

    private var typeFace: Font? {
        let size = node.number("size")
        let w = node.number("weight")
        guard size != nil || w != nil || node.text("font") != nil else { return nil }
        let s = size ?? 17
        let all: [Font.Weight] = [.ultraLight, .thin, .light, .regular, .medium, .semibold, .bold, .heavy, .black]
        let weight = w.map { all[max(0, min(8, Int(($0 / 100).rounded()) - 1))] } ?? .regular
        if let f = node.text("font").map(fontName) {
            if let w, let v = varied(f, size: s, weight: w) { return v }
            return .custom(f, size: s).weight(weight)
        }
        return .system(size: s, weight: weight)
    }

    private var kids: some View {
        ForEach(node.children, id: \.key) { NodeView(node: $0, screen: screen) }
            // A Sheet stretches its views across it, as on the web and Flutter.
            .environment(\.parent, Parent(row: node.type == "Row", stretch: node.text("align") == "stretch" || node.type == "Sheet", cell: node.type == "Grid", fill: node.bool("fill") == true))
    }

    /// Fill the room: across from a stretching parent or a Grid, along with `grow`.
    private var fillsWidth: Bool { parent.cell || (parent.stretch && !parent.row) || (node.number("grow") != nil && parent.row) }
    private var fillsHeight: Bool { (parent.stretch && parent.row) || ((node.number("grow") != nil || parent.fill) && !parent.row) }

    /// A Text's font: its family (or the theme's heading or body font), size,
    /// weight and figures.
    /// A Text's text, or the Spans it holds: runs of one paragraph, each in
    /// its own style (bolder, coloured, on a tint).
    private var spans: AttributedString {
        let runs = node.children.filter { $0.type == "Span" }
        if runs.isEmpty { return AttributedString(node.shown) }
        var out = AttributedString()
        let all: [Font.Weight] = [.ultraLight, .thin, .light, .regular, .medium, .semibold, .bold, .heavy, .black]
        for r in runs {
            // wrap: false keeps it on one line (spaces and hyphens that don't break).
            var piece = AttributedString(r.bool("wrap") == false ? r.shown.replacingOccurrences(of: " ", with: "\u{00A0}").replacingOccurrences(of: "-", with: "\u{2011}") : r.shown)
            let w: Font.Weight? = r.number("weight").map { all[max(0, min(8, Int(($0 / 100).rounded()) - 1))] } ?? (r.bool("bold") == true ? Font.Weight.bold : nil)
            if w != nil || r.number("size") != nil || r.bool("italic") == true || r.text("font") != nil {
                let size = CGFloat(r.number("size") ?? node.number("size") ?? 17)
                var f: Font = r.text("font").map { Font.custom(fontName($0), size: size) } ?? .system(size: size)
                if let w { f = f.weight(w) }
                if r.bool("italic") == true { f = f.italic() }
                piece.font = f
            }
            if r.bool("underline") == true { piece.underlineStyle = .single }
            if let c = color(r.text("color")) { piece.foregroundColor = c }
            if let b = color(r.text("background")) { piece.backgroundColor = b }
            out += piece
        }
        return out
    }

    private var textFont: Font {
        let size = CGFloat(node.number("size") ?? 17)
        let weight: Font.Weight = {
            guard let w = node.number("weight") else { return node.bool("bold") == true ? .bold : .regular }
            let all: [Font.Weight] = [.ultraLight, .thin, .light, .regular, .medium, .semibold, .bold, .heavy, .black]
            return all[max(0, min(8, Int((w / 100).rounded()) - 1))]
        }()
        let asked = node.text("font")
        let family = (asked == "heading" ? (appTheme.headingFont ?? appTheme.font) : asked == "body" || asked == nil ? appTheme.font : asked).map(fontName)
        var font: Font = family.map { .custom($0, size: size).weight(weight) } ?? .system(size: size, weight: weight)
        // A variable font draws at its weight by its `wght` axis.
        let asWeight: CGFloat? = node.number("weight") ?? (node.bool("bold") == true ? 700 : nil)
        if let f = family, let w = asWeight, let v = varied(f, size: size, weight: w) { font = v }
        if node.bool("tabular") == true { font = font.monospacedDigit() }
        return font
    }

    /// lineHeight (a multiple of the size) as the gap SwiftUI adds between lines.
    private var lineGap: CGFloat {
        guard let h = node.number("lineHeight") else { return 0 }
        let size = node.number("size") ?? 17
        return CGFloat(max(0, (h - 1.2) * size))
    }

    @ViewBuilder private var content: some View {
        let spacing = node.number("spacing") ?? 8
        switch node.type {
        case "Text":
            Text(spans)
                .font(textFont)
                .kerning(CGFloat(node.number("letterSpacing") ?? 0))
                .lineSpacing(lineGap)
                .multilineTextAlignment(node.text("align") == "center" ? .center : node.text("align") == "end" ? .trailing : .leading)
                // lines: the most lines it takes; the rest ends in "…".
                .lineLimit(node.number("lines").map { max(1, Int($0)) })
                .truncationMode(.tail)
                // The theme's text colour, where the view gives none of its own.
                .modifier(Tint(color: node.text("color") == nil ? role("text") : nil))
        // A link: to a screen (its onClick runs nav.go), or a web address,
        // which the system opens.
        case "Link":
            if let to = node.text("to"), to.range(of: "^[a-zA-Z][a-zA-Z0-9+.-]*:", options: .regularExpression) != nil, let url = URL(string: to) {
                SwiftUI.Link(destination: url) { linkLabel }
                    .tint(role("primary"))
            } else {
                Button { screen.send(node, "onClick") } label: { linkLabel }
                    .buttonStyle(.plain)
                    .accessibilityRemoveTraits(.isButton)
                    .accessibilityAddTraits(.isLink)
            }
        case "Button" where ownFill:
            // Its own colour (and colours under the pointer and while
            // pressed), drawn by the button rather than a box behind it.
            Button { screen.send(node, "onClick") } label: { buttonLabel }
                .buttonStyle(FilledStyle(
                    fill: color(node.text("background")) ?? role("primary") ?? .accentColor,
                    hover: color(node.text("hoverBackground")),
                    press: color(node.text("pressedBackground")),
                    text: color(node.text("color")) ?? .white,
                    hoverText: color(node.text("hoverColor")),
                    radius: node.number("radius").map { CGFloat($0) } ?? appTheme.radius ?? 20
                ))
                .disabled(node.bool("enabled") == false || !node.events.contains("onClick"))
        case "Button":
            Button { screen.send(node, "onClick") } label: { buttonLabel }
                .buttonStyle(.borderedProminent)
                // variant="danger": the theme's role for its colour.
                .tint(node.text("variant").flatMap { role($0) ?? variantColour($0) } ?? role("primary"))
                .buttonBorderShape(appTheme.radius.map { .roundedRectangle(radius: $0) } ?? .automatic)
                .disabled(node.bool("enabled") == false || !node.events.contains("onClick"))
        case "TextField":
            Group {
                // secure: what's typed is hidden (a password).
                if node.bool("secure") == true {
                    SecureField(node.text("placeholder") ?? "", text: fieldText(node, screen))
                } else {
                    TextField(node.text("placeholder") ?? "", text: fieldText(node, screen))
                }
            }
            .textFieldStyle(.roundedBorder)
            .modifier(Autofill(kind: node.text("autocomplete")))
            // problem: what's wrong with what was typed, for VoiceOver.
            // note: the hint under it, while nothing's wrong.
            .accessibilityHint(node.text("problem") ?? node.text("note") ?? "")
            .font(typeFont)
            .kerning(CGFloat(node.number("letterSpacing") ?? 0))
            .modifier(KeyboardKind(kind: node.text("keyboard")))
            .onSubmit { screen.send(node, "onSubmit", text: node.text("value") ?? "") }
        case "Checkbox":
            let on = node.bool("checked") == true
            Button {
                screen.send(node, "onChange", on ? "false" : "true")
            } label: {
                HStack {
                    Image(systemName: on ? "checkmark.square.fill" : "square")
                    Text(node.text("label") ?? "").foregroundStyle(.primary)
                }
            }
            .buttonStyle(.plain)
        case "Switch":
            Toggle(
                node.text("label") ?? "",
                isOn: Binding(get: { node.bool("on") == true }, set: { screen.send(node, "onChange", $0 ? "true" : "false") })
            )
        case "Slider":
            Slider(
                value: Binding(
                    get: { node.args["value"]?.number ?? 0 },
                    set: { screen.send(node, "onChange", String($0)) }
                ),
                in: (node.args["min"]?.number ?? 0)...(max(node.args["max"]?.number ?? 1, (node.args["min"]?.number ?? 0) + 0.0001))
            )
        case "Svg":
            SvgView(
                layers: svgLayers,
                viewBox: node.text("viewBox"),
                width: node.number("width"),
                height: node.number("height")
            )
        case "Image":
            let src = node.text("src") ?? node.values.first ?? ""
            if src.hasPrefix("http://") || src.hasPrefix("https://") {
                AsyncImage(url: URL(string: src)) { image in
                    image.resizable().scaledToFit()
                } placeholder: {
                    ProgressView()
                }
            } else if let picture = bundled(src) {
                picture.resizable().scaledToFit()
            }
        case "Spacer":
            if let size = node.number("size") { Spacer().frame(width: size, height: size) } else { Spacer() }
        case "Row":
            Flex(row: true, spacing: spacing, align: node.text("align") ?? "center", justify: node.text("justify") ?? "start", wrap: node.bool("wrap") == true, fill: true) { kids }
        case "Grid":
            let n = max(1, Int((node.number("columns") ?? 1).rounded()))
            let a: HorizontalAlignment = .leading
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: spacing, alignment: .topLeading), count: n), alignment: a, spacing: spacing) { kids }
        case "Stack":
            // A Stack with a Sheet takes the width it's offered, for the sheet.
            Pinned(fill: fillsWidth || node.children.contains { $0.type == "Sheet" }) { kids }
        case "ScrollView":
            if node.bool("horizontal") == true {
                ScrollView(.horizontal, showsIndicators: false) { HStack(spacing: spacing) { kids } }
            } else {
                Seeking(screen) { ScrollView { VStack(alignment: .leading, spacing: spacing) { kids }.environment(\.scrolling, true) } }
            }
        case "ListView":
            // Only the rows on screen are drawn; inside the screen (which
            // scrolls) the list scrolls with it.
            if scrolling {
                LazyVStack(alignment: .leading, spacing: spacing) { kids }
            } else {
                Seeking(screen) { ScrollView { LazyVStack(alignment: .leading, spacing: spacing) { kids }.environment(\.scrolling, true) } }
            }
        case "Sheet":
            SheetView(node: node, screen: screen) {
                VStack(alignment: .leading, spacing: CGFloat(node.number("spacing") ?? 8)) { kids }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(EdgeInsets(top: 0, leading: 16, bottom: 16, trailing: 16))
            }
        case "Card":
            VStack(alignment: .leading, spacing: spacing) { kids }
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                // A light grey card, unless it gives its own background.
                .background(RoundedRectangle(cornerRadius: CGFloat(node.number("radius") ?? 12)).fill(node.text("background") == nil ? Color.gray.opacity(0.12) : .clear))
                .contentShape(Rectangle())
                .onTapGesture { screen.send(node, "onClick") }
                // The keyboard reaches a card that opens; Return or Space opens it.
                .focusable(node.events.contains("onClick"))
                .onKeyPress(keys: [.return, .space]) { _ in
                    guard node.events.contains("onClick") else { return .ignored }
                    screen.send(node, "onClick")
                    return .handled
                }
                // A card that answers a click is a button for VoiceOver and the keyboard.
                .accessibilityElement(children: node.events.contains("onClick") ? .combine : .contain)
                .accessibilityAddTraits(node.events.contains("onClick") ? .isButton : [])
                .accessibilityAction { screen.send(node, "onClick") }
        case "Screen":
            NavigationStack {
                Seeking(screen) {
                    ScrollView {
                        // Its padding is its views' (16 by default), not around its bar.
                        LazyVStack(alignment: .leading, spacing: 12) { kids }
                            .padding(node.text("padding") == nil ? EdgeInsets(top: 16, leading: 16, bottom: 16, trailing: 16) : sides(node.text("padding")))
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .environment(\.scrolling, true)
                    }
                }
                .navigationTitle(node.text("title") ?? "")
                // showTitle={false}: the title names the app, with no bar.
                .titleBar(node.bool("showTitle") != false)
            }
        case "Column":
            if node.text("align") == nil && node.text("justify") == nil && !node.children.contains(where: { $0.number("grow") != nil }) {
                VStack(alignment: .leading, spacing: spacing) { kids }
            } else {
                Flex(row: false, spacing: spacing, align: node.text("align") ?? "start", justify: node.text("justify") ?? "start", wrap: false, fill: node.number("height") != nil || node.number("grow") != nil) { kids }
            }
        default:
            // Any view this host doesn't know: its children in a column.
            VStack(alignment: .leading, spacing: spacing) { kids }
        }
    }

    /// An Svg's fill: its own, none, or (with no line either) the text colour.
    /// An Svg's layers: its own path, or each of `paths` (a record of a path
    /// and how it's drawn: stroke, strokeWidth, fill, dash), in order.
    private var svgLayers: [SvgLayer] {
        let text: Color = color(node.text("color")) ?? role("text") ?? .primary
        func layer(_ r: [String: Value]) -> SvgLayer {
            let line = color(r["stroke"]?.text)
            let fill: Color? = r["fill"]?.text == "none" ? nil : color(r["fill"]?.text) ?? (line == nil ? text : nil)
            let dash: [CGFloat] = (r["dash"]?.text ?? "").split(whereSeparator: { $0 == " " || $0 == "," }).compactMap { Double($0) }.map { CGFloat($0) }
            return SvgLayer(d: r["path"]?.text ?? "", stroke: line, fill: fill, lineWidth: r["strokeWidth"]?.number.map { CGFloat($0) } ?? 1, dash: dash)
        }
        if case .list(let rs) = node.args["paths"] ?? .null {
            return rs.compactMap { if case .record(let r) = $0 { return layer(r) } else { return nil } }
        }
        return [layer(node.args)]
    }

    /// A Text sits at its `align` in a frame wider than it; other views in the middle.
    private var frameAlignment: Alignment {
        guard node.type == "Text" else { return .center }
        switch node.text("align") {
        case "center": return .center
        case "end": return .trailing
        default: return .leading
        }
    }

    private var access: Access {
        // A Sheet's description names its handle instead.
        Access(description: node.type == "Sheet" ? nil : node.text("description"), pressed: node.bool("pressed"), expanded: node.bool("expanded"), heading: ["Text", "Button", "Card"].contains(node.type) ? node.number("heading") : nil)
    }

    /// A Button that paints its own colour: a plain background, or colours
    /// under the pointer and while pressed.
    private var ownFill: Bool {
        guard node.type == "Button" else { return false }
        if node.text("hoverBackground") != nil || node.text("pressedBackground") != nil { return true }
        guard let b = node.text("background") else { return false }
        let p = paintOf(b)
        return p.color != nil && p.gradient == nil && p.dots == nil
    }

    /// The ring the keyboard's focus draws: focusRing ("3 #2e7d32", or
    /// "none"), else the theme's focus colour (or primary) and focusWidth.
    private var ring: Ring? {
        let focusable = ["Button", "Link", "TextField"].contains(node.type) || (node.type == "Card" && node.events.contains("onClick"))
        guard focusable else { return nil }
        let own = node.text("focusRing")?.trimmingCharacters(in: .whitespaces) ?? ""
        if own == "none" { return nil }
        var width = appTheme.light?["focusWidth"]?.number ?? appTheme.dark?["focusWidth"]?.number ?? 2
        var paint: Color? = nil
        if !own.isEmpty {
            let parts = own.split(whereSeparator: { $0 == " " }).map(String.init)
            if let n = Double(parts[0]) { width = n; if parts.count > 1 { paint = color(parts[1]) } } else { paint = color(parts[0]) }
        }
        guard width > 0 else { return nil }
        let radius = node.number("radius").map { CGFloat($0) } ?? (node.type == "Button" ? CGFloat(appTheme.radius ?? 20) : node.type == "Card" ? 12 : 4)
        return Ring(width: CGFloat(width), color: paint ?? role("focus") ?? role("primary") ?? .accentColor, radius: radius)
    }

    private func styled<V: View>(_ v: V) -> some View {
        v.modifier(RingIf(ring: ring)).modifier(AnchorId(name: node.text("anchor"))).padding(node.type == "Screen" ? EdgeInsets() : sides(node.text("padding")))
            // A Sheet's height is how tall it opens, not its frame.
            .frame(width: node.number("width"), height: node.type == "Sheet" ? nil : node.number("height"), alignment: frameAlignment)
            .frame(minWidth: node.number("minWidth"), maxWidth: node.number("maxWidth") ?? (fillsWidth && node.number("width") == nil ? .infinity : nil),
                   minHeight: node.number("minHeight"), maxHeight: node.number("maxHeight") ?? (fillsHeight && node.number("height") == nil ? .infinity : nil),
                   alignment: .topLeading)
            .modifier(Decor(
                background: ownFill ? nil : node.text("background"),
                hoverBackground: ownFill ? nil : node.text("hoverBackground"),
                pressedBackground: ownFill ? nil : node.text("pressedBackground"),
                tint: ownFill ? nil : color(node.text("color")),
                hoverTint: ownFill ? nil : color(node.text("hoverColor")),
                radius: ownFill || node.type == "Sheet" ? 0 : node.number("radius") ?? 0,
                line: line(node.text("border")),
                shadows: shadowsOf(node.text("shadow"))
            ))
            .opacity(Double(min(1, max(0, node.number("opacity") ?? 1))))
            .modifier(Pointer(name: node.text("cursor")))
            .modifier(access)
            // animate={true}: its size, padding and colours glide when they change.
            .animation(node.bool("animate") == true ? .easeOut(duration: 0.25) : nil, value: looks)
            .modifier(Appear(how: node.text("transition") ?? ""))
            .modifier(LayoutReport(node: node, screen: screen))
            // What its Row, Column or Stack reads: its share of the room, its pins.
            .layoutValue(key: GrowKey.self, value: node.number("grow") ?? (parent.fill ? 1 : 0))
            // A Sheet covers its whole Stack (and draws its panel at the bottom).
            .layoutValue(key: PinKey.self, value: node.type == "Sheet" ? [0, 0, 0, 0] : [node.number("top"), node.number("left"), node.number("right"), node.number("bottom")])
    }

    /// border="1 #e4e4e7": its width, then its colour (a colour alone: 1 wide).
    private func line(_ b: String?) -> (CGFloat, Color)? {
        guard let parts = b?.split(separator: " ").map(String.init), let first = parts.first else { return nil }
        if let w = Double(first) {
            return (CGFloat(w), color(parts.count > 1 ? parts[1] : "#000000") ?? .black)
        }
        return (1, color(first) ?? .black)
    }

    /// What animate={true} watches: the attributes that glide.
    private var looks: String {
        ["width", "height", "padding", "background", "color"].map { node.args[$0].map { "\($0)" } ?? "" }.joined(separator: "|")
    }
}

/// onLayout: the view's size after layout, `{width, height}` in points,
/// each time it changes.
struct LayoutReport: ViewModifier {
    let node: Node
    let screen: Screen

    func body(content: Content) -> some View {
        if node.events.contains("onLayout") {
            content.background(GeometryReader { g in
                Color.clear
                    .onAppear { report(g.size) }
                    .onChange(of: g.size) { _, s in report(s) }
            })
        } else {
            content
        }
    }

    private func report(_ s: CGSize) {
        screen.send(node, "onLayout", "{\"width\":\((s.width * 2).rounded() / 2),\"height\":\((s.height * 2).rounded() / 2)}")
    }
}

/// keyboard="number": the phone's keyboard for a text field.
/// A TextField's text, with what's typed past its maxLength left out.
@MainActor func fieldText(_ node: Node, _ screen: Screen) -> Binding<String> {
    Binding(get: { node.text("value") ?? "" }, set: { t in
        let most = node.number("maxLength").map { Int($0) }
        screen.send(node, "onChange", text: most.map { String(t.prefix(max(0, $0))) } ?? t)
    })
}

/// autocomplete="postal-code": what the system may fill in.
struct Autofill: ViewModifier {
    let kind: String?
    func body(content: Content) -> some View {
        #if os(iOS)
        content.textContentType({
            switch kind {
            case "postal-code": return .postalCode
            case "email": return .emailAddress
            case "name": return .name
            case "tel": return .telephoneNumber
            case "one-time-code": return .oneTimeCode
            case "street-address": return .fullStreetAddress
            case "username": return .username
            case "new-password": return .newPassword
            case "current-password": return .password
            default: return nil
            }
        }())
        #else
        content
        #endif
    }
}

struct KeyboardKind: ViewModifier {
    let kind: String?
    func body(content: Content) -> some View {
        #if os(iOS)
        switch kind {
        case "number": content.keyboardType(.numberPad)
        case "decimal": content.keyboardType(.decimalPad)
        case "email": content.keyboardType(.emailAddress).textInputAutocapitalization(.never)
        case "phone": content.keyboardType(.phonePad)
        case "url": content.keyboardType(.URL).textInputAutocapitalization(.never)
        default: content
        }
        #else
        content
        #endif
    }
}

/// The ring the keyboard's focus draws, inside the view (so a rounded parent
/// doesn't cut it), in place of the system's own.
struct Ring {
    let width: CGFloat
    let color: Color
    let radius: CGFloat
}

struct RingIf: ViewModifier {
    let ring: Ring?
    @FocusState private var focused: Bool

    func body(content: Content) -> some View {
        if let ring {
            content
                .focused($focused)
                .focusEffectDisabled()
                .overlay(RoundedRectangle(cornerRadius: ring.radius).strokeBorder(focused ? ring.color : .clear, lineWidth: ring.width).allowsHitTesting(false))
        } else {
            content
        }
    }
}

/// A button in its own colour, with its colours under the pointer and while
/// pressed (or a little lighter and darker without them).
struct FilledStyle: ButtonStyle {
    let fill: Color
    let hover: Color?
    let press: Color?
    let text: Color
    let hoverText: Color?
    let radius: CGFloat

    func makeBody(configuration: Configuration) -> some View {
        FilledBody(style: self, configuration: configuration)
    }

    struct FilledBody: View {
        let style: FilledStyle
        let configuration: ButtonStyleConfiguration
        @State private var over = false
        @Environment(\.isEnabled) private var enabled

        var body: some View {
            let pressed = configuration.isPressed
            let base = pressed ? (style.press ?? (over ? style.hover : nil) ?? style.fill) : over ? (style.hover ?? style.fill) : style.fill
            let shade = (pressed && style.press == nil) ? 0.9 : (over && !pressed && style.hover == nil) ? 1.1 : 1.0
            configuration.label
                .foregroundStyle(over ? (style.hoverText ?? style.text) : style.text)
                .padding(.horizontal, 20)
                .padding(.vertical, 10)
                .background(RoundedRectangle(cornerRadius: style.radius).fill(base).brightness(shade - 1))
                .contentShape(RoundedRectangle(cornerRadius: style.radius))
                .opacity(enabled ? 1 : 0.38)
                .onHover { over = $0 }
        }
    }
}

/// A view's background with rounded corners, a line around it and a shadow under it.
struct Decor: ViewModifier {
    let background: String?
    let hoverBackground: String?
    let pressedBackground: String?
    let tint: Color?
    let hoverTint: Color?
    let radius: CGFloat
    let line: (CGFloat, Color)?
    let shadows: [SoftShadow]
    @State private var over = false
    @State private var down = false

    /// What it paints now: its background, or the one under the mouse or while pressed.
    private var paint: ViewPaint {
        if down, let p = pressedBackground { return paintOf(p) }
        if over, let h = hoverBackground { return paintOf(h) }
        return paintOf(background)
    }
    private var watches: Bool { hoverBackground != nil || pressedBackground != nil || hoverTint != nil }
    private var shownTint: Color? { over ? (hoverTint ?? tint) : tint }

    func body(content: Content) -> some View {
        let p = paint
        let outer = shadows.filter { !$0.inset }
        let inner = shadows.filter { $0.inset }
        let shape = RoundedRectangle(cornerRadius: radius)
        return content
            .modifier(Tint(color: shownTint))
            // Rounded corners clip what's inside (a picture, a game).
            .clipShape(Corners(radius: radius))
            .background(
                ZStack {
                    // Each shadow under it; one with a spread is its shape
                    // grown by it, blurred. (A CSS blur is twice SwiftUI's radius.)
                    ForEach(Array(outer.enumerated()), id: \.offset) { _, sh in
                        if sh.spread != 0 {
                            RoundedRectangle(cornerRadius: max(0, radius + sh.spread)).fill(sh.color)
                                .padding(-sh.spread).offset(x: sh.x, y: sh.y).blur(radius: sh.blur / 2)
                        } else {
                            shape.fill(p.color ?? .clear).shadow(color: sh.color, radius: sh.blur / 2, x: sh.x, y: sh.y)
                        }
                    }
                    shape.fill(p.color ?? .clear)
                    if let g = p.gradient { shape.fill(g) }
                    if let d = p.dots { DotsView(dots: d).clipShape(shape) }
                }
            )
            // An inset shadow: a ring inside the edge, as wide as its spread.
            .overlay(ZStack {
                ForEach(Array(inner.enumerated()), id: \.offset) { _, sh in
                    shape.strokeBorder(sh.color, lineWidth: max(1, sh.spread)).blur(radius: sh.blur / 2).clipShape(shape)
                }
            })
            .overlay(shape.stroke(line?.1 ?? .clear, lineWidth: line?.0 ?? 0))
            .onHover { inside in if watches { over = inside; if !inside { down = false } } }
            .simultaneousGesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { _ in if pressedBackground != nil { down = true } }
                    .onEnded { _ in down = false },
                including: pressedBackground != nil ? .all : .subviews
            )
    }
}

/// shadow={n} (0 to 4, how high it floats) or "0 1 2 #0F1E33/6, 0 8 24
/// #0F1E33/8": several, each across, down, blur (as on the web), spread,
/// colour, and `inset` for one inside it.
struct SoftShadow {
    let x: CGFloat
    let y: CGFloat
    let blur: CGFloat
    var spread: CGFloat = 0
    var inset = false
    let color: Color
}

func shadowsOf(_ v: String?) -> [SoftShadow] {
    guard let v = v?.trimmingCharacters(in: .whitespaces), !v.isEmpty else { return [] }
    if let k = Double(v) {
        let lift = CGFloat(min(4, max(0, k)))
        return lift > 0 ? [SoftShadow(x: 0, y: lift, blur: lift * 3, color: .black.opacity(0.08 + Double(lift) * 0.03))] : []
    }
    // Split at the commas outside brackets.
    var layers: [String] = [], cur = "", depth = 0
    for ch in v {
        if ch == "(" { depth += 1 }
        if ch == ")" { depth -= 1 }
        if ch == "," && depth == 0 { layers.append(cur); cur = "" } else { cur.append(ch) }
    }
    layers.append(cur)
    return layers.compactMap { layer in
        var parts = layer.split(whereSeparator: { $0 == " " }).map(String.init)
        let inset = parts.contains("inset")
        parts.removeAll { $0 == "inset" }
        var nums: [CGFloat] = []
        while let first = parts.first, let n = Double(first) {
            nums.append(CGFloat(n))
            parts.removeFirst()
        }
        if nums.isEmpty { return nil }
        let shade = color(parts.joined(separator: " ")) ?? .black.opacity(0.2)
        switch nums.count {
        case 1: return SoftShadow(x: 0, y: 0, blur: nums[0], inset: inset, color: shade)
        case 2: return SoftShadow(x: 0, y: nums[0], blur: nums[1], inset: inset, color: shade)
        default: return SoftShadow(x: nums[0], y: nums[1], blur: nums[2], spread: nums.count > 3 ? nums[3] : 0, inset: inset, color: shade)
        }
    }
}

/// A grid of dots: their colour, how far apart, how big, a colour under them.
struct Dots {
    let color: Color
    let gap: CGFloat
    let size: CGFloat
    let under: Color?
}

/// What a background paints: a colour, a gradient, or dots.
struct ViewPaint {
    var color: Color? = nil
    var gradient: LinearGradient? = nil
    var dots: Dots? = nil
}

/// A call's arguments, split at the commas outside brackets.
func argsOf(_ t: String) -> [String] {
    var out: [String] = []
    var depth = 0
    var cur = ""
    for ch in t {
        if ch == "(" { depth += 1 }
        if ch == ")" { depth -= 1 }
        if ch == "," && depth == 0 {
            out.append(cur.trimmingCharacters(in: .whitespaces))
            cur = ""
        } else {
            cur.append(ch)
        }
    }
    let last = cur.trimmingCharacters(in: .whitespaces)
    if !last.isEmpty { out.append(last) }
    return out
}

/// background="gradient(180, #f6f1e7, #efe7d6)" (its angle, as on the web:
/// 180 goes down, then its colours) or "dots(#d6cfc0, 16, 1.5)"; else a colour.
func paintOf(_ v: String?) -> ViewPaint {
    guard let v = v?.trimmingCharacters(in: .whitespaces) else { return ViewPaint() }
    let isGradient = v.hasPrefix("gradient(") && v.hasSuffix(")")
    let isDots = v.hasPrefix("dots(") && v.hasSuffix(")")
    if !isGradient && !isDots { return ViewPaint(color: color(v)) }
    let inner = String(v[v.index(after: v.firstIndex(of: "(")!)..<v.index(before: v.endIndex)])
    let xs = argsOf(inner)
    if isGradient {
        let angle = xs.first.flatMap { Double($0) }
        var stops: [Color] = (angle == nil ? xs : Array(xs.dropFirst())).map { color($0) ?? .clear }
        if stops.count < 2 { stops += stops }
        let t = (angle ?? 180) * .pi / 180
        let dx = CGFloat(sin(t)) / 2
        let dy = CGFloat(-cos(t)) / 2
        let start = UnitPoint(x: 0.5 - dx, y: 0.5 - dy)
        let end = UnitPoint(x: 0.5 + dx, y: 0.5 + dy)
        return ViewPaint(gradient: LinearGradient(colors: stops, startPoint: start, endPoint: end))
    }
    let dotColor = xs.first.flatMap { color($0) } ?? .black.opacity(0.2)
    let gap = CGFloat(xs.count > 1 ? Double(xs[1]) ?? 16 : 16)
    let size = CGFloat(xs.count > 2 ? Double(xs[2]) ?? 1 : 1)
    let under = xs.count > 3 ? color(xs[3]) : nil
    return ViewPaint(dots: Dots(color: dotColor, gap: gap, size: size, under: under))
}

/// Dots drawn behind a view, one in the middle of each cell, as on the web.
struct DotsView: View {
    let dots: Dots
    var body: some View {
        Canvas { ctx, size in
            if let u = dots.under { ctx.fill(Path(CGRect(origin: .zero, size: size)), with: .color(u)) }
            var y = dots.gap / 2
            while y < size.height + dots.gap {
                var x = dots.gap / 2
                while x < size.width + dots.gap {
                    let r = CGRect(x: x - dots.size, y: y - dots.size, width: dots.size * 2, height: dots.size * 2)
                    ctx.fill(Path(ellipseIn: r), with: .color(dots.color))
                    x += dots.gap
                }
                y += dots.gap
            }
        }
    }
}

/// The view's rounded corners to clip to, or (no radius) nothing clipped.
struct Corners: Shape {
    let radius: CGFloat
    func path(in rect: CGRect) -> Path {
        radius > 0 ? Path(roundedRect: rect, cornerRadius: radius) : Path(rect.insetBy(dx: -100_000, dy: -100_000))
    }
}

/// What a screen reader says: description (an icon-only button), a toggle's
/// pressed, an opening thing's expanded, and heading={1..6}.
struct Access: ViewModifier {
    let description: String?
    let pressed: Bool?
    let expanded: Bool?
    let heading: CGFloat?

    func body(content: Content) -> some View {
        let level: AccessibilityHeadingLevel = {
            switch Int((heading ?? 0).rounded()) {
            case 1: return .h1
            case 2: return .h2
            case 3: return .h3
            case 4: return .h4
            case 5: return .h5
            default: return .h6
            }
        }()
        let value: String? = pressed.map { $0 ? "on" : "off" } ?? expanded.map { $0 ? "expanded" : "collapsed" }
        content
            .given(description) { v, d in v.accessibilityLabel(Text(d)) }
            .given(value) { v, s in v.accessibilityValue(Text(s)) }
            .given(heading) { v, _ in v.accessibilityAddTraits(.isHeader).accessibilityHeading(level) }
            .given(pressed == true ? true : nil) { v, _ in v.accessibilityAddTraits(.isSelected) }
    }
}

extension View {
    /// The view changed by `apply` when there's a value, else as it is.
    @ViewBuilder func given<T, R: View>(_ value: T?, _ apply: (Self, T) -> R) -> some View {
        if let v = value { apply(self, v) } else { self }
    }
}

/// A Sheet's panel: `peek` tall at the bottom, opened (a tap on its handle,
/// or a drag) to `height`, or 85% of the room; its views scroll inside it.
struct SheetView<Content: View>: View {
    let node: Node
    let screen: Screen
    @ViewBuilder let content: () -> Content
    @State private var own = false
    @State private var dragged: CGFloat?

    private var open: Bool { node.bool("open") ?? own }
    private var peek: CGFloat { node.number("peek") ?? 96 }

    private func set(_ value: Bool) {
        own = value
        dragged = nil
        screen.send(node, "onChange", value ? "true" : "false")
    }

    /// handleSize="40 5": the handle's width and height.
    private var handleSize: (CGFloat, CGFloat) {
        let xs = (node.text("handleSize") ?? "").split(separator: " ").compactMap { Double($0) }
        return xs.count == 2 ? (CGFloat(xs[0]), CGFloat(xs[1])) : (36, 4)
    }

    var body: some View {
        GeometryReader { geo in
            let full: CGFloat = max(peek, node.number("height") ?? geo.size.height * 0.85)
            let h: CGFloat = min(full, max(peek, dragged ?? (open ? full : peek)))
            VStack(spacing: 0) {
                Spacer(minLength: 0)
                VStack(spacing: 0) {
                    Capsule().fill(color(node.text("handleColor")) ?? Color.primary.opacity(0.25)).frame(width: handleSize.0, height: handleSize.1)
                        .frame(maxWidth: .infinity).frame(height: 24)
                        .contentShape(Rectangle())
                        .onTapGesture { set(!open) }
                        // Measured on the screen: the handle moves with the finger.
                        .gesture(DragGesture(coordinateSpace: .global)
                            .onChanged { g in dragged = min(full, max(peek, (open ? full : peek) - g.translation.height)) }
                            .onEnded { g in
                                let speed: CGFloat = -(g.predictedEndTranslation.height - g.translation.height)
                                let at: CGFloat = dragged ?? h
                                set(abs(speed) > 120 ? speed > 0 : at > (peek + full) / 2)
                            })
                        .accessibilityElement()
                        .accessibilityLabel(node.text("description") ?? "Sheet")
                        .accessibilityAddTraits(.isButton)
                        .accessibilityValue(open ? "expanded" : "collapsed")
                        .accessibilityAction { set(!open) }
                    ScrollView { content() }
                }
                .frame(height: h)
                .frame(maxWidth: .infinity)
                .background(UnevenRoundedRectangle(topLeadingRadius: CGFloat(node.number("radius") ?? 16), topTrailingRadius: CGFloat(node.number("radius") ?? 16)).fill(role("surface") ?? Color(white: 1)).shadow(color: .black.opacity(0.12), radius: 12, y: -4))
                .animation(dragged == nil ? .easeOut(duration: 0.25) : nil, value: h)
            }
        }
    }
}

/// One path of an Svg and how it's drawn (dash: on, off, ... as in SVG).
struct SvgLayer {
    let d: String
    let stroke: Color?
    let fill: Color?
    let lineWidth: CGFloat
    let dash: [CGFloat]
}

/// An Svg view: its paths drawn in the room its viewBox (or the paths' own
/// bounds) gives, scaled to fit its width and height, their lines scaled too.
struct SvgView: View {
    let layers: [SvgLayer]
    let viewBox: String?
    let width: CGFloat?
    let height: CGFloat?

    private var box: CGRect {
        let parts: [Double] = (viewBox ?? "").split(whereSeparator: { $0 == " " || $0 == "," }).compactMap { Double($0) }
        if parts.count == 4 {
            return CGRect(x: parts[0], y: parts[1], width: parts[2], height: parts[3])
        }
        var all = CGRect.null
        for l in layers {
            let margin: CGFloat = l.stroke == nil ? 0 : l.lineWidth / 2
            all = all.union(svgPath(l.d).boundingBoxOfPath.insetBy(dx: -margin, dy: -margin))
        }
        return all.isNull ? .zero : all
    }

    private var size: CGSize {
        let b = box
        let ratio: CGFloat = b.height > 0 ? b.width / b.height : 1
        let w: CGFloat = width ?? (height.map { $0 * ratio } ?? b.width)
        let h: CGFloat = height ?? (width.map { $0 / ratio } ?? b.height)
        return CGSize(width: w, height: h)
    }

    var body: some View {
        let b = box
        let s = size
        let k: CGFloat = b.width > 0 && b.height > 0 ? min(s.width / b.width, s.height / b.height) : 1
        ZStack {
            ForEach(layers.indices, id: \.self) { i in
                SvgLayerView(layer: layers[i], box: b, scale: k)
            }
        }
        .frame(width: s.width, height: s.height)
    }
}

/// One layer: filled, then its line (dashed if it has a dash pattern).
struct SvgLayerView: View {
    let layer: SvgLayer
    let box: CGRect
    let scale: CGFloat

    var body: some View {
        let shape = SvgShape(drawn: Path(svgPath(layer.d)), box: box)
        let dash: [CGFloat] = layer.dash.map { $0 * scale }
        let style = StrokeStyle(lineWidth: layer.lineWidth * scale, lineCap: .round, lineJoin: .round, dash: dash)
        ZStack {
            if let f = layer.fill { shape.fill(f) }
            if let l = layer.stroke { shape.stroke(l, style: style) }
        }
    }
}

/// A path in its box, scaled to fit the room it's given, in the middle.
struct SvgShape: Shape {
    let drawn: Path
    let box: CGRect

    func path(in rect: CGRect) -> Path {
        guard box.width > 0, box.height > 0 else { return Path() }
        let k: CGFloat = min(rect.width / box.width, rect.height / box.height)
        let dx: CGFloat = rect.minX + (rect.width - box.width * k) / 2 - box.minX * k
        let dy: CGFloat = rect.minY + (rect.height - box.height * k) / 2 - box.minY * k
        return drawn.applying(CGAffineTransform(translationX: dx, y: dy).scaledBy(x: k, y: k))
    }
}

/// SVG path data ("M24 96 L120 20 Z": every command, absolute and relative,
/// arcs too) as a path. What it can't read ends the path there.
func svgPath(_ d: String) -> CGPath {
    let path = CGMutablePath()
    let pattern = try! NSRegularExpression(pattern: "[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\\d+\\.?\\d*|\\.\\d+)(?:[eE][-+]?\\d+)?")
    let text = d as NSString
    let tokens: [String] = pattern.matches(in: d, range: NSRange(location: 0, length: text.length)).map { text.substring(with: $0.range) }
    func isCmd(_ t: String) -> Bool { t.count == 1 && t.first!.isLetter }
    var i = 0
    var cmd = "M"
    var last = ""
    var x: CGFloat = 0, y: CGFloat = 0, startX: CGFloat = 0, startY: CGFloat = 0, ctrlX: CGFloat = 0, ctrlY: CGFloat = 0
    func n() -> CGFloat? {
        guard i < tokens.count, let v = Double(tokens[i]) else { return nil }
        i += 1
        return CGFloat(v)
    }
    while i < tokens.count {
        if isCmd(tokens[i]) { cmd = tokens[i]; i += 1 }
        let rel = cmd == cmd.lowercased()
        let c = cmd.uppercased()
        let ox: CGFloat = rel ? x : 0
        let oy: CGFloat = rel ? y : 0
        switch c {
        case "M":
            guard let a = n(), let b = n() else { return path }
            x = ox + a; y = oy + b
            path.move(to: CGPoint(x: x, y: y))
            startX = x; startY = y
            // More pairs after a move are lines.
            cmd = rel ? "l" : "L"
        case "L":
            guard let a = n(), let b = n() else { return path }
            x = ox + a; y = oy + b
            path.addLine(to: CGPoint(x: x, y: y))
        case "H":
            guard let a = n() else { return path }
            x = ox + a
            path.addLine(to: CGPoint(x: x, y: y))
        case "V":
            guard let b = n() else { return path }
            y = oy + b
            path.addLine(to: CGPoint(x: x, y: y))
        case "C", "S":
            let smooth = last == "C" || last == "S"
            var x1: CGFloat = smooth ? 2 * x - ctrlX : x
            var y1: CGFloat = smooth ? 2 * y - ctrlY : y
            if c == "C" {
                guard let a = n(), let b = n() else { return path }
                x1 = ox + a; y1 = oy + b
            }
            guard let a2 = n(), let b2 = n(), let a = n(), let b = n() else { return path }
            let x2: CGFloat = ox + a2, y2: CGFloat = oy + b2
            x = ox + a; y = oy + b
            path.addCurve(to: CGPoint(x: x, y: y), control1: CGPoint(x: x1, y: y1), control2: CGPoint(x: x2, y: y2))
            ctrlX = x2; ctrlY = y2
        case "Q", "T":
            let smooth = last == "Q" || last == "T"
            var qx: CGFloat = smooth ? 2 * x - ctrlX : x
            var qy: CGFloat = smooth ? 2 * y - ctrlY : y
            if c == "Q" {
                guard let a = n(), let b = n() else { return path }
                qx = ox + a; qy = oy + b
            }
            guard let a = n(), let b = n() else { return path }
            x = ox + a; y = oy + b
            path.addQuadCurve(to: CGPoint(x: x, y: y), control: CGPoint(x: qx, y: qy))
            ctrlX = qx; ctrlY = qy
        case "A":
            guard let rx = n(), let ry = n(), let turn = n(), let large = n(), let sweep = n(), let a = n(), let b = n() else { return path }
            let from = CGPoint(x: x, y: y)
            x = ox + a; y = oy + b
            addSvgArc(path, from: from, to: CGPoint(x: x, y: y), rx: rx, ry: ry, degrees: turn, large: large != 0, sweep: sweep != 0)
        case "Z":
            path.closeSubpath()
            x = startX; y = startY
            if i < tokens.count && !isCmd(tokens[i]) { i += 1 }
        default:
            i += 1
        }
        last = c
    }
    return path
}

/// An SVG arc (its two ends, radii, turn and flags) as cubic curves, as the
/// SVG specification works out its centre.
func addSvgArc(_ path: CGMutablePath, from p0: CGPoint, to p1: CGPoint, rx rx0: CGFloat, ry ry0: CGFloat, degrees: CGFloat, large: Bool, sweep: Bool) {
    var rx: CGFloat = abs(rx0)
    var ry: CGFloat = abs(ry0)
    if rx == 0 || ry == 0 || p0 == p1 {
        path.addLine(to: p1)
        return
    }
    let phi: CGFloat = degrees * .pi / 180
    let cosP: CGFloat = cos(phi)
    let sinP: CGFloat = sin(phi)
    let dx: CGFloat = (p0.x - p1.x) / 2
    let dy: CGFloat = (p0.y - p1.y) / 2
    let x1: CGFloat = cosP * dx + sinP * dy
    let y1: CGFloat = cosP * dy - sinP * dx
    let lambda: CGFloat = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry)
    if lambda > 1 {
        rx *= sqrt(lambda)
        ry *= sqrt(lambda)
    }
    let rxx: CGFloat = rx * rx
    let ryy: CGFloat = ry * ry
    let top: CGFloat = rxx * ryy - rxx * y1 * y1 - ryy * x1 * x1
    let bottom: CGFloat = rxx * y1 * y1 + ryy * x1 * x1
    var coef: CGFloat = bottom > 0 ? sqrt(max(0, top / bottom)) : 0
    if large == sweep { coef = -coef }
    let cxp: CGFloat = coef * rx * y1 / ry
    let cyp: CGFloat = -coef * ry * x1 / rx
    let cx: CGFloat = cosP * cxp - sinP * cyp + (p0.x + p1.x) / 2
    let cy: CGFloat = sinP * cxp + cosP * cyp + (p0.y + p1.y) / 2
    func angle(_ ux: CGFloat, _ uy: CGFloat, _ vx: CGFloat, _ vy: CGFloat) -> CGFloat {
        atan2(ux * vy - uy * vx, ux * vx + uy * vy)
    }
    let ux: CGFloat = (x1 - cxp) / rx
    let uy: CGFloat = (y1 - cyp) / ry
    let vx: CGFloat = (-x1 - cxp) / rx
    let vy: CGFloat = (-y1 - cyp) / ry
    let start: CGFloat = angle(1, 0, ux, uy)
    var turnBy: CGFloat = angle(ux, uy, vx, vy)
    if !sweep && turnBy > 0 { turnBy -= 2 * .pi }
    if sweep && turnBy < 0 { turnBy += 2 * .pi }
    let count: Int = max(1, Int(ceil(abs(turnBy) / (.pi / 2))))
    let step: CGFloat = turnBy / CGFloat(count)
    let k: CGFloat = 4 / 3 * tan(step / 4)
    func point(_ ex: CGFloat, _ ey: CGFloat) -> CGPoint {
        let px: CGFloat = cx + cosP * rx * ex - sinP * ry * ey
        let py: CGFloat = cy + sinP * rx * ex + cosP * ry * ey
        return CGPoint(x: px, y: py)
    }
    var t: CGFloat = start
    for _ in 0..<count {
        let c1: CGFloat = cos(t), s1: CGFloat = sin(t)
        let c2: CGFloat = cos(t + step), s2: CGFloat = sin(t + step)
        path.addCurve(to: point(c2, s2), control1: point(c1 - k * s1, s1 + k * c1), control2: point(c2 + k * s2, s2 - k * c2))
        t += step
    }
}

/// transition="fade" | "slide" | "scale": how a view comes in when it appears.
struct Appear: ViewModifier {
    let how: String
    @State private var shown = false
    @Environment(\.accessibilityReduceMotion) private var still

    func body(content: Content) -> some View {
        if how != "fade" && how != "slide" && how != "scale" || still {
            content
        } else {
            content
                .opacity(shown ? 1 : 0)
                .offset(y: how == "slide" && !shown ? 16 : 0)
                .scaleEffect(how == "scale" && !shown ? 0.85 : 1)
                .onAppear {
                    withAnimation(how == "scale" ? .spring(response: 0.3, dampingFraction: 0.7) : .easeOut(duration: how == "slide" ? 0.3 : 0.25)) { shown = true }
                }
        }
    }
}

/// The pointer over a view (a mouse or trackpad on an iPad or a Mac). On
/// a Mac: a hand for links and dragging, an I-beam for text. On an iPad the
/// pointer is a dot that takes the view's shape when it's something to tap.
struct Pointer: ViewModifier {
    let name: String?

    func body(content: Content) -> some View {
        let kind = name?.split(separator: " ").first.map(String.init) ?? ""
        #if os(macOS)
        if #available(macOS 15.0, *), let style = style(kind) {
            content.pointerStyle(style)
        } else {
            content
        }
        #else
        if ["pointer", "grab", "grabbing"].contains(kind) {
            content.hoverEffect(.highlight)
        } else {
            content
        }
        #endif
    }

    #if os(macOS)
    @available(macOS 15.0, *)
    private func style(_ kind: String) -> PointerStyle? {
        switch kind {
        case "pointer": return .link
        case "grab": return .grabIdle
        case "grabbing": return .grabActive
        case "text": return .horizontalText
        case "crosshair": return .rectSelection
        default: return nil
        }
    }
    #endif
}

/// A text color only where the app gives one: buttons keep their own.
struct Tint: ViewModifier {
    let color: Color?

    func body(content: Content) -> some View {
        if let color { content.foregroundStyle(color) } else { content }
    }
}

/// The whole app: the root component, or what went wrong.
struct ScreenRoot: View {
    @StateObject private var screen = Screen()

    var body: some View {
        VStack {
            if let tree = screen.tree {
                NodeView(node: tree, screen: screen)
            }
            if let e = screen.error {
                Text(e).foregroundStyle(.red).padding()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background { if let c = role("background") { c.ignoresSafeArea() } }
        // The window resized, the phone turned or folded, the keyboard came
        // up: the components draw again.
        .background(GeometryReader { g in
            Color.clear
                .onAppear { screen.resize(g.size, g.safeAreaInsets) }
                .onChange(of: g.size) { _, s in screen.resize(s, g.safeAreaInsets) }
                .onChange(of: g.safeAreaInsets) { _, e in screen.resize(g.size, e) }
                .modifier(Hinge(screen: screen, geometry: g))
        })
        .modifier(Keyboard(screen: screen))
        .safeAreaInset(edge: .bottom) {
            if let h = screen.history, h.of > 0 {
                TimeBar(history: h, screen: screen)
            }
        }
    }
}

/// A foldable's hinge (iOS 27.1, iPhone Duo): how far it's open, and where
/// the fold lies on the screen. Nothing on a phone that doesn't fold.
struct Hinge: ViewModifier {
    let screen: Screen
    let geometry: GeometryProxy

    func body(content: Content) -> some View {
        #if os(iOS)
        if #available(iOS 27.1, *) {
            content.onHingeChange { _, now in
                guard let h = now.hinge else {
                    screen.hinged(nil, 0, [])
                    return
                }
                let state = h.status == .closed ? "closed" : h.status == .partiallyOpen ? "half" : "flat"
                // In the window's points: the geometry starts inside the safe area.
                let at = geometry.safeAreaInsets
                let folds = geometry.reservedRegions(kind: .division).map { $0.frame.offsetBy(dx: at.leading, dy: at.top) }
                screen.hinged(state, h.angle.degrees, folds)
            }
        } else {
            content
        }
        #else
        content
        #endif
    }
}

/// The on-screen keyboard's height, as it comes up and goes (iOS).
struct Keyboard: ViewModifier {
    let screen: Screen

    func body(content: Content) -> some View {
        #if os(iOS)
        content
            .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { n in
                guard let end = n.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
                screen.keyboardFrame(end.minY, screenHeight: UIScreen.main.bounds.height)
            }
            .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
                screen.keyboardFrame(UIScreen.main.bounds.height, screenHeight: UIScreen.main.bounds.height)
            }
        #else
        content
        #endif
    }
}

/// The bar that steps back and forward through the changes: "2/5  App: Button onClick".
struct TimeBar: View {
    let history: History
    let screen: Screen

    var body: some View {
        HStack(spacing: 12) {
            Button { screen.travel("$back") } label: { Image(systemName: "chevron.backward") }
                .disabled(history.at == 0)
                .accessibilityLabel("Step back")
            Text("\(history.at)/\(history.of)  \(history.label)")
                .font(.footnote.monospaced())
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button { screen.travel("$forward") } label: { Image(systemName: "chevron.forward") }
                .disabled(history.at >= history.of)
                .accessibilityLabel("Step forward")
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(.bar)
    }
}

@main
struct ElysiumApp: App {
    init() {
        // A run without a window, for a test: print the tree's texts, press
        // the first button, print them again.
        if ProcessInfo.processInfo.environment["ELYSIUM_SCREEN_CHECK"] != nil {
            MainActor.assumeIsolated {
                let screen = Screen()
                func texts(_ n: Node?) -> [String] {
                    guard let n else { return [] }
                    let own = n.type == "Text" ? [n.shown] : (n.type == "Button" ? ["[" + (n.text("label") ?? "") + "]"] : [])
                    return own + n.children.flatMap(texts)
                }
                func first(_ n: Node?, _ type: String) -> Node? {
                    guard let n else { return nil }
                    if n.type == type { return n }
                    return n.children.lazy.compactMap { first($0, type) }.first
                }
                print(texts(screen.tree).joined(separator: " | "))
                if let b = first(screen.tree, "Button") { screen.send(b, "onClick") }
                print(texts(screen.tree).joined(separator: " | "))
                if let e = screen.error { print("error: " + e) }
            }
            exit(0)
        }
    }

    var body: some Scene {
        WindowGroup {
            ScreenRoot()
        }
    }
}

/// A child's share of the room its Row or Column leaves (`grow`), and its
/// smallest and largest size (`minWidth`, `maxWidth`, ...).
struct GrowKey: LayoutValueKey { static let defaultValue: CGFloat = 0 }

/// The edges a child of a Stack is pinned to: top, left, right, bottom.
struct PinKey: LayoutValueKey { static let defaultValue: [CGFloat?] = [nil, nil, nil, nil] }

/// Row and Column laid out as on the web (flexbox): children `spacing`
/// apart along it, `justify` placing them along it ("start", "center",
/// "end", "between", "around", "evenly"), `align` across it ("start",
/// "center", "end", "stretch"), children with `grow` sharing the room left
/// over, and a Row with `wrap` breaking into lines.
struct Flex: Layout {
    var row: Bool
    var spacing: CGFloat
    var align: String
    var justify: String
    var wrap: Bool
    /// Take all the room along it that's offered (a Row; a Column with a
    /// height of its own), instead of only what its children need.
    var fill: Bool

    private func main(_ s: CGSize) -> CGFloat { row ? s.width : s.height }
    private func cross(_ s: CGSize) -> CGFloat { row ? s.height : s.width }
    private func size(main m: CGFloat?, cross c: CGFloat?) -> ProposedViewSize {
        row ? ProposedViewSize(width: m, height: c) : ProposedViewSize(width: c, height: m)
    }

    /// Each line of children: their indices and sizes along and across.
    private func lines(_ proposal: ProposedViewSize, _ subviews: Subviews) -> (lines: [[(Int, CGFloat, CGFloat)]], room: CGFloat?) {
        let room = row ? proposal.width : proposal.height
        // A Row measures its children at their own height, as tall as the tallest
        // (they stretch to it after); a Column offers its width, for text to wrap.
        let across = row ? nil : proposal.width
        let finite = room.flatMap { $0.isFinite ? $0 : nil }
        var out: [[(Int, CGFloat, CGFloat)]] = [[]]
        var used: CGFloat = 0
        for (i, v) in subviews.enumerated() {
            let s = v.sizeThatFits(size(main: nil, cross: across))
            let m = main(s)
            if wrap, let r = finite, !out[out.count - 1].isEmpty, used + spacing + m > r {
                out.append([])
                used = 0
            }
            used += (out[out.count - 1].isEmpty ? 0 : spacing) + m
            out[out.count - 1].append((i, m, cross(s)))
        }
        // Growing children share what's left on their line.
        if let r = finite {
            for l in out.indices {
                let total = out[l].reduce(CGFloat(0)) { $0 + subviews[$1.0][GrowKey.self] }
                if total <= 0 { continue }
                let sizes: CGFloat = out[l].reduce(CGFloat(0)) { $0 + $1.1 }
                let used: CGFloat = sizes + spacing * CGFloat(max(0, out[l].count - 1))
                let free = max(0, r - used)
                for k in out[l].indices {
                    let (i, m, _) = out[l][k]
                    let g = subviews[i][GrowKey.self]
                    if g <= 0 { continue }
                    let mm = m + free * g / total
                    let s = subviews[i].sizeThatFits(size(main: mm, cross: across))
                    out[l][k] = (i, mm, cross(s))
                }
            }
        }
        return (out, finite)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let (ls, room) = lines(proposal, subviews)
        // Plain loops: the same sums as map/reduce chains, which Swift's type
        // checker can take too long over on a slower machine.
        var widest: CGFloat = 0
        var c: CGFloat = 0
        for l in ls {
            var along: CGFloat = 0
            var thick: CGFloat = 0
            for item in l {
                along += item.1
                thick = max(thick, item.2)
            }
            along += spacing * CGFloat(max(0, l.count - 1))
            widest = max(widest, along)
            c += thick
        }
        c += spacing * CGFloat(max(0, ls.count - 1))
        let grows = subviews.contains { $0[GrowKey.self] > 0 }
        let m: CGFloat = (fill || grows || justify != "start") ? (room ?? widest) : widest
        // A Column that places its children across takes the width it's offered.
        if !row, align != "start", let across = proposal.width, across.isFinite {
            c = max(c, across)
        }
        return row ? CGSize(width: m, height: c) : CGSize(width: c, height: m)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let (ls, _) = lines(ProposedViewSize(width: bounds.width, height: bounds.height), subviews)
        let room = main(bounds.size)
        var at = row ? bounds.minY : bounds.minX
        let lineCross: (Int) -> CGFloat = { l in ls.count == 1 ? cross(bounds.size) : (ls[l].map { $0.2 }.max() ?? 0) }
        for (l, line) in ls.enumerated() {
            let lc = lineCross(l)
            let sizes: CGFloat = line.reduce(CGFloat(0)) { $0 + $1.1 }
            let used: CGFloat = sizes + spacing * CGFloat(max(0, line.count - 1))
            let free = max(0, room - used)
            let n = CGFloat(line.count)
            var start: CGFloat = 0, gap = spacing
            switch justify {
            case "center": start = free / 2
            case "end": start = free
            case "between": gap = spacing + (n > 1 ? free / (n - 1) : 0)
            case "around": gap = spacing + free / n; start = free / n / 2
            case "evenly": gap = spacing + free / (n + 1); start = free / (n + 1)
            default: break
            }
            var pos = (row ? bounds.minX : bounds.minY) + start
            for (i, m, c) in line {
                let cc = align == "stretch" ? lc : c
                let off: CGFloat = align == "center" ? (lc - cc) / 2 : align == "end" ? lc - cc : 0
                let p = row ? CGPoint(x: pos, y: at + off) : CGPoint(x: at + off, y: pos)
                subviews[i].place(at: p, anchor: .topLeading, proposal: size(main: m, cross: cc))
                pos += m + gap
            }
            at += lc + spacing
        }
    }
}

/// A Stack: its children on top of each other at its top left corner, as
/// big as the biggest; a child with `top`, `left`, `right` or `bottom` is
/// pinned that far from those edges instead (both left and right: it
/// stretches between them), and doesn't make the Stack bigger.
struct Pinned: Layout {
    /// Take the width offered (its parent stretches it), not only its children's.
    var fill = false

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        var w: CGFloat = 0, h: CGFloat = 0
        for v in subviews where v[PinKey.self].allSatisfy({ $0 == nil }) {
            let s = v.sizeThatFits(proposal)
            w = max(w, s.width)
            h = max(h, s.height)
        }
        if fill, let offered = proposal.width, offered.isFinite { w = max(w, offered) }
        return CGSize(width: w, height: h)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for v in subviews {
            let pin = v[PinKey.self]
            let (top, left, right, bottom) = (pin[0], pin[1], pin[2], pin[3])
            let w: CGFloat? = left != nil && right != nil ? bounds.width - left! - right! : nil
            let h: CGFloat? = top != nil && bottom != nil ? bounds.height - top! - bottom! : nil
            let s = v.sizeThatFits(ProposedViewSize(width: w ?? (pin.allSatisfy { $0 == nil } ? bounds.width : nil), height: h ?? (pin.allSatisfy { $0 == nil } ? bounds.height : nil)))
            let x = left.map { bounds.minX + $0 } ?? right.map { bounds.maxX - $0 - s.width } ?? bounds.minX
            let y = top.map { bounds.minY + $0 } ?? bottom.map { bounds.maxY - $0 - s.height } ?? bounds.minY
            v.place(at: CGPoint(x: x, y: y), anchor: .topLeading, proposal: ProposedViewSize(width: w ?? s.width, height: h ?? s.height))
        }
    }
}

/// A Button's variant the theme doesn't name still has its colour.
func variantColour(_ v: String) -> Color? {
    switch v {
    case "danger": return Color(red: 0.706, green: 0.137, blue: 0.094)
    case "success": return Color(red: 0.082, green: 0.502, blue: 0.239)
    case "warning": return Color(red: 0.706, green: 0.325, blue: 0.035)
    default: return nil
    }
}
