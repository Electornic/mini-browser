//! What a popup gives back to the page that opened it (docs/tabs.md "팝업이
//! 결과를 돌려주는 길"): `window.opener`, `postMessage`, `window.close()` and
//! `window.name`.

use super::*;

/// Opens `url` in a popup called `pop` at a press, and keeps what it hears.
fn opener(url: &str) -> String {
    format!(
        "<p><button id=o>open</button></p><script>\
         window.heard = [];\
         window.addEventListener('message', e => heard.push(e));\
         document.getElementById('o').onclick = () => {{ window.w = window.open('{url}', 'pop') }}\
         </script>"
    )
}

impl Shell {
    fn console(&mut self) -> String {
        let lines = self.tabs.front_mut().js.take_console_messages();
        let lines: Vec<String> = lines.into_iter().map(|line| line.text).collect();
        lines.join("\n")
    }

    /// A frame at the same time as the last.
    fn frame_now(&mut self) {
        self.clock_ms -= 1000;
        self.frame();
    }

    /// Frames at that time until all that was said is heard. (How far one frame
    /// gets depends on the machine.)
    fn frames_now(&mut self) {
        for _ in 0..50 {
            self.frame_now();
            if !self.tabs.has_messages() {
                return;
            }
        }
        panic!("still talking");
    }
}

