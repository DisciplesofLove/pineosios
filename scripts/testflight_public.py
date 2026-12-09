#!/usr/bin/env python3
"""Sets up Joy Phone for testers outside the team, through the App Store
Connect API (run by .github/workflows/testflight-public.yml, which holds the
key; nobody handles the key by hand).

Every run is safe to repeat. It:
  1. fills in TestFlight's Test Information (what Joy is, feedback email,
     privacy policy) and the Beta App Review details (contact, notes);
  2. makes the "Public" tester group with a public link, if it isn't there;
  3. with --submit: adds the newest ready build (or --build N) to that group,
     writes "What to Test", and sends it to Apple's Beta App Review.
It prints the public link and where the review stands.
"""
import argparse, json, os, sys, time
import jwt, requests

API = "https://api.appstoreconnect.apple.com/v1"
BUNDLE = "io.joymarketplace.joy"
GROUP = "Public"

DESCRIPTION = (
    "Joy Phone puts Joy, a friendly assistant, at the center of your iPhone. It opens into Joy Space, "
    "your apps floating around Joy: tap Joy to talk, tap twice to type, or switch to a regular screen. "
    "Joy calls and texts your contacts, keeps your calendar, takes notes, sets timers, opens the camera, "
    "searches the web and opens web apps. Messages and Team Channels are end-to-end encrypted and go "
    "peer to peer. Connect Joy to JoyCreate on your computer for bigger jobs."
)
WHAT_TO_TEST = (
    "Try Joy Space: tap Joy and ask something (\"what's on my calendar\", \"set a timer for 5 minutes\"), "
    "tap Regular screen and back, take a photo with the camera button, and open Messages. "
    "Tell us what feels great and what breaks: shake the phone or use TestFlight's Send Beta Feedback."
)
NOTES = (
    "No sign-in or account is needed. The app opens into Joy Space: tap the character to talk, tap it twice to type, "
    "or tap 'Regular screen' for a normal grid of apps.\n\n"
    "Everything here works on the phone with nothing else: calls and texts to contacts, notes, timers, calendar, "
    "contacts, camera, weather, web search and web apps. When the user's own JoyCreate desktop app is not connected, "
    "Joy answers with the phone's on-device Apple Intelligence model (on supported iPhones) or built-in rules. "
    "JoyCreate is optional and only adds bigger jobs done on the user's own computer.\n\n"
    "Messages and Team Channels are peer-to-peer, end-to-end encrypted chats between Joy users; there is no Joy server. "
    "To see a chat, open Messages and tap 'Note to self'. In any chat with other people, Block and Report this chat "
    "are below the messages; reports go to the Joy team by email and are reviewed within 24 hours. "
    "Safety terms: https://testnet.joymarketplace.io/joy-phone/support.html#safety"
)


def token():
    key = os.environ["KEY_P8"]
    if "BEGIN" not in key:
        key = "-----BEGIN PRIVATE KEY-----\n" + key.strip() + "\n-----END PRIVATE KEY-----\n"
    now = int(time.time())
    return jwt.encode({"iss": os.environ["ISSUER"], "iat": now, "exp": now + 1100, "aud": "appstoreconnect-v1"},
                      key, algorithm="ES256", headers={"kid": os.environ["KEY_ID"], "typ": "JWT"})


S = requests.Session()


