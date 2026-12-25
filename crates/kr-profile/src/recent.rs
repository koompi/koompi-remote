//! Recent outgoing sessions (`recent.json`), newest first.

use crate::peers::{RecentSession, canonical_peer_id};

pub const MAX_RECENT: usize = 24;

/// A viewer session to `peer_id` connected: move it to the front with fresh
/// name / OS / time. A known thumbnail is kept; unknown name / OS keep the
/// previous values.
pub fn touch(list: &mut Vec<RecentSession>, peer_id: &str, peer_name: Option<String>, os: Option<String>, now_ms: u64) {
    let previous = take(list, peer_id);
    list.insert(
        0,
        RecentSession {
            peer_id: peer_id.to_string(),
            peer_name: peer_name.or_else(|| previous.as_ref().and_then(|p| p.peer_name.clone())),
            os: os.or_else(|| previous.as_ref().and_then(|p| p.os.clone())),
            last_connected_ms: now_ms,
            thumbnail: previous.and_then(|p| p.thumbnail),
        },
    );
    list.truncate(MAX_RECENT);
}

/// Store a screen thumbnail for `peer_id`. If the entry doesn't exist yet
/// (the thumbnail raced ahead of the "connected" update) a minimal one is
/// created; [`touch`] fills in the rest and keeps the thumbnail.
pub fn set_thumbnail(list: &mut Vec<RecentSession>, peer_id: &str, thumbnail: String, now_ms: u64) {
    match list.iter_mut().find(|r| r.peer_id == peer_id) {
        Some(entry) => entry.thumbnail = Some(thumbnail),
        None => {
            list.insert(
                0,
                RecentSession {
                    peer_id: peer_id.to_string(),
                    peer_name: None,
                    os: None,
                    last_connected_ms: now_ms,
                    thumbnail: Some(thumbnail),
                },
            );
            list.truncate(MAX_RECENT);
        }
    }
}

/// Remove by peer ID (any accepted spelling). Returns whether it existed.
pub fn remove(list: &mut Vec<RecentSession>, peer_id: &str) -> bool {
    take(list, &canonical_peer_id(peer_id)).is_some()
}

/// Sorted newest first (the stored order, repaired if the file was edited).
pub fn sorted(mut list: Vec<RecentSession>) -> Vec<RecentSession> {
    list.sort_by_key(|r| std::cmp::Reverse(r.last_connected_ms));
    list
}

fn take(list: &mut Vec<RecentSession>, peer_id: &str) -> Option<RecentSession> {
    let pos = list.iter().position(|r| r.peer_id == peer_id)?;
    Some(list.remove(pos))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touch_moves_to_front_and_keeps_thumbnail() {
        let mut list = Vec::new();
        touch(&mut list, "111111111", Some("A".into()), Some("macOS 15.2".into()), 1);
        touch(&mut list, "222222222", Some("B".into()), None, 2);
        set_thumbnail(&mut list, "111111111", "data:image/jpeg;base64,AAAA".into(), 3);
        touch(&mut list, "111111111", None, Some("macOS 15.3".into()), 4);

        assert_eq!(list.len(), 2);
        let first = &list[0];
        assert_eq!(first.peer_id, "111111111");
        assert_eq!(first.peer_name.as_deref(), Some("A"));
        assert_eq!(first.os.as_deref(), Some("macOS 15.3"));
        assert_eq!(first.last_connected_ms, 4);
        assert_eq!(first.thumbnail.as_deref(), Some("data:image/jpeg;base64,AAAA"));
        assert_eq!(list[1].peer_id, "222222222");
    }

    #[test]
    fn thumbnail_before_touch_creates_entry() {
        let mut list = Vec::new();
        set_thumbnail(&mut list, "333333333", "data:x".into(), 10);
        touch(&mut list, "333333333", Some("C".into()), Some("Windows 11".into()), 11);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].thumbnail.as_deref(), Some("data:x"));
        assert_eq!(list[0].peer_name.as_deref(), Some("C"));
    }

    #[test]
    fn capped_and_removable() {
        let mut list = Vec::new();
        for i in 0..(MAX_RECENT as u64 + 5) {
            touch(&mut list, &format!("{}", 100_000_000 + i), None, None, i);
        }
        assert_eq!(list.len(), MAX_RECENT);
        assert_eq!(list[0].last_connected_ms, MAX_RECENT as u64 + 4);
        let newest = list[0].peer_id.clone();
        assert!(remove(&mut list, &newest));
        assert!(!remove(&mut list, "999999999"));
        assert_eq!(list.len(), MAX_RECENT - 1);
    }

    #[test]
    fn sorted_newest_first() {
        let mut list = Vec::new();
        touch(&mut list, "111111111", None, None, 5);
        touch(&mut list, "222222222", None, None, 9);
        list.reverse();
        let s = sorted(list);
        assert_eq!(s[0].peer_id, "222222222");
    }
}
