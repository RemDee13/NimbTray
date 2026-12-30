// Translates with the languages of the system and reads the result aloud.
//
// The system offers this only to Swift. This is a program of its own, because macOS lets a signed
// program load only the libraries of the same developer, and because it gives all its memory back
// when it ends. It runs while the search window needs it, see src/macos.rs: every line that comes
// in is a wish, and every line that goes out is the answer to it, in the same order. It ends with
// its input.

import AVFAudio
import Foundation
import NaturalLanguage
import Translation
import os

private struct Wish: Decodable {
    enum What: String, Decodable { case translate, can, ready, detect, speaks, say }
    let what: What
    var text = ""
    var from = ""
    var to = ""
    var likely: [String] = []
    var others: [String] = []
    var volume: Float = 1
}

private struct Answer: Encodable {
    enum State: String, Encodable {
        case done
        /// The system does not know a language, or it is not on this computer.
        case unknown
        case failed
    }
    let state: State
    var text = ""
}

/// The first translation wakes up the system and takes some seconds.
private let longest = 20.0
/// More pairs than this are not in use at the same time.
private let mostSessions = 4

/// Keeps an answer until the thread that waits for it has seen it.
private final class Box<Value: Sendable>: Sendable {
    private let value = OSAllocatedUnfairLock<Value?>(initialState: nil)
    func put(_ new: Value) { value.withLock { $0 = new } }
    func get() -> Value? { value.withLock { $0 } }
}

private func wait<Value: Sendable>(_ work: @escaping @Sendable () async -> Value) -> Value? {
    let box = Box<Value>()
    let done = DispatchSemaphore(value: 0)
    let task = Task.detached(priority: .userInitiated) {
        box.put(await work())
        done.signal()
    }
    if done.wait(timeout: .now() + longest) == .timedOut {
        task.cancel()
    }
    return box.get()
}

@available(macOS 26, *)
private func isInstalled(_ from: String, _ to: String) async -> Bool {
    let (from, to) = (Locale.Language(identifier: from), Locale.Language(identifier: to))
    return await LanguageAvailability().status(from: from, to: to) == .installed
}

@available(macOS 26, *)
private actor Translator {
    static let shared = Translator()
    /// The latest pair is the last one.
    private var sessions: [(pair: String, session: TranslationSession)] = []

    func translate(_ text: String, from: String, to: String) async -> Answer {
        let pair = "\(from)>\(to)"
        // It is out of the list as long as it works, so nobody else has it.
        nonisolated(unsafe) let session: TranslationSession
        if let known = sessions.firstIndex(where: { $0.pair == pair }) {
            session = sessions.remove(at: known).session
        } else {
            guard await isInstalled(from, to) else { return Answer(state: .unknown) }
            let source = Locale.Language(identifier: from)
            session = TranslationSession(installedSource: source, target: .init(identifier: to))
        }
        do {
            let answer = try await session.translate(text).targetText
            sessions.append((pair, session))
            if sessions.count > mostSessions { sessions.removeFirst() }
            return Answer(state: .done, text: answer)
        } catch {
            return Answer(state: .failed)
        }
    }
}

/// The language of a text, or an empty one. Only those in the lists are meant. A single word can
/// belong to several, so the first two of the likely ones are the most likely, and the others,
/// which the system cannot translate, need a longer text.
///
/// The recognizer takes hints too, but with many of them it gave another answer in one of five
/// starts. So it only says what it thinks of the letters, and the rest is counted here.
private func detect(_ text: String, likely: [String], others: [String]) -> String {
    let recognizer = NLLanguageRecognizer()
    let all = likely + others
    recognizer.languageConstraints = all.map { NLLanguage($0) }
    recognizer.processString(text)
    let guesses = recognizer.languageHypotheses(withMaximum: all.count)
    var best = (language: "", weight: 0.0)
    for (place, language) in all.enumerated() {
        let hint = place == 0 ? 0.5 : place == 1 ? 0.3 : place < likely.count ? 0.05 : 0.001
        let weight = hint * (guesses[NLLanguage(language)] ?? 0)
        if weight > best.weight { best = (language, weight) }
    }
    return best.language
}

private final class Speaker {
    private let voice = AVSpeechSynthesizer()
    private var last = ""

    /// Reads a text, or stops if it is reading this one. False if there is nothing to hear now.
    func toggle(_ text: String, language: String, volume: Float) -> Bool {
        if voice.isSpeaking {
            voice.stopSpeaking(at: .immediate)
            if text == last { return false }
        }
        last = text
        guard let own = AVSpeechSynthesisVoice(language: language) else { return false }
        let utterance = AVSpeechUtterance(string: text)
        utterance.voice = own
        utterance.volume = volume
        voice.speak(utterance)
        return true
    }
}

private func answer(_ wish: Wish, _ speaker: inout Speaker?) -> Answer {
    let (text, from, to, languages) = (wish.text, wish.from, wish.to, wish.likely)
    switch wish.what {
    case .translate:
        guard #available(macOS 26, *) else { return Answer(state: .unknown) }
        let answer = wait { await Translator.shared.translate(text, from: from, to: to) }
        return answer ?? Answer(state: .failed)
    case .can:
        guard #available(macOS 26, *) else { return Answer(state: .unknown) }
        let can = wait { await isInstalled(from, to) } ?? false
        return Answer(state: can ? .done : .unknown)
    case .ready:
        guard #available(macOS 26, *) else { return Answer(state: .done) }
        let ready = wait {
            var ready: [String] = []
            for language in languages where await isInstalled(language, "en") {
                ready.append(language)
            }
            return ready
        }
        return Answer(state: .done, text: (ready ?? []).joined(separator: " "))
    case .detect:
        let language = detect(wish.text, likely: wish.likely, others: wish.others)
        return Answer(state: language.isEmpty ? .unknown : .done, text: language)
    case .speaks:
        let has = AVSpeechSynthesisVoice(language: wish.to) != nil
        return Answer(state: has ? .done : .unknown)
    case .say:
        let own = speaker ?? Speaker()
        speaker = own
        let says = own.toggle(wish.text, language: wish.to, volume: wish.volume)
        return Answer(state: says ? .done : .unknown)
    }
}

extension Wish {
    private enum Key: String, CodingKey { case what, text, from, to, likely, others, volume }

    init(from decoder: any Decoder) throws {
        let all = try decoder.container(keyedBy: Key.self)
        what = try all.decode(What.self, forKey: .what)
        text = try all.decodeIfPresent(String.self, forKey: .text) ?? ""
        from = try all.decodeIfPresent(String.self, forKey: .from) ?? ""
        to = try all.decodeIfPresent(String.self, forKey: .to) ?? ""
        likely = try all.decodeIfPresent([String].self, forKey: .likely) ?? []
        others = try all.decodeIfPresent([String].self, forKey: .others) ?? []
        volume = try all.decodeIfPresent(Float.self, forKey: .volume) ?? 1
    }
}

private func serve() {
    var speaker: Speaker?
    while let line = readLine() {
        autoreleasepool {
            let wish = try? JSONDecoder().decode(Wish.self, from: Data(line.utf8))
            let reply = wish.map { answer($0, &speaker) } ?? Answer(state: .failed)
            var data = (try? JSONEncoder().encode(reply)) ?? Data()
            data.append(0x0a)
            FileHandle.standardOutput.write(data)
        }
    }
    exit(0)
}

@main
struct Helper {
    static func main() {
        Thread.detachNewThread { serve() }
        // The system answers here.
        RunLoop.main.run()
        dispatchMain()
    }
}
