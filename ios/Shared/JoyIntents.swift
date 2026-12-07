import AppIntents

/// "Talk to Joy": opens Joy already listening. For Siri, the Action button,
/// Control Center, the lock screen and Shortcuts.
struct TalkToJoyIntent: AppIntent {
    static var title: LocalizedStringResource = "Talk to Joy"
    static var description = IntentDescription("Opens Joy, listening for what you want.")
    static var openAppWhenRun = true

    @MainActor
    func perform() async throws -> some IntentResult {
        JoyShared.request(.talk)
        return .result()
    }
}

/// "Ask Joy …": opens Joy and asks it. Joy answers out loud.
struct AskJoyIntent: AppIntent {
    static var title: LocalizedStringResource = "Ask Joy"
    static var description = IntentDescription("Asks Joy something, like “move my 3 o’clock to 4”. Joy still asks before it sends anything.")
    static var openAppWhenRun = true

    @Parameter(title: "Question", requestValueDialog: "What should I ask Joy?")
    var question: String

    static var parameterSummary: some ParameterSummary { Summary("Ask Joy \(\.$question)") }

    @MainActor
    func perform() async throws -> some IntentResult {
        JoyShared.request(.ask(question))
        return .result()
    }
}

/// Joy's morning show: your day, walked through by your character.
struct MorningShowIntent: AppIntent {
    static var title: LocalizedStringResource = "Joy Morning Show"
    static var description = IntentDescription("Your character walks you through today: weather, calendar and what's waiting.")
    static var openAppWhenRun = true

    @MainActor
    func perform() async throws -> some IntentResult {
        JoyShared.request(.morning)
        return .result()
    }
}

/// A focus bubble in Joy Space: news waits until it's over.
struct JoyFocusIntent: AppIntent {
    static var title: LocalizedStringResource = "Joy Focus Bubble"
    static var description = IntentDescription("Starts a calm focus bubble in Joy Space. News waits until it's over.")
    static var openAppWhenRun = true

    @Parameter(title: "Minutes", default: 25, inclusiveRange: (1, 240))
    var minutes: Int

    static var parameterSummary: some ParameterSummary { Summary("Focus for \(\.$minutes) minutes") }

    @MainActor
    func perform() async throws -> some IntentResult {
        JoyShared.request(.focus(minutes))
        return .result()
    }
}
