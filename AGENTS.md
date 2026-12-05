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
│   - render/          DisplayList paint commands + tiny-skia + swash (`render/raster/` 별도)
│   - chrome           탭 줄 / 주소창 / 뒤로앞 / 메뉴 페인트 명령 + ChromeExtras (임베더 알약 자리)
│   - palette          디자인 토큰 (역할 색·중립색·글자 폭 헬퍼, LIGHT/DARK 두 벌 + 스레드별 테마) — 크롬과 mb-mcp 오버레이가 공유
│   - view             DocumentView 빌더 + hit-testing (per-frame entry) + `scroll_plan`/`scroll_plan_from`(5차 P2·1c — 스크롤 상자 굴리기 계획, probe 와 클릭이 공유) + `ScrollState`·`apply_scroll`(5차 1c — 요소 스크롤 오프셋, 캐시 밖 프레임 입력; 4b — 페이지 스크롤·뷰포트도 담아 `fixed`/`sticky` 핀을 옮김)
│   - font_system      shared FontSystem + SwashCache OnceLock 슬롯
│   - input            WindowInput 데이터 + edit_line(주소창·대화상자 공용 한 줄 편집) (winit driver 는 mb-shell)
│   - pub(crate) use mb_dom::{dom, resource, url} + mb_style::{css, style} 로 짧은 경로 보존
│
├── crates/mb-page     (page + JS + IO)     rquickjs, ureq, url, selectors, tokio
│   - state/           BrowserState (per-frame loop driver, 거의 모든 모듈 의존)
│   - js/              rquickjs runtime + DOM/event/timer/fetch/xhr/storage 브릿지 (`dom_api` = 4차 2a 조회·조작·라이브 컬렉션·`attributes`, `traversal` = TreeWalker/NodeIterator)
│   - net              ureq fetch + Url/NetworkError re-export
│   - resource         parallel scoped fetch + LoadedImage re-export
│   - navigation       URL → Document 로더 (네트워크 → parse → install)
│   - async_runtime    OnceLock<tokio::Runtime> — blocking I/O 를 spawn_blocking 으로 위임
│   - pub use mb_dom::{...} + mb_style::{...} + mb_render::{...} 으로 외부에 단일 namespace 노출
│
├── crates/mb-agent    (agent interface)    mb-page 만
│   - index            DOM·layout 한 바퀴 → 문서 순서 / id·label 맵 / NodeId→rect
│   - role             role 판정 + accessible name (accname 축약판)
│   - observation      observe() → Observation → to_text() (trusted/untrusted 블록, changed/console/dialog)
│   - reach            (pub) 클릭이 닿는가: click 이 쓰는 기하(visible_rect·scroll_target·click_point·in_view_centre) + 4차 P2 `obs_unreachable` 범주 판정(ReachContext::classify) — probe 가 부름. 5차 P2: `scroll_plan`(엔진 `view::scroll_plan` 감싸기)·`Reach::Scrollable`(옛 `clipped` 의 일부)
│   - browser          AgentBrowser — 행동 → 합성 WindowInput(from_agent) → settle → 관찰
│   - error            AgentError (code / message / hint) — `NotInteractable` 는 사유 열거형(가로챈 요소는 역할·`eN` 만 trusted, 이름과 덮인 링크의 http(s) URL 은 `page_content()` 의 untrusted 블록)
│   - text             페이지 문자열 정규화·따옴표 (위조 방지)
│
├── crates/mb-mcp      (binary [[bin]] mb-mcp)  rmcp 3.x, tokio, hyper, image(png), base64, arboard
│   - main             tokio 스레드 = rmcp stdio 또는 HTTP 서버, 메인 스레드 = 브라우저
│   - cli              --viewport / --start-url / --allow-origin / --approve auto|deny|ask / --clock / --seed / --window / --http --port / --theme / --preview(-menu/-pause/-agent-view/-answer/-sites/-sites-add)
│   - http             --http: 127.0.0.1 바인딩, Bearer 토큰·Origin·경로 게이트 → rmcp StreamableHttpService
│   - prompts          서버 instructions + tool 설명 (LLM 이 읽는 텍스트, 영어)
│   - worker           Job 처리, repeat_count, 패닉 시 재생성, 창 모드의 park(승인·넘겨받기·"Your turn" 대기)/answer(넘겨주기 hand back), 거절 영수증·잊기, 일시정지 보관(held)·재개, 런타임 승인 모드, 허용 사이트 편집(목록 밖이 된 카드 → navigation_blocked), 기록 켜기/끄기, 마지막 받은 관찰(seen)
│   - server           #[tool_router] tool 11개(5차 1b `hover` 포함) → worker::Request, 결과 → CallToolResult
│   - window_mode      --window: 메인 스레드 winit 루프 + 프레임마다 Job 처리, ⋮ 메뉴·"What the agent sees" 뷰어·"Allowed sites" 대화상자(모달, 칸이 모든 키)·패널/좁은 창 바·시트(route_panel_input) 입력 라우팅, --preview PNG
│   - session_log      --log: 세션 로그(JSONL) 기록 형식 — target·결과 요소 목록·redact (⋮ 메뉴 Record 도 같은 코드, 기본 폴더 mb-runs/)
│   - replay           mb-mcp replay FILE: Replayer(한 단계씩) — worker::execute 로 결정적 재생 + 회귀 지점 diff
│   - replay_window    replay --window: 단계별 재생 뷰 (Next/Back/Run all/Restart), --preview PNG
│   - eval             mb-mcp eval SCENARIO LOGS: 시나리오 판정 + 성공률·에러·실패 지점·안전 위반 집계 (에이전트는 안 돌림)
│   - overlay          ID 배지·대상 테두리·크롬 알약(Pill, REC)·에이전트 패널·카드(승인·Your turn·거절 영수증 등)·좁은 창 바(agent_bar)·시트(sheet)·⋮ 메뉴·관찰 뷰어(agent_view)·허용 사이트(allowed_sites)·재생 패널 (DisplayCommand 순수 함수, palette 색)
│
└── crates/mb-shell    (lib + [[bin]] mb-shell)  anyhow, softbuffer, winit
    - lib.rs           pub mod window — mb-mcp --window 도 같은 창 코드를 씀
    - main.rs          진입점 — install_fonts → window::run(closure)
    - window.rs        winit 이벤트 루프 + softbuffer 프레임 출력 (run = Escape 로 종료, run_with(escape_quits=false) = Escape 를 입력으로)
```

각 crate 는 위에서 아래로만 의존한다. 순환 dep 없음.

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
```

테스트 baseline 은 1570 (workspace 합계, 2026-12-05 **호환성 5차 4단계 4d** `outline` 그리기 +2 — 엔진 `view` `outline_paints_outside_border_box`·런타임 `tests/main_tests.rs` `focus_visible_draws_ring`(문서의 4d 목록 둘); 1568 은 **4c** 4차 S6 의 셋 +4 — 엔진 `view` `line_clamp_limits_height_and_hides_overflow_lines`·`layout` `absolute_top_bottom_sets_height`·`column_flex_wraps`(문서의 4c 목록 셋 + `-webkit-box` 를 그리게 되어 `webkit_box_lays_children_in_a_row`), `supports_unrendered_list_matches_layout` 은 `-webkit-box`·`-webkit-inline-box` 가 목록에서 빠졌다고 바꿔 씀; 1564 는 **4b** `fixed`/`sticky`(D6) +10 — 런타임 `tests/main_tests.rs` 8(문서의 4b 목록 중 엔진 쪽 8 — `page_scroll_with_fixed_does_not_rebuild_layout` 은 전부터 통과하는 회귀 가드)·에이전트 1(`fixed_header_stays_in_viewport_observation_after_scroll`)·엔진 `view` 1(`nested_sticky_shift_is_not_exponential` — 퍼저가 찾은 4b 코드의 지수 시간, 시드 7969), compat5 12 `#[ignore]` 뗌(`compat5_12_fixed_header_scrolls_away_today` 지움, 합계 ±0), 골든 `compat5` 갱신(스크롤 뒤 관찰에 고정 머리띠 `Harbor Field Guide`), `@supports (position: sticky)` 가 거짓이라고 기대하던 둘(mb-dom `supports_unrendered_value_takes_the_fallback`·런타임 `css_supports_matches_at_supports`)은 `display: ruby` 로 바꿔 씀; 1554 는 **4a** 생성 콘텐츠 상자 +8 — 엔진 6(`layout` `absolute_float_in_inline_run_is_laid_out_once` — 퍼저가 찾은 기존 버그, 4a 안의 견고성 수정, `view` 셋 `pseudo_inherits_host_font_and_color`·`pseudo_box_does_not_share_host_inline_memo_or_clip`·`content_url_is_an_image_box`, `render` `pua_glyph_without_font_paints_nothing`, `inline` `pseudo_part_is_in_the_inline_memo_key`)·에이전트 2(`before_text_gets_a_box_and_makes_link_reachable`·`generated_text_not_double_counted_in_name`), compat5 11 `#[ignore]` 뗌(`_today` 지움, 합계 ±0), 골든 `compat5` 갱신(`Back to top` 링크가 생김); 1546 은 **3e** 전역 `CSSStyleSheet`(표 밖 2/6) +1 — 런타임 `tests/script_loading.rs` `css_style_sheet_is_a_global_without_constructable_parts`; 1545 는 **3d** ES 모듈 +11 — 런타임 `tests/script_loading.rs` 11(문서의 3d 목록), compat5 10 `#[ignore]` 뗌(`_today` 지움, 합계 ±0), 모듈이 안 돈다는 기대 둘을 바꿔 씀(상태 단위 `collect_script_sources_skips_non_classic_script_types`·`script_survey_counts_modules_and_nomodule_apart`), 골든 `compat5` 갱신(`nomodule` 폴백 `Legacy app` 빠짐 — 골든은 서버가 없어 모듈 `widget.js` 를 못 받음); 1534 는 **3c2**(끼워 넣은 부분 1/2) `<link>`·`<style>` 시트를 문서 순서로 +6 — 런타임 `tests/script_loading.rs` 6(문서의 3c2 목록), 상태 단위 하나는 시트 수 2 → 1 로 바꿔 씀; 1528 은 **3c** 동적 `<link rel=stylesheet>`·링크마다 시트 + d2 `document.title`(표 밖 1/6) +8 — 런타임 `tests/script_loading.rs` 7(문서 목록 6 + 뒤/앞 이동이 링크 시트를 되살림 1)·`tests/js_api.rs` 1, compat5 9 `#[ignore]` 뗌(`_today` 지움, 합계 ±0); 1520 은 **3b** 동적 `<script>`·`window`/`document` 처리기 속성·요소의 `onload`/`onerror` +14 — 런타임 `tests/script_loading.rs` 14(문서 목록 12 + 처리기 속성 1 + `load` 가 동적 스크립트를 기다림 1; `innerhtml_script_does_not_run` 은 전부터 통과), compat5 8 `#[ignore]` 뗌(`_today` 지움, 합계 ±0); 1506 은 **3a** 스크립트 순서 — `async`·`defer`·`readystatechange` +3 — 런타임 새 파일 `tests/script_loading.rs` 3; 1503 은 **호환성 5차 2단계 끝** — velog 2겹 `getRootNode` +1 — 런타임 `tests/js_api.rs` 1; 1502 는 **2c** — 최소 `ReadableStream`·`Response.body` +2; 1500 은 **2b** — `함수.arguments` 근사 +1; 1499 는 **호환성 5차 2단계 끼워 넣은 측정 1/2** — ②′ 라벨 대체 규칙 5b(`ReachContext::reached_through_label`) +1 — 에이전트 `reach` 단위 1; 1498 은 **호환성 5차 2단계 hani 4겹** — `Image` 생성자·`isEqualNode` +2 — 런타임 `tests/js_api.rs` 2; 1496 은 **호환성 5차 2단계 daum 2겹** — 그리지 않는 2D 문맥 +1 — 런타임 `tests/js_api.rs` 1, 옛 `canvas_get_context_is_null_…` 은 `canvas_other_contexts_are_null_…` 로 바꿔 씀; 1495 는 **호환성 5차 2단계 hani 2·3겹** — `DOMParser`·`implementation.createDocument`·떨어진 문서 조회 넘김·`hasChildNodes` +2 — 런타임 `tests/js_api.rs` 2; 1493 은 **호환성 5차 2단계 2a** 진단표 API — `<a>`/`<area>` URL 분해·캔버스 `getContext` null·`Audio`·`dataset`·`compareDocumentPosition`/`contains`·`performance`·`CSS`·콘솔 나머지·`navigator.platform` 등 +10 — 런타임 `tests/js_api.rs` 10; 1483 은 2026-12-05 `perf/idle-redraw` 병합 — 유휴 창이 다음 캐럿 깜빡임·타이머까지 잠듦, 변경 없는 프레임은 래스터·present 생략 +16(엔진 damage 6·런타임 next-frame/caret 6·셸 canvas 4); 1467 은 **호환성 5차 1단계 끝** — 유휴 프레임 회귀 테스트 +1(런타임); 1466 은 2026-11-30 **호환성 5차 1단계 1e** IME — 조합 상태 기계·`keydown` 229·composition 이벤트·Enter 규칙·비밀번호 끔·주소창 +8 — 런타임 8; 1458 은 **호환성 5차 1단계 1d** `aria-hidden` 표시 + 이름 계산에서 `aria-hidden` 자손 뺌 +3 — 에이전트 3, compat5 7 `#[ignore]` 뗌(`_today` 지움), P6·N4 테스트 바꿔 씀, 골든 `compat4`·`compat5` 갱신; 1455 는 **호환성 5차 1단계 1c** 요소 스크롤 — 휠 래칭·스크롤 그룹·히트·JS 스크롤 표면·`scroll` 이벤트·에이전트 스크롤 이동·`scroll` `id`·②s +17 — 런타임 11·에이전트 6, compat5 6 `#[ignore]` 뗌(`_today` 지움), 퍼저에 스크롤 오프셋 검사; 1438 은 **호환성 5차 1단계 1b** 포인터·마우스 이벤트·떼는 프레임 클릭·에이전트 포인터 유지·`hover` 도구 +15 — 런타임 10·에이전트 4(compat5 4·5 끝 상태 코드 + `_today` 2 지움 포함)·mb-mcp 1, e2e 도구 목록·세션 로그 왕복에 `hover`; 1423 은 2026-11-29 **호환성 5차 1단계 1a** 활성화 — Enter/Space·암묵 제출·`el.click()`·라벨 두 번째 클릭·`<details>`·큐와 출처 +23 — 런타임 22·에이전트 1, compat5 1–3 `#[ignore]` 뗌(`_today` 3 지움), 골든 `compat5` 갱신, 힌트 테스트 바꿔 씀; 1400 은 1f 새로고침 아이콘을 시안 SVG 로 — 엔진 3; 1397 은 2026-11-29 **호환성 5차 0단계 측정 정비** — `scroll_extent`·`scroll_plan`·`scrollable` 범주·스크립트 열·속성 읽기 `near`·분류 `prop`·P6 이름 고정·골든 `compat5` +32 — 엔진 1·에이전트 reach 7·런타임 6·분류 3·`actions` 14·골든 1; `#[ignore]` 된 compat5 끝 상태 10 은 합계에 없음; 1365 는 2026-11-29 **호환성 4차 완료** — `r4-final`, 5c-5~7 은 5차; 5단계 5c-4 위치 값(`<position>` 파서·타일 위치) +2 — mb-dom 1·엔진 1; 1363 은 5c-3 그라디언트(각도·모서리·길이 정지점·방사형 `at`)·`background` 층 +5 — mb-dom 2·엔진 3; 1358 은 5c-2 `outline` 단축(파싱만) +1 — mb-dom 1; 1357 은 5c-1 `content` + 생성 콘텐츠를 접근 가능한 이름에 +4 — mb-dom 2·에이전트 2, 골든 `compat4` 8번 갱신; 1353 은 5b 색 — 현대 `rgb()`/`hsl()`·시스템 색·단축 `var()` 재파싱의 빠진 longhand = `initial` +5 — 엔진(mb-dom) 5; 1348 은 5a′ 레거시 flex 의 간격·행 줄바꿈(끼워 넣기 1/2) +3 — 엔진 3(그중 퍼저 시드 185 의 모양 고정 1); 1345 는 호환성 4차 5단계 5a 배치 값 — 두 값 `gap`(+`grid-gap` 별칭)·두 값 `overflow`(+계산값 규칙)·`flex-flow`·`aspect-ratio`·그리드 줄(음수·이름·`grid-area` 넷) +14 — 엔진(mb-dom) 6·엔진(mb-render) 7·런타임 1, 분류표 `spec-invalid` 는 기존 테스트 확장; 1331 은 호환성 4차 4단계 4d `:defined` 항상 참(N5 나) +1 — 에이전트 1; 1330 은 호환성 4차 4단계 4c `:lang()`·`:dir()`·`:placeholder-shown`·`:read-*`·`:indeterminate`·`:invalid`·항상 거짓 넷 +8 — 엔진(mb-dom) 6·에이전트 2; 1322 는 호환성 4차 4단계 4b `:target`(불러오기·같은 문서 링크·뒤/앞 이동, `pushState` 는 아님) +1 — 에이전트 1; 1321 은 호환성 4차 4단계 4a′ 대화상자·팝오버 열기(`show`/`showModal`/`close`·`showPopover` 류·`popovertarget`) +4 — 에이전트 2·런타임 2; 1317 은 4a `:popover-open`(항상 거짓·유효) + UA 숨김 규칙(닫힌 팝오버·대화상자) +2 — 에이전트 2; 1315 는 호환성 4차 3단계 S6 행 flex 항목은 재고 나서 최종 폭으로 한 번 배치 +1 — 엔진 1; 1314 는 S7 블록 흐름 absolute 는 shrink-to-fit +1 — 엔진 1; 1313 은 3c-2 한 줄보다 넓은 인라인은 자기 줄들에서 줄바꿈 +1 — 엔진 1; 1312 는 3b 블록을 품은 인라인은 블록 상자 +1 — 엔진 1; 1311 은 3c-1 인라인 크기가 숨은·out-of-flow 자식을 안 셈 + legacy flex 세로 stretch 항목을 처음부터 컨테이너 폭으로 +3 — 엔진 3; 1308 은 3a `display: contents` +10 — 엔진 6·에이전트 2·런타임 2; 1298 은 2단계 뒤 후속 `error_location` 바이트 열 +2 — `error_location` 단위 1·런타임 1; 1296 은 호환성 4차 2단계 2c `customElements`(+ `isConnected`·`document.location`) +6 — 런타임 `tests/js_api.rs` 5·`custom_elements` 단위 1; 1290 은 2b 3겹 `AbortController`·`crypto`(표 밖 3/6·4/6) +2 — 런타임 `tests/js_api.rs` 2; 그 앞 2b 보안 수정(Secure 쿠키 가리기·빈 위치 버퍼의 `pushState`) +2 — `cookie`·`window` 단위 각 1 은 1288; 1286 은 2b 플랫폼 객체 — `matchMedia`·`document.cookie`(D8 b)·`URL`·`TextEncoder`·`structuredClone`·`screen`·`IntersectionObserver`·`WebSocket` 스텁·상대 URL fetch/XHR·`getComputedStyle`(표 밖 2/6)·`navigator.languages` +18 — 런타임 `tests/js_api.rs` 11·`cookie` 단위 4·`platform` 단위 1·`computed_style` 단위 1·에이전트 1; 1268 은 2a-cap 캡처 단계 — 리스너 기록에 `capture`/`once`, 캡처 → 대상 → 버블, 엔진 비버블 이벤트도 전체 경로 +3 — 런타임 `tests/js_api.rs` 3; 2a 조회·조작 + 2a-keep 떼어 낸 노드 살림 +22 — 런타임 `tests/js_api.rs` 19·`dom_api` 단위 2·에이전트 1, 바꿔 쓴 것 3(`getElementsByClassName` 컬렉션·mb-dom 떼어 놓기 2); 1단계 계약 갱신 은 1243 — `not_interactable` 힌트에서 Tab + Enter 를 뺌(엔진의 Enter 는 포커스된 버튼·링크를 활성화하지 않음) +3 — 에이전트 `error.rs` 단위 3; 1e 파서 `scripting_enabled` 켬 — `<noscript>` 는 원시 텍스트 는 1240(+2) — mb-dom 파서 2, `compat4` 골든 갱신; 1d 닫힌 드롭다운 링크 고정 테스트 는 1238(+2) — 런타임 1·에이전트 1, 코드 변경 없음; 1c in-view centre 클릭·가로 뷰포트 밖 거절·사유별 힌트 + 1c′ 스스로 못 누르는 체크박스·라디오는 누를 수 있는 연결된 라벨을 누름 은 1236(+7) — 에이전트 7(바꿔 쓴 것 2); 1b 는 1229 — 1b `pointer-events`·페인트 순서 히트·쌓임 맥락·링크는 히트를 따름·가로챈 클릭 거절(+ 덮인 링크의 URL 을 untrusted 로) +14 — 스타일 1·엔진 3·런타임 5·에이전트 4·mb-mcp e2e 1; 1a `visibility`·`inert` 는 1215(+14) — 스타일 2·엔진 4·런타임 2·에이전트 6; 0단계 끝은 1201 — ⑤ G `compat4` 골든·대응 테스트 +2; ③ S 보충 도구 는 1199 — 캐시 키·200 만 저장 +2·N6 필터 +3; P2b 세로 작성자 오프셋 browser-too 는 1194(+1); ② K5 종류별 `Accept` 는 1193(+3); ① P 는 1190 — `mb_agent::reach` +8·P4 판정 +6·캐시 미스 종류·스크립트 카운터·페인터 순서 히트 +3; 3차 끝 5r 재분류·`box-shadow`/`text-shadow: none` 은 1173(+4) — 5단계·3차 완료; 5f 크기 탐색 대리 폭·경계 잎 `%` 폭 은 1169(+3); 5b 그리드 트랙 함수 는 1166(+12); 5a `calc()`·`min/max/clamp`·뷰포트 단위 는 1154(+26); 5m 레거시 `min/max-width`·`box-sizing` 은 1128(+7); 5단계 P probe(`css::value_features`·`StyleReport::reparsed_text`) 는 1121(+2); 4b 상태 의사 클래스 는 1119(+12) — 4단계 완료; 4a `:is()`/`:where()`·의사 요소·결합자 중첩 상한 은 1107(+14); 4단계 P 셀렉터 블로커 probe 는 1093, 3d float shrink-to-fit 은 1092 — 3단계 완료, 3c 는 1089, 3b 는 1087, 3a 는 1081). `#[ignore]` 된 퍼저 긴 실행 3개와 compat5 끝 상태 단언 1개(5차 단계가 `#[ignore]` 만 뗌 — 1a 가 1–3, 1c 가 6, 1d 가 7, 3b 가 8, 3c 가 9, 3d 가 10, 4a 가 11, 4b 가 12 를 뗌 — 이제 compat5 끝 상태는 모두 켜짐)는 합계에 없음. 작업 중 카운트가 변하면 의도된 건지 확인하고 commit message 에 명시.

