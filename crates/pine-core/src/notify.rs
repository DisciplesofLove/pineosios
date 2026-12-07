use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Urgency { Low, Normal, Critical }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Notification {
    pub id: u64,
    pub app: String,
    pub title: String,
    pub body: String,
    pub urgency: Urgency,
}

/// In-memory notification center (persisted to disk in a later milestone).
#[derive(Default)]
pub struct NotificationCenter {
    next_id: u64,
    items: Vec<Notification>,
}

impl NotificationCenter {
    pub fn post(&mut self, app: &str, title: &str, body: &str, urgency: Urgency) -> u64 {
        self.next_id += 1;
        self.items.push(Notification {
            id: self.next_id, app: app.into(), title: title.into(), body: body.into(), urgency,
        });
        self.next_id
    }
    pub fn dismiss(&mut self, id: u64) -> bool {
        let n = self.items.len();
        self.items.retain(|x| x.id != id);
        self.items.len() != n
    }
    /// Newest first, critical ones on top.
    pub fn list(&self) -> Vec<Notification> {
        let mut v = self.items.clone();
        v.sort_by(|a, b| b.urgency.cmp(&a.urgency).then(b.id.cmp(&a.id)));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordering_and_dismiss() {
        let mut c = NotificationCenter::default();
        let a = c.post("sms", "Mom", "hi", Urgency::Normal);
        let b = c.post("phone", "Missed call", "Bob", Urgency::Critical);
        assert_eq!(c.list()[0].id, b);
        assert!(c.dismiss(a));
        assert_eq!(c.list().len(), 1);
    }
}
