import Contacts
import EventKit
import UIKit

/// Keeps Joy's Contacts and Calendar in step with the iPhone's own
/// (Contacts and Calendar apps, and so iCloud, Google or Outlook accounts on
/// the phone). Both ways: what you add in either place shows in the other,
/// and deletes follow. The matching is in pine-apps (`contacts.sync`,
/// `calendar.sync`); this file only reads and writes Apple's stores.
enum PhoneSync {
    static let contacts = CNContactStore()
    static let events = EKEventStore()
    private static var running = false
    private static var again = false
    private static var timer: Timer?

    /// Ask once (iOS shows each prompt only the first time), then keep syncing:
    /// now, when either store changes, when Joy comes back, and every 30 s
    /// while Joy is open (to send what was added in Joy).
    static func start() {
        Task {
            _ = try? await contacts.requestAccess(for: .contacts)
            _ = try? await events.requestFullAccessToEvents()
            soon()
        }
        let nc = NotificationCenter.default
        nc.addObserver(forName: .CNContactStoreDidChange, object: nil, queue: .main) { _ in soon() }
        nc.addObserver(forName: .EKEventStoreChanged, object: nil, queue: .main) { _ in soon() }
        nc.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in
            soon()
            timer?.invalidate()
            timer = Timer.scheduledTimer(withTimeInterval: 30, repeats: true) { _ in soon() }
        }
        nc.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
            timer?.invalidate(); timer = nil
        }
    }

    /// One sync at a time, on PineOS's worker queue.
    static func soon() {
        Pine.worker.async {
            if running { again = true; return }
            running = true
            defer { running = false; if again { again = false; soon() } }
            let st = CNContactStore.authorizationStatus(for: .contacts)
            var ok = st == .authorized
            if #available(iOS 18, *) { ok = ok || st == .limited }
            if ok { syncContacts() }
            if EKEventStore.authorizationStatus(for: .event) == .fullAccess { syncCalendar() }
        }
    }

    /// pineos_call on the worker queue; nil on error.
    static func call(_ service: String, _ method: String, _ params: [String: Any]) -> [String: Any]? {
        guard let data = try? JSONSerialization.data(withJSONObject: params),
              let json = String(data: data, encoding: .utf8) else { return nil }
        let out = Pine.take(service.withCString { s in method.withCString { m in json.withCString { pineos_call(s, m, $0) } } })
        guard let obj = (try? JSONSerialization.jsonObject(with: Data(out.utf8))) as? [String: Any],
              obj["status"] as? String == "ok" else { return nil }
        return obj["result"] as? [String: Any] ?? [:]
    }

    // MARK: Contacts

    static let keys: [CNKeyDescriptor] = [
        CNContactFormatter.descriptorForRequiredKeys(for: .fullName),
        CNContactPhoneNumbersKey as CNKeyDescriptor, CNContactEmailAddressesKey as CNKeyDescriptor,
        CNContactOrganizationNameKey as CNKeyDescriptor,
    ]

    static func syncContacts() {
        var items: [[String: Any]] = []
        let req = CNContactFetchRequest(keysToFetch: keys)
        try? contacts.enumerateContacts(with: req) { c, _ in
            var name = CNContactFormatter.string(from: c, style: .fullName) ?? ""
            if name.isEmpty { name = c.organizationName }
            guard !name.isEmpty else { return }
            items.append([
                "ext": c.identifier, "name": name,
                "phone": preferredPhone(c) ?? "",
                "email": (c.emailAddresses.first?.value as String?) ?? "",
            ])
        }
        guard let r = call("contacts", "sync", ["items": items]) else { return }
        for p in r["push"] as? [[String: Any]] ?? [] {
            let c = CNMutableContact()
            fill(c, p)
            let save = CNSaveRequest()
            save.add(c, toContainerWithIdentifier: nil)
            if (try? contacts.execute(save)) != nil, let id = p["id"] {
                _ = call("contacts", "link", ["id": id, "ext": c.identifier])
            }
        }
        for u in r["update"] as? [[String: Any]] ?? [] {
            guard let ext = u["ext"] as? String else { continue }
            if let old = try? contacts.unifiedContact(withIdentifier: ext, keysToFetch: keys),
               let c = old.mutableCopy() as? CNMutableContact {
                fill(c, u)
                let save = CNSaveRequest(); save.update(c)
                try? contacts.execute(save)
            }
        }
        for ext in r["gone"] as? [String] ?? [] {
            if let old = try? contacts.unifiedContact(withIdentifier: ext, keysToFetch: keys),
               let c = old.mutableCopy() as? CNMutableContact {
                let save = CNSaveRequest(); save.delete(c)
                try? contacts.execute(save)
            }
        }
    }

    /// Mobile first, then iPhone, then whatever comes first.
    static func preferredPhone(_ c: CNContact) -> String? {
        let order = [CNLabelPhoneNumberMobile, CNLabelPhoneNumberiPhone, CNLabelPhoneNumberMain]
        for l in order { if let n = c.phoneNumbers.first(where: { $0.label == l }) { return n.value.stringValue } }
        return c.phoneNumbers.first?.value.stringValue
    }

    static func fill(_ c: CNMutableContact, _ j: [String: Any]) {
        let name = (j["name"] as? String ?? "").trimmingCharacters(in: .whitespaces)
        let parts = name.split(separator: " ", maxSplits: 1).map(String.init)
        c.givenName = parts.first ?? name
        c.familyName = parts.count > 1 ? parts[1] : ""
        let phone = j["phone"] as? String ?? ""
        let email = j["email"] as? String ?? ""
        // Change the first number/email only; others stay as they are.
        var phones = c.phoneNumbers
        if !phone.isEmpty {
            let v = CNLabeledValue(label: phones.first?.label ?? CNLabelPhoneNumberMobile, value: CNPhoneNumber(stringValue: phone))
            if phones.isEmpty { phones.append(v) } else { phones[0] = v }
        }
        c.phoneNumbers = phones
        var emails = c.emailAddresses
        if !email.isEmpty {
            let v = CNLabeledValue(label: emails.first?.label ?? CNLabelHome, value: email as NSString)
            if emails.isEmpty { emails.append(v) } else { emails[0] = v }
        }
        c.emailAddresses = emails
    }

    // MARK: Calendar

    static let day: DateFormatter = { let f = DateFormatter(); f.calendar = Calendar(identifier: .gregorian); f.locale = Locale(identifier: "en_US_POSIX"); f.dateFormat = "yyyy-MM-dd"; return f }()
    static let clock: DateFormatter = { let f = DateFormatter(); f.locale = Locale(identifier: "en_US_POSIX"); f.dateFormat = "HH:mm"; return f }()

    /// Each occurrence of a repeating event is its own row: "<eventIdentifier>|<day>".
    static func ext(_ e: EKEvent) -> String { "\(e.eventIdentifier ?? "")|\(day.string(from: e.startDate))" }

    static func syncCalendar() {
        let cal = Calendar.current
        let from = cal.date(byAdding: .day, value: -30, to: cal.startOfDay(for: Date()))!
        let to = cal.date(byAdding: .day, value: 365, to: from)!
        let found = events.events(matching: events.predicateForEvents(withStart: from, end: to, calendars: nil))
        let rows: [[String: Any]] = found.compactMap { e in
            guard e.eventIdentifier != nil else { return nil }
            return [
                "ext": ext(e), "title": e.title ?? "", "date": day.string(from: e.startDate),
                "time": e.isAllDay ? "" : clock.string(from: e.startDate), "place": e.location ?? "",
            ]
        }
        guard let r = call("calendar", "sync", ["from": day.string(from: from), "to": day.string(from: to), "events": rows]) else { return }
        for p in r["push"] as? [[String: Any]] ?? [] {
            guard let date = (p["date"] as? String).flatMap(day.date(from:)),
                  let target = events.defaultCalendarForNewEvents else { continue }
            let e = EKEvent(eventStore: events)
            e.calendar = target
            e.title = p["title"] as? String ?? "Event"
            e.location = (p["place"] as? String).flatMap { $0.isEmpty ? nil : $0 }
            if let t = p["time"] as? String, let hm = clock.date(from: t) {
                let c = cal.dateComponents([.hour, .minute], from: hm)
                e.startDate = cal.date(bySettingHour: c.hour ?? 9, minute: c.minute ?? 0, second: 0, of: date)!
                e.endDate = e.startDate.addingTimeInterval(3600)
            } else {
                e.isAllDay = true; e.startDate = date; e.endDate = date
            }
            if (try? events.save(e, span: .thisEvent, commit: true)) != nil, let id = p["id"] {
                _ = call("calendar", "link", ["id": id, "ext": ext(e)])
            }
        }
        for g in r["gone"] as? [String] ?? [] {
            let parts = g.split(separator: "|", maxSplits: 1).map(String.init)
            guard parts.count == 2, let d = day.date(from: parts[1]) else { continue }
            let same = events.events(matching: events.predicateForEvents(withStart: d, end: d.addingTimeInterval(86400), calendars: nil))
            for e in same where e.eventIdentifier == parts[0] && e.calendar.allowsContentModifications {
                try? events.remove(e, span: .thisEvent, commit: true)
            }
        }
    }
}
