import Foundation
import Markdown

// Reads Markdown from stdin and prints the tree with source locations.
let data = FileHandle.standardInput.readDataToEndOfFile()
let text = String(decoding: data, as: UTF8.self)
let document = Document(parsing: text)
print(document.debugDescription(options: .printSourceLocations))