Rust 1.94.1 핀 (`rust-toolchain.toml`).

## Hot Paths (자주 만지는 파일들)

| File | Lines | 역할 |
|---|---:|---|
| `crates/mb-page/src/state/mod.rs` | ~2320 | BrowserState 본체 — 프레임 루프, 입력 디스패치, 캐럿/포커스, view cache 캐싱 |
| `crates/mb-render/src/layout/mod.rs` | ~2920 | 박스 모델 + boundary 알고리즘 진입점 (`layout/absolute.rs`, `layout/properties.rs` 추출) |
| `crates/mb-render/src/render/mod.rs` | ~2090 | DisplayCommand 정의 + 페인트 파이프라인 (rasterizer 본체는 `render/raster/` 로 분할) |
| `crates/mb-style/src/style/mod.rs` | ~1910 | cascade + 상속 + computed values (`style/cascade.rs`, `style/variables.rs` 추출) |
| `crates/mb-style/src/css/mod.rs` | ~1710 | CSS 토큰 파서 + value 파서 (`css/color.rs`, `css/selector.rs` 추출) |
| `crates/mb-page/src/js/mod.rs` | ~1670 | rquickjs runtime 부트스트랩 + 글로벌 등록 |
| `crates/mb-page/src/js/element.rs` | ~1640 | Element/Node prototype 접근자 + DOM mutate 훅 |

각 모듈은 `dir/mod.rs` 진입점 + 같은 디렉터리의 sibling 파일로 분할되어 있다. grep 시 옛 flat 경로 (`state.rs`, `css.rs`, `style.rs`) 는 더 이상 존재하지 않음.

## Conventions

### 코드 스타일
- 작은 함수 + 좋은 이름 우선, 주석은 *왜* 만 (무엇은 코드가 말함).
- 모든 변경은 cargo fmt 통과. clippy clean.
- `unsafe` 는 두 곳: `mb-dom/src/resource.rs` `as_bytes_mut`(디코더가 `Vec<u32>` 에 바로 쓰게 하는 바이트 보기, 호환성 3차 R4)와 `mb-page/src/js/modules.rs` `compile`/`compile_pending`(QuickJS FFI 로 모듈을 컴파일하며 `import.meta.url` 을 세움 — 5차 3d, rquickjs 가 평가 전 `import.meta` 를 안 내줌; 리뷰 완료 2026-12-05 — rquickjs 0.14 `Module::declare` 와 같은 컴파일·소유 처리에 `import.meta.url` 만 더함). 새로 쓰려면 같은 수준의 안전 근거 주석과 리뷰.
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

## Gotchas / 함정 모음

라이브러리 통합 중 만났던 함정 — 다시 만나지 않도록 기록.

### 테스트 HTML 과 루트
- `html::parse` 는 `<html>`/`<body>` 가 없으면 fragment 로 파싱해서 **최상위 형제가 각각 루트**가 되고, 화면에 그리는 건 `roots().last()` 뿐이다. `<input>…<script>` 처럼 최상위에 여러 개를 두면 마지막(`<script>`)만 레이아웃 루트가 되어 클릭·getElementById 가 다 빗나간다 → 테스트 HTML 은 `<div>` 하나로 감싸거나 완전한 문서로 쓸 것.
- 완전한 문서(원문에 `<html`)의 루트는 **`<html>` 하나**다 — `<head>`·`<body>` 는 그 자식(호환성 3차 1r 에서 고침; 전엔 `<html>` 을 버려 `:root` 가 `<head>` 에만 맞았다). `<body>`/`<head>` 는 인덱스가 아니라 `Document::body()`/`head()`/`document_element()` 로 찾을 것. `<html` 없이 `<head>`/`<body>` 만 쓴 원문은 옛 동작(쓴 래퍼가 루트, 문서 요소 없음) — 픽스처에서 `:root`·`html{}`·rem 을 시험하려면 `<html>` 을 쓸 것. 커스텀 속성(`--*`)은 `StyledNode` 의 맵에 없다(`style/variables.rs::CustomScope` 사슬로만 상속).

### 퍼센트 높이는 확정 포함 블록 높이 기준 (호환성 3차 1p)
- 레이아웃 코드에서 `height`/`min-height`/`max-height` 를 `length_value(node, "height", <폭>)` 로 읽지 말 것 — `definite_height(node)`/`height_value`/`clamp_height`(`layout/properties.rs`)를 쓴다. 포함 블록 높이는 패스 범위 상태(`containing_block_height()`)로 내려온다: 상자가 자식을 배치하기 **전에** 자기 확정 높이를 `with_containing_block_height` 로 깔고, 그 안에서 컨테이너 알고리즘은 이 값을 "내 확정 높이"로 읽는다. 자식을 배치하는 새 경로를 만들면 같은 범위를 깔 것(안 깔면 % 가 바깥 상자 기준으로 풀린다). 루트의 기준은 뷰포트 높이(`layout_tree_with_viewport`), absolute 의 % 는 2패스(`reposition_absolutes`)가 포함 블록 패딩 상자로 다시 푼다. out-of-flow 자식은 `layout_out_of_flow`(블록화·shrink-to-fit)로 놓는다 — 인라인 상자로 놓지 말 것. 블록 흐름(과 inline-block 의 블록 쌓기)의 absolute 자식은 `block::layout_out_of_flow_in_block`(4차 3단계 S7): `width:auto` 면 float 처럼 shrink-to-fit 폭(`float_width`) 후 블록 알고리즘(`layout_node_sized`) — `layout_out_of_flow` 의 inline-block 경로로 놓지 말 것(자식을 다 쌓아 인라인 런을 잃는다). `left`·`right` 가 둘 다 있으면 부모 폭 채움(2패스는 폭을 다시 정하지 않음 — 포함 블록 − 삽입값의 근사). relative 상자의 `top`/`bottom` % 도 같은 범위 값(포함 블록 확정 높이, 없으면 auto)으로 푼다(3c, `relative_offset`) — `apply_relative_offset` 은 상자 자신의 범위가 끝난 **뒤**(부모 범위 안)에서 불러야 한다.
- 레이아웃이 뷰포트 높이를 읽는 건 루트에 % 높이가 있을 때뿐이고, 그때만 뷰 캐시가 높이를 비교한다(`DocumentView::reads_viewport_height`). 다른 경로로 높이를 읽게 되면 이 플래그를 같이 고칠 것.
- taffy 의 크기 탐색(MaxContent/MinContent)은 legacy 경계 잎을 대리 폭(1e6/0)으로 배치한다 — 그동안은 `with_intrinsic_probe` 범위라 `edge_sizes` 의 `%` 패딩·여백이 0 이다(순환 퍼센트, 후속 F1b; 대리 폭의 82% 가 열 폭이 되던 증폭). 탐색 중에 `%` 를 대리 폭에 대해 푸는 새 경로를 만들지 말 것 — `in_intrinsic_probe()` 를 볼 것. 인라인 크기 메모 키에 탐색 여부가 들어 있다. `%` **폭**도 탐색 중엔 auto 다(`content_width_value` 가 `None`, 5f — `width: 100%` 이 대리 폭이 되어 줄지 않는 flex 항목이 1e6px 였다), flex-basis·그리드 트랙 `%` 도. MaxContent 탐색에서 대리 폭을 채운 채 돌아온 경계 잎은 shrink-to-fit 폭으로 보고한다(`measure_boundary`).
- 단위 없는 `0` 은 길이 속성에서 파싱 때 `Length(0, Px)` 가 된다(1q, `css::unitless_zero_as_length` — `var()` 치환 뒤에도). 레이아웃·taffy 브릿지는 `Number` 를 길이로 읽지 않으니, 새 길이 속성을 전용 파서로 읽게 되면 같은 승격을 거칠 것(`line-height` 처럼 숫자가 뜻을 갖는 속성은 제외).
- 실사이트의 `<body>` 는 거의 늘 **경계 잎**이다(절대 위치 자식 하나면 `is_native_block` 이 거짓 — 호환성 3차 5s): 페이지 대부분은 taffy 가 아니라 레거시 block/inline/flex/grid/table 이 배치한다. taffy 브릿지만 고치면 실사이트엔 안 보인다. 레거시에서 가로 크기는 `content_width_value`(`box-sizing` 반영 내용 폭)·`clamp_width`(`max-width` 다음 `min-width`, 크기 탐색 중 `%` 한계 무시)로 읽는다(5m) — 폭을 새로 정하는 레거시 경로를 만들면 이 둘을 지날 것(`length_value(node, "width", …)` 를 직접 쓰지 말 것). 클램프된 `auto` 블록 폭은 지정 폭처럼 auto 여백을 나눈다. flex 는 주축 한계가 있는 줄만 §9.7 동결 루프(`resolve_limited_flex`)로 간다.
- 인라인 요소는 줄을 나누지 않는 원자다(`layout_inline_sequence_no_wrap`). 예외 하나(4차 3c-2): **한 줄 전체보다 넓은** 쪼갤 수 있는 인라인(`inline::is_splittable_inline` — 3b 의 블록 쪼개기와 같은 판정)은 `layout_inline_children` 이 자기 줄들을 따로 주고 줄 폭으로 배치해 안에서 줄바꿈한다(새 줄에서 시작 — Chrome 은 앞 줄을 이어 씀, 근사). 크기 탐색 중엔 안 한다.
- 인라인 크기 측정(`inline_content_size`·`inline_block_shrink_to_fit_width`)은 `display:none`·absolute/fixed 자식을 세지 않는다(`inline::takes_inline_space`, 4차 3c-1 — 배치와 같은 규칙). 숨은 글자·플라이아웃 폭이 우연히 맞춰 주던 레이아웃이 드러날 수 있다. legacy flex 의 세로 stretch 항목은 처음부터 컨테이너 폭으로 배치한다(상자만 늘리면 자식이 좁은 폭에 남는다 — 크기 탐색 중엔 안 늘림). legacy **행** flex 는 1패스에서 항목을 재기만 하고(`inline::measure_inline_block_node`) grow/shrink 뒤 최종 폭으로 한 번 배치한다(`layout_flex_item_at_width`, 4차 3단계 S6) — 배치한 상자의 폭만 바꾸는 길을 다시 만들지 말 것(자식이 기준 크기 폭에 남는다). 레거시 flex 의 줄과 간격(4차 5a′): **행**은 `flex-wrap: wrap`/`wrap-reverse` 로 줄을 나눈다(잰 폭 = 기준 크기를 `min-`/`max-width` 로 클램프한 바깥 폭 + 간격) — grow/shrink·`justify-content` 는 줄마다(`flex_line`), 줄은 `align-content`(`align_lines`)로 쌓고 줄 안은 `align-items`/`align-self`. 간격은 주축(행 `column-gap`, 세로 `row-gap`)·줄 사이(`row-gap`), `gap_px` 로 읽고 크기 탐색 중 `%` 간격은 0. 줄은 1패스에서 **잰** 폭으로 나누므로 S6 의 한 번 배치는 그대로다 — 줄 나누기 때문에 항목을 다시 배치하는 길을 만들지 말 것. shrink-to-fit 측정(`inline_block_shrink_to_fit_width`·`inline_content_size`)은 행 flex 의 `column-gap` 을 더한다(`flex::row_flex_measure_gaps`) — 행 flex 를 재는 새 측정 경로도 이것을 더할 것. **세로 flex 는 아직 줄을 나누지 않는다**(5차).
- absolute/fixed 상자의 높이는 2패스(`reposition_absolutes`)가 자손보다 **먼저** 정한다: `%` 높이(1p), 그리고 `top`·`bottom` 둘 다 + `height: auto` 인 비대체 상자는 포함 블록이 남긴 높이(5차 4c, CSS 2.1 §10.6.4 — `absolute::resolve_inset_height`). 1패스 높이와 다르면 그 상자를 1패스의 폭·여백·안쪽 여백을 px 로 고정하고 그 높이로 **다시 배치**한 뒤(flex 늘이기·가운데 정렬·자식 `%` 가 따라옴) 자기 스타일을 돌려놓는다 — 그 뒤에 자손을 옮긴다. legacy 세로 flex 는 `flex-wrap` 이면 정의된 높이, 없으면 px `max-height` 에서 줄을 나눈다(4c — 그때는 늘어나는 항목을 컨테이너 폭으로 미리 배치하지 않음). taffy 쪽 알려진 차이(4c 에서 발견, 손대지 않음): 경계 잎 flex 항목이 자기 `width` 와 `flex-grow` 를 둘 다 가지면 상자 폭이 선언 폭에 남는다(다음 항목 자리는 taffy 가 늘인 폭으로 맞음).
- `aspect-ratio`(4차 5a): 레거시는 `aspect_ratio`·`ratio_content_height`·`ratio_content_width`·`ratio_used_height`(`layout/properties.rs`)로 — 비율은 `box-sizing` 상자에, 비율 높이는 자식 `%` 의 확정 높이, `min-height: auto` + 스크롤 컨테이너 아님이면 내용만큼 자람. 높이를 새로 정하는 레거시 경로를 만들면 이 넷을 지날 것. 비율이 있는 상자는 taffy 고유가 아니다(`is_native_block` — taffy 에 자동 최소가 없음).
- 페이지 높이는 `DocumentView::document_height` 하나다(1q — 넘친 내용 포함, 캔버스 제외). 스크롤 상한·관찰 `page_height` 가 이것을 쓴다; 루트 상자 높이(`layout_root`)나 `view::document_height(commands)` 를 따로 쓰지 말 것.

### 상자 트리는 레이아웃 입구에서 한 번 손질한다 — `display: contents`·블록을 품은 인라인 (호환성 4차 3a·3b)
- `layout_tree_with_viewport` 가 맨 먼저 `layout::box_tree::prepare` 로 스타일 트리의 **사본**을 손질한다(손질할 것이 없으면 빌림): `display: contents` 를 펼치고(3a), 흐름 안 블록 수준 자식을 가진 쪼갤 수 있는 인라인(아토믹·대체 요소·폼 컨트롤 아님)을 `display: block` 으로 바꾼다(3b — Chrome 의 블록 앞뒤 쪼개기의 근사, 상자 = 조각의 합집합). 그래서 레이아웃 경로(block·인라인 런·flex·grid·table·taffy 브릿지)는 `node.children` 을 그냥 돌아도 된다 — 대신 **레이아웃 코드에서 `"contents"` 를 따로 판정하지 말고**, 레이아웃을 도는 새 공개 입구를 만들면 같은 펼침을 지날 것(`layout_code_iterates_children_only_through_flattened_children` 가 소스로 지킴). 루트의 `contents` 는 `block`, HTML 의 unusual elements(`input`·`select`·`textarea`·`img`·`video`·`iframe`·`canvas`…)와 인라인 `svg` 는 `none`, `<button>` 은 예외 아님(자식이 그려짐).
- **`display: -webkit-box`/`-webkit-inline-box` 도 여기서 바꾼다**(5차 4c — `box_tree::map_webkit_box`): 세로(`-webkit-box-orient: vertical`/`block-axis`) + 1 이상의 `-webkit-line-clamp` 면 블록(인라인이면 inline-block) + 줄 자르기, 아니면 `flex`/`inline-flex`(orient → `flex-direction`, `-webkit-box-pack`/`-align` → `justify-content`/`align-items`, 항목의 `-webkit-box-flex` → `flex-grow` 와 `flex-shrink` — 기본 0). 적용되지 않는 `-webkit-line-clamp` 는 사본에서 지운다 — 레이아웃의 `line_clamp::line_clamp` 는 그 속성만 읽으니 다른 곳에서 `-webkit-box` 를 따로 판정하지 말 것. 줄 자르기 상자는 taffy 고유가 아니다(`is_native_block`) — legacy block(`block::layout_node_sized`)·inline-block(`inline::layout_inline_block_node_as`) 두 길이 자식 배치 뒤 `line_clamp::clamp` 로 auto 높이를 N 번째 줄 아래로 줄이고 그 줄 끝 글을 "…" 로 바꾼다(레이아웃 사본의 글 노드 — 관찰·이름은 DOM 글 그대로). 높이를 새로 정하는 legacy 상자 길을 만들면 같은 훅을 지날 것. N 줄 뒤 줄은 숨기지 않는다(Chrome 처럼 `overflow` 가 자름).
- 상자가 없는 `contents` 요소의 흔적은 들어 올린 자식의 `StyledNode::contents_ancestors`(안쪽 먼저, 레이아웃 사본에서만 채움)뿐이다. 상자에서 요소를 찾는 새 소비자는 이것도 볼 것 — 지금 보는 곳: `view::contents_ancestor_href`(링크 표시), mb-agent `DomIndex::collect_rects`(합집합 rect·숨김)·`index::find_rect`/`contents_click_rect`(클릭 = 넓이 있는 첫 상자). 호버·히트·링크 이동은 DOM 경로라 따로 할 것이 없다. JS rect 는 0/빈 목록(Chrome 과 같음).

