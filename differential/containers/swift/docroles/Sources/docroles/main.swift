import Foundation
import Markdown
@testable import SwiftDocC

// Reads doc comments as lines of JSON `{"id": N, "lines": [...]}`.
// `lines` are the lines that the Swift compiler gives a symbol graph: the text after the comment marker.
// For each comment it prints `{"id": N, "rows": [{"i", "role", "start", "why"}]}`.
// `i` is the 1-based line of the comment.
// `start` is the 1-based column where the prose starts in the text of that line, counted in Unicode scalars.
// `why` names the rule that gave the role, so that a harness can excuse a rule.
// The steps are those of `DocumentationNode`: `linesWithoutLeadingWhitespace`, `Document(parsing:options:)` and
// `DocumentationMarkup`, which runs `TaggedListItemExtractor` over the discussion.

struct Input: Decodable {
    let id: Int
    let lines: [String]
}

struct Row: Encodable {
    let i: Int
    let role: String
    let start: Int?
    let why: String
}

struct Output: Encodable {
    let id: Int
    let rows: [Row]
}

let options: ParseOptions = [.parseBlockDirectives, .parseSymbolLinks, .parseMinimalDoxygen]

/// The words that start an outline tag.
/// The list of the item holds the tags.
/// `DocC` drops the text of the item itself.
let outlineWords: Set<String> = [
    "parameters", "dictionarykeys", "possiblevalues", "httpresponses", "httpparameters", "httpbodyparameters",
]

final class Reader {
    let original: [String]
    let stripped: [Substring]
    let bytes: [[UInt8]]
    let removed: [Int]
    var roles: [Int: (role: String, start: Int?, why: String)] = [:]
    var warnings: [String] = []

    init(lines: [String]) {
        original = lines
        stripped = lines.linesWithoutLeadingWhitespace()
        bytes = stripped.map { Array($0.utf8) }
        removed = zip(lines, stripped).map { line, sub in
            line.unicodeScalars.distance(from: line.unicodeScalars.startIndex, to: sub.startIndex)
        }
    }

    /// Returns the 1-based column in the original text of line `line`.
    /// `byte` is the 1-based byte column in the stripped line.
    func column(_ line: Int, _ byte: Int) -> Int {
        let head = bytes[line - 1].prefix(max(byte - 1, 0))
        return removed[line - 1] + String(decoding: head, as: UTF8.self).unicodeScalars.count + 1
    }

    /// Sets the role of a line unless an earlier rule set it.
    func set(_ line: Int, _ role: String, _ start: Int? = nil, _ why: String) {
        guard line >= 1, line <= bytes.count, roles[line] == nil else { return }
        roles[line] = (role, start, why)
    }

    func isBlank(_ line: Int) -> Bool {
        bytes[line - 1].allSatisfy { $0 == 0x20 || $0 == 0x09 }
    }

    func span(_ node: any Markup) -> ClosedRange<Int>? {
        guard let range = node.range else { return nil }
        var last = range.upperBound.line
        if range.upperBound.column == 1 && last > range.lowerBound.line { last -= 1 }
        return range.lowerBound.line...max(last, range.lowerBound.line)
    }

    func walk(_ node: any Markup, _ visit: (any Markup) -> Void) {
        visit(node)
        for child in node.children { walk(child, visit) }
    }

    func key(_ node: any Markup) -> String? {
        guard let r = node.range else { return nil }
        return "\(r.lowerBound.line):\(r.lowerBound.column)-\(r.upperBound.line):\(r.upperBound.column)"
    }

    /// Returns the column where the text of a line starts after the `>` markers of its block quotes.
    /// `BlockDirectiveParser` takes blanks off a line, and the columns of swift-markdown lose them.
    /// So the line itself gives the column.
    func afterMarkers(_ line: Int) -> Int {
        let source = bytes[line - 1]
        var at = 0
        while at < source.count {
            if source[at] == 0x20 || source[at] == 0x09 {
                at += 1
            } else if source[at] == 0x3E {
                at += 1
                if at < source.count, source[at] == 0x20 { at += 1 }
            } else {
                break
            }
        }
        return column(line, at + 1)
    }

    /// Returns the byte column after the head `Name:` of a list item or quote whose first text is `text`, with the
    /// blanks that follow.
    /// `whitespace` tells that tabs end the head too, as `parseAsideTag` cuts them.
    func headEnd(_ text: Text, whitespace: Bool) -> Int? {
        guard let range = text.range else { return nil }
        let line = range.lowerBound.line
        let source = bytes[line - 1]
        var at = range.lowerBound.column - 1
        while at < source.count, source[at] != 0x3A { at += 1 }
        guard at < source.count else { return nil }
        at += 1
        while at < source.count, source[at] == 0x20 || (whitespace && source[at] == 0x09) { at += 1 }
        return at + 1
    }

