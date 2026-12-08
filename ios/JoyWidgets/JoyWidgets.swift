import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

// Joy outside the app: home screen and lock screen widgets, the ATOM Live
// Activity (lock screen + Dynamic Island) and a Control Center button.

@main
struct JoyWidgetsBundle: WidgetBundle {
    var body: some Widget {
        JoySpaceWidget()
        MyDayWidget()
        AtomLiveActivity()
        TalkToJoyControl()
    }
}

// MARK: Colors (Joy Space)

extension Color {
    static let joyNight = Color(red: 10 / 255, green: 9 / 255, blue: 24 / 255)
    static let joyDeep = Color(red: 42 / 255, green: 31 / 255, blue: 92 / 255)
    static let joyViolet = Color(red: 139 / 255, green: 124 / 255, blue: 1)
    static let joyTeal = Color(red: 46 / 255, green: 227 / 255, blue: 199 / 255)
    static let joyPink = Color(red: 1, green: 95 / 255, blue: 163 / 255)
    static let joyGold = Color(red: 1, green: 194 / 255, blue: 75 / 255)
    static let joyInk = Color(red: 241 / 255, green: 238 / 255, blue: 1)
    static let joyInk2 = Color(red: 0.85, green: 0.83, blue: 1)
}

struct JoySky: View {
    var body: some View {
        RadialGradient(colors: [.joyDeep, Color(red: 20 / 255, green: 15 / 255, blue: 51 / 255), .joyNight],
                       center: UnitPoint(x: 0.5, y: 0.75), startRadius: 4, endRadius: 220)
    }
}

/// Your character as the app last drew it (outfit and all); ATOM if there's no picture yet.
struct AvatarPicture: View {
    var body: some View {
        if let img = UIImage(contentsOfFile: JoyShared.avatarURL.path) {
            Image(uiImage: img).resizable().scaledToFit()
        } else {
            AtomFace()
        }
    }
}

/// ATOM drawn in SwiftUI, for before the app has saved a picture.
struct AtomFace: View {
    var body: some View {
        GeometryReader { g in
            let w = min(g.size.width, g.size.height)
            ZStack {
                RoundedRectangle(cornerRadius: w * 0.22).fill(Color.joyGold)
                    .frame(width: w * 0.86, height: w * 0.64).offset(y: -w * 0.1)
                RoundedRectangle(cornerRadius: w * 0.15).fill(Color(red: 26 / 255, green: 21 / 255, blue: 48 / 255))
                    .frame(width: w * 0.66, height: w * 0.4).offset(y: -w * 0.1)
                HStack(spacing: w * 0.16) {
                    Circle().fill(Color.joyTeal).frame(width: w * 0.12)
                    Circle().fill(Color.joyTeal).frame(width: w * 0.12)
                }.offset(y: -w * 0.12)
                RoundedRectangle(cornerRadius: w * 0.1).fill(Color.joyGold)
                    .frame(width: w * 0.5, height: w * 0.22).offset(y: w * 0.35)
            }.frame(width: g.size.width, height: g.size.height)
        }
    }
}

// MARK: Timeline (the app writes the snapshot and asks for a reload)

struct JoyEntry: TimelineEntry {
    let date: Date
    let snap: JoyShared.Snapshot
}

struct JoyProvider: TimelineProvider {
    func placeholder(in context: Context) -> JoyEntry {
        JoyEntry(date: .now, snap: .init(weather: "34° Snow", calendar: "3 PM · Call with Dana", news: 2, atomBusy: 1, atomTitle: "Write the newsletter"))
    }
    func getSnapshot(in context: Context, completion: @escaping (JoyEntry) -> Void) {
        completion(context.isPreview ? placeholder(in: context) : JoyEntry(date: .now, snap: .load()))
    }
    func getTimeline(in context: Context, completion: @escaping (Timeline<JoyEntry>) -> Void) {
        let e = JoyEntry(date: .now, snap: .load())
        completion(Timeline(entries: [e], policy: .after(.now.addingTimeInterval(30 * 60))))
    }
}

func moodLine(_ s: JoyShared.Snapshot) -> String {
    var parts: [String] = []
    if s.atomBusy > 0 { parts.append(s.atomBusy == 1 ? "Joy is on a job" : "Joy is on \(s.atomBusy) jobs") }
    if s.news > 0 { parts.append(s.news == 1 ? "1 thing waiting" : "\(s.news) things waiting") }
    if parts.isEmpty {
        switch s.mood {
        case "cheer": return "Feeling great today!"
        case "cold": return "Brr, my battery is low."
        default: return "All calm. Tap to talk."
        }
    }
    return parts.joined(separator: " · ")
}