### `element.rs` 에 NUL 바이트
- `crates/mb-page/src/js/element.rs` 주석에 `"\0STALE"` 이 리터럴 NUL 로 들어 있어(첫 8KB), 에디터·도구에 따라 바이너리로 취급된다 (Claude Code 의 Edit 이 거부, 일부 grep 은 조용히 건너뜀). 수정은 인코딩을 보존하는 스크립트로, 검색은 `grep -a`.

### 인라인 런은 펼쳐진다
- 블록 흐름 부모의 연속된 인라인 수준 자식(텍스트·`span`·`label`·`input`·`button`…)은 `inline::group_block_children` 가 런으로 묶어 줄 상자로 배치한다. 레이아웃 트리에 익명 래퍼는 없다 — 런의 박스들이 부모 children 에 바로 들어간다. taffy 브릿지에선 런 하나가 boundary leaf 하나(`BoundaryContent::InlineRun`)이고 `walk` 가 펼친다. `build_taffy_node` 와 `walk` 는 같은 `native_child_slots` 로 짝지어야 한다.
- 경계 잎(legacy 가 배치하는 서브트리)은 taffy 에게 `boundary_taffy_style` 로만 보인다 — flex/grid 부모가 읽는 항목 속성(`flex-grow/shrink/basis`·`align-self`·`grid-row/column`)을 거기 넘겨야 하고, taffy 가 measure 에 주는 확정 폭은 **테두리 상자**용(자기 여백을 이미 뺌)이라 legacy 에는 여백을 더해 넘긴다(`measure_boundary`, 호환성 3차 R2). 단 잎의 자기 `width` 가 `%` 면 taffy 가 이미 그것으로 크기를 정했으니 legacy 에는 **포함 블록 폭**을 준다(`NodeBoundary::legacy_width`, 5f — 안 그러면 `%` 를 두 번 곱한다). 크기 탐색(MaxContent/MinContent)은 1e6/0 대리 폭으로 배치한 뒤 줄 폭으로 다시 잰다(`probe_sizes_to_lines`).

### 스크립트가 보는 뷰포트·쿠키 (호환성 4차 2b)
- 스크립트는 첫 프레임 **전에** 돈다. `matchMedia`·`screen` 은 `BrowserState::set_viewport(폭, 페이지 높이)` 로 받은 값을 본다(에이전트가 만들 때·창 크기 바꿀 때 부름, 기본 1280×800). 그 뒤는 `display_list` 가 프레임마다 `@media` 와 같은 값(폭, 창 − 크롬)을 넘긴다 — 새 임베더도 첫 문서를 불러오기 전에 `set_viewport` 를 부를 것.
- `getComputedStyle` 은 엔진 스타일 패스를 **요청 때** 돌린다(`js/computed_style.rs`, 문서 리비전·뷰포트로 캐시). 시트는 보기와 같은 문서 순서 목록(5차 3c2 — `js/sheet_list.rs`): `JsRuntime::set_page_css`(링크가 아닌 바탕 시트 — `install_document` 가 넘김)가 맨 앞, 그다음 트리 순서로 `<style>`·켜진 링크 시트. 새 임베더가 런타임을 만들면 `set_page_css` 도 부를 것.
- `crypto.getRandomValues`/`randomUUID` 는 **늘 OS 난수**(`getrandom`, `js/crypto.rs`)다 — 에이전트의 고정 시드는 `Math.random` 만 정한다. 페이지가 만드는 토큰(PKCE·nonce·CSRF)이 시드로 예측되면 안 되므로, `crypto` 를 `Math.random`·시드에서 끌어오는 길(테스트 편의용 결정적 모드 포함)을 만들지 말 것(4차 2b 보안 결정).
- `document.cookie` 는 `BrowserState` 의 세션 저장소(`js::SharedCookieJar`)다. 새 런타임은 `JsRuntime::with_session` 으로 같은 저장소를 받아야 한다(`with_options`/`new` 는 빈 저장소 — 테스트용). HTTP 쿠키와는 안 섞인다(D8 b).

### 커스텀 요소 반응 (호환성 4차 2c)
- `js/custom_elements.rs` 는 **맨 마지막에** 등록되어 다른 모듈이 깐 트리·속성 메서드를 감싼다(반응 = 그 메서드가 돌아갈 때). DOM 을 바꾸는 새 JS 메서드·세터를 만들면 그 파일의 감싸기 목록에도 넣을 것(안 넣으면 그 길로 넣은 커스텀 요소가 업그레이드·`connectedCallback` 을 못 받는다).
- 그 바로 앞에 **늘 켜진 스크립트 삽입 감싸기** `js/insertion.rs`(5차 0단계 P1, 3b 가 준비·실행)가 노드를 넣는 JS 메서드(`appendChild`·`insertBefore`·`replaceChild`·`append`·`prepend`·`before`·`after`·`replaceWith`·`insertAdjacentElement`)와 준비를 부르는 세터(`HTMLElement.prototype` 의 `textContent`·`innerHTML`·`src`, `setAttribute('src')`, `HTMLScriptElement.prototype.text`)를 감싼다: 원래 호출이 **끝난 뒤** 새로 연결된 하위 트리에서 `document.createElement[NS]` 가 만든 미시작 `<script>` 를 한 번 "준비"한다 — 인라인은 그 자리에서 `Ctx` 로 평가(라벨 `{문서}#dynamic-n`), 외부는 막는 받기(`http(s)` 만 — `data:`·`blob:`·빈 `src` 는 `error`) 뒤 **작업 큐**(`DynamicScripts`, FIFO — 받기가 막는 호출이라 도착 순서 = 삽입 순서; `async=false` 도 같은 큐)에 넣고, `JsRuntime::drain_pending_jobs` 의 `run_script_tasks` 가 돌린 뒤 `__mb_script_settled` 로 `load`/`error` 를 쏜다(스크립트가 던져도 받기가 됐으면 `load`). 모듈(3d)은 외부·인라인 모두 작업으로(아래 "ES 모듈"), `type=importmap` 은 그 자리에서 합치고, 클래식 `nomodule` 은 시작만 하고 안 돈다. 상한 2,000/문서(넘으면 경고 한 줄). 같은 감싸기가 3c 의 `<link>` 도 준비한다(`createElement` 로 만든 링크의 연결 + 연결된 링크의 `setAttribute('href'|'rel')`·`HTMLLinkElement` 의 `href`/`rel` 세터 — 아래 "링크 시트"); 빠른 길(감쌀 게 없음)은 미시작 스크립트·링크가 **둘 다** 없을 때뿐. 노드를 넣는 새 JS 메서드는 **두 목록 모두**에 넣을 것. `innerHTML`·`insertAdjacentHTML` 은 이 감싸기를 안 지난다(파서 삽입 = already-started, HTML). 삽입 훅은 JS 호출 안이다 — 거기서 런타임 잠금을 다시 잡는 Rust 진입점(`execute_script`·`context.with`)을 부르지 말 것(5차 설계 리뷰 1번). 전역 `HTMLElement` 는 생성 가능한 함수로 바뀌어 있다(프로토타입은 그대로).
- `:defined` 는 4차 동안 **항상 참**이다(N5 나, 4d — `dom_select.rs` 주석·테스트 `defined_is_always_true_in_round_4`). 2c 레지스트리의 정의 상태를 읽지 않는다 — 모듈(D3)이 없으니 모듈이 정의하는 커스텀 요소가 영원히 정의되지 않아 `:not(:defined){visibility:hidden}` 에 숨기 때문. **5차 3단계 끝에도 항상 참으로 둔다**(사용자 결정 2026-12-05 "항상 참 유지" — ES 모듈·전역 `CSSStyleSheet` 뒤 N5 는 정의 안 된 커스텀 요소 44 → 22, 23 사이트 `나 → 가` 0; 우리 엔진은 아직 Chrome 이 하는 정의 일부를 못 해(Shadow DOM·받지 못한 스크립트) 명세로 바꾸면 Chrome 이 보이는 것을 숨길 수 있다). **6차에 Shadow DOM 을 넣을 때 다시 볼 것.** P(`r4-sel-p`): 코퍼스에 `:not(:defined)` 숨김 규칙 0, 정의 안 된 커스텀 요소 42(github·mdn·google). probe 의 what-if(`examples/compat_support/defined_probe.rs`)는 시트를 고쳐 쓰고 DOM 에 표시를 달므로 **probe 맨 끝에서만** 돈다 — 그 뒤에 다른 열을 재지 말 것.

### 떼어 낸 노드는 살아 있다 (호환성 4차 2a-keep)
- `removeChild`·`remove()`·`replaceChild`·`replaceWith`·`textContent =` 는 노드를 **떼어 놓기만** 한다(부모 없음, 슬롯은 살아 있음 — 스크립트가 다시 넣을 수 있다. jQuery `buildFragment` 가 그렇게 씀). tombstone 은 `innerHTML =` 의 옛 자식뿐. 떼어 낸 서브트리는 문서가 바뀔 때까지 아레나에 남는다(GC 없음). 스타일·레이아웃·에이전트 색인은 `roots()` 에서만 걸으니 떼어 낸 노드는 그려지지도 관찰되지도 않는다 — 노드를 찾는 새 걸음을 만들면 아레나를 훑지 말고 루트에서 걸을 것. 다시 붙이는 길은 늘 `check_insert`(R3)를 지난다.
- 이벤트 경로(4차 2a·2a-cap): 연결된 노드는 `… → <html> → document → window`(엔진 입력도), 캡처(조상, 루트 먼저) → 대상(캡처 먼저) → 버블. 비버블 이벤트도 Rust 가 전체 경로를 넘긴다(캡처용). `add/removeEventListener` 정의는 `event.rs` 한 곳(요소·document·window 에 복사). 디스패치는 `event.rs` 의 `runPath` 하나 — 새 이벤트 종류를 쏠 때 따로 리스너를 부르지 말고 `__mb_dispatch_chain`/`__mb_dispatch_global`/`dispatchEvent` 를 쓸 것.
- 라이브 컬렉션(`getElementsBy*`)은 `Document::tree_revision()`(모양만)·`revision()`(속성 포함)을 캐시 키로 쓴다. 트리 모양을 바꾸는 새 `Document` 메서드는 `touch()` 가 아니라 `reshape()` 를 부를 것(안 그러면 태그 컬렉션이 낡는다).

### JS 래퍼는 노드마다 하나
- `__mb_make_element(id)` 는 같은 id 에 항상 같은 객체를 돌려준다 (Preact 가 노드 expando 를 씀). 래퍼에 상태를 달아도 되지만, 문서가 바뀌면 런타임째 버려진다.

### 레이아웃 경로 ≠ DOM 경로
- 레이아웃 트리는 `display:none` 자식(`<head>`, `<script>`, `<style>`)과 공백 텍스트를 뺀다. 그래서 레이아웃 자식 인덱스로 만든 경로를 DOM 에서 풀면 엉뚱한 노드가 나온다 (G1 에서 hover/포커스가 이 버그였음). 노드를 가리킬 땐 **NodeId** 를, 경로가 필요하면 `dom_path_for_node` 로 DOM 기준 경로를 만든다.

### 창 크기는 CSS px (논리), 버퍼는 물리 픽셀
- `mb_shell::window::run` 의 콜백은 `Frame` 을 받는다: `frame.width/height` 와 `WindowInput.mouse_position` 은 **논리(CSS px)**, 그리기는 반드시 `frame.present(&commands)` 로 (기기 배율만큼 `scale_display_list` 후 물리 버퍼에 래스터). 물리 크기를 레이아웃에 넘기면 Retina 에서 글자가 반 크기가 되고 에이전트 관찰도 달라진다.

### NodeId 는 문서마다 재사용
- 이동·뒤로·새로고침마다 새 `Document` 가 생기고 NodeId 가 0 부터 다시 매겨진다. NodeId 를 문서 밖으로 들고 다니면(에이전트 요소 ID 등) 반드시 `BrowserState::document_generation()` 과 짝지을 것.

### Workspace split
- **orphan impl**: 타입을 다른 crate 로 옮기면 그 타입의 inherent impl 도 같이 옮겨야 함 (E0116). `impl Color { WHITE/BLACK }` 가 별도 파일에 있어서 마이그레이션 중 깨졌음.
- **unused-import warning**: `pub(crate) use mb_dom::html` 처럼 `#[cfg(test)]` 만 쓰는 경우 일반 빌드에서 경고. `#[cfg(test)] pub(crate) use ...` 로 분리.
- **`cargo build` vs `cargo build --tests`**: 일반 빌드만 통과하고 테스트 빌드에서 unresolved import 가 나는 케이스 있음. CI 전에 항상 `--tests` 로 한 번 더 확인.

### rquickjs
- closure 에서 `Ctx<'js>` + 다른 lifetime-bearing arg 를 같이 받으면 HRTB 통합 불가. 해결: **flat-hook 패턴** — 모든 Rust 콜백은 primitive (u32/String/bool/Vec) 만 받고 wrapper instance 는 JS bootstrap 이 `Object.defineProperty` 로 조립.
- `IntoJs` 가 plain tuple 미지원 — `convert::List<(...)>` wrapper 필요.

### cssparser 0.38 / selectors 0.42
- `Parser<'i, 't>` → `Parser<'i>`, `ParserInput` 제거 (`Parser::new(&str)` 직접). `ParseError`/`BasicParseError` 에서 lifetime 과 `location` 이 빠졌고, `UnexpectedToken`/`AtRuleInvalid` 는 payload 없는 unit variant → 우리 `css::ParseError.position` 은 basic 에러에서 0.
- `input.new_custom_error(e)` → `cssparser::ParseError::custom(e)`.
- selectors: `NonTSPseudoClass`/`PseudoElement` 의 `type Impl` 제거, `parse_non_ts_pseudo_class(&self, name: &str)` (location 인자 없음), `matches_selector` 는 element 를 by-value 로 받음 (`MatchingElement` 는 Copy).
- 둘은 버전이 묶여 있다 (selectors 가 cssparser 를 re-export 타입으로 노출) — 항상 같이 올릴 것.

### taffy 0.15
- `AlignItems`/`AlignContent`/`JustifyContent` 가 enum → struct + 상수 (`AlignItems::FLEX_START`). `align_items`/`align_content`/`justify_content` 필드는 `Option` 아님 (미지정 = `NORMAL`).
- `min_size`/`max_size` 는 `Size<LengthPercentageAuto>` (`size` 는 여전히 `Dimension`).
- `compute_layout_with_measure` 콜백이 `(LayoutInput, NodeId, ctx, &Style) -> LayoutOutput` — leaf 는 `taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, measure)` 로 감싼다.

### tiny-skia
- `Paint::default()` 의 `anti_alias = true` (docs 와 다름). 픽셀 핀 테스트가 partial coverage 로 깨지므로 `paint.anti_alias = false` 명시 필요.
- `gradient_transform` 은 `local → canvas` 방향.

### winit
- `mb_shell::window::run` 은 **Escape = 창 종료**다. 에이전트 세션을 쥔 창(`mb-mcp --window`)은 `run_with(…, escape_quits: false, …)` 로 Escape 를 `WindowInput::escape_pressed` 로 받는다 — 안 그러면 Escape 한 번에 이후 호출이 전부 `browser_closed`.
- winit `KeyEvent.text` 가 control char 도 흘려보냄 — `is_control()` 필터 안 걸면 input 박스에 invisible char 박힘.
- IME(5차 1e): 셸은 `Frame::set_ime` 로 켜고 끈다(안 부르면 끔) — 새 임베더는 프레임마다 `BrowserState::ime_request()` 로 채울 것(안 그러면 한글이 자모로 풀려 `KeyEvent.text` 로 들어온다). 조합 중엔 `KeyEvent.text` 를 버린다. 한 프레임에 `Commit` + `Preedit` 가 같이 오므로 `WindowInput::ime` 는 `Vec`. 한 줄 칸은 `input::edit_line_ime`(끝 `composing` 바이트 상태를 칸마다 들고 있을 것). 비밀번호 칸은 IME 를 끄고, 와도 넣지 않는다. 창 확인은 `MB_IME_TRACE=1`(키·IME 글자는 IME 가 켜진 칸에서만, 그 밖은 `<redacted>`). **알려진 OS 한계**: macOS 기본 한국어 IME 는 IME 를 켠 뒤 첫 키를 조합하지 않고 바로 넣는다(winit 이 `Ime::Enabled` 전에 키 글자로 넘김 — 첫 낱말의 첫 자모가 갈라짐; Apple 포럼 783005·Qt QTBUG-136128, 앱 쪽 우회 없음 — compat-round5.md 1e 메모). 고치려고 셸에서 키 글자를 조합으로 바꾸지 말 것(IME 상태에 그 자모가 없다). 확정 직후 같은 글자가 키로 다시 오지는 않는다(winit 이 막음 — 창 확인 2026-12-05).
- GUI 검증은 메인 스레드 blocking 이라 백그라운드 task 로 못 돌림. `cargo run --bin mb-shell` 로 직접 확인.
- 창은 **필요할 때만 프레임을 돈다**(유휴 CPU, 2026-12-05): 프레임 클로저는 `NextFrame`(`Idle` | `After(지연)`)을 돌려주고 셸은 `ControlFlow::WaitUntil` 로 잔다 — `BrowserState::next_frame_delay(frame.clock_ms)`(다음 캐럿 토글 500ms·다음 JS 타이머 마감·rAF 면 0 → 16ms 간격). `wants_continuous_redraw` 로 프레임마다 다시 요청하지 말 것(캐럿이 깜빡이는 동안 페이지 전체를 매 프레임 래스터해 100%). 캐럿 위상은 창이 프레임마다 `set_caret_clock(frame.clock_ms)` 로 정한다(그 프레임 한 번만 — 에이전트 프레임은 예전처럼 `frame_index` 30프레임 주기, 벽시계가 픽셀에 안 샌다); mb-mcp 는 에이전트 작업 **뒤**, `compose` 바로 앞에서 부른다. `Frame::present` 는 직전 표시 목록과 비교해(`render::damage_between`) 같으면 래스터·present 를 건너뛰고, 글자 아닌 명령만 바뀌었으면 그 영역만(`rasterize_region_into` — 닿지 않는 명령은 셰이핑 전에 뺌, 전체 래스터와 픽셀 동일) 다시 그린다. 남는 비용은 softbuffer CG 백엔드의 present(DeviceRGB 이미지를 CA 가 매번 전체 색변환, 토글당 수 ms).

### ureq
- ureq 는 헤더 이름을 wire 에 lowercase 로 보냄 (RFC 9110 §5.1 적합). 헤더 contains 검증 테스트는 `to_ascii_lowercase()` 후 비교.
- redirect 정책: 301/302/303 → GET 다운그레이드 + body drop, 307/308 → method+body 유지.
- body cap 50 MB (`limit().read_to_vec`).