    /// Returns what `splitNameAndContent` of `ListItemExtractor.swift` reads: the first text of the first paragraph,
    /// and the tag name before its first colon.
    func tag(of item: ListItem) -> (name: String, text: Text)? {
        guard item.childCount > 0, let paragraph = item.child(at: 0) as? Paragraph,
            let text = paragraph.child(at: 0) as? Text,
            let colon = text.string.firstIndex(of: ":")
        else { return nil }
        let string = text.string
        let from = string[...colon].firstIndex(where: { $0 != " " }) ?? string.startIndex
        let name = string[from..<colon]
        return name.isEmpty ? nil : (String(name), text)
    }

    /// Gives the first line of a tag: the head is markup, and the text after it is prose.
    /// `expected` is the text that `DocC` keeps after the head, and it checks the column of the head.
    func head(_ text: Text, whitespace: Bool, expected: String? = nil) {
        guard let range = text.range, let end = headEnd(text, whitespace: whitespace) else { return }
        let line = range.lowerBound.line
        if let expected, range.upperBound.line == line {
            let tail = String(decoding: bytes[line - 1][(end - 1)..<max(end - 1, range.upperBound.column - 1)], as: UTF8.self)
            // An escape or an entity makes the source longer than the text that `DocC` reads.
            // The parser turns quotes, dashes and dots into typographic characters.
            var plain = expected
            for (smart, ascii) in [("\u{2019}", "'"), ("\u{2018}", "'"), ("\u{201C}", "\""), ("\u{201D}", "\""), ("\u{2013}", "--"), ("\u{2014}", "---"), ("\u{2026}", "...")] {
                plain = plain.replacingOccurrences(of: smart, with: ascii)
            }
            if tail != plain && !tail.contains("\\") && !tail.contains("&") {
                warnings.append("head of line \(line) leaves \"\(tail)\", and DocC keeps \"\(expected)\"")
            }
        }
        let rest = bytes[line - 1].dropFirst(end - 1)
        if rest.allSatisfy({ $0 == 0x20 || $0 == 0x09 }) {
            set(line, "markup", nil, "head")
        } else {
            set(line, "prose", column(line, end), "head")
        }
    }

    func dropAll(_ node: any Markup) {
        guard let lines = span(node) else { return }
        for line in lines where !isBlank(line) { set(line, "markup", nil, "dropped") }
    }

    func read() -> [Row] {
        let joined = stripped.joined(separator: "\n")
        let document = Document(parsing: joined, options: options)
        if ProcessInfo.processInfo.environment["DOCROLES_DUMP"] != nil {
            FileHandle.standardError.write(Data((document.debugDescription(options: .printSourceLocations) + "\n").utf8))
        }
        let markup = DocumentationMarkup(markup: document)

        // The items that stay in the model are the ones that the extractor did not take out.
        var present = Set<String>()
        var roots: [any Markup] = []
        roots += markup.discussionSection?.content ?? []
        roots += markup.topicsSection?.content ?? []
        roots += markup.seeAlsoSection?.content ?? []
        if let abstract = markup.abstractSection?.paragraph { roots.append(abstract) }
        if let title = markup.titleHeading { roots.append(title) }
        for root in roots {
            walk(root) { node in
                if node is ListItem, let key = key(node) { present.insert(key) }
            }
        }

        // The `>` markers lead the text of a line in a block quote, and only there the prose starts late.
        var quoted: [Int: Int] = [:]
        walk(document) { node in
            if node is BlockQuote, let lines = span(node) {
                // Four columns of blanks make a line text that continues a paragraph, even when it starts with `>`.
                for line in lines {
                    let source = bytes[line - 1]
                    let blanks = source.prefix(while: { $0 == 0x20 || $0 == 0x09 })
                    let columns = blanks.reduce(0) { $1 == 0x09 ? ($0 + 4) & ~3 : $0 + 1 }
                    if columns < 4, source.dropFirst(blanks.count).first == 0x3E { quoted[line] = afterMarkers(line) }
                }
            }
        }
        var plain = ""
        walk(document) { node in
            if let text = node as? Text { plain += text.string + "\n" }
        }

        // Code and HTML blocks.
        walk(document) { node in
            if node is CodeBlock, let lines = span(node) {
                for line in lines where !isBlank(line) { set(line, "code", nil, "code") }
            } else if node is HTMLBlock, let lines = span(node) {
                for line in lines where !isBlank(line) { set(line, "markup", nil, "html") }
            }
        }

        // The syntax of block directives: the lines that none of their children holds.
        walk(document) { node in
            guard node is BlockDirective, let lines = span(node) else { return }
            var inside = Set<Int>()
            for child in node.children {
                if let own = span(child) { inside.formUnion(own) }
            }
            for line in lines where !inside.contains(line) && !isBlank(line) { set(line, "markup", nil, "directive") }
        }

        // A Doxygen command has a head of syntax, and its children hold the text.
        walk(document) { node in
            guard node is DoxygenParameter || node is DoxygenReturns || node is DoxygenNote
                || node is DoxygenDiscussion || node is DoxygenAbstract,
                let range = node.range
            else { return }
            let first = range.lowerBound.line
            if let child = node.children.first(where: { $0.range != nil }), let childRange = child.range,
                childRange.lowerBound.line == first
            {
                set(first, "prose", column(first, childRange.lowerBound.column), "head")
            } else {
                set(first, "markup", nil, "head")
            }
        }

        // The top-level list items that the extractor took out.
        for child in document.children {
            guard let list = child as? UnorderedList else { continue }
            for item in list.listItems where key(item).map({ !present.contains($0) }) ?? false {
                take(item)
            }
        }

        // Block quotes are asides.
        walk(document) { node in
            guard let quote = node as? BlockQuote, let paragraph = quote.child(at: 0) as? Paragraph,
                let text = paragraph.child(at: 0) as? Text, text.string.contains(":"),
                Aside(quote).content.first.map({ ($0 as? Paragraph)?.child(at: 0).map { ($0 as? Text)?.string != text.string } ?? true })
                    ?? true
            else { return }
            let kept = ((Aside(quote).content.first as? Paragraph)?.child(at: 0) as? Text)?.string
            head(text, whitespace: true, expected: kept)
        }

        var rows: [Row] = []
        for line in 1...max(bytes.count, 1) where line <= bytes.count && !isBlank(line) {
            if let known = roles[line] {
                rows.append(Row(i: line, role: known.role, start: known.start, why: known.why))
            } else if let label = definition(line), !plain.contains("[\(label)]:") {
                rows.append(Row(i: line, role: "markup", start: nil, why: "reference"))
            } else {
                rows.append(Row(i: line, role: "prose", start: quoted[line], why: "text"))
            }
        }
        return rows
    }

