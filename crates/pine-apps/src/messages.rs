//! What the Messages screen shows: Joy chats (peer to peer, end to end
//! encrypted, see the `pine-chat` crate) and the phone's text messages in one
//! list. Only the screen's data lives here; `pine-chat` fills it in.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MessagesView {
    /// This person's chat address (`jc…` or a wallet `0x…`) and name.
    pub address: String,
    pub name: String,
    /// What this person's Joy code says when scanned, while "My Joy code" is showing.
    #[serde(default)] pub code: String,
    /// Whether the person in the open Joy chat is nearby, online or away ("" = not known).
    #[serde(default)] pub around: String,
    /// Other computers this phone is linked with on the p2p network right now.
    pub peers: usize,
    /// Devices on the same Wi-Fi found by mDNS.
    #[serde(default)] pub nearby: usize,
    /// This person's other devices (same address) synced with at the last look.
    #[serde(default)] pub devices: usize,
    /// When chats last synced with another device (ms), 0 = not yet.
    #[serde(default)] pub synced: i64,
    /// How the last device link went ("" = none yet).
    #[serde(default)] pub linking: String,
    /// Why the p2p network isn't up, when it isn't.
    #[serde(default)] pub net_error: String,
    /// Messages still waiting for the other side to come online.
    pub waiting: usize,
    pub list: Vec<ThreadRow>,
    pub open: Option<Thread>,
    /// The "new chat" form is showing.
    pub adding: bool,
    /// In the new message form: what was typed to find someone to text, and
    /// the contacts with a number that fit.
    #[serde(default)] pub who: String,
    #[serde(default)] pub contacts: Vec<TextTo>,
    /// The "My Joy code" page is showing.
    pub showing_me: bool,
    pub query: String,
    /// An Android phone: its own texting app is there for what Joy can't send.
    #[serde(default)] pub phone: bool,
    /// A picture is waiting to go out with the next Send in the open text conversation.
    #[serde(default)] pub attached: bool,
}

/// Someone to start a text with.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TextTo {
    pub name: String,
    pub number: String,
    pub initials: String,
    pub hue: u16,
}

/// One row in the list.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ThreadRow {
    /// `chat:<conversation id>`, `sms:<number>` or `texts:<numbers>` (a group text).
    pub id: String,
    pub title: String,
    pub last: String,
    /// Milliseconds since 1970.
    pub at: i64,
    pub unread: u32,
    pub group: bool,
    /// false = a text message (SMS) thread.
    pub joy: bool,
    pub initials: String,
    pub hue: u16,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Thread {
    pub id: String,
    pub title: String,
    pub group: bool,
    pub joy: bool,
    /// Under the title: an address, a number, or who is in the group.
    pub sub: String,
    pub members: Vec<String>,
    pub bubbles: Vec<Bubble>,
    /// A chat with this person's own old address (from before linking
    /// devices): kept as history, nothing can be sent in it.
    #[serde(default)]
    pub history: bool,
    /// A group text, or a business that takes no texts: read here, answered in
    /// the phone's own texting app, and why.
    #[serde(default)]
    pub elsewhere: String,
    /// The other people here, each of whom can be blocked (or unblocked).
    #[serde(default)]
    pub people: Vec<Person>,
}

/// Someone in a chat, for Block / Unblock.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Person {
    /// Chat address, or the name shown in a team channel.
    pub key: String,
    pub name: String,
    pub blocked: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Bubble {
    pub id: String,
    pub mine: bool,
    /// Who wrote it, in a group.
    pub from: String,
    pub text: String,
    pub at: i64,
    /// "in", "queued" (waiting for them to come online), "sent" or "failed".
    pub state: String,
    /// Pictures and other files in a text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<pine_hal::TextFile>,
}