### 디자인 토큰
- 크롬·오버레이 색은 `mb_page::palette` 에서만 가져온다 (시안 "Agent Browser" 보드 1). 주황(사람) 위 글자는 늘 ink. 새 색이 필요하면 palette 에 이름을 붙여 추가 — `Palette` 필드 + `LIGHT`·`DARK` 두 값 + `tokens!` 목록 (docs/concept.md "다크 모드").
- 토큰은 함수다(`p::ink()`): 지금 스레드의 테마 값. `const`/`static` 에 담거나 프레임을 넘겨 캐시하지 말 것(테마 전환이 안 먹는다) — 상태 문구처럼 오래 들고 있을 색은 `palette::Tone` 으로. 역할 색 채우기 위 글자는 `on_fill`(`page` 는 다크에서 검정). 에이전트에게 가는 픽셀(스크린샷)은 `with_theme(Light)` 안에서 그린다.
- 크롬 아이콘을 시안 SVG 그대로 그리려면 `chrome::refresh_icon_pixels` 처럼 `resource::decode_image` 로 2배 래스터 → `DisplayCommand::Image`(호환성 5차 1f). SVG 래스터는 **투명을 흰색에 눕힌다**(`decode_svg`) — SVG 맨 앞에 그 자리의 바탕 `<rect>`(쉼·호버 색)를 깔고, 캐시 키에 잉크·바탕 색을 둘 다 넣을 것(빠뜨리면 다크·호버에서 흰 사각형 또는 지난 테마 색). 선 그리기 명령(`StrokePath`)은 6차 후보.
- 관전 창의 대화상자(뷰어·허용 사이트)는 모달이다 — 열린 프레임엔 `page_input` 을 비워 클릭·키가 페이지·주소창에 안 가게 한다. 새 대화상자를 만들면 같은 자리(`window_mode` 의 모달 라우팅)에 넣고, 글자 칸은 `input::edit_line` 을 쓸 것.
- 오버레이 글자에 `⋮` 같은 기호를 쓰지 말 것 — 패널 폰트에 글리프가 없어 깨진다. ✓/✗ 도 글리프 대신 `overlay` 의 그린 아이콘.
- ID 배지 자리는 `overlay::place_badges`(순수 함수)가 정한다 — 배지를 그리는 새 경로를 만들면 `text_obstacles` 와 `page_area` 를 같이 넘길 것 (안 넘기면 배지가 글자·크롬을 덮는다). 프레임마다 도는 코드라 문서 전체를 훑는 일(화면 밖 글자 측정 등)은 먼저 위치로 거를 것. 규칙은 docs/concept.md "배지 자리".
- `CHROME_HEIGHT` 는 에이전트 클릭 좌표·스크린샷 자르기·창 크기와 묶여 있다. 크롬 줄을 창 종류마다 다르게 하거나 아래쪽 바를 두지 말 것 (docs/concept.md "디자인 적용"). 페이지 위에 띠를 겹쳐 그리는 것도 안 된다(에이전트만 보는 영역이 생김). 크롬에 임베더 것을 넣을 자리는 툴바 `accessory_width`(알약)와 탭 줄 `strip_reserved`(좁은 창의 에이전트 바) 둘 — docs/concept.md "좁은 창".

### CSS 파서는 조용히 버린다
- 선언 값은 `parse_entirely` 안에서 읽혀서, 전용 파서가 없는 속성은 토큰이 둘 이상이면(`border: 1px solid`, 쉼표 목록) **선언 통째로** 사라진다(`calc()` 등 수학 함수는 5a 부터 한 값 — 아래 "`calc()`" 절). `!important` 는 1a 부터 파싱된다 — 값 파서는 `!` 앞까지만 보고(`parse_until_before(Bang)`), 플래그는 `Declaration::important`, 캐스케이드는 두 패스(작성자 일반 < 인라인 일반 < 작성자 중요 < 인라인 중요). 새 값 파서도 `!` 를 신경 쓸 필요 없다. 지원 안 하는 의사 클래스 하나가 있으면 **규칙 통째로**(콤마로 묶인 셀렉터까지 — 단 `:is()`/`:where()` 인자 목록은 관대해서 못 읽는 인자만 빠진다, 4a; 의사 요소·`::-webkit-*` 는 유효하고 아무것도 안 맞는다), `@media`·`@layer`·`@supports` 외 at-rule 은 **본문 통째로**(`@container`·`@keyframes`·`@font-face`…). 실사이트에서 "왜 이 스타일이 안 먹지?" 는 먼저 `css::parse_with_report` 로 확인.

### 테두리 키와 CSS 전역 키워드 (호환성 3차 1b)
- 테두리는 표준 longhand 이름이 아니다: 폭 = `border-{side}`(레이아웃의 `edge_sizes(node, "border")` 가 읽음), 스타일 = `border-{side}-style`, 색 = `border-{side}-color`(페인터가 단일 `border-color` 보다 먼저). `border`·`border-{side}`·`border-width/-style/-color`·`border-{side}-width` 파서가 이 키로 펼친다. 스타일 패스가 명시적 `none`/`hidden` 면의 폭을 0 으로 만든다 — 스타일 키가 없는 폭(UA 기본)은 그대로 그려진다. 진짜 longhand 체계로의 전환은 4차 후보.
- `inherit/initial/unset/revert/revert-layer` 와 `all` 은 스타일 패스(`resolve_css_wide_keywords`)와 캐스케이드(`apply_all`)가 푼다 — 소비자 코드가 `Keyword("inherit")` 를 볼 일은 없다. "초기값" = 맵에 값 없음(소비자의 기본값). 상속 속성 목록은 `style::INHERITED_PROPERTIES` 하나 — 상속을 추가하면 거기에.
- 새 shorthand 를 파싱하면 `css::longhands_of` 에도 넣을 것(전역 키워드가 longhand 마다 가도록).
- 4차 5a 부터 `gap`(·`grid-gap`)·`overflow`·`flex-flow`·`grid-area` 는 **단축**이다(`css/layout_values.rs`·`css/grid.rs`): 저장되는 키는 `row-gap`/`column-gap`·`overflow-x`/`-y`·`flex-direction`/`flex-wrap`·`grid-row`/`grid-column`(+ 영역 이름 `grid-area`, 슬래시 형식이면 `Keyword("auto")` — 영역 이름으로 보지 말 것). 소비자가 `overflow`·`gap` 키를 폴백으로 읽는 코드는 남아 있지만 그 키는 비어 있다 — 새 소비자는 축 키만 읽을 것. `overflow` 축 사이의 계산값 규칙(`visible`→`auto`·`clip`→`hidden`)은 스타일 패스 `resolve_overflow_axes` 가 한다. `grid-gap`·`grid-row-gap`·`grid-column-gap` 은 `properties::GRID_GAP_ALIASES`(Chrome 별칭 — `chrome_alias` 가 `-webkit-` 표 다음에 봄).
- 그리드 줄 `GridLine` 은 4차 5a 부터 `Copy` 가 아니다: `Index(i32)`(음수 = 명시 그리드 끝에서, 0 없음)·`Span(u32)`·`Named(이름, n)`. 레거시는 `layout/grid.rs` `LineContext` 가 줄 이름·템플릿 영역의 `-start`/`-end`·음수를 풀고 거꾸로 된 줄을 바꾼다. taffy 브릿지는 이름을 `Auto` 로(이름·영역이 있는 그리드는 레거시라 taffy 에 오는 이름은 찾을 줄이 없다), 줄 번호는 `i16` 로 클램프.
- 버림 분류표(3차 0b)에 4차 5a 부터 `spec-invalid`(browser-too) 행이 있다 — **나열한 값만**(그리드 줄 `0`·`span 0`, `report::spec_invalid`). 명세상 무효인 다른 값을 넣으려면 문서 표부터, 옛 정의 열(`decl_drop_total_ours_5a0`)은 그대로.

### `var()` 는 계산값 시점에 (호환성 3차 1c)
- `--*` 와 `var(` 가 든 값은 `Value::Unparsed { shorthand, raw }`(원문)로 캐스케이드를 지나고, 스타일 패스가 치환 → 재파싱한다(`style/variables.rs`). 소비자 코드는 `Unparsed`·`Var` 를 볼 일이 없다. 실패는 `unset`(앞선 선언으로 안 돌아감). 커스텀 속성은 정의한 노드에서 치환된 글로 상속(`CustomScope`). 새 shorthand 파서를 만들면 `css::longhands_of` 에 넣어야 `var()` 가 든 그 shorthand 가 longhand 마다 펼쳐진다.
- cssparser 의 `parse_nested_block` 은 클로저를 **`parse_entirely`** 로 돌린다 — 블록의 남은 토큰을 다 소비하지 않고 `Ok` 를 돌려주면 에러가 된다(1c 의 `var(--x, 폴백)` 버그). 일찍 끝내는 클로저는 나머지를 `next_including_whitespace_and_comments` 로 비울 것. 또 파서마다 중첩 블록 상한(`REASONABLE_NESTED_BLOCK_LIMIT` 75)이 있지만 **새 `Parser` 는 0 부터** 다시 센다 — 글을 잘라 새 파서로 재귀하는 걸음(폴백 치환)은 그 상한의 보호를 못 받으니 깊이를 직접 넘길 것.
- 치환 결과는 `MAX_SUBSTITUTED_LEN`(64KiB)을 넘으면 invalid — 두 배씩 커지는 `var()` 사슬 방어. 치환·`var(` 탐지 걸음은 블록·폴백·사슬 고리마다 재귀하므로 깊이를 넘겨 받아 `css::MAX_VAR_NESTING` 에서 멈춘다 — 새 재귀 걸음을 더하면 같은 깊이를 지나게 하고 `crates/mb-style/tests/var_depth.rs`(자식 프로세스·2MB 스레드)에 모양을 더할 것.

### `@media` 는 평가된다 (호환성 3차 2.1)
- 규칙은 `Rule::media`(감싼 블록, 중첩은 `parent` 사슬 = AND)를 달고, 스타일 패스가 시작할 때 `media::evaluate_blocks` 로 블록마다 한 번 평가한다 — 노드마다 평가하지 말 것. 평가 입력은 `MediaContext`(페이지 뷰포트 = 창 − `CHROME_HEIGHT`)뿐, 나머지는 상수(라이트·hover·fine·1dppx·scripting) — 관전 창의 Retina·OS 테마가 페이지에 새면 안 된다(결정성). `matchMedia` 를 만들면 `css::media::evaluate` 를 쓸 것.
- `<link media>`·`<style media>` 는 `css::media::scope_sheet` 로 `@media` 블록이 되어 들어간다 — 시트를 만드는 새 경로를 만들면 같은 함수를 지날 것. 5차 3c2 부터 시트는 `<style>`·링크마다 **하나씩, 문서 순서**다(아래 "시트 목록").
- 높이는 뷰 캐시 키에 직접 안 들어간다: 키는 `media_results`(블록 결과 비트셋)·`vh_height`(스타일 패스가 `vh`/`vmin`/`vmax` 를 풀었을 때만 페이지 높이, 아니면 0 — `style_tree_reading_viewport` → `DocumentView::style_reads_viewport_height`, 5a). 스타일이 높이를 새 경로로 읽게 되면 `Viewport::read_height` 를 세울 것.

### `calc()` 와 뷰포트 단위 (호환성 3차 5a)
- 수학 함수는 `css/calc.rs` 가 `Value::Calc(Box<Calc>)` 로 파싱한다 — 선형 부분은 `CalcSum`(단위마다 계수, `*`·`/` 는 파싱 때 접힘), `min`/`max` 만 노드(`clamp` = `max(a, min(b, c))`). 단위 하나면 `Length`, 단위 없으면 `Number`. 무효(길이×길이·0 나누기·숫자+길이·비유한·`+`/`-` 공백 없음·중첩 32 초과)는 선언 버림. `Calc` 는 값 종류가 `Length` 인 속성에서만 받는다 — 새 단축 파서는 `parse_length_or_number`/`peek_starts_length` 를 쓰면 calc 가 따라온다. 길이를 px 로만 읽는 파서(그림자 `parse_length_token`)는 뷰포트 단위·calc 를 받지 말 것.
- 뷰포트 단위(`Unit::Vw/Vh/Vmin/Vmax`, `d/s/l`·`vi/vb` 철자는 `calc::length_unit` 한 곳)와 calc 의 em/rem/vw/vh 는 **스타일 패스**가 px 로 접는다(`Cascade::viewport`). 스타일 뒤 `Calc` 는 `%` 가 있을 때만 남는다(`px + %`) — `font-size`·`line-height` 는 완전히 px(`%`·em = 부모 / 자기 글꼴). 레이아웃은 `length_like(노드, 이름)`(`Px`/`Percent`/`Calc`, `resolve(기준)`·`has_percent`)로 읽는다 — **"폭이 있나" 를 `matches!(…, Value::Length(..))` 로 판정하지 말 것**(calc 를 auto 로 읽는다).
- taffy 브릿지는 `Dimension::calc` 를 만들지 않는다(`TaffyTree` 는 0 으로 푼다 — 5s). 상자 속성에 `Calc` 가 있는 노드와 **그런 자식을 가진 노드**는 고유가 아니다(`has_calc_box_property`) — 레거시가 맞는 기준으로 푼다.

### 그리드 트랙 목록 (호환성 3차 5b)
- `Value::TrackList(Arc<TrackList>)` — `tracks`·줄 `names`(없으면 빈 벡터)·`auto_repeat`(`repeat(auto-fill|auto-fit)`, `tracks[at]` 앞)·`calcs`(`TrackSize::Calc`/`TrackBreadth::Calc` 의 색인). `repeat(<n>)` 은 파싱 때 펼쳐지고(1000 트랙 상한), 자동 반복은 레이아웃이 센다(`layout/grid.rs::expand_axis` — 간격 포함, 크기 탐색 중엔 1번). 트랙 목록을 고치는 새 스타일 단계는 **`Arc::make_mut` 를 고칠 게 있을 때만** 부를 것 — 아니면 노드마다 1000 트랙·이름이 복사된다(퍼저 25 → 457ms). 소비자는 `list.tracks` 만 보지 말고 자동 반복을 고려할 것(레거시는 `expand_axis`, taffy 는 `grid_template`).
- 이름 배치: `grid-area: <이름>` 은 템플릿 영역 → 없으면 각 축의 `<이름>-start`/`<이름>-end` 줄. 줄 이름이나 `%` 트랙 calc 가 있는 그리드는 taffy 고유가 아니다(`grid_needs_legacy`).

### `@layer` 순위는 스타일 패스마다 문서 단위로 (호환성 3차 2.2)
- 규칙은 `Rule::layer`(시트 안 레이어 번호)만 들고, 순위는 `style_pass` 가 시작할 때 `css::layer::document_layer_ranks` 가 **모든 시트를 합쳐** 매긴다(같은 이름 = 같은 레이어, 후위 순서 — 자식 레이어 < 부모 직속 규칙). 시트 하나만 보고 순위를 정하지 말 것(뒤 시트·뒤 문장이 순서를 바꾼다). 캐스케이드 키는 `(순위, 특정성, 순서)` 이고, 중요 패스는 순위를 뒤집는다. 레이어 밖은 `UNLAYERED`(`u32::MAX`). `style` 속성은 레이어보다 먼저 비교되어 같은 중요도의 모든 레이어를 이긴다.
- 거짓 `@media` 안에서 처음 나온 레이어도 등장 순으로 순서에 든다(문서화된 근사).

### 색·별칭·`transform` (호환성 3차 후속 F2)
- 이름 있는 색은 CSS 148개 전부(`css/color.rs` 정렬 표). `currentcolor` 는 파서가 `Keyword("currentcolor")` 하나로 정규화하고 **스타일 패스가 색으로 푼다**(`resolve_current_color` — `color` 자신은 부모 색). 소비자 코드에서 `currentcolor` 키워드를 처리하지 말 것.
- `-webkit-` 별칭은 Chrome 이 받는 것(`properties::WEBKIT_ALIASES`)만 선언 파서가 **표준 이름으로 바꿔** 그 파서로 읽는다 — 선언 이름도 표준 이름이 된다. `-moz-`/`-ms-` 는 별칭이 아니다. 새 별칭은 이 표에(정렬 유지).
- 색 함수(4차 5b): `rgb`=`rgba`, `hsl`=`hsla` — 쉼표 문법(쉼표 뒤 알파, `rgb` 는 숫자·`%` 를 섞지 못함, `none` 없음)과 띄어쓰기 문법(`/` 뒤 알파, `none` = 0) 둘 다 `parse::parse_color_components` 한 곳. `oklch()`·`color-mix()` 는 일부러 버린다. **시스템 색**(`CanvasText`·`ButtonFace`… — `color::SYSTEM_COLORS`, Chrome 라이트 테마에서 잰 값, 결정성 때문에 고정)은 `parse_value` 가 아니라 **색 자리에서만** 색이 된다(`parse::system_color_value`/`parse_color_value` — 값 종류 `Color` 인 속성과 전용 파서의 색 자리). 이 이름들은 다른 데선 식별자(`transition-property: background`·영역 `menu`)라서다 — 색을 읽는 새 전용 파서는 `parse_color_value` 를 쓸 것.
- `var()` 가 든 단축의 재파싱이 어떤 longhand 를 안 내면 그 longhand 는 `initial` 이다(4차 5b, `style/variables.rs::reparse` — 명세의 단축 리셋). IACVT(`unset`)가 아니다 — 보고 수가 다르다.
- 그라디언트(4차 5c-3): 방향은 `GradientDirection::{To*, Angle(도), Corner}`, 정지점 위치는 `StopPosition::{Fraction, Px}`(px 는 페인트 때 그레이디언트 선 길이로 나눔), 방사형 중심은 `GradientKind::Radial { at }`. 그레이디언트 선·반지름은 `render::GradientGeometry::of` 한 곳 — 정지점 풀이와 래스터가 같이 쓴다(따로 계산하지 말 것). `background`·`background-image` 의 쉼표 층은 맨 위 이미지 한 장 + 마지막 층 색만 남긴다(아래 층은 안 그림 — 근사).
- 위치 값(4차 5c-4)은 `css/position.rs::parse_position` 하나 — 축 값은 `%`·`Calc` 합(끝에서 잰 오프셋 = `100% − o`). `background-position` 의 `%`·calc 는 **타일이 있을 때만**(`background-size` 가 있어 그림 크기를 앎) (상자 − 타일)로 풀리고, 타일 없는 옛 경로는 px 만 읽는다(스프라이트·늘리기 보존). `object-position`·`transform-origin`·`perspective-origin` 은 파싱만(원문 `Keyword`) — 변환은 여전히 상자 가운데 기준이라 원점을 반영하면 페인트·히트·클립이 같이 바뀐다.
- `transform` 의 이동은 px·`%`·0 만(`%` = `TransformOp::TranslatePercent`, 페인트가 테두리 상자 기준으로 풂), z 성분은 버림, `none` = 빈 목록. 다른 단위를 px 로 읽지 말 것.

### 셀렉터 규칙 색인 (호환성 3차 후속 F4)
- 캐스케이드는 노드마다 `Stylesheet::index`(`css/rule_index.rs`)가 주는 후보 셀렉터만 시험한다 — 오른쪽 끝 복합의 id/클래스/태그 버킷 + 범용 목록. 키는 `dom_select` 의 매칭 규칙과 같아야 한다(id·클래스 대소문자 구분, 클래스는 `split_whitespace`, 태그는 ASCII 대소문자 무시): **`dom_select` 의 `has_id`/`has_class`/`has_local_name` 을 바꾸면 색인 키도 같이**. 파싱 뒤 `rules` 를 고치면 `reindex()`. 동등성은 `with_flat_index()`(전부 범용) 와 비교하는 테스트·퍼저(`IndexMismatch`)가 지킨다.

### 상태 의사 클래스 = 속성 + 포커스 원인 (호환성 3차 4b)
- `:checked`·`:disabled`/`:enabled` 는 **속성**을 읽는다(`checked`·`selected`·`disabled`, `fieldset[disabled]` 자손, 단일 선택 `<select>` 에 `selected` 가 없으면 첫 option). 그래서 토글은 `Document::touch()` 로 리비전을 올려야 다음 프레임이 재스타일한다 — 새 상태 변경 경로(JS `.checked =` 같은 IDL 반사를 넣을 때)도 속성을 바꾸고 `touch()`. `:focus-visible` 은 `BrowserState::focus_from_keyboard`(포커스 이동 원인 `FocusCause`, Tab = 키보드)가 정하고 **뷰 캐시 키**에 들어 있다 — 포커스를 옮기는 새 경로는 `set_focus_path(경로, 원인)` 를 지나게. 텍스트 입력류는 원인과 무관하게 참(Chrome). `:focus-within` 은 포커스가 없으면 첫 비교에서 거짓.