    /// Returns the label of a link definition that opens a line, after the markers of quotes and lists.
    /// cmark takes the definitions out of the tree, and swift-markdown numbers the lines around them wrongly.
    /// So a definition is a line of this shape whose text no `Text` node holds.
    func definition(_ line: Int) -> String? {
        let text = String(decoding: bytes[line - 1], as: UTF8.self)
        let range = NSRange(text.startIndex..., in: text)
        guard let match = Self.definitionPattern.firstMatch(in: text, range: range),
            let label = Range(match.range(at: 1), in: text)
        else { return nil }
        return String(text[label])
    }

    static let definitionPattern = try! NSRegularExpression(pattern: #"^[ \t>]*(?:(?:[-*+]|\d+[.)])[ \t]+)*\[([^\]\n]+)\]:"#)

    /// Reads a list item that `TaggedListItemExtractor` took out of the document.
    func take(_ item: ListItem) {
        guard let (name, text) = tag(of: item), let lines = span(item) else {
            dropAll(item)
            return
        }
        let lower = name.lowercased()
        let first = String(lower.prefix(while: { !$0.isWhitespace }))
        if Aside.Kind.allCases.contains(where: { $0.rawValue.lowercased() == lower }) {
            head(text, whitespace: true)
            return
        }
        var extractor = TaggedListItemExtractor()
        _ = extractor.visit(Document([UnorderedList([item])]))
        if !extractor.otherTags.isEmpty {
            dropAll(item)
            return
        }
        if let parameter = extractor.parameters.first, first == "parameter" || first == "parameters" {
            let outline = !parameter.isStandalone
            if outline != outlineWords.contains(first) { warnings.append("outline mismatch at \(lines.lowerBound)") }
        }
        guard outlineWords.contains(first) else {
            let contents = extractor.returns.first?.contents
                ?? extractor.parameters.first.flatMap { $0.isStandalone ? $0.contents : nil }
            let kept = ((contents?.first as? Paragraph)?.child(at: 0) as? Text)?.string
            head(text, whitespace: false, expected: kept)
            return
        }
        // `extractInnerTagOutline` reads the items of the lists in the item, and drops the rest.
        var keep = Set<Int>()
        for child in item.children {
            guard let inner = child as? UnorderedList else { continue }
            for sub in inner.listItems {
                guard let (_, innerText) = tag(of: sub), let own = span(sub) else { continue }
                head(innerText, whitespace: false)
                keep.formUnion(own)
            }
        }
        // `DocC` drops the text after the colon of the outline itself, and a head alone is only syntax.
        if let end = headEnd(text, whitespace: false), let line = text.range?.lowerBound.line {
            let blank = bytes[line - 1].dropFirst(end - 1).allSatisfy { $0 == 0x20 || $0 == 0x09 }
            set(line, "markup", nil, blank ? "head" : "dropped")
        }
        for line in lines where !keep.contains(line) && !isBlank(line) { set(line, "markup", nil, "dropped") }
    }
}

let decoder = JSONDecoder()
let encoder = JSONEncoder()
while let line = readLine(strippingNewline: true) {
    guard !line.isEmpty, let input = try? decoder.decode(Input.self, from: Data(line.utf8)) else { continue }
    let reader = Reader(lines: input.lines)
    let rows = reader.read()
    for warning in reader.warnings { FileHandle.standardError.write(Data("\(input.id): \(warning)\n".utf8)) }
    let data = try encoder.encode(Output(id: input.id, rows: rows))
    print(String(decoding: data, as: UTF8.self))
}
