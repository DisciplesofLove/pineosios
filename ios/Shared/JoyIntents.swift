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

/// "Ask Joy …": Joy answers right there in Siri, out loud, without opening
/// the app. Things that need your tap (a Yes / Not now) wait in Joy.
struct AskJoyIntent: AppIntent {
    static var title: LocalizedStringResource = "Ask Joy"
    static var description = IntentDescription("Asks Joy something, like “what's on my calendar tomorrow” or “on my PC, move my 3 o’clock to 4”. Joy still asks before it sends anything.")
    static var openAppWhenRun = false

    @Parameter(title: "Question", requestValueDialog: "What would you like to ask?")
    var question: String

    static var parameterSummary: some ParameterSummary { Summary("Ask Joy \(\.$question)") }

    func perform() async throws -> some IntentResult & ProvidesDialog {
        guard let answer = JoyShared.answer else {
            // Not in the app (a widget process): hand it over for when Joy opens.
            JoyShared.request(.ask(question))
            return .result(dialog: "Open Joy and I'll answer.")
        }
        let (said, open) = await answer(question)
        if open {
            let line = said.isEmpty ? "I need you for that one." : said
            return .result(dialog: IntentDialog(stringLiteral: line + " Open Joy to finish."))
        }
        return .result(dialog: IntentDialog(stringLiteral: said.isEmpty ? "Done." : said))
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