- UA 숨김(`style/defaults.rs` `is_hidden_by_ua` — 캐스케이드 맨 아래라 작성자 CSS 가 이김)은 `[hidden]`·`input[type=hidden]`·`<template>`에 4a 부터 닫힌 대화상자 `dialog:not([open])`·닫힌 팝오버 `[popover]:not(:popover-open):not(dialog[open])` 가 더해졌다. 팝오버의 열림은 **속성이 아니라** `Document::popover_open` 이다(4a′ — `:popover-open`·UA 규칙이 둘 다 이것만 읽고, `set_popover_open` 이 `touch()`). 대화상자는 `open` 속성이 상태다. 여는 길은 `js/popover.rs`(`showModal`·`showPopover` 류)와 클릭 경로의 `popovertarget`(`state::find_popover_invoker` → `JsRuntime::invoke_popover`) 둘뿐이다. 새 여는 길도 이 둘을 지나게. `<dialog>` 래퍼만 태그별 프로토타입(`HTMLDialogElement.prototype`, `element.rs` `protoFor`)이다.
- `:target` 은 `Document::target` 하나를 읽는다(4b). 정하는 곳은 `BrowserState::indicate_fragment` 하나이고, 불러오기(`run_scripts` 끝)·같은 문서 링크(`navigate_to_fragment`)·프래그먼트가 바뀐 뒤/앞 이동에서만 부른다. **`pushState`/`replaceState` 에서 부르지 말 것**(HTML). 새 해시 이동 경로(예: 앞으로 `location.hash =` 세터)를 만들면 여기를 부르게. 불러온 URL 의 프래그먼트는 `navigation::keep_fragment` 가 응답 URL 에 다시 붙인다(요청으로 나가지 않으니).
- 4c 의 의사 클래스는 모두 속성을 읽는다(`value`·`placeholder`·`readonly`·`required`·`dir`·`lang`·`contenteditable`) — 새 상태 경로도 속성을 바꾸고 `touch()`. `:lang()` 의 요소 언어는 `Document::language_of` 가 **리비전마다 메모**한다(`touch()` 없이 `element_data_mut` 로 `lang` 을 바꾸면 메모가 낡는다). 기본 언어(`Document::default_language`)는 설치 때 `BrowserState::apply_default_language` 가 메타 → HTTP `Content-Language`(`HistoryEntry` 가 들고 다님)로 정한다.
### 생성 콘텐츠 = 이름 + 레이아웃 사본의 상자 (호환성 4차 5c-1 → 5차 4a)
- `::before`/`::after` 셀렉터는 요소 캐스케이드에서 여전히 아무것도 안 맞는다(`dom_select::match_pseudo_element` 거짓 — `querySelector('a::before')` 는 null). 스타일 패스가 요소마다 **따로** 의사 요소를 계산한다(`style/cascade.rs::generated_content` — 규칙 색인의 `generated` 버킷은 4a 부터 **모든** 의사 요소 규칙, `MatchingMode::ForStatelessPseudoElement`, 같은 정렬). 두 갈래: (1) **이름**은 지금처럼 선언된 `content`·`display`·`visibility` 만 읽는 글(`StyledNode::generated.before/after` — mb-agent `DomIndex`, accname §2F, `var()` 로 쓴 `content` 는 이름에 안 들어감). (2) **상자**는 전체 캐스케이드(`style/mod.rs::computed_values` — 요소와 같은 단계, 호스트가 부모: 상속·`var()`·em/rem·`currentcolor`)로 만든 `generated.before_box/after_box`(래퍼 `::before` 요소 + 글 잎 / `content: url()` 은 1em×1em `<img>` 잎 — 기본 200×150 이 아님, 4a 메모). 대체 요소·폼 컨트롤(`has_generated_boxes`)에는 상자가 없다.
- 상자는 **레이아웃 사본에만** 들어간다(`box_tree::prepare` 가 호스트의 첫·끝 자식으로 — `needs_copy` 가 생성 상자에서도 참이라 이제 거의 모든 페이지가 사본을 만든다). 합성 노드는 **호스트의 `NodeId`** 를 갖고 `StyledNode::pseudo: Some(PseudoPart{pseudo, item})` 로 구별한다(`item` 0 = 래퍼, n = n 번째 글/이미지 잎). 그래서 **`NodeId` 로 키를 삼는 표는 `pseudo` 를 같이 키로**: 클립 표·스크롤 멤버(`layout::BoxKey` — `From<NodeId>` 라 요소 조회는 그대로)·인라인 크기 메모(`(NodeId, Option<PseudoPart>, …)`). 새 `NodeId` 키 표나 페인트/히트/링크 걷기를 만들면 `BoxKey::of(styled)` 로. 생성 상자는 클립은 하지만 스크롤 컨테이너는 안 된다.
- 생성 상자는 **요소의 기하가 아니다**: `DomIndex` 사각형·에이전트 `find_*` 사각형·reach `first_boxes`/사실·JS 레이아웃 사각형(`getBoundingClientRect`)·Tab 포커스 id·`view::node_page_rect`·probe 의 `element_visible`/글 이상 걷기는 `StyledNode::is_generated()` 를 건너뛴다(그렇지 않으면 호스트 사각형이 의사 상자로 바뀜). 단 히트 테스트·링크 걷기는 생성 상자에서도 호스트로 간다(생성 글만 있는 링크가 닿는 이유 — enwiki 되돌아가기·d2 맨 위로). 새 기하 소비자도 이 둘 중 어느 쪽인지 정할 것.
- 폰트에 없는 **PUA 글리프**(glyph id 0 + 사용자 정의 영역)는 그리지 않는다(`raster/text.rs::skips_missing_glyph` — 셰이핑 경로는 건너뜀, 비트맵 경로는 전진만). 아이콘 글꼴을 못 받은 사이트에서 두부 대신 빈 칸.
- **absolute/fixed 인 float 은 float 이 아니다**(CSS 2.1 §9.7 — `float` 이 `none` 으로 계산). 인라인 줄 경로(`layout/inline.rs`)의 float 반복이 out-of-flow 를 안 걸러 그런 상자를 두 번 배치했다(깊이마다 두 배 — 4a 퍼저). 블록 경로는 out-of-flow 를 먼저 보고 `continue`. 새 배치 경로에서 float 를 모을 때도 `!is_out_of_flow` 를 같이.
- 남은 것: 이미지 프리페치는 의사 요소 규칙의 `background-image` 를 아직 안 모은다(이미 받은 이미지만 그려짐), 카운터는 빈 글(6차).
- 이 패스는 조상 Bloom 필터(`Cascade::ancestor_filter` — `style_tree_inner` 가 자식으로 내려가기 전에 요소의 태그·id·클래스 해시를 넣고 나와서 뺀다, `cascade::element_hashes`)로 `AncestorHashes` 를 먼저 거른다. 요소 캐스케이드는 아직 필터를 안 쓴다(`dom_select::add_element_unique_hashes` 는 빈 채). 셀렉터 해시는 `CssString::precomputed_hash` — 요소 쪽 해시도 같은 함수여야 한다(태그는 소문자).
- 카운터(`counter()`/`counters()`)는 빈 글, 따옴표는 `“ ” ‘ ’` 근사.

### 셀렉터 결합자 중첩 상한 (호환성 3차 4a)
- `:is()`/`:where()`/`:not()` 인자 안의 결합자가 바깥 결합자 안에 겹치면 매칭이 조상(형제) 걷기를 곱한다 — DOM 깊이^단계(200 깊이 사슬에서 4단계 20초). `css::MAX_COMBINATOR_NESTING` 2(`:is(.a .b) .c` 까지)를 넘는 셀렉터는 무효 = 규칙 통째로 버림(`parse_selector` 도 에러). 2 는 **사용자 결정**(코퍼스 실사이트 17규칙 포기) — 올리려면 먼저 `:is` 매칭 메모(후속). 상한은 파싱 **뒤** 검사라 관대한 목록 안이어도 인자 하나만 빼지 못한다(병적 입력만 해당). 블록 중첩은 cssparser 가 75 로 막는다. 규칙 색인은 의사 요소가 있는 셀렉터를 아예 버킷에 넣지 않는다(절대 안 맞음 — 평평한 색인과 결과 동일). `@supports selector()` 는 관대하지 않다(`Selector::has_forgiven_argument`). CSS 이미지 미리 받기(`resource::stylesheet_image_urls`)는 의사 요소로만 끝나는 규칙을 건너뛴다(`Selector::can_match_elements` — 그려지지 않으니).

### 숨김은 계산값 셋, 히트는 페인트 순서 (호환성 4차 1a·1b)
- 클릭이 닿는 곳은 `view::compute_hovered_hit` 하나가 정한다 — **페인터와 같은 걸음**(`render::paint_order` = `walk_paint_order`)의 마지막 상자. 사람 클릭·JS 클릭 대상·라벨 활성화·**링크 이동**(활성화 대상 — 히트 노드에서 위로 첫 처리자, `js/activation.rs` `find_activation`, 5차 1a)·에이전트의 가로챈 클릭 거절(`reach::hit_reaches`)이 모두 이 결과를 본다. `LinkTarget` 은 커서·밑줄·hover 표시용일 뿐이다 — 이동을 다시 기하로 정하지 말 것. 쌓임 맥락은 positioned + (정수 `z-index` | `opacity<1` | `transform`)뿐이고, `z-index:auto` positioned 상자의 positioned 자손은 부모 맥락으로 올라간다(`creates_stacking_context`, 1b-z′). 페인트 순서를 바꾸면 히트도 바뀐다(퍼저 `check_hits`).
- `pointer-events: none` 도 상속되는 계산값이다(`StyledNode::pointer_events_none()` — 히트가 그 상자만 지나가고 `auto` 자손은 받음).
- `visibility: hidden/collapse` 는 상속되는 계산값이고(`StyledNode::visibility_hidden()` — 글자 잎도 자기 값, `visible` 자손은 다시 보임), `inert` 는 스타일 패스가 속성에서 세우는 내부 상속 플래그다(`StyledNode::inert()`, 키 `-internal-inert` — 선언으로는 못 세움, `all` 이 못 지움). 페인트(`build_display_list_with_hidden` 이 숨은 명령을 따로 모아 문서 높이만 잼)·`<img>`·`LinkTarget`·히트 테스트(`view::hit_testable` — 숨은 상자는 자기 기록만, inert 는 하위 트리 전체)·Tab(`collect_box_node_ids`)·관찰(`DomIndex::is_invisible/is_inert`)·에이전트 거절(`reach::concealment`)이 모두 이 둘만 본다. 새 소비자도 이 두 메서드를 쓸 것 — DOM 속성이나 선언을 따로 다시 읽지 말 것. `visibility` 는 레이아웃을 바꾸지 않는다(공간·`document_height` 그대로).
- 에이전트 클릭 점은 `reach::press_point`(in-view centre — 보이는 상자 ∩ 뷰포트의 가운데, 1c)이고, 가로 교집합이 비면 스크롤 전에 `OutsideViewportX` 로 거절한다. 스스로 거절된 체크박스·라디오는 **누를 수 있는 연결된 `<label>`** 을 대신 누른다(`browser::label_candidates`/`label_press_point`, 1c′ — 라벨은 관찰 항목이 아니고, 없거나 라벨도 거절되면 원래 거절 그대로, `Inert` 는 대체 없음). `target_rect` = 발급 확인 + `reach_rect`(기하만) — 발급 안 된 노드(라벨)는 `reach_rect` 로 본다.
- 클릭의 **라벨 대체**(4차 1c′ — `label_candidates`/`label_press_point`)는 측정에도 있다: `ReachContext::reached_through_label`(②′ 규칙 5b — 같은 `observation::labels_of_checkable` + `classify`/`scrollable_reaches`). 클릭의 대체 조건(어떤 거절에서 라벨로 가는지, `inert` 제외)을 바꾸면 이 함수도 같이 바꿀 것 — probe 의 `obs_u_*5b` 열이 따른다.
- `not_interactable` 힌트는 **엔진이 실제로 하는 행동만** 권한다. 5차 1a 부터 Enter·Space 가 Chrome 처럼 포커스된 링크·버튼·체크박스·`<summary>` 를 활성화하므로 Tab + Enter/Space 우회를 **클릭이 못 닿는 곳(스크롤 상자 안·옆으로 밖)에만** 권한다 — 숨은·inert·가로챈 요소에는 권하지 않는다(사람도 못 쓰는 것, 키보드도 같음). `error.rs` 단위 `keyboard_detour_only_where_a_click_cannot_reach` 가 지킨다. 1c 가 스크롤 상자 거절을 없애면 이 테스트와 힌트를 같이 고칠 것.
- **클릭의 기본 행동은 한 곳**(5차 1a — `js/activation.rs`): 마우스·키보드(Enter/Space)·`el.click()`·라벨·암묵 제출이 모두 JS `__mb_activate`/`__mb_implicit_submit` 을 지난다(체크박스·라디오는 먼저 토글 → `click` → 취소면 되돌림). Rust 쪽에 활성화 규칙을 따로 만들지 말 것. 이동·제출은 **큐**(`JsRuntime::take_queued_actions`)에만 들어가고 `BrowserState::drain_activation_queue`(프레임마다 한 번 + `install_document` 끝)가 정책 게이트로 보낸다 — 출처는 **사람 입력 이벤트를 디스패치하는 동안 큐에 들어간 것만 사람**(`JsRuntime::in_input_scope` — 그 뒤 타이머·마이크로태스크 비우기는 범위 밖), 나머지(타이머·rAF·최상위 스크립트·에이전트)는 `from_agent`. 새 이동 경로(`location.href =` 등)도 이 큐나 `gate` 를 지나게 하고, JS 호출 안에서 `BrowserState`·`dispatch_event` 를 다시 부르지 말 것(rquickjs 런타임 재진입 패닉). 그래서 `apply_input` 만 부르는 테스트는 제출을 못 본다 — 프레임(`display_list`)을 한 번 더 돌릴 것.
- **포인터는 한 곳**(5차 1b — `state/pointer.rs`): 페이지 영역의 `pointer*`/`mouse*` 경계·이동 이벤트, 누름(`pointerdown`→`mousedown`→포커스), **떼는 프레임의 클릭**(`pointerup`→`mouseup`→누른·뗀 요소의 공통 조상에 `activate`)이 프레임마다 레이아웃·히트 뒤 `dispatch_pointer` 하나에서 난다. 크롬 버튼·관전 창 오버레이·재생 창은 지금처럼 **누를 때** 동작한다(`apply_input`·`route_panel_input`). 누름은 출처와 함께 기억하고 다른 출처의 프레임이 오면 클릭 없이 버린다 — 사람이 누른 채 에이전트 프레임(버튼 올라감)이 와도 클릭이 나지 않게. 그래서 테스트에서 "클릭"은 누름 프레임(`left_mouse_pressed`+`held`)과 뗌 프레임(둘 다 거짓) 두 번이고, `pressed` 만 참·`held` 거짓인 한 프레임은 누르고 바로 뗀 것으로 친다. `:hover` 는 여전히 한 프레임 늦다(다음 프레임 스타일).
- **에이전트 포인터는 상태다**(`AgentBrowser::pointer`): 클릭·`hover` 가 옮기고, `frame()`·`screenshot` 이 **모든** 에이전트 프레임에 넣는다 — 포인터 없는 `WindowInput` 을 따로 만들어 `display_list` 에 넣으면 그 프레임에서 `mouseleave` 가 나고 다음 프레임에 `mouseover` 가 다시 난다(호버 메뉴가 닫혔다 열림). `navigate`·`back`·`forward` 만 포인터를 없앤다. 관전 창은 **마지막으로 움직인 쪽이 이긴다**(`human_frame` — 사람이 움직이거나 누르면 사람 것, 가만히 있으면 사람 프레임도 에이전트 포인터를 실음). 재생은 행동에서 포인터를 다시 만든다(로그에 따로 안 남김). `hover` 는 합성 `WindowInput` 의 이동일 뿐 DOM 단축로가 아니다.
- **요소 스크롤은 프레임 입력이다**(5차 1c — `view::ScrollState`, `state/scroll.rs`): 뷰 캐시 키에 넣지 말 것(넣으면 스크롤마다 스타일·레이아웃). 표시 목록은 굴리지 않은 좌표에 컨테이너 내용을 `DisplayCommand::ScrollGroup` 으로 싸 두고(`render::wrap_box_commands`) 프레임에서 `view::apply_scroll` 이 옮긴다 — **페인트 결과를 쓰는 새 경로는 `apply_scroll` 뒤의 목록을 쓸 것**. 위치를 다시 재는 소비자(히트 `compute_hovered_hit_scrolled`·링크 `scrolled_links`·캐럿·JS rect·관찰 `ObserveInput::scroll`·reach `visible_rect_in`/`click_scroll`)는 `&ScrollState` 를 받는다 — 옛 `compute_hovered_hit` 는 아무것도 안 굴린 상태(probe 의 동결 범주용). 클립은 `ScrollState::clip_of`(아무것도 안 굴렸으면 클립 표 그대로, 굴렸으면 페인트와 같은 조각 — 퍼저가 둘이 같은지 본다). 에이전트의 굴리기는 **휠이 아니라** `WindowInput::scroll_moves`(문서 세대 표시, 계획 전체를 한 프레임) — 휠로 하면 남아 있는 포인터 아래 상자가 먹는다. 클릭의 굴리기와 probe ②s 는 `reach::click_scroll` 하나. JS 의 스크롤 쓰기는 `ScrollModel` 사본에 바로 보이고 큐로 돌아온다(`sync_scroll_from_js`) — JS 호출 안에서 `BrowserState` 를 부르지 말 것.
- **`fixed`/`sticky` 는 핀이다**(5차 4b, D6 — `layout/clip.rs` `Link`·`Pin`·`Frame`): 상자의 움직이는 조상 사슬(안쪽부터 `Link::Scroll(컨테이너)`·`Link::Pin(핀)`)을 스크롤 상자 표가 들고, 핀이 사슬에 있는 상자만 `Frame{link, local_clip}` 을 가진다(없는 상자는 1c 의 `member` 길 그대로). 뷰포트 `fixed` 의 이동은 `(0, -page)`(프레임의 페이지 이동을 되돌림), `sticky` 는 스크롤러의 보이는 창 + 삽입값 쪽으로 밀되 **포함 블록(부모 내용 상자, 스크롤러 바로 아래면 스크롤러의 `scroll_extent`) 밖으로 안 나감**(CSS Position 3 §3.4). `transform`·`filter`·`contain`(layout/paint/strict/content) 조상 아래 `fixed` 는 핀이 아니다 — 그 조상이 포함 블록(`layout::establishes_fixed_containing_block`, 레이아웃 `reposition_absolutes` 의 `fixed_cb` 와 `clip.rs` 가 같은 함수)이고 그 조상의 클립을 받는다. 뷰포트 `fixed` 는 조상 `overflow` 클립을 빠져나간다. 의사 요소 상자는 핀이 되지 않는다. **기하 소비자는 `BrowserState::frame_scroll()`**(요소 오프셋 + 페이지 스크롤 + `script_viewport`)을 쓸 것 — `element_scroll()` 만 넘기면 핀이 페이지 0 에 있는 것으로 잰다(관찰에서 고정 머리띠가 빠지거나 reach 가 거짓 덮개를 봄). 페인트는 핀 하위 트리를 **제자리의** `DisplayCommand::PinGroup(핀, …)` 으로 싸고 `view::apply_scroll(commands, state, scrolls)`(인자 셋)가 `pin_shift` 로 옮긴다. 이동 계산은 질의마다 링크 합을 메모한다(`ScrollState::link_shift_in` — sticky 의 밀기는 바깥 링크 이동을 두 번 읽어, 메모가 없으면 중첩 sticky 에서 지수 시간: 퍼저 시드 7969). JS 의 `getBoundingClientRect` 는 호스트가 프레임마다 `set_link_shifts` 로 준 핀 이동을 쓴다(스크립트 자신의 스크롤 쓰기 직후 한 프레임 늦음). `scrollIntoView`·`view::scroll_plan` 은 핀을 모델링하지 않는다.
- `prompts::fingerprint()`(eval·재생 로그가 비교하는 계약 지문)에는 **도구 설명을 전부** 넣을 것 — 새 도구를 더하면 그 상수도 목록에(5차 1b 의 `HOVER` 가 빠졌다가 1단계 끝에 들어감). 계약을 바꾸면 concept.md 평가 절에 새 지문과 eval 재실행 메모.
- `aria-hidden`(5차 1d, D7): 관찰에서 빼지 않고 줄에 `(aria-hidden)` 을 단다(`DomIndex::is_aria_hidden` — 상속, 자손의 `"false"` 는 되돌리지 않음). 이름 계산에서 내용을 읽는 새 경로는 `role::hidden_part`(숨은 `visibility` + 걸린 `aria-hidden` 하위 트리, 이름의 주인 자신은 제외)로 건너뛸 것 — `is_invisible` 만 보면 `aria-hidden` 사본 글자(GitHub 카운터 등)가 이름에 들어간다.
- `is_text_field`(`mb_page::state` — `<textarea>` + 텍스트형 `<input>` 타입)가 "사람이 글자를 치는 칸"의 유일한 판정이다(타이핑·Backspace·에이전트 `type`). 태그만 보면 체크박스·제출 버튼의 `value` 에 글자가 붙는다.
- 닫힌 `<details>` 는 첫 `<summary>` 밖 자식의 상자를 `box_tree` 에서 만들지 않는다(작성자 `display` 로 못 되살림 — UA `display:none` 규칙이 아님). `open` 속성이 바뀌면 속성 훅(`element.rs` `note_details_toggle`)이 기록하고 `drain_pending_jobs` 가 `toggle` 을 한 번(합쳐서) 쏜다 — 속성을 Rust 에서 직접 바꾸는 새 경로는 이 기록을 건너뛴다.

