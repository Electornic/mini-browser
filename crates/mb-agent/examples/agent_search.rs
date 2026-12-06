// Agent scenario "type + Enter" (compat round 7 1a — docs/compat-round7.md):
// the agent opens URL, types TEXT into the field SELECTOR picks and
// presses Enter the way the MCP `type` tool with `submit` does
// (`AgentBrowser::type_text`). Prints where the page asked to go.
//
//   MB_NET_CACHE=$PWD/compat-cache/net MB_NET_CACHE_OFFLINE=1 \
//     cargo run --release -p mb-agent --example agent_search -- \
//       https://www.google.com/ 'textarea[name=q]' abc
//
// Offline the search page itself is not in the cache, so a successful
// submission ends on the error page with the search URL in the address
// bar — the cache miss for `/search?…` is the success signal. Never run
// it without MB_NET_CACHE_OFFLINE=1 (it would visit the real site).
// Approval is `auto`: daum's search lives on another origin, which the
// default (`deny`) refuses — that refusal would hide whether the page
// asked at all.

use std::time::Duration;

use mb_agent::{AgentBrowser, AgentConfig, ApproveMode, ClockMode};
use mb_page::dom::NodeId;

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: agent_search URL SELECTOR TEXT";
    let url = args.next().expect(usage);
    let selector = args.next().expect(usage);
    let text = args.next().expect(usage);
    assert!(
        std::env::var_os("MB_NET_CACHE_OFFLINE").is_some(),
        "run offline: MB_NET_CACHE=… MB_NET_CACHE_OFFLINE=1"
    );

    let mut browser = AgentBrowser::new(AgentConfig {
        system_fonts: true,
        clock: ClockMode::Virtual,
        settle_timeout: Duration::from_secs(20),
        approve: ApproveMode::Auto,
        ..AgentConfig::default()
    });
    browser.navigate(&url).expect("navigate");
    let raw = browser
        .state_mut()
        .js
        .execute(&format!(
            "(function () {{ var el = document.querySelector({selector:?}); return el ? el._nodeId : -1; }})()"
        ))
        .expect("find the field");
    let raw: i64 = raw.parse().expect("a node id");
    assert!(raw >= 0, "no element matches {selector}");
    let field = NodeId::from_raw(raw as u32);
    let before = browser.state().address_input.clone();
    let result = browser.type_text(field, &text, true, true);
    let state = browser.state();
    println!("page:        {before}");
    match &result {
        Ok(observation) => println!(
            "after:       {}",
            observation.to_text().lines().next().unwrap_or_default()
        ),
        Err(error) => println!("after:       error {error:?}"),
    }
    println!("address bar: {}", state.address_input);
    let submitted = state.address_input != before;
    println!(
        "verdict:     {}",
        if submitted {
            "search request issued"
        } else {
            "no request"
        }
    );
}
