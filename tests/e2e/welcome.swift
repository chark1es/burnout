import Foundation
import Vision

// Read the entire screenshot, including both safe areas. Status-bar pixels,
// the launcher and the native splash cannot satisfy this check.
let request = VNRecognizeTextRequest()
request.recognitionLevel = .accurate
request.recognitionLanguages = ["en-US"]
let image = URL(fileURLWithPath: CommandLine.arguments[1])
try VNImageRequestHandler(url: image, options: [:]).perform([request])
let text = (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }
    .joined(separator: " ").lowercased()
print(text)
if !text.contains("one set") || !["get started", "create account", "sign in"].contains(where: { text.contains($0) }) {
    exit(1)
}