### 둥근 테두리 (호환성 3차 후속 F3)
- 모서리 반지름이 있는 상자의 테두리는 `DisplayCommand::RoundedBorder` 하나(고리 — 바깥 둥근 사각형 − 안쪽, 변별 색은 대각선 사다리꼴 마스크), 없으면 네 `SolidRect` 띠. 새 `DisplayCommand` 를 더하면 `display_list::translate`·`bake_axis_aligned`·`push_merged`·`scale_display_list`·`render::walk_commands`·`view::command_bottom`/`projected_command_bottom`·`view::apply_scroll`·래스터(`rasterize_command`·`command_bounds`·`conservative_bounds`)·`damage` 걸러 내기·퍼저 `check_commands`·probe `flatten_clips` 를 모두 고칠 것(일부는 `_` 갈래가 없어 컴파일러가 알려 준다) — 그리고 `_ =>` 와일드카드로 평평하게 훑는 곳(mb-mcp `overlay::text_obstacles` 같은)은 컴파일러가 못 잡으니 grep.
- `outline`(5차 4d)도 같은 `RoundedBorder` 하나다(`display_list::outline_command` — 테두리 상자를 offset + width 만큼 키운 고리, 모든 스타일 실선, `auto` 는 2px `#005FCC` 고정). 상자 자기 그림의 **맨 끝**에서 그린다(쌓임 맥락 끝으로 모으지 않음 — 그림 순서와 `paint_order` 히트 순서를 하나로). 포커스 링 UA 규칙은 시트가 아니라 캐스케이드가 UA 기본값에 `outline-style: auto` 를 넣는 것(`MatchingElement::focus_visible` — `:focus-visible` 선택자와 같은 판정)이라 작성자 규칙이 모두 이긴다. 문서 높이는 그린 명령 아래 끝도 읽으니 맨 아래 고리는 몇 px 를 더한다.
- 래스터의 스크래치 버퍼(마스크·레이어)는 **명령의 장치 경계 상자 ∩ 픽스맵** 크기로(`shapes.rs` `device_bounds`, F3b) — tiny-skia 마스크는 칠하는 픽스맵과 크기가 같아야 하니 작은 레이어에 칠해 한 번 합성한다. 명령마다 픽스맵 전체 크기를 할당하면 페이지가 명령 수 × 페이지 넓이의 작업을 고를 수 있다.

### overflow 클리핑 = 공용 클립 표 (호환성 3차 3단계)
- 상자마다의 유효 클립은 `layout::compute_clips` 가 레이아웃 뒤 한 번 만드는 `ClipTable`(`DocumentView::clips`) 하나다 — 페인트·`<img>`·링크 밑줄·스크롤 높이·히트 테스트(`compute_hovered_hit` 가 클립 밖 지점에선 그 상자 기록만 건너뛰고 자손은 계속 봄, `LinkTarget` 의 밑줄은 `LinkTarget::clip` 안에서만)·에이전트 클릭(`index::find_visible_rect` = 상자들을 transform 으로 페이지 좌표에 옮겨 클립과 교차 — 비면 `NotInteractable` "it is clipped out of view", 일부면 보이는 부분의 중심)이 모두 이 표를 본다. 관찰은 일부러 클립을 안 본다(a11y 식 포함 — sr-only 텍스트도 관찰된다). 클립 규칙을 다른 곳에 따로 만들지 말 것. 좌표는 **페이지 공간, 축 정렬 transform 적용 후**(페인터가 굽는 좌표·히트 테스트가 비교하는 좌표) — 레이아웃 사각형과 비교하려면 그 상자까지의 transform 을 먼저 적용할 것(probe 의 `Walk::visit` 참고). 회전 아래에서는 새 클립을 만들지 않는다.
- 포함 블록 규칙은 레이아웃과 같아야 한다: "positioned" = relative/absolute/fixed/sticky(`box_is_positioned`·`reposition_absolutes`·페인터 z-레이어·`clip.rs` `visit` 가 같은 집합 — 5차 4b 에서 sticky 를 넣음). `fixed` 는 따로 `establishes_fixed_containing_block`(transform·filter·contain) 조상을, 없으면 뷰포트를 포함 블록으로 삼는다 — absolute 에게 transform 은 아직 포함 블록이 아니다(`transformed_box_is_not_a_containing_block_here`). 한쪽 규칙을 바꾸면 `clip.rs` 의 `visit` 도 같이 바꿀 것. `fixed`·`sticky` 는 늘 쌓임 맥락을 만든다(Chrome).
- 같은 걸음이 **스크롤 상자 표** `ScrollTable`(`DocumentView::scrolls`, 5차 0단계 P2)도 만든다: `overflow` 가 `clip` 이 아닌 넘침 상자(`hidden` 포함 — CSSOM View)마다 port·`scroll_extent`(스크롤 가능한 넘침 사각형, 위·왼쪽 넘침은 자름)·`user_scrollable`·바깥 상자·사이 클립, 상자마다 가장 가까운 스크롤 상자. 스크롤 오프셋과 무관한 레이아웃 출력이라 캐시 쪽이다 — **스크롤 오프셋을 뷰 캐시 키나 이 표에 넣지 말 것**(스크롤마다 스타일·레이아웃을 다시 돈다 — 1c 는 프레임 입력 `ScrollState`). 굴리기 계획은 `view::scroll_plan` 하나(probe 의 `scrollable` 판정과 1c 의 클릭이 같은 함수) — 따로 계산하지 말 것.
- 페이지 명령은 `DisplayCommand::ClipGroup(rect, inner)` 안에 있을 수 있다(빈 그룹·면적 0 그룹은 없다 — 숨은 상자는 명령을 내지 않는다). 명령 종류를 찾을 땐 `render::walk_commands` 로 — 평평한 `iter()` 는 그룹 안을 놓친다. 래스터는 `Scissor` 를 원시 함수에 내려보낸다: 바이트 루프(글자·그림자·`paint_through`)는 범위를 자르고, 단색 사각형은 교집합, 그 밖의 tiny-skia 도형은 (도형 ∩ 가위) 크기 스크래치 픽스맵(`raster::crop`). 바이트 루프를 새로 쓰면 `scissor` 범위를 지킬 것.

### float 폭과 줄바꿈 (호환성 3차 3d)
- 블록 흐름의 `width:auto` float 는 shrink-to-fit(`block.rs::float_width` → `inline_block_shrink_to_fit_width`)으로 폭을 정한 뒤 `layout_node_sized` 로 **블록 의미 그대로** 배치한다 — out-of-flow 처럼 `layout_inline_block_node` 로 놓지 말 것(자식을 단순히 쌓아 float 안의 float·`clear` 를 잃는다). 이 줄의 앞선 float 옆에 안 들어가면 그 아래 줄로. 측정은 자식의 `%` 폭을 가용 폭의 %로 읽는다(Chrome 은 크기 탐색에서 auto) — kakaocorp Slick 캐러셀이 세로로 쌓이는 원인, 후속.

### 논리 속성과 인라인 SVG (호환성 3차 후속 F1)
- `inline-size`·`margin-inline(-start/-end)`·`padding-block`·`inset-inline`·`border-inline(-*)`·`border-start-end-radius` 등은 **파싱 때 물리 속성으로 바뀐다**(`css/logical.rs` — 가로 쓰기·ltr 고정, 이름 바꾸기 / 한두 값을 시작·끝으로 / 같은 값을 양쪽으로). 캐스케이드·레이아웃·페인트는 물리 이름만 본다 — 소비자 코드에서 논리 이름을 찾지 말 것. 새 논리 속성은 `logical::logical` 표에(`longhands_of` 가 같은 표로 `var()` 경로도 펼친다).
- 인라인 `<svg>` 는 **대체 요소**다: 스타일 트리가 자식을 버리고(`<title>`·`<text>` 가 글자로 배치되지 않게), `width`/`height` 속성은 CSS 프레젠테이션 힌트(`style/presentational.rs` — `1em`·`%` 도), 레이아웃의 고유 크기는 `properties::svg_intrinsic_size`(변마다 해석된 CSS px, 없으면 속성 — CSS `width:auto` 여도 속성, 한 변만 있으면 `viewBox` 비율, 없으면 300×150). 인라인 SVG 는 아직 그리지 않는다(빈 상자).

### `@supports` 의 "지원" = 렌더링함 (호환성 3차 2.3)
- 조건은 파싱 때 한 번 평가된다(`css::supports::evaluate` — 뷰포트와 무관). 거짓 블록도 본문은 파싱한다(레이어 순서·보고) — 규칙만 버린다. `(prop: value)` 가 참이려면 아는 속성 + 우리가 모델링하는 값 종류(`ValueKind::Other` 는 거짓) + 그 종류의 값으로 파싱(`Keyword` 폴백·`var()` 거짓) + 펼친 longhand 가 모두 엔진이 읽는 속성(`css::properties::RENDERED` — 손으로 관리, probe 의 "파싱만" 열도 이것) + `css::supports::UNRENDERED` 에 없음. `(--x: …)` 는 참, `-webkit-` 별칭은 표준 이름으로(`properties::unprefixed`), `selector()` 는 캐스케이드와 같은 비관용 파서.
- **엔진이 새 속성을 읽기 시작하면 `RENDERED` 에 넣고, 기능을 구현하면 `UNRENDERED` 에서 빼고**(`display: contents` 는 4차 3a, `aspect-ratio` 는 4차 5a, `position: sticky` 는 5차 4b, `display: -webkit-box`·`-webkit-inline-box` 는 5차 4c 에서 뺐다 — `-webkit-sticky` 는 파싱하지 않아 계속 거짓; 4c 는 `-webkit-line-clamp`·`-webkit-box-*` 넷을 `RENDERED` 에 넣음 — `subgrid` 는 받지 않아 계속 거짓), 값 종류가 `Other` 인 속성을 모델링하면 `properties.rs` 의 종류도 바꿀 것 — 안 그러면 `@supports` 가 계속 폴백 쪽을 고른다. 값 항목은 mb-render `supports_unrendered_list_matches_layout` 이 고정한다.

### 스크립트 에러 위치
- 페이지 스크립트는 `EvalOptions::filename` 에 **라벨**을 달고 평가된다: 외부 = 원래 `src` 속성 값, 인라인 = `{쿼리 뺀 문서 URL}#inline-{n}`(0부터, 문서 순서). 에러 줄은 `js/error_location.rs` 한 곳에서 만든다 — `{message} (near "callee") at {url}:{line}:{col}`(URL 은 쿼리·프래그먼트 제거, `#inline-n` 만 유지). 최상위 에러는 `execute_with_url` 의 `ScriptError` → `install_document` 가 콘솔 버퍼에 `Uncaught in script: …`, 리스너·타이머·rAF 는 `__mb_report_error` 가 `err.stack` 을 Rust 로 넘겨 같은 함수를 탄다. 새 에러 경로를 만들면 이 둘 중 하나로 — `String(err)` 만 남기지 말 것.
- quickjs-ng 의 열 번호는 줄 안 **1부터 세는 UTF-8 바이트** 오프셋이다(글자·UTF-16 아님 — 실측). 소스에서 위치를 찾을 땐 `error_location::char_index_at_byte` 처럼 바이트 → 글자로 바꿀 것(안 바꾸면 앞에 한글이 있는 줄에서 엉뚱한 토큰을 자른다 — 4차 2단계 daum 의 가짜 `this.ws.removeEventListener`). 표시하는 `:line:col` 은 QuickJS 값 그대로.
- quickjs-ng 의 `not a function` 열은 호출 모양마다 다른 토큰을 가리킨다(최상위 `a.b()` → `.`, 함수 안 → 속성 이름, `foo()` → 앞 공백, `foo( 1)` → `(` 뒤). `near` 는 셋 다 처리한다 — 열 위치를 한 가지로 가정하지 말 것. `cannot read property` 의 열은 **멤버식의 시작**이다(`f(a.X.b)` → `a`) — 5차 P4 부터 이 메시지에도 `near` 가 붙고(`wants_near`), `member_chain_at` 이 열에서 앞으로 사슬을 읽는다(`near` 의 "`(` 뒤" 규칙은 둘레 함수 이름을 잡는다). 두 에러 경로는 `error_location::near_for` 하나를 부른다.
- `near`·메시지는 페이지 문자열이다: page 블록 `console:` 에만, trusted `note:` 엔 절대 넣지 않는다.

### settle 의 두 예산
- `AgentBrowser::settle` 은 프레임 상한(`MAX_SETTLE_FRAMES` 600)과 벽시계(`settle_timeout`) 둘로 끝난다. **이동 대기 프레임은 프레임 상한에 안 센다** — 로드 스레드를 기다리는 건 실제 네트워크 시간이라 벽시계만 자를 수 있다. 세면 ~1.5초보다 느린 사이트가 로드 전 빈 화면(URL 없음, `settled: false`)으로 관찰된다(3차 코퍼스 daum·yna). 테스트 서버는 빠르니 이 차이는 실사이트나 `/slow` 같은 지연 라우트로만 보인다.

### 부트스트랩 JS 심은 페이지가 바꿀 수 있는 것을 읽지 않는다
- 엔진이 JS 로 만든 내장(`queueMicrotask` 등)은 페이지 스크립트와 같은 전역을 공유한다. core-js 같은 폴리필은 `globalThis.Promise` 를 바꾸고, 네이티브 `Promise.prototype` 의 `constructor` 를 지우고 프로토타입을 다시 잇는다. 심이 호출 때 `Promise` 를 찾거나(3차 K3) `then` 의 species 를 거치면(K4) 폴리필로 들어가 무한 고리가 된다(daum·hani·bbc 120초 멈춤). 필요한 내장은 **부트스트랩 때 붙잡고**, 프로미스를 쓸 땐 species 가 안 새게(`constructor: undefined` 를 자기 소유로) — `js/window.rs` 의 `queueMicrotask` 참고.

### 작은 JS 표면 (호환성 5차 2단계)
- **태그별 프로토타입**: 래퍼의 프로토타입은 `element.rs` `protoFor` 의 태그 → 인터페이스 표(`DIALOG`·`A`·`AREA`·`CANVAS`·`AUDIO`)가 정한다 — 나머지는 `HTMLElement.prototype`. 한 태그에만 있는 멤버를 넣으면 그 인터페이스 프로토타입(`dom_globals.rs` 의 생성자)에 달고 표에 태그를 더할 것(`HTMLElement.prototype` 에 달면 모든 요소에 생긴다). 2a 의 것은 `js/html_api.rs`.
- **`<a>`/`<area>` 의 `href` 는 절대 URL**(HTMLHyperlinkElementUtils — `getAttribute('href')` 는 원문 그대로). 기준은 **문서 URL**(`location_url` — 링크 이동의 `resolve_href` 와 같음, `<base>` 는 엔진 어디서도 안 봄). 풀리지 않으면 `href` 는 속성 원문, 부분들은 `""`(`protocol` 은 `":"`), 세터는 아무것도 안 함. 분해·세터는 `url_api.rs` 의 `parse`·`parts`·`set_part` 하나를 `URL` 과 같이 쓴다.
- **고정값은 실제 기계를 새지 않는다**: `navigator.platform` `"MacIntel"`·`vendor` `"Google Inc."`(네트워크 UA = Mac Chrome 과 맞춤 — `net.rs`)·`hardwareConcurrency` 8·`maxTouchPoints` 0·`cookieEnabled`·`onLine` 참. 게터라 쓰기는 안 먹는다. OS·코어 수를 읽어 오는 길을 만들지 말 것(결정성·지문). JS `navigator.userAgent` 는 여전히 `MiniBrowser/0.1`(2단계 범위 밖).
- **그리지 않는 2D 문맥**(D10 을 사용자가 2026-12-05 에 바꿈 — "넣기", daum 의 lottie-player 가 `null` 확인 없이 `fillStyle` 을 씀): `getContext('2d')` 는 캔버스마다 같은 `CanvasRenderingContext2D` — 상태(`fillStyle`·`font`·`lineWidth`… Chrome 기본값, 쓴 대로 읽힘 — 색은 파싱 안 함)와 `save`/`restore` 스택만 있고 그리기·경로·변형 메서드는 아무것도 안 한다. `measureText` 너비 = 코드 포인트 × 0.6em(`font` 의 px/pt, 없으면 10px) — **엔진 글꼴 측정을 쓰지 말 것**(설치된 글꼴 = 기계를 샘·지문). `getImageData`/`createImageData` 는 0 으로 찬 `ImageData`, 4,194,304 픽셀 상한(넘으면 `RangeError`). `width`/`height` 프로퍼티 쓰기는 문맥 상태를 처음으로. 다른 문맥 id(`webgl` 등)는 `null`. **근사로 비워 둔 것**: `toDataURL()` 은 `"data:,"`, `Audio`·`<audio>` 의 `play()` 는 `NotAllowedError` 로 거절(자동 재생 막힘 모양), `paused` 늘 참.
- **엔진 시계**: `performance.now()`·`mark`·`measure`·`console.time*` 은 `__mb_clock_now`(가상 시계면 결정적, 정수 ms, `performance` 는 런타임 시작 기준)를 타이머 뒤에 붙잡는다. `performance` 항목은 mark + measure 합쳐 **10,000 개** 상한(넘으면 오래된 것부터 버리고 문서당 콘솔 경고 한 줄 — Robustness 규칙 3). `measure` 는 옛 `PerformanceTiming` 이름(`navigationStart` 등 21개)을 0 으로 받는다 — 없는 이름에 던지면 Next 앱이 죽는다(hani, 2a 첫 실행).
- `dataset` 은 요소마다 하나의 Proxy(`WeakMap`)이고 키 순서는 엔진 속성 순서(BTreeMap — 사전순, `attributes` 와 같은 근사). `dataset` 쓰기는 `custom_elements.rs` 의 감싸기 목록에 있다(관찰 속성의 `attributeChangedCallback`).
- `compareDocumentPosition`·`contains` 는 `Node.prototype` 과 `document`(평범한 객체라 따로)에. 문서는 최상위 노드들의 부모(`-1`), 떨어진 트리끼리는 `DISCONNECTED | IMPLEMENTATION_SPECIFIC` + NodeId 순서.
- `CSS.supports` 는 `css::supports::evaluate` 그대로(`@supports` 와 같은 답 — "지원" = 렌더링함). 한 인자 꼴이 조건으로 안 풀리면 괄호로 감싸 다시 본다(브라우저와 같음).
- **떨어진 문서**(`createHTMLDocument`·`implementation.createDocument`·`DOMParser` — `dom_api.rs`)는 `WeakSet` 으로 알아본다. 페이지 `document` 의 조회 메서드(`getElementsByTagName`·`getElementsByClassName`·`getElementById`·`querySelector`·`querySelectorAll`)는 `this` 가 떨어진 문서면 그 문서의 것으로 넘긴다 — 소독기(DOMPurify)가 `Document.prototype` 의 메서드를 잡아 `.call(떨어진문서, 'body')` 로 부르므로, 안 넘기면 **페이지 본문을** 소독한다. 조회 메서드를 새로 달면 이 넘김 목록에도 더할 것. `DOMParser` 의 XML 형식은 조각 파서 근사(XML 파서 없음), 스크립트는 안 돈다.
- **`f.arguments` 는 실제 인자를 주지 않는다**(2b 근사, `js/function_api.rs`): quickjs-ng 가 sloppy 함수에 `undefined` 를 주는 자리에 **하나의 얼린 빈 arguments 객체**(`length` 0)를 준다. strict·화살표·메서드는 원래대로 던진다. 페이지가 `f.arguments[i]` 로 값을 읽으면 Chrome 과 다르다(엔진 패치 몫 — 범위 밖). 원래 접근자는 부트스트랩 때 붙잡는다.
- **`ReadableStream` 은 최소 표면**(2c, `js/streams.rs` — `platform` 다음에 등록): 기본 스트림·기본 리더만. 바이트 스트림·BYOB 는 `RangeError`, `tee`·`pipeTo`·`pipeThrough`·비동기 반복·`ReadableStream.from` 없음, 전략 `size` 무시(덩어리마다 1), `highWaterMark` 는 65,536 으로 자름. 상태는 `WeakMap` 에 둔다(페이지가 못 봄).
- **`fetch` 응답의 본문은 한 번만 읽힌다**(2c): 응답은 프로토타입 하나 + 본문 기록 `WeakMap`(`fetch.rs`). `text()`/`json()`·`body` 스트림 읽기 중 하나가 본문을 쓰면 `bodyUsed` 참, 다른 쪽은 `TypeError`. `body` 는 디코드된 본문 문자열의 **UTF-8 재인코딩** 한 덩어리(원래 바이트 아님). 숨은 고리 `__mb_response_body` 는 `streams.rs` 가 붙잡고 지우므로 응답 프로토타입에 게터를 더하려면 그 둘의 등록 순서를 지킬 것.
- `getRootNode`(velog 2겹, `dom_api.rs`)는 엔진 부모 고리로 올라가 문서 뿌리(`__mb_doc_roots` — `dom_api` 가 붙잡고 `traversal.rs` 가 지움)면 `document`, 떨어진 문서의 뿌리면 그 문서(`detachedDocument` 가 뿌리 id → 문서 `Map` 에 적음). 떨어진 문서를 만드는 새 길을 더하면 `detachedDocument` 를 거칠 것. 조각 안 노드는 조각이 아니라 맨 위 조상을 답한다(근사 — 조각 자식은 JS 배열).
- `new Image(w, h)` 는 `<img>` + `width`/`height` 속성. `<img>` 래퍼는 `HTMLImageElement.prototype`(`protoFor` 표). `isEqualNode` 는 Rust `nodes_equal`(작업 목록 — 재귀 아님; 속성은 집합으로 비교). 둘 다 hani 4겹(사용자 일회성 예외).
- 엔진 래퍼에 **`firstElementChild` 가 없다** — 부트스트랩 JS 에서 첫 요소 자식은 `firstChild`/`nextSibling` 고리로 찾을 것. `hasChildNodes` 는 `Node.prototype`·`document`(늘 참)·떨어진 문서(참)에.

