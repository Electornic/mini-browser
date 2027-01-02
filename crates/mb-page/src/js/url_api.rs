// `URL` and `URLSearchParams` (compat round 4 step 2b — d2's Next app dies on
// `URL is not defined`). Parsing, setters and form encoding are the `url`
// crate's WHATWG implementation (`url::quirks` is exactly the URL API's
// getter/setter surface); the JS side keeps the two objects in step:
// `url.search = …` re-reads the params, a params mutation writes the URL's
// query back.

use super::util::Text;
use rquickjs::{Ctx, Result, prelude::Func};
use url::{Url, quirks};

/// [href, origin, protocol, username, password, host, hostname, port,
/// pathname, search, hash] — the order the bootstrap indexes.
pub(super) fn parts(url: &Url) -> Vec<String> {
    vec![
        quirks::href(url).to_string(),
        quirks::origin(url),
        quirks::protocol(url).to_string(),
        quirks::username(url).to_string(),
        quirks::password(url).to_string(),
        quirks::host(url).to_string(),
        quirks::hostname(url).to_string(),
        quirks::port(url).to_string(),
        quirks::pathname(url).to_string(),
        quirks::search(url).to_string(),
        quirks::hash(url).to_string(),
    ]
}

pub(super) fn parse(input: &str, base: Option<&str>) -> Option<Url> {
    match base {
        Some(base) => Url::parse(base).ok()?.join(input).ok(),
        None => Url::parse(input).ok(),
    }
}

/// `href` with one part (`which` — a URL API setter name) set to `value`,
/// as parts; `None` when `href` (or a new `href`) doesn't parse.
pub(super) fn set_part(href: &str, which: &str, value: &str) -> Option<Vec<String>> {
    let mut url = Url::parse(href).ok()?;
    match which {
        "href" => url = Url::parse(value).ok()?,
        "protocol" => {
            let _ = quirks::set_protocol(&mut url, value);
        }
        "username" => {
            let _ = quirks::set_username(&mut url, value);
        }
        "password" => {
            let _ = quirks::set_password(&mut url, value);
        }
        "host" => {
            let _ = quirks::set_host(&mut url, value);
        }
        "hostname" => {
            let _ = quirks::set_hostname(&mut url, value);
        }
        "port" => {
            let _ = quirks::set_port(&mut url, value);
        }
        "pathname" => quirks::set_pathname(&mut url, value),
        "search" => quirks::set_search(&mut url, value),
        "hash" => quirks::set_hash(&mut url, value),
        _ => {}
    }
    Some(parts(&url))
}

pub(super) fn register_url(ctx: &Ctx<'_>) -> Result<()> {
    let globals = ctx.globals();
    globals.set(
        "__mb_url_parse",
        Func::from(
            |Text(input): Text, base: Option<Text>| -> Option<Vec<String>> {
                parse(&input, base.as_ref().map(|Text(base)| base.as_str())).map(|u| parts(&u))
            },
        ),
    )?;
    // Setters never fail the call (the URL API ignores bad values); an
    // `href` that doesn't parse returns None so the bootstrap can throw.
    globals.set(
        "__mb_url_set",
        Func::from(
            |Text(href): Text, Text(which): Text, Text(value): Text| -> Option<Vec<String>> {
                set_part(&href, &which, &value)
            },
        ),
    )?;
    globals.set(
        "__mb_form_parse",
        Func::from(|Text(query): Text| -> Vec<String> {
            url::form_urlencoded::parse(query.as_bytes())
                .flat_map(|(k, v)| [k.into_owned(), v.into_owned()])
                .collect()
        }),
    )?;
    globals.set(
        "__mb_form_serialize",
        Func::from(|flat: Vec<Text>| -> String {
            let mut out = url::form_urlencoded::Serializer::new(String::new());
            for pair in flat.chunks(2) {
                if let [Text(k), Text(v)] = pair {
                    out.append_pair(k, v);
                }
            }
            out.finish()
        }),
    )?;
    ctx.eval::<(), _>(URL_BOOT)
}

const URL_BOOT: &str = include_str!("boot/url_boot.js");
