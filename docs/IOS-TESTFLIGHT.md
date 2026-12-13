# Joy on iPhone through TestFlight

The iPhone app is called **Joy**. A Mac on GitHub builds it
(`.github/workflows/ios.yml`). Once the Apple secrets below are set, each
build goes to App Store Connect, and TestFlight on your iPhone offers it.
You don't need a Mac.

## One-time setup (Terry)

1. **Join the Apple Developer Program** at
   <https://developer.apple.com/programs/enroll/> ($99 a year). Wait for the
   "Welcome" email.
2. **Register the app's ID.** In
   [Certificates, Identifiers & Profiles > Identifiers](https://developer.apple.com/account/resources/identifiers/list),
   press **+**, choose **App IDs**, then **App**. Description: `Joy`. Bundle ID
   (Explicit): `io.joymarketplace.joy`. Under Capabilities, tick **Hotspot**
   and **Access Wi-Fi Information**. Press Continue, then Register.
3. **Create the app in App Store Connect.** In
   [App Store Connect > Apps](https://appstoreconnect.apple.com/apps), press
   **+** then **New App**. Platform iOS, name `Joy` (if it's taken, try
   `Joy Phone`), language English, Bundle ID `io.joymarketplace.joy`,
   SKU `joy-ios`.
4. **Make an API key for the GitHub Mac.** In
   [App Store Connect > Users and Access > Integrations > App Store Connect API](https://appstoreconnect.apple.com/access/integrations/api),
   press **+** under Team Keys. Name `GitHub`, Access **Admin** (needed so
   Xcode can make the signing certificate by itself). Download the `.p8`
   file. Apple lets you download it only once. Note the **Key ID** and the
   **Issuer ID** shown above the list.
5. **Find your Team ID** under
   [Membership details](https://developer.apple.com/account#MembershipDetailsCard).
6. **Put the four values into GitHub** at
   [pineosios > Settings > Secrets and variables > Actions](https://github.com/DisciplesofLove/pineosios/settings/secrets/actions),
   with **New repository secret** for each one:

   | Name | Value |
   |---|---|
   | `ASC_KEY_ID` | the Key ID |
   | `ASC_ISSUER_ID` | the Issuer ID |
   | `ASC_KEY_P8` | open the `.p8` file in Notepad and paste all of it, including the BEGIN and END lines |
   | `APPLE_TEAM_ID` | the Team ID |

   Keep the `.p8` file somewhere safe and don't send it to anyone, Claude
   included.
7. On the iPhone, install **TestFlight** from the App Store and sign in with
   the same Apple ID.

## Making a build

Builds run only when you start one, to save GitHub's Mac minutes (each
build costs about 300 to 500 billed minutes). Open **Actions > iOS > Run
workflow**, pick the branch (usually `main`) and press **Run workflow**.
Merging several changes first and then making one build saves the most. Apple processes each upload
for 10 to 30 minutes, and then it shows up under **TestFlight** in App Store
Connect.

The first time: in App Store Connect, open **Joy > TestFlight**. Under
**Internal Testing** press **+**, make a group (for example `Me`), and add
yourself. Every new build then appears in the TestFlight app on your
iPhone. Tap **Install**.

Using a different bundle ID? Set it as an Actions **variable** named
`IOS_BUNDLE_ID`.

## Building on a Mac instead

See [MOBILE.md](MOBILE.md#build-the-ios-app).

## Widgets, Share to Joy and the App Group

Joy has two extensions: **JoyWidgets** (home and lock screen widgets, the
ATOM Live Activity, the Talk to Joy control) and **JoyShare** (Share to
Joy). They share data with the app through the App Group
`group.io.joymarketplace.joy`. Xcode's automatic signing registers the
extension IDs (`io.joymarketplace.joy.widgets`, `io.joymarketplace.joy.share`)
and the App Group by itself. If Apple asks, tick **App Groups** on the
`io.joymarketplace.joy` identifier and pick that group.