### 문서 스크립트의 순서 (호환성 5차 3a)
- `run_scripts` 는 문서 스크립트를 `ScriptTiming` 으로 나눠 돈다: 파서 막는 것(문서 순서) → `:target` → `readyState` `interactive`(+ `readystatechange`) → `async`(문서 순서 — 본문을 다 미리 받아 두므로 "파싱 끝, defer 앞"의 근사) → `defer`(문서 순서) → `DOMContentLoaded` → `complete`(+ `readystatechange`) → `load`. `async`/`defer` 는 `src` 가 있을 때만(인라인은 무시), 둘 다면 `async`. 스크립트 하나는 `run_document_script`(에러 줄·P1 카운터) — 문서 스크립트를 도는 새 경로는 이것을 지날 것. readyState 는 `BrowserState::set_ready_state` 로 바꿀 것(이벤트를 같이 쏨 — `js.set_ready_state` 를 직접 부르면 `readystatechange` 가 빠진다).
- IDL 처리기 속성(3b): 요소는 `element.rs` `handlerTypes`(15 종류 + `load`·`error` — 모든 요소, GlobalEventHandlers), `window` 는 `onload`·`onerror`·`onresize`·`onscroll`·`onbeforeunload`(받기만 — 쏘지 않음), `document` 는 `onreadystatechange`(`event.rs` `defineHandler`) — 모두 같은 리스너 레지스트리. `onDOMContentLoaded` 는 없다(명세에도 없음). 자원 이벤트(`load`/`error` — 버블 안 함, 연결돼 있으면 경로에 document·window)는 `__mb_fire_resource_event(id, type)` 로 쏠 것 — 3c 의 `<link>` 도 같은 길.
- **시트 목록(3c2 — 끼워 넣은 부분 1/2)**: 캐스케이드가 받는 `BrowserState::parsed_stylesheets`(와 `getComputedStyle` 의 목록)는 **문서 순서**다 — `base_stylesheet`(있으면 맨 앞), 그다음 트리 순서로 `<style>` 마다 하나(글이 공백뿐이면 뺌)·켜진 `<link rel=stylesheet>` 마다 하나(`media` 로 감쌈, `disabled` 면 뺌). 같은 특정성이면 뒤의 시트가 이긴다(전엔 모든 `<style>` 이 모든 링크 뒤 — google `.gb_R`). `js/sheet_list.rs` `SheetList` 가 원천(`<style>` 글 / (링크 노드, `LinkSheet::serial`, `media`))을 들고 **새 원천만 다시 파싱**한다 — 리비전 메모(`refresh_stylesheets`)를 탄다. 시트 순서를 바꾸는 새 경로도 문서를 `touch()` 할 것. **`parsed_stylesheets[0]` 을 "바깥 시트"로 보고 고쳐 쓰지 말 것** — 링크 시트를 바꾸려면 원천(`BrowserState::rewrite_link_sheets`, `defined_probe` 가 씀). 캐스케이드·`@layer` 순위는 시트 순서를 그대로 따르므로 손대지 않았다. `<style>` 이 많은 사이트는 노드마다 시트마다 규칙 색인을 찾는다(비용).
- **링크 시트(3c)**: `<link rel=stylesheet>` 시트는 링크(노드)마다 `js/links.rs` `LinkSheets` 에 있다(3c2 부터 캐스케이드엔 시트 목록으로 — 위). 바깥 CSS 글(`BrowserState::stylesheet` — probe 의 바이트 수·규칙 훑기용, 캐스케이드는 안 읽음)은 **살아 있는 트리에서 합친다** — 트리 순서, 지금의 `media`(`scope_sheet`), `disabled`·`rel` 이 바뀌었거나 떨어진 링크는 뺌. 합치기 키(세대 + (노드, `media`) 목록)가 바뀔 때만 다시 합침(`refresh_link_stylesheet` — 리비전 메모를 탐). `stylesheet` 는 **합친 결과**이고 설치 때의 링크 아닌 시트는 `base_stylesheet`(기록·재설치가 들고 다님). 문서 링크는 이동의 미리 받기(`LoadedDocument::link_sheets` — 절대 URL → CSS, `HistoryEntry` 도 들고 다님)로 `install_document_with_links` 가 채운다 — `install_document`(링크 없음)는 테스트·텍스트 문서용. 문서 링크의 `load`/`error` 는 파서 막는 스크립트 뒤·`interactive` 앞에 한 번(`fire_document_link_events`). 동적 링크는 삽입 감싸기가 `createElement` 로 만든 링크의 연결·연결된 링크의 `href`/`rel` 변경 때 막는 받기(`net::load_css`, http(s), 문서당 500) → 작업(`run_link_tasks`)이 시트를 켜고 **문서를 `touch()`**(리비전 키 캐시가 다 놓치게) → `load`/`error`. 시트가 켜지는 새 경로도 `touch()` 할 것. 동적 시트의 글꼴·`background-image` 는 받지 않는다(이동 때만). `link.sheet` 는 최소 CSSOM(`href`·`ownerNode`·`media`·`disabled`·`cssRules` — 같은 출처 빈 목록, 다른 출처 `SecurityError`). 그 클래스가 전역 `CSSStyleSheet` 다(3e, 표 밖 2/6 — Lit 의 `<style>` 폴백이 `x instanceof CSSStyleSheet` 를 씀): **생성 불가**(`TypeError: Illegal constructor`)이고 `replace`·`replaceSync`·`adoptedStyleSheets` 가 없다 — 하나라도 더하면 Lit 의 기능 검사가 채택 경로(`adoptedStyleSheets`)를 골라 폴백이 끊긴다. 그래서 Lit 요소는 정의되지만(`:defined`·N5 수) 연결 때 `attachShadow`(D10 — 6차)에서 멈춰 그리지 않는다.
- `document.title`(3단계 표 밖 1/6, `dom_api.rs`): 첫 `<title>` 글의 공백을 접은 것, 세터는 그 글을 바꾸거나 `<head>` 에 `<title>` 을 만든다. 창 제목·관찰에는 안 이어져 있다.
- `load` 는 그 앞에 넣은 동적 스크립트를 기다린다: `dispatch_global_event` 가 작업을 비우므로 `DOMContentLoaded` 리스너가 넣은 스크립트는 `complete` 앞에 돈다. 새 문서 단계 사이에도 `dispatch_global_event`(또는 `drain_pending_jobs`)를 지나게 할 것.

### ES 모듈 (호환성 5차 3d)
- `js/modules.rs` — QuickJS 가 모듈 의미(링크·평가 순서·순환·최상위 `await`·작업으로 도는 `import()`)를 하고, 여기는 `Runtime::set_loader` 가 묻는 호스트 몫이다(`rquickjs` 기능 `loader`). **리졸버**: 기준은 가져오는 쪽 — 모듈이면 그 이름(절대 URL), 클래식 스크립트의 `import()` 면 그 라벨(원래 `src` 값·`#inline-n`·`#dynamic-n`)을 문서 URL 에 대어 푼 것(상대 `src` 라벨 → 그 스크립트 URL). 그다음 합친 import map(범위 → `imports`) → URL 모양 지정자, 못 풀면 `TypeError`. **`http(s)` 결과만** 불러온다(`data:`·`blob:`·`javascript:` 거절 — 보안 규칙). 호스트가 직접 여는 진입(`<script type=module src>`)은 가져오는 쪽이 없어(기준 `""`) import map 을 안 거친다(HTML: `src` 는 URL). **로더**: 미리 받은 진입 본문, 아니면 막는 `net::load_module_script`(같은 캐시, 200 + **JavaScript MIME 만** — 클래식의 `net::load_script` 는 일부러 관대, 바꾸지 말 것). 상한 1,000 모듈/문서·깊이 64(경고 한 줄). 못 받은 것은 `FETCH_FAILED` 로 시작하는 `TypeError` 로 거절 → 요소의 `error`(Uncaught 줄 없음), 평가 에러는 같은 "Uncaught in script:" 줄(라벨 = 모듈 URL).
- **`import.meta.url`**: rquickjs 는 평가가 끝난 모듈에만 `meta()` 를 준다 — 그래서 `modules::compile` 이 `Module::from_load_fn` + `compile_pending`(FFI, **`unsafe` 두 번째 자리** — 안전 근거 주석 있음)으로 컴파일하면서 `url` 을 세운다. 모듈을 컴파일하는 새 길도 `modules::compile` 을 지날 것(`Module::declare` 를 쓰면 `import.meta.url` 이 빈다).
- 문서 모듈은 `ScriptKind::ModuleExternal`/`ModuleInline`(라벨 `{page}#module-n` — 클래식 `#inline-n` 번호는 그대로)으로 `defer` 무리(`async` 가 있으면 async 무리)에서 돈다. `currentScript` 는 `null`, 늘 strict. 진입 본문은 `resource::load_scripts` 가 `type=module` 이면 `load_module_script` 로 받는다(MIME 이 아니면 없음 → `error`). `type=importmap` 은 파서 막는 자리에서 합친다(여럿·동적 포함, 먼저 온 규칙·이미 푼 지정자가 이김). 모듈이 도니 클래식 `nomodule` 은 문서·동적 모두 건너뛴다(③ `js_nomodule` 은 이제 0/0). `JsRuntime::run_module` 은 마이크로태스크만 비운다 — 작업 고리 안에서도 불리므로 `drain_pending_jobs` 는 부르는 쪽 몫(안에서 부르면 재귀).

### rquickjs 기본 eval 은 strict
- `EvalOptions::default()` 는 `strict: true` 다. 페이지 스크립트는 `js::classic_script_options()`(sloppy)로 평가할 것 — 안 그러면 암묵 전역(`RLQ = window.RLQ || []`)이 터진다.

### Font System
- `font_system::shared_font_system()` 가 `None` 이면 unit test 환경 — `font_size * 0.75` fallback 으로 토이 측정.
- `install_fonts()` 가 SwashCache 도 같이 재생성 — 글리프 캐시 키가 FontSystem 의 font id 에 의존하므로.

## Roadmap

- **메인**: [docs/concept.md](docs/concept.md) — 에이전트용 브라우저 (MCP). 로드맵 G0~G5, 결정 기록, 열린 결정이 여기 있다. Phase 를 끝내면 상단 상태 줄 + 로드맵 표 + 결정 기록을 같이 갱신.
- **호환성 트랙**: [docs/spa-roadmap.md](docs/spa-roadmap.md) — SPA 렌더링 Tier 0~3. 에이전트 데모가 깨지는 지점이 나올 때 우선순위를 올린다.
- **호환성 차수**: 3차 완료(2026-11-28, [docs/compat-round3.md](docs/compat-round3.md)) · **4차 완료(2026-11-29, [docs/compat-round4.md](docs/compat-round4.md) — "4차 완료" 절에 판정·받아들인 손실·5차 후보)**. **5차 완료(2026-12-05, [docs/compat-round5.md](docs/compat-round5.md) — "판정" 절에 못 맞춤·6차 후보)** — 에이전트 행동 계약 + 스크립트 불러오기(동적 스크립트·ES 모듈) + 생성 콘텐츠·`fixed`/`sticky`. ①만 못 맞춤(6/20). **6차 설계 확정(2026-12-05, [docs/compat-round6.md](docs/compat-round6.md))** — DOM 기초(주석·조각·`template.content`) → 앱 깨우기(진짜 `MutationObserver`·보충) → 카운터·성능 → Shadow DOM. **5.5차 설계 확정(2026-12-06, [docs/compat-round5.5.md](docs/compat-round5.5.md))** — 코드 정비·엔진 점검(크레이트 이름·경계, `AGENTS.md` 줄이기, 건강 점검, 큰 파일, 툴체인·의존성, 성능 프로파일), 동작 변화 0. 진행 중 — 0단계(기준선·`scripts/verify.sh`)·1단계(크레이트 이름: `mb-style` 분리, `mb-engine` → `mb-render`, `mb-runtime` → `mb-page`) 끝. 5.5차 뒤 6차.

## Agent-track Rules

[concept.md](docs/concept.md) 설계에서 코드 규칙으로 승격된 것들. 어기면 보안·프로토콜이 깨진다.

