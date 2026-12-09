//! What the Messages screen shows: Joy chats (peer to peer, end to end
//! encrypted, see the `pine-chat` crate) and the phone's text messages in one
//! list. Only the screen's data lives here; `pine-chat` fills it in.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct MessagesView {
    /// This person's chat address (`jc…` or a wallet `0x…`) and name.
    pub address: String,
    pub name: String,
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
    /// "My address" card is showing.
    pub showing_me: bool,
    pub query: String,
}

/// One row in the list.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ThreadRow {
    /// `chat:<conversation id>` or `sms:<number>`.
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
}