// MARK: Joy Space widget (small, medium, lock screen)

struct JoySpaceWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "JoySpace", provider: JoyProvider()) { e in
            JoySpaceView(entry: e).containerBackground(for: .widget) { JoySky() }
        }
        .configurationDisplayName("Joy")
        .description("Your Joy buddy. Tap to talk.")
        .supportedFamilies([.systemSmall, .systemMedium, .accessoryCircular, .accessoryRectangular, .accessoryInline])
    }
}

struct JoySpaceView: View {
    let entry: JoyEntry
    @Environment(\.widgetFamily) var family

    var body: some View {
        switch family {
        case .accessoryCircular:
            ZStack { AccessoryWidgetBackground(); AvatarPicture().padding(6) }
                .widgetURL(JoyShared.Action.talk.url)
        case .accessoryRectangular:
            HStack(spacing: 6) {
                AvatarPicture().frame(width: 34, height: 34)
                VStack(alignment: .leading, spacing: 1) {
                    Text("Joy").font(.headline)
                    Text(moodLine(entry.snap)).font(.caption).lineLimit(2)
                }
            }.widgetURL(JoyShared.Action.talk.url)
        case .accessoryInline:
            Text("Joy · " + moodLine(entry.snap)).widgetURL(JoyShared.Action.talk.url)
        case .systemMedium:
            HStack(spacing: 14) {
                avatar.frame(width: 96)
                VStack(alignment: .leading, spacing: 6) {
                    Text("Joy").font(.system(size: 18, weight: .bold, design: .rounded)).foregroundStyle(Color.joyInk)
                    Text(moodLine(entry.snap)).font(.subheadline).foregroundStyle(Color.joyInk2).lineLimit(2)
                    Spacer(minLength: 0)
                    HStack(spacing: 8) {
                        Link(destination: JoyShared.Action.talk.url) { pill("Talk", system: "mic.fill", filled: true) }
                        Link(destination: JoyShared.Action.open.url) { pill("Space", system: "sparkles", filled: false) }
                    }
                }
            }
        default:
            VStack(spacing: 6) {
                avatar
                HStack(spacing: 4) {
                    Image(systemName: "mic.fill").font(.caption2)
                    Text("Talk").font(.caption.weight(.semibold))
                }
                .foregroundStyle(.white).padding(.horizontal, 12).padding(.vertical, 5)
                .background(Capsule().fill(Color.joyViolet))
            }.widgetURL(JoyShared.Action.talk.url)
        }
    }

    var avatar: some View {
        ZStack(alignment: .topTrailing) {
            ZStack {
                Ellipse().stroke(Color.joyViolet.opacity(0.7), lineWidth: 2).frame(height: 18).offset(y: 40)
                AvatarPicture()
            }
            if entry.snap.news > 0 {
                Text("\(min(entry.snap.news, 99))").font(.caption2.bold()).foregroundStyle(.white)
                    .padding(.horizontal, 6).padding(.vertical, 2).background(Capsule().fill(Color.joyPink))
            }
        }
    }

    func pill(_ text: String, system: String, filled: Bool) -> some View {
        HStack(spacing: 5) { Image(systemName: system); Text(text) }
            .font(.subheadline.weight(.semibold)).foregroundStyle(.white)
            .padding(.horizontal, 14).padding(.vertical, 8)
            .background(Capsule().fill(filled ? Color.joyViolet : Color.white.opacity(0.14)))
    }
}

// MARK: My Day widget

struct MyDayWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "MyDay", provider: JoyProvider()) { e in
            MyDayView(entry: e).containerBackground(for: .widget) { Color(red: 20 / 255, green: 15 / 255, blue: 51 / 255) }
        }
        .configurationDisplayName("My Day")
        .description("What's next, the weather, and Joy's morning show.")
        .supportedFamilies([.systemSmall, .systemMedium])
    }
}

