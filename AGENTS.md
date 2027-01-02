# AGENTS.md

이 문서는 `/Users/leejun/Desktop/Projects/mini-browser` 이하 전체에 적용된다. 작업하는 에이전트가 layout 을 빨리 파악하고 빌드/테스트/커밋 컨벤션에 맞춰 움직이도록 한다.

## Project Goal

학습용 토이 브라우저 → **에이전트용 브라우저** ([docs/concept.md](docs/concept.md)). 7-crate Cargo workspace (mb-dom / mb-style / mb-render / mb-page / mb-agent / mb-mcp / mb-shell) 위에 mature crate 들 (html5ever, taffy, cosmic-text, tiny-skia, rquickjs, ...) 을 글루로 엮는다. 작업의 무게중심은 "from-scratch 구현" 이 아니라 **글루 + 기능 보강**.

## Workspace Layout

```
[workspace]                                 외부 dep
├── crates/mb-dom      (no I/O, pure data)  html5ever, image, resvg, url
│   - dom              NodeId arena + tombstone subtree
│   - html             html5ever 브릿지 (parse_document / parse_fragment 두 모드)
│   - resource         LoadedImage 데이터 + decode_image (loaders 는 mb-page)
│   - url              Url + NetworkError + parse/resolve/Display
│   - profile          MB_PROFILE 구간 시간
│
├── crates/mb-style    (CSS, no I/O)        cssparser, selectors, precomputed-hash
│   - css              cssparser 기반 stylesheet AST + 토큰 파서 (`css::media` = `@media` 파서·평가, `css::layer` = `@layer` 트리·문서 순위, `css::supports` = `@supports` 조건·평가)
│   - style            cascade + computed values + StyledNode
│   - dom_select       selectors::Element 구현 (matches/closest 진입)
│   - pub(crate) use mb_dom::dom 로 `crate::dom::…` 짧은 경로 보존 (테스트는 `crate::html` 도)
│
├── crates/mb-render   (layout + paint)     cosmic-text, taffy, tiny-skia
│   - layout/          taffy 브릿지 + boundary block/inline/flex/grid/table
│   - canvas2d/        `<canvas>` 2D 비트맵·그리기 상태·경로·칠·그림자·글자 (스크립트 쪽 다리는 mb-page `js/canvas.rs`)
│   - tab_strip        탭 있는 창의 탭 줄: 자리·맞추기(`part_at`)·페인트, 에이전트 탭의 점, 좁은 관전 창의 접은 줄(앞 탭 + 탭 수) (재생 창처럼 탭이 없으면 `chrome` 의 탭 하나)
│   - render/          DisplayList paint commands + tiny-skia + swash (`render/raster/` 별도)
│   - chrome           탭 줄 / 주소창 / 뒤로앞 / 메뉴 페인트 명령 + ChromeExtras (임베더 알약 자리)
│   - palette          디자인 토큰 (역할 색·중립색·글자 폭 헬퍼, LIGHT/DARK 두 벌 + 스레드별 테마) — 크롬과 mb-mcp 오버레이가 공유
│   - view             DocumentView 빌더 + hit-testing (per-frame entry) + `scroll_plan`/`scroll_plan_from`(5차 P2·1c — 스크롤 상자 굴리기 계획, probe 와 클릭이 공유) + `ScrollState`·`apply_scroll`(5차 1c — 요소 스크롤 오프셋, 캐시 밖 프레임 입력; 4b — 페이지 스크롤·뷰포트도 담아 `fixed`/`sticky` 핀을 옮김)
│   - font_system      shared FontSystem + SwashCache OnceLock 슬롯
│   - font_names       `font-family` 목록 → 글자마다 쓸 글꼴 (`font_chars` = 파일에 있는 글자)
│   - input            WindowInput 데이터 + edit_line(주소창·대화상자 공용 한 줄 편집) (winit driver 는 mb-shell)
│   - pub(crate) use mb_dom::{dom, resource, url} + mb_style::{css, style} 로 짧은 경로 보존
│
├── crates/mb-page     (page + JS + IO)     rquickjs, ureq, url, selectors, tokio
│   - state/           BrowserState (per-frame loop driver, 거의 모든 모듈 의존)
│                      `Tabs`(창이 쥐는 탭 목록 — `route` 가 탭 줄 클릭·단축키를 떼고 나머지를 앞 탭에, `TabOwner` = 사람/에이전트, 뒤 탭은 `run_behind` 가 `behind.rs` 의 것을 1초에 한 번, 새 탭 링크와 `window.open` 은 페이지가 `new_tabs.rs` 의 `TabRequest` 로 적고 `serve` 가 처리, 탭끼리의 `postMessage` 는 `tabs/messages.rs`, 에이전트는 늘 `beside_agent`(`AgentSide`) = 에이전트 탭들(`t1`… 에이전트가 쓰는 탭 하나, 행동의 프레임은 `agent_frame`) + 관전 창이면 사람 탭)·`Session`(탭이 나눠 쓰는 문서 번호·주인마다 쿠키 통·에이전트 정책·깨우기 훅) — [docs/tabs.md](docs/tabs.md)
│   - js/              rquickjs runtime + DOM/event/timer/fetch/xhr/storage 브릿지 (`dom_api` = 4차 2a 조회·조작·라이브 컬렉션·`attributes`, `traversal` = TreeWalker/NodeIterator)
│   - net              ureq fetch + Url/NetworkError re-export
│   - resource         parallel scoped fetch + LoadedImage re-export
│   - fonts            `@font-face` 규칙 → 물을 파일 → 페이지 글꼴 (스크립트가 더한 것은 `state/fonts.rs`)
│   - navigation       URL → Document 로더 (네트워크 → parse → install)
│   - recent           최근 방문 기록(`recent.tsv`, 사용자 데이터 폴더) — 7차 5단계 시작 화면용, `BrowserState::set_recent_store` 를 부른 쪽(mb-shell)만 남김
│   - async_runtime    OnceLock<tokio::Runtime> — blocking I/O 를 spawn_blocking 으로 위임
│   - pub use mb_dom::{...} + mb_style::{...} + mb_render::{...} 으로 외부에 단일 namespace 노출
│
├── crates/mb-agent    (agent interface)    mb-page 만
│   - index            DOM·layout 한 바퀴 → 문서 순서 / id·label 맵 / NodeId→rect
│   - role             role 판정 + accessible name (accname 축약판)
│   - observation      observe() → Observation → to_text() (trusted/untrusted 블록, changed/console/dialog)
│   - reach            (pub) 클릭이 닿는가: click 이 쓰는 기하(visible_rect·scroll_target·click_point·in_view_centre) + 4차 P2 `obs_unreachable` 범주 판정(ReachContext::classify) — probe 가 부름. 5차 P2: `scroll_plan`(엔진 `view::scroll_plan` 감싸기)·`Reach::Scrollable`(옛 `clipped` 의 일부)
│   - browser          AgentBrowser — 행동 → 합성 WindowInput(from_agent) → settle → 관찰
│   - window           에이전트의 탭들(`AgentTabs` 는 지금 쓰는 탭으로 통함)과, 관전 창이면 사람 탭들, 앞 탭 프레임·탭 줄 입력
│   - error            AgentError (code / message / hint) — `NotInteractable` 는 사유 열거형(가로챈 요소는 역할·`eN` 만 trusted, 이름과 덮인 링크의 http(s) URL 은 `page_content()` 의 untrusted 블록)
│   - text             페이지 문자열 정규화·따옴표 (위조 방지)
│
├── crates/mb-mcp      (binary [[bin]] mb-mcp)  rmcp 3.x, tokio, hyper, image(png), base64, arboard
│   - main             tokio 스레드 = rmcp stdio 또는 HTTP 서버, 메인 스레드 = 브라우저
│   - cli              --viewport / --start-url / --allow-origin / --approve auto|deny|ask / --clock / --seed / --settle-timeout-ms / --log / --window / --http --port / --theme / --preview(-click/-scale/-menu/-pause/-agent-view/-answer/-sites/-sites-add); 하위 명령 `replay`(--secret·--ignore-text·--preview-steps)·`eval`(--json·--min-success)
│   - http             --http: 127.0.0.1 바인딩, Bearer 토큰·Origin·경로 게이트 → rmcp StreamableHttpService
│   - prompts          서버 instructions + tool 설명 (LLM 이 읽는 텍스트, 영어)
│   - worker           Job 처리, repeat_count, 패닉 시 재생성, 창 모드의 park(승인·넘겨받기·"Your turn" 대기)/answer(넘겨주기 hand back), 거절 영수증·잊기, 일시정지 보관(held)·재개, 런타임 승인 모드, 허용 사이트 편집(목록 밖이 된 카드 → navigation_blocked), 기록 켜기/끄기, 마지막 받은 관찰(seen)
│   - server           #[tool_router] tool 12개(5차 1b `hover`, 탭 5b `tabs` 포함) → worker::Request, 결과 → CallToolResult
│   - window_mode      --window: 메인 스레드 winit 루프 + 프레임마다 Job 처리, ⋮ 메뉴·"What the agent sees" 뷰어·"Allowed sites" 대화상자(모달, 칸이 모든 키)·패널/좁은 창 바·시트(route_panel_input) 입력 라우팅, --preview PNG
│   - session_log      --log: 세션 로그(JSONL) 기록 형식 — target·결과 요소 목록·redact (⋮ 메뉴 Record 도 같은 코드, 기본 폴더 mb-runs/)
│   - replay           mb-mcp replay FILE: Replayer(한 단계씩) — worker::execute 로 결정적 재생 + 회귀 지점 diff
│   - replay_window    replay --window: 단계별 재생 뷰 (Next/Back/Run all/Restart), --preview PNG
│   - eval             mb-mcp eval SCENARIO LOGS: 시나리오 판정 + 성공률·에러·실패 지점·안전 위반 집계 (에이전트는 안 돌림)
│   - overlay          ID 배지·대상 테두리·크롬 알약(Pill, REC)·에이전트 패널·카드(승인·Your turn·거절 영수증 등)·좁은 창 바(agent_bar)·시트(sheet)·⋮ 메뉴·관찰 뷰어(agent_view)·허용 사이트(allowed_sites)·재생 패널 (DisplayCommand 순수 함수, palette 색)
│
└── crates/mb-shell    (lib + [[bin]] mb-shell)  anyhow, softbuffer, winit
    - lib.rs           pub mod window — mb-mcp --window 도 같은 창 코드를 씀
    - main.rs          진입점 — load_initial_state → window::run_tabs(closure): Tabs::route → 앞 탭 한 프레임
    - window.rs        winit 이벤트 루프 + softbuffer 프레임 출력 (run = Escape 로 종료, run_tabs = Escape 를 입력으로 + 탭 단축키·입력 순서까지)
```

각 crate 는 위에 있는 crate 에만 의존한다 — 예외 하나: mb-mcp 는 mb-shell(lib, `--window` 창 코드)에도 의존. 순환 dep 없음.

### 크레이트 이름 대응 (5.5차, 2026-12-06)

