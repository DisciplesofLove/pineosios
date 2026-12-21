import AVFoundation
import Speech
import WebKit

/// Talking to Joy on iPhone, like Siri: Apple's speech recognizer hears you,
/// and Joy answers in Joanna's voice from JoyCreate on your PC
/// (POST /v1/audio/speech), or in the iPhone's best voice when the PC can't
/// be reached. Same commands and events as the Android app's Voice.kt, so
/// bridge.js drives both.
///
/// Commands (from bridge.js, `webkit.messageHandlers.voice`):
///   {"do":"listen"} {"do":"stop"} {"do":"speak","text":…} {"do":"hush"}
///   {"do":"set","speak":bool} {"do":"set","voice":id} {"do":"voices"} {"do":"state"}
///   {"do":"wake"} is ignored: iOS doesn't let apps listen for a wake word.
/// Events (to `pineVoice.event(json)`): ready, listening, partial, heard,
///   idle, error, speaking, spoken, voices.
final class Voice: NSObject {
    static let shared = Voice()
    weak var web: WKWebView?

    private let defaults = UserDefaults.standard
    private var speakReplies: Bool {
        get { defaults.object(forKey: "voice.speak") as? Bool ?? true }
        set { defaults.set(newValue, forKey: "voice.speak") }
    }
    /// "" = Joanna from the PC; otherwise an AVSpeechSynthesisVoice identifier.
    private var voiceId: String {
        get { defaults.string(forKey: "voice.id") ?? "" }
        set { defaults.set(newValue, forKey: "voice.id") }
    }

    private let recognizer = SFSpeechRecognizer()
    private let engine = AVAudioEngine()
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var heardSoFar = ""
    private var silence: Timer?
    private var listening = false

    private let synth = AVSpeechSynthesizer()
    private var player: AVAudioPlayer?
    private var said = 0                 // bumps on every speak/hush, so a late PC answer is dropped
    private var pcDownUntil = Date.distantPast

    static let sample = "Hi, I'm Joy. This is how I'll sound."

    override init() {
        super.init()
        synth.delegate = self
    }

    var available: Bool { recognizer?.isAvailable ?? false }

    func command(_ json: String) {
        guard let c = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [String: Any] else { return }
        switch c["do"] as? String ?? "" {
        case "listen": listen()
        case "stop": stopListening(cancel: false)
        case "speak": speak(c["text"] as? String ?? "")
        case "hush": hush()
        case "set":
            if let s = c["speak"] as? Bool { speakReplies = s; if !s { hush() } }
            if let v = c["voice"] as? String { voiceId = v; emit("ready"); speak(Voice.sample); return }
            emit("ready")
        case "state": emit("ready")
        case "voices": listVoices()
        default: break // "wake": no wake word on iPhone
        }
    }

    // MARK: Listening

    private func listen() {
        hush()
        askPermission { [weak self] ok in
            guard let self else { return }
            guard ok else {
                return self.emit("error", ["code": "mic", "message": "Joy can't hear you without the microphone and speech recognition. You can allow them in Settings > Joy."])
            }
            guard let recognizer = self.recognizer, recognizer.isAvailable else {
                return self.emit("error", ["code": "unavailable", "message": "Speech recognition isn't available right now. Check the internet, or type instead."])
            }
            do { try self.startEngine(recognizer) } catch {
                self.stopListening(cancel: true)
                self.emit("error", ["code": "speech", "message": "I couldn't start listening. Tap the mic and try again."])
            }
        }
    }

    private func askPermission(_ done: @escaping (Bool) -> Void) {
        SFSpeechRecognizer.requestAuthorization { status in
            guard status == .authorized else { return DispatchQueue.main.async { done(false) } }
            AVAudioSession.sharedInstance().requestRecordPermission { granted in
                DispatchQueue.main.async { done(granted) }
            }
        }
    }

    private func startEngine(_ recognizer: SFSpeechRecognizer) throws {
        stopListening(cancel: true, quiet: true)
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playAndRecord, mode: .measurement, options: [.defaultToSpeaker, .allowBluetooth, .duckOthers])
        try session.setActive(true, options: .notifyOthersOnDeactivation)

        let req = SFSpeechAudioBufferRecognitionRequest()
        req.shouldReportPartialResults = true
        req.addsPunctuation = true
        if recognizer.supportsOnDeviceRecognition { req.requiresOnDeviceRecognition = true }
        request = req
        heardSoFar = ""

        let input = engine.inputNode
        input.removeTap(onBus: 0)
        input.installTap(onBus: 0, bufferSize: 1024, format: input.outputFormat(forBus: 0)) { buf, _ in req.append(buf) }
        engine.prepare()
        try engine.start()
        listening = true
        emit("listening")
        waitForSilence(6) // give up if nothing is said at all