#[test]
fn a_popup_gives_its_result_back_and_closes() {
    let other = site(&[(
        "login",
        "",
        "<p><button id=ok>sign in</button></p><script>\
         document.getElementById('ok').onclick = () => {\
           opener.postMessage({ token: 't', n: [1, null, 'é\\u2028'], no: undefined }, '*');\
           window.close(); window.after = window.closed }</script>",
    )]);
    let site = site(&[("a", "", &opener(&format!("{}/login", other.base)))]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    assert_eq!(shell.shown(), "a [login]");
    assert_eq!(shell.js("'' + (opener === opener.self)"), "true");
    shell.click("sign in");
    assert_eq!(shell.shown(), "[a]");
    assert_eq!(
        shell.js("const [{ data, source, isTrusted }] = heard;\
             [heard.length, data.token, data.n[1], data.n[2] === 'é\\u2028', 'no' in data,\
              source === w, isTrusted].join()"),
        "1,t,,true,false,true,true"
    );
    assert_eq!(shell.js("heard[0].origin"), other.base);
    assert_eq!(shell.js("w.closed && heard[0].source.closed"), "true");
}

#[test]
fn a_message_goes_there_and_back_at_once() {
    let popup = "<script>window.heard = [];\
         onmessage = e => { heard.push(e.data); e.source.postMessage('thanks', e.origin) };\
         opener.postMessage('ready', location.origin)</script>";
    let page = "<p><button id=o>open</button></p><script>\
         window.heard = [];\
         onmessage = e => { heard.push(e.data); if (e.data == 'ready') w.postMessage('go', '/') };\
         document.getElementById('o').onclick = () => { window.w = window.open('/pop') }</script>";
    let site = site(&[("a", "", page), ("pop", "", popup)]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.frames_now();
    assert_eq!(shell.js("heard.join()"), "go");
    // The page behind has heard the rest without waiting for its second.
    shell.js("heard.length = 0; opener.postMessage('ready', '*')");
    shell.frames_now();
    assert_eq!(shell.js("heard.join()"), "go");
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.js("heard.join()"), "ready,thanks,ready,thanks");
}

#[test]
fn a_message_is_only_for_the_origin_it_names() {
    let other = site(&[("pop", "", "")]);
    let site = site(&[("a", "", &opener(&format!("{}/pop", other.base)))]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.js("opener.postMessage('secret', location.origin)");
    shell.js("opener.postMessage('secret', '/')");
    let here = format!("opener.postMessage('yours', '{}/any?path')", site.base);
    shell.js(&here);
    shell.frame();
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.js("heard.map(e => e.data).join()"), "yours");
    let dropped = format!(
        "A message for {} was dropped: {} is there.",
        other.base, site.base
    );
    assert_eq!(shell.console(), format!("{dropped}\n{dropped}"));
}

#[test]
fn only_what_a_page_ties_to_itself_has_an_opener() {
    let site = site(&[
        (
            "a",
            "",
            "<p><a href=/b target=_blank>plain</a></p>\
             <p><a href=/b target=_blank rel=opener>tied</a></p>\
             <p><a href=/b target=named>named</a></p>\
             <p><a href=/b target=named2 rel=noopener>apart</a></p>\
             <p><button id=o>open</button></p><p><button id=n>open none</button></p><script>\
             document.getElementById('o').onclick = () => { window.open('/b') };\
             document.getElementById('n').onclick = () => { window.open('/b', '', 'noopener') };\
             </script>",
        ),
        ("b", "", ""),
    ]);
    for (link, has) in [
        ("plain", "null"),
        ("tied", "object"),
        ("named", "object"),
        ("apart", "null"),
        ("open", "object"),
        ("open none", "null"),
    ] {
        let mut shell = Shell::at(&site, "a");
        shell.click(link);
        assert_eq!(shell.shown(), "a [b]", "{link}");
        let kind = "opener === null ? 'null' : typeof opener";
        assert_eq!(shell.js(kind), has, "{link}");
        // A page opened each, so each may close itself.
        shell.js("window.close()");
        shell.frame();
        assert_eq!(shell.shown(), "[a]", "{link}");
    }
    // The person opened this one.
    let mut shell = Shell::at(&site, "a");
    let command_held = true;
    let with = WindowInput {
        command_held,
        ..WindowInput::default()
    };
    shell.click_with("named", with);
    shell.key(TabKey::Nth(2));
    assert_eq!(shell.js("'' + opener"), "null");
    shell.js("window.close()");
    shell.frame();
    assert_eq!(shell.shown(), "a [b]");
    assert_eq!(
        shell.console(),
        "Scripts may close only the windows that were opened by them."
    );
}

#[test]
fn a_popup_does_not_move_the_page_that_opened_it() {
    let site = site(&[("a", "", &opener("/b")), ("b", "", ""), ("fake", "", "")]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    for script in [
        "opener.location = '/fake'",
        "opener.location.href = '/fake'",
        "opener.location.replace('/fake')",
        "opener.location.reload()",
    ] {
        shell.js(script);
        assert_eq!(
            shell.console(),
            "Blocked a page from changing the address of a window it did not open.",
            "{script}"
        );
    }
    shell.js("opener.close()");
    shell.settle();
    assert_eq!(shell.shown(), "a [b]");
    assert_eq!(shell.js("'' + opener.closed"), "false");
    // Cut from there, or here.
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.js("'' + (w.opener === window)"), "true");
    shell.js("w.opener = null");
    assert_eq!(shell.js("'' + w.opener"), "null");
    shell.key(TabKey::Nth(2));
    assert_eq!(shell.js("'' + opener"), "null");
    // Whatever else it is set to it keeps.
    assert_eq!(shell.js("opener = 5; '' + opener"), "5");
}

#[test]
fn an_opener_that_closed_is_none() {
    let site = site(&[("a", "", &opener("/b")), ("b", "", "")]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.js("window.was = opener");
    shell.key(TabKey::Nth(1));
    shell.key(TabKey::Close);
    assert_eq!(shell.shown(), "[b]");
    assert_eq!(shell.js("[opener, was.closed].join()"), ",true");
    // Nobody hears it, and nothing is said about it.
    shell.js("was.postMessage('x', '*')");
    shell.frame();
    assert_eq!(shell.console(), "");
}

#[test]
fn a_window_that_named_itself_is_found_by_that() {
    let other = site(&[("c", "", "")]);
    let form = "<form action=/done target=shop id=f></form><p><button id=g>go</button></p>\
         <script>document.getElementById('g').onclick = () => {\
           document.getElementById('f').submit(); window.close() }</script>";
    let site = site(&[
        (
            "a",
            "",
            &format!(
                "<p><a href={}/c>away</a></p><p><button id=o>pay</button></p><script>\
                 var name = 'shop';\
                 document.getElementById('o').onclick = () => {{ window.open('/pop') }}</script>",
                other.base
            ),
        ),
        ("pop", "", form),
        ("done", "", ""),
    ]);
    let mut shell = Shell::at(&site, "a");
    assert_eq!(shell.js("name + window.name"), "shopshop");
    shell.click("pay");
    // As card payments end: a form into the page that began it.
    shell.click("go");
    shell.wait_for("[done]");
    assert_eq!(shell.js("name"), "shop");
    // Another site reads none of it.
    shell.go(&format!("{}/c", other.base));
    assert_eq!(shell.js("'<' + name + '>'"), "<>");
}

#[test]
fn what_a_message_can_hold_has_an_end() {
    let site = site(&[("a", "", &opener("/b")), ("b", "", "")]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    let thrown = |shell: &mut Shell, script: &str| {
        shell.js(&format!("try {{ {script}; '' }} catch (e) {{ e.name }}"))
    };
    for (script, name) in [
        ("opener.postMessage()", "TypeError"),
        ("opener.postMessage(1, 'nowhere')", "SyntaxError"),
        ("opener.postMessage(() => 1, '*')", "DataCloneError"),
        ("opener.postMessage(1, { targetOrigin: '*' })", ""),
        ("opener.postMessage(undefined)", ""),
    ] {
        assert_eq!(thrown(&mut shell, script), name, "{script}");
    }
    assert_eq!(shell.console(), "");
    for held in [
        "new Map",
        "{ at: new Date }",
        "[1n]",
        "(() => { const a = []; a[0] = a; return a })()",
    ] {
        shell.js(&format!("opener.postMessage({held}, '*')"));
        assert_eq!(
            shell.console(),
            "A message to another window was not sent: it holds more than JSON can.",
            "{held}"
        );
    }
    // (The second and third hold little, and would fill the memory.)
    for long in [
        "'x'.repeat(1 << 20)",
        "(() => { let v = [1]; for (let i = 0; i < 40; i++) v = [v, v]; return v })()",
        "new Array(4e9)",
        "{ ['x'.repeat(1 << 20)]: 1 }",
    ] {
        shell.js(&format!("opener.postMessage({long}, '*')"));
        assert_eq!(
            shell.console(),
            "A message to another window was not sent: it is over 1 MB.",
            "{long}"
        );
    }
    // (Two wait already.)
    shell.js("for (let i = 0; i < 100; i++) opener.postMessage(i, '*')");
    let full = "A message to another window was not sent: 100 others wait for that window.";
    assert_eq!(shell.console(), format!("{full}\n{full}"));
    shell.frame();
    shell.key(TabKey::Nth(1));
    let heard = "[heard.length, heard[0].data, '' + heard[1].data, heard[99].data].join()";
    assert_eq!(shell.js(heard), "100,1,undefined,97");
}

#[test]
fn pages_that_answer_each_other_forever_wait_for_the_next_second() {
    let answer = "<script>window.n = 0; onmessage = e => { n++; e.source.postMessage(0, '*') }";
    let page = "document.getElementById('o').onclick = () => { window.open('/b') }</script>";
    let site = site(&[
        (
            "a",
            "",
            &format!("<p><button id=o>open</button></p>{answer};{page}"),
        ),
        ("b", "", &format!("{answer}</script>")),
    ]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.js("opener.postMessage(0, '*')");
    // Eight times there and back. (In more frames, if they take too long.)
    let hear = |shell: &mut Shell, times: usize| {
        shell.frame();
        for _ in 0..times {
            shell.frame_now();
        }
        assert_eq!(shell.js("n"), times.to_string());
    };
    hear(&mut shell, 8);
    assert_eq!(
        shell.tabs.next_behind(),
        Some(Duration::from_millis(1000 - shell.clock_ms % 1000))
    );
    shell.frame_now();
    assert_eq!(shell.js("n"), "8");
    hear(&mut shell, 16);
}

#[test]
fn a_page_tells_itself_things_as_a_task() {
    let site = site(&[(
        "a",
        "",
        "<script>window.seen = [];\
         onmessage = e => { seen.push(e.data.x, e.source === window, e.origin === location.origin);\
           Promise.resolve().then(() => seen.push('job')) };\
         postMessage({ x: 1 }, '*'); postMessage({ x: 2 }, '/');\
         postMessage({ x: 3 }, 'http://b.test'); seen.push('now')</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    assert_eq!(
        shell.js("seen.join()"),
        "now,1,true,true,job,2,true,true,job"
    );
}

#[test]
fn what_was_said_to_a_page_that_left_is_not_heard_by_the_next() {
    let hears = "<script>window.heard = []; onmessage = e => heard.push(e.data)</script>";
    let page = format!(
        "{hears}<p><button id=o>open</button></p><script>window.name = 'shop';\
         document.getElementById('o').onclick = () => {{ window.open('/pop') }}</script>"
    );
    let pop = "<form id=f action=/b target=shop></form><p>Pop</p>";
    let site = site(&[("a", "", &page), ("b", "", hears), ("pop", "", pop)]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.js("document.getElementById('f').submit()");
    shell.frame_now();
    // (The next page is there, and nothing shows it yet.)
    std::thread::sleep(Duration::from_millis(200));
    shell.js("opener.postMessage('for a', '*')");
    shell.frame();
    shell.frame();
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.js("location.pathname + heard.join()"), "/b");
}

#[test]
fn a_message_is_an_event_like_any_other() {
    let site = site(&[(
        "a",
        "",
        "<script>window.seen = [];\
         onmessage = e => { seen.push(e instanceof MessageEvent, JSON.stringify(e), e.ports.length);\
           if (e.ports[0]) e.ports[0].postMessage('back') };\
         const { port1, port2 } = new MessageChannel();\
         port1.onmessage = e => seen.push(e.data);\
         postMessage('with a port', '*', [port2]);\
         window.name = '\\ud800x'; seen.push(window.name.length)</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.frame();
    assert_eq!(
        shell.js("seen.join().replaceAll('\"', '')"),
        "2,true,{isTrusted:true},1,back"
    );
}

#[test]
fn a_page_that_calls_itself_blank_opens_new_tabs_still() {
    let page = "<script>window.name = '_blank'</script><p><a href=/b target=_blank>link</a></p>\
         <p><button id=o>open</button></p><script>\
         document.getElementById('o').onclick = () => { window.open('/b', '_BLANK') }</script>";
    let site = site(&[("a", "", page), ("b", "", "")]);
    let mut shell = Shell::at(&site, "a");
    shell.click("link");
    assert_eq!(shell.shown(), "a [b]");
    shell.key(TabKey::Nth(1));
    shell.click("open");
    assert_eq!(shell.titles().len(), 3);
}

#[test]
fn a_popup_of_another_site_does_not_cut_its_openers_tie() {
    let third = site(&[("c", "", "<script>opener.opener = null</script>")]);
    let open = |url: &str| {
        format!(
            "<p><button id=o>open</button></p><script>\
             document.getElementById('o').onclick = () => {{ window.w = window.open('{url}') }}\
             </script>"
        )
    };
    let second = site(&[("b", "", &open(&format!("{}/c", third.base)))]);
    let first = site(&[("a", "", &open(&format!("{}/b", second.base)))]);
    let mut shell = Shell::at(&first, "a");
    shell.click("open");
    shell.click("open");
    shell.key(TabKey::Nth(2));
    assert_eq!(shell.js("opener === null"), "false");
    // The one that opened it may.
    shell.key(TabKey::Nth(1));
    shell.js("w.opener = null");
    shell.key(TabKey::Nth(2));
    assert_eq!(shell.js("opener === null"), "true");
}

#[test]
fn the_result_is_heard_before_the_popup_is_seen_closed() {
    // As login libraries do: a timer that takes a closed popup for a refusal.
    let page = "<p><button id=o>open</button></p><script>window.log = [];\
         onmessage = e => log.push(e.data);\
         document.getElementById('o').onclick = () => {\
           const w = window.open('/pop');\
           const t = setInterval(() => {\
             if (w.closed) { log.push('closed'); clearInterval(t) } }, 1) }</script>";
    let site = site(&[("a", "", page), ("pop", "", "")]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.js("setTimeout(() => { opener.postMessage('token', '*'); window.close() }, 20)");
    // Both go behind, the popup first: it has its turn first.
    shell.clock_ms -= 1000;
    shell.key(TabKey::Nth(1));
    shell.clock_ms -= 500;
    shell.key(TabKey::New);
    std::thread::sleep(Duration::from_millis(30));
    for _ in 0..3 {
        shell.frame();
    }
    shell.key(TabKey::Nth(1));
    for _ in 0..100 {
        if shell.js("'' + log.length") == "2" {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
        shell.frame();
    }
    assert_eq!(shell.js("log.join()"), "token,closed");
}

#[test]
fn a_popup_answers_who_opened_it_last() {
    let page = "<p><button id=l>login</button></p><p><button id=m>more</button></p><script>\
         window.heard = []; onmessage = e => heard.push(e.data);\
         document.getElementById('l').onclick = () => { window.open('/login', 'login') };\
         document.getElementById('m').onclick = () => { window.open('/b', 'b') }</script>";
    let popup = "<p><button id=k>ok</button></p><script>\
         document.getElementById('k').onclick = () => {\
           opener.postMessage('token', '*'); window.close() }</script>";
    let site = site(&[("a", "", page), ("b", "", page), ("login", "", popup)]);
    let mut shell = Shell::at(&site, "a");
    shell.click("more");
    shell.key(TabKey::Nth(1));
    shell.click("login");
    // (And it cut the tie to that one.)
    shell.js("opener = null");
    // The other page opens the same window, which is there still.
    shell.key(TabKey::Nth(2));
    shell.click("login");
    assert_eq!(shell.shown(), "a b [login]");
    shell.click("ok");
    assert_eq!(shell.shown(), "a [b]");
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.js("heard.join()"), "");
    // A page does not become its own opener's.
    shell.js("window.name = 'root'");
    shell.key(TabKey::Nth(2));
    assert_eq!(shell.js("heard.join()"), "token");
    shell.js("window.open('', 'root')");
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.js("'' + opener"), "null");
}

#[test]
fn a_page_reaches_no_window_it_is_not_tied_to() {
    // (A link that ties nothing; and the engine's own way to tell a page.)
    let page = "<p><a href=/other target=_blank>open</a></p>\
         <script>window.heard = []; onmessage = e => heard.push(e.data)</script>";
    let other = "<script>window.got = 0;\
         onmessage = e => { got++; e.source.postMessage('forged', '*'); e.source.close() };\
         window.__mb_window_message?.(1, 'https://x.test', '1')\
         </script>";
    let site = site(&[("a", "", page), ("other", "", other)]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.frame();
    assert_eq!(shell.js("'' + opener"), "null");
    shell.key(TabKey::Nth(1));
    assert_eq!(shell.shown(), "[a] other");
    assert_eq!(shell.js("heard.join()"), "");
}

#[test]
fn a_window_is_not_closed_before_the_last_it_said() {
    let page = "<p><button id=o>open</button></p><script>window.log = [];\
         onmessage = async e => { log.push('' + e.data + w.closed); await 0; log.push(w.closed) };\
         document.getElementById('o').onclick = () => { window.w = window.open('/pop') }</script>";
    let site = site(&[("a", "", page), ("pop", "", "")]);
    let mut shell = Shell::at(&site, "a");
    shell.click("open");
    shell.js("opener.postMessage(1, '*'); opener.postMessage(2, '*'); window.close()");
    shell.frame();
    assert_eq!(shell.js("log.join()"), "1false,false,2true,true");
}

#[test]
fn what_a_popup_in_front_heard_and_sent_goes_before_its_opener_closes_it() {
    let page = "<p><button id=o>pay</button></p><script>window.name = 'shop'; let w;\
         onmessage = e => { if (e.data == 'ready') w.postMessage('go', '*'); else w.close() };\
         document.getElementById('o').onclick = () => { w = window.open('/pop', 'pop') }</script>";
    let pop = "<form action=/done target=shop id=f><input name=k value=v></form><script>\
         onmessage = () => { document.getElementById('f').submit();\
           opener.postMessage('done', '*') };\
         opener.postMessage('ready', '*')</script>";
    let site = site(&[("a", "", page), ("pop", "", pop), ("done", "", "")]);
    let mut shell = Shell::at(&site, "a");
    shell.click("pay");
    for _ in 0..40 {
        shell.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(shell.shown(), "[done]");
}

#[test]
fn a_closing_popup_that_asks_again_as_it_sends_ends() {
    // (Its handler presses the form's button, which asks for the next one.)
    let page = "<p><button id=o>pay</button></p><script>window.name = 'shop';\
         document.getElementById('o').onclick = () => window.open('/pop', 'pop')</script>";
    let pop = "<form action=/done target=shop id=f><button id=c>card</button></form><script>\
         const c = document.getElementById('c');\
         document.getElementById('f').onsubmit = () => { c.click(); window.close() }</script>";
    let site = site(&[("a", "", page), ("pop", "", pop), ("done", "", "")]);
    let mut shell = Shell::at(&site, "a");
    shell.click("pay");
    shell.click("card");
    for _ in 0..20 {
        shell.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(shell.shown(), "[done]");
    assert_eq!(site.asked.lock().unwrap().len(), 3);
}

#[test]
fn a_page_tells_itself_things_whatever_it_did_to_its_ports() {
    // (As a script that measures them does; and a port in what is said.)
    let site = site(&[(
        "a",
        "",
        "<script>window.seen = []; const { port1, port2 } = new MessageChannel();\
         port1.onmessage = e => seen.push(e.data);\
         const { postMessage: tell } = MessagePort.prototype;\
         onmessage = e => { const { port } = e.data; seen.push(port === e.ports[0]);\
           tell.call(port, 'back') };\
         MessagePort.prototype.postMessage = () => seen.push('its own');\
         Object.defineProperty(MessagePort.prototype, 'onmessage', { set() {} });\
         postMessage({ port: port2 }, '*', [port2])</script>",
    )]);
    let mut shell = Shell::at(&site, "a");
    shell.frame();
    assert_eq!(shell.js("seen.join()"), "true,back");
}