def call(method, path, body=None, ok=(200, 201, 204)):
    S.headers["Authorization"] = "Bearer " + token()
    r = S.request(method, path if path.startswith("http") else API + path, json=body, timeout=60)
    if r.status_code not in ok:
        print(f"{method} {path} -> {r.status_code}\n{r.text[:2000]}", file=sys.stderr)
        r.raise_for_status()
    return r.json() if r.text else {}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--submit", action="store_true")
    ap.add_argument("--build", default="")
    ap.add_argument("--privacy", default="https://testnet.joymarketplace.io/joy-phone/privacy.html")
    ap.add_argument("--marketing", default="https://testnet.joymarketplace.io/joy-phone/")
    ap.add_argument("--email", default="troston@joymarketplace.io")
    ap.add_argument("--first", default="Terry")
    ap.add_argument("--last", default="Roston")
    ap.add_argument("--phone", default="+1 419 271 0396")
    a = ap.parse_args()

    app = call("GET", f"/apps?filter[bundleId]={BUNDLE}")["data"][0]
    app_id = app["id"]
    print(f"App: {app['attributes']['name']} ({app_id})")

    # 1. Test Information.
    locs = call("GET", f"/apps/{app_id}/betaAppLocalizations")["data"]
    info = {"description": DESCRIPTION, "feedbackEmail": a.email, "privacyPolicyUrl": a.privacy, "marketingUrl": a.marketing}
    en = next((l for l in locs if l["attributes"]["locale"].startswith("en")), None)
    if en:
        call("PATCH", f"/betaAppLocalizations/{en['id']}", {"data": {"type": "betaAppLocalizations", "id": en["id"], "attributes": info}})
    else:
        call("POST", "/betaAppLocalizations", {"data": {"type": "betaAppLocalizations", "attributes": {**info, "locale": "en-US"},
              "relationships": {"app": {"data": {"type": "apps", "id": app_id}}}}})
    print("Test Information: filled in")

    detail = call("GET", f"/apps/{app_id}/betaAppReviewDetail")["data"]
    call("PATCH", f"/betaAppReviewDetails/{detail['id']}", {"data": {"type": "betaAppReviewDetails", "id": detail["id"], "attributes": {
        "contactFirstName": a.first, "contactLastName": a.last, "contactPhone": a.phone, "contactEmail": a.email,
        "demoAccountRequired": False, "notes": NOTES}}})
    print("Beta App Review details: filled in")

    # 2. The public group.
    groups = call("GET", f"/apps/{app_id}/betaGroups?limit=50")["data"]
    g = next((x for x in groups if x["attributes"]["name"] == GROUP and not x["attributes"].get("isInternalGroup")), None)
    if not g:
        g = call("POST", "/betaGroups", {"data": {"type": "betaGroups", "attributes": {
            "name": GROUP, "publicLinkEnabled": True, "publicLinkLimitEnabled": True, "publicLinkLimit": 1000, "feedbackEnabled": True},
            "relationships": {"app": {"data": {"type": "apps", "id": app_id}}}}})["data"]
        print("Made the Public tester group")
    elif not g["attributes"].get("publicLinkEnabled"):
        g = call("PATCH", f"/betaGroups/{g['id']}", {"data": {"type": "betaGroups", "id": g["id"], "attributes": {"publicLinkEnabled": True}}})["data"]

    if a.submit:
        q = f"/builds?filter[app]={app_id}&filter[processingState]=VALID&sort=-uploadedDate&limit=20&include=preReleaseVersion"
        builds = call("GET", q)["data"]
        if a.build:
            builds = [b for b in builds if b["attributes"]["version"] == a.build]
        if not builds:
            sys.exit(f"No ready build {a.build or ''} yet: wait for Apple to finish processing it.")
        b = builds[0]
        num = b["attributes"]["version"]
        print(f"Build {num} ({b['id']})")
        call("POST", f"/betaGroups/{g['id']}/relationships/builds", {"data": [{"type": "builds", "id": b["id"]}]})
        bl = call("GET", f"/builds/{b['id']}/betaBuildLocalizations")["data"]
        if bl:
            call("PATCH", f"/betaBuildLocalizations/{bl[0]['id']}", {"data": {"type": "betaBuildLocalizations", "id": bl[0]["id"], "attributes": {"whatsNew": WHAT_TO_TEST}}})
        else:
            call("POST", "/betaBuildLocalizations", {"data": {"type": "betaBuildLocalizations", "attributes": {"whatsNew": WHAT_TO_TEST, "locale": "en-US"},
                  "relationships": {"build": {"data": {"type": "builds", "id": b["id"]}}}}})
        state = call("GET", f"/builds/{b['id']}/buildBetaDetail")["data"]["attributes"].get("externalBuildState")
        if state in ("READY_FOR_BETA_SUBMISSION", "MISSING_EXPORT_COMPLIANCE", None):
            call("POST", "/betaAppReviewSubmissions", {"data": {"type": "betaAppReviewSubmissions",
                  "relationships": {"build": {"data": {"type": "builds", "id": b["id"]}}}}})
            print(f"Build {num}: SENT to Beta App Review")
        else:
            print(f"Build {num}: already {state}")

    g = call("GET", f"/betaGroups/{g['id']}")["data"]["attributes"]
    print("PUBLIC LINK:", g.get("publicLink") or "(appears once Apple approves the first build)")
    for b in call("GET", f"/builds?filter[app]={app_id}&sort=-uploadedDate&limit=3&include=buildBetaDetail")["data"]:
        d = call("GET", f"/builds/{b['id']}/buildBetaDetail")["data"]["attributes"]
        print(f"Build {b['attributes']['version']}: external {d.get('externalBuildState')}, internal {d.get('internalBuildState')}")


if __name__ == "__main__":
    main()