        task = recognizer.recognitionTask(with: req) { [weak self] result, error in
            DispatchQueue.main.async {
                guard let self, self.listening else { return }
                if let result {
                    self.heardSoFar = result.bestTranscription.formattedString
                    self.emit("partial", ["text": self.heardSoFar])
                    if result.isFinal { return self.finish() }
                    self.waitForSilence(1.4) // you stopped talking: send it
                } else if error != nil {
                    self.finish()
                }
            }
        }
    }

    private func waitForSilence(_ seconds: TimeInterval) {
        silence?.invalidate()
        silence = Timer.scheduledTimer(withTimeInterval: seconds, repeats: false) { [weak self] _ in self?.finish() }
    }

    private func finish() {
        guard listening else { return }
        let text = heardSoFar.trimmingCharacters(in: .whitespacesAndNewlines)
        stopListening(cancel: false, quiet: true)
        if text.isEmpty { emit("idle") } else { emit("heard", ["text": text]) }
    }

    private func stopListening(cancel: Bool, quiet: Bool = false) {
        let was = listening
        listening = false
        silence?.invalidate(); silence = nil
        if engine.isRunning { engine.stop() }
        engine.inputNode.removeTap(onBus: 0)
        request?.endAudio(); request = nil
        if cancel { task?.cancel() } else { task?.finish() }
        task = nil
        if was && !quiet { emit("idle") }
    }

    // MARK: Speaking

    private func speak(_ text: String) {
        let say = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !say.isEmpty, speakReplies else { return }
        if listening { stopListening(cancel: true, quiet: true) }
        stopPlayer()
        synth.stopSpeaking(at: .immediate)
        said += 1
        let turn = said
        playbackSession()
        emit("speaking")
        guard voiceId.isEmpty, Date() > pcDownUntil, let gw = gateway() else { return phoneSpeak(say) }
        let (base, key) = gw
        // Joy's own voice from the PC; the iPhone's voice if that fails.
        var req = URLRequest(url: URL(string: base + "/audio/speech")!, timeoutInterval: 20)
        req.httpMethod = "POST"
        req.setValue("Bearer \(key)", forHTTPHeaderField: "Authorization")
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let sent = (try? JSONSerialization.data(withJSONObject: ["model": "joy-voice", "input": say])) ?? Data()
        req.httpBody = sent
        let started = Date()
        URLSession.shared.dataTask(with: req) { [weak self] data, resp, _ in
            if let http = resp as? HTTPURLResponse, http.statusCode == 200,
               (http.value(forHTTPHeaderField: "Content-Type") ?? "").hasPrefix("audio"), let data, !data.isEmpty {
                Voice.receipt(sent: sent, audio: data, ms: Int(Date().timeIntervalSince(started) * 1000))
            }
            DispatchQueue.main.async {
                guard let self, turn == self.said else { return }
                let http = resp as? HTTPURLResponse
                let isAudio = (http?.value(forHTTPHeaderField: "Content-Type") ?? "").hasPrefix("audio")
                guard http?.statusCode == 200, isAudio, let data, !data.isEmpty,
                      let p = try? AVAudioPlayer(data: data) else {
                    self.pcDownUntil = Date().addingTimeInterval(60)
                    return self.phoneSpeak(say)
                }
                p.delegate = self
                self.player = p
                if !p.play() { self.stopPlayer(); self.phoneSpeak(say) }
            }
        }.resume()
    }

    /// A signed receipt for Joy's voice, like every other AI call (crates/pine-receipts).
    /// Off the main thread; never holds up or fails the speech.
    static func receipt(sent: Data, audio: Data, ms: Int) {
        DispatchQueue.global(qos: .utility).async {
            _ = PhoneSync.call("receipts", "record", [
                "provider": "JoyCreate", "model": "joy-voice", "kind": "speech",
                "prompt_sha256": OnDeviceAI.sha256Hex(sent), "output_sha256": OnDeviceAI.sha256Hex(audio), "ms": ms,
            ])
        }
    }

    private func playbackSession() {
        let session = AVAudioSession.sharedInstance()
        try? session.setCategory(.playback, mode: .spokenAudio, options: [.duckOthers])
        try? session.setActive(true)
    }

    private func phoneSpeak(_ say: String) {
        let u = AVSpeechUtterance(string: say)
        u.voice = chosenVoice()
        u.rate = AVSpeechUtteranceDefaultSpeechRate * 1.02
        synth.speak(u)
    }

    private func chosenVoice() -> AVSpeechSynthesisVoice? {
        if !voiceId.isEmpty, let v = AVSpeechSynthesisVoice(identifier: voiceId) { return v }
        return Voice.best()
    }

    /// The iPhone's most natural voice in your language: premium, then enhanced.
    static func best() -> AVSpeechSynthesisVoice? {
        let lang = AVSpeechSynthesisVoice.currentLanguageCode()
        let mine = AVSpeechSynthesisVoice.speechVoices().filter { $0.language == lang }
        return mine.max { rank($0) < rank($1) } ?? AVSpeechSynthesisVoice(language: lang)
    }

    private static func rank(_ v: AVSpeechSynthesisVoice) -> Int {
        var r = 0
        if #available(iOS 16.0, *), v.quality == .premium { r = 3 }
        else if v.quality == .enhanced { r = 2 }
        if v.voiceTraits.contains(.isNoveltyVoice) { r -= 5 }
        if v.name.contains("Samantha") || v.name.contains("Ava") || v.name.contains("Zoe") { r += 1 }
        return r
    }

    private func hush() {
        said += 1
        stopPlayer()
        if synth.isSpeaking { synth.stopSpeaking(at: .immediate) }
    }

    private func stopPlayer() { player?.stop(); player = nil }

    private func spoken() {
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        emit("spoken")
    }

    private func listVoices() {
        let lang = String(AVSpeechSynthesisVoice.currentLanguageCode().prefix(2))
        var list: [[String: String]] = [["id": "", "label": "Joanna (from your PC, like CRM calls)"]]
        let voices = AVSpeechSynthesisVoice.speechVoices()
            .filter { $0.language.hasPrefix(lang) && !$0.voiceTraits.contains(.isNoveltyVoice) }
            .sorted { (Voice.rank($0), $0.name) > (Voice.rank($1), $1.name) }
        for v in voices {
            let q: String
            if #available(iOS 16.0, *), v.quality == .premium { q = "premium" }
            else { q = v.quality == .enhanced ? "enhanced" : "standard" }
            list.append(["id": v.identifier, "label": "iPhone \(v.name) · \(v.language) · \(q)"])
        }
        emit("voices", ["voices": list, "current": voiceId])
    }

    /// JoyCreate's address (".../v1") and key from Settings > Joy · World AI.
    private func gateway() -> (String, String)? {
        guard let data = try? Data(contentsOf: Pine.runtimeDir.appendingPathComponent("joy.json")),
              let cfg = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] else { return nil }
        var url = (cfg["url"] as? String ?? "").trimmingCharacters(in: .whitespaces)
        while url.hasSuffix("/") { url.removeLast() }
        let key = (cfg["key"] as? String ?? "").trimmingCharacters(in: .whitespaces)
        if url.isEmpty || key.isEmpty { return nil }
        if !url.contains("://") {
            let hasPort = url.range(of: #":\d+"#, options: .regularExpression) != nil
            url = "http://" + (hasPort ? url : url + ":33110")
        }
        if !url.hasSuffix("/v1") { url += "/v1" }
        return (url, key)
    }

    // MARK: Events to the page

    func emit(_ type: String, _ extra: [String: Any] = [:]) {
        var o: [String: Any] = ["type": type, "speak": speakReplies, "wake": false, "available": available,
                                "mode": listening ? "listen" : ""]
        for (k, v) in extra { o[k] = v }
        guard let json = try? JSONSerialization.data(withJSONObject: o),
              let s = String(data: json, encoding: .utf8),
              let quoted = try? JSONEncoder().encode(s), let q = String(data: quoted, encoding: .utf8) else { return }
        DispatchQueue.main.async { [weak self] in
            self?.web?.evaluateJavaScript("window.pineVoice && pineVoice.event(\(q))")
        }
    }

    /// The app left the screen: stop listening and talking.
    func pause() { stopListening(cancel: true, quiet: true); hush() }
}

extension Voice: AVSpeechSynthesizerDelegate {
    func speechSynthesizer(_ s: AVSpeechSynthesizer, didFinish u: AVSpeechUtterance) { DispatchQueue.main.async { self.spoken() } }
    func speechSynthesizer(_ s: AVSpeechSynthesizer, didCancel u: AVSpeechUtterance) { DispatchQueue.main.async { self.spoken() } }
}

extension Voice: AVAudioPlayerDelegate {
    func audioPlayerDidFinishPlaying(_ p: AVAudioPlayer, successfully ok: Bool) {
        DispatchQueue.main.async { if p === self.player { self.stopPlayer(); self.spoken() } }
    }
}
