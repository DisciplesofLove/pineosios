//! Every text on the phone shows in Messages: sent and received, from any app.
//! A fake phone stands in for Android's text store (PhoneTexts.kt).
use pine_hal::host::Platform;
use pine_mobile::start;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

struct FakePhone { texts: Mutex<Vec<Value>>, asked: Mutex<Vec<i64>>, did: Mutex<Vec<(String, Value)>> }

impl Platform for FakePhone {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, args: Value) -> pine_mobile::Result<Value> {
        Ok(match method {
            "sms.texts" => {
                self.asked.lock().unwrap().push(args["after"].as_i64().unwrap());
                json!({ "items": *self.texts.lock().unwrap() })
            }
            "sms.picture" => json!({ "mime": "image/png", "b64": args["id"] }),
            "sms.send" | "sms.open" | "sms.media" | "sms.send_picture" => { self.did.lock().unwrap().push((method.into(), args)); Value::Null }
            "phone.state" => json!({ "state": "idle" }),
            _ => Value::Null,
        })
    }
}

#[test]
fn texts_from_the_phones_own_app_show_and_can_be_answered() {
    let dir = std::env::temp_dir().join(format!("pine-texts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::env::set_var("PINEOS_CHAT_NET", "off");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let phone = Arc::new(FakePhone { asked: Default::default(), did: Default::default(), texts: Mutex::new(vec![
        json!({ "id": "sms-1", "number": "+15550100001", "body": "Lunch?", "at": now - 9_000_000, "out": false, "unread": false }),
        json!({ "id": "sms-2", "number": "+15550100001", "body": "Sure, noon", "at": now - 8_000_000, "out": true }),
        // A Google Messages chat.
        json!({ "id": "mms-1", "number": "+15550100001", "body": "I'm here", "at": now - 1_000_000, "out": false, "unread": true }),
        json!({ "id": "mms-2", "number": "+15550100003", "group": ["+15550100001", "+15550100003"], "body": "Game night", "at": now - 500_000, "out": false, "unread": true }),
        // A Google Messages group chat, which has an address of its own.
        json!({ "id": "mms-3", "number": "+15550100001", "group": ["Ab12@rcs.google.com"], "body": "Who's bringing chairs?", "at": now - 700_000, "out": false }),
        json!({ "id": "mms-4", "number": "+15550100009", "group": ["Ab12@rcs.google.com"], "body": "Me", "at": now - 600_000, "out": false }),
        json!({ "id": "mms-5", "number": "", "group": ["Ab12@rcs.google.com"], "body": "Thanks", "at": now - 590_000, "out": true }),
    ]) });
    let rt = start(Some(phone.clone()), Some(dir));
    let call = |s: &str, m: &str, a: Value| serde_json::to_value(rt.call(s, m, a)).unwrap();
    let ui = |v: Value| pine_mobile::runtime().unwrap().ui_action(&v.to_string());
    call("contacts", "add", json!({ "name": "Mom", "phone": "(555) 010-0001" }));

    let html = ui(json!({ "type": "open", "app": "messages" }));
    assert!(html.contains("I&#x27;m here") || html.contains("I'm here") || html.contains("I&#39;m here"), "a chat someone else started");
    assert!(html.contains(">Mom"), "with her name from Contacts");
    assert!(html.contains("Mom, +15550100003"), "the group");
    assert!(html.contains("Mom, +15550100009") && !html.contains(">Ab12@"), "the chat group, called by who's in it");
    assert_eq!(phone.asked.lock().unwrap()[0], 0, "the first look asks for everything");

    call("messages", "open", json!({ "id": "sms:+15550100001" }));
    let v = call("messages", "view", json!({}))["result"].clone();
    let open = v.pointer("/open").or_else(|| v.pointer("/data/open")).unwrap_or_else(|| panic!("{v}")).clone();
    let said: Vec<&str> = open["bubbles"].as_array().unwrap().iter().map(|b| b["text"].as_str().unwrap()).collect();
    assert_eq!(said, ["Lunch?", "Sure, noon", "I'm here"], "both sides, in order");

    // Answered here; the phone's store then has it too, and it shows once.
    call("messages", "send", json!({ "body": "Coming out" }));
    assert_eq!(phone.did.lock().unwrap()[0], ("sms.send".into(), json!({ "to": "+15550100001", "body": "Coming out" })));
    phone.texts.lock().unwrap().push(json!({ "id": "sms-3", "number": "+15550100001", "body": "Coming out", "at": now + 300, "out": true }));
    let v = call("messages", "view", json!({}))["result"].to_string();
    // The thread's bubble and the list's last line.
    assert_eq!(v.matches("Coming out").count(), 2, "{v}");
    assert!(*phone.asked.lock().unwrap().last().unwrap() >= now - 500_000, "later looks ask only for what's new");

    // Reading it here clears it here.
    let log = call("log", "list", json!({ "kind": "sms" }))["result"].clone();
    let unread: Vec<&Value> = log.as_array().unwrap().iter().filter(|e| e["unread"] == true).collect();
    assert_eq!(unread.len(), 1, "only the group's: {log}");

    // A group is answered in the phone's texting app.
    call("messages", "open", json!({ "id": "texts:5550100001,5550100003" }));
    call("messages", "texting_app", json!({}));
    assert_eq!(phone.did.lock().unwrap().last().unwrap(), &("sms.open".to_string(), json!({ "to": ["+15550100001", "+15550100003"] })));

    // A picture: shown from the phone's store, with its words, and never handed to the PC.
    phone.texts.lock().unwrap().push(json!({ "id": "mms-9", "number": "+15550100001", "body": "[Picture]\nLook at https://example.com/a.", "at": now - 750_000, "out": false, "media": [{ "id": "part-7", "kind": "image", "name": "" }] }));
    phone.texts.lock().unwrap().push(json!({ "id": "im-3", "number": "+15550100001", "body": "[Picture]", "at": now - 740_000, "out": false }));
    ui(json!({ "type": "open", "app": "messages" }));
    let html = ui(json!({ "type": "app_call", "method": "messages.open", "args": { "id": "sms:+15550100001" } }));
    let thread = &html[html.find("m-thread").unwrap()..];
    assert!(thread.contains("data-pic=\"part-7\"") && thread.contains(">https://example.com/a</button>."), "{thread}");
    assert_eq!(thread.matches("[Picture]").count(), 1, "only the one Joy can't get");
    assert_eq!(thread.matches("See it in your texting app").count(), 1);
    assert!(html.contains("Call Mom") && thread.contains("Today") , "a call button, and when it was");
    assert_eq!(ui(json!({ "type": "blob", "what": "textpic", "id": "part-7", "max": 900 })), "\u{1}{\"b64\":\"part-7\",\"mime\":\"image/png\"}");
    call("messages", "media", json!({ "id": "part-7", "do": "save" }));
    assert_eq!(phone.did.lock().unwrap().last().unwrap(), &("sms.media".to_string(), json!({ "id": "part-7", "do": "save" })));
    assert!(pine_agent::link::refused("messages", "picture") && pine_agent::link::refused("messages", "media"));

    // Sending a picture: picked or taken on the phone, shown beside Send, and it goes with the words.
    assert!(html.contains("data-pick=\"textpic\"") && html.contains("data-pick=\"textcam\"") && !html.contains("Send a picture with your texting app"));
    let picked = std::env::temp_dir().join(format!("pine-texts-pick-{}", std::process::id())).join("pine-picked");
    std::fs::create_dir_all(&picked).unwrap();
    let file = picked.join("textpic-1.jpg");
    std::fs::write(&file, b"jpeg").unwrap();
    let tap = |m: &str, a: Value| ui(json!({ "type": "app_call", "method": m, "args": a }));
    for bad in ["/data/data/org.pineos.app/files/joy.json", "/tmp/pine-picked/../textpic-1.jpg", "pine-picked/textpic-1.jpg"] {
        assert_eq!(call("messages", "attach", json!({ "from": bad }))["status"], "error", "{bad}");
    }
    let html = tap("messages.attach", json!({ "from": file }));
    assert!(html.contains("Goes as a picture message") && html.contains("Add a message") && !html.contains("data-pick"), "the picture waits by Send");
    assert_eq!(ui(json!({ "type": "blob", "what": "textout" })), "\u{1}{\"b64\":\"anBlZw==\",\"mime\":\"image/jpeg\"}");
    // Taken off again, nothing goes; put back, Send sends it once.
    assert!(tap("messages.detach", json!({})).contains("data-pick=\"textpic\""));
    tap("messages.attach", json!({ "from": file }));
    let html = tap("messages.send", json!({ "id": "sms:+15550100001", "body": " Look at this " }));
    assert_eq!(phone.did.lock().unwrap().last().unwrap(), &("sms.send_picture".to_string(), json!({ "to": "+15550100001", "path": file, "body": "Look at this" })));
    assert!(html.contains("Sending your picture to Mom") && html.contains("data-pick=\"textpic\""), "said so, and the picture is off the box");
    let texts = phone.did.lock().unwrap().len();
    tap("messages.send", json!({ "id": "sms:+15550100001", "body": "And this" }));
    assert_eq!(phone.did.lock().unwrap()[texts], ("sms.send".to_string(), json!({ "to": "+15550100001", "body": "And this" })), "the next one is a plain text");
    // Not into a Joy chat, and never from the PC.
    call("messages", "new", json!({ "to": format!("jc{}", "b2".repeat(20)) }));
    assert_eq!(call("messages", "attach", json!({ "from": file }))["status"], "error");
    for m in ["attach", "attached", "detach"] { assert!(pine_agent::link::refused("messages", m), "{m}") }

    // A new text to a contact, by name or by number, however it's written; a chat address is still a Joy chat.
    call("contacts", "add", json!({ "name": "Ann Lee", "phone": "555-010-0042" }));
    for to in ["ann lee", "(555) 010-0042"] {
        assert_eq!(call("messages", "new", json!({ "to": to }))["result"]["name"], "Ann Lee");
        let v = call("messages", "view", json!({}))["result"].clone();
        assert_eq!((v["open"]["title"].as_str(), v["open"]["joy"].as_bool()), (Some("Ann Lee"), Some(false)), "{v}");
    }
    assert_eq!(call("messages", "new", json!({ "to": "ann" }))["status"], "error", "half a name is never texted");
    call("messages", "new", json!({ "to": format!("jc{}", "a1".repeat(20)) }));
    assert_eq!(call("messages", "view", json!({}))["result"]["open"]["joy"], true);

    // What Joy reads when asked about texts.
    let inbox = call("sms", "inbox", json!({}))["result"].clone();
    assert_eq!((inbox[0]["body"].as_str(), inbox[1]["name"].as_str()), (Some("Game night"), Some("")));
}
