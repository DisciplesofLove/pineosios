import CryptoKit
import Foundation
#if canImport(FoundationModels)
import FoundationModels
#endif

/// Joy without the PC: when JoyCreate can't be reached, questions go to
/// the iPhone's own language model (Apple Intelligence, iOS 26+ on phones
/// that have it). Nothing leaves the phone. The Rust core asks through the
/// platform call `ai.ask {prompt, history}` and falls back to its plain
/// "that needs your PC" answer when this refuses.
enum OnDeviceAI {
    private final class Box: @unchecked Sendable { var result: Result<String, Error>? }

    static let instructions = """
    You are Joy, a warm, brief assistant on the owner's iPhone. Their PC can't be reached right now, \
    so you answer from what you know, in one to four short sentences and plain words. \
    You can't send messages, open apps, browse the web or see their files in this mode; \
    if they ask for that, say it needs their PC or the phone's own buttons. Never invent facts about the owner.
    """

    static func sha256Hex(_ d: Data) -> String {
        SHA256.hash(data: d).map { String(format: "%02x", $0) }.joined()
    }

    static func ask(_ prompt: String, history: [[String: Any]]) throws -> Any {
        let prompt = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !prompt.isEmpty else { throw IOSPlatform.Refusal(message: "Nothing to answer.") }
        #if canImport(FoundationModels)
        if #available(iOS 26.0, *) {
            guard case .available = SystemLanguageModel.default.availability else {
                throw IOSPlatform.Refusal(message: "This iPhone's own AI isn't ready (Apple Intelligence is off or not on this model).")
            }
            // A little of the talk so far, so "and tomorrow?" makes sense.
            let before = history.suffix(6).compactMap { h -> String? in
                guard let t = h["text"] as? String, !t.isEmpty else { return nil }
                return ((h["who"] as? String) == "joy" ? "Joy: " : "Owner: ") + String(t.prefix(400))
            }.joined(separator: "\n")
            let full = before.isEmpty ? prompt : "Earlier:\n\(before)\n\nOwner now: \(prompt)"
            let box = Box()
            let done = DispatchSemaphore(value: 0)
            Task.detached {
                do {
                    let session = LanguageModelSession(instructions: instructions)
                    let answer = try await session.respond(to: full)
                    box.result = .success(answer.content)
                } catch { box.result = .failure(error) }
                done.signal()
            }
            guard done.wait(timeout: .now() + 40) == .success, let r = box.result else {
                throw IOSPlatform.Refusal(message: "The iPhone's own AI took too long.")
            }
            let text = try r.get().trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else { throw IOSPlatform.Refusal(message: "The iPhone's own AI had no answer.") }
            // For Joy's receipt (crates/pine-receipts): which model ran and a fingerprint of the exact prompt.
            return ["text": text, "provider": "AppleIntelligence", "model": "apple-on-device",
                    "prompt_sha256": sha256Hex(Data((instructions + "\n\n" + full).utf8))]
        }
        #endif
        throw IOSPlatform.Refusal(message: "This iPhone doesn't have its own AI (needs iOS 26 with Apple Intelligence).")
    }
}
