import Foundation
import os

/// One sentence for the screen, with the whole error in the log.
///
/// The core writes in plain words, so the sentence is the part before the first colon. Anything
/// unexpected becomes a sentence about the server rather than a code on screen.
func plainProblem(_ error: Error) -> String {
    let raw = String(describing: error)
    Logger(subsystem: "dev.pages.kokofeed", category: "problem")
        .warning("problem: \(raw, privacy: .public)")
    var text = raw
    for marker in ["reason=", "reason: "] {
        if let range = text.range(of: marker) {
            text = String(text[range.upperBound...])
            break
        }
    }
    // A description like `Failed(reason: "...")` leaves the wrapper behind.
    text = text.trimmingCharacters(in: CharacterSet(charactersIn: " \t\n\"()"))
    text = text.trimmingCharacters(in: .whitespacesAndNewlines)
    if text.isEmpty {
        return "Something went wrong. The log has the detail."
    }
    let head = text.components(separatedBy: ": ")[0]
    let sentence: String
    if head.hasPrefix("could not reach the server") {
        sentence = "Could not reach that server. Check the address, or try again in a moment."
    } else if head.hasPrefix("that server address is not allowed") {
        sentence = "That address points at a private network, so the app will not connect to it."
    } else if head.hasPrefix("that address is not a valid web address") {
        sentence = "That does not look like a web address."
    } else if head.hasPrefix("the server took too long") {
        sentence = "That server took too long to answer. Try again."
    } else if head.hasPrefix("the server redirected") {
        sentence = "That server redirected somewhere this app will not follow."
    } else if head.isEmpty {
        sentence = "Something went wrong. The log has the detail."
    } else {
        sentence = head.prefix(1).uppercased() + String(head.dropFirst())
    }
    return sentence
}