struct MyDayView: View {
    let entry: JoyEntry
    @Environment(\.widgetFamily) var family

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("MY DAY").font(.caption.weight(.bold)).foregroundStyle(Color.joyGold).tracking(0.6)
            Text(entry.snap.calendar.isEmpty ? "Nothing on your calendar" : entry.snap.calendar)
                .font(.system(size: 15, weight: .semibold)).foregroundStyle(Color.joyInk).lineLimit(2)
            if !entry.snap.weather.isEmpty {
                Text(entry.snap.weather).font(.caption).foregroundStyle(Color.joyInk2).lineLimit(1)
            }
            if family == .systemMedium, entry.snap.atomBusy > 0 {
                Label(entry.snap.atomTitle.isEmpty ? "Joy is working on your PC" : "On your PC: " + entry.snap.atomTitle, systemImage: "desktopcomputer")
                    .font(.caption).foregroundStyle(Color.joyTeal).lineLimit(1)
            }
            Spacer(minLength: 0)
            Link(destination: JoyShared.Action.morning.url) {
                HStack(spacing: 5) { Image(systemName: "sun.max.fill"); Text("Morning show") }
                    .font(.caption.weight(.semibold)).foregroundStyle(Color.joyInk)
                    .frame(maxWidth: .infinity).padding(.vertical, 7)
                    .background(Capsule().fill(Color.joyGold.opacity(0.22)))
                    .overlay(Capsule().stroke(Color.joyGold.opacity(0.6)))
            }
        }
    }
}

// MARK: ATOM Live Activity

struct AtomLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: AtomActivityAttributes.self) { ctx in
            AtomLockView(job: ctx.attributes.job, state: ctx.state)
                .padding(16)
                .activityBackgroundTint(Color.joyNight.opacity(0.85))
                .activitySystemActionForegroundColor(Color.joyInk)
        } dynamicIsland: { ctx in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    AvatarPicture().frame(width: 40, height: 40)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    Text(statusWord(ctx.state.status)).font(.caption.bold()).foregroundStyle(statusColor(ctx.state.status))
                }
                DynamicIslandExpandedRegion(.center) {
                    Text(ctx.attributes.job).font(.subheadline.weight(.semibold)).lineLimit(1)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    AtomProgress(state: ctx.state)
                }
            } compactLeading: {
                AvatarPicture().frame(width: 20, height: 20)
            } compactTrailing: {
                if ctx.state.status == "done" {
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(Color.joyTeal)
                } else {
                    Text(timerInterval: ctx.state.started...ctx.state.started.addingTimeInterval(3600), countsDown: false)
                        .monospacedDigit().font(.caption2).frame(width: 40).foregroundStyle(Color.joyGold)
                }
            } minimal: {
                AvatarPicture().frame(width: 18, height: 18)
            }
            .widgetURL(JoyShared.Action.open.url)
        }
    }
}

func statusWord(_ s: String) -> String {
    switch s {
    case "done": return "Done"
    case "failed": return "Stopped"
    case "waiting": return "Needs you"
    case "queued": return "Up next"
    default: return "Working"
    }
}

func statusColor(_ s: String) -> Color {
    switch s {
    case "done": return .joyTeal
    case "failed": return .joyPink
    case "waiting": return .joyGold
    default: return .joyViolet
    }
}

struct AtomLockView: View {
    let job: String
    let state: AtomActivityAttributes.ContentState
    var body: some View {
        HStack(spacing: 12) {
            AvatarPicture().frame(width: 46, height: 46)
            VStack(alignment: .leading, spacing: 4) {
                HStack {
                    Text("Joy on your PC").font(.subheadline.weight(.semibold)).foregroundStyle(Color.joyInk)
                    Spacer()
                    Text(statusWord(state.status)).font(.caption.bold()).foregroundStyle(statusColor(state.status))
                }
                Text(job).font(.subheadline).foregroundStyle(Color.joyInk2).lineLimit(1)
                AtomProgress(state: state)
            }
        }
    }
}

struct AtomProgress: View {
    let state: AtomActivityAttributes.ContentState
    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            if state.status == "done" || state.status == "failed" {
                Capsule().fill(statusColor(state.status)).frame(height: 6)
            } else {
                ProgressView(timerInterval: state.started...state.started.addingTimeInterval(8 * 60), countsDown: false) { EmptyView() } currentValueLabel: { EmptyView() }
                    .tint(Color.joyViolet)
            }
            if !state.detail.isEmpty {
                Text(state.detail).font(.caption).foregroundStyle(Color.joyInk2).lineLimit(1)
            }
        }
    }
}

// MARK: Control Center / lock screen / Action button control

struct TalkToJoyControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "io.joymarketplace.joy.talk") {
            ControlWidgetButton(action: TalkToJoyIntent()) {
                Label("Talk to Joy", systemImage: "mic.circle.fill")
            }
        }
        .displayName("Talk to Joy")
        .description("Opens Joy, listening.")
    }
}
