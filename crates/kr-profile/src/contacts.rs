//! Address book (`contacts.json`) operations. Pure functions over the list so
//! they can be tested without the app.

use crate::peers::{Contact, canonical_peer_id, parse_peer_id};

pub const MAX_ALIAS_CHARS: usize = 64;
pub const MAX_TAGS: usize = 16;
pub const MAX_TAG_CHARS: usize = 32;

/// Validate and tidy a contact from the UI: canonical peer ID, trimmed alias,
/// trimmed non-empty unique tags.
pub fn sanitize(contact: Contact) -> Result<Contact, String> {
    let peer_id = parse_peer_id(&contact.peer_id)?.to_string();
    let alias: String = contact.alias.trim().chars().filter(|c| !c.is_control()).take(MAX_ALIAS_CHARS).collect();
    let mut tags: Vec<String> = Vec::new();
    for tag in contact.tags {
        let tag: String = tag.trim().chars().filter(|c| !c.is_control()).take(MAX_TAG_CHARS).collect();
        let tag = tag.trim().to_string();
        if !tag.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)) && tags.len() < MAX_TAGS {
            tags.push(tag);
        }
    }
    Ok(Contact {
        peer_id,
        alias: alias.trim().to_string(),
        tags,
        favorite: contact.favorite,
        last_connected_ms: contact.last_connected_ms,
    })
}

/// Insert or replace (in place) the contact with the same peer ID. A missing
/// `lastConnectedMs` keeps the stored one (editing can't erase history).
pub fn upsert(list: &mut Vec<Contact>, mut contact: Contact) {
    match list.iter_mut().find(|c| c.peer_id == contact.peer_id) {
        Some(existing) => {
            contact.last_connected_ms = contact.last_connected_ms.or(existing.last_connected_ms);
            *existing = contact;
        }
        None => list.push(contact),
    }
}

/// Remove by peer ID (any accepted spelling). Returns whether it existed.
pub fn remove(list: &mut Vec<Contact>, peer_id: &str) -> bool {
    let id = canonical_peer_id(peer_id);
    let before = list.len();
    list.retain(|c| c.peer_id != id);
    list.len() != before
}

/// Record a successful connection on the matching contact, if any.
pub fn touch(list: &mut [Contact], peer_id: &str, now_ms: u64) -> bool {
    match list.iter_mut().find(|c| c.peer_id == peer_id) {
        Some(c) => {
            c.last_connected_ms = Some(now_ms);
            true
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(id: &str, alias: &str) -> Contact {
        Contact { peer_id: id.into(), alias: alias.into(), tags: vec![], favorite: false, last_connected_ms: None }
    }

    #[test]
    fn sanitize_normalizes() {
        let c = sanitize(Contact {
            peer_id: "123 456-789".into(),
            alias: "  Office iMac  ".into(),
            tags: vec![" Office ".into(), "".into(), "office".into(), "Lab".into()],
            favorite: true,
            last_connected_ms: Some(5),
        })
        .unwrap();
        assert_eq!(c.peer_id, "123456789");
        assert_eq!(c.alias, "Office iMac");
        assert_eq!(c.tags, vec!["Office", "Lab"]);
        assert!(c.favorite);
        assert_eq!(c.last_connected_ms, Some(5));
        assert!(sanitize(contact("12345", "x")).is_err());
    }

    #[test]
    fn upsert_replaces_in_place_and_keeps_history() {
        let mut list = vec![contact("111111111", "A"), contact("222222222", "B")];
        list[1].last_connected_ms = Some(42);
        upsert(&mut list, contact("222222222", "B2"));
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].alias, "B2");
        assert_eq!(list[1].last_connected_ms, Some(42));
        upsert(&mut list, contact("333333333", "C"));
        assert_eq!(list.iter().map(|c| c.alias.as_str()).collect::<Vec<_>>(), ["A", "B2", "C"]);
    }

    #[test]
    fn remove_and_touch() {
        let mut list = vec![contact("111111111", "A"), contact("222222222", "B")];
        assert!(touch(&mut list, "222222222", 99));
        assert_eq!(list[1].last_connected_ms, Some(99));
        assert!(!touch(&mut list, "999999999", 99));
        assert!(remove(&mut list, "111 111 111"));
        assert!(!remove(&mut list, "111111111"));
        assert_eq!(list.len(), 1);
    }
}