- **stdout 금지**: stdio MCP 에서 stdout 은 JSON-RPC 전용. crate 의 lib·bin 코드에서 `println!`/`print!` 쓰지 말고 `eprintln!` 사용 (examples·tests 는 예외). `mb-agent`/`mb-mcp` 는 `#![deny(clippy::print_stdout)]`.
- **네비게이션 fetch 는 리다이렉트를 직접 따라간다**: 문서 로드는 `navigation::load_remote_document_guarded`(내부적으로 `net::fetch_without_redirects`)를 쓰고 hop 마다 게이트를 묻는다. 네비게이션에 자동 리다이렉트 fetch(`net::fetch` / `fetch_with_request`)를 쓰면 게이트가 첫 URL 만 보게 된다. (서브리소스 — CSS/이미지/스크립트 — 는 이동이 아니라 해당 없음.)
- **이동은 반드시 정책 게이트를 지난다**: 새 이동 경로(`location.href =`, `window.open`, meta refresh 등)를 추가할 때 `navigate` / `navigate_to_href` / `try_submit_form` 과 같은 `policy::check` 를 통과시킨다. 우회 경로를 만들지 말 것.
- **에이전트 전용 DOM 조작 API 금지**: 에이전트 행동은 합성 `WindowInput` 으로만. 편의를 위해 DOM 을 직접 바꾸는 단축로를 만들지 않는다.
- **사람의 조종은 MCP 로 열지 않는다**: 일시정지·재개·승인 모드 변경·기록 켜기/끄기·거절 잊기(`overlay::Control` → `Worker::{pause, resume, set_approve_mode, start_recording, stop_recording, forget_refusal}`), 허용 사이트 편집(`overlay::WindowAction` → `Worker::set_allow_origins`)과 카드 답(`Worker::answer` — Approve·Deny·넘겨받기·hand back)은 창 입력 전용. `worker::Request`·MCP tool 에 대응하는 경로를 만들지 말 것 — 에이전트가 스스로 멈춤을 풀거나 승인을 Allow 로 바꾸거나 자기 기록을 끄거나 사람의 거절을 지우거나 자기 울타리(허용 사이트)를 넓힐 수 있게 된다.
- **사람이 들여다보는 것은 에이전트의 세계를 바꾸지 않는다**: "What the agent sees" 의 Whole page 같은 창 전용 관찰은 `AgentBrowser::full_snapshot`(ID 발급·console/dialog 소비·`changed_by_person` 기준점 이동 없음)만 쓴다. `observe` 를 부르면 에이전트가 안 본 ID 가 유효해진다.
- **`WindowInput::from_agent` 는 mb-agent 만 켠다**: 셸(사람 입력)은 항상 false. 정책 게이트는 이 플래그로 판정 대상을 가른다.
- **trusted 블록의 `note:` 는 브라우저만 쓴다**: `Observation::notes` 에는 우리가 만든 문장만. 페이지 문자열(이름·텍스트·URL 일부라도)을 넣으면 위조 방지가 깨진다.
- **비밀번호 값은 어디에도 남기지 않는다**: 관찰(길이만)·로그(`<redacted>`)·화면(마스킹). 에이전트가 입력한 텍스트도 stderr 로그에 남기지 않는다(`worker::Request` 의 Debug 가 가림), URL 로그는 쿼리 제외. 예외는 사용자가 켜는 `--log` 세션 로그뿐 — 재생에 필요해 텍스트를 남기되 비밀번호 칸 입력은 `<redacted>`, 값은 재생 때 `--secret` 으로만.
- **재생은 MCP 와 같은 경로**: `replay` 는 `worker::execute` 를 그대로 쓴다. 재생 전용 단축 행동을 만들지 말 것 (사람 행동 재현 `fill_as_person` 만 예외 — 사람 경로 입력).
- **ID 는 관찰만 발급한다**: `AgentBrowser` 의 발급 집합(`issued`)에 넣는 건 관찰을 돌려줄 때뿐. 다른 경로(wait_for 등)가 ID 를 유효하게 만들면 stale 가드가 무너진다.
- **HTTP 는 127.0.0.1 + 토큰 + Origin 거절**: `--http` 의 모든 요청은 `http::gate`(경로·Origin·Bearer)와 rmcp `allowed_hosts`(Host)를 지난다. 외부 인터페이스 바인딩·토큰 없는 경로·Origin 허용을 만들지 말 것. 토큰 원문은 실행 시 stderr 한 번과 클립보드에만 — 화면·`Debug`·타임라인에는 가린 형태로.
- **`panic = "abort"` 로 바꾸지 말 것**: 엔진 패닉 복구가 unwind 에 의존한다.
- **브라우저는 결정적이어야 한다**: 관찰·행동·정책 출력에 `HashMap` 순회 순서, 벽시계, 비시드 난수가 새어 나가면 안 된다. 시간은 엔진 시계(`ClockSource`)만, 순서는 문서 순서로. 비결정성은 LLM 판단에만 허용 ([concept.md#결정성](docs/concept.md#결정성)). **명시적 예외 하나**: `[mb-budget]` 워치독(`state/budget.rs`)이 스타일+레이아웃 시간을 벽시계로 재지만 결과는 stderr 한 줄뿐 — 관찰·행동·정책·세션 로그엔 절대 안 들어간다(리뷰 체크 항목).

## Robustness Rules

[compat-round3.md 0.1](docs/compat-round3.md#01-불변식을-규칙으로) 에서 승격. 2차 실사이트 조사에서 에이전트를 막은 버그는 세 종류였다 — 이동 전체 실패, 패닉, 끝없는 시간. 페이지 HTML·CSS·JS·이미지 바이트·속성 값은 전부 **신뢰할 수 없는 입력**이다.

1. **하위 리소스·요소 하나가 이동 전체를 실패시키지 않는다.** 문서 로드가 실패할 수 있는 건 문서 응답 자체(네트워크 에러, 상태 코드, 지원 안 하는 Content-Type, 인코딩)뿐. CSS·스크립트·이미지·폰트·파비콘·속성 값 하나의 실패는 그 리소스만 건너뛴다. 코드 규칙: `resource.rs` 의 수집·로드 함수는 `Result` 가 아니라 `Vec`/`HashMap` 을 돌려준다(0a 에서 시그니처를 바꿈) — `?` 로 `ResourceError` 를 다시 올리지 말 것. 속성은 `resolve_attr` 로(없음·빈 값·해석 실패 = 건너뜀).
2. **어떤 입력에도 패닉하지 않는다.** 레이아웃·스타일·페인트·파서에서 인덱싱은 `get()`, 정수 나눗셈은 0 검사, `unwrap()`/`expect()` 는 불변식이 코드로 보장될 때만 — 그 자리에 이유를 주석으로. 자주 밟는 것: **문자열을 바이트 인덱스로 자르기**(`&s[0..2]`, `s.len() == 3` 후 슬라이스 — 멀티바이트 글자 한가운데서 패닉; 먼저 `is_ascii()` 또는 `char_indices`), **페이지가 주는 개수로 할당**(`colspan`, `grid-row: 2000000000`, `span N` — HTML/브라우저 상한으로 자를 것: colspan 1000, 그리드 줄 1000), 덧셈 오버플로(debug 에서 패닉). 0c 퍼저로 정한 상한: 계산된 길이·수 ±33,554,431px(`style::MAX_CSS_LENGTH`, Blink `LayoutUnit`)와 `layout_tree` 출력 포화(비유한 좌표 금지), DOM 깊이 256(`dom::MAX_DOM_DEPTH` — 붙은 트리든 떼어 낸 트리든; 파서·`innerHTML` 은 더 깊은 내용을 형제로 **평탄화**, 스크립트 변경(`append_child`·`insert_before`·`replace_child`·`replace_with_text`)은 `TreeError::TooDeep` 로 **거절**·고리는 `TreeError::Cycle` — 새 변경 경로는 이 메서드들을 지나게 하고, 떼어 내기 전에 `check_insert`; 재귀 패스의 스택 넘침은 **abort** 라 `catch_unwind` 로 못 막는다), SVG 래스터 긴 변 4096·요소 깊이 256·내용 범위 ±1e6px·격리 층 넓이 합, 래스터 글자 크기 2048, `@media`·`@layer`·`@supports` 중첩(합산)·쿼리·`@supports` 조건 괄호 깊이·레이어 이름 조각 수 32(`css::media::MAX_MEDIA_NESTING` — 넘으면 블록 규칙 버림 / unknown / 이름 무효), 값 안 블록·함수·`var()` 폴백 중첩과 커스텀 속성 사슬 32(`css::MAX_VAR_NESTING` — 파싱 때 넘으면 선언 버림, 치환 때 넘으면 IACVT; 일반 값의 함수 중첩도 `parse_function` 의 깊이 카운터로 같은 상한), `var()` 치환 결과 64KiB(`style::variables::MAX_SUBSTITUTED_LEN`). 최후 방어선 `mb-mcp/src/worker.rs` 의 `catch_unwind`(브라우저 재생성)는 **세션 손실**이라 해결책이 아니다.
3. **스타일·레이아웃은 시간 예산 안에서 끝난다.** 노드 수에 대해 거의 선형 — 자식을 두 번 훑는 재귀 금지(2차 C3 의 2^깊이), 같은 서브트리를 다시 재는 측정은 메모하거나 한 번에(예: 인라인 크기는 `layout_tree` 한 번 동안 `(NodeId, 폭)` 으로 메모 — 호환성 3차 R1; 키에 `StyledNode` 주소를 쓰지 말 것, 사본이 패스 중에 해제·재사용된다). 예산 초과는 감지해서 보고한다: `BrowserState` 가 `build_document_view` 를 재고 release 2초(debug ×10)를 넘으면 stderr 에 `[mb-budget] style+layout took {ms}ms on {쿼리 뺀 URL} ({n} nodes, {µs}µs/node)`. 중단하지 않는다(반쪽 화면이 더 혼란스럽다).

검토 기록: [compat-round3.md 부록 A](docs/compat-round3.md#부록-a--04-표적-코드-검토-표-0a) — 지점별 안전/수정/보류. 새 파서·레이아웃 코드를 쓰면 같은 기준으로.

## Tooling Notes

- 퍼저 ([compat-round3.md 0.3](docs/compat-round3.md#03-퍼징), `crates/mb-render/tests/fuzz_layout.rs`): 기본 `cargo test` 에 시드 200(레이아웃)·500(CSS 토큰 — `@media` 프렐류드·`@supports` 조건 수프·`@layer` 이름·상한 넘는 중첩 포함)·300(이미지 바이트)·깊이 10,000 한 케이스·`@media`·`@layer`·`@supports` 극단 한 케이스(`media_extremes_stay_bounded`)가 들어 있다. 긴 실행은 `MB_FUZZ_CASES=100000 cargo test --release -p mb-render --test fuzz_layout -- --ignored --nocapture --test-threads=1`(`MB_FUZZ_SEED` 시작 시드, `MB_FUZZ_FONTS=1` 실제 셰이핑, `MB_FUZZ_DUMP=1` 이미지 입력을 미리 찍기 — abort 추적용). 실패하면 시드와 **축소된** HTML/CSS 가 찍힌다 → 손으로 정리해 해당 모듈에 증상 이름의 단위 테스트로(시드를 테스트로 쓰지 말 것). 생성기·판정을 바꾸면 `fuzz_generator_covers_its_spec` 가 아직 깊이·값 풀을 다 내는지 본다. 폭 판정을 건너뛰는 무계 표식(`UNBOUNDED_MARKERS`)에는 4차 5a′ 부터 `repeat(1000` 이 있다(1,000 트랙 `%` 그리드 전체를 `-1/1` 로 차지하면 중첩마다 ×100 — 명세대로의 증폭, 사용자 결정; 모양은 `full_span_percent_grid_saturates_finite` 가 고정). 표식을 더하면 그 모양을 유한·포화로 고정하는 단위 테스트도 같이. 새 값 풀을 더할 땐 **별도 난수 흐름**(`Gen::calc_rng` 처럼)에서 뽑을 것 — 같은 흐름에 끼우면 모든 시드의 다른 선택이 섞여 기존 커버리지 검사가 흔들린다(5a). 레이아웃 판정은 표시 목록도 래스터한다(¼ 배율 — 클립 가위·crop 경로, 3a).
- `crates/mb-style/examples/css_diag.rs` — CSS 파서 진단 (`cargo run -p mb-style --example css_diag -- <file.css>`).
- 실사이트 호환성 조사 ([docs/compat-survey.md](docs/compat-survey.md)): `MB_NET_CACHE=DIR` 이면 모든 fetch 가 디스크 캐시를 거친다 (첫 실행만 네트워크, `MB_NET_CACHE_OFFLINE=1` 은 재생 전용). `crates/mb-agent/examples/compat_probe.rs URL OUT_DIR` 가 관찰·CSS 버림(`css::parse_with_report` — 버린 규칙마다 엔진이 못 읽는 의사 `DroppedRule::blockers`)·레이아웃 이상·스타일 패스 시간(`style_ms`, 5회 최소)·버림의 5단계 기능(`css::value_features` — `calc()`·뷰포트 단위·트랙 함수, `drop_step5*` 열)·가장 넓은 상자(`widest_box`)를 덤프. 캐시와 출력은 반드시 git-ignored `compat-cache/` 에 — 실사이트 HTML/CSS/이미지/스크린샷은 커밋 금지(저작권, 공개 저장소). 테스트는 손으로 쓴 작은 페이지로.
- 3차 코퍼스(~25곳, [compat-round3.md 0.2](docs/compat-round3.md#02-코퍼스-점검)): `scripts/compat-sites.tsv`(이름·URL·기대 컨트롤, 커밋됨) + `scripts/compat-corpus.sh record|run [라벨]|diff A B`. 녹화는 이미 끝났고 캐시 `compat-cache/net/` 는 **3차 동안 동결** — 단계 전후 측정은 `MB_NET_CACHE=$PWD/compat-cache/net scripts/compat-corpus.sh run <라벨>`(항상 오프라인, release) → `compat-cache/corpus/<라벨>/corpus-report.tsv`. `record` 는 녹화된 사이트를 다시 방문하지 않는다(보충은 `--supplement`, 규칙은 문서). 캐시가 켜져 있으면 GET 이 아닌 요청은 보내지 않는다(`net/cache.rs`). 버림 사유·ours/browser-too 분류는 `css/report.rs` `DropReason` + `css/properties.rs`(Chrome 이 아는 속성 표) — 동결된 표는 문서 "0b 분류표"; 계산값 시점(키워드 폴백·IACVT)의 분류는 `keyword_fallback_origin`·`iacvt_origin`(5r, 같은 문서의 "계산값 시점 분류" — 표를 먼저 고치고 코드). 합계 열은 옛 정의 `decl_drop_total`(라벨 사이 비교용, 동결)과 `decl_drop_total_ours`(5r) 둘. `ValueKind::Dedicated` 속성의 `Keyword` 는 전용 파서가 고른 값이라 폴백이 아니다(`accepts_keyword` 참).
- **기대 컨트롤을 바꿀 때**(4차 D6 d2 철자 · 5차 D11 korea-kr `button:상세검색`): 설계 문서의 표·결정을 먼저 고치고 그다음 tsv. 고르는 기준은 **사이트 자체 마크업·CSS 의 첫 화면**(우리 엔진이 찾는 것 아님 — tsv 머리 주석). 저장된 라벨의 ① 은 엔진을 다시 돌리지 않고 후처리로 다시 판정한다: 각 사이트의 `elements.txt`(전체 페이지 `역할<TAB>이름` — `observation.txt` 는 긴 이름을 "…" 로 자름)에 `compat_probe` 의 `match_expected` 규칙(역할 같음 + 소문자 이름 부분 일치 + `|` 대안)을 적용하고, 먼저 옛 tsv 로 저장된 `controls_found`/`controls_missing` 과 어긋남 0 인지 확인할 것(`skipped` 사이트는 저장값 `-` — 셈에서 뺌). 저장된 `corpus-report.tsv` 는 그 실행의 기록이라 고치지 않는다.
- 4차 0단계 probe(docs/compat-round4.md 0단계): `compat_probe` 가 `unreachable.txt`(요소 키·범주·ours/browser-too)·`element_keys.txt`·`misses.tsv`(종류·호스트·URL — `net::SurveyMiss`, 요청 종류는 `net::RequestKind`)를 더 쓰고, `obs_*`(P1·P2 — 판정은 `mb_agent::reach`, 클릭과 같은 함수)·`slivers_lines`(P3)·`js_*`(P4)·`import_sheets/cached`(P6) 열을 **맨 뒤에** 붙인다(옛 열은 그대로). 스크립트 에러 판정은 `crates/mb-agent/examples/compat_support/classify.rs`(테스트 `tests/compat_classify.rs` 가 `#[path]` 로 같은 파일을 씀) + 동결 목록 `scripts/compat-js-apis.tsv`(probe 에 컴파일돼 들어감) — 옛 라벨은 `compat-corpus.sh classify <라벨>`(저장된 `console.txt` 후처리 → `js-classify.tsv`). `diff A B` 는 요소 diff 뒤에 "두 라벨에 다 있는데 새로 닿지 않게 된 요소"(`!`)와 짝 못 지은 (역할, 이름) 다중집합(`~±`)을 낸다. `view::hit_node_in_paint_order` 는 1b-z 뒤 `compute_hovered_hit` 과 같은 함수다(reach 의 `z_order`·`pointer_none_overlay` 원인은 구조적으로 0). `js::script_survey_stats` 는 `net::survey_stats` 같은 probe 전용 전역 카운터.
- 4차 표적 보충(0단계 S): `scripts/compat-corpus.sh refetch-list <라벨>`(각 사이트 `misses.tsv` → N6 필터 `examples/compat_support/refetch_filter.rs` → `<라벨>/refetch-list.tsv`) → `MB_NET_CACHE=… compat-corpus.sh record --refetch <목록>`(출처마다 robots 새로 받기·요청 사이 2초·재시도 없음, 받기는 `mb-page` 예제 `survey_cache refetch` = `net::survey_refetch` — 엔진 와이어 경로, **200 일 때만** 캐시 항목을 덮음). 기록은 `compat-cache/corpus/refetched.tsv`(`recorded.tsv` 아님 — `run` 이 그 마지막 줄로 robots 판정을 읽음), 보고서 끝 열 `supp_status`·`supp_skipped`. 항목 이름은 `net::survey_cache_key(종류, URL)`(document 는 리다이렉트 안 따라감). 보충은 문서(D1·N1·N6)가 정한 것만 — 실사이트를 다시 방문하는 일이다. **함정(5차 3e, 2026-12-05)**: `refetch_list_file` 도 `survey_cache refetch` 도 **요청 시간 제한이 없다** — 응답을 끝내지 않는 서버(3e 의 `rum.beusable.net` 비콘 URL)에 11.5 분 걸려 목록 전체가 멈췄고, 부모 세션이 그 자식 프로세스를 죽여 실패(재시도 없음)로 셈했다(그 줄의 `supp_status` 는 빈칸). 다음 보충 전에 시간 제한을 넣거나 지켜볼 것. 위키백과 `load.php` 는 429 를 준다(4차·5차 모두) — 옛 항목 유지·재시도 없음이 규칙.
- 4차 3단계 P probe(docs/compat-round4.md 3단계 메모): 열 `wide_boxes`·`wide_origins`(뷰포트보다 넓은 상자 / 그중 부모는 안 넓은 것)·`widest_origin`(가장 넓은 상자 경로에서 처음 넓어진 상자 — 3c 모양 열쇠)·`widest_ws`·`cells_zero_width`(글자 있는 0폭 `td`/`th`)·`display_contents`(스타일 트리 기준 — 레이아웃과 무관)·`style_layout_ms`(스타일 + 레이아웃 5회 최소, 3단계 ×1.2 기준)를 `js_*` 뒤에 붙이고, `layout.txt` 에 가장 넓은 상자의 **폭 출처 표**(루트 → 상자)·넓어지기 시작한 상자·0폭 셀 목록을 쓴다.
- 5차 0단계 probe(docs/compat-round5.md 0단계): 열을 맨 뒤에 붙였다 — `js_classic`·`js_nomodule`·`js_module`·`js_dynamic`(값 `done/total` — P1, `js::script_survey_stats` 의 새 필드; 이 카운터는 **스레드 로컬**: `BrowserState` 를 가진 스레드가 그 페이지 스크립트를 다 돌림)·`obs_u_clipped5`·`obs_u_scrollable`(P2 — 옛 `obs_u_clipped` = 둘의 합, `unreachable.txt` 꼬리표 `clipped:scrollable`)·`js_first_blocker`(P3)·`js_api_first5`·`js_api_any5`·`js_api_kinds5`(P4 — 새 목록)·`details_closed`·`details_hidden_elements`(P5). `scripts/compat-js-apis.tsv` 의 넷째 칸 `r5` = 5차 추가 행: 옛 열은 `ApiList::parse_round4`(동결), 새 열은 `parse`. 종류 `prop` = `cannot read property … (near "….X.b")` 의 `X`.
- `crates/mb-agent/tests/fixtures/compat3.html` — 호환성 3차 **추적용** 골든(손으로 쓴 sr-only·`@media`·`!important`·체크박스 해킹·캐러셀). 골든은 오늘의 **틀린** 렌더링을 일부러 기록한다 — 3차 단계가 들어갈 때마다 diff 를 파일 맨 위 주석의 "Chrome 이라면" 목록과 대조. `examples/agent-demo/compat3.html` 은 이 파일의 심볼릭 링크(eval `compat3-menu` 가 씀 — 4b 전엔 실패가 정상, 4b 부터 경로가 열림; LLM 없는 대응 테스트는 mb-agent `compat3_menu_opens_through_its_label_and_leads_to_docs`).
- `crates/mb-agent/tests/fixtures/compat4.html` — 호환성 4차 **추적용** 골든. compat3 와 달리 **스크립트를 돌린** 관찰이다(`tests/golden.rs` `compat4`: `AgentBrowser` + `install_document`, 불러온 직후와 "Menu" 클릭 뒤 두 관찰을 한 파일에). 파일 맨 위 "Chrome 이라면" 목록에 항목마다 고치는 4차 단계가 있다. 단계가 들어갈 때마다 diff 를 그 목록과 대조. `examples/agent-demo/compat4.html` 은 심볼릭 링크(eval `compat4-menu` — 0단계는 틀린 이유로 통과, 1단계 뒤 실패가 정상, 2단계부터 통과). LLM 없는 대응 테스트 mb-agent `compat4_menu_opens_through_its_script_and_leads_to_docs` 는 단계마다 단언을 다시 쓴다.
- `crates/mb-agent/tests/fixtures/compat5.html` — 호환성 5차 **추적용** 골든(compat4 처럼 스크립트를 돌린 관찰 — 전체 쪽 + 400px 굴린 뒤). 파일 맨 위 "Chrome 이라면" 12 항목마다 고치는 5차 단계가 있고, **끝 상태 단언은 문서(0단계 "⑤ 끝 상태 단언")에 동결**: `actions.rs` 의 `compat5_<n>_…` 는 `#[ignore]` 로 들어 있고 그 단계는 `#[ignore]` 만 뗀다(단언을 고치려면 문서 먼저), `compat5_<n>_…_today` 는 오늘의 틀린 동작이라 단계가 끝나면 지운다. 4·5 의 끝 상태 코드는 1b(`hover`)에서. 하위 리소스(8–10)는 테스트 서버 라우트 `/compat5/*`(라우트가 `Content-Type` 을 고름). `examples/agent-demo/compat5.html` 은 심볼릭 링크(eval `compat5-hover-menu` — 1b 전엔 실패가 정상).
- `scripts/package-macos.sh` — `mb-shell` release 빌드를 `dist/mini-browser.app` + `.dmg` 로 패키징.