옛 문서(compat-round3·4·5·survey)와 커밋 메시지는 옛 이름을 쓴다 — 고치지 않는다([compat-round5.5.md D1·D2](docs/compat-round5.5.md#d1-크레이트-이름경계)).

| 옛 | 새 |
|---|---|
| `mb-engine` (`mb_engine::`) | `mb-render` (`mb_render::`) |
| `mb-runtime` (`mb_runtime::`) | `mb-page` (`mb_page::`) |
| `mb-dom` 의 `css`·`style`·`dom_select` (`crates/mb-dom/src/{css,style}/`, `dom_select.rs`, `tests/var_depth.rs`, `examples/css_diag.rs`) | `mb-style` (`mb_style::`) |
| `mb-dom` 의 `dom`·`html`·`url`·`resource`·`profile` | 그대로 |

바이너리·예제·테스트 대상 이름(`mb-mcp`·`mb-shell`·`compat_probe`·`survey_cache`·`main_tests`·`fuzz_layout`·`actions`)은 그대로(D3).

## Build / Test / Lint Commands

```sh
# 빠른 빌드 체크
cargo build --workspace 2>&1 | tail -10

# 테스트
cargo test --workspace 2>&1 | grep "test result"

# mb-mcp: 실제 바이너리 e2e (JSON-RPC over stdio / HTTP) + release 빌드
cargo test -p mb-mcp --test e2e
cargo test -p mb-mcp --test http
cargo test -p mb-mcp --test replay   # --log 기록 → mb-mcp replay
# 평가: 시나리오를 claude -p 로 N번 (사용자 터미널) → mb-mcp eval 집계
scripts/eval-run.sh eval/scenarios/todo-add.json 5
cargo build --release -p mb-mcp      # → target/release/mb-mcp (claude mcp add 대상)
# 관전 창 한 프레임을 PNG 로 (GUI 없이 오버레이 확인)
./target/debug/mb-mcp --start-url http://127.0.0.1:8765/ --preview-click e31 --preview /tmp/frame.png

# mb-agent 관찰 골든 (의도한 변경이면 UPDATE_GOLDEN=1 로 갱신 후 diff 를 눈으로 확인)
cargo test -p mb-agent --test golden
UPDATE_GOLDEN=1 cargo test -p mb-agent --test golden

# 통합 테스트만
cargo test --test main_tests -p mb-page
cargo test --test html_tests -p mb-page

# 린트 + 포맷
cargo clippy --workspace --all-targets
cargo fmt --all

# 8차 합성 벤치 — 속성 변경 프레임이 어느 길로 뷰를 얻는지·패스별 시간 (클라우드에서도 돎)
# MB_VIEW_DIFF=1 = 다시 지은 것이 무엇을 바꿨나, MB_INCREMENTAL_CHECK=1 = 빠른 길을 전체와 비교
# 9차 레이아웃 캐시(layout::reuse)는 기본 켜짐 — MB_LAYOUT_REUSE=0 이면 꺼짐(켜짐과 꺼짐을 비교할 때)
cargo run --release -p mb-shell --example restyle_bench -- toc toc-paint search

# 커밋 전 검증 (테스트 + 이름 목록 비교 + clippy -D warnings + fmt --check + compat-cache 추적 0; --corpus 면 오프라인 코퍼스 비교)
# 결과는 compat-cache/verify/<라벨>-*. 7차 방식: 앞 라벨을 기준으로, 새 테스트만 더해졌으면 --added-tests
scripts/verify.sh <라벨> --base <앞 라벨> --corpus-base <앞 라벨> --added-tests --base-columns --corpus
```

<<<<<<< HEAD
테스트 baseline 은 **3228** (workspace 합계 — 2027-01-02 긴 얼룩무늬 표·큰 그림·느린 그림 하나의 속도 +6; 그 앞 3222 은 2027-01-02 `scale(0)` 상자는 눌리지 않음·루트 글자 크기를 한 번만 셈·`toLocaleString` 의 쉼표; 그 앞 3219 은 2027-01-02 주소 안의 주소·검색 폼의 쿼리·새 문서의 초점과 글쇠·쿠키 날짜의 한글; 그 앞 3215 은 2027-01-01 `onclick` 의 `return false`·꺼진 `fieldset`·표 안에 넣는 HTML·이벤트 시각; 그 앞 3210 은 2027-01-01 끝나지 않는 스크립트를 멈추고 JS 메모리와 네트워크 기다리기에 상한; 그 앞 3204 은 2027-01-01 겹겹이 든 템플릿·살아 있는 `childNodes`·접속 하나가 실패해도 서버는 이어 감; 그 앞 3200 은 2027-01-01 비밀번호 칸이었던 칸과 주소에 실려 나간 비밀번호를 계속 가림·느린 프레임 사이의 글쇠 순서; 그 앞 3191 은 2027-01-01 격자 칸을 채우는 단추의 글은 칸의 폭에 맞춤; 그 앞 3190 은 2027-01-01 CSS 몇 줄로 창이 멈추거나 꺼지던 여섯 길; 그 앞 3184 은 2027-01-01 SVG 가 이 컴퓨터의 파일을 못 읽음·승인 카드가 사이트를 안 자름·에이전트의 뒤로도 허용 사이트를 봄; 그 앞 3181(3169 로 적혀 있었음)은 2027-01-01 flex·grid 상자인 링크를 div 처럼 놓음; 그 앞 3169 는 2026-12-27 팝업이 결과를 원래 탭에 돌려줌; 그 앞 3105 는 2026-12-27 홀로 뜨는 승인 카드와 주소 맡기기; 그 앞 3016(3009 로 적혀 있었음)은 2026-12-27 `:not(.a .b:active)` 의 `.b` 쪽과 링크의 다른 주소는 닿는 곳만 다시 스타일; 그 앞 3006(3003 으로 적혀 있었음)은 2026-12-26 에이전트가 탭을 여러 개 씀; 그 앞 2802 는 2026-12-26 옛 배치의 플렉스도 `end`·`space-around` 같은 맞춤 말과 `row-reverse` 를 읽음; 그 앞 2792 는 2026-12-26 눌림과 초점이 옮긴 것도 부분 스타일; 그 앞 2787 은 2026-12-23 내용에 맞춘 폭은 줄 앞뒤의 접히는 공백을 세지 않음(WPT `wpt-shrink`); 그 앞 2612 는 2026-12-26 목차 링크를 누른 프레임과, 뒤로 간 뒤 늦게 오는 한글; 그 앞 2605 은 2026-12-26 관전 창에 사람 탭, 사람이 거기 있으면 에이전트는 기다림; 그 앞 2561 은 2026-12-26 새 탭 링크와 `window.open` 이 탭을 엶; 그 앞 2515 는 2026-12-26 뒤로 가면 주소창도 그 페이지의 주소; 그 앞 2514 는 2026-12-26 주소창에 스킴 없이 적은 주소를 엶; 그 앞 2507 은 2026-12-26 `#위치` 링크가 그 자리로 스크롤; 그 앞 2474 는 2026-12-26 뒤에 있는 탭이 1초에 한 번 돎; 그 앞 2459 는 2026-12-24 `woff`·`woff2` 글꼴을 풂; 그 앞 2448 은 2026-12-23 글자마다 글꼴을 고르고 필요한 조각만 받음; 그 앞 2427 은 2026-12-23 승인 카드와 보관한 이동은 늘 짝(덮지 않음·카드 없는 보관 없음·승인 뒤 자동 제출은 카드가 이어서 뜸); 그 앞 2363 은 2026-12-23 엔진이 패닉해도 그 탭만 오류 페이지로; 그 앞 2350 은 2026-12-23 사람 창의 탭(열기·닫기·바꾸기·단축키)과 탭 주인; 그 앞 2327 은 2026-12-23 글꼴 파일을 빠짐없이 받음; 그 앞 2314 는 2026-12-23 글꼴을 이름으로 고름; 그 앞 2303 은 2026-12-23 탭이 나눠 쓰는 것을 `Session` 하나로(문서 번호·쿠키 통·깨우기 훅), 화면 동작 그대로; 그 앞 2300 은 2026-12-23 페이지마다 제 글꼴 묶음; 그 앞 2295 는 2026-12-23 글자를 줄 가운데에(0.1em 위로); 그 앞 2293 은 2026-12-23 정책 게이트가 사람 것으로 치는 것은 누름과 키뿐(지나가거나 멈춘 포인터는 아님); 그 앞 2291 은 2026-12-23 페이지 글꼴을 그 문서보다 먼저 설치; 그 앞 2286 은 2026-12-22 글꼴 이름 진단(`compat_probe` `fonts.txt`, 화면 동작 그대로); 그 앞 2280 은 2026-12-22 늦게 온 답(`fetch`·XHR·넣은 스크립트, 시작 페이지의 그림·이동·프레임)이 창을 깨움; 그 앞 2277 은 2026-12-22 방향이 다른 문단이 한 글에 있어도 패닉하지 않음·패닉 뒤 글꼴 되살림; 그 앞 2269 는 2026-12-22 오류 페이지·시작 페이지를 거쳐도 떠나온 사이트를 기억하는 정책 게이트; 그 앞 2261 은 2026-12-22 iframe 문서 2단계(프레임 안 클릭·입력·이동, Codex 1·2차 포함); 그 앞 2237 은 2026-12-22 iframe 문서 1단계(같은 출처 프레임을 불러와 그리고 읽음, [docs/iframe.md](docs/iframe.md), Codex 1–3차·리뷰 8건 포함); 그 앞 2198 은 2026-12-22 표 칸도 블록 흐름·줄 끝 공백은 매달림(WPT `wpt-table-cells`); 그 앞 2193 는 2026-12-22 float 를 서식 맥락 전체가 봄(WPT `wpt-floats`); 그 앞 2151 은 2026-12-22 10차 grid 여러 줄에 걸친 아이템의 줄 높이 고침(Codex 1–6차 포함); 그 앞 2137 은 2026-12-22 캔버스 2D 가 글자·그림자를 그림; 그 앞 2124 는 2026-12-22 10차 XHR `withCredentials`(값만 지킴, 쿠키는 어느 요청에도 안 실음); 그 앞 2123 은 2026-12-22 페이지 글자의 색 이모지가 제 색으로 나옴; 그 앞 2122 는 2026-12-22 캔버스 2D 가 그림을 그리고 픽셀을 읽고 씀; 그 앞 2110 은 2026-12-22 캔버스 2D 가 도형·경로를 그림(`mb_render::canvas2d` 14·`mb-page` `tests/canvas.rs` 11); 그 앞 2085 는 2026-12-22 10차 classList 반복·URL 반영 고침(`classList` 의 DOMTokenList 읽는 쪽, `src`·`<base href>`·`<form action>` 을 푼 URL 로, Codex 1차 포함); 그 앞 2082 는 2026-12-22 10차 `document.write` 고침(파서가 돌리는 스크립트가 쓴 글을 바로 뒤에 넣고 그 스크립트부터 돌림, Codex 1–5차 포함); 그 앞 2073 은 2026-12-22 `<br>` 줄바꿈(WPT `wpt-br`); 그 앞 2068 은 2026-12-22 10차 custom element 생성 스택을 정의마다 둠; 그 앞 2067 은 2026-12-22 10차 유튜브 프로토타입 고침(DOM 멤버를 `Node`·`Element.prototype` 으로 옮김); 그 앞 2066 은 2026-12-22 10차 트위치 고침(요소의 `load` 는 document 에서 멈춤 — window 로 안 감); 그 앞 2064 는 2026-12-22 10차 유튜브 고침(전역이 `Window.prototype`→`EventTarget.prototype` 을 이음·`AnimationEvent`·`TransitionEvent`); 그 앞 2062 는 2026-12-22 10차 진단: 결과를 버리는 호출 자리에서 멈춘 JS 도 위치를 알림(조사 때만); 그 앞 2061 은 2026-12-22 10차 진단: 정한 중단 확인에서 JS 를 한 번 멈춤(`MB_JS_STOP_AT_CHECK`, 조사 때만, Codex 1차 포함); 그 앞 2059 는 2026-12-22 10차 고침 묶음(`data:` 클래식 스크립트 실행·`CDATASection`·`ProcessingInstruction`·`*AttributeNS`·`document.visibilityState`/`hidden`); 그 앞 2055 는 2026-12-22 10차 진단 도구(`MB_JS_PRELUDE`·`MB_JS_WATCHDOG_MS`, 조사 때만); 그 앞 2053 은 2026-12-21 10차 1단계 작은 빠진 API(`performance.timing`·`MessageChannel`·`classList.replace`·`document.scripts`·`Path2D`·`WebGL…RenderingContext` 이름·`XPathResult`, Codex 1·2차 포함); 그 앞 2046 은 2026-12-21 10차 조사 도구(페이지 스크립트가 부르는 API·미디어/프레임 요소 세기), 2042 는 2026-12-21 WPT 값 파서 세 가지(절대 단위·`font` 줄임·음수 크기 버림), 2035 는 2026-12-21 9차 3단계 속성 조건만 있는 `:hover` 도 그 조건으로 닿을 곳을 좁힘; 그 앞 2033 은 9차 3단계 hover 를 전체 스타일로 보낸 선택자 진단, 2031 은 9차 2단계 C2 레이아웃 캐시 기본 켜기(`MB_LAYOUT_REUSE=0` 으로 끔), 2030 은 9차 2단계 C1″ 반올림 없이 옮긴 상자는 옮긴 횟수에 넣지 않음, 2028 은 9차 2단계 C1′ 레이아웃 캐시가 글꼴을 보고 여러 번 옮긴 상자는 다시 놓음, 2027 은 9차 2단계 C1 블록 흐름 레이아웃 캐시(`MB_LAYOUT_REUSE=1`, Codex 1차 포함), 2022 는 9차 2단계 C0 레이아웃 캐시가 지난 프레임에서 가져올 수 있는 몫 진단, 2019 는 9차 1d′ 지웠다 같은 값으로 되돌린 속성은 바뀜이 아님, 2018 은 9차 1d 전체 스타일로 보낸 속성 이름 진단, 2017 은 9차 1c⁗ `[class*=…]` 같은 class 글 조건은 답이 바뀔 때만 닿음, 2015 는 9차 1c‴ 모든 자손에 닿는 변화가 어느 선택자 때문인지 진단, 2014 는 9차 1c″ 형제만 잇는 선택자는 뒤 형제만 다시 스타일, 2011 은 9차 1a‴ 문서 밖에서 만들고 지우는 트리도 바뀜 기록을 무너뜨리지 않음, 2009 는 9차 1a″ 문서 밖 삽입은 바뀜 기록을 무너뜨리지 않음, 2007 은 9차 1c′ 부분 스타일 걷기가 무엇을 지났는지 진단, 2006 은 9차 1a 빈 조각 삽입은 아무것도 바꾸지 않음, 2004 는 9차 1a′ 바뀜 기록이 왜 불투명해졌는지 진단, 2002 는 9차 1c 카운터가 닿지 않는 부분 스타일은 목록을 걷지 않음(Codex 1차 포함), 1996 은 9차 1b 입력칸 `value` 도 부분 스타일, 1992 는 9차 0b 경계가 왜 없는지 진단, 1990 은 8차 3단계 class 밖 속성 변경(`style`·`data-*`·`aria-*` 등) 부분 스타일, 1985 는 8차 3단계 보완: 카운터 쓰는 생성 내용만 다시 맞춤·쓸모없는 복사 멈춤·스타일 패스 스택 줄임(Codex 1·2차 포함), 1979 는 8차 3단계 부분 스타일(Codex 1·2차 포함), 1962 는 8차 4c 숨은 서브트리 안 변화, 1961 은 8차 4b 부분 레이아웃(Codex 1–7차 포함), 1939 는 `document.images`, 1938 은 8차 4a′ 레이아웃 경계 둘째 규칙, 1937 은 8차 1d′ 지난 뷰를 다른 스레드에서 해제·그림 픽셀 공유, 1936 은 8차 4a 레이아웃 경계 진단(Codex 1·2차 포함), 1932 은 WebP 그림 읽기, 1927 은 8차 1d 지난 트리 해제를 프레임 밖으로, 1926 은 8차 1c 선택자가 안 보는 hover 변화, 1921 은 8차 1b 돌아온 값 건너뛰기, 1916 은 8차 1a 같은 값 쓰기 무시, 1914 는 8차 0단계 측정 정비: 뷰 경로 보고·속성 영향 표·다시 짓기 차이(Codex 1차 포함), 1904 는 `data:` 그림 그리기·`srcset`(Codex 1차 포함), 1890 은 그림 `load` 이벤트·그림의 `opacity`, 1875 는 실사이트 회귀: 그림 한계 폭·페인트 순서·숨은 입력, 1868 은 `width: max-content`·감싸는 세로 플렉스 폭, 1842 은 그림의 원래 크기·비율, 1832 은 레거시 블록 경로의 부모–자식 여백 겹침, 1823 은 줄 앞뒤 공백·`&nbsp;` 처리, 1819 는 `<body onload>` → window 처리기, 1814 는 WPT reftest 러너 0단계: doctype 문서·XHTML 열기). `#[ignore]` 는 퍼저 긴 실행 3개뿐 — 합계에 없음(라이브 QA 진단 `live_qa.rs` 10개·`compat6` 12개는 7차·6차에 모두 뗐다). 수가 바뀐 이력은 [docs/history.md](docs/history.md#테스트-기준선-이력). 작업 중 카운트가 변하면 의도된 건지 확인하고 commit message 에 명시 — 그리고 이 줄을 고치고 `history.md` 에 한 줄을 덧붙인다.
=======
테스트 baseline 은 **3236** (workspace 합계 — 2027-01-02 지난 프레임에서 만든 화면을 무작위로 견주기 +5; 그 앞 3231 은 2027-01-02 선택 상자와 여러 줄 입력칸의 값 +9; 그 앞 3222 은 2027-01-02 `scale(0)` 상자는 눌리지 않음·루트 글자 크기를 한 번만 셈·`toLocaleString` 의 쉼표; 그 앞 3219 은 2027-01-02 주소 안의 주소·검색 폼의 쿼리·새 문서의 초점과 글쇠·쿠키 날짜의 한글; 그 앞 3215 은 2027-01-01 `onclick` 의 `return false`·꺼진 `fieldset`·표 안에 넣는 HTML·이벤트 시각; 그 앞 3210 은 2027-01-01 끝나지 않는 스크립트를 멈추고 JS 메모리와 네트워크 기다리기에 상한; 그 앞 3204 은 2027-01-01 겹겹이 든 템플릿·살아 있는 `childNodes`·접속 하나가 실패해도 서버는 이어 감; 그 앞 3200 은 2027-01-01 비밀번호 칸이었던 칸과 주소에 실려 나간 비밀번호를 계속 가림·느린 프레임 사이의 글쇠 순서; 그 앞 3191 은 2027-01-01 격자 칸을 채우는 단추의 글은 칸의 폭에 맞춤; 그 앞 3190 은 2027-01-01 CSS 몇 줄로 창이 멈추거나 꺼지던 여섯 길; 그 앞 3184 은 2027-01-01 SVG 가 이 컴퓨터의 파일을 못 읽음·승인 카드가 사이트를 안 자름·에이전트의 뒤로도 허용 사이트를 봄; 그 앞 3181(3169 로 적혀 있었음)은 2027-01-01 flex·grid 상자인 링크를 div 처럼 놓음; 그 앞 3169 는 2026-12-27 팝업이 결과를 원래 탭에 돌려줌; 그 앞 3105 는 2026-12-27 홀로 뜨는 승인 카드와 주소 맡기기; 그 앞 3016(3009 로 적혀 있었음)은 2026-12-27 `:not(.a .b:active)` 의 `.b` 쪽과 링크의 다른 주소는 닿는 곳만 다시 스타일; 그 앞 3006(3003 으로 적혀 있었음)은 2026-12-26 에이전트가 탭을 여러 개 씀; 그 앞 2802 는 2026-12-26 옛 배치의 플렉스도 `end`·`space-around` 같은 맞춤 말과 `row-reverse` 를 읽음; 그 앞 2792 는 2026-12-26 눌림과 초점이 옮긴 것도 부분 스타일; 그 앞 2787 은 2026-12-23 내용에 맞춘 폭은 줄 앞뒤의 접히는 공백을 세지 않음(WPT `wpt-shrink`); 그 앞 2612 는 2026-12-26 목차 링크를 누른 프레임과, 뒤로 간 뒤 늦게 오는 한글; 그 앞 2605 은 2026-12-26 관전 창에 사람 탭, 사람이 거기 있으면 에이전트는 기다림; 그 앞 2561 은 2026-12-26 새 탭 링크와 `window.open` 이 탭을 엶; 그 앞 2515 는 2026-12-26 뒤로 가면 주소창도 그 페이지의 주소; 그 앞 2514 는 2026-12-26 주소창에 스킴 없이 적은 주소를 엶; 그 앞 2507 은 2026-12-26 `#위치` 링크가 그 자리로 스크롤; 그 앞 2474 는 2026-12-26 뒤에 있는 탭이 1초에 한 번 돎; 그 앞 2459 는 2026-12-24 `woff`·`woff2` 글꼴을 풂; 그 앞 2448 은 2026-12-23 글자마다 글꼴을 고르고 필요한 조각만 받음; 그 앞 2427 은 2026-12-23 승인 카드와 보관한 이동은 늘 짝(덮지 않음·카드 없는 보관 없음·승인 뒤 자동 제출은 카드가 이어서 뜸); 그 앞 2363 은 2026-12-23 엔진이 패닉해도 그 탭만 오류 페이지로; 그 앞 2350 은 2026-12-23 사람 창의 탭(열기·닫기·바꾸기·단축키)과 탭 주인; 그 앞 2327 은 2026-12-23 글꼴 파일을 빠짐없이 받음; 그 앞 2314 는 2026-12-23 글꼴을 이름으로 고름; 그 앞 2303 은 2026-12-23 탭이 나눠 쓰는 것을 `Session` 하나로(문서 번호·쿠키 통·깨우기 훅), 화면 동작 그대로; 그 앞 2300 은 2026-12-23 페이지마다 제 글꼴 묶음; 그 앞 2295 는 2026-12-23 글자를 줄 가운데에(0.1em 위로); 그 앞 2293 은 2026-12-23 정책 게이트가 사람 것으로 치는 것은 누름과 키뿐(지나가거나 멈춘 포인터는 아님); 그 앞 2291 은 2026-12-23 페이지 글꼴을 그 문서보다 먼저 설치; 그 앞 2286 은 2026-12-22 글꼴 이름 진단(`compat_probe` `fonts.txt`, 화면 동작 그대로); 그 앞 2280 은 2026-12-22 늦게 온 답(`fetch`·XHR·넣은 스크립트, 시작 페이지의 그림·이동·프레임)이 창을 깨움; 그 앞 2277 은 2026-12-22 방향이 다른 문단이 한 글에 있어도 패닉하지 않음·패닉 뒤 글꼴 되살림; 그 앞 2269 는 2026-12-22 오류 페이지·시작 페이지를 거쳐도 떠나온 사이트를 기억하는 정책 게이트; 그 앞 2261 은 2026-12-22 iframe 문서 2단계(프레임 안 클릭·입력·이동, Codex 1·2차 포함); 그 앞 2237 은 2026-12-22 iframe 문서 1단계(같은 출처 프레임을 불러와 그리고 읽음, [docs/iframe.md](docs/iframe.md), Codex 1–3차·리뷰 8건 포함); 그 앞 2198 은 2026-12-22 표 칸도 블록 흐름·줄 끝 공백은 매달림(WPT `wpt-table-cells`); 그 앞 2193 는 2026-12-22 float 를 서식 맥락 전체가 봄(WPT `wpt-floats`); 그 앞 2151 은 2026-12-22 10차 grid 여러 줄에 걸친 아이템의 줄 높이 고침(Codex 1–6차 포함); 그 앞 2137 은 2026-12-22 캔버스 2D 가 글자·그림자를 그림; 그 앞 2124 는 2026-12-22 10차 XHR `withCredentials`(값만 지킴, 쿠키는 어느 요청에도 안 실음); 그 앞 2123 은 2026-12-22 페이지 글자의 색 이모지가 제 색으로 나옴; 그 앞 2122 는 2026-12-22 캔버스 2D 가 그림을 그리고 픽셀을 읽고 씀; 그 앞 2110 은 2026-12-22 캔버스 2D 가 도형·경로를 그림(`mb_render::canvas2d` 14·`mb-page` `tests/canvas.rs` 11); 그 앞 2085 는 2026-12-22 10차 classList 반복·URL 반영 고침(`classList` 의 DOMTokenList 읽는 쪽, `src`·`<base href>`·`<form action>` 을 푼 URL 로, Codex 1차 포함); 그 앞 2082 는 2026-12-22 10차 `document.write` 고침(파서가 돌리는 스크립트가 쓴 글을 바로 뒤에 넣고 그 스크립트부터 돌림, Codex 1–5차 포함); 그 앞 2073 은 2026-12-22 `<br>` 줄바꿈(WPT `wpt-br`); 그 앞 2068 은 2026-12-22 10차 custom element 생성 스택을 정의마다 둠; 그 앞 2067 은 2026-12-22 10차 유튜브 프로토타입 고침(DOM 멤버를 `Node`·`Element.prototype` 으로 옮김); 그 앞 2066 은 2026-12-22 10차 트위치 고침(요소의 `load` 는 document 에서 멈춤 — window 로 안 감); 그 앞 2064 는 2026-12-22 10차 유튜브 고침(전역이 `Window.prototype`→`EventTarget.prototype` 을 이음·`AnimationEvent`·`TransitionEvent`); 그 앞 2062 는 2026-12-22 10차 진단: 결과를 버리는 호출 자리에서 멈춘 JS 도 위치를 알림(조사 때만); 그 앞 2061 은 2026-12-22 10차 진단: 정한 중단 확인에서 JS 를 한 번 멈춤(`MB_JS_STOP_AT_CHECK`, 조사 때만, Codex 1차 포함); 그 앞 2059 는 2026-12-22 10차 고침 묶음(`data:` 클래식 스크립트 실행·`CDATASection`·`ProcessingInstruction`·`*AttributeNS`·`document.visibilityState`/`hidden`); 그 앞 2055 는 2026-12-22 10차 진단 도구(`MB_JS_PRELUDE`·`MB_JS_WATCHDOG_MS`, 조사 때만); 그 앞 2053 은 2026-12-21 10차 1단계 작은 빠진 API(`performance.timing`·`MessageChannel`·`classList.replace`·`document.scripts`·`Path2D`·`WebGL…RenderingContext` 이름·`XPathResult`, Codex 1·2차 포함); 그 앞 2046 은 2026-12-21 10차 조사 도구(페이지 스크립트가 부르는 API·미디어/프레임 요소 세기), 2042 는 2026-12-21 WPT 값 파서 세 가지(절대 단위·`font` 줄임·음수 크기 버림), 2035 는 2026-12-21 9차 3단계 속성 조건만 있는 `:hover` 도 그 조건으로 닿을 곳을 좁힘; 그 앞 2033 은 9차 3단계 hover 를 전체 스타일로 보낸 선택자 진단, 2031 은 9차 2단계 C2 레이아웃 캐시 기본 켜기(`MB_LAYOUT_REUSE=0` 으로 끔), 2030 은 9차 2단계 C1″ 반올림 없이 옮긴 상자는 옮긴 횟수에 넣지 않음, 2028 은 9차 2단계 C1′ 레이아웃 캐시가 글꼴을 보고 여러 번 옮긴 상자는 다시 놓음, 2027 은 9차 2단계 C1 블록 흐름 레이아웃 캐시(`MB_LAYOUT_REUSE=1`, Codex 1차 포함), 2022 는 9차 2단계 C0 레이아웃 캐시가 지난 프레임에서 가져올 수 있는 몫 진단, 2019 는 9차 1d′ 지웠다 같은 값으로 되돌린 속성은 바뀜이 아님, 2018 은 9차 1d 전체 스타일로 보낸 속성 이름 진단, 2017 은 9차 1c⁗ `[class*=…]` 같은 class 글 조건은 답이 바뀔 때만 닿음, 2015 는 9차 1c‴ 모든 자손에 닿는 변화가 어느 선택자 때문인지 진단, 2014 는 9차 1c″ 형제만 잇는 선택자는 뒤 형제만 다시 스타일, 2011 은 9차 1a‴ 문서 밖에서 만들고 지우는 트리도 바뀜 기록을 무너뜨리지 않음, 2009 는 9차 1a″ 문서 밖 삽입은 바뀜 기록을 무너뜨리지 않음, 2007 은 9차 1c′ 부분 스타일 걷기가 무엇을 지났는지 진단, 2006 은 9차 1a 빈 조각 삽입은 아무것도 바꾸지 않음, 2004 는 9차 1a′ 바뀜 기록이 왜 불투명해졌는지 진단, 2002 는 9차 1c 카운터가 닿지 않는 부분 스타일은 목록을 걷지 않음(Codex 1차 포함), 1996 은 9차 1b 입력칸 `value` 도 부분 스타일, 1992 는 9차 0b 경계가 왜 없는지 진단, 1990 은 8차 3단계 class 밖 속성 변경(`style`·`data-*`·`aria-*` 등) 부분 스타일, 1985 는 8차 3단계 보완: 카운터 쓰는 생성 내용만 다시 맞춤·쓸모없는 복사 멈춤·스타일 패스 스택 줄임(Codex 1·2차 포함), 1979 는 8차 3단계 부분 스타일(Codex 1·2차 포함), 1962 는 8차 4c 숨은 서브트리 안 변화, 1961 은 8차 4b 부분 레이아웃(Codex 1–7차 포함), 1939 는 `document.images`, 1938 은 8차 4a′ 레이아웃 경계 둘째 규칙, 1937 은 8차 1d′ 지난 뷰를 다른 스레드에서 해제·그림 픽셀 공유, 1936 은 8차 4a 레이아웃 경계 진단(Codex 1·2차 포함), 1932 은 WebP 그림 읽기, 1927 은 8차 1d 지난 트리 해제를 프레임 밖으로, 1926 은 8차 1c 선택자가 안 보는 hover 변화, 1921 은 8차 1b 돌아온 값 건너뛰기, 1916 은 8차 1a 같은 값 쓰기 무시, 1914 는 8차 0단계 측정 정비: 뷰 경로 보고·속성 영향 표·다시 짓기 차이(Codex 1차 포함), 1904 는 `data:` 그림 그리기·`srcset`(Codex 1차 포함), 1890 은 그림 `load` 이벤트·그림의 `opacity`, 1875 는 실사이트 회귀: 그림 한계 폭·페인트 순서·숨은 입력, 1868 은 `width: max-content`·감싸는 세로 플렉스 폭, 1842 은 그림의 원래 크기·비율, 1832 은 레거시 블록 경로의 부모–자식 여백 겹침, 1823 은 줄 앞뒤 공백·`&nbsp;` 처리, 1819 는 `<body onload>` → window 처리기, 1814 는 WPT reftest 러너 0단계: doctype 문서·XHTML 열기). `#[ignore]` 는 퍼저 긴 실행 3개뿐 — 합계에 없음(라이브 QA 진단 `live_qa.rs` 10개·`compat6` 12개는 7차·6차에 모두 뗐다). 수가 바뀐 이력은 [docs/history.md](docs/history.md#테스트-기준선-이력). 작업 중 카운트가 변하면 의도된 건지 확인하고 commit message 에 명시 — 그리고 이 줄을 고치고 `history.md` 에 한 줄을 덧붙인다.
>>>>>>> origin/main

Rust 1.100.1 핀 (`rust-toolchain.toml` — 5.5차 5b, 2026-12-06; 앞은 1.94.1).

## Hot Paths (자주 만지는 파일들)

| File | Lines | 역할 |
|---|---:|---|
| `crates/mb-page/src/state/mod.rs` | 1,108 | BrowserState 본체 — 타입·핵심 impl·view cache. 프레임 루프 `frame.rs` 593, 스크립트 실행·시트 `scripts.rs` 503, 입력 편집 `editing.rs` 325, 폼 `forms.rs` 214, 부팅 `boot.rs` 285 (+ `events`·`lifecycle`·`pointer`·`policy`·`scroll`·`ime`·`history`·`budget`·`deferred`·`value_repaint`), 테스트 `tests.rs` |
| `crates/mb-render/src/layout/mod.rs` | 417 | 박스 모델 + boundary 알고리즘 진입점 (`layout/absolute.rs`, `layout/properties.rs` 추출), 테스트 `layout/tests/` 12 주제 |
| `crates/mb-render/src/render/mod.rs` | 558 | DisplayCommand 정의 — 페인트 걷기는 `render/display_list.rs` 1,784, rasterizer 는 `render/raster/`, 테스트 `render/tests/` + `render/clip_tests.rs` |
| `crates/mb-render/src/view/mod.rs` | 437 | DocumentView 빌더 — `links` 229·`scroll` 670·`hit` 201·`caret` 262, 테스트 `tests.rs` |
| `crates/mb-style/src/style/mod.rs` | 1,127 | cascade + 상속 + computed values (`style/cascade.rs`, `style/variables.rs` 추출), 테스트 `style/tests/` 14 |
| `crates/mb-style/src/css/mod.rs` | 620 | CSS 토큰 파서 진입 — 시트 `sheet.rs` 273, 선언·값 `declaration.rs` 617 (`css/color.rs`, `css/selector.rs` 추출), 테스트 `css/tests/` 12 |
| `crates/mb-page/src/js/mod.rs` | 949 | rquickjs runtime + 글로벌 등록 — 실행 `exec.rs` 520·링크 작업 `link_tasks.rs` 130·이벤트 `dispatch.rs` 259, 테스트 `js/tests/` 8 |
| `crates/mb-page/src/js/element.rs` | 1,704 | Element/Node prototype 접근자 + DOM mutate 훅 — 부트스트랩 JS 37 개는 `js/boot/*.js`(`include_str!`) |
| `crates/mb-agent/src/browser.rs` | 1,588 | AgentBrowser — 행동 → 합성 입력 → settle → 관찰 |
| `crates/mb-mcp/src/worker/mod.rs` | 1,216 | 브라우저 스레드의 Job 처리 — 도구 실행·에러 `tool.rs` 286, 테스트 `tests.rs` |
| `crates/mb-mcp/src/overlay/mod.rs` | 362 | 오버레이 공통 타입 — `icons`·`badges`·`pill`·`panel` 1,009·`narrow`·`replay`·`menu`·`agent_view`·`sites`, 테스트 `overlay/tests/` |

각 모듈은 `dir/mod.rs` 진입점 + 같은 디렉터리의 sibling 파일로 분할되어 있다. 큰 모듈의 안쪽 테스트는 `dir/tests/`(주제별) 또는 `dir/tests.rs` 에 있다. grep 시 옛 flat 경로 (`state.rs`, `css.rs`, `style.rs`, `view.rs`, `overlay.rs`, `worker.rs`) 는 더 이상 존재하지 않음.

줄 수는 2026-12-12(7차 완료 뒤, `bf09504`) 실제 값.

## Conventions

### 코드 스타일
- 작은 함수 + 좋은 이름 우선, 주석은 *왜* 만 (무엇은 코드가 말함).
- 모든 변경은 cargo fmt 통과. clippy clean.
- 제품 코드의 `unsafe` 는 파일 다섯: `mb-dom/src/resource.rs` `as_bytes_mut`(디코더가 `Vec<u32>` 에 바로 쓰게 하는 바이트 보기, 호환성 3차 R4)와 `mb-page/src/js/modules.rs` `compile`/`compile_pending`(QuickJS FFI 로 모듈을 컴파일하며 `import.meta.url` 을 세움 — 5차 3d, rquickjs 가 평가 전 `import.meta` 를 안 내줌; 리뷰 완료 2026-12-05 — rquickjs 0.14 `Module::declare` 와 같은 컴파일·소유 처리에 `import.meta.url` 만 더함), `mb-page/src/js/canvas.rs`(`putImageData` 가 받은 `ArrayBuffer` 를 읽는 동안만 빌림), `mb-page/src/js/survey_hooks.rs` `keep_stop`(멈춤 오류인지 묻기만 함), `mb-render/src/font_system.rs` `share_system_font_files`(`/System/` 글꼴 파일을 메모리에 매핑). 새로 쓰려면 같은 수준의 안전 근거 주석과 리뷰.
- 새 dep 추가는 의식적으로 — crate 분할의 dep 그래프를 깨지 말 것 (mb-dom·mb-style 에 IO 금지, mb-render 에 네트워크 금지, mb-agent 는 mb-page 만 등).
- 한 crate 안에서 다른 crate 의 데이터 타입을 참조할 때:
  - mb-render 내부에서는 `crate::css::Color` 처럼 짧게 (`pub(crate) use mb_dom::*` 덕분).
  - mb-page 도 동일.
  - 외부 (테스트 / shell) 에서는 `mb_page::*` 또는 `mb_dom::*` 로 명시적으로.

### 테스트
- inline `#[cfg(test)] mod tests` (lib unit) + `tests/*.rs` (integration). 둘 다 baseline 에 포함.
- integration tests 는 mb-page 의 `pub use` re-export 를 통해 모든 surface 에 접근 (`use mb_page::{chrome::..., css, layout, ...}`).
- 새 기능은 가능한 한 unit test 로 커버하고 integration tests 는 cross-cutting 행동 (e.g. 입력 → 화면) 만.

### Commit
- Conventional-commit 형식: `feat(scope): ...` / `refactor(scope): ...` / `chore(scope): ...` / `docs(scope): ...`.
- 한 단위 작업 끝에 cargo test green + clippy clean 확인 후 단일 commit.
- 본문은 *왜* 위주 — 변경의 의도, 트레이드오프, 잔존 이슈.
- Co-Authored-By 트레일러는 자동.
- 파일을 **하나씩** `git add` 한다(`git add -A`·`git add .` 금지 — 사용자의 추적 안 된 파일이 섞이지 않게, [5.5차 검증 프로토콜](docs/compat-round5.5.md)).
- 동영상처럼 큰 작업은 설계 문서를 먼저 써서 사용자에게 보이고, 그다음 코드를 쓴다 — 결정(2026-12-26, 사용자).

### 지킬 것 (사용자 규칙 — [compat-round7.md "지킬 것"](docs/compat-round7.md#지킬-것-6차와-같음) 원문)

실사이트 HTML/CSS/이미지 커밋 금지(공개 저장소) · robots 존중, 봇 차단 우회 금지 · search.naver.com 받지 않음 · 실사이트 방문은 사용자 확인 · 오프라인 실행은 `MB_NET_CACHE_OFFLINE=1` · 로컬 커밋만(푸시는 사용자 승인) · 빌드 중 시간 재지 않음 · 구현은 작업 세션.

## Gotchas / 함정 모음

라이브러리 통합 중 만났던 함정 — 다시 만나지 않도록 기록.

함정 원문은 **`docs/gotchas/<영역>.md`** 에 있다(5.5차 2단계에서 글자 그대로 옮김). 규칙 둘:
- **그 영역을 만지기 전에 해당 `docs/gotchas/<영역>.md` 를 읽는다** — 아래 색인은 어떤 함정이 있는지 보이는 자리일 뿐이다.
- 새 함정은 `docs/gotchas/<영역>.md` 에 소절로 쓰고 아래 색인에 한 줄(제목 + 링크, 짧으면 원문 첫 문장)을 더한다.

**DOM·파서** — [docs/gotchas/dom.md](docs/gotchas/dom.md)

- [테스트 HTML 과 루트](docs/gotchas/dom.md#테스트-html-과-루트) — `html::parse` 는 `<html>`/`<body>` 가 없으면(그리고 doctype 으로 시작하지 않으면) fragment 로 파싱해서 **최상위 형제가 각각 루트**가 되고, 화면에 그리는 건 `roots().last()` 뿐이다.
- [레이아웃 경로 ≠ DOM 경로](docs/gotchas/dom.md#레이아웃-경로--dom-경로) — 레이아웃 트리는 `display:none` 자식(`<head>`, `<script>`, `<style>`)과 공백 텍스트를 뺀다.
- [NodeId 는 문서마다 재사용](docs/gotchas/dom.md#nodeid-는-문서마다-재사용) — 이동·뒤로·새로고침마다 새 `Document` 가 생기고 NodeId 가 0 부터 다시 매겨진다.
- [평탄 트리 — 새 걷기는 `flat_children`/`flat_parent`](docs/gotchas/dom.md#평탄-트리--새-걷기는-flat_childrenflat_parent-호환성-6차-4a4b) — 화면·입력·관찰에 닿는 걷기는 DOM `children`/`parent` 가 아니라 평탄 트리(shadow root·슬롯 배정)를 걷는다. 닫힌 shadow root 는 열린 것처럼(`mode` 만 다름 — 근사).

**CSS·캐스케이드** — [docs/gotchas/css.md](docs/gotchas/css.md)

- [CSS 파서는 조용히 버린다](docs/gotchas/css.md#css-파서는-조용히-버린다)
- [테두리 키와 CSS 전역 키워드](docs/gotchas/css.md#테두리-키와-css-전역-키워드-호환성-3차-1b)
- [`var()` 는 계산값 시점에](docs/gotchas/css.md#var-는-계산값-시점에-호환성-3차-1c) — `--*` 와 `var(` 가 든 값은 `Value::Unparsed { shorthand, raw }`(원문)로 캐스케이드를 지나고, 스타일 패스가 치환 → 재파싱한다(`style/variables.rs`). 소비자 코드는 `Unparsed`·`Var` 를 볼 일이 없다.
- [`@media` 는 평가된다](docs/gotchas/css.md#media-는-평가된다-호환성-3차-21)
- [`calc()` 와 뷰포트 단위](docs/gotchas/css.md#calc-와-뷰포트-단위-호환성-3차-5a)
- [그리드 트랙 목록](docs/gotchas/css.md#그리드-트랙-목록-호환성-3차-5b)
- [`@layer` 순위는 스타일 패스마다 문서 단위로](docs/gotchas/css.md#layer-순위는-스타일-패스마다-문서-단위로-호환성-3차-22)
- [색·별칭·`transform`](docs/gotchas/css.md#색별칭transform-호환성-3차-후속-f2)
- [셀렉터 규칙 색인](docs/gotchas/css.md#셀렉터-규칙-색인-호환성-3차-후속-f4)
- [상태 의사 클래스 = 속성 + 포커스 원인](docs/gotchas/css.md#상태-의사-클래스--속성--포커스-원인-호환성-3차-4b)
- [셀렉터 결합자 중첩 상한](docs/gotchas/css.md#셀렉터-결합자-중첩-상한-호환성-3차-4a)
- [논리 속성과 인라인 SVG](docs/gotchas/css.md#논리-속성과-인라인-svg-호환성-3차-후속-f1)
- [`@supports` 의 "지원" = 렌더링함](docs/gotchas/css.md#supports-의-지원--렌더링함-호환성-3차-23) — 조건은 파싱 때 한 번 평가된다(`css::supports::evaluate` — 뷰포트와 무관). 거짓 블록도 본문은 파싱한다(레이어 순서·보고) — 규칙만 버린다.

**레이아웃** — [docs/gotchas/layout.md](docs/gotchas/layout.md)

- [퍼센트 높이는 확정 포함 블록 높이 기준](docs/gotchas/layout.md#퍼센트-높이는-확정-포함-블록-높이-기준-호환성-3차-1p) — 레이아웃 코드에서 `height`/`min-height`/`max-height` 를 `length_value(node, "height", <폭>)` 로 읽지 말 것 — `definite_height(node)`/`height_value`/`clamp_height`(`layout/properties.rs`)를 쓴다.
- [상자 트리는 레이아웃 입구에서 한 번 손질한다 — `display: contents`·블록을 품은 인라인](docs/gotchas/layout.md#상자-트리는-레이아웃-입구에서-한-번-손질한다--display-contents블록을-품은-인라인-호환성-4차-3a3b)
- [인라인 런은 펼쳐진다](docs/gotchas/layout.md#인라인-런은-펼쳐진다) — 블록 흐름 부모의 연속된 인라인 수준 자식(텍스트·`span`·`label`·`input`·`button`…)은 `inline::group_block_children` 가 런으로 묶어 줄 상자로 배치한다.
- [float 는 블록 서식 맥락의 것](docs/gotchas/layout.md#float-는-블록-서식-맥락의-것-wpt-wpt-floats-2026-12-22) — BFC 를 만드는 상자의 내용은 `floats::with_context` 안에서 배치하고 float 바닥까지 `auto` 높이를 늘린다. 맥락을 안 만드는 블록은 float 를 품지 않는다.
- [공백은 두 군데서 접힌다](docs/gotchas/layout.md#공백은-두-군데서-접힌다-wpt-wpt-whitespace-2026-12-19) — 노드 안은 `collapsed_text`, 노드를 넘는 줄 첫머리·끝·경계 접기는 `line_flow::Packer`. 접히는 공백에 `char::is_whitespace`(`&nbsp;` 포함) 금지 — `layout::is_document_white_space`.
- [생성 콘텐츠 = 이름 + 레이아웃 사본의 상자](docs/gotchas/layout.md#생성-콘텐츠--이름--레이아웃-사본의-상자-호환성-4차-5c-1--5차-4a)
- [float 폭과 줄바꿈](docs/gotchas/layout.md#float-폭과-줄바꿈-호환성-3차-3d)
- [지난 프레임에서 만든 화면 = 처음부터 만든 화면](docs/gotchas/layout.md#지난-프레임에서-만든-화면--처음부터-만든-화면-전수-점검-5번-2027-01-02) — 빠른 길이나 배치를 고치면 무작위 비교(`fuzz_layout` 의 `steps_long`)를 길게 돌린다. fixed 는 부모를 따라가지 않고, 줄 위의 상자는 경계가 아니다.
- [`<canvas>` 는 그림처럼 놓인다](docs/gotchas/layout.md#canvas-는-그림처럼-놓인다-2026-12-22) — 원래 크기 = `width`/`height` 속성인 대체 요소, 안의 대체 글은 스타일 트리에서 빠진다.

**그리기·히트·입력** — [docs/gotchas/paint.md](docs/gotchas/paint.md)

- [숨김은 계산값 셋, 히트는 페인트 순서](docs/gotchas/paint.md#숨김은-계산값-셋-히트는-페인트-순서-호환성-4차-1a1b)
- [둥근 테두리](docs/gotchas/paint.md#둥근-테두리-호환성-3차-후속-f3)
- [overflow 클리핑 = 공용 클립 표](docs/gotchas/paint.md#overflow-클리핑--공용-클립-표-호환성-3차-3단계)
- [푼 그림은 그리는 모양 그대로 든다](docs/gotchas/paint.md#푼-그림은-그리는-모양-그대로-든다-호환성-7차-3f--전수-점검-c20-2027-01-02) — `resource::Pixels` = 알파를 미리 곱한 RGBA, 공유. 그릴 때마다 그림 전체를 걷지 말 것. 인라인 SVG·`mask-image` 그리는 길.
- [캔버스 비트맵은 뷰 캐시 밖의 프레임 입력](docs/gotchas/paint.md#캔버스-비트맵은-뷰-캐시-밖의-프레임-입력-2026-12-22) — 그리기는 문서 revision 을 올리지 않는다. 페이지가 준 좌표를 그대로 `tiny-skia` 에 넘기지 말 것.
- [Font System](docs/gotchas/paint.md#font-system)
- [iframe 은 또 하나의 `BrowserState`](docs/gotchas/paint.md#iframe-은-또-하나의-browserstate-2026-12-22) — 프레임의 NodeId 는 페이지의 것과 겹친다. 프레임의 내용은 표시 목록 캐시 밖에서 `expand_frames` 가 끼운다.

**JS 다리** — [docs/gotchas/js.md](docs/gotchas/js.md)

- [소스에 NUL 바이트를 넣지 말 것](docs/gotchas/js.md#소스에-nul-바이트를-넣지-말-것-옛-elementrs-함정)
- [스크립트가 보는 뷰포트·쿠키](docs/gotchas/js.md#스크립트가-보는-뷰포트쿠키-호환성-4차-2b) — 스크립트는 첫 프레임 **전에** 돈다.
- [커스텀 요소 반응](docs/gotchas/js.md#커스텀-요소-반응-호환성-4차-2c)
- [떼어 낸 노드는 살아 있다](docs/gotchas/js.md#떼어-낸-노드는-살아-있다-호환성-4차-2a-keep) — `removeChild`·`remove()`·`replaceChild`·`replaceWith`·`textContent =` 는 노드를 **떼어 놓기만** 한다(부모 없음, 슬롯은 살아 있음 — 스크립트가 다시 넣을 수 있다.
- [JS 래퍼는 노드마다 하나](docs/gotchas/js.md#js-래퍼는-노드마다-하나) — `__mb_make_element(id)` 는 같은 id 에 항상 같은 객체를 돌려준다 (Preact 가 노드 expando 를 씀). 래퍼에 상태를 달아도 되지만, 문서가 바뀌면 런타임째 버려진다.
- [`childNodes`·`children` 은 살아 있는 목록이다](docs/gotchas/js.md#childnodeschildren-은-살아-있는-목록이다) — 돌면서 옮기거나 지우는 심은 `i++` 로 돌지 말 것.
- [처리기 자리와 꺼진 칸은 한 곳에서](docs/gotchas/js.md#처리기-자리와-꺼진-칸은-한-곳에서-전수-점검-b1b12-2027-01-01) — `handlerSlot`, `Document::is_disabled`.
- [칸의 값과 고른 항목은 한 곳에서](docs/gotchas/js.md#칸의-값과-고른-항목은-한-곳에서-2027-01-02) — `Document::control_value`, `chosen_options`. 속성 `value` 를 직접 읽지 말 것.
- [스크립트 에러 위치](docs/gotchas/js.md#스크립트-에러-위치)
- [부트스트랩 JS 심은 페이지가 바꿀 수 있는 것을 읽지 않는다](docs/gotchas/js.md#부트스트랩-js-심은-페이지가-바꿀-수-있는-것을-읽지-않는다) — 엔진이 JS 로 만든 내장(`queueMicrotask` 등)은 페이지 스크립트와 같은 전역을 공유한다.
- [작은 JS 표면](docs/gotchas/js.md#작은-js-표면-호환성-5차-2단계)
- [MutationObserver 기록은 스크립트 API 층에서](docs/gotchas/js.md#mutationobserver-기록은-스크립트-api-층에서-호환성-6차-2a) — DOM 을 바꾸는 새 스크립트 진입점은 `mutation.rs` 의 `queue_*` + `schedule` 을 부를 것. 엔진 상태 쓰기는 `_state` 쓰개.
- [`focus()`·`blur()`·응답 `headers`](docs/gotchas/js.md#focusblur응답-headers-호환성-6차-2d) — 스크립트 포커스는 활성화 큐로 호스트가 옮김(이벤트는 호출 뒤). 전역 `Headers`·요청 본문(`Blob`·`FormData`·`URLSearchParams`)은 7차 2c.
- [문서 스크립트의 순서](docs/gotchas/js.md#문서-스크립트의-순서-호환성-5차-3a)
- [`<img>` 의 `load`와 상태](docs/gotchas/js.md#img-의-load와-상태-그림-load-이벤트) — 어느 그림(`srcset`/`src`)과 그 키는 `image_source` 하나가 정한다(받기·페인트·레이아웃·스크립트 공용). 새 `<img>` 는 아레나 칸으로 찾고, 이벤트는 `DOMContentLoaded` 뒤·window `load` 앞. 그림의 `opacity` 와 짝.
- [ES 모듈](docs/gotchas/js.md#es-모듈-호환성-5차-3d)
- [rquickjs 기본 eval 은 strict](docs/gotchas/js.md#rquickjs-기본-eval-은-strict) — `EvalOptions::default()` 는 `strict: true` 다.

**네트워크** — [docs/gotchas/network.md](docs/gotchas/network.md)

- [ureq](docs/gotchas/network.md#ureq)
- [주소는 `Url::from_page` 로 푼다](docs/gotchas/network.md#주소는-urlfrom_page-로-푼다) — `contains("://")` 로 완전한 주소인지 가르지 않는다.
- [창의 그림은 몇 번에 나눠 온다](docs/gotchas/network.md#창의-그림은-몇-번에-나눠-온다-전수-점검-b34-2027-01-02)

**에이전트·MCP** — [docs/gotchas/agent.md](docs/gotchas/agent.md)

- [settle 의 두 예산](docs/gotchas/agent.md#settle-의-두-예산) — `AgentBrowser::settle` 은 프레임 상한(`MAX_SETTLE_FRAMES` 600)과 벽시계(`settle_timeout`) 둘로 끝난다.
- [고정 머리글에 덮인 대상](docs/gotchas/agent.md#고정-머리글에-덮인-대상) — 클릭은 덮였을 때만 대상을 가운데로 굴리고, 거기서 눌리는지 먼저 셈한다.

**의존성 버전·크레이트** — [docs/gotchas/deps.md](docs/gotchas/deps.md)

- [Workspace split](docs/gotchas/deps.md#workspace-split)
- [rquickjs](docs/gotchas/deps.md#rquickjs)
- [cssparser 0.38 / selectors 0.43](docs/gotchas/deps.md#cssparser-038--selectors-043)
- [taffy 0.15](docs/gotchas/deps.md#taffy-015)
- [cosmic-text 0.19](docs/gotchas/deps.md#cosmic-text-019) — 글을 넘길 땐 `one_paragraph`, 공유 글꼴을 잡을 땐 `hold`.
- [tiny-skia](docs/gotchas/deps.md#tiny-skia)
- [image 의 그림 형식 = `mb-dom` 기능 목록](docs/gotchas/deps.md#image-의-그림-형식--mb-dom-기능-목록-webp-2026-12-19) — 형식을 더하면 그림 `Accept` 도 맞출 것. WebP 디코더의 작업 버퍼는 `image` 예산 밖이라 `decode_raster` 가 따로 떼어 둔다.
- [release 빌드의 proc-macro 를 strip 하지 말 것](docs/gotchas/deps.md#release-빌드의-proc-macro-를-strip-하지-말-것-xcode-272-55차-3단계) — 깨끗한 `cargo build --release` 가 E0463(`rquickjs_macro`)이면 `Cargo.toml` 의 `[profile.release.build-override] strip = false` 가 빠진 것.

**셸·창·디자인** — [docs/gotchas/shell.md](docs/gotchas/shell.md)

- [창 크기는 CSS px (논리), 버퍼는 물리 픽셀](docs/gotchas/shell.md#창-크기는-css-px-논리-버퍼는-물리-픽셀)
- [winit](docs/gotchas/shell.md#winit) — `mb_shell::window::run` 은 **Escape = 창 종료**다. 탭이 있는 창은 입력을 `Tabs::route` 에 먼저.
- [디자인 토큰](docs/gotchas/shell.md#디자인-토큰)

## Roadmap

- **메인**: [docs/concept.md](docs/concept.md) — 에이전트용 브라우저 (MCP). 로드맵 G0~G5, 결정 기록, 열린 결정이 여기 있다. Phase 를 끝내면 상단 상태 줄 + 로드맵 표 + 결정 기록을 같이 갱신.
- **호환성 트랙**: [docs/spa-roadmap.md](docs/spa-roadmap.md) — SPA 렌더링 Tier 0~3. 에이전트 데모가 깨지는 지점이 나올 때 우선순위를 올린다.
- **호환성 차수**: 3차 완료(2026-11-28, [compat-round3.md](docs/compat-round3.md)) · 4차 완료(2026-11-29, [compat-round4.md](docs/compat-round4.md)) · 5차 완료(2026-12-05, [compat-round5.md](docs/compat-round5.md)) · 5.5차 완료(2026-12-06, 코드 정비·엔진 점검 — 코퍼스 출력 그대로, 빠른 성능 수정 Q2·Q3·Q4′ — [compat-round5.5.md](docs/compat-round5.5.md)) · **6차 완료**(2026-12-06, `r6-final` — DOM 기초·앱 깨우기·카운터·성능·Shadow DOM; 못 맞춤·7차 후보는 [compat-round6.md "판정"](docs/compat-round6.md#판정--r6-final-2026-12-06--6차-완료-사용자-확인-이대로-닫기) 절, 사용자 확인 "이대로 닫기") · **7차 완료**(2026-12-11, `r7-final` — 체감 품질: 시작 URL·폼·웹 데이터 객체·글·배치·그림·성능·시작 화면; 못 맞춤 셋은 8차 후보 — [compat-round7.md "판정"](docs/compat-round7.md#판정--r7-final-2026-12-11--7차-완료-사용자-확인-이대로-닫기), 사용자 확인 "이대로 닫기") · **8차 완료**(2026-12-20, `r8-final` — 바뀐 곳만 다시: 부분 다시 레이아웃·스타일, 지난 트리 해제 비용; enwiki 달성, daum 못 미침 — [compat-round8.md "판정"](docs/compat-round8.md#판정--r8-final-2026-12-20-main-1e534a6-맥북-r8-s3b-창-1280800), 라이브 스모크 통과) · **9차 완료**(2026-12-21, `r9-15` — 코퍼스 전체의 느린 프레임: hani·yna·daum 첫 타 고침, 블록 흐름 레이아웃 캐시 기본 켬(`MB_LAYOUT_REUSE=0` 으로 끔), hover 의 속성 조건 — [compat-round9.md](docs/compat-round9.md#판정--r9-15-2026-12-21-맥북-main-3f2598c); 남은 것은 같은 문서 "남은 것"). 차수마다의 요약은 [docs/history.md](docs/history.md#호환성-차수-요약).

## Agent-track Rules

[concept.md](docs/concept.md) 설계에서 코드 규칙으로 승격된 것들. 어기면 보안·프로토콜이 깨진다.

- **페이지가 쓴 글과 주소는 `page_log!` 로 찍는다**(`mb-page/src/page_log.rs`): stdio 로 띄운 `mb-mcp` 의 stderr 는 에이전트가 받을 수 있어서, 관전 창의 사람 탭 것은 한 줄도 나가면 안 된다([docs/tabs.md](docs/tabs.md#누구의-탭인가)). `eprintln!` 은 페이지의 글이 없는 진단에만 쓴다.
- **stdout 금지**: stdio MCP 에서 stdout 은 JSON-RPC 전용. crate 의 lib·bin 코드에서 `println!`/`print!` 쓰지 말고 `eprintln!` 사용 (examples·tests 는 예외). `mb-agent`/`mb-mcp` 는 `#![deny(clippy::print_stdout)]`.
- **네비게이션 fetch 는 리다이렉트를 직접 따라간다**: 문서 로드는 `navigation::load_remote_document_guarded`(내부적으로 `net::fetch_without_redirects`)를 쓰고 hop 마다 게이트를 묻는다. 네비게이션에 자동 리다이렉트 fetch(`net::fetch` / `fetch_with_request`)를 쓰면 게이트가 첫 URL 만 보게 된다. (서브리소스 — CSS/이미지/스크립트 — 는 이동이 아니라 해당 없음.)
- **이동은 반드시 정책 게이트를 지난다**: 새 이동 경로(`location.href =`, `window.open`, meta refresh 등)를 추가할 때 `navigate` / `navigate_to_href` / `try_submit_form` 과 같은 `policy::check` 를 통과시킨다. 우회 경로를 만들지 말 것.
- **에이전트 전용 DOM 조작 API 금지**: 에이전트 행동은 합성 `WindowInput` 으로만. 편의를 위해 DOM 을 직접 바꾸는 단축로를 만들지 않는다.
- **사람의 조종은 MCP 로 열지 않는다**: 일시정지·재개·승인 모드 변경·기록 켜기/끄기·거절 잊기(`overlay::Control` → `Worker::{pause, resume, set_approve_mode, start_recording, stop_recording, forget_refusal}`), 허용 사이트 편집(`overlay::WindowAction` → `Worker::set_allow_origins`)과 카드 답(`Worker::answer` — Approve·Deny·넘겨받기·hand back)은 창 입력 전용. `worker::Request`·MCP tool 에 대응하는 경로를 만들지 말 것 — 에이전트가 스스로 멈춤을 풀거나 승인을 Allow 로 바꾸거나 자기 기록을 끄거나 사람의 거절을 지우거나 자기 울타리(허용 사이트)를 넓힐 수 있게 된다.
- **사람이 들여다보는 것은 에이전트의 세계를 바꾸지 않는다**: "What the agent sees" 의 Whole page 같은 창 전용 관찰은 `AgentBrowser::full_snapshot`(ID 발급·console/dialog 소비·`changed_by_person` 기준점 이동 없음)만 쓴다. `observe` 를 부르면 에이전트가 안 본 ID 가 유효해진다.
- **`WindowInput::from_agent` 는 mb-agent 만 켠다**: 셸(사람 입력)은 항상 false. 정책 게이트는 이 플래그로 판정 대상을 가른다. 스크립트가 일으킨 이동은 에이전트 것으로 치되, 사람의 탭(`TabOwner::Person` — mb-shell)에서는 사람 것이다. 임베더가 주인을 안 정하면 에이전트 탭이다(더 엄한 쪽).
- **trusted 블록의 `note:` 는 브라우저만 쓴다**: `Observation::notes` 에는 우리가 만든 문장만. 페이지 문자열(이름·텍스트·URL 일부라도)을 넣으면 위조 방지가 깨진다.
- **비밀번호 값은 어디에도 남기지 않는다**: 관찰(길이만)·로그(`<redacted>`)·화면(마스킹). 비밀번호 칸인지는 지금의 `type` 이 아니라 `ElementData::is_secret` 으로 묻고(보기 단추가 바꾼 칸도 비밀번호다), 에이전트나 로그에 나가는 주소는 `Session::hide_secrets` 를 지난다. 에이전트가 입력한 텍스트도 stderr 로그에 남기지 않는다(`worker::Request` 의 Debug 가 가림), URL 로그는 쿼리 제외. 예외는 사용자가 켜는 `--log` 세션 로그뿐 — 재생에 필요해 텍스트를 남기되 비밀번호 칸 입력은 `<redacted>`, 값은 재생 때 `--secret` 으로만.
- **재생은 MCP 와 같은 경로**: `replay` 는 `worker::execute` 를 그대로 쓴다. 재생 전용 단축 행동을 만들지 말 것 (사람 행동 재현 `fill_as_person` 만 예외 — 사람 경로 입력).
- **ID 는 관찰만 발급한다**: `AgentBrowser` 의 발급 집합(`issued`)에 넣는 건 관찰을 돌려줄 때뿐. 다른 경로(wait_for 등)가 ID 를 유효하게 만들면 stale 가드가 무너진다.
- **HTTP 는 127.0.0.1 + 토큰 + Origin 거절**: `--http` 의 모든 요청은 `http::gate`(경로·Origin·Bearer)와 rmcp `allowed_hosts`(Host)를 지난다. 외부 인터페이스 바인딩·토큰 없는 경로·Origin 허용을 만들지 말 것. 토큰 원문은 실행 시 stderr 한 번과 클립보드에만 — 화면·`Debug`·타임라인에는 가린 형태로.
- **`panic = "abort"` 로 바꾸지 말 것**: 엔진 패닉 복구(`mb-mcp` 의 `execute_guarded`, 사람 창의 `Tabs::frame`)가 unwind 에 의존한다.
- **브라우저는 결정적이어야 한다**: 관찰·행동·정책 출력에 `HashMap` 순회 순서, 벽시계, 비시드 난수가 새어 나가면 안 된다. 시간은 엔진 시계(`ClockSource`)만, 순서는 문서 순서로. 비결정성은 LLM 판단에만 허용 ([concept.md#결정성](docs/concept.md#결정성)). **명시적 예외 둘**: 끝나지 않는 스크립트를 멈추는 것은 벽시계다(`js/limits.rs` — 그런 페이지에는 같아야 할 결과가 없다). `[mb-budget]` 워치독(`state/budget.rs`)이 스타일+레이아웃 시간을 벽시계로 재지만 결과는 stderr 한 줄뿐 — 관찰·행동·정책·세션 로그엔 절대 안 들어간다(리뷰 체크 항목).

## Robustness Rules

[compat-round3.md 0.1](docs/compat-round3.md#01-불변식을-규칙으로) 에서 승격. 2차 실사이트 조사에서 에이전트를 막은 버그는 세 종류였다 — 이동 전체 실패, 패닉, 끝없는 시간. 페이지 HTML·CSS·JS·이미지 바이트·속성 값은 전부 **신뢰할 수 없는 입력**이다.

1. **하위 리소스·요소 하나가 이동 전체를 실패시키지 않는다.** 문서 로드가 실패할 수 있는 건 문서 응답 자체(네트워크 에러, 상태 코드, 지원 안 하는 Content-Type, 인코딩)뿐. CSS·스크립트·이미지·폰트·파비콘·속성 값 하나의 실패는 그 리소스만 건너뛴다. 코드 규칙: `resource.rs` 의 수집·로드 함수는 `Result` 가 아니라 `Vec`/`HashMap` 을 돌려준다(0a 에서 시그니처를 바꿈) — `?` 로 `ResourceError` 를 다시 올리지 말 것. 속성은 `resolve_attr` 로(없음·빈 값·해석 실패 = 건너뜀).
2. **어떤 입력에도 패닉하지 않는다.** 레이아웃·스타일·페인트·파서에서 인덱싱은 `get()`, 정수 나눗셈은 0 검사, `unwrap()`/`expect()` 는 불변식이 코드로 보장될 때만 — 그 자리에 이유를 주석으로. 자주 밟는 것: **문자열을 바이트 인덱스로 자르기**(`&s[0..2]`, `s.len() == 3` 후 슬라이스 — 멀티바이트 글자 한가운데서 패닉; 먼저 `is_ascii()` 또는 `char_indices`), **페이지가 주는 개수로 할당**(`colspan`, `grid-row: 2000000000`, `span N` — HTML/브라우저 상한으로 자를 것: colspan 1000, 그리드 줄 1000), 덧셈 오버플로(debug 에서 패닉). 0c 퍼저로 정한 상한: 계산된 길이·수 ±33,554,431px(`style::MAX_CSS_LENGTH`, Blink `LayoutUnit`)와 `layout_tree` 출력 포화(비유한 좌표 금지), DOM 깊이 256(`dom::MAX_DOM_DEPTH` — 붙은 트리든 떼어 낸 트리든; 파서·`innerHTML` 은 더 깊은 내용을 형제로 **평탄화**, 스크립트 변경(`append_child`·`insert_before`·`replace_child`·`replace_with_text`)은 `TreeError::TooDeep` 로 **거절**·고리는 `TreeError::Cycle` — 새 변경 경로는 이 메서드들을 지나게 하고, 떼어 내기 전에 `check_insert`; 재귀 패스의 스택 넘침은 **abort** 라 `catch_unwind` 로 못 막는다), SVG 래스터 긴 변 4096·요소 깊이 256·내용 범위 ±1e6px·격리 층 넓이 합, 래스터 글자 크기 2048, `@media`·`@layer`·`@supports` 중첩(합산)·쿼리·`@supports` 조건 괄호 깊이·레이어 이름 조각 수 32(`css::media::MAX_MEDIA_NESTING` — 넘으면 블록 규칙 버림 / unknown / 이름 무효), 값 안 블록·함수·`var()` 폴백 중첩과 커스텀 속성 사슬 32(`css::MAX_VAR_NESTING` — 파싱 때 넘으면 선언 버림, 치환 때 넘으면 IACVT; 일반 값의 함수 중첩도 `parse_function` 의 깊이 카운터로 같은 상한), `var()` 치환 결과 64KiB(`style::variables::MAX_SUBSTITUTED_LEN`). 최후 방어선 `mb-mcp/src/worker/mod.rs` 의 `catch_unwind`(브라우저 재생성)는 **세션 손실**이라 해결책이 아니다.
3. **스타일·레이아웃은 시간 예산 안에서 끝난다.** 노드 수에 대해 거의 선형 — 자식을 두 번 훑는 재귀 금지(2차 C3 의 2^깊이), 같은 서브트리를 다시 재는 측정은 메모하거나 한 번에(예: 인라인 크기는 `layout_tree` 한 번 동안 `(NodeId, 폭)` 으로 메모 — 호환성 3차 R1; 키에 `StyledNode` 주소를 쓰지 말 것, 사본이 패스 중에 해제·재사용된다). 예산 초과는 감지해서 보고한다: `BrowserState` 가 `build_document_view` 를 재고 release 2초(debug ×10)를 넘으면 stderr 에 `[mb-budget] style+layout took {ms}ms on {쿼리 뺀 URL} ({n} nodes, {µs}µs/node)`. 중단하지 않는다(반쪽 화면이 더 혼란스럽다).

검토 기록: [compat-round3.md 부록 A](docs/compat-round3.md#부록-a--04-표적-코드-검토-표-0a) — 지점별 안전/수정/보류. 새 파서·레이아웃 코드를 쓰면 같은 기준으로.

## Tooling Notes

- 퍼저 ([compat-round3.md 0.3](docs/compat-round3.md#03-퍼징), `crates/mb-render/tests/fuzz_layout/` — `main.rs` + `generator`·`judge`·`shrink`·`css_soup`·`images`): 기본 `cargo test` 에 시드 200(레이아웃)·500(CSS 토큰 — `@media` 프렐류드·`@supports` 조건 수프·`@layer` 이름·상한 넘는 중첩 포함)·300(이미지 바이트)·300(WebP 바이트)·깊이 10,000 한 케이스·`@media`·`@layer`·`@supports` 극단 한 케이스(`media_extremes_stay_bounded`)가 들어 있다. 긴 실행은 `MB_FUZZ_CASES=100000 cargo test --release -p mb-render --test fuzz_layout -- --ignored --nocapture --test-threads=1`(`MB_FUZZ_SEED` 시작 시드, `MB_FUZZ_FONTS=1` 실제 셰이핑, `MB_FUZZ_DUMP=1` 이미지 입력을 미리 찍기 — abort 추적용). 실패하면 시드와 **축소된** HTML/CSS 가 찍힌다 → 손으로 정리해 해당 모듈에 증상 이름의 단위 테스트로(시드를 테스트로 쓰지 말 것). 생성기·판정을 바꾸면 `fuzz_generator_covers_its_spec` 가 아직 깊이·값 풀을 다 내는지 본다. 폭 판정을 건너뛰는 무계 표식(`UNBOUNDED_MARKERS`)에는 4차 5a′ 부터 `repeat(1000` 이 있다(1,000 트랙 `%` 그리드 전체를 `-1/1` 로 차지하면 중첩마다 ×100 — 명세대로의 증폭, 사용자 결정; 모양은 `full_span_percent_grid_saturates_finite` 가 고정). 표식을 더하면 그 모양을 유한·포화로 고정하는 단위 테스트도 같이. 새 값 풀을 더할 땐 **별도 난수 흐름**(`Gen::calc_rng` 처럼)에서 뽑을 것 — 같은 흐름에 끼우면 모든 시드의 다른 선택이 섞여 기존 커버리지 검사가 흔들린다(5a). 레이아웃 판정은 표시 목록도 래스터한다(¼ 배율 — 클립 가위·crop 경로, 3a).
- WPT reftest 러너 ([docs/wpt-reftest.md](docs/wpt-reftest.md)): `scripts/wpt-reftest.sh fetch`(고정 리비전 sparse checkout → git-ignored `compat-cache/wpt`) → `run <라벨>`(`crates/mb-agent/examples/wpt_reftest.rs`, 800×600, 폴더별 통과율 + `scripts/wpt-expectations.tsv` 대비 새로 통과·새로 깨짐, 기대 PASS 가 깨지면 종료 코드 1) → `update <라벨>`. WPT 파일은 커밋하지 않는다. `BLANK`(한 색끼리 맞음)는 통과로 세지 않는다.
- WPT 캔버스 러너: `scripts/wpt-canvas.sh fetch`·`run <라벨>`·`update <라벨>` — testharness 테스트(`html/canvas/element` 1,142개)를 `crates/mb-agent/examples/wpt_testharness.rs` 로 돌려 `scripts/wpt-canvas-expectations.tsv` 와 견준다([docs/wpt-reftest.md](docs/wpt-reftest.md) "testharness 테스트").
- `crates/mb-style/examples/css_diag.rs` — CSS 파서 진단 (`cargo run -p mb-style --example css_diag -- <file.css>`).
- 10차 진단 도구(조사 때만, `MB_NET_CACHE` 가 있을 때): `MB_JS_PRELUDE=scripts/survey-missing-names.js` 는 `document`·`navigator` 등에서 엔진에 없는 이름을 stderr `[mb-missing]` 로, `MB_JS_WATCHDOG_MS=N` 은 N ms 넘게 쉬지 않는 JS 를 끊지 않고 stderr `[mb-watchdog]` 한 줄로 알린다(쿼리 뺀 스크립트 URL, `js/survey_hooks.rs` — 결정성 규칙의 `[mb-budget]` 과 같은 stderr 전용 예외).
- PR 리뷰 지침 ([docs/pr-review.md](docs/pr-review.md)): 관점 목록, P1/P2, 새 Claude 리뷰어와 Codex 가 둘 다 지적 0개일 때까지.
- 코드 전수 점검 기준 ([docs/code-audit.md](docs/code-audit.md)): 언제, 무엇을 보나, 지난번과 견줄 값과 세는 명령.
- 글꼴 이름 진단 ([docs/font-family.md](docs/font-family.md)): `font-family` 이름이 왜 안 쓰였는지, 켜면 줄이 어긋나던 원인 둘, 고치는 순서(1–5 됨)와 남은 것. `compat_probe` 의 `fonts.txt` = 사이트 글자가 어떤 이름을 부르는지.
- iframe 문서 ([docs/iframe.md](docs/iframe.md)): 단계·불러오는 규칙(같은 출처만, `X-Frame-Options`·`frame-ancestors`)·관찰 형식. `crates/mb-page/src/state/frames.rs`, `crates/mb-agent/src/frames.rs`.
- 10차 조사 ([docs/compat-survey10.md](docs/compat-survey10.md)): 커뮤니티·동영상·지도 19곳 `scripts/compat-sites-survey10.tsv`. `COMPAT_SITES`·`COMPAT_CORPUS_DIR`·`MB_NET_CACHE` 를 `compat-cache/survey10/…` 로 따로 줘서 3차 코퍼스를 건드리지 않는다. `compat_probe` 가 `apis10.txt`(캐시가 내준 스크립트에서 API 이름 세기 — `net::survey_stats().served`)·`tags10.txt`(미디어·프레임 요소)와 열 `api_refs10`…`shadow_hosts10` 을 쓴다.
- 실사이트 호환성 조사 ([docs/compat-survey.md](docs/compat-survey.md)): `MB_NET_CACHE=DIR` 이면 모든 fetch 가 디스크 캐시를 거친다 (첫 실행만 네트워크, `MB_NET_CACHE_OFFLINE=1` 은 재생 전용). `crates/mb-agent/examples/compat_probe.rs URL OUT_DIR` 가 관찰·CSS 버림(`css::parse_with_report` — 버린 규칙마다 엔진이 못 읽는 의사 `DroppedRule::blockers`)·레이아웃 이상·스타일 패스 시간(`style_ms`, 5회 최소)·버림의 5단계 기능(`css::value_features` — `calc()`·뷰포트 단위·트랙 함수, `drop_step5*` 열)·가장 넓은 상자(`widest_box`)를 덤프. 캐시와 출력은 반드시 git-ignored `compat-cache/` 에 — 실사이트 HTML/CSS/이미지/스크린샷은 커밋 금지(저작권, 공개 저장소). 테스트는 손으로 쓴 작은 페이지로.
- 3차 코퍼스(~25곳, [compat-round3.md 0.2](docs/compat-round3.md#02-코퍼스-점검)): `scripts/compat-sites.tsv`(이름·URL·기대 컨트롤, 커밋됨) + `scripts/compat-corpus.sh record|run [라벨]|diff A B`. 녹화는 이미 끝났고 캐시 `compat-cache/net/` 는 **3차 동안 동결** — 단계 전후 측정은 `MB_NET_CACHE=$PWD/compat-cache/net scripts/compat-corpus.sh run <라벨>`(항상 오프라인, release) → `compat-cache/corpus/<라벨>/corpus-report.tsv`. `record` 는 녹화된 사이트를 다시 방문하지 않는다(보충은 `--supplement`, 규칙은 문서). 캐시가 켜져 있으면 GET 이 아닌 요청은 보내지 않는다(`net/cache.rs`). 버림 사유·ours/browser-too 분류는 `css/report.rs` `DropReason` + `css/properties.rs`(Chrome 이 아는 속성 표) — 동결된 표는 문서 "0b 분류표"; 계산값 시점(키워드 폴백·IACVT)의 분류는 `keyword_fallback_origin`·`iacvt_origin`(5r, 같은 문서의 "계산값 시점 분류" — 표를 먼저 고치고 코드). 합계 열은 옛 정의 `decl_drop_total`(라벨 사이 비교용, 동결)과 `decl_drop_total_ours`(5r) 둘. `ValueKind::Dedicated` 속성의 `Keyword` 는 전용 파서가 고른 값이라 폴백이 아니다(`accepts_keyword` 참).
- **기대 컨트롤을 바꿀 때**(4차 D6 d2 철자 · 5차 D11 korea-kr `button:상세검색`): 설계 문서의 표·결정을 먼저 고치고 그다음 tsv. 고르는 기준은 **사이트 자체 마크업·CSS 의 첫 화면**(우리 엔진이 찾는 것 아님 — tsv 머리 주석). 저장된 라벨의 ① 은 엔진을 다시 돌리지 않고 후처리로 다시 판정한다: 각 사이트의 `elements.txt`(전체 페이지 `역할<TAB>이름` — `observation.txt` 는 긴 이름을 "…" 로 자름)에 `compat_probe` 의 `match_expected` 규칙(역할 같음 + 소문자 이름 부분 일치 + `|` 대안)을 적용하고, 먼저 옛 tsv 로 저장된 `controls_found`/`controls_missing` 과 어긋남 0 인지 확인할 것(`skipped` 사이트는 저장값 `-` — 셈에서 뺌). 저장된 `corpus-report.tsv` 는 그 실행의 기록이라 고치지 않는다.
- probe 열·산출물(차수마다 0단계에서 더함 — 열 정의는 [compat-round4.md](docs/compat-round4.md) 0단계·3단계 메모, [compat-round5.md](docs/compat-round5.md) 0단계, [compat-round7.md](docs/compat-round7.md) "결과 — 0단계"): 새 열은 `corpus-report.tsv` **맨 뒤에** 붙이고 옛 열·옛 목록은 동결(옛 라벨과 비교되게 — 예: 옛 `obs_u_clipped` = 5차 `obs_u_clipped5` + `obs_u_scrollable`, 6차 `shadow_ctl_*` 옆에 7차 `shadow7_*`). 사이트마다 `unreachable.txt`·`element_keys.txt`·`misses.tsv`·`layout.txt`(가장 넓은 상자의 폭 출처 표)·`overlap.txt`·`shadow7.txt` 를 더 쓴다. 클릭 닿음 판정은 `mb_agent::reach`(클릭과 같은 함수 — `view::hit_node_in_paint_order` 는 `compute_hovered_hit` 과 같은 함수라 `z_order`·`pointer_none_overlay` 원인은 구조적으로 0). 스크립트 에러 판정은 `crates/mb-agent/examples/compat_support/classify.rs`(테스트 `tests/compat_classify.rs` 가 `#[path]` 로 같은 파일) + 동결 목록 `scripts/compat-js-apis.tsv`(probe 에 컴파일돼 들어감; 넷째 칸 `r5` = 5차 추가 행 — 옛 열은 `ApiList::parse_round4`, 새 열은 `parse`) — 옛 라벨은 `compat-corpus.sh classify <라벨>`(저장된 `console.txt` → `js-classify.tsv`). `js::script_survey_stats`·`net::survey_stats` 는 probe 전용 카운터(스크립트 쪽은 **스레드 로컬** — `BrowserState` 를 가진 스레드가 그 페이지 스크립트를 다 돌림). `diff A B` 는 요소 diff 뒤에 "두 라벨에 다 있는데 새로 닿지 않게 된 요소"(`!`)와 짝 못 지은 (역할, 이름) 다중집합(`~±`)을 낸다.
- 4차 표적 보충(0단계 S): `scripts/compat-corpus.sh refetch-list <라벨>`(각 사이트 `misses.tsv` → N6 필터 `examples/compat_support/refetch_filter.rs` → `<라벨>/refetch-list.tsv`) → `MB_NET_CACHE=… compat-corpus.sh record --refetch <목록>`(출처마다 robots 새로 받기·요청 사이 2초·재시도 없음, 받기는 `mb-page` 예제 `survey_cache refetch` = `net::survey_refetch` — 엔진 와이어 경로, **200 일 때만** 캐시 항목을 덮음). 기록은 `compat-cache/corpus/refetched.tsv`(`recorded.tsv` 아님 — `run` 이 그 마지막 줄로 robots 판정을 읽음), 보고서 끝 열 `supp_status`·`supp_skipped`. 항목 이름은 `net::survey_cache_key(종류, URL)`(document 는 리다이렉트 안 따라감). 보충은 문서(D1·N1·N6)가 정한 것만 — 실사이트를 다시 방문하는 일이다. **함정(5차 3e, 2026-12-05)**: `refetch_list_file` 도 `survey_cache refetch` 도 **요청 시간 제한이 없다** — 응답을 끝내지 않는 서버(3e 의 `rum.beusable.net` 비콘 URL)에 11.5 분 걸려 목록 전체가 멈췄고, 부모 세션이 그 자식 프로세스를 죽여 실패(재시도 없음)로 셈했다(그 줄의 `supp_status` 는 빈칸). 다음 보충 전에 시간 제한을 넣거나 지켜볼 것. 위키백과 `load.php` 는 429 를 준다(4차·5차 모두) — 옛 항목 유지·재시도 없음이 규칙.
- 헤드리스 진단 예제(실사이트는 오프라인 캐시로만 — `MB_NET_CACHE=$PWD/compat-cache/net MB_NET_CACHE_OFFLINE=1 cargo run --release -p <크레이트> --example <이름> -- …`; 사용법은 각 파일 머리 주석): `mb-shell` `live_qa MODE …`(caret·text·enter·boxes·js·overlap·shot — [docs/live-qa-2026-12-06.md](docs/live-qa-2026-12-06.md) 진단용; `shot` 프레임은 저장소 밖에) · `mb-shell` `frame_replay URL SEL TEXT`(프레임 시간 — 셸 시작 경로 `state::initial_state`, `first paint:` 줄, `MB_REPLAY_OPEN_ONLY=1`, 0a 전 경로 비교는 `MB_REPLAY_SHELL_LOAD=1`, 창 크기 `MB_REPLAY_WINDOW=WxH` — 8차 판정은 `1280x800`, 지난 뷰는 셸처럼 다른 스레드에서 해제·같은 스레드는 `MB_REPLAY_FREE_INLINE=1`) · `mb-agent` `agent_search URL SEL TEXT`(에이전트 `type` + Enter 가 어디로 가려는지) · `mb-page` `profile_load URL`(`MB_PROFILE` 구간 시간). `MB_NET_CACHE_DELAY_MS=N` 이면 캐시 답(적중·오프라인 미스)마다 N ms 를 가져가는 스레드에서 기다림 — 라이브의 "첫 그림이 하위 리소스를 다 기다림·동기 fetch" 를 재현. 라이브 확인은 사용자가 단계 끝마다 [docs/live-smoke.md](docs/live-smoke.md).
- 호환성 **추적용** 골든 `crates/mb-agent/tests/fixtures/compat{3,4,5}.html`(+ `.observation.txt`) — 손으로 쓴 패턴만(실사이트 내용 없음). 골든은 그때의 **틀린** 렌더링도 일부러 기록한다: 관찰이 바뀌면 diff 를 파일 맨 위 "Chrome 이라면" 목록과 대조. compat3 은 스크립트 없는 관찰, compat4·5 는 스크립트를 돌린 관찰(`tests/golden.rs` — `AgentBrowser` + `install_document`; compat4 는 "Menu" 클릭 뒤까지, compat5 는 400px 굴린 뒤까지). `examples/agent-demo/compat{3,4,5}.html` 은 심볼릭 링크(eval `compat3-menu`·`compat4-menu`·`compat5-hover-menu`), LLM 없는 대응 테스트는 `tests/actions/main.rs` 의 `compat3_menu_…`·`compat4_menu_…`·`compat5_<n>_…`(1–12). compat5 끝 상태 단언은 문서([compat-round5.md](docs/compat-round5.md) 0단계 "⑤ 끝 상태 단언")에 동결 — 고치려면 문서 먼저; `#[ignore]`·`_today` 는 이제 0. compat5 하위 리소스(8–10)는 테스트 서버 라우트 `/compat5/*`(라우트가 `Content-Type` 을 고름). 6차는 골든 대신 끝 상태 단언 12개를 코드로(`tests/compat6.rs`).
- `scripts/package-macos.sh` — `mb-shell` release 빌드를 `dist/mini-browser.app` + `.dmg` 로 패키징.
