# Joy phone on iPhone: the plan

*December 7, 2026. Written for Terry. Plan only, no code yet.*

## The short version

On Android, Joy *is* the phone: PineOS replaces the home screen, reads notifications, and opens any app. Apple does not allow that on iPhone. No app can replace the iPhone home screen, read other apps' notifications, or stay running in the background whenever it likes.

So on iPhone, Joy becomes **the best app on the phone, plus Joy showing up everywhere Apple lets an app show up**: home screen and lock screen widgets, the Action button, Control Center, Siri, the Share button, and the Dynamic Island. When you open the Joy app, you get the full Joy Space (avatar, doors, paper planes, morning show, talk to Joy) looking the same as on your Galaxy.

The good news: most of the work is already done. The Rust brain of PineOS already compiles for iPhone, the repo already has an `ios/` folder with a starter iPhone app, and Joy Space is web code (HTML, CSS, JavaScript) that runs in Apple's web view the same way it runs on Android. The iPhone app is mostly a new "outer shell" around the same insides.

## What the iPhone can and can't do

| Joy feature on Android | On iPhone | How |
|---|---|---|
| Joy Space as the home screen | **Inside the Joy app only** | Can't replace Apple's home screen. Widgets bring a small Joy Space onto it (see below). |
| All apps list, Joy opens any app by name | **Partly** | Apps can't see what else is installed. Joy can open apps that have known links (Maps, Music, Mail, YouTube, etc.) and can run your Shortcuts, which can open any app. |
| Tap the avatar to talk | **Yes** | Apple's speech recognizer and voice; Joanna voice from your PC still works. |
| "Hey Joy" / Joy as the phone's assistant | **Mostly** | "Hey Siri, ask Joy..." works through Siri. The Action button (iPhone 15 Pro and newer) and a Control Center button can open Joy already listening. Replacing Siri on the side button is only allowed in Japan right now. |
| Paper-plane notifications from *any* app | **Only Joy's own** | iPhone apps can't read other apps' notifications. Joy's own news (ATOM done, messages, reminders, morning show) can fly in as planes. "What did I miss?" covers Joy's world, not WhatsApp. |
| ATOM jobs on the PC, PC planet line | **Yes, and better** | A Live Activity shows the running job on the lock screen and in the Dynamic Island, even when the app is closed. |
| Joy Done cards | **Yes** | As a push notification that opens the card. |
| Calls | **With one tap** | Joy fills in the number, Apple shows "Call?", you tap. |
| Texts (SMS) | **With one tap** | Joy fills in the message, you tap Send. Joy can't read your iMessages or texts. |
| Calendar, contacts, reminders, photos, location | **Yes** | With your permission, same as any app. |
| p2p Messenger (Joy Chat) | **Yes while open** | Works fully in the app. When closed, iPhone pauses it; new messages arrive through a push notification (needs the cloud node from Messenger phase 3). |
| Joy Share | **Yes** | Plus "Share to Joy" from any app's Share button. |
| Focus bubble | **Yes, in the app** | Joy can also react when you turn on an iPhone Focus, but can't turn one on for you. |
| Morning show | **Yes** | A morning notification and widget; tapping it plays the show. |
| Craft Studio apps (Writer, Sheets, Slides...) | **Yes** | They're web code inside the app. |
| Joy Store apps made in App Builder | **Careful** | Apple's rules limit apps that download new apps. Fine for you and testers; needs care before the public App Store (see Risks). |
| Joy when the PC is off | **Better than Android** | Newer iPhones (15 Pro and up) have Apple's own small on-phone AI that apps can use, so Joy can answer simple things offline. |
| Wi-Fi list, battery | Battery yes; Wi-Fi list no | Same as the starter app already handles. |

## What the iPhone version looks like

**1. The Joy app.** Opens straight into Joy Space: your avatar, your screens and doors, paper planes, the sky and weather, talk by tapping the avatar. Same look as the Galaxy, same Rust brain, same connection to JoyCreate on your PC through Cloudflare Tunnel on joymarketplace.io.

**2. Joy on the home screen and lock screen (widgets).**
- *Joy Space widget*: your avatar with its mood and outfit, a Talk button, and badges for news. Tapping Talk opens Joy listening.
- *My Day widget*: next event, weather, and the morning show button.
- *Lock screen widget*: a small avatar circle that opens Joy listening.
- Widgets can't run the full 3D space or animations, so they show a still picture of your avatar that updates through the day.

**3. Joy one press away.**
- **Action button** (iPhone 15 Pro and newer): press it and Joy is listening.
- **Control Center** button: "Talk to Joy".
- **Siri**: "Hey Siri, ask Joy to reschedule my 3 o'clock", "Hey Siri, Joy morning show". Joy's actions also show up in the Shortcuts app so you can build your own.
- **Share button** in any app: "Share to Joy" sends the link, photo or text to Joy or to ATOM.

**4. ATOM in the Dynamic Island.** When ATOM is doing a job on your PC, a Live Activity shows it on the lock screen and the Dynamic Island ("ATOM is writing your email... done"). When it finishes, a Joy Done notification opens the card.

## How we reuse what we have

