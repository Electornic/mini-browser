// What was in a password field and then went out in an address. A GET form
// (or a script's `location = '/login?pw=' + …`) puts it in the query, and
// from there it would be in everything that names an address: what the agent
// reads, the approval card, the session log. So each parameter that carried
// one is remembered, and those write `•••` for it. Nothing else of the
// address changes: an agent needs its `?page=2`.

use std::cell::RefCell;
use std::collections::{HashSet, hash_map::RandomState};
use std::hash::BuildHasher;

use crate::dom::Document;

/// What stands for a password in an address ([`super::Session::hide_secrets`]).
pub const HIDDEN: &str = "•••";
/// An address inside a parameter, inside a parameter (`?next=/login?next=…`).
const MAX_NESTING: usize = 3;

/// The parameters, by name and value. Only their hashes: the passwords
/// themselves are kept nowhere.
#[derive(Debug, Default)]
pub(super) struct SecretParams {
    hasher: RandomState,
    seen: RefCell<HashSet<u64>>,
}

impl SecretParams {
    fn key(&self, name: &str, value: &str) -> u64 {
        self.hasher.hash_one((name, value))
    }

    pub(super) fn add<'a>(&self, sent: impl IntoIterator<Item = (&'a str, &'a str)>) {
        let keys = sent.into_iter().map(|(name, value)| self.key(name, value));
        self.seen.borrow_mut().extend(keys);
    }

    /// Those of `url`'s parameters whose value is one of `secrets`.
    pub(super) fn add_from(&self, url: &str, secrets: &HashSet<String>) {
        if secrets.is_empty() {
            return;
        }
        for (name, value) in pieces(url).filter_map(|(_, piece)| decoded(piece)) {
            if secrets.contains(&value) {
                self.add([(name.as_str(), value.as_str())]);
            }
        }
    }

    pub(super) fn hide(&self, url: &str) -> String {
        if self.seen.borrow().is_empty() {
            return url.to_string();
        }
        self.hide_in(url, 0)
    }

    fn hide_in(&self, url: &str, depth: usize) -> String {
        let mut out = String::with_capacity(url.len());
        for (delimiter, piece) in pieces(url) {
            out.extend(delimiter);
            let raw_name = piece.split('=').next().unwrap_or_default();
            match decoded(piece) {
                Some((name, value)) if self.seen.borrow().contains(&self.key(&name, &value)) => {
                    out.push_str(raw_name);
                    out.push('=');
                    out.push_str(HIDDEN);
                }
                Some((_, value)) if depth < MAX_NESTING && value.contains('=') => {
                    let hidden = self.hide_in(&value, depth + 1);
                    if hidden == value {
                        out.push_str(piece);
                    } else {
                        out.push_str(raw_name);
                        out.push('=');
                        out.push_str(
                            &super::forms::url_encode(&hidden)
                                .replace(&super::forms::url_encode(HIDDEN), HIDDEN),
                        );
                    }
                }
                _ => out.push_str(piece),
            }
        }
        out
    }
}

/// What the password fields of `document` hold now, and those that were ones
/// (`ElementData::is_secret`).
pub(super) fn secrets_of(document: &Document) -> HashSet<String> {
    document
        .elements()
        .filter(|element| element.is_secret())
        .filter_map(|element| element.attributes.get("value"))
        .filter(|value| !value.is_empty())
        .cloned()
        .collect()
}

// `url` cut at `?`, `#` and `&`, each piece with what it was cut at.
fn pieces(url: &str) -> impl Iterator<Item = (Option<char>, &str)> {
    let mut rest = Some((None, url));
    std::iter::from_fn(move || {
        let (delimiter, text) = rest.take()?;
        let Some((at, found)) = text
            .char_indices()
            .find(|(_, c)| matches!(c, '?' | '#' | '&'))
        else {
            return Some((delimiter, text));
        };
        let (piece, after) = text.split_at(at);
        rest = after.strip_prefix(found).map(|next| (Some(found), next));
        Some((delimiter, piece))
    })
}

fn decoded(piece: &str) -> Option<(String, String)> {
    piece.contains('=').then_some(())?;
    url::form_urlencoded::parse(piece.as_bytes())
        .next()
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_sent_in_an_address_is_not_shown_again() {
        let params = SecretParams::default();
        let secrets = HashSet::from(["h&n ter=2?".to_string()]);
        params.add_from(
            "https://a.test/login?user=kim&pw=h%26n+ter%3D2%3F",
            &secrets,
        );
        for (url, shown) in [
            (
                "https://a.test/login?user=kim&pw=h%26n+ter%3D2%3F",
                "https://a.test/login?user=kim&pw=•••",
            ),
            // The server's own way to write it, and elsewhere.
            ("/x?pw=h%26n%20ter%3D2%3F&page=2#pw", "/x?pw=•••&page=2#pw"),
            ("/app#/go?pw=h%26n%20ter%3d2%3f", "/app#/go?pw=•••"),
            // An address inside the address.
            (
                "/error?back=%2Flogin%3Fuser%3Dkim%26pw%3Dh%2526n%2Bter%253D2%253F&n=1",
                "/error?back=%2Flogin%3Fuser%3Dkim%26pw%3D•••&n=1",
            ),
            // Nothing else changes, whatever it looks like.
            ("/x?pw=other&q=a%20b+c&&=&e", "/x?pw=other&q=a%20b+c&&=&e"),
            ("/x?u=%2Fy%3Fa%3D%20b", "/x?u=%2Fy%3Fa%3D%20b"),
        ] {
            assert_eq!(params.hide(url), shown);
        }
    }

    #[test]
    fn a_short_password_hides_no_other_parameter() {
        let params = SecretParams::default();
        params.add([("pin", "1")]);
        assert_eq!(params.hide("/list?page=1&pin=1"), "/list?page=1&pin=•••");
    }
}