| Piece | Reused as is? | Notes |
|---|---|---|
| Rust core (pine-mobile, pine-agent, Joy talk, space commands, home layout) | **Yes** | Already compiles for iPhone. |
| Joy Space and app screens (space.js, avatars.js, bridge.js, pine-shell pages) | **Yes** | bridge.js already speaks to iPhone's web view; Android-only bits (app icons, notification reading) are skipped on iPhone. |
| p2p Messenger (pine-chat, joy-chat, Hypercore sync) | **Mostly** | Same code; needs iPhone-friendly start and stop when the app goes to the background. |
| Phone features (calls, texts, battery, Wi-Fi) | **Started** | `ios/PineOS/IOSPlatform.swift` already has them. |
| Voice | **New Swift** | Apple speech in, Joanna or Apple voice out. bridge.js already has the hook for it. |
| Widgets, Live Activity, Siri, Action button, Share | **New Swift** | Small iPhone-only pieces. They read the avatar, news and jobs from a shared folder the app keeps up to date. |
| Push notifications | **New** | JoyCreate on the PC sends them to Apple directly, so no new server is needed for Joy Done, ATOM, and morning show. Messenger pushes come later with the cloud node. |

Roughly: about 80% of what you see and use is shared with Android. The new work is the iPhone shell and the "Joy everywhere" pieces.

## What we need before starting

1. **An iPhone to test on.** Our rule is that nothing is done until it works on your real phone. Any iPhone that runs iOS 26 or 27 works; an iPhone 15 Pro or newer gets the Action button and the offline AI.
2. **An Apple Developer account**, $99 a year, in your name or your company's. Needed for anything beyond a 7-day test install, and for TestFlight and the App Store.
3. **A Mac to build on, or a rented one.** iPhone apps can only be built on a Mac. If you don't have one, we use GitHub's Mac build machines (built-in, pay per minute) or Apple's Xcode Cloud (25 free hours a month with the developer account). Then the app reaches your iPhone through **TestFlight**, Apple's test app: you tap Install, no cables.

## The phases

Each phase ends with you trying it on your iPhone.

**Phase 0: Get it on your iPhone (about a week once the account exists)**
- Set up the Apple account, app name and ID, and the cloud Mac build.
- Build the starter app from `ios/` with today's Joy Space inside it.
- Install through TestFlight.
- Done when: you open Joy on your iPhone and see your Joy Space, connected to your PC.

**Phase 1: Joy talks (about 1 to 2 weeks)**
- Tap the avatar to talk, Joanna voice, mouth moves while Joy speaks.
- Calls and texts with your tap; calendar, contacts, reminders.
- ATOM jobs and Done cards inside the app.
- Joy works away from home through Cloudflare Tunnel.
- Done when: you use Joy on the iPhone for a day the way you do on the Galaxy.

**Phase 2: Joy everywhere (about 2 weeks)**
- Widgets (Joy Space, My Day, lock screen).
- Action button and Control Center "Talk to Joy".
- Siri phrases and Shortcuts actions.
- Share to Joy from any app.
- Done when: you can reach Joy in one press without opening the app first.

**Phase 3: Joy reaches you (about 2 weeks)**
- Push notifications from JoyCreate: Joy Done, ATOM news, morning show.
- ATOM Live Activity in the Dynamic Island.
- Paper planes for Joy's own news when you open the app.
- Done when: ATOM finishes a job while your iPhone is in your pocket and you see it on the lock screen.

**Phase 4: Friends and messages (with Messenger phase 3)**
- p2p Messenger on iPhone, sharing your one address with the PC and Galaxy.
- Message pushes through the cloud node.
- Joy Share, visiting a friend's space, postcards.
- Done when: a message sent to you while the iPhone is locked shows up within seconds.

**Phase 5: Craft Studio and offline Joy**
- Writer, Sheets, Slides and the other Craft apps.
- Offline Joy using Apple's on-phone AI when the PC can't be reached.

**Phase 6: Share it with others**
- TestFlight for friends and family (up to 10,000 people; outside your own team, Apple does a quick beta check first).
- Then the App Store: privacy labels, screenshots, review.

## Risks and honest limits

- **Apple review.** Apple rejects apps that download and run new apps. Craft apps built into Joy are fine. App Builder apps from the Joy Store may need to be presented as web pages, or left out of the public App Store version. TestFlight for you and testers is lower risk.
- **Background limits.** iPhone freezes apps shortly after you leave them. Anything that must happen while Joy is closed (messages, ATOM done) has to come through push notifications from the PC or the cloud node.
- **Not a launcher.** People will still see Apple's home screen. Widgets plus the Action button are the closest we can get. If you live in or sell to the EU, alternative app stores and web downloads are allowed there (Apple's fee is now 5% of digital sales, changed October 2026), but that still doesn't allow replacing the home screen.
- **Siri swap is Japan only.** Making Joy the side-button assistant is only allowed for iPhones in Japan today. We'll build Joy so it's ready if Apple opens it in the US or EU.
- **Nobody can read your texts or other apps' notifications.** "What did I miss?" on iPhone covers Joy, ATOM, Messenger and your calendar, not WhatsApp or iMessage.

## Questions for you

1. Do you have an iPhone to test on, and which model?
2. Do you have a Mac, or should we use cloud Mac builds?
3. Should the Apple Developer account be in your name or a company name (it shows as the seller on the App Store)?
4. Is the iPhone app for you and testers first, or do you want it in the public App Store soon?

## Sources

- iPhone side-button assistant, Japan only: [MacRumors, iOS 26.2](https://www.macrumors.com/2025/11/17/ios-26-2-iphone-users-japan-siri/)
- EU app store fee and rule changes, Aug 2026: [MacRumors](https://www.macrumors.com/2026/08/18/eu-app-store-fee-change/), [Apple developer page](https://developer.apple.com/cn/support/dma-and-apps-in-the-eu)
- iOS 26 features for apps: [Apple, what's new in iOS 26](https://developer.apple.com/ios/whats-new); iOS 27: [Apple newsroom, June 2026](https://apple.com/newsroom/2026/06/apple-unveils-next-generation-of-apple-intelligence-siri-ai-and-more/)
- Existing code: `ios/` and `docs/MOBILE.md` in the pineos repo.
