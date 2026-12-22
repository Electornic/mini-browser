# 호환성 5차 설계 — 에이전트 행동 + 스크립트 불러오기 + 생성 콘텐츠

> **크레이트 이름은 5.5차(2026-12-06)에서 바뀌었다** — `mb-engine` → `mb-render`, `mb-runtime` → `mb-page`, `mb-dom` 의 `css`·`style`·`dom_select` → `mb-style`. 이 문서의 코드 위치는 쓴 때의 이름 그대로 둔다([대응표](compat-round5.5.md#d1-크레이트-이름경계)).
>
> 상태: **5차 완료 (2026-12-05, `r5-final`)**([판정](#판정--r5-final-2026-12-05--5차-완료-사용자-확인-이대로-완료)) — 목표 9개 중 ①만 못 맞춤(6/20, 목표 ≤3 — 측정 공백 2·#418 2·미진단 2). ②′ intercepted 73 → 56 · ②s 3/3 · ③ 클래식 95.9%·모듈 8/19·동적 45/75 · ④ 0·1 · ⑤ 12/12 · 견고성 0. 기록된 못 맞춤: enwiki 시간 ×1.16, 상자 확인 2건. 사용자 확인 남음(완료를 막지 않음): eval 재실행·IME·새로고침 호버. 6차 후보는 "판정" 절. **4단계 끝 (2026-12-05, `r5-lay-4d`) — `fcaa09f`**: 4a 생성 콘텐츠 `2ebdc50` · 4b `fixed`/`sticky` `552e301` · 4c S6 의 셋 `b05763d` · 4d `outline` 그리기 + `:focus-visible` 포커스 링 — ②′ intercepted 73 → 56 · ②s 3/3 · ⑤ 12/12 · 견고성 수정 2 · 상자 확인 못 맞춤 기록 · **시간 기준 enwiki 못 맞춤**(×1.16 — 4a 의사 요소 캐스케이드, 6차 후보 Bloom 필터)([4단계 끝](#4단계-끝-2026-12-05)). 그 전: **4b 끝 `552e301`** — `fixed`/`sticky`(D6), ⑤ 12/12. 그 전: **4a 끝 `2ebdc50`** — 멈춤 조건 셋은 사용자 결정 "권고대로"(github 새로 닿지 않음 2 받아들임 · `style_layout_ms` 통과 · 상자 확인 못 맞춤 — enwiki 77/83 남은 6 은 6차 카운터, d2 는 전제 오류). 그 전: **3단계 끝 (2026-12-05)**([3단계 끝](#3단계-끝-2026-12-05)): 3a `3de8590` · 3b `04e4713` · 3c(+ `document.title` 표 밖 1/6) `3b70fc3` · 3c2(끼워 넣은 부분 1/2) `d9185f2` · 3d ES 모듈 `90b774e` · 3e 보충 + 전역 `CSSStyleSheet`(표 밖 2/6) + apple browser-too + #418 [별도 조사](#별도-조사--reactnext-수화-불일치-418) `3167e8c` · 마감(문서, 커밋 대기). ① **6/20** · ②′ 5b intercepted 73 ≤ 73 · ③ 257/268 · 8/19 · 45/75 · ⑤ 10/12 · 새로 닿지 않음 0. **`:defined` 항상 참 유지**(사용자 2026-12-05 — N5 44 → 22, `나 → 가` 0; 6차 Shadow DOM 때 다시). **2단계 끝 (2026-12-05)** — 2a + hani 2–4겹 + daum 2겹 `b95989d` · 끼워 넣은 측정 1/2(②′ 5b) `47265a7` · 2b `666e808` · 2c `9c5c0c4` · velog 2겹 `getRootNode` + 마감 `7a0999f`. 표 밖 **5/6 으로 닫음**(사용자 결정 2026-12-05 "안 쓰기" — velog `removeAttributeNode`) · 끼워 넣은 측정 1/2 · 새로 닿지 않음 0. **[D11](#d11-korea-kr-기대-컨트롤-바꾸기-측정-정의-변경) — korea-kr 기대 컨트롤 `textbox:검색` → `button:상세검색`(사용자 결정 2026-12-05, 커밋 대기) — ① 은 모든 라벨에서 8 → 7/20(정의 변경, 엔진 아님)**. 다음 = 3단계. **1단계 완료 (2026-12-05)**([1단계 끝](#1단계-끝-2026-12-05)) — eval 재실행·IME 주소창/비밀번호 확인은 사용자 쪽 대기. 다음 = 2단계. **0단계 완료 (2026-11-29) — ②′·②s 목표 창 확정(사용자 "네, 둘 다")**([0단계 메모](#0단계--측정-정비)). **설계 확정 (2026-11-29)** — 결정 D1–D10 은 사용자가 2026-11-29 에 권고안대로 정했다("권고대로" — 재검토가 올린 결정 항목 넷 포함). 5차 진행 중에 올 결정 지점은 ②′·②s 목표 창(`r5-base` 직후)과 `:defined`(`r5-load-3d` 측정 뒤)·4a 의 `style_layout_ms` ×1.15 초과 시(넘으면 사용자 확인)다. 출발점은 `main` `8efaca8`(테스트 1365, 호환성 4차 완료 — [compat-round4.md](compat-round4.md#4차-완료-2026-11-29)). 같은 날 두 갈래 리뷰(코드 대조·웹 표준/측정)와 문서 전체 재검토(일관성·구현 가능성)를 반영했다 — 리뷰가 바로잡은 것은 [리뷰가 바로잡은 것](#리뷰가-바로잡은-것)에 모았고, 본문은 이미 고쳤다.
>
> 이 문서의 수치는 전부 4차 동결 코퍼스를 오프라인으로 재생한 `r4-final`(`b6bfba6` 엔진) 출력과, 그 캐시의 문서 본문을 세어 얻었다. 사이트는 다시 방문하지 않았다. 코드 위치는 `8efaca8` 기준이다.

이 문서만 읽고 어느 단계든 이어받을 수 있게 쓴다. 4차와 같은 틀이다: 단계마다 **목표 → 세부 항목 → 설계 결정 → 테스트 → 측정·완료 기준 → 위험 → 노력**. 용어(ours/browser-too, `ok*`, 라벨, `obs_unreachable` 범주, 양파, 끼워 넣기)와 측정 프로토콜은 4차의 [공통 규칙](compat-round4.md#범위와-순서)을 그대로 잇는다. 여기에는 5차에서 **달라지는 것**만 적는다.

**4차와 다른 점**: 4차는 "에이전트가 보는 것·누를 수 있는 것이 Chrome 과 같은가"를 주 지표로 삼았고, ①(기대 컨트롤 누락)만 못 맞췄다(8/20, 목표 ≤3). 8곳의 원인은 전부 **스크립트**다. 그리고 4차는 관찰·클릭만 맞췄지 **다른 행동**(키보드 활성화·호버·상자 안 스크롤)은 그대로 뒀다. 그래서 5차의 축은 셋이다:
1. **에이전트 행동 계약** — 키보드로 누르기, 마우스 이벤트와 호버, 스크롤 상자 안 스크롤, `aria-hidden`. 사람 입력의 한글 조합(IME)도 여기 넣는다.
2. **스크립트 불러오기 모델** — 지금은 "문서에 원래 있던 클래식 스크립트를 순서대로 한 번"뿐이다. 동적으로 넣은 `<script>`·`<link>`, `defer`/`async`, ES 모듈까지.
3. **남은 그리기 중 에이전트에게 보이는 것** — 생성 콘텐츠 상자, `position: fixed`/`sticky`, 4차 S6 의 레이아웃 셋.

CSS 버림 수(4차 보조 지표)는 목표를 맞췄으므로(1,332 → 516) **5차에서는 판정하지 않고 참고로만** 적는다(D10).

### 리뷰가 바로잡은 것

초안이 틀렸던 것(아래 절들은 이미 고쳤다):
1. **동적 스크립트를 Rust `execute_script` 로 다시 부를 수 없다.** 삽입 훅은 JS 호출 안에서 돈다. rquickjs 0.14 는 런타임 잠금을 `RefCell::borrow_mut` 로 잡아(`rquickjs-core` `safe_ref.rs` 32행) 다시 들어가면 패닉하고, `__mb_elem_append_child` 는 `dom.borrow_mut()` 를 쥔 채 돈다(`js/element.rs` 524–539). 그리고 `custom_elements.rs` 의 삽입 감싸기는 커스텀 요소가 정의돼 있을 때만 일한다(282행 `anyDefined`) — 공짜 훅이 아니다. → 3b 를 다시 설계했다(늘 켜진 별도 감싸기 + `Ctx` 를 받는 평가 훅).
2. **요소 스크롤 오프셋을 뷰 캐시 키나 `ClipTable` 에 넣으면 스크롤마다 스타일·레이아웃을 다시 돈다.** `build_document_view` 가 스타일·레이아웃·페인트를 한 번에 하고(`view.rs` 65), `ClipTable` 은 `HashMap<NodeId, Rect>` 일 뿐이다. 페이지 스크롤은 이미 캐시 **밖의** 프레임 입력이다(`render::translate`·`compute_hovered_hit` 의 `scroll_offset`). → 1c·4b 는 같은 방식(`ScrollState` 프레임 입력)으로 다시 썼다.
3. **`overflow: hidden` 도 스크롤 상자다**(CSSOM View — `scrollTop`·`scrollIntoView` 가 굴린다. 사람 휠만 안 됨. 굴릴 수 없는 것은 `overflow: clip`). 초안은 hidden 을 "굴릴 수 없음"으로 셌다. → D4·P2·D6 을 고쳤다.
4. **"가운데로 굴리기"는 WebDriver 가 아니다.** WebDriver 의 요소 클릭은 `block: "end", inline: "nearest"` 이고, 가운데는 Puppeteer/Playwright 식(CDP `scrollIntoViewIfNeeded`)이다. 엔진은 이미 가운데로 굴린다(`reach::scroll_target`) — 그대로 두고 출처를 바로 적었다.
5. **② 의 `clipped −50%` 목표는 정의 변경과 부딪힌다.** P2 가 `r5-base` 전에 스크롤 상자 몫을 `scrollable` 로 옮기면 남은 `clipped` 에는 1c 가 줄일 것이 없다. → 목표를 "`scrollable` 중 실제 클릭 경로로 닿는 비율"로 바꾸고, 옛 열은 동결했다(D9).
6. **생성 콘텐츠 상자에 호스트 `NodeId` 를 그대로 주면** 인라인 크기 메모(`layout/inline.rs` 525 — 키 `(NodeId, …)`)와 클립 표(`clip.rs` 142)가 호스트 것과 섞인다. → `StyledNode` 에 `pseudo` 표시를 두고 두 키에 넣는다(4a).

재검토가 바로잡은 것:
7. **`el.click()` 의 활성화도 같은 재진입 함정이다**(1번과 같음 — JS 호출 안에서 `BrowserState`·`dispatch_event` 를 부를 수 없다). 그리고 지금 체크박스는 `click` 을 먼저 쏘고 뒤에 토글한다(Chrome 은 반대 — 먼저 토글, 취소면 되돌림). → 1a 를 "JS 쪽 동기 부분 + Rust 큐의 이동·제출"로 나눴다.
8. **에이전트가 휠로 상자를 굴리면** 포인터가 옮겨 가 호버 메뉴가 열리고(D5 포인터 유지), 안쪽 상자가 휠을 먹고, 24px 단위로 끊겨 probe 의 계획과 어긋난다. → 에이전트 굴리기는 모두 `from_agent` "스크롤 이동" 입력(정확한 오프셋, 포인터 안 움직임)으로(D4·1c).
9. **`WindowInput` 에는 이미 누름 가장자리·누른 상태가 있고** 에이전트 클릭은 세 프레임으로 온다. 바뀌는 것은 엔진이 클릭을 **떼는 프레임**에 처리하는 것 — 사람 클릭의 동작 변화라 D5 에 사용자 결정 항목으로 올렸다.
10. **④ 목록에 이름을 더하는 것만으로는 숫자가 안 바뀐다** — 분류기는 `… of undefined/null` 을 page-bug 로 본다. → P4 에 "속성 읽기 실패" 분류 종류를 더했다.
11. 사용자가 정해야 할 것 넷을 D 절에 올렸다: hidden 상자를 에이전트만 굴리기(D4), 다른 출처 모듈의 CORS(D2), 비밀번호 칸 IME 끄기(D8), 사람 클릭이 떼는 순간으로(D5).

마지막 검토(결정 뒤)가 바로잡은 것:
12. **`el.click()` 이동이 정책 게이트를 빠져나갈 뻔했다** — 출처가 프레임 단위라 `--window` 의 사람 프레임에 실린 페이지 타이머의 `a.click()` 이 사람 출처로 허용 목록 밖으로 이동할 수 있었다. → 이동·제출 큐는 "사람 입력 디스패치 안"일 때만 사람 출처, 나머지는 `from_agent` 로 게이트를 지난다(1a(b)).
13. **④ 의 "속성 읽기 실패" 분류가 쓸 `near` 가 만들어지지 않는다**(`wants_near` 는 `not a function`·`not a constructor` 에만). → 0단계 probe 커밋에서 넓히고, 옛 라벨은 사람이 판정(D9 ④).
14. 클릭을 떼는 프레임으로 옮기면 생기는 가장자리(출처가 바뀐 뗌·크롬 위 뗌), `scroll` 도구가 휠이면 포인터 아래 상자를 굴리는 문제, IME 이벤트를 한 프레임에 여럿 받기·셸이 포커스 종류를 아는 길, SVG 래스터가 알파를 흰 바탕에 눕히는 것(1f) — 각 절에 반영.

---

## 출발점 (`r4-final`)

### ① 을 못 맞춘 8곳 — 원인과 5차의 자리

4차 [2단계 진단표](compat-round4.md#측정완료-기준-2단계)와 `r4-final` 콘솔에서 옮겼다. "첫 막힘"만 확인했고 그 뒤에 겹이 더 있을 수 있다(4차 2단계의 양파).

| 사이트 | 누락 | 첫 막힘 | 고치는 것 | 5차 자리 |
|---|---|---|---|---|
| daum | 4개 전부(요소 0) | 앱 번들 최상위의 `canvas.getContext("2d")` — 없어서 던짐(코드는 `null` 이면 넘어가게 짜여 있음). 광고 SDK 둘은 `console.debug` 없음 | `getContext` → `null`, `console.debug` | 2단계 |
| kakaocorp | 3개 전부 | 카카오 SDK 의 `navigator.platform.replace(…)` → `Kakao` 미정의 → Nuxt 하이드레이션이 멈춰 `visibility:hidden` 이 안 풀림. korea-kr 도 같은 SDK 줄에서 죽음(뒤쪽 줄) | `navigator.platform` | 2단계 |
| hani | `link:경제` | axios `isURLSameOrigin` 의 `a.pathname.charAt(0)` — `<a>` 의 URL 속성이 없음 → Next `_app` 청크가 던짐 | `<a>`/`<area>` URL 분해(HTMLHyperlinkElementUtils) | 2단계 |
| korea-kr | `textbox:검색`(→ D11 로 기대 컨트롤을 `button:상세검색` 으로 바꿈 — 사용자 결정 2026-12-05. 새 정의로는 모든 라벨에서 누락 없음) | `Nethru_SetCookie.arguments.length` — quickjs-ng 의 `Function.prototype.arguments` 접근자(`js_throw_type_error`, `quickjs.c` 16557–16564)는 prototype 이 있는 sloppy 함수에선 던지지 않고 **`undefined` 를 돌려주고**, strict·화살표·메서드에선 던진다. 그래서 `… .length` 에서 "length of undefined" | 근사 심(D10) | 2단계 |
| velog | `button:로그인` | `ReadableStream` 없음(Next.js RSC 스트림) | 최소 `ReadableStream` + `Response.body` | 2단계 |
| google | `link:gmail` | 인라인 스크립트가 `<link id=ogb_ss media=print>` 를 `onload`/`if (l.sheet)` 로 `media='all'` 로 켠다 — `<link>` 의 `load`·`.sheet`·`media` 반사가 없음 | `HTMLLinkElement` `load`·`sheet`·`media` + 속성 바뀌면 시트 다시 평가 | 3단계 |
| enwiki | `link:main page` | 동적으로 넣은 `<script>` 를 돌리지 않음(ResourceLoader) | 삽입된 스크립트 실행 | 3단계 |
| naver | `button:검색`·`link:메일`·`link:카페`·`link:뉴스` | 본문이 ES 모듈(외부 모듈 2, `modulepreload` 3). 콘솔의 첫 `Uncaught` 는 광고 라이브러리의 `not a function (near "Na")` — daum 과 같은 라이브러리 | ES 모듈(D2) + `Na` 진단 | 3단계 |

- **첫 막힘이 작은 API 인 곳이 다섯**(daum·kakaocorp·hani·korea-kr·velog)이다. 겹이 더 없으면 2단계만으로 ① 이 8 → 3 이 된다. (D11 뒤: korea-kr 의 누락은 정의 문제였다 — 새 정의로 출발 ① 은 7/20.)
- **로딩 모델이 셋**(google·enwiki·naver)이다. 3단계 몫이다.

### 행동 쪽 갭 (코드 확인)

| 갭 | 지금 | 위치 |
|---|---|---|
| 키보드 활성화 | Enter 는 `keydown` 뒤 감싼 폼 제출만(`<a>` 는 이동 안 함, `<button type=button>` 도 폼을 제출 — 기본 제출 버튼 판정을 건너뜀, `click` 없음). Space 는 아무 요소에서도 활성화 안 함 — **버그**: 체크박스·`type=submit` 에 포커스가 있으면 `is_text_field_tag` 가 태그만 봐서 `value` 끝에 `' '` 가 붙는다 | `state/events.rs` 155–235 `dispatch_typed_keys`, `state/mod.rs` 1630–1681 |
| 마우스 클릭의 기본 행동 | 한 블록(`state/mod.rs` 650–738: JS `click`·체크 토글·제출 버튼·`link_href_from`·팝오버). 포커스는 그 뒤 따로(`dispatch_focus_change` 1024). `find_default_submit_button`(1691)은 노드에서 위로 가장 가까운 `<button>` 만 찾는다 — `input[type=submit/image]` 를 몰라서 **`<input type=submit>` 을 마우스로 눌러도 제출이 안 되고**, `disabled` 도 안 본다. `HTMLElement.prototype.click()` 이 없다 | `state/mod.rs` |
| `<details>`/`<summary>` | 클릭으로도 안 열린다(토글 동작·UA 숨김 규칙 없음) | `style/defaults.rs` 에 규칙 없음 |
| 마우스 이벤트 | `click` 하나만 쏜다. `mouseover`/`mouseenter`/`mousemove`/`mousedown`/`mouseup`/`pointer*` 없음 — JS 호버 메뉴는 사람에게도 안 열린다 | `state/mod.rs` 664 |
| 호버 | MCP 도구 10개(`navigate`·`observe`·`click`·`type`·`press`·`scroll`·`back`·`forward`·`screenshot`·`wait_for`)에 호버 없음. 에이전트 클릭 뒤 settle 프레임은 마우스 없는 `WindowInput::default()` 라 `:hover` 가 바로 풀린다. `press`·`scroll`·`type` 프레임·`observe_raw`·`screenshot` 도 마우스 `None`. 그런데 `click` 도구 설명은 이미 "hover and click events fire" 라고 말한다(사실이 아님) | `mb-mcp/src/server.rs` 123–211, `mb-agent/src/browser.rs` 294·465–531·704·1347, `mb-mcp/src/prompts.rs` 85 |
| 스크롤 | 페이지 스크롤 오프셋 하나뿐. 요소 스크롤·`scrollTop`·`scrollTo`·`scrollIntoView`·`scroll` 이벤트 없음. 에이전트 `scroll` 은 `dy` 만(페이지 휠) | `state/events.rs` 129–142, `browser.rs` 506–515 |
| `clipped` | 스크롤 상자에 잘린 요소는 `NotInteractable`("can't scroll inside boxes"). mdn 사이드바 124 가 이것 | `reach.rs` 144–167, `error.rs` 375 |
| `aria-hidden` | 무시(4차 N4 — 5차 재검토) | `mb-agent/tests/actions.rs` 1291 `aria_hidden_is_ignored_by_the_observation` |
| `position: fixed` | 흐름 밖 + 초기 포함 블록에 놓이지만 **페이지와 같이 스크롤된다**(페이지 목록 전체를 `CHROME_HEIGHT - scroll_offset` 로 옮김) — 스크롤 뒤 고정 머리띠가 대상을 덮는 일이 없다(Chrome 과 다름) | `state/mod.rs` 1098–1103, `layout/absolute.rs` 43–55 |
| `position: sticky` | 정적 배치(`@supports` 거짓) | `css/supports.rs` 37 |
| 사람 입력의 한글 | IME 를 켜지 않는다(`set_ime_allowed` 없음, `WindowEvent::Ime` 처리 없음). macOS 는 키마다 조합 전 자모를 `KeyEvent.text` 로 준다 → 검색창에 `ㅇㅏㄴㄴㅕㅇ…`(사용자 실측 2026-11-29, naver 검색). 주소창(`edit_line`)도 같다. 에이전트 `type` 은 완성형을 한 번에 넣어서 괜찮다 | `mb-shell/src/window.rs` 260–262·338·407–416 |

### 불러오기 쪽 갭 (코드 확인)

| 갭 | 지금 | 위치 |
|---|---|---|
| 스크립트 실행 | `install_document` → `run_scripts` 가 문서 순서로 **모두 동기**로 돈다. `defer`·`async` 를 읽지 않는다. `type` 은 클래식만(`module`·`importmap`·JSON 은 조용히 건너뜀). `nomodule` 을 안 봐서 **`nomodule` 스크립트가 돈다**(모듈이 없는 지금은 맞는 폴백) | `state/mod.rs` 420–550, 1581–1615 |
| 동적 `<script>` | 실행 안 함(`appendChild` 훅은 태그를 안 봄). `load`/`error` 이벤트 없음 | `js/element.rs` 521–539, 1001–1031 |
| 동적 `<link rel=stylesheet>` | 받지 않음, `load` 없음, `.sheet` 없음, `media` 반사 없음(동적 `<style>` 은 다시 모음) | `resource.rs` 20–30, `element.rs` 1182–1185 |
| ES 모듈 | rquickjs `loader` 기능 꺼짐(`mb-runtime/Cargo.toml` 12행 `features = ["macro"]`). `Module::`·`set_loader`·import map 없음 | spa-roadmap [Tier 2](spa-roadmap.md#tier-2--진짜-빌드-산출물-script-typemodule) — 내용은 지금도 맞음 |
| 스크립트 받기 | `net::load_script` — 막는 호출, `MB_NET_CACHE` 를 지남, 200 만 봄(Content-Type 안 봄). 문서 로드 때는 이동 작업 스레드에서 병렬로, 그 뒤는 JS 스레드에서 막고 받게 된다(fetch/XHR 도 그렇다) | `net.rs` 168–179, `resource.rs` 40–69 |
| 이벤트 고리 | 프레임마다 `drain_pending_jobs`(마이크로태스크 ↔ 만기 타이머, 1024바퀴 상한) → rAF. 각 최상위 스크립트 뒤에도 비운다. 프레임 사이 네트워크 없음 | `js/mod.rs` 571–575, 635–678 |

### 코퍼스의 스크립트 종류 (캐시 문서 본문을 셈)

| 사이트 | 모듈(외부) | `nomodule` | `modulepreload` | import map |
|---|---:|---:|---:|---:|
| naver | 2 | 0 | 3 | 0 |
| mdn | 5 | 0 | 0 | 0 |
| github | 6 | 0 | 59 | 1 |
| bbc | 1 | 1 | 0 | 0 |
| apple | 5 | 0 | 0 | 0 |
| hani·velog·d2 | 0 | 1씩 | 0 | 0 |
| crates.io | 0(인라인 `import()` 로 앱 전체 시작) | 0 | 33 | 0 |

- 인라인 모듈은 없다. `nomodule` 이 있는 4곳은 모듈을 켜는 순간 그 스크립트를 **건너뛰어야** 한다 — 지금 돌던 폴백이 사라지므로 요소 diff 가 날 수 있다(3단계 위험).
- crates.io 는 캐시에 앱 청크(`/_app/…`)가 하나도 없다. 모듈을 켜도 보충 전에는 요소 0 그대로다.
- 다른 모듈 문서의 **진입 모듈은 이미 캐시에 있을 것이다** — 문서 로드의 `resource::load_scripts` 가 `type` 으로 거르지 않고 모든 `<script src>` 를 받기 때문이다(`resource.rs` 252–273; 녹화도 같은 엔진). 그 아래 `import` 그래프는 녹화에 없다 → 3단계 끝 보충(D1).

### 지표의 지금 값 (`r4-final`)

| 지표 | 값 |
|---|---|
| 견고성 | panic/timeout/nav-fail 0/0/0 · `[mb-budget]` 0 · 퍼저 3만 실패 0 |
| ① 기대 컨트롤 누락 | 8/20 |
| ② `obs_unreachable` ours | 0.0734 (257/3,499) — hidden 0 · clipped 183(mdn 124 · hani 48 · korea-kr 5 · d2 3 · 그 밖 3) · offscreen_x 1 · intercepted 73 |
| ③ 스크립트 완주 | 244/272 (89.7%) · `Uncaught`(중복 제거) 36 |
| ④ missing-api 첫·어느 줄 | 1 · 1(docsrs `attachShadow`) — 동결 목록 `scripts/compat-js-apis.tsv` 기준. 목록 밖에서 콘솔에 이름이 보이는 것: `ReadableStream`·`IDBIndex`·`getContext`·`performance.mark`·`CSS`·`Audio`·`compareDocumentPosition`·`dataset` |
| 참고: 합산 버린 선언 ours | 516(kowiki 제외; 전체 520) |

---

## 결정 (사용자 — 2026-11-29)

각 결정은 선택지 → **권고** → 이유 → **결정** 순서다. 사용자가 2026-11-29 에 D1–D10 을 모두 권고안대로 정했다(각 절 끝 "결정" 줄). 선택지와 이유는 나중에 다시 볼 수 있게 남겨 둔다.

### D1. 코퍼스 캐시

4차 동결 캐시(2026-11-26 녹화 + 4차 보충 ①②)의 문제:
- 5차 3단계(동적 스크립트·모듈)가 **새 요청**을 낳는다. 녹화에 없는 요청은 `offline-miss`(`ok*`)가 된다. 4차 2단계와 같은 구조다.
- crates.io 는 문서만 있다(앱 청크 0).
- 이미지·폰트 URL 약 132개가 **HTML 소프트 404** 를 담고 있다(d2 61 · velog 20 · github 20 · yna 13 · korea-kr 11 · docsrs 4 · apple 3). 캐시 적중이지만 내용이 틀렸다 — 디코드에 실패해 그 그림만 빠진다(Robustness 규칙 1). 녹화 때 사이트가 그렇게 응답한 것이라 다시 녹화해도 같을 가능성이 크다(확인 안 됨).

| 선택지 | 내용 | 득 | 실 |
|---|---|---|---|
| **A (권고)** | 동결 유지 + **표적 보충 한 번**: 3단계 끝에 미스 목록(4차 N6 규칙 그대로 — css·js·font·img 는 호스트 무관, 그 밖은 문서와 같은 호스트만, 비콘 흔적 제외) | 4차 `r4-final` 과 바로 비교. 방문은 미스 목록뿐 | 11-26 문서와 다른 날의 하위 리소스가 섞인다(해시 청크가 사라졌으면 404 로 남음) |
| B | 0단계에 25곳 전체 재녹화(새 기준선) + 3단계 끝 보충 | 새 날짜에서 시작 | 4차와 비교가 끊김. 25곳 재방문. 녹화 도구가 우리 엔진이라 모듈 청크는 어차피 3단계 뒤 보충이 필요 |
| C | 완전 동결(보충 없음) | 방문 0 | 3단계 효과가 `ok*` 에 가려짐 |

권고 이유: 재녹화(B)는 녹화 도구가 우리 엔진이라 3단계가 새로 내는 요청을 미리 받을 수 없다 — 보충은 어차피 필요하다. 소프트 404 는 그림만 잃고 에이전트 지표(①–④)를 바꾸지 않는다.

- **crates.io**(4차 N1-나 유지 권고): 보충 뒤 앱이 그려지더라도 **① 의 분모에 넣지 않는다**(20곳 그대로). 결과는 따로 적는다. 분모를 바꾸면 4차와 비교가 끊긴다.
- 방문 윤리는 4차와 같다: robots.txt 새로 받아 확인, 차단이면 `blocked` 만, GET 만, 식별 토큰 없는 기본 UA, 순차, 요청 사이 2초, 200 일 때만 캐시 항목 덮기(`--refetch`).

**결정(2026-11-29, 사용자 — "권고대로")**: **A** — 동결 캐시 유지 + 3단계 끝 표적 보충 한 번(4차 N6 규칙). crates.io 는 ① 의 분모에 넣지 않는다(20곳 그대로). 방문 윤리는 위 그대로 승인됨.

### D2. ES 모듈을 5차에 넣을까

4차 D3 은 ES 모듈을 "별도 설계 문서(spa-roadmap Tier 2)"로 뺐다. spa-roadmap 의 Tier 2 결정(2026-11-21)은 "수요가 생길 때 연다"였다. 지금 수요: naver ①, 모듈 문서 5곳(naver·mdn·github·bbc·apple), crates.io(앱 전체), 그리고 `:defined` 를 명세로 되돌릴 조건(4차 N5).

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | **넣는다** — 3단계 마지막 부분(3d). 정적 `import`, 동적 `import()`, import map(github 1), `nomodule` 건너뛰기, 모듈은 `defer` 순서. `modulepreload` 는 힌트라 무시(받기는 로더가 `import` 할 때 — 3d). **CORS 는 검사하지 않는다**(근사 — 아래). 모듈이 들어가면 `:defined` 를 명세로 되돌릴지 `r5-load-3d` 측정 뒤 정한다(4차 N5 의 조건) |
| 나 | 동적 클래식 스크립트·`<link>`·`defer`/`async` 까지만. 모듈은 계속 별도 |
| 다 | 정적·동적 `import` 만, import map 은 빼고 |

권고 이유: spa-roadmap 이 이미 실현 가능성을 확인했다(동기 `Runtime::set_loader` + 로더 안에서 막는 `net::load_script`, 비동기 재작성 불필요). 남은 큰 일은 실행 순서(모듈 = `defer`)와 `nomodule` 이고, 이 둘은 3단계의 동적 스크립트·`defer` 와 같은 자리를 고친다. import map 은 JSON 으로 지정자를 바꾸는 표 하나라 작다. 나는 naver 를 계속 비워 두므로 ① ≤3 이 2단계 결과에만 걸린다.

- **다른 출처 모듈의 CORS**(리뷰 반영 — 사용자 결정 항목): Chrome 은 다른 출처 모듈에 `Access-Control-Allow-Origin` 이 없으면 거절한다. 캐시는 응답 헤더를 들고 있지만(`net/cache.rs` 173–176), 녹화 요청은 `Origin` 헤더 없이 나갔다 — 많은 CDN 이 `Origin` 이 있을 때만 ACAO 를 돌려주므로 헤더로 판정하면 **Chrome 에선 되는 모듈을 거짓으로 거절**한다. 권고: **검사하지 않는다**(클래식 스크립트와 같게 — 더 많이 돌아가는 쪽의 근사). 실사이트 모듈은 거의 같은 출처·공개 CDN 이라 차이가 작다. 대안: ACAO 가 캐시에 있을 때만 검사.

**결정(2026-11-29, 사용자 — "권고대로")**: **가** — ES 모듈을 5차 3d 에 넣는다(정적·동적 `import`, import map 합치기, `nomodule` 건너뛰기, `modulepreload` 무시). 다른 출처 모듈의 **CORS 는 검사하지 않는다**(근사). `:defined` 는 `r5-load-3d` 측정 뒤 다시 정한다.

### D3. 키보드 활성화 계약

4차 1단계 계약 갱신이 `not_interactable` 힌트에서 "Tab + Enter" 를 뺐다(엔진의 Enter 가 포커스된 버튼·링크를 활성화하지 않아서 — `error.rs` 단위 `no_not_interactable_hint_promises_a_keyboard_activation`).

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | **Chrome 처럼**: 클릭의 기본 행동(JS `click` · 체크 토글 · 제출 버튼 · 링크 이동 · 팝오버 · `<summary>` 토글)을 한 함수 `activate(node)` 로 모으고, 마우스 클릭·키보드·`el.click()` 이 같이 부른다. Enter = `keydown`(막히지 않으면) 때 `a[href]`·`button`·`input[type=submit/reset/button/image]`·`summary`. Space = `keyup` 때 `button`·체크박스·라디오·`summary`·버튼형 `input`(링크는 아님). 막는 것: Enter 는 `keydown`·`keypress`(지금 없음 — 새로 쏜다)의 `preventDefault`, Space 는 `keydown`·`keypress`·`keyup` 셋 다. 텍스트 칸과 **체크박스·라디오**의 Enter 는 암묵 제출(Chrome `ShouldSubmitImplicitly`) — 폼의 기본 버튼(트리 순서 첫 제출 버튼, `form=` 으로 붙은 컨트롤 포함)을 거친다. 기본 버튼이 `disabled` 면 제출하지 않는다(HTML·Blink `SubmitImplicitly` — 다음 버튼으로 넘어가지 않음). 키보드 활성화는 포커스를 옮기지 않는다. `press` 가 `Space` 를 받고, 힌트·도구 설명·테스트를 같이 고친다 |
| 나 | Enter 만 링크·버튼에. Space 는 체크박스 버그만 고침 |

권고 이유: 키보드 활성화는 사람 관전자가 보는 동작과 같아야 하고(concept.md), 같은 함수를 지나면 정책 게이트(링크 이동)·라벨·팝오버 규칙이 한 곳에 남는다. 지금의 `<button type=button>` Enter 제출은 버그다.

- `<details>`/`<summary>`(같이 넣음):
  - 닫힌 `<details>` 는 첫 `<summary>` 밖의 자식(글자 포함)을 **상자를 만들 때** 뺀다. Chrome 은 그림자 슬롯으로 숨기므로 **작성자 CSS 의 `display` 로 다시 보이게 할 수 없다** — 그래서 `is_hidden_by_ua`(작성자가 이김, 요소만 숨김, 부모 문맥 없음 — `style/defaults.rs` 436)가 아니라 `box_tree::prepare` 에서 뺀다.
  - `<summary>` 가 없으면 Chrome 은 "Details" 요약을 만든다 — 근사: 만들지 않고 첫 자식도 숨기지 않는다(관찰에 내용이 남음 — 메모).
  - `<summary>` 활성화가 `open` 속성을 토글한다. `<summary>` 안의 대화형 내용(링크·버튼)을 누르면 토글하지 않는다.
  - `toggle` 이벤트는 **`open` 속성이 바뀔 때마다**(`.open =`·`setAttribute` 포함) 다음 작업으로, 한 작업 안의 여러 번은 하나로 합쳐 쏜다. `ToggleEvent` 의 `oldState`/`newState`.
  - 접힌 내용은 관찰에서 빠진다(숨긴 것이 맞다). 0단계 P5 가 닫힌 `<details>` 안의 관찰 요소 수를 미리 잰다(github 이 많이 씀 — 4차 1a 의 `hidden` 처럼 사라질 요소를 예측).
  - `<summary>` 의 역할은 `button`(펼침 상태 표시는 관찰 형식 그대로).

**결정(2026-11-29, 사용자 — "권고대로")**: **가** — Chrome 처럼(Enter·Space 활성화, 암묵 제출의 기본 버튼 규칙, `<details>`/`<summary>`). 계약 변경(힌트·`press Space`·도구 설명) 포함.

### D4. 스크롤 상자 안 스크롤

mdn 사이드바 124 와 같은 `clipped` 는 Chrome 에서는 사이드바를 스크롤하면 닿는다. 엔진에 요소 스크롤이 없어서 거절된다.

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | **요소 스크롤을 넣는다**: 스크롤 상자(`overflow: auto/scroll/overlay` **와 `hidden`** — CSSOM View. 굴릴 수 없는 것은 `overflow: clip` 뿐)마다 스크롤 오프셋. 사람 휠은 포인터 아래의 가장 안쪽 **사용자 스크롤 가능** 상자(`hidden` 제외)부터, 한 프레임의 휠은 한 상자만 움직인다(래칭 — 끝에 닿은 뒤 다음 휠부터 바깥으로). **에이전트 클릭은 조상 스크롤 상자(hidden 포함)를 안쪽부터 굴리고**, 그다음 페이지를 굴린다(Puppeteer/Playwright 식 가운데 정렬 — 엔진의 페이지 굴리기와 같음. WebDriver 는 `end`/`nearest`). `scroll` 도구는 `target`(선택 — 그 요소의 가장 가까운 사용자 스크롤 가능 상자)을 받는다. 사람 휠은 휠 입력, **에이전트의 굴리기는 `from_agent` "스크롤 이동" 입력**(대상 상자 + 정확한 오프셋 — 공유 굴리기 계획에서 나온 값, 포인터를 움직이지 않음)으로 — 둘 다 합성 `WindowInput` 이고 에이전트 전용 DOM 단축로가 아니다(AGENTS.md). 휠로 하면 ① 포인터가 상자 위로 옮겨 가 호버 메뉴가 열리고(D5 의 포인터 유지), ② 안쪽 다른 상자가 휠을 먹고, ③ 휠 단위(24px)로 끊겨 probe 의 계획과 실제 굴림이 달라진다. JS: `scrollTop`/`scrollLeft`(읽기·쓰기, 범위로 자름)·`scrollHeight`/`scrollWidth`·`clientHeight`/`clientWidth`·`scrollTo`/`scrollBy`·`scrollIntoView`(기본 `start`/`nearest`, 불리언 인자 받음)·`window.scrollX/Y`/`pageYOffset`/`scrollTo`/`scrollBy`·`document.scrollingElement`·`documentElement.scrollTop`·`scroll` 이벤트(렌더링 단계에서 rAF 앞, 비동기) |
| 나 | 에이전트 클릭의 조상 굴리기만(도구·JS 없음) |
| 다 | 5차에서도 뺀다 |

권고 이유: 관찰은 클립을 안 보므로(a11y 식) 에이전트는 사이드바 링크를 이미 **본다** — 누르면 거절될 뿐이다. 클릭이 조상을 굴리면 Chrome 자동화 도구(WebDriver·Playwright 의 "scroll into view")와 같아지고, 거절 힌트 하나가 사라진다. JS 표면은 SPA 가 흔히 읽는다(무한 스크롤·"맨 위로").

- **사람이 못 하는 굴리기(사용자 결정 항목)**: `overflow: hidden` 상자는 사람 휠로 못 굴린다. 에이전트 클릭이 그것을 굴리면 "사람이 못 누르는 것은 에이전트도 못 누른다"는 지금 `click` 도구 설명과 어긋난다 — 단 WebDriver·Playwright 는 그렇게 하고, 사람은 캐러셀 버튼으로 같은 상태를 만들 수 있다. 권고: **굴린다**(자동화 도구와 같게) + `click` 도구 설명(`prompts.rs` 88 "If a person couldn't press…")과 서버 지시 9번(`prompts.rs` 65)을 "보이게 굴릴 수 있으면 굴려서 누른다"로 고친다. 대안: hidden 은 굴리지 않고 지금처럼 `clipped` 거절(캐러셀 힌트).
- **`overflow: hidden` 캐러셀**: 클릭이 hidden 상자도 굴리므로, 다른 슬라이드의 링크를 누르면 캐러셀이 **스크롤로** 움직여 그 링크가 보인 뒤 눌린다(WebDriver·Playwright 와 같음). 캐러셀이 `transform` 으로 슬라이드를 옮기는 경우(흔함)는 스크롤로 안 보이므로 지금처럼 `clipped` 로 거절된다(4차 캐러셀 힌트 그대로). hani 48 · korea-kr 5 가 어느 쪽인지는 0단계 P2 가 가른다.

- 가로 스크롤(`offscreen_x` 1)은 여전히 뺀다 — 요소 스크롤의 `scrollLeft` 는 받지만 에이전트 클릭은 세로만 굴린다(4차 1c 의 in-view centre 거절 그대로). 가로 굴리기는 6차 후보.
- `scroll-snap-*`·`overscroll-behavior` 는 뺀다.

**결정(2026-11-29, 사용자 — "권고대로")**: **가** — 요소 스크롤(hidden 포함 스크롤 상자, 사람 휠은 hidden 제외·래칭, 에이전트는 `from_agent` 스크롤 이동 입력). **에이전트 클릭은 `overflow: hidden` 상자도 굴린다** — `click` 도구 설명을 "보이게 굴릴 수 있으면 굴려서 누른다"로 고친다. 가로 굴리기·`scroll-snap` 은 뺀다.

### D5. 마우스 이벤트와 호버 도구

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | (i) **클릭이 Chrome 의 이벤트를 쏜다**(순서는 1b): 포인터가 움직이면 옛 대상에 `…out`/`…leave`, 새 대상에 `…over`/`…enter`, 그리고 `…move`. 누르면 `pointerdown`/`mousedown` → 포커스 → `pointerup`/`mouseup` → `click`. 사람 마우스도 같다. (ii) **에이전트 포인터는 남는다**: 에이전트의 **모든** 프레임(settle·`press`·`scroll`·`type`·관찰·`screenshot`)이 마지막 포인터 위치를 넣는다(사람 마우스처럼) — 클릭한 요소의 `:hover` 가 유지된다. (iii) **MCP 도구 `hover`(요소)** 를 더한다 — 포인터를 in-view centre 로 옮기고 settle, 관찰을 돌려준다. 가로챈 호버도 클릭처럼 거절 |
| 나 | (i)만. 호버 도구·포인터 유지 없음 |
| 다 | 뺀다 |

권고 이유: 4차 D5 위험 — `:hover` 로만 열리는 메뉴의 링크가 1a 뒤 관찰에서 빠졌다(`visibility`). 그 메뉴를 열 방법이 에이전트에게 없다. `mousedown` 으로 여는 드롭다운·`mouseenter` 로 그리는 메가 메뉴도 사람에게조차 안 열린다.

- **계약 변경**: 도구 10 → 11 — `prompts.rs` 의 도구 설명(지금 `click` 설명의 "hover and click events fire" 는 1b 전까지 사실이 아니다 — 1b 에서 사실이 됨), `worker::Request`(`worker.rs` 25–55)·세션 로그 기록·해석(`session_log.rs` 389·431)·재생(`replay` 는 `worker::execute` 그대로). 포인터 유지(ii)는 **클릭 뒤 관찰을 바꿀 수 있다**(클릭한 메뉴 항목의 `:hover` 하위 메뉴가 열린 채로 보임 — Chrome 과 같음). 기존 eval 은 사용자가 다시 돌린다(concept.md 873행 부근의 시나리오 6개 × 14회 기준).
- **관전 창에서 누구의 포인터인가**: 지금은 사람 프레임이 포인터를 덮는다(`window_mode.rs` 193·214). 1b 뒤엔 사람의 호버가 페이지 JS 를 돌려 `changed_by_person` 을 세운다. 규칙: **마지막으로 움직인 쪽이 이긴다** — 사람이 창 안에서 마우스를 움직이면 그때부터 사람 포인터, 에이전트가 행동(클릭·`hover`)으로 포인터를 옮기면 그때부터 에이전트 포인터(프레임마다 번갈아 바꾸면 leave/enter 가 폭주하고 `changed_by_person` 이 거짓으로 선다). 사람이 움직여서 생긴 변화는 지금처럼 "사람이 바꿈"으로 알린다.
- **사람 클릭이 `mouseup` 으로 옮겨 간다**(사용자 결정 항목 — 페이지 영역만, 크롬·오버레이는 누를 때 그대로): `WindowInput` 에는 이미 누름 가장자리와 누른 상태(`left_mouse_pressed`/`left_mouse_held`, `input.rs`)가 있고, 에이전트 `click_raw` 는 이동·누름·뗌을 세 프레임으로 보낸다(`browser.rs` 996–1020). 지금 엔진은 **누르는 프레임에** 클릭을 처리한다. Chrome 은 `click` 을 `mouseup` 뒤에 쏜다 — 1b 는 클릭 기본 행동을 **떼는 프레임**으로 옮긴다(누른 채 끌어 다른 요소에서 떼면 공통 조상에 `click`). 사람이 느끼는 차이는 거의 없지만 누르는 순간 반응하던 것이 떼는 순간으로 바뀐다. 권고: 옮긴다.
- 결정성: 포인터 위치는 행동이 정하는 상태라 결정적이다. 재생은 행동에서 포인터를 다시 만든다(따로 로그하지 않음). 벽시계 없음.

**결정(2026-11-29, 사용자 — "권고대로")**: **가** — 마우스·포인터 이벤트, 에이전트 포인터 유지(모든 프레임), MCP `hover` 도구(10 → 11). 관전 창 포인터는 **마지막으로 움직인 쪽이 이긴다**. **사람·에이전트 클릭을 떼는 프레임으로 옮긴다**(Chrome 의 `mouseup` 뒤 `click`).

### D6. `position: fixed` 를 뷰포트에 붙일까 (+ `sticky`)

지금 고정 상자는 페이지와 같이 스크롤된다. 그래서 스크롤 뒤 화면 위쪽 고정 머리띠가 대상을 덮는 일이 없고, 스크린샷에서 머리띠가 사라진다.

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | **뷰포트에 붙인다**: `fixed` 하위 트리는 페인트·히트·클립·reach·관찰의 뷰포트 범위에서 페이지 스크롤을 되돌려 놓는다(포함 블록 = 뷰포트 — 단 `transform`·`filter`·`contain` 조상이 있으면 그 조상이 포함 블록이라 붙지 않는다). `sticky` 는 가장 가까운 스크롤 상자(hidden 포함, 없으면 뷰포트) 안에서 삽입값 경계로 붙고, **자기 포함 블록 밖으로는 안 나간다**(흐름 공간은 정적 자리 그대로). 둘 다 쌓임 맥락을 만든다(Chrome) |
| 나 | `fixed` 만 |
| 다 | 뺀다 |

권고 이유: 사람이 보는 화면과 에이전트 클릭이 맞아야 한다. 에이전트는 대상을 화면 가운데로 굴린 뒤 누르므로, 머리띠가 덮는 경우는 큰 고정 덮개(쿠키 배너·모달 배경)뿐이고 그건 Chrome 에서도 막힌다.

- **위험**: ②′`intercepted` 가 늘 수 있다(새로 덮는 고정 덮개 — browser-too 면 정상). 단계 끝에 늘어난 것을 요소마다 판정한다. 4차 reach 의 `overlay_position`(뷰포트 30% 넘는 고정·sticky·absolute 덮개 = browser-too)이 이미 있다. `sticky` 를 포함 블록으로 자르지 않으면 거짓 덮개가 생기므로 자르기는 필수다.
- `@supports (position: sticky)` 가 참이 되면 페이지가 다른 CSS 갈래를 고른다 — 요소 diff 에서 그 몫을 따로 적는다.

**결정(2026-11-29, 사용자 — "권고대로")**: **가** — `fixed` 를 뷰포트에(변환·필터·`contain` 조상 예외, 조상 클립 탈출), `sticky` 는 스크롤 상자 안에서 포함 블록으로 자름.

### D7. `aria-hidden` (4차 N4 재검토)

| 선택지 | 내용 |
|---|---|
| 가 | 지금처럼 무시 |
| **나 (권고)** | **관찰에 남기되 표시**: 자신 또는 조상이 `aria-hidden="true"` 인 요소 줄에 trusted 표시 `(aria-hidden)` 을 단다(자손의 `aria-hidden="false"` 는 다시 드러내지 않는다 — ARIA). 클릭은 그대로 허용 |
| 다 | Chrome 처럼 관찰에서 뺀다(자손 포함) |

권고 이유: 4차 N4 의 걱정 그대로다 — 사이트가 열린 모달 뒤 본문 전체에 `aria-hidden` 을 다는데, 그 링크는 실제로 눌린다. 빼면(다) 모달을 닫기 전까지 배경을 잃고, 무시하면(가) 장식 아이콘·중복 링크가 섞인다. 표시는 에이전트가 판단할 근거를 준다. 관찰 형식이 바뀌므로 골든이 바뀐다.

- 이름 계산은 accname 대로: `aria-hidden` 자손의 글은 이름에서 빠지지만, `aria-labelledby` 가 **직접 가리킨** 숨은 요소의 글은 들어간다(4차 1a 의 `visibility` 규칙과 같음). 지금 그런지 0단계에서 확인.

**결정(2026-11-29, 사용자 — "권고대로")**: **나** — 관찰에 남기되 `(aria-hidden)` 표시, 클릭은 허용.

### D8. 사람 입력의 한글 조합(IME)

에이전트 지표가 아니라 사람 쪽이다. 그런데 넘겨받기(G4 — 사람이 로그인·검색어를 직접 침)에서 한국어를 못 치면 넘겨받기가 쓸모없다.

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | **Chrome 처럼 넣는다**(1단계 1e): `set_ime_allowed(true)`. 조합 중(`Preedit` 이 비어 있지 않음)에는 `KeyEvent.text` 를 버리고, 조합 글자를 **값에 넣은 채**(밑줄로 그림, `set_ime_cursor_area` 로 후보 창 위치) 페이지 이벤트를 Chrome 순서로: 키마다 `keydown`(`key="Process"`·`keyCode` 229·`isComposing` true) → 처음이면 `compositionstart` → `compositionupdate` → `beforeinput`/`input`(`isComposing` true) → 확정(`Commit`) 때 마지막 `input` 뒤 `compositionend`. **IME 가 먹은 Enter 만 암묵 제출(1a)을 하지 않는다** — 한국어 IME 는 확정 뒤 Enter 를 따로 넘겨 주므로 Chrome 처럼 한 번에 제출된다(naver 검색이 Enter 한 번). winit 은 조합 중 `KeyboardInput` 을 보내지 않으므로 `keydown` 229 는 `Ime` 이벤트마다 **만들어 쏜다**. **비밀번호 칸에 포커스가 있으면 IME 를 끈다**(`set_ime_allowed(false)` — Chrome 과 같음. 켜 두면 OS 후보 창에 평문이 보이고, macOS 는 비밀번호 용도 IME 를 지원하지 않는다). 주소창·허용 사이트 대화상자(`edit_line`)도 같은 상태 기계(이벤트 없이) |
| 나 | 확정 글자만(`Commit`) 넣고 조합 중 표시·composition 이벤트 없음 |
| 다 | 조합 중 글자는 그리기만 하고 값에는 확정 때만(이벤트는 composition 만) |

권고 이유: 나만으로도 "안녕하세요"가 들어가지만, 조합 중 글자가 안 보이면 사람이 칠 수 없다(무엇을 치는지 모름). 한국어 검색창의 자동 완성은 조합 중 `input` 으로 갱신된다 — 다(값은 확정 때만)는 자동 완성이 한 글자씩 늦는다. IME 는 사람 입력이라 에이전트 결정성과 무관하고, 같은 이벤트열이면 결과가 같다.

- 에이전트 `type` 은 그대로(완성형 문자열을 한 번에 — 조합 이벤트 없음). NFD 정규화는 하지 않는다(에이전트가 준 글을 바꾸지 않음).
- GUI 확인은 사용자가 창에서 한다(메인 스레드라 테스트로 못 돌림 — AGENTS.md winit 절). 단위 테스트는 `WindowInput` 수준(조합 상태 기계).

**결정(2026-11-29, 사용자 — "권고대로")**: **가** — Chrome 처럼(조합 글자를 값에, composition·`keydown` 229 이벤트, IME 가 먹은 Enter 만 제출 안 함). **비밀번호 칸에서는 IME 를 끈다**.

### D9. 목표 수준

4차 N2 의 틀을 잇는다: ①②s⑤ 의 기준 라벨은 0단계 끝 `r5-base`(0단계 probe 커밋으로 `8efaca8` 엔진을 돌린 것), ③④ 와 **②′ 구성 요소**의 판정 기준은 보충 뒤 옛 엔진 `r5-base-sup`(4차의 `r4-base-sup` 와 같은 역할 — 3e; ②′ 목표 창은 `r5-base` 에서 열고 숫자는 `r5-base-sup` 로 다시 적는다). 판정은 `r5-final`. 못 맞추면 조정 없이 "못 맞춤". 합계는 4차 N1-나 그대로 **crates.io 를 ①②③④ 의 합계에서 뺀다**(견고성에만 넣음).

| 지표 | 정의 | `r4-final` | 권고 목표 |
|---|---|---|---|
| 견고성 | panic/timeout/nav-fail · `[mb-budget]` · 퍼저 3만 | 0/0/0 · 0 · 0 | 그대로 0 |
| ① 기대 컨트롤 누락 | 분모 20(crates.io 제외 — D1) | 8/20(D11 정의로 **7/20**) | **≤3** |
| ②′ `obs_unreachable` ours(새 정의) | 4차 정의 + `scrollable` 범주(아래). **옛 열은 동결**해 나란히 | 0.0734 (257) — 옛 정의 | 구성 요소별 — **`r5-base` 직후 목표 창**(4차 N2 와 같은 방식). 권고 출발점: hidden 0 유지 · intercepted ≤ `r5-base-sup`(늘지 않음 — D6 의 새 덮개는 browser-too 로 판정) · offscreen_x ≤ `r5-base-sup` · `clipped`(새 정의) 참고만 |
| ②s **스크롤 도달(새)** | `scrollable` 요소 중 **실제 클릭 경로**(1c 의 굴리기 계획 + 히트 판정)로 닿는 비율 — `scrollable_reached / scrollable`. 열 `scrollable_reached` 는 **1c 의 probe 커밋과 함께** 생긴다(옛 엔진엔 굴리기 계획이 없음) — `r5-base` 값은 정의상 0, 목표 창은 분모(`scrollable` 수)만 확인 | 옛 엔진 0(정의상) | **≥95%**(목표 창에서 확인) |
| ③ 스크립트 완주 | 열을 넷으로(아래). **클래식 비율**은 `nomodule` 을 양쪽 라벨에서 빼고 계산 | 89.7% | 클래식 비율 **떨어지지 않음** · 모듈·동적 완주 **절대 수 상승** |
| ④ missing-api | 4차 정의 + 목록에 5차 API 추가(아래). D10 이 뺀 API(IndexedDB·`attachShadow`)는 **따로 적고 목표 계산에서 뺀다** | 1 · 1 | 첫 에러 **≤1** · 어느 줄이든 **≤3**(새 목록, 절대값) |
| ⑤ 행동 시험(새) | 골든 `compat5` 의 12 항목(0단계 G)마다 **끝 상태 단언**의 글을 0단계에 이 문서에 동결하고 테스트 코드는 `#[ignore]` 로 넣는다(4·5번만 코드는 1b 에서), 그 항목의 단계가 끝날 때 `#[ignore]` 만 뗀다 | — | **12/12 통과** |
| 참고: 합산 버린 선언 ours | 4차 보조 지표 | 516 | 판정 안 함(D10) |

- **②′ 의 `scrollable` 범주**(0단계 P2): 요소의 모든 스크롤 상자 조상(hidden 포함 — D4)을 안쪽부터 바깥으로, 그리고 뷰포트를 굴려(CSSOM View `scrollIntoView` 걸음) in-view centre 가 **남은 클립 사슬을 지나 비어 있지 않으면** `scrollable`(닿을 수 있음), 아니면 `clipped`. P2 는 기하만 보고(굴린다고 치고 판정), 1c 의 클릭이 **같은 함수**로 굴릴 자리를 정한다. 그래서 정의 변경 몫(②′ 의 `clipped` 감소)과 엔진 몫(②s)이 갈린다 — ②′ 는 `r5-base` 에서 이미 줄어 있고, 1c 가 움직이는 숫자는 ②s 다.
- **캐시 바뀜과 비교**: `r5-final` 은 보충 뒤 캐시로 잰다. 새 하위 리소스만으로도 `intercepted` 가 늘 수 있으므로, ②′ 구성 요소는 `r5-base` 와 **`r5-base-sup`(보충 뒤 옛 엔진)** 둘 다와 비교해 적고, 판정은 `r5-base-sup` 대비로 한다(③④ 와 같음).
- **옛 열 동결**: `obs_u_clipped`·`obs_unreachable_ours`(4차 정의)와 ④ 의 옛 목록 열은 그대로 두고, 새 열 `obs_u_clipped5`·`obs_u_scrollable`·`scrollable_reached`·`js_api_*5` 를 **맨 뒤에** 붙인다(4차의 `decl_drop_total` 옆 `_ours` 와 같은 방식). 진행 표의 ② 는 ②′ 로 적어 `r4-final` 0.0734 → `r5-base` 의 감소가 진전으로 읽히지 않게 한다.
- **②′ 라벨 대체 규칙(5b — 2단계 끼워 넣은 측정 1/2, 사용자 결정 2026-12-05 "분류 고치기 (권고)")**: 클릭 경로가 **라벨 대체**(4차 1c′ — `AgentBrowser::click` 의 `label_candidates`/`label_press_point`)로 닿는 체크박스·라디오는 **닿음**으로 센다. 4차 `reach` 원칙(측정과 클릭이 같은 함수): 라벨 목록은 클릭과 같은 `observation::labels_of_checkable`, 라벨이 닿는지는 클릭이 라벨을 누를 때와 같은 판정(`ReachContext::classify` = 히트 테스트 + `hit_reaches`; 라벨이 `scrollable` 이면 ②s 의 `scrollable_reaches`). 클릭이 대체하지 않는 `inert` 컨트롤에는 적용하지 않는다. 클릭은 거절 이유(숨김·클립·가로 밖·가로챔)를 가리지 않고 대체하므로 규칙도 ②′ 의 ours 구성 요소 넷 모두에 적용한다. **옛 열은 동결**하고 새 열을 맨 뒤에 붙인다: `obs_u_hidden5b`·`obs_u_clipped5b`·`obs_u_offscreen_x5b`(ours)·`obs_u_intercepted5b`(ours) = 각 구성 요소에서 라벨로 닿는 것을 뺀 수, `obs_unreachable5b` = 그 넷의 합(새 ②′ 분자), `obs_u_label_reached` = 뺀 수의 합(진단). **목표(intercepted ≤ 73 등 0단계 목표 창)는 그대로이고, 이제 5b 열로 판정한다** — 기준 라벨(`r5-base`)도 5b 열로 다시 잴 계획이었으나 0단계 엔진(`b1a1815`) 빌드가 이 환경에서 실패해 **유도로 대신했다(정확 — 부모 세션 확인)**: `r5-base` 의 ②′ ours 요소에는 체크박스·라디오가 **하나도 없어**(intercepted 73 = 링크 64 · clickable 8 · 버튼 1, clipped 58·offscreen_x 1 = 링크) 규칙이 적용될 요소가 없다 → **`r5-base` 5b = 0/58/1/73 (132), 옛 열과 같음**("끼워 넣은 측정 1/2" 메모).
- **③ 의 열**(넷 — P1): `js_classic_done/total`(**파서가 넣은** 클래식만 — 옛 `js_scripts_*` 와 같은 값, 옛 열 그대로. 동적 클래식은 여기 안 셈 — 3b 의 실행 기록이 비율을 흐리지 않게)·`js_nomodule_done/total` · `js_module_done/total` · `js_dynamic_done/total`. 셈은 **3b 의 준비 훅과 같은 자리**에서, JS 형식(`type` 이 클래식 MIME·`module`)인 스크립트만(JSON-LD·템플릿 제외). 옛 엔진은 모듈 0/n(문서의 모듈 스크립트 수), 동적 0/n(연결된 동적 스크립트 수). 동적 n 은 앞선 스크립트가 얼마나 가느냐에 따라 변하므로(ResourceLoader 는 옛 엔진에서 1개, 나중엔 수십 개) **비율이 아니라 완주 절대 수**로 판정한다. `import()` 그래프(crates.io)는 모듈 열에 든다.
- **④ 의 목록**: `scripts/compat-js-apis.tsv` 에 `ReadableStream`·`getContext`·`platform`·`performance.mark`·`CSS`·`Audio`·`compareDocumentPosition`·`dataset`·URL 분해 속성·`console.debug`·`IDBIndex`/`indexedDB`·`attachShadow` 를 넣는다(0단계 — 문서를 먼저 고치고 4차 라벨까지 재분류, 4차 규칙). **분류기가 이름만으로는 못 잡는다**: 지금 분류(`examples/compat_support/classify.rs` 7–11)는 `not a function`·`is not defined` 만 missing-api 로 보고 `… of undefined/null` 은 page-bug 다 — 그런데 `navigator.platform`·URL 분해 속성·`f.arguments`·`getContext`→`null` 은 모두 quickjs-ng 의 `cannot read property 'X' of undefined` 로 죽고, 그 메시지는 **빠진 이름이 아니라 그다음 이름**(`'replace'`)을 말한다. 그리고 에러 줄의 `near` 는 `not a function`·`not a constructor` 일 때만 붙는다(`error_location::wants_near` 194) — 4차 라벨의 `console.txt` 에는 이 줄들의 `near` 가 없다. 그래서: (i) **0단계 probe 커밋에서 `wants_near` 를 `cannot read property` 에도 넓히고**, P4 가 분류 종류를 하나 더한다 — **속성 읽기 실패**: `near` 가 `a.이름.b` 꼴이고 `이름` 이 목록의 **속성** 행(`kind=prop`)에 있으면 missing-api. (ii) `near` 가 없는 옛 라벨(4차 라벨·`r5-p0`)의 이 줄들은 **사람이 판정**해 양파 기록의 "판정 근거" 열에 적는다(재분류의 자동 부분은 이름 행만). 엔진 변경(`wants_near`)이라 `r5-p0` 옛 열 비교에서 콘솔 줄 차이는 이것 몫으로 따로 적는다. 4차 ④ 판정 규칙도 그대로 잇는다: **우리 심이 돌려준 값 위에서 던진 page-bug 모양 에러**(예: `getContext('2d')` → `null` → `… of null`)는 missing-api 로 센다. 3단계 모듈 앱이 부르는 목록 밖 API 는 자동으로 page-bug 가 되어 숨으므로, 3단계 끝에 콘솔 새 줄을 사람이 훑어 목록에 넣을지 정한다(넣으면 다시 문서 먼저).
- **⑤ 의 동결과 컴파일**: `#[ignore]` 테스트도 컴파일은 돼야 한다 — 아직 없는 API(`hover` 도구 등)를 부르는 항목(4·5)은 단언 **글을 이 문서에 동결**(0단계 G)하고 테스트는 그 API 가 생기는 하위 부분(1b)에서 넣는다. `#[ignore]` 테스트는 테스트 수(기준선 1365)에 안 센다(퍼저 긴 실행과 같음 — AGENTS.md 에 적음). 단언을 고치려면 이 문서를 먼저 고친다(4차는 `compat4` 대응 테스트의 단언을 단계마다 다시 써서 숫자 맞추기 여지가 있었다). ⑤ 는 엔진이 손으로 쓴 시나리오를 하는지 보는 것이고, 코퍼스에서의 행동 숫자는 ②s 다.

권고 이유: ① ≤3 은 4차가 못 맞춘 목표다. 진단표대로면 2단계만으로 8 → 3 이고, 3단계가 google·enwiki·naver 를 겨냥한다. 겹이 더 있을 수 있어 ≤3 을 넘게 잡지 않는다.

**결정(2026-11-29, 사용자 — "권고대로")**: 위 표의 권고 목표 — 견고성 0 · ① ≤3 · ②′ 구성 요소는 `r5-base` 직후 목표 창(권고 출발점) · ②s ≥95%(목표 창에서 분모 확인) · ③ 클래식 비율 떨어지지 않음 + 모듈·동적 완주 수 상승 · ④ ≤1·≤3(D10 이 뺀 API 제외) · ⑤ 12/12. 못 맞추면 조정 없이 "못 맞춤".

### D10. 5차에서 일부러 뺄 것과 근사

| 항목 | 권고 | 이유 |
|---|---|---|
| CSS 파싱만 남은 것(`filter` 56·`backdrop-filter` 25·`transform` 41·`mask*` 39·`clip-path` 18·`quotes` 35 …) | **뺀다** — 보조 지표 판정 안 함 | 에이전트가 보는 것을 거의 안 바꾼다. 4차 보조 목표는 이미 맞춤 |
| `outline` 그리기(포커스 링) | **넣는다**(4단계 4d, 작음) | 키보드 활성화(D3)와 짝 — 사람이 포커스를 본다 |
| `transform-origin` 적용 | **뺀다** → 6차 | 페인트·히트·클립을 같이 바꾸는 일, 코퍼스 영향 측정 안 됨 |
| `함수.arguments`(korea-kr) | **근사 심을 넣는다**: sloppy 함수의 `f.arguments` 가 `undefined` 대신 **빈 배열 같은 객체**(`length` 0)를 준다. 실제 인자는 못 준다(엔진 패치 필요) — 근사로 표시 | 페이지가 `arguments.length` 로 분기만 하는 흔한 모양이면 넘어간다. quickjs-ng 패치(포크)는 하지 않는다 |
| `ReadableStream`(velog) | **최소 표면을 넣는다**(2단계, 겹 상한): 생성자 `start`/`pull`/`cancel`, `controller.enqueue/close/error`, `getReader().read()/releaseLock()`, `locked`, `Response.body`(본문 전체를 한 덩어리로). `pipeThrough`·`TextDecoderStream`·BYOB 는 겹이 나오면 | 4차는 "스트림 표면 전체라 너무 큼"으로 뺐다. RSC 는 인라인 `__next_f` 를 생성자로 감싸 읽는 모양이라 최소 표면으로 시작해 겹으로 본다 |
| IndexedDB(`IDBIndex` — yna·korea-kr, ① 아님) | **뺀다** | 저장소 모델 설계가 필요. firebase messaging 만 막힘 |
| Shadow DOM(`attachShadow` — docsrs ④) | **뺀다** → 6차 | 관찰·스타일·이벤트 경로를 다 바꾼다 |
| `:has()`·CSS 중첩·`@import`·`@container`·`:is` 메모·`<body>` taffy 고유 | **뺀다**(4차 D7 그대로) | 같은 이유 |
| 가로 스크롤·`scroll-snap` | **뺀다** | D4 |
| HTTP 쿠키(4차 D8 c)·둘째 쪽 녹화(4차 D2 다) | **뺀다** | 자격증명·녹화 설계가 따로 필요 |
| 캔버스 그리기 | **뺀다** — `getContext` 는 `null` | 명세는 지원 안 하는 문맥에 `null` 을 허락하지만, **실제 브라우저에서 `"2d"` 는 늘 지원된다** — Chrome 에서 `null` 은 안 나온다. 그래서 `null` 을 확인하지 않는 코드는 "not a function" 대신 "… of null" 로 죽는다(④ 에서 missing-api 로 셈 — D9). daum 의 지문 코드는 `null` 이면 넘어가게 짜여 있다. 그리지 않는 2D 문맥 스텁은 지문 코드가 결과를 읽어 다른 길로 갈 수 있어 넣지 않는다(겹이 그것을 요구하면 다시 봄). **사용자 결정 2026-12-05: 넣기** — daum 2겹(lottie-player 가 `null` 문맥에 `fillStyle`)이 요구해서, `getContext('2d')` 는 상태만 있고 그리지 않는 문맥(다른 id 는 `null` 그대로, 표 안 API 라 표 밖 수에 안 셈 — [2단계 메모](#2단계-메모)) |

**결정(2026-11-29, 사용자 — "권고대로")**: 위 표 그대로 — "뺀다" 행은 6차 이후, `outline` 그리기·`함수.arguments` 근사·최소 `ReadableStream` 은 넣고, `getContext` 는 `null`.


### D11. korea-kr 기대 컨트롤 바꾸기 (측정 정의 변경)

*2단계 끝 뒤에 더함 — 4차 D6(d2 철자)와 같은 방식: 이 문서의 표를 먼저 고친 뒤 `scripts/compat-sites.tsv`.*

korea-kr 의 기대 컨트롤 `textbox:검색` 은 검색 레이어 `#sch_layer` 안의 `#hsch_topSearchKeyword`(라벨 "검색어를 입력하세요")다. 캐시한 `/jsV5/web.ui.js` 225–230행은 `#header .util .sch-open`·`.sch-open-dtl` 를 **누를 때만** 레이어를 `fadeIn` 한다 — Chrome 첫 화면에도 이 입력칸은 보이지 않는다(2단계 정적 확인). 첫 화면에서 닿아야 할 것은 **레이어를 여는 단추**다.

- **어느 단추인가**(캐시한 HTML·CSS 정적 확인): 헤더에 단추가 둘 — `<button class="sch-open-dtl"><span class="sr-only">상세검색</span></button>` 과 `<button class="sch-open"><span class="sr-only">검색</span></button>`. `web.layout.css` 는 `header .util .sch-open {… display: none;}` 이고 **`header.fixed`(스크롤한 뒤)에서만** `.sch-open` 을 보이고 `.sch-open-dtl` 을 숨긴다. 그러니 첫 화면(스크롤 0)에서 Chrome 이 보여 주는 여는 단추는 `.sch-open-dtl` — 역할 `button`, 이름 **"상세검색"**(`sr-only` 글 — 아이콘 `icon_top_sch.svg`). 이 단추도 레이어를 연다(같은 `fadeIn` + 상세 검색 칸 펼침).
- **우리 관찰**: `r4-final`·`r5-base`·`r5-js-8` 모두 `button "상세검색"` 이 있고(뷰포트 안, `(661,133)`) `unreachable.txt` 에 없다. `.sch-open`(`검색`)은 관찰에 없다(Chrome 첫 화면과 같음).
- **새 기대 컨트롤**: `button:상세검색;link:정책`(둘째 항목 그대로). 이름 부분 일치라 `button:검색` 은 "상세검색" 에도 맞지만, 뜻을 분명히 하려고 보이는 이름 전체를 쓴다.

**결정(2026-12-05, 사용자 — 부모 세션 경유, "여는 버튼으로 바꾸기 (권고)")**: korea-kr 기대 컨트롤을 `button:상세검색` 으로. ① 다시 판정 — 저장된 관찰의 후처리(아래 "2단계 끝 · D11 다시 판정"), 엔진 다시 돌리지 않음.

---

## 범위와 순서

| 단계 | 내용 | 왜 이 순서 | 노력 |
|---|---|---|---|
| **0** | 측정 정비: probe 새 열(③ 분모 나누기·② 스크롤 상자 범주·첫 막힘 열), ④ 목록 갱신과 재분류, 골든 `compat5`·eval, 기준선 `r5-base` | 지표 정의를 먼저 바꾸고 옛 엔진으로 "전"을 잰다(3·4차 교훈) | M (3일 — P2 의 `scroll_extent` 저장 포함) |
| **1** | 행동 계약: 1a 활성화(D3) · 1b 마우스 이벤트·포인터 유지·`hover`(D5) · 1c 요소 스크롤(D4) · 1d `aria-hidden` 표시(D7) · 1e IME(D8) · 1f 새로고침 버튼을 시안대로(사용자 요청 — 지표 무관) | 관찰·행동 계약을 바꾸는 단계라 **맨 앞**(4차 1단계와 같은 이유 — 이후 요소 diff 를 원인별로 가르기 위해). 2·3단계가 살릴 JS 메뉴가 호버·`mousedown` 으로 열리는지도 이것이 있어야 보인다 | L (7일) |
| **2** | 작은 JS(진단표 몫): `getContext` → `null`·`console.debug`·`navigator.platform`·`<a>`/`<area>` URL 분해·`dataset`·`compareDocumentPosition`·`performance.mark/measure`·`CSS.supports/escape`·`함수.arguments` 근사·최소 `ReadableStream` — 3겹 상한 | ① 다섯 곳의 첫 막힘. 클래식 스크립트 안의 일이라 불러오기 모델(3)과 독립이고, 3단계가 새로 돌릴 코드가 같은 API 를 쓴다 | M (3일, 개수로 묶음) |
| **3** | 불러오기 모델: 3a `defer`/`async` 순서 · 3b 동적 `<script>`(+ `load`/`error`·`currentScript`) · 3c 동적 `<link>`(받기·`load`·`.sheet` 최소·`media` 반사·다시 평가) · 3d ES 모듈(D2) · 끝에 보충(D1) | DOM·네트워크 모델을 크게 바꾼다. 2단계의 API 가 먼저 있어야 새로 도는 코드가 첫 줄에서 안 죽는다 | L (6.5일) |
| **4** | 레이아웃·그리기: 4a 생성 콘텐츠 상자(enwiki 83·d2 1) · 4b `fixed`/`sticky`(D6) · 4c 4차 S6 의 셋(`-webkit-line-clamp`·두 삽입값 absolute 높이·세로 `flex-wrap`) · 4d `outline` 그리기 | 기하를 바꾼다. 3단계 뒤라야 스크립트가 만든 DOM 위에서 잰다 | L (6일) |

**실행 순서 = 번호 순서**: 0 → 1 → 2 → 3 → 4. 2와 3은 순서가 바뀌면 3단계에서 새로 도는 코드가 2단계 API 부재로 죽어 효과가 가려진다. 4는 기하라 마지막.

**노력의 뜻**: 4차와 같다 — 일수는 상대 크기(합계 약 25.5일 상당)이고, 끝은 **개수 규칙**이 정한다(2단계 3겹, 3d 는 D2 범위, 단계당 끼워 넣기 2개).

**범위 밖(6차 이후)**: [D10](#d10-5차에서-일부러-뺄-것과-근사)의 "뺀다" 행 전부 + 4차 5차 후보 중 이 문서가 안 집은 것(`subgrid`·여러 배경 층 그리기·방사형 모양 키워드·`background-repeat`/`-clip` 목록·`object-position`·`perspective-origin`·3d 표 min-content 바닥·3e shrink-to-fit `%`·규칙 색인 속성 버킷·요소 캐스케이드 Bloom 필터) + 렌더러 선 그리기 명령 `StrokePath`(1f 의 대안 — 크롬 아이콘을 시안 SVG 그대로).

**공통 규칙** (4차 [공통 규칙](compat-round4.md#범위와-순서)을 그대로 잇고, 달라지는 것만):
- **측정 프로토콜**: 4차와 같다. 단계마다 probe 커밋 → 옛 엔진으로 "전", 엔진 커밋 → "후". 각 단계의 "전"은 앞 단계의 "후" 라벨이다 — **4단계의 "전"은 보충 뒤 `r5-load-sup`**. 캐시는 D1 대로 **한 번만** 바뀐다(3단계 끝 보충). 라벨은 `r5-*`([부록 D](#부록-d--라벨)).
- **에이전트 영향 기준**(4차 그대로): 기대 컨트롤 전부 발견 · 두 라벨에 모두 있는 요소 중 새로 닿지 않게 된 것 0 · 요소 diff 마다 정상/버그 판정. 1d(`aria-hidden` 표시)는 관찰 줄의 꼴만 바꾸므로 요소 키(역할 + 이름 + `id` 상대 경로)는 그대로여야 한다.
- **계약 변경은 사용자 확인 뒤**: 1단계의 도구 추가(`hover`)·`scroll` 매개변수·`press` 키·관찰 표시는 D3·D4·D5·D7 이 정한 그대로만. 그 밖의 계약 변경은 문서를 먼저 고치고 묻는다.
- **결정성**: 새 이벤트(마우스·포인터·`scroll`·`toggle`·composition·`load`/`error`)는 엔진 시계와 작업 순서만 쓴다. 동적 스크립트·모듈 받기는 막는 호출이라 순서가 문서 순서와 삽입 순서로 정해진다.
- **보안**:
  - 모듈·동적 스크립트·동적 `<link>` 는 **하위 리소스**다 — 이동 게이트(`policy::check`)를 지나지 않지만(4차와 같은 분류), `http(s)` 만 받는다(`data:`·`blob:`·`javascript:` 모듈 지정자는 거절 — `blob:` 은 6차).
  - import map 은 지정자를 바꿀 뿐 출처 규칙을 바꾸지 않는다.
  - 에이전트 `hover` 는 합성 `WindowInput` 으로만(전용 DOM API 금지 — AGENTS.md).
  - IME 의 조합 글자는 비밀번호 칸에서도 화면에 보이지 않게 마스킹(관전 창 규칙 — 비밀번호 값은 어디에도 남기지 않는다).
- **견고성**(Robustness 규칙 2·3): 동적 스크립트가 스크립트를 끝없이 넣는 고리를 막는다 — 문서당 동적 스크립트 실행 **상한**(권고 2,000)·동적 `<link>` 받기 상한(권고 500)·모듈 그래프 상한(모듈 1,000·import 깊이 64)·`performance` 항목 상한(10,000 — 넘으면 오래된 것부터 버림). 넘으면 건너뛰고 콘솔에 한 줄. 스크롤 이벤트는 프레임당 상자마다 한 번. 스크롤 오프셋·좌표는 유한값만.

---

## 0단계 — 측정 정비

### 목표

5차의 지표(③ 열·②′ 스크롤 상자 범주·④ 새 목록·⑤ 행동 시험)를 잴 열과 골든을 먼저 만들고, 0단계 probe 커밋으로 `8efaca8` 엔진을 돌려 `r5-base` 를 잰다.

### 세부 항목

- **P1 — ③ 열 나누기**: probe 열 `js_classic_done/total`(지금 `js_scripts_*` 와 같은 값 — 옛 열은 그대로 둠)·`js_module_done/total`·`js_dynamic_done/total`·`js_nomodule_done/total`(③ 의 클래식 비율에서 양쪽 라벨 모두 빼려면 필요). 동적 수는 **3b 가 쓸 늘 켜진 JS 삽입 감싸기를 지금 만들어**(세기만 — 준비는 3b 가 같은 감싸기에 더함) 모든 JS 삽입 메서드(`appendChild`·`insertBefore` — GA 스니펫·`append`·`prepend`·`before`·`after`·`replaceWith`·`replaceChild`)에서, 연결될 때, JS 형식만 센다. `innerHTML`/`insertAdjacentHTML` 은 이 감싸기를 안 지나므로 저절로 빠진다(Rust `Document::append_child` 수준에서 세면 `innerHTML` 도 그 길을 지나서 — `element.rs` 216 — 가를 수 없다). probe 전용 카운터는 `js::script_survey_stats` 옆.
- **P2 — ②′ 스크롤 상자 범주**: D9 의 `scrollable` 판정(스크롤 상자 조상 사슬을 안쪽부터 굴린다고 치고 in-view centre 가 남은 클립을 지나는가)으로 `Clipped` 를 둘로 가른다. **판정의 재료는 mb-engine 에 둔다** — 상자마다 스크롤 가능한 넘침 사각형(`scroll_extent`)을 `DocumentView` 에 저장하고(지금은 `document_height` 말고 아무도 계산하지 않음), 굴리기 계획(`scroll_plan` — 어느 상자를 얼마나)은 `mb-engine` `view` 의 순수 함수. 1c 의 엔진(스크롤 범위 자르기·`scrollHeight`·에이전트 굴리기)과 `mb_agent::reach`(얇은 감싸기)가 같은 함수를 쓴다(crate 는 위에서 아래로만 의존 — reach 는 mb-agent). 스크롤 범위 = 상자의 스크롤 가능한 넘침 사각형(CSSOM View — 음수 쪽 넘침은 0 에서 자름). `reach::clip_hint` 가 이미 스크롤 상자를 알아본다(166행). 클릭 거절은 1c 전까지 그대로(probe 만 바뀜). `unreachable.txt` 에 범주를 같이 쓰고, 열은 D9 대로 **새 열**(`obs_u_clipped5`·`obs_u_scrollable` — 옛 `obs_u_clipped` 동결).
- **P3 — 첫 막힘 열**: `js_first_blocker`(첫 `Uncaught` 의 P4 분류 + API 이름). 4차 진단표를 숫자 열로.
- **P4 — ④ 목록 갱신**: D9 의 API 를 `scripts/compat-js-apis.tsv` 에 넣고, `compat-corpus.sh classify` 로 4차 라벨까지 재분류(엔진 재실행 없음). `js-classify.tsv` 가 `ReadableStream is not defined` 를 page-bug 로 잘못 잡던 것을 같이 고친다 — 고치기 전후 값을 문서에 나란히. 새 목록 열은 `js_api_*5`(옛 열 동결).
- **P5 — 닫힌 `<details>`**: 닫힌 `<details>` 안(첫 `<summary>` 밖)의 관찰 요소 수를 사이트마다 — 1a 뒤 사라질 요소의 예측(4차 0단계가 `hidden` 을 미리 센 것과 같음).
- **P6 — 이름 계산 확인**(D7·1d 가 미룬 것): `aria-hidden` 자손의 글이 이름에서 빠지는지, `aria-labelledby` 가 직접 가리킨 숨은 요소의 글은 들어가는지 — 지금 동작을 단위 테스트로 고정(틀리면 1d 에서 고침).
- **G — 골든 `compat5`**: `mb-agent/tests/fixtures/compat5.html`(스크립트를 돌린 관찰, compat4 와 같은 방식). 항목마다 맞아지는 단계를 파일 맨 위 "Chrome 이라면" 목록에 적는다:
  1. 링크에 포커스 → Enter 로 이동(1a)
  2. 체크박스에 포커스 → Space 로 토글, `value` 그대로(1a)
  3. `<details>` 닫힘 → 내용이 관찰에 없음, `<summary>` 클릭 → 보임(1a)
  4. `mouseenter` 로 여는 메뉴 → `hover` 뒤 링크가 관찰에 나옴(1b)
  5. `:hover` 로 여는 CSS 메뉴 → `hover` 뒤 보임(1b)
  6. `overflow:auto` 상자 아래쪽 링크 → 클릭이 상자를 굴려서 닿음(1c)
  7. `aria-hidden` 본문 + 열린 대화상자 → 표시(1d)
  8. 동적 `<script src>` 가 버튼을 만듦(3b)
  9. `<link>` `onload` 가 `media` 를 켬 → 숨은 링크가 보임(3c)
  10. 모듈 스크립트가 링크를 만듦 + `nomodule` 폴백은 안 돎(3d)
  11. 생성 콘텐츠만 있는 링크 → 관찰에 나옴(4a)
  12. 고정 머리띠 + 스크롤 → 스크린샷에 머리띠(4b, 골든 밖 — 테스트로)

  외부 리소스가 필요한 항목(8 스크립트·9 스타일시트·10 모듈)은 mb-agent 테스트 서버 라우트로(손으로 쓴 작은 JS·CSS). LLM 없는 대응 테스트는 항목마다 둘: **지금 상태 단언**(오늘의 틀린 동작 — 단계가 끝나면 지움)과 **끝 상태 단언**(Chrome 동작 — `#[ignore]` 로 동결, 단계 끝에 떼기만 함 — ⑤). eval 시나리오 `eval/scenarios/compat5-hover-menu.json`(호버 → 하위 메뉴 링크 → 이동) — 실행은 사용자 터미널.
- **B — 기준선**: `r5-p0`(probe 만 바뀐 옛 엔진, **P4 전에** 잼 — `r4-final` 과 옛 열이 같아야 함, 시간 열 제외) → P4 재분류 → `r5-base`. ②′·②s 목표 창은 `r5-base` 직후 사용자 확인(D9).

### 테스트 (0단계)

- `reach` 단위: 스크롤 상자 안·범위 안(`scrollable`) / `overflow:hidden` 상자 안·범위 안(`scrollable` — D4) / `overflow:clip` 안(`clipped`) / 스크롤 상자인데 범위를 넘는 자리(음수 여백 — `clipped`) / 바깥 클립이 스크롤 상자 자체를 가림(`clipped`) / 두 겹 스크롤 상자(`scrollable`).
- probe 카운터: 동적 `<script>` 삽입 수(`appendChild`·`insertBefore`·`append`·`before` 각각, `innerHTML` 은 0)·모듈 수·JSON-LD 제외(`mb-runtime` 단위).
- 분류: `ReadableStream is not defined` → missing-api, `cannot read property 'replace' of undefined` + `near "navigator.platform.replace"` → missing-api(속성 읽기 종류 — quickjs-ng 문구)·`near_is_added_for_cannot_read_property`(error_location), 목록 밖 이름은 page-bug 그대로(`tests/compat_classify.rs`).
- P6: `aria_hidden_text_is_left_out_of_names`·`labelledby_points_at_hidden_text_still_names`(지금 동작 고정).
- P2: `scroll_extent_is_stored_per_scroll_container`·`scroll_plan_is_shared_by_view_and_reach`.
- 골든 `compat5` + 대응 테스트(지금 상태 단언 통과 · 끝 상태 단언 `#[ignore]`).

### 측정·완료 기준 (0단계)

| 기준 | 판정 |
|---|---|
| `r5-p0` 옛 열 = `r4-final` | 시간 열 빼고 동일 · `diff r4-final r5-p0` 비어 있음(새 열은 맨 뒤라 비교 밖) |
| 새 열이 25곳에 찍힘(blocked·skip 은 빈 값) | `js_*` 넷·`obs_u_clipped5`·`obs_u_scrollable`·`js_first_blocker`·`js_api_*5`·닫힌 `details` 수(`scrollable_reached` 는 1c 에서) |
| 목표 창 | ②′·②s — `r5-base` 직후 사용자 확인 → **확정(2026-11-29)** |

### 위험 (0단계)

- P1 의 늘 켜진 삽입 감싸기와 `wants_near` 넓히기는 probe 커밋에 든 **엔진 쪽 변경**이다 — `r5-p0` 의 "옛 열 = `r4-final`" 이 깨질 수 있다. 감싸기는 세기만 하므로 동작은 같아야 하고, 콘솔 줄은 `near` 몫만 달라야 한다 — 다른 차이가 나면 멈추고 본다.
- P2 의 `scrollable` 판정이 틀리면 ②′·②s 의 기준이 흔들린다. 0단계 노력은 P2 의 `scroll_extent` 저장 때문에 4차 0단계보다 무겁다 — 1c 의 엔진이 같은 함수를 쓰게 한다(probe 와 클릭이 같은 판정 — 4차 `reach` 원칙). 그래도 굴린 뒤 덮개가 가로채는 경우는 P2 가 모른다 — ②s(실제 클릭 경로)가 잡는다.

### 노력 (0단계)

M (3일).

### 0단계 메모 (2026-11-29 — 완료, ②′·②s 목표 창 확정)

엔진은 `8efaca8` 그대로에 0단계 probe 변경만 얹었다(커밋 전 — 부모 세션이 검증 후 커밋). 테스트 1365 → **1397**(+32 — 엔진 1·에이전트 reach 7·런타임 6(`main_tests` 4·`error_location` 2)·분류 3·`actions` 14(P6 2·compat5 지금 상태 12)·골든 1). `#[ignore]` 는 퍼저 긴 실행 3 + compat5 끝 상태 10 = 13(합계에 없음).

**구현에서 정한 것**(문서의 결정은 그대로, 문서가 말하지 않은 자리만):
- **P1** — 열 이름은 `js_classic`·`js_nomodule`·`js_module`·`js_dynamic`(값은 넷 다 `done/total`, 맨 뒤). `js_classic` = 옛 `js_scripts` 와 같은 값(파서가 넣은 클래식이 돈 수 / 끝낸 수), `js_nomodule` ⊂ `js_classic`. 모듈 수 = 문서의 `type=module`(외부, 또는 글이 있는 인라인). 늘 켜진 감싸기는 `mb-runtime` `js/insertion.rs`(커스텀 요소 감싸기 **앞**에 등록 — 커스텀 요소가 그것을 다시 감쌈): `appendChild`·`insertBefore`·`replaceChild`·`append`·`prepend`·`before`·`after`·`replaceWith` + **`insertAdjacentElement`**(노드를 넣는 JS 메서드라 "모든 JS 삽입 메서드"에 넣음 — `replaceChildren` 은 엔진에 없음). "준비"는 HTML 대로 한 번: `document.createElement[NS]` 가 만든 스크립트만(파서·`innerHTML` 것은 already-started), 연결될 때 `src` 도 글도 없으면 아직 시작 안 함(나중 삽입이 시작할 수 있음 — `src`/`text` 를 세울 때의 준비(ii)(iii)는 3b), JS 형식(클래식 MIME·`module`)만 센다. `cloneNode` 한 미시작 스크립트는 추적하지 않는다(근사). 원래 삽입이 끝난 **뒤** Rust 훅을 부른다(재진입 없음). 새 스크립트가 없으면 `Map` 크기 확인 하나. probe 카운터(`js::survey`)는 **스레드 로컬**로 바꿨다 — `BrowserState` 를 가진 스레드가 그 페이지의 스크립트를 다 돌리므로 probe(프로세스당 한 페이지)는 값이 같고, 테스트는 정확한 차이를 단언할 수 있다(`innerHTML` 0).
- **P2** — `ScrollTable`(`mb-engine` `layout/clip.rs`, `DocumentView::scrolls`)은 클립 표와 **같은 걸음**에서 만든다(포함 블록 규칙이 같아야 하므로): 스크롤 상자마다 `port`(패딩 상자)·`extent`(스크롤 가능한 넘침 사각형 = `scroll_extent` — 그 안에서 스크롤되는 상자들의 테두리 상자(사이 클립으로 자름, 안쪽 스크롤 상자는 자기 테두리 상자만)로 늘리고 위·왼쪽 넘침은 port 의 모서리에서 자름)·`user_scrollable`(`hidden` 이면 거짓)·`parent`·`local_clip`, 상자마다 가장 가까운 스크롤 상자와 그 사이 클립(`ScrollMember`). 스크롤 상자 = `overflow` 가 `clip` 이 아닌 넘침 상자(`hidden` 포함 — D4). `view::scroll_plan(scrolls, clips, node, rect)` 는 안쪽부터: 사이 클립으로 자른 남은 상자가 port 에 이미 들어가면 0, 아니면 가운데로(스크롤 범위로 자름) 굴리고 port 로 자른 뒤 그 상자의 `local_clip` 으로 자르고 바깥으로 — **세로만**(D4). 결과 `ScrollPlan { steps: [(상자, scrollTop)], visible }` — 페이지 굴리기는 부르는 쪽(`clamped_scroll` 이 `mb-runtime` 이라). 오프셋은 페이지 px(배율 transform 아래 상자는 근사), 지금은 모든 오프셋이 0 에서 시작(1c 가 `ScrollState` 입력을 더함). `mb_agent::reach::scroll_plan` 이 상자 사각형(transform 적용·클립 전, `index::find_page_rect`)을 구해 감쌈. `Reach::Scrollable` = 옛 `Clipped` 중 계획의 `visible` 이 비어 있지 않고 **`click` 이 페이지를 굴린 뒤의 in-view centre 가 뷰포트 폭 안**인 것(아니면 `Clipped`). 옛 범주 이름은 둘 다 `clipped`(`Reach::category` 동결), `unreachable.txt` 꼬리표는 `clipped:scrollable`. 클릭 거절은 그대로.
- **P3** — `js_first_blocker` = 새 목록으로 본 첫 `Uncaught` 의 종류 + 이름: `missing-api:이름`·`cascade:이름`·`page-bug`, 없으면 빈 값.
- **P4** — tsv 행에 **넷째 칸 `r5`**(5차 추가 표시): 옛 열(`js_missing_api`·`js_any_missing_api`·`js_error_kinds`)은 `ApiList::parse_round4`(`r5` 없는 행만 — 동결), 새 열 `js_api_first5`·`js_api_any5`·`js_api_kinds5`·`js_first_blocker` 는 전부. 새 종류 `prop`: `cannot read property … (near "….X.b")` 에서 `X`(끝에서 둘째 조각, 조각 셋 이상)가 `prop` 행이면 missing-api. 넣은 행: `api` — `ReadableStream`·`getContext`·`mark`(`performance.mark`)·`CSS`·`Audio`·`compareDocumentPosition`·`debug`(`console.debug`)·`IDBIndex`, `prop` — `platform`·`dataset`·URL 분해 10(`origin`·`protocol`·`username`·`password`·`host`·`hostname`·`port`·`pathname`·`search`·`hash` — `href` 는 이미 반사돼 뺌). `indexedDB`·`attachShadow` 는 4차 목록에 이미 있다(D10 이 뺀 것 — 판정에서 따로).
- **`wants_near` 넓히기 + 속성 읽기용 `near`**: quickjs-ng 는 `cannot read property` 의 열을 **멤버식의 시작**에 둔다(`f(a.X.b)` → `a` — `r5-p0` 첫 실행에서 확인: kakaocorp 가 `near "concat"`, korea-kr 가 `near "encodeURIComponent"` 를 냈다). 그래서 `near` 의 "`(` 바로 뒤" 규칙(호출 에러용)이 둘레의 함수 이름을 잡는다. 속성 읽기 메시지에서는 `error_location::member_chain_at`(열에서 앞으로 멤버 사슬 — 이름·점, 중간의 호출·색인은 `()`/`[]`, `?.` 는 `.`)을 쓰고, 두 에러 경로(최상위 `js/mod.rs`·`__mb_report_error`)가 같은 `near_for` 를 부르게 했다. `wants_near` 넓히기가 계획대로 일하게 하는 데 필요한 것이라 같이 넣었다(콘솔 줄 차이는 여전히 `near` 몫뿐 — 아래 B).
- **P5** — 열 `details_closed`(문서의 `open` 없는 `<details>`)·`details_hidden_elements`(관찰 요소(전체 쪽) 중 닫힌 `<details>` 안이고 그 첫 `<summary>` 자식 밖인 것 — `<summary>` 가 없으면 숨기지 않음, D3).
- **P6** — 지금 동작: `aria-hidden` 자손의 글은 **이름에 들어간다**(accname 은 뺌 — 틀림, 1d 에서 고침) → 테스트는 오늘을 고정하는 `aria_hidden_text_still_names_today`(1d 가 문서의 `aria_hidden_text_is_left_out_of_names` 로 바꿈). `aria-labelledby` 가 직접 가리킨 `aria-hidden` 요소의 글은 이름이 된다(맞음) → `labelledby_points_at_hidden_text_still_names`.
- **G** — `mb-agent/tests/fixtures/compat5.html`(손으로 쓴 패턴만, 맨 위에 "Chrome 이라면" 12 항목) + 골든 `compat5.observation.txt`(스크립트를 돌린 전체 쪽 관찰 + 400px 굴린 뒤 뷰포트 관찰 — 네트워크 없음이라 8–10 은 안 불러옴) + `examples/agent-demo/compat5.html`(심볼릭 링크)·`compat5-next.html`·`compat5-docs.html` + 테스트 서버 라우트 `/compat5/widget.js`·`/compat5/late.css`·`/compat5/app.mjs`(라우트가 `Content-Type` 을 고를 수 있게 함) + `eval/scenarios/compat5-hover-menu.json`(실행은 사용자 터미널 — 1b 전엔 실패가 정상). 대응 테스트(`mb-agent` `actions.rs`): 지금 상태 `compat5_<n>_…_today` 12개(통과) + 끝 상태 `compat5_<n>_…` 10개(`#[ignore]` — 오늘 10개 모두 실패 확인), 4·5 의 끝 상태 코드는 1b 에서(`hover` 가 아직 없음).

**⑤ 끝 상태 단언 (동결 — 2026-11-29)** — 테스트 서버의 `/demo/compat5.html`, 800×600. 단계는 `#[ignore]` 만 뗀다. 단언을 바꾸려면 이 표를 먼저 고친다.

| # | 단계 | 테스트 | 끝 상태 단언 |
|---|---|---|---|
| 1 | 1a | `compat5_1_enter_follows_the_focused_link` | `press Tab` 한 번 → 포커스가 `#next`("Next chapter"). `press Enter` → 경로 `/demo/compat5-next.html` |
| 2 | 1a | `compat5_2_space_toggles_the_focused_checkbox` | `press Tab` 두 번 → 포커스가 `#agree`. `press Space` 가 성공 → `checked` 속성이 생기고 `value` 는 `"yes"` 그대로 |
| 3 | 1a | `compat5_3_summary_opens_the_closed_details` | 불러온 관찰에 링크 "Advanced settings" 가 없다. 버튼 "More options"(`<summary>`) 가 있고, 그것을 click → 관찰에 링크 "Advanced settings" |
| 4 | 1b | `compat5_4_hover_opens_the_mouseenter_menu`(코드는 1b) | 불러온 관찰에 링크 "Product docs" 가 없다. `hover`(버튼 "Products") 뒤 관찰에 링크 "Product docs". 그것을 click → 경로 `/demo/compat5-docs.html` |
| 5 | 1b | `compat5_5_hover_shows_the_css_hover_menu`(코드는 1b) | 불러온 관찰에 링크 "Account settings" 가 없다. `hover`(버튼 "Account") 뒤 관찰에 링크 "Account settings" |
| 6 | 1c | `compat5_6_click_scrolls_the_sidebar_to_the_link` | 링크 "Chapter 9" click 이 성공하고 URL 이 `#chapter-9` 로 끝난다 |
| 7 | 1d | `compat5_7_aria_hidden_body_is_marked_and_still_clickable` | 링크 "Background story" 의 관찰 줄에 `(aria-hidden)`, 버튼 "Accept all" 의 줄엔 없다. "Background story" click 이 성공하고 URL 이 `#story` 로 끝난다 |
| 8 | 3b | `compat5_8_dynamic_script_makes_its_button` | 불러온 관찰에 버튼 "Chat with us", 콘솔 비어 있음 |
| 9 | 3c | `compat5_9_link_onload_turns_the_print_sheet_on` | 불러온 관찰에 링크 "Offline reading list" |
| 10 | 3d | `compat5_10_module_runs_and_nomodule_does_not` | 불러온 관찰에 링크 "Module app", 링크 "Legacy app" 은 없다 |
| 11 | 4a | `compat5_11_generated_content_link_is_observed_and_clickable` | 관찰에 링크 "Back to top", click 이 성공하고 URL 이 `#top` 로 끝난다 |
| 12 | 4b | `compat5_12_fixed_header_stays_in_the_screenshot` | `scroll(400)` 뒤 스크린샷 (400, 20) 의 RGB 가 `#1F4E79`(머리띠) |

**B — 기준선**:
- **`r5-p0`**(P4 전): 옛 열 134개 중 시간 열 빼고 **`js_first_error` 3곳만 다름**(kakaocorp·korea-kr·apple — 메시지 뒤에 `(near "…")` 가 붙음 = `near` 몫), 나머지 모두 같음. `diff r4-final r5-p0` 비어 있음(요소 diff 0 · 새로 닿지 않음 0). 콘솔 줄 차이는 `near` 몫 + yna 의 오프라인 미스 URL 두 줄의 쿼리 값(페이지가 시각으로 만드는 캐시 버스터 — 4차 라벨끼리도 다름 — 0단계 변경과 무관). `near` 를 고치기 전 첫 `r5-p0` 은 버림(위 `near` 항목).
- **P4 재분류**(`compat-corpus.sh classify` — 4차 라벨 14개 + `r5-p0`, 엔진 재실행 없음, 옛 `js-classify.tsv` 는 세션 scratchpad 에 백업): 옛 열은 모든 라벨에서 그대로. `ReadableStream is not defined`(velog 첫 에러)는 고치기 **전 page-bug → 후 missing-api**(`r4-final` 의 `js_missing_api` "-" ↔ `js_api_first5` `ReadableStream`). `r4-final` 새 목록 자동(이름 행만 — 옛 라벨엔 `near` 가 없음): 첫 2 · 어느 줄 5(velog `ReadableStream`·docsrs `attachShadow` / + daum `getContext`·korea-kr `compareDocumentPosition`·`Audio`·google `mark`·`CSS`).
- **`near` 없는 옛 줄의 사람 판정**(`r4-final`·`r5-p0` 의 `Uncaught … cannot read property` — 같은 엔진의 `r5-base` 같은 줄 `near` 를 근거로; 판정 = 자동 규칙을 그 `near` 에 적용한 것):

  | 사이트 | 줄(`'읽은 속성'`) | `near`(`r5-base`) | 판정 |
  |---|---|---|---|
  | kakaocorp | `'replace'`(첫 줄) | `Xt.platform.replace` | missing-api `platform` |
  | kakaocorp | `'cookieMonsterSync'` | `c.dataset.cookieMonsterSync` | missing-api `dataset` |
  | korea-kr | `'length'`(첫 줄 · 2번) | `Nethru_SetCookie.arguments.length` | page-bug(`arguments` 는 D9 목록 밖 — 2단계 근사 심 대상) |
  | korea-kr | `'cancel'` | `window.speechSynthesis.cancel` | page-bug(목록 밖) |
  | korea-kr | `'replace'` | `getNavigator().platform.replace` | missing-api `platform` |
  | korea-kr | `'substring'` | `document.title.substring` | page-bug(목록 밖 — `document.title` 이 없음, 메모) |
  | apple | `'indexOf'`(첫 줄 · 3번) | `A.platform.indexOf`·`e.platform.indexOf` | missing-api `platform` |
  | yna | `'nav'` | `PAGE_VAR.BODY.dataset.nav` | missing-api `dataset` |
  | yna | `'toLowerCase'`(리스너) | `window.navigator.platform.toLowerCase` | missing-api `platform` |
  | google | `'ved'` | `b.dataset.ved` | missing-api `dataset` |
  | docsrs | `'setAttribute'` | `menu.firstElementChild.setAttribute` | page-bug(목록 밖) |

  → `r4-final` 판정(자동 + 사람) = `r5-base` 자동과 같다: **첫 4 · 어느 줄 8**(D10 이 뺀 docsrs `attachShadow` 를 빼면 **3 · 7**).
- **`r5-base`**(P4 뒤 — 이것이 기준): `r5-p0` 과 다른 것은 P4 새 열뿐(옛 열·`js_first_error` 같음). `diff r4-final r5-base` 비어 있음. 견고성 panic/timeout/nav-fail 0/0/0 · `[mb-budget]` 0. 값(합계는 crates.io 제외, ① 분모 20):
  - ① **8/20**(그대로).
  - ② 옛 정의 **0.0734 (257/3,499)** · hidden 0 · clipped 183 · offscreen_x 1 · intercepted 73(ours) — `r4-final` 과 같음.
  - ②′ 새 정의 **0.0377 (132/3,499)** · hidden **0** · clipped **58**(hani 48 · korea-kr 5 · d2 2 · yna 1 · enwiki 1 · github 1) · scrollable **125**(mdn 124 · d2 1 — 닿을 수 있음, ②′ 의 ours 에 안 셈) · offscreen_x **1**(ours) · intercepted **73**(ours). 정의 변경 몫(옛 clipped 183 → 58 + 125)이라 진전이 아니다.
  - ②s 분모 `scrollable` **125**(`scrollable_reached` 는 1c 의 probe 커밋에서 — 지금 정의상 0).
  - ③ `js_classic` **244/272**(옛 `js_scripts` 와 같음) · `js_nomodule` 4/4(hani·velog·d2·bbc) → 클래식 비율(`nomodule` 뺌) **240/268 (89.6%)** · `js_module` **0/19**(naver 2 · mdn 5 · github 6 · bbc 1 · apple 5) · `js_dynamic` **0/36**(yna 16 · daum 4 · hani·korea-kr·kowiki·enwiki 3씩 · kakaocorp 2 · naver·bbc 1씩).
  - ④ 새 목록 **첫 4 · 어느 줄 8 → D10 제외 3 · 7**: 첫 — kakaocorp `platform` · velog `ReadableStream` · apple `platform` (+ docsrs `attachShadow`); 어느 줄 — 그 셋 + daum `getContext` · yna `dataset`·`platform` · korea-kr `platform`·`compareDocumentPosition`·`Audio` · google `mark`·`CSS`·`dataset` (+ docsrs). 목표(≤1 · ≤3)의 판정 기준은 `r5-base-sup`(D9).
  - ⑤ **0/12**(끝 상태 10개는 오늘 모두 실패, 4·5 는 코드 전).
  - P5 닫힌 `<details>`: **mdn 10개가 관찰 요소 245개를 숨기게 된다**(사이드바 — 1a 의 요소 diff 몫), 다른 사이트 0(github 포함).
- **`r5-base` 에서 본 것(메모 — 결정 아님)**: (i) mdn 의 `scrollable` 124 는 사이드바이고 그 상당수가 닫힌 `<details>` 안이다 — 1a 뒤엔 관찰에서 빠지므로 **②s 분모가 1a 에서 줄어든다**. (ii) hani 48·korea-kr 5 는 굴려도 안 보이는 `clipped`(캐러셀 — 4차 힌트 그대로). (iii) 목록 밖으로 콘솔에 보이는 이름: `document.title`(korea-kr)·`speechSynthesis`·`Function.prototype.arguments`(D10 근사)·docsrs 의 `firstElementChild` 아래 `undefined`(원인 미확인).

**②′·②s 목표 창 — 확정(2026-11-29, 사용자 "네, 둘 다" — 아래 제안 그대로, 이후 조정 없음, 못 맞추면 "못 맞춤")**: 단위는 구성 요소별 절대 수(ours), 판정 라벨 `r5-final`, 비교 기준 `r5-base-sup`(3e — 아직 없음; 아래 괄호는 `r5-base` 값).
- hidden **0 유지**(0).
- intercepted **≤ `r5-base-sup`** — 늘지 않음(73). D6 이 새로 덮게 될 고정 덮개는 요소마다 browser-too 로 판정.
- offscreen_x **≤ `r5-base-sup`**(1).
- clipped(새 정의) **참고만**(58).
- ②s **≥95%** — `scrollable_reached / scrollable`, 분모는 판정 라벨의 `scrollable` 수(`r5-base` 125 — 1a 의 `<details>` 로 줄 것). 분모가 125 그대로면 ≥119.

---

## 1단계 — 행동 계약

### 목표

에이전트와 사람이 할 수 있는 행동(키보드 활성화·호버·상자 안 스크롤)을 Chrome 과 맞추고, 관찰에 `aria-hidden` 을 표시하고, 사람 입력이 한글을 조합하게 한다.

### 세부 항목

- **1a — 활성화(D3)** — **둘로 나눈다**(재검토 반영 — `el.click()` 은 JS 호출 안이라 `BrowserState` 를 못 만지고, 거기서 `self.js.dispatch_event` 를 다시 부르면 3b 와 같은 런타임 잠금 재진입 패닉이다):
  - **(a) 동기 부분은 JS 진입점 하나**: `__mb_activate(id, cause)`(부트스트랩 JS — `__mb_popover_invoke` 와 같은 방식). 마우스·키보드·라벨 경로는 Rust 가 `context.with` 로 이것을 부르고, `el.click()` 은 JS 안에서 같은 함수를 부른다 — 코드는 한 벌. 순서는 HTML 의 활성화 동작대로: 체크박스·라디오는 **먼저 토글**(legacy-pre-activation — 라디오는 그룹에서 전에 체크된 것을 기억) → `click` 디스패치 → 취소됐으면 되돌림(라디오는 전에 체크된 것을 다시 체크), 아니면 `input` → `change`. `<label>` 활성화는 연결된 컨트롤에 두 번째 합성 `click` 을 쏜다(Chrome). `<summary>` 토글·팝오버 열기도 여기. 판정(`find_checkable_activation_target`·`form_default_button`·링크·팝오버 찾기)은 DOM 만 빌리는 평평한 훅이 되고, Rust 의 `toggle_checkable`(971)은 지운다. 지금은 `click` 을 먼저 쏘고(`state/mod.rs` 664) 뒤에 토글해서 핸들러가 `this.checked` 를 반대로 본다 — 같이 고친다.
  - **(b) 이동·제출만 Rust 큐로 — 정책 게이트를 지난다**(마지막 검토 반영 — 보안): (a) 가 정한 이동·제출은 큐에 넣고, 큐는 **프레임마다 한 곳**(입력 디스패치·타이머·rAF 뒤)과 `install_document` 끝에서 비운다. 비울 때 `navigate_to_href`/`try_submit_form` 의 정책 게이트를 지나는데, 출처는 이렇게 정한다: **그 프레임의 사람 입력 디스패치 안에서 들어온 것만 사람 출처, 나머지(타이머·rAF·최상위·동적 스크립트·에이전트 입력)는 `from_agent`**. 안 그러면 `--window` 에서 에이전트 호출 사이에 도는 사람 프레임에 페이지 타이머의 `a.click()` 이 실려 허용 목록 밖으로 이동한다(`policy::decide` 는 `!from_agent` 면 허용 — `policy.rs` 221, 출처는 프레임 단위 — `state/mod.rs` 609). `el.click()` 은 스크립트가 시작하는 첫 이동 경로다(`location.href =` 은 아직 없음) — AGENTS.md "이동은 반드시 정책 게이트를 지난다". `sync_url_from_js` 는 게이트가 아니다(같은 출처 `pushState` 만 비춤) — 큐는 그것과 따로.
  - 마우스 클릭(1b 의 떼는 프레임)·키보드(포커스 노드)·`el.click()`(지금 없음 — 새로)·라벨 활성화·`popovertarget` 이 모두 (a) → (b) 를 지난다. 키보드 활성화의 `click` 은 `detail` 0·좌표 0(Chrome)이고 **포커스를 옮기지 않는다**(마우스 클릭의 포커스는 지금처럼 `dispatch_focus_change` 가 따로).
  - **폼의 기본 버튼**: 새 `form_default_button(form)` — 폼에 속한(`form=` 으로 붙은 것 포함) 트리 순서 첫 `button[type=submit 또는 없음]`·`input[type=submit/image]`. 그것이 `disabled` 면 **암묵 제출을 하지 않는다**(다음 버튼으로 넘어가지 않음 — HTML·Blink). 지금 `find_default_submit_button`(노드에서 위로 가장 가까운 `<button>`)은 텍스트 칸에서 폼의 버튼을 찾을 수 없고 `<input type=submit>` 을 몰라서, **마우스로 `<input type=submit>` 을 눌러도 제출이 안 된다** — 같이 고친다.
  - Enter: `keydown` 이 막히지 않으면 `a[href]`·`area[href]`·`button`·버튼형 `input`·`summary` 를 `activate`. 텍스트 칸·체크박스·라디오는 암묵 제출(`form_default_button` 을 `activate` — 없으면 필드가 하나일 때만 바로 제출, HTML). `button type=button/reset` 의 Enter 제출 버그도 이것으로 사라진다.
  - `keypress`(지금 없음)를 새로 쏜다 — 글자를 내는 키와 Enter 에만(Chrome). Enter 의 활성화는 `keydown`·`keypress` 의 `preventDefault` 가 막는다.
  - Space: `keyup` 때 `button`·체크박스·라디오·버튼형 `input`·`summary`. `keydown`·`keypress`·`keyup` 의 `preventDefault` 가 막는다. 포커스가 텍스트 칸이 아닐 때 Space 의 페이지 스크롤(Chrome)은 **안 함**(메모).
  - `is_text_field_tag` → `is_text_field`(태그 + `type` — `browser.rs` 431–436 의 텍스트형 목록을 한 곳으로). 포커스된 체크박스·버튼형 `input` 의 `value` 에 **친 글자가 모두**(Space 만이 아니라) 붙던 버그(`push_char_to_input_value` 가 태그만 봄).
  - `<details>`: D3 의 규칙(상자 생성에서 숨김·`toggle` 합치기·`<summary>` 안 대화형 내용 제외). 역할 `summary` → `button`.
  - 에이전트: `press` 가 `Space` 를 받는다. 힌트(`error.rs` 271·366)·도구 설명(`prompts.rs` 100–104)·테스트 `no_not_interactable_hint_promises_a_keyboard_activation` 을 새 계약으로 바꾼다(이제 "Tab 으로 포커스 → Enter/Space" 를 권해도 된다 — 단 **가로챈·숨은 요소에는 권하지 않는다**: 키보드 활성화도 포커스 가능한 요소에만). AGENTS.md 의 해당 함정 줄도.
- **1b — 마우스 이벤트·포인터·`hover`(D5)**:
  - `WindowInput` 은 이미 누름 가장자리와 누른 상태(`left_mouse_pressed`/`left_mouse_held`)를 갖고, 에이전트 `click_raw` 는 이동·누름·뗌을 세 프레임으로 보낸다(`browser.rs` 996–1020). 엔진이 그것을 쓰게 바꾼다: 누르는 프레임 = `pointerdown`/`mousedown`·포커스, 떼는 프레임(`held` 가 꺼짐) = `pointerup`/`mouseup` → `click` + 활성화(지금은 누르는 프레임에 클릭을 처리 — D5 의 사용자 결정 항목). 가장자리 규칙(마지막 검토 반영):
    - **누름은 출처와 함께 기억한다**. 다른 쪽(사람 ↔ 에이전트) 프레임이 오면 누름을 취소한다 — `click` 없음, `mouseup` 은 누른 대상에. 안 그러면 사람이 누른 채 에이전트 작업이 돌 때 에이전트 프레임의 `held=false` 가 뗌으로 읽혀 에이전트 포인터 자리에 `from_agent` 클릭이 난다.
    - 떼는 프레임의 `mouse_position` 이 없거나 크롬 위면 클릭하지 않는다(`window_mode` 189–194·214–216 이 메뉴·패널 위에서 `held` 를 지우는 것이 바로 그런 뗌이다).
    - **범위는 페이지 영역만**: 크롬 버튼(`state/events.rs` 38)·관전 창 오버레이(`route_panel_input`, `window_mode` 356)·재생 창(`replay_window` 65)은 지금처럼 **누를 때** 동작한다.
  - 포인터 이동(Pointer Events·UI Events): 옛 대상에 `pointerout` → `pointerleave`(안쪽부터 바깥으로) → 새 대상에 `pointerover` → `pointerenter`(바깥부터 안쪽으로), 각 포인터 이벤트 뒤에 짝 마우스 호환 이벤트(`mouseout`/`mouseleave`/`mouseover`/`mouseenter`), 그다음 `pointermove` → `mousemove`(포인터가 움직였을 때만). `…leave`/`…enter` 는 버블하지 않고 공통 조상 아래만. Chrome 의 정확한 끼워 넣기 순서는 미확인 — 테스트는 명세 순서로. 이벤트 객체: `clientX/Y`·`pageX/Y`·`button`/`buttons`·`relatedTarget`·`pointerType="mouse"`·`pointerId` 1·`isPrimary`.
  - 누르기: `pointerdown` → `mousedown` → (막히지 않으면) 포커스 → `pointerup` → `mouseup` → `click`. `pointerdown` 의 `preventDefault` 는 **마우스 호환 이벤트만** 막고 `click`·포커스는 막지 않는다. `mousedown` 의 `preventDefault` 는 포커스를 막는다. `mouseup` 은 그 프레임에 **다시 히트 테스트**하고(`mousedown` 핸들러가 DOM 을 바꿨을 수 있다), `click` 은 누른 대상과 뗀 대상의 **공통 조상**에 쏜다.
  - 에이전트 포인터 유지: `AgentBrowser` 가 마지막 포인터 위치를 들고 **`AgentBrowser::frame()`(1316행)과 `screenshot`** 이 모든 프레임에 넣는다(settle·`press`·`scroll`·`type`·관찰 프레임 모두 — 한 곳만 빠져도 그 프레임에서 `mouseleave` → `mouseover` 가 다시 난다). `navigate`·`back`·`forward` 뒤에는 포인터 없음. 스크롤 뒤에는 같은 화면 좌표(Chrome — 그 아래 요소가 바뀜).
  - MCP `hover`: 매개변수 `id`(`click`·`type` 과 같음 — 처음 쓴 `element` 는 느슨한 표현이었고 결정이 아니었다, 2026-11-30 부모 세션). `click` 과 같은 reach(in-view centre·가로챔 거절, 라벨 대체 없음)로 점을 정하고 포인터만 옮긴 뒤 settle → 관찰. 결과 형식은 `click` 과 같다. 정책 게이트 없음(이동이 아님). `worker::Request::Hover`·세션 로그 기록/해석·재생 단계 이름.
  - 사람 마우스(셸)도 같은 이벤트를 받는다. 관전 창의 포인터 규칙은 D5.
  - `prompts.rs` 85행의 `click` 설명("hover and click events fire")이 이제 사실이 된다 — `hover` 도구 설명을 더하고 `click` 설명을 이벤트 순서에 맞게 다듬는다.
- **1c — 요소 스크롤(D4)**:
  - **수명**(재검토 반영): `ScrollState` 는 문서 설치·`document_generation` 이 바뀔 때 비운다(NodeId 는 문서마다 재사용 — AGENTS.md). 다시 배치한 뒤엔 각 오프셋을 새 `scroll_extent` 로 자르고, 상자가 사라졌거나 스크롤 상자가 아니게 되면 지운다. `scrollTop =` 의 비유한 값은 무시(Robustness 2).
  - **스크롤은 캐시 밖의 프레임 입력이다**(리뷰 반영): 페이지 스크롤이 이미 그렇다 — `assemble_display_commands` 가 `render::translate` 로 옮기고(`state/mod.rs` 1098), `compute_hovered_hit` 가 `scroll_offset` 인자를 받는다(`view.rs` 553). 요소 스크롤도 같은 자리로: 상태 `ScrollState`(페이지 오프셋 + `BTreeMap<NodeId, (f32, f32)>` — 결정적 순회)를 `BrowserState` 가 들고, **뷰 캐시 키에 넣지 않는다**(넣으면 휠 한 번마다 스타일·레이아웃을 다시 돈다 — `build_document_view` 는 셋을 한 번에 함).
  - 기하: 페인트가 스크롤 상자의 내용을 **스크롤 그룹 명령**으로 감싸 내고(`ClipGroup` 안 — 오프셋은 프레임 때 적용), `render::translate`·히트 테스트·클립(스크롤되지 않은 좌표로 저장하고 스크롤 상자를 꼬리표로)·`index::find_visible_rect`(370–395 — 자기 행렬을 걷는다)·reach 가 모두 `&ScrollState` 를 받는다. 변환 사슬(`Affine` — `render::paint_order`·`transform_for`)에 스크롤 이동을 한 마디로 넣는 것이 한 곳 원칙이다. 새 명령 종류는 AGENTS.md 의 "새 `DisplayCommand`" 체크리스트.
  - 놓치기 쉬운 소비자: `collect_layout_rects`/`set_layout_scroll`(JS `getBoundingClientRect` — `state/mod.rs` 1264–1266)·IntersectionObserver(737)·`hovered_link`(`events.rs` 252)·관찰의 뷰포트 범위(`observation.rs` 278–283)·`reach::scroll_target`.
  - 사람 휠: 포인터 아래 가장 안쪽 사용자 스크롤 가능 상자, 한 프레임의 휠은 한 상자만(래칭).
  - 에이전트: 클릭·`hover`·`type` 의 `scroll_into_view` 가 `view::scroll_plan`(P2 와 같은 함수)으로 조상 스크롤 상자(hidden 포함 — D4 결정에 따라)를 안쪽부터 굴려 대상을 상자 가운데로, 그다음 페이지. 굴리기는 **모두 `from_agent` "스크롤 이동" 입력**(`WindowInput` 에 새로 — `Vec<(대상 상자 NodeId 또는 뷰포트, 정확한 오프셋)>` + 문서 세대, **계획 전체를 한 프레임에** 적용 — 상자마다 프레임을 나누면 그 사이 rAF·타이머가 돌아 계획이 낡는다. 사람 셸은 안 씀): 휠이 아니므로 포인터가 움직이지 않고(호버 메뉴가 안 열림), 안쪽 다른 상자가 가로채지 않고, 휠 단위로 끊기지 않아 probe 의 ②s 계획과 같다. 에이전트 전용 DOM API 가 아니라 입력이다(엔진이 같은 범위 자르기·`scroll` 이벤트를 거침). `scroll` 도구도 같은 입력이다 — `target` 이 있으면 그 상자, **없으면 뷰포트**(휠로 하면 D5 의 포인터 유지 때문에 직전에 클릭한 사이드바 같은 안쪽 상자가 휠을 먹는다). 스크롤 범위(`scroll_extent`)는 `ClipTable` 과 같은 좌표 공간으로 `DocumentView` 에 둔다(레이아웃에서 나오고 스크롤과 무관 — 캐시 쪽이 맞다). `ScrollState` 타입은 mb-engine `view`(프레임 쪽).
  - JS: D4 의 목록. 페이지 스크롤 쓰기(`window.scrollTo`·`documentElement.scrollTop =`)는 JS → 상태 통로가 필요하다(지금 없음 — `sync_url_from_js` 처럼 호출이 끝난 뒤 반영). `scroll` 이벤트는 렌더링 단계에서 rAF 앞, 오프셋이 바뀐 상자마다 한 번(요소엔 버블 안 함, 문서 스크롤은 `document` → `window`).
  - reach: `scrollable` 은 이제 클릭이 굴려서 닿는다. 거절 힌트 "can't scroll inside boxes" 를 지운다(`transform` 캐러셀처럼 굴려도 안 보이는 것의 힌트는 그대로). ②s 는 probe 가 각 `scrollable` 요소에 클릭과 **같은 굴리기 계획 + 히트 판정**(`reach::hit_reaches`)을 돌려 센다 — 실제로 누르지는 않는다.
- **1d — `aria-hidden` 표시(D7)**: `DomIndex` 가 조상 `aria-hidden="true"` 를 상속 플래그로 세고, 관찰 줄의 trusted 상태 표시에 `(aria-hidden)` 을 붙인다(`(disabled)` 같은 자리). 이름은 accname 대로(`aria-hidden` 자손의 글은 빠짐 — 0단계에서 지금 동작 확인). 테스트 `aria_hidden_is_ignored_by_the_observation` 을 새 계약으로.
- **1e — IME(D8)**: 셸 `set_ime_allowed(true)`(비밀번호 칸·포커스 없음이면 `false` — 엔진이 포커스 종류를 셸에 알림), `WindowEvent::Ime` → `WindowInput` 에 `ime: Vec<ImeEvent>`(`Preedit(text, cursor)`·`Commit(text)`·`Disabled` — 한국어는 키 하나에 `Commit("안")` 과 `Preedit("ㄴ")` 이 한 프레임에 같이 온다, `Option` 이면 잃는다). winit 은 조합 중 `KeyboardInput` 을 보내지 않으므로 페이지의 `keydown`(229·`Process`)은 엔진이 만든다 — Chrome 처럼 **키 하나(= 한 프레임의 IME 묶음)에 하나**, 빈 `Preedit` 은 건너뜀. **셸이 포커스 종류를 아는 길**: 지금 `Frame`(mb-shell `window.rs` 37)에는 돌아가는 길이 없다 → `Frame::set_ime(allowed, cursor_area)` 를 더하고, mb-shell `main` 과 `window_mode` 가 새 `BrowserState::ime_request()`(텍스트 칸·비밀번호 칸·`edit_line` 포커스, 캐럿 사각형)로 채운다 — 그것이 `set_ime_cursor_area` 의 입력도 된다. 확인할 것: macOS winit 이 확정 글자를 `KeyEvent.text` 로도 보내는지(두 번 들어감) — 1e 첫 작업으로 실측. 페이지: 포커스된 텍스트 칸에 조합 글자를 값으로 넣고(확정 전 조각은 바뀔 때마다 갈아 끼움) 밑줄로 그림, 이벤트는 D8 의 Chrome 순서. IME 가 먹은 Enter 만 암묵 제출 안 함(확정 뒤 따로 오는 Enter 는 제출). 주소창·대화상자 `edit_line` 도 같은 상태 기계(이벤트 없이).

- **1f — 새로고침 버튼을 시안대로**(사용자 요청 2026-11-29 — 호환성 지표와 무관한 크롬 작업이라 측정 라벨 없이 이 단계에 끼움, 다른 하위 부분과 독립이라 아무 때나 먼저 해도 됨):
  - **시안**(아티팩트 "Agent Browser design" 보드 "Browser chrome", `project/Chrome.dc.html`): 36×36 r8 버튼 안 16px 아이콘 — `<path d="M13 8a5 5 0 1 1-1.5-3.6M13 2.5v3h-3" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" fill="none">`, 색은 ink(`#15171C`). 열린 원호(반지름 5, 중심 (8,8), (13,8)에서 시작해 거의 한 바퀴 돌아 오른쪽 위 (11.5,4.4)에서 끝남) + 오른쪽 위의 **ㄱ자 화살촉**(세로 (13,2.5)→(13,5.5), 가로 →(10,5.5)).
  - **지금**(`chrome.rs` 624 `refresh_button_commands`): 렌더러에 선 그리기 원시 명령이 없어서, 2px 사각형 ~80개를 원 둘레에 찍고(330° — 위쪽 60° 빔) 위쪽에 **바깥으로 향하는 채운 삼각형**을 1px 점으로 찍는다. 그래서 반지름·두께·화살촉 모양·틈 자리가 시안과 다르고(시안의 틈은 오른쪽 위, 화살촉은 ㄱ자 선), 배율에 따라 점이 보인다 — 사용자 스크린샷의 이상한 모양.
  - **고치는 법(권고)**: 시안의 SVG 를 그대로 쓴다 — 엔진에 이미 있는 SVG 래스터(공개 입구는 `mb-dom` `resource::decode_image(url, bytes)` — `decode_svg` 는 비공개, resvg)로 그린다. 세부(마지막 검토 반영):
    - `decode_image` 는 SVG 자기 크기로 래스터하므로 SVG 에 `width="32" height="32" viewBox="0 0 16 16"` 을 준다(2배). `stroke` 는 지금 테마의 `palette::ink()` 16진.
    - **`decode_svg` 는 알파를 흰 바탕에 눕힌다**(`resource.rs` 272–285) — 그대로면 다크 테마와 호버 바탕에서 흰 사각형이 된다. 그래서 SVG 맨 앞에 **바탕 `<rect>`**(툴바 바탕 `page()` 또는 호버면 `panel()` 색)를 깔고, 캐시 키는 (잉크 색, 바탕 색). 시안도 쉴 때 버튼 바탕이 없으니 바탕 칠하기는 안전하다.
    - 16×16 상자에 `DisplayCommand::Image` 로 그린다. `draw_image` 는 `FilterQuality::Nearest` 라 Retina 2배에선 1:1 로 선명하고, 1배에선 가장 가까운 점으로 줄어 조금 거칠다 — 받아들임(메모).
    - 디코드 결과는 스레드 로컬에 (잉크, 바탕)별로 캐시(AGENTS.md "토큰은 함수" — 키에 색을 넣어 테마 전환을 따름). 새 `DisplayCommand` 를 만들지 않는다. mb-engine 은 mb-dom 에 의존하므로 crate 방향은 그대로.
    - 대안: 선 그리기 명령(`StrokePath`)을 렌더러에 더하기 — 다른 아이콘(쉐브론·⋮·오버레이의 그린 아이콘)도 시안 SVG 를 그대로 쓸 수 있게 되지만, AGENTS.md 의 "새 `DisplayCommand`" 체크리스트 전부(번역·굽기·배율·바닥 계산·래스터·퍼저)를 건드린다. 이번 요청 범위(새로고침 하나)에 비해 크다 → 6차 후보로 적는다.
  - 호버 바탕(`hover_wash` — panel 색 r8)은 그대로. 다크 테마는 ink 가 밝은 색이라 같은 경로로 따라온다.
  - **테스트**: `refresh_icon_matches_board_path`(아이콘 상자 16×16 이 버튼 가운데, 픽셀 표본(16px 아이콘 좌표) — 왼쪽 원호 (3,8)·아래 원호 (8,13)·화살촉 (13,4)·(10.5,5.5) 에 잉크, 원 중심 (8,8) 에 바탕색, 1배·2배 둘 다)·`refresh_icon_follows_theme`(다크에서 밝은 잉크 + 어두운 바탕 — 흰 사각형 없음)·`refresh_icon_background_matches_hover_wash`. 미리보기 PNG(`--preview`)를 다시 찍어 사용자가 시안과 나란히 확인한다.

### 설계 결정 (1단계)

- **활성화 함수는 하나**: 마우스·키보드·`el.click()`·라벨·`popovertarget`·`summary` 가 모두 JS 진입점 `__mb_activate` 를 지난다. 이동·제출은 Rust 큐 하나에서 정책 게이트를 지나고, 출처는 "사람 입력 디스패치 안"일 때만 사람이다.
- **스크롤은 프레임 입력, 이동은 변환 사슬의 한 마디**: 뷰 캐시는 스크롤을 모른다(페이지 스크롤과 같음). 페인트·히트·클립·reach·관찰이 따로 오프셋을 더하지 않고 `&ScrollState` 하나를 받는다(4차 "클립 규칙을 다른 곳에 따로 만들지 말 것"과 같은 원칙).
- **포인터는 상태다**: 에이전트 포인터 위치는 `AgentBrowser` 상태다. 재생은 행동에서 다시 만든다(따로 로그하지 않음).

### 테스트 (1단계)

- 1a: `enter_on_focused_link_navigates`·`enter_on_type_button_does_not_submit`·`enter_in_text_field_uses_form_default_button`·`enter_on_checkbox_submits_implicitly`·`mouse_click_on_input_submit_submits`·`disabled_default_button_blocks_implicit_submission`·`form_attribute_control_is_default_button`·`space_toggles_focused_checkbox_without_editing_value`·`typed_text_does_not_edit_checkbox_value`·`keyup_prevent_default_blocks_space_activation`·`keypress_prevent_default_blocks_enter_activation`·`keyboard_activation_does_not_move_focus`·`checkbox_click_handler_sees_new_checked_and_cancel_reverts`·`element_click_runs_sync_part_in_js_and_navigates_after_return`·`element_click_inside_script_does_not_reenter_runtime`·`script_click_navigation_outside_allowlist_is_blocked_in_person_frame`·`radio_click_cancel_restores_previous`·`label_click_fires_second_click_on_control`·`details_hides_content_until_summary_activates`·`details_content_stays_hidden_against_author_display`·`toggle_event_coalesces_and_fires_on_attribute_change`·`link_inside_summary_does_not_toggle`·`press_space_is_supported`(에이전트)·힌트 테스트 갱신.
- 1b: `pointer_and_mouse_events_fire_in_spec_order`·`mouseleave_does_not_bubble`·`pointerdown_prevent_default_suppresses_mouse_events_not_click`·`mousedown_prevent_default_keeps_focus`·`click_goes_to_common_ancestor_when_mousedown_moves_dom`·`hover_opens_mouseenter_menu`(에이전트)·`agent_pointer_persists_across_press_scroll_and_screenshot`·`hover_is_refused_when_intercepted`·`hover_is_logged_and_replayed`(mb-mcp)·`last_mover_owns_the_pointer`·`click_fires_on_release_frame`·`drag_release_on_other_element_clicks_common_ancestor`·`cross_provenance_release_does_not_click`·`release_outside_page_does_not_click`·`chrome_buttons_still_act_on_press`.
- 1c: `wheel_scrolls_innermost_container_and_latches`·`wheel_does_not_scroll_overflow_hidden`·`click_scrolls_container_ancestors_into_view`·`click_scrolls_overflow_hidden_carousel_into_view`·`scroll_does_not_rebuild_style_or_layout`·`scroll_top_is_clamped_and_fires_scroll_before_raf`·`hit_test_and_link_follow_container_scroll`·`bounding_client_rect_follows_container_scroll`·`window_scroll_to_moves_page`·`scroll_tool_target_scrolls_its_container`·`agent_container_scroll_does_not_move_pointer`·`scroll_tool_without_target_scrolls_page_not_hovered_box`·`scroll_plan_is_applied_in_one_frame`·`agent_scroll_matches_probe_plan`·`scroll_state_resets_on_new_document`·`scroll_offset_is_clamped_after_relayout`·`non_finite_scroll_top_is_ignored`·퍼저 `check_hits` 에 스크롤 오프셋(별도 난수열).
- 1d: `aria_hidden_subtree_is_marked_in_observation`·`aria_hidden_false_does_not_unmark`·`labelledby_hidden_text_still_names`.
- 1e: `ime_preedit_enters_value_with_composition_events`·`ime_commit_and_preedit_in_one_frame_are_both_applied`·`one_keydown_229_per_ime_batch`·`ime_commit_ends_composition`·`ime_consumed_enter_does_not_submit`·`enter_after_commit_submits_once`·`ime_is_disabled_in_password_field`.

### 측정·완료 기준 (1단계)

| 기준 | 판정 |
|---|---|
| ⑤ 1–7번 대응 테스트 | 통과 |
| ②s | `scrollable` 중 클릭 경로로 닿는 비율(목표 창 값) — mdn 사이드바, 새로 닿지 않음 0 |
| 시간 | 스크롤이 스타일·레이아웃을 다시 돌지 않음(테스트 `scroll_does_not_rebuild_style_or_layout`) |
| 관찰 diff | 1d 표시와 1b 포인터 유지 몫만 — 사이트마다 판정 |
| 계약 | `hover` 도구·`scroll` `target`·`press Space` 가 `prompts.rs` 에, e2e 1(mb-mcp) |
| 사용자 확인 | IME 는 창에서 사용자가 "안녕하세요" 입력 확인(naver 검색창) |

### 위험 (1단계)

- 포인터 유지가 클릭 뒤 관찰을 바꾼다(호버 메뉴가 열린 채). 기존 eval 6 시나리오를 사용자가 다시 돌린다. 나빠지면 "클릭 뒤 포인터를 대상 밖으로"(나)로 되돌리는 것을 사용자와 다시 본다.
- 요소 스크롤은 클립·페인트·히트를 동시에 바꾼다 — 퍼저 `check_hits` 가 지킨다. 스크롤 상자 안 `position: fixed` 는 4b 와 겹친다(4b 에서 같이 봄).
- 마우스 이벤트가 새 스크립트 경로를 연다(호버로 광고 SDK 가 깨어남) — `[mb-budget]`·settle 벽시계가 잡는다.

### 노력 (1단계)

L (7일): 1a 1.5 · 1b 1.75 · 1c 2.25 · 1d 0.25 · 1e 1(셸 이벤트 합성·비밀번호 끔·Enter 규칙) · 1f 0.25(GUI 확인은 사용자).

### 1단계 메모

하위 부분을 하나씩 끝내고 부모 세션이 검증·커밋한다(1f → 1a → 1b → 1c → 1d → 1e). 끼워 넣기 0/2.

**1f — 새로고침 버튼(2026-11-29 — 완료, 측정 라벨 없음)**. 테스트 1397 → **1400**(+3 — 엔진 3: `refresh_icon_matches_board_path`·`refresh_icon_follows_theme`·`refresh_icon_background_matches_hover_wash`, `chrome.rs` 테스트 모듈).
- **한 것**: `refresh_button_commands` 가 점 찍기 대신 시안 SVG 를 `resource::decode_image` 로 32×32(2배)에 래스터해 16×16 `DisplayCommand::Image` 로 버튼 가운데에 놓는다. SVG 맨 앞에 바탕 `<rect>`(쉼 = `page()`, 호버 = `panel()` — `hover_wash` 와 같은 색), 선은 `ink()`. 캐시는 스레드 로컬 `(ink, 바탕)` 키(RGB 만) 목록, 8개 넘으면 오래된 것부터 버림(실제로는 라이트/다크 × 쉼/호버 = 4). `decode_image` 가 실패하면 아이콘 없이 버튼만(일어나지 않음 — 테스트가 지킴). URL 은 쓰지 않으므로 `http://chrome.invalid/refresh.svg` 를 구조체로 직접 만든다(`Url::parse` 는 http(s) 만 받음).
- **구현에서 정한 것 — 테스트의 픽셀 표본**: 시안의 표본 점은 선의 **중심선**이고 1배에선 픽셀 경계에 걸린다(예: 아래 원호 (8,13) — 선이 y 12.2–13.8). 2배 래스터를 가장 가까운 점으로 반으로 줄이면 경계 양쪽 중 한쪽만 남아, 아래쪽 픽셀은 60% 덮인 회색(152,153,155)이 된다. 그래서 잉크 판정은 "그 점에 닿는 픽셀(±0.01 네 방향) 중 하나가 바탕보다 잉크에 가깝다"로 했다. 바탕 판정(원 중심 (8,8)·아이콘 상자 모서리·버튼 모서리·호버 바탕)은 정확히 같은 색을 요구한다 — 흰 사각형이 생기면 여기서 걸린다. 옛 점 찍기 구현은 세 테스트 모두에서 실패했다(왼쪽 원호 (3,8) 이 흰색).
- **미리보기**: `mb-mcp --preview … --preview-scale 2`(라이트·다크)와 1배를 찍어 툴바를 확대해 봤다 — 시안처럼 오른쪽 위가 열린 원 + ㄱ자 화살촉. 1배는 예상대로 조금 거칠다(받아들임). 호버 상태는 `--preview` 로 만들 수 없어 테스트(`…_background_matches_hover_wash`)로만 봤다. 창에서의 최종 확인은 사용자.
- 레이아웃·뷰·히트 코드는 건드리지 않아 30k 퍼저는 돌리지 않았다. 코퍼스 라벨 없음(문서대로).

**1a — 활성화(2026-11-30 — 완료, `r5-act-1a`)**. 테스트 1400 → **1423**(+23 — 런타임 `main_tests` 22: 문서의 1a 목록 그대로·에이전트 `press_space_is_supported` 1; compat5 끝 상태 1–3 의 `#[ignore]` 를 뗐고 그 `_today` 고정 3개는 지움(합계 ±0), 힌트 단위 테스트는 새 계약으로 바꿔 씀). `#[ignore]` 13 → 10.
- **한 것**:
  - (a) 새 `mb-runtime` `js/activation.rs`: JS `__mb_activate`(Rust 의 마우스·키보드 진입)·`__mb_implicit_submit`(Enter 암묵 제출)·`HTMLElement.prototype.click`. 판정은 DOM 만 빌리는 평평한 Rust 훅(`find_activation`·`form_owner`·`form_default_button`·암묵 제출 막는 칸 수·`label_control`·`radio_group`·`popover_target`)이고, 부트가 가져가고 지운다. 진입 전역 셋은 쓰기·설정 불가(`defineProperty`). 이벤트는 `event.rs` 의 새 내부 `__mb_fire_internal`(엔진 이벤트와 같은 모양·경로, 부트가 가져가고 지움). Rust 의 `toggle_checkable`·`find_checkable_activation_target`·`find_default_submit_button`·`link_href_from`·`find_popover_invoker`·`radio_group`·`find_enclosing_form`·`JsRuntime::invoke_popover` 는 지웠다.
  - (b) 이동·제출은 `JsRuntime` 의 큐(`QueuedAction { action, from_person }`, 상한 64)에만 들어가고 `BrowserState::drain_activation_queue` 가 **프레임마다 한 번**(클릭·포커스 처리 뒤 — 입력·타이머·rAF 다음)과 `install_document` 끝에서 비운다(제출 핸들러가 또 넣을 수 있어 최대 8바퀴). `from_person` 은 `JsRuntime::in_input_scope` 가 켜 둔 동안 — 사람 프레임(`!from_agent`)의 **입력 이벤트 디스패치·활성화 호출 그 자체**에서만 참이고, 그 호출 뒤의 `drain_pending_jobs`(타이머·마이크로태스크)·rAF·최상위 스크립트·에이전트 프레임은 거짓 → `from_agent` 로 정책 게이트. `policy::decide` 는 그대로.
  - 키보드(`state/events.rs`): 글자 키 = `keydown` → (안 막히면) `keypress` → 텍스트 칸이면 값에 넣고 `input` → `keyup`, Space 는 `keyup` 까지 셋 다 안 막혔고 포커스가 버튼·체크박스·라디오·버튼형 `input`·`<summary>` 면 활성화. Enter = `keydown` → `keypress` → textarea 줄바꿈 / 링크·버튼·버튼형 `input`·`<summary>` 활성화 / 텍스트 칸·체크박스·라디오 암묵 제출 → `keyup`. 키보드 활성화의 `click` 은 `detail` 0·좌표 0, 포커스 안 옮김. 판정은 `state::keyboard_kind`, 텍스트 칸은 새 공개 `state::is_text_field`(에이전트 `type` 도 이것 — 목록은 browser.rs 의 것 그대로).
  - `<details>`: `box_tree` 가 닫힌 `<details>` 의 첫 `<summary>` 밖 자식(글자 포함)을 상자에서 뺀다(`<summary>` 없으면 안 뺌). `open` 의 변화는 `element.rs` 속성 훅이 기록(`note_details_toggle` — 대기 중이면 첫 옛 상태 유지)하고 `drain_pending_jobs` 가 `toggle`(`oldState`/`newState`, 버블 안 함)을 쏜다. `<summary>`(그 details 의 첫 summary)는 역할 `button`(`role.rs`)이고 Tab 으로 포커스된다(`collect_focusable`).
  - 계약: `press` 가 `Space` 를 받음(친 글자 `" "`), `SUPPORTED_KEYS`·`unsupported_key` 힌트·`PRESS`·`TYPE` 설명·`server.rs` 매개변수 설명. `not_interactable` 힌트는 클릭이 못 닿는 곳(스크롤 상자 안·옆으로 밖, 링크 아님)에만 "Tab 으로 포커스 → Enter(체크박스·라디오는 Space)"를 다시 권한다 — 숨김·inert·가로챔·0크기·렌더 안 됨·캐러셀·기타 클립·포커스 실패에는 안 권함(`keyboard_detour_only_where_a_click_cannot_reach`). AGENTS.md 함정 줄·concept.md 키 표 갱신.
- **구현에서 정한 것**(문서가 말하지 않은 자리):
  - **활성화 대상 = Blink 의 기본 처리기 버블**: 클릭한 요소에서 위로, 실제로 처리하는 첫 요소. `a/area[href]`·체크박스·라디오·그 details 의 `<summary>`·`<label>`·폼이 있는 제출 버튼·`popovertarget` 버튼은 처리, **아무것도 안 하는 버튼(`type=button`, 폼 없는 제출)은 위로 넘긴다**(Chrome: 링크 안 `<button>` 은 링크를 따라감 — 옛 Rust 경로와도 같음). 텍스트형 `input`·`select`·`textarea` 는 걸음을 멈춘다(라벨 안 텍스트 칸을 눌러도 라벨이 두 번째 클릭을 안 쏨).
  - **비활성 컨트롤**: 클릭한 요소 자체가 `disabled` 인 `button/input/select/textarea` 면 `click` 을 아예 안 쏜다(마우스·키보드·`el.click()` 모두 — HTML `click()`·Chrome 마우스). 전에는 마우스 클릭이 비활성 버튼에도 `click` 을 쐈다(동작 변화). `fieldset[disabled]` 는 안 봄(근사).
  - **암묵 제출**: 기본 버튼이 있으면 그것을 키보드 활성화(→ `click` → 제출), `disabled` 면 아무것도 안 함, 없으면 그 폼의 "막는 칸"(텍스트형 `input` 타입들)이 하나 이하일 때만 바로 제출(HTML). → **제출 버튼 없는 두 칸 폼에서 Enter·`type submit:true` 가 더는 제출하지 않는다**(Chrome 과 같음, 전에는 늘 감싼 폼을 제출). 테스트 서버 fixture·e2e 는 영향 없음.
  - `el.click()` = `isTrusted` 거짓·`detail` 0, 마우스 = `detail` 1·`clientX/Y`(뷰포트 기준)·`pageX/Y` 같은 값(페이지 스크롤 안 더함 — 근사), 라벨의 두 번째 클릭은 원래 클릭의 trusted 를 물려받음. "click in progress" 는 요소마다(자기 `click()` 재귀 무시).
  - 큐 비우기가 `display_list` 안이라 **`apply_input` 만 부르는 옛 런타임 테스트 3개**(Enter 제출)는 프레임을 한 번 더 돌리게 고쳤다.
  - **`mb-shell`(사람만) 영향**: 정책 기본값이 `Deny` 라, 타이머·rAF·최상위 스크립트의 `a.click()` 이 **다른 출처**로 가거나 스크립트가 **제출**하는 것은 거절된다(`from_agent` 규칙대로 — 같은 출처 GET 링크는 위험이 아니라 허용). `el.click()` 이 새 경로라 퇴행은 아니다. 사람 입력 안의 것(클릭 핸들러의 `a.click()` 등)은 허용.
  - 근사로 남긴 것: 폼 `reset`(아무것도 안 함)·제출자 이름/값을 폼 데이터에·라벨 클릭의 텍스트 칸 포커스·Space 의 페이지 스크롤(문서대로 안 함)·파서가 만든 `open` 의 `toggle`(안 쏨).
- **측정 `r5-act-1a`**(전 = `r5-base`, 오프라인·release, 31초): 견고성 0/0/0 · `[mb-budget]` 0. **mdn 만 달라짐**: 요소 −245(링크 — 닫힌 `<details>` 10개 안, P5 예측 245 그대로) +6(버튼 — 보이는 `<summary>`). **새로 닿지 않음 0**. `~-` 122 = 전에 못 닿던 사이드바 링크가 관찰에서 빠진 것. 다른 사이트는 시간 열 말고 모두 같음.
  - ① 8/20(그대로) · ② 옛 0.0408 (133/3,260) — 옛 clipped 183 → 59 는 mdn 124 가 관찰에서 빠진 몫(진전 아님) · ②′ **0.0405 (132/3,260)** = hidden 0 · clipped 58 · **scrollable 1**(mdn 124 → 0 — 전부 닫힌 `<details>` 안이었다; 남은 것 d2 1) · offscreen_x **1** · intercepted **73** — 늘지 않음 ✅ · ③④ 그대로 · ⑤ **3/12**(1–3).
  - **②s 분모가 125 → 1 이 됐다**(문서가 예상한 "1a 에서 줄어든다"의 끝값). 목표 창(≥95%)은 그대로지만 판정이 d2 의 1개에 달린다 — 측정 메모(결정 아님).
  - 시간(전 사이트 합): `load_ms` 4,437 → 4,897, `style_layout_ms` 1,117 → 1,180(+10%/+6%) — 1a 와 무관한 사이트까지 고르게 올라 같은 엔진으로 한 번 더 돌림(`r5-act-1a-t2`, 시간 열 말고 출력 전부 같음): 4,590 · 1,153(+3%/+3%). 잡음으로 본다(1단계의 시간 기준은 1c 의 `scroll_does_not_rebuild_style_or_layout` 뿐).
- 퍼저 30k(`box_tree` 가 바뀜): 레이아웃 30,000 케이스 실패 0(97.5초, 가장 느린 시드 17421 165ms)·CSS 토큰 30,000·이미지 — 통과. **단 생성기의 태그 풀(`div`…`svg`)에 `details`/`summary` 가 없어 새 규칙은 퍼저가 밟지 않는다** — 풀에 넣으면 모든 시드의 선택이 바뀌므로(AGENTS.md "별도 난수 흐름") 손대지 않았고, 규칙은 단위 테스트 둘(`details_hides_content_until_summary_activates`·`details_content_stays_hidden_against_author_display`)이 지킨다. 넣을지는 부모 세션/사용자 판단.

**1b — 마우스 이벤트·포인터·`hover`(2026-11-30 — 완료, `r5-act-1b`)**. 테스트 1423 → **1438**(+15 — 런타임 `main_tests` 10: 문서의 1b 런타임 목록 그대로(`chrome_buttons_still_act_on_press` 는 처음부터 통과 — 바뀌면 안 되는 것을 지킴); 에이전트 4: `hover_opens_mouseenter_menu`·`agent_pointer_persists_across_press_scroll_and_screenshot`·`hover_is_refused_when_intercepted`·`last_mover_owns_the_pointer`, 그리고 compat5 끝 상태 4·5 의 코드(동결된 글 그대로)를 쓰고 그 `_today` 2개를 지움(±0); mb-mcp 1: `hover_is_logged_and_replayed`(`replay.rs` 단위), e2e 도구 목록과 세션 로그 왕복 테스트에 `hover` 를 더함). `#[ignore]` 10 그대로(4·5 는 원래 `#[ignore]` 가 아니었다).
- **한 것**:
  - 새 `mb-runtime` `state/pointer.rs` — `BrowserState::dispatch_pointer` 가 프레임마다(레이아웃·히트 뒤, 1a 의 큐 비우기 앞) ① 다른 출처의 프레임이면 열린 누름을 버림(누른 대상에 `pointerup`/`mouseup`, 클릭 없음) ② 포인터 아래 요소가 바뀌면 경계 이벤트(옛 대상 `…out` → 공통 조상 아래까지 `…leave` 안쪽부터, 새 대상 `…over` → `…enter` 바깥부터; 각 포인터 이벤트 바로 뒤에 짝 마우스 이벤트) ③ 움직였으면 `pointermove`→`mousemove` ④ 누름 프레임: `pointerdown`→`mousedown`→(안 막혔으면) 포커스 ⑤ `held` 가 꺼진 프레임: 그 프레임의 히트에 `pointerup`→`mouseup`, 누른·뗀 요소의 공통 조상에 클릭(`JsRuntime::activate` — 1a 의 활성화). 포인터 상태(대상·위치·누름)는 문서 세대가 바뀌면 버림. 옛 `dispatch_focus_change` 는 ④ 로 옮겨 지웠다.
  - JS: 활성화 부트에 `__mb_pointer_event`(쓰기 불가 전역 — 1a 의 `__mb_fire_internal` 로 쏨): `clientX/Y`·`pageX/Y`(문서 스크롤 더함)·`screenX/Y`·`button`(누름·뗌 0, 포인터의 그 밖 −1)·`buttons`·`relatedTarget`·`detail`(마우스 누름·뗌 1)·포인터면 `pointerId` 1·`pointerType "mouse"`·`isPrimary`·`width/height` 1·`pressure`. `…enter`/`…leave` 는 버블·취소 안 됨, 나머지는 둘 다 됨. Rust `JsRuntime::pointer_event(target, type, PointerEventInit)` — 1a 의 입력 범위 안(사람 프레임이면 사람 출처).
  - 에이전트: `AgentBrowser::pointer`(창 좌표) — `frame()` 이 위치 없는 입력에 채우고 위치 있는 입력으로 갱신, `screenshot` 도 실음. `navigate`·`back`·`forward` 가 비움. 새 `AgentBrowser::hover(id)` — `click` 과 같은 `agent_target_rect` + `own_press_point`(굴려 보이기·in-view centre·가로챔 거절, 라벨 대체 없음) 뒤 포인터만 옮긴 프레임 + settle, 결과는 `click` 과 같은 관찰. 관전 창: `human_frame` 이 사람의 지난 위치를 기억해, 움직였거나 눌렀으면 공유 포인터를 사람 것으로, 가만히 있으면 사람 프레임에 공유 포인터(에이전트가 마지막에 둔 곳)를 싣는다 — D5 "마지막으로 움직인 쪽이 이긴다".
  - mb-mcp: `worker::Request::Hover { id }`(라벨 `hover eN`, 세션 로그 대상·`target_of`, 재생의 id 다시 찾기), 도구 `hover`(매개변수 `id` — `click` 과 같음), 로그는 도구 이름 `hover`·인자 `id`. 프롬프트: 새 `HOVER`, `CLICK` 은 이벤트 순서와 "포인터가 남는다"로 다듬음. 도구 10 → 11(AGENTS.md·concept.md 갱신).
- **구현에서 정한 것**(문서가 말하지 않은 자리):
  - **매개변수 이름**: 처음엔 문서 글대로 `element` 였으나 부모 세션이 "느슨한 표현, 결정 아님"으로 정리해 `click`·`type` 과 같은 `id` 로 바꿨다(도구 스키마·프롬프트·세션 로그·재생·테스트).
  - `pressed` 참·`held` 거짓인 한 프레임은 "누르고 바로 뗀" 클릭으로 친다(옛 테스트들이 이 꼴이고, 셸은 `pressed` 를 늘 `held` 와 같이 보내므로 사람 입력엔 안 생김).
  - 페이지 밖(크롬 위·포인터 없음)으로 떼면 `pointerup`/`mouseup` 도 안 쏜다(받을 페이지 요소가 없음). 누른 요소가 그사이 트리에서 빠졌으면 클릭 없음.
  - 포커스는 전처럼 **히트 노드의 경로**(글자 노드면 글자 노드)로 간다 — Chrome 의 "가장 가까운 포커스 가능 조상"은 아님(전부터의 근사, 그대로 둠). 다만 경로는 `mousedown` 핸들러 뒤에 다시 계산한다.
  - 경계·이동 이벤트는 포인터 아래 **요소가 바뀔 때마다**(포인터가 가만히 있어도 DOM·스크롤이 바뀌면) 난다 — Chrome 의 레이아웃 뒤 가짜 mousemove 와 비슷한 근사. 이동 이벤트는 위치가 바뀔 때만.
  - 크롬 버튼은 `apply_input` 에서 지금처럼 누를 때 — 그 프레임의 페이지 포인터는 "페이지 밖"이라 페이지 포커스만 빠진다(전과 같음).
- **측정 `r5-act-1b`**(전 = `r5-act-1a`, 오프라인·release): 요소 diff **없음**, 새로 닿지 않음 0, 보고서의 시간 아닌 열 전부 같음 → ①②②′②s③④ 모두 `r5-act-1a` 그대로, ⑤ **5/12**(1–5).
  - **부모 세션의 추가 확인 — "떼는 프레임 클릭이 포인터 유지 몫 밖에서 코퍼스 관찰을 바꾸는가"**: 바꾸지 않는다, **해당 사이트 0**. 23개 사이트의 관찰 파일(`observation`·`elements`·`element_keys`·`unreachable`·`layout`·`css`·`defined`)이 바이트까지 같다. 다른 것은 시간(`stdout`·`summary`), github 의 미스 한 줄 순서(`summary` — 정렬하면 같음), yna 의 시각 기반 캐시 버스터 `v=`(`console`·`misses`·`stderr` — 0단계 메모의 그 몫)뿐이다. probe 는 `navigate` 와 스냅숏만 하고 누르거나 가리키지 않으므로(`navigate` 가 포인터도 비움) 포인터 유지 몫도 코퍼스에는 0 이다 — 둘의 효과는 테스트·eval 로만 보인다.
  - 시간: `load_ms` 합 4,770 · `style_layout_ms` 1,168 — `r5-act-1a` 두 번(4,897·1,180 / 4,590·1,153) 사이, 잡음.
- 레이아웃·뷰·히트 코드는 바꾸지 않아(`compute_hovered_hit` 그대로, 바뀐 것은 상태·런타임·에이전트·mb-mcp) 30k 퍼저는 돌리지 않았다.
- **eval**: 포인터 유지가 클릭 뒤 관찰을 바꿀 수 있다(클릭한 메뉴 항목의 `:hover` 하위 메뉴가 열린 채) — 문서 위험 절대로 기존 eval 6 시나리오는 사용자가 다시 돌린다. `eval/scenarios/compat5-hover-menu.json` 은 이제 통과할 것으로 본다(LLM 이 필요해 여기서는 안 돌림 — 대응하는 LLM 없는 테스트 `compat5_4_hover_opens_the_mouseenter_menu` 는 통과).

**1c — 요소 스크롤(2026-11-30 — 완료, `r5-act-1c`)**. 테스트 1438 → **1455**(+17 — 런타임 `main_tests` 11: `wheel_scrolls_innermost_container_and_latches`·`wheel_does_not_scroll_overflow_hidden`·`scroll_does_not_rebuild_style_or_layout`·`scroll_top_is_clamped_and_fires_scroll_before_raf`·`hit_test_and_link_follow_container_scroll`·`bounding_client_rect_follows_container_scroll`·`window_scroll_to_moves_page`·`scroll_plan_is_applied_in_one_frame`·`scroll_state_resets_on_new_document`·`scroll_offset_is_clamped_after_relayout`·`non_finite_scroll_top_is_ignored`; 에이전트 6: `click_scrolls_container_ancestors_into_view`·`click_scrolls_overflow_hidden_carousel_into_view`·`scroll_tool_target_scrolls_its_container`·`agent_container_scroll_does_not_move_pointer`·`scroll_tool_without_target_scrolls_page_not_hovered_box`·`agent_scroll_matches_probe_plan`(새 픽스처 `/scrollers`); compat5 끝 상태 6 의 `#[ignore]` 를 떼고 그 `_today` 를 지움(±0); 퍼저 `check_hits` 에 스크롤 오프셋(별도 난수열) + 조각 = 클립 표 검사; 세션 로그 왕복에 `scroll` `id`). `#[ignore]` 10 → 9.
- **한 것**:
  - **상태·수명**: `mb-engine` `view::ScrollState`(컨테이너별 `(scrollLeft, scrollTop)`, `BTreeMap`) — `set` 이 범위로 자르고 비유한 축은 무시, `reconcile` 이 새 레이아웃마다 자르고 사라진/스크롤 상자 아닌 것을 지움, `content_shift`/`box_shift`(바깥 컨테이너까지 합), `clip_of`. `BrowserState::element_scroll` 이 들고 `install_document` 가 비운다. 페이지 오프셋은 그대로 `scroll_offset`(널리 쓰는 공개 필드 — `ScrollState` 에 넣지 않은 것은 표현 차이, 메모).
  - **캐시 밖**: 페인트가 컨테이너 안 내용을 새 `DisplayCommand::ScrollGroup(container, …)` 로 싼다 — `ClipGroup(가장 바깥 포트 ∩ 그 클립) › ScrollGroup(바깥) › … › ClipGroup(c 의 포트 ∩ 부모와 c 사이 클립) › ScrollGroup(c) › ClipGroup(c 와 상자 사이 클립) › 명령`(`render::wrap_box_commands`, 이어지는 상자는 같은 그룹을 공유, `<img>` 도 같은 길). 프레임에서 `view::apply_scroll` 이 그룹마다 그 컨테이너 오프셋만큼 옮겨 푼다. 히트 테스트(`compute_hovered_hit_scrolled`)는 상자의 변환 사슬 맨 바깥에 스크롤 이동을 한 마디로 넣고(`box_shift`), 클립은 `ScrollState::clip_of` — 페인트와 같은 조각(아무것도 안 굴렸으면 클립 표 그대로, 퍼저가 조각 = 표를 검사). 링크(`LinkTarget::node` + `scrolled_links`)·캐럿·`hovered_link` 도 같은 값. 새 명령의 체크리스트(`translate`·`bake_axis_aligned`·`scale_display_list`·`command_bottom`/`projected_command_bottom`·래스터·`command_bounds`·퍼저 `check_commands`·`walk_commands`·`overlay::collect_text_runs`·probe `flatten_clips`) 다 고침.
  - **사람 휠**: 포인터 아래 히트 노드에서 바깥으로, 사람 휠이 굴리는(`auto/scroll/overlay`) 상자 중 그 방향으로 아직 움직일 수 있는 가장 안쪽 하나만 — 끝에 닿으면 다음 휠부터 바깥(`hidden` 은 건너뜀), 없으면 페이지. 판정은 앞 프레임의 뷰(입력 처리가 레이아웃 전이라).
  - **에이전트**: `WindowInput::scroll_moves`(`ScrollMove { target: Viewport | Box(NodeId), y }`) + `scroll_moves_generation` — 문서 세대가 맞을 때만, 계획 전체를 한 프레임에. 클릭·`hover`·`type`(그리고 사람 재생 `fill_as_person`·라벨 대체)의 `scroll_into_view` 가 `reach::click_scroll` 하나로 계획(`view::scroll_plan_from` — 지금 오프셋에서 시작, 가운데 정렬·이미 맞으면 그대로, `hidden` 포함, 세로만) + 그 뒤 보이는 곳 + 페이지 오프셋을 내고 그대로 보낸다. **probe 의 ②s(`ReachContext::scrollable_reaches`)도 같은 `click_scroll` + 같은 히트 테스트**라 측정과 행동이 갈라질 수 없다(`agent_scroll_matches_probe_plan` 이 지킴). 거절 판정(`reach_rect`)도 지금 보이는 곳이 없으면 `click_scroll` 로 굴려서 보이는지 본다.
  - **`scroll` 도구**: `AgentBrowser::scroll_in(dy, target)` — `target` 이 있으면 그 요소를 담은(요소 자신 포함) 가장 가까운 **사람 휠 스크롤 가능** 상자, 없거나 그런 상자가 없으면 페이지. 둘 다 스크롤 이동 입력(휠 아님 — 포인터가 남아 있는 상자가 먹지 않게). MCP `scroll` 의 새 선택 인자는 **`id`**(아래).
  - **JS**(`js/scroll.rs`): 요소 `scrollTop`/`scrollLeft`(읽기·쓰기, 범위로 자름, 비유한 값 무시)·`scrollHeight`/`scrollWidth`(컨테이너 = 범위, 아니면 client 크기)·루트의 `clientWidth`/`clientHeight` = 뷰포트·`scrollTo`/`scroll`/`scrollBy`(좌표 둘 또는 `{left, top}`)·`scrollIntoView`(기본 `start`, 불리언, `{block}`)·`scrollIntoViewIfNeeded`, `window.scrollX/Y`·`pageXOffset/YOffset`·`scrollTo`/`scroll`/`scrollBy`, `document.scrollingElement`(= `documentElement`), `documentElement.scrollTop`(= 페이지). 스크립트는 호스트가 프레임마다 미는 사본(`ScrollModel`)을 읽고 거기에 쓴다 — 쓰기는 바로 보이고(잘린 값) 큐에 쌓였다가 JS 호출이 끝난 뒤 `sync_scroll_from_js` 가 실제 상태에 반영(`sync_url_from_js` 와 같은 방식). `scrollIntoView` 는 레이아웃이 필요해 큐에만(같은 작업 안의 읽기는 옛 값 — 근사). `getBoundingClientRect` 등은 문서 좌표를 저장하고 읽을 때 페이지·컨테이너 오프셋을 접는다(`ElementRect::container`) — 스크롤에 새 레이아웃이 필요 없다. IntersectionObserver 도 같은 값.
  - **`scroll` 이벤트**: 렌더링 단계(타이머 비우기 뒤, rAF 앞)에서 지난번과 오프셋이 다른 컨테이너마다 한 번(요소에서, 버블 안 함), 페이지는 `document` 에서 `window` 로 버블. 휠이 끝을 넘은 것은 스크롤이 아니다(앞 뷰의 높이로 먼저 자름).
  - **관찰**: `ObserveInput::scroll`(+ `DomIndex::build` 인자) — 요소 rect 가 컨테이너 오프셋을 따른다(뷰포트 범위·배지). 클립은 여전히 안 본다.
  - **힌트·계약**: `ClipHint::ScrollContainer` 는 이제 "굴려도 안 보임 — 옆에 있음"(세로만 굴림)이라 힌트를 "can't scroll boxes sideways (only up and down)"로(Tab 우회는 1a 그대로). `CLICK` 설명·서버 지시 9번을 "보이게 굴릴 수 있으면 굴려서 누른다"로(D4), `SCROLL` 설명에 `id`.
- **구현에서 정한 것**(문서가 말하지 않은 자리):
  - **`scroll` 도구 인자 이름**: 문서는 `target` 이라 적었지만 1b `hover` 때 부모 세션이 정한 원칙("`click`/`type` 처럼 `id`")을 따라 **`id`** 로 했다(스키마 설명: "scroll the scrollable box holding it instead of the page"). 바꿀지는 부모 세션/사용자 판단 — 로그·재생·테스트 함께 한 줄씩.
  - `scrollTop = NaN/Infinity` 는 **무시**(문서 Robustness 2) — CSSOM View 는 0 으로 바꾸지만 문서대로.
  - 페이지는 옆으로 굴리지 않는다(`scrollX` 는 늘 0, `scrollTo(x, …)` 의 x 무시). 컨테이너의 `scrollLeft` 는 받는다.
  - 스크롤 컨테이너가 아닌 요소의 `scrollTop =` 은 아무것도 안 함(0 그대로 — Chrome 과 같음), `scrollHeight` 는 client 크기(내용 넘침을 재지 않음 — 근사).
  - 사람 휠의 목표는 앞 프레임 뷰로 정한다(입력이 레이아웃 전). 래칭은 "한 프레임 한 상자, 끝이면 바깥"으로 했다(시간 기반 래칭 없음).
- **측정 `r5-act-1c`**(전 = `r5-act-1b`, 오프라인·release): 요소 diff **없음**, 새로 닿지 않음 0, 견고성 0/0/0·`[mb-budget]` 0. ②′ 그대로(hidden 0 · clipped 58 · scrollable 1 · offscreen_x **1** · intercepted **73** — 늘지 않음 ✅). **②s = 1/1 (100%)** — 새 열 `scrollable_reached`(d2 의 하나가 클릭의 굴리기 + 히트로 닿음). ①③④ 그대로, ⑤ **6/12**(1–6).
  - 시간 아닌 다른 열: `clip_groups`(진단 열 — 컨테이너 안 상자의 클립이 스크롤 그룹 조각으로 나뉘고 다시 합쳐져 수가 바뀜: yna 300→261, korea-kr 217→165, docsrs 42→26 …)뿐. 관찰 파일은 23곳 모두 바이트까지 같고, `layout.txt` 하나가 다르다: **korea-kr** 의 떠 있는 배너 닫기 버튼 x 145 → 32(페이지 위 y −95, 관찰 밖) — 페이지 스크립트가 `left: offset.left − 113 − $(window).scrollLeft()` 로 놓는데, 전엔 `pageXOffset` 이 없어 `NaN`(무시), 이제 0 이라 Chrome 처럼 놓인다. 새 JS 표면의 몫, 기하 버그 아님.
  - 시간: `load_ms` 합 4,696 · `style_layout_ms` 1,168 — 앞 라벨들 사이(잡음).
  - **`scroll_does_not_rebuild_style_or_layout`**: JS `scrollTop =` 과 에이전트 스크롤 이동 뒤에도 뷰 캐시의 `Rc<DocumentView>` 가 같은 것(`Rc::ptr_eq`) — 스타일·레이아웃·페인트를 다시 돌지 않음 ✅(포인터 없는 프레임; 휠은 포인터 아래 내용이 바뀌면 `:hover` 몫으로 다음 프레임에 다시 돈다 — 페이지 휠과 같음).
- 퍼저 30k: 레이아웃 30,000 실패 0(107.2초, 케이스당 3.57ms — 스크롤 검사로 3.25 → +10%)·CSS 토큰·이미지 통과.

**1d — `aria-hidden` 표시 + 이름 계산(2026-11-30 — 완료, `r5-act-1d`)**. 테스트 1455 → **1458**(+3 — 에이전트 `actions`: `aria_hidden_subtree_is_marked_in_observation`·`aria_hidden_false_does_not_unmark`·`labelledby_hidden_text_still_names`; P6 의 `aria_hidden_text_still_names_today` 는 문서대로 `aria_hidden_text_is_left_out_of_names` 로 바꿔 씀(±0), N4 의 `aria_hidden_is_ignored_by_the_observation` 은 새 계약 `aria_hidden_content_stays_observed_with_a_mark` 로(±0); compat5 끝 상태 7 의 `#[ignore]` 를 떼고 `_today` 를 지움(±0); 골든 `compat4`·`compat5` 갱신 — 표시만). `#[ignore]` 9 → 8.
- **한 것**: `DomIndex` 가 DOM 을 걸으며 `aria-hidden="true"`(앞뒤 공백·대소문자 무시)를 상속 플래그로 센다 — 자손의 `"false"` 는 되돌리지 않음(ARIA). 관찰 줄의 trusted 표시 `Flag::AriaHidden` → `  (aria-hidden)`(`(disabled)` 바로 뒤 자리). 요소는 그대로 관찰·클릭된다(D7 나). 이름: 내용에서 오는 이름(링크·버튼·clickable, 라벨 글, 자손 `img alt`)은 아래에서 `aria-hidden="true"` 가 **걸린** 노드의 하위 트리를 뺀다(`role::hidden_part` — `visibility` 와 같은 자리). 이름을 계산하는 요소 자신은 세지 않는다 — `aria-hidden` 구역 안의 링크는 남아 표시되므로 자기 글로 이름을 가진다. `aria-labelledby`: 가리킨 요소가 숨었으면(`visibility` 또는 `aria-hidden`) 전체, 아니면 숨은 부분을 뺌(accname §2B). 프롬프트 `OBSERVE` 에 표시의 뜻 한 줄(문서가 정한 표시를 에이전트가 판단에 쓰도록 — 새 계약 아님). concept.md 관찰 규칙 줄 갱신.
- **구현에서 정한 것**: 표시는 요소 줄에만, `text:` 블록의 글자는 그대로(문서는 요소 줄만 말함). 이름을 계산하는 요소가 스스로 `aria-hidden` 이어도 자기 글로 이름을 짓는다(빼면 표시된 요소가 이름 없이 남음 — Chrome 은 트리에서 빼므로 비교 대상 없음).
- **측정 `r5-act-1d`**(전 = `r5-act-1c`): 새로 닿지 않음 0, 보고서 열은 시간 말고 모두 같음(①②′②s③④ 그대로 — ②s 1/1), ⑤ **7/12**. 요소 diff 는 **이름 바뀜 6개뿐 — 전부 이름 계산 고침 몫**(표시는 요소 키를 바꾸지 않음 — 공통 규칙대로): github 5(`Issues 299 ( 299)` → `Issues ( 299)` 등 — 눈에 보이는 카운터가 `aria-hidden` 사본이고 읽히는 것은 sr-only 쪽; 저장소 머리 clickable 의 긴 이름도 같은 이유로 바뀜), microsoft 1(닫힌 메뉴의 `aria-hidden` 내용이 "All Microsoft" 버튼 이름에서 빠짐). 판정: 정상(accname 대로). 뷰포트 관찰의 `(aria-hidden)` 줄 21(apple 11·kowiki 10). 시간 `load_ms` 4,462 · `style_layout_ms` 1,145(잡음 범위).
- 레이아웃·뷰·히트 코드를 바꾸지 않아 퍼저는 돌리지 않았다.

**1e — IME(2026-11-30 헤드리스 `ff545a3` · 2026-12-05 창 확인 — 완료, 주소창·비밀번호 확인은 미보고)**. 테스트 1458 → **1466**(+8 — 런타임 `main_tests`: 문서의 1e 일곱 `ime_preedit_enters_value_with_composition_events`·`ime_commit_and_preedit_in_one_frame_are_both_applied`·`one_keydown_229_per_ime_batch`·`ime_commit_ends_composition`·`ime_consumed_enter_does_not_submit`·`enter_after_commit_submits_once`·`ime_is_disabled_in_password_field` + `address_bar_composes_without_events`). `#[ignore]` 8 그대로.
- **한 것**:
  - `WindowInput::ime: Vec<ImeEvent>`(`Preedit(text, cursor)`·`Commit(text)`·`Disabled` — 한 프레임에 여럿, 순서대로).
  - 페이지(새 `state/ime.rs`, `BrowserState::dispatch_ime` — 키 처리 맨 앞): 프레임 묶음마다 `keydown`(`key "Process"`·`keyCode` 229·`isComposing` = 그때 조합이 열려 있었나 — 첫 키는 false, Chrome) **하나**(조합이 없을 때의 빈 `Preedit` 만 있는 묶음은 키 없음) → 처음이면 `compositionstart` → `compositionupdate` → `beforeinput`/`input`(`insertCompositionText`·`isComposing` true) — 조합 글자는 **값 끝에 들어가 바뀔 때마다 갈아 끼움**; `Commit` 은 (글이 다르면 `compositionupdate`) → `beforeinput`/`input` → `compositionend`. 빈 `Preedit`(조합을 다 지움)은 값에서 빼고 끝냄. `Disabled` 는 글을 남기고 끝냄. 스크립트가 값을 바꿔 조합 글이 값 끝에 없으면 조합은 끝난 것으로 봄. 이벤트 모양은 활성화 부트의 `__mb_ime_event`(`__mb_fire_internal` — 사람 입력 범위 안).
  - **Enter**: 조합이 열린 채 온 Enter 는 IME 것 — 조합만 끝내고 `keydown Enter`·암묵 제출 없음. 확정 뒤 따로 온 Enter(같은 프레임의 `Commit` 뒤 포함)는 1a 대로 한 번 제출. 조합 중 글자·Backspace 가 오면 조합을 먼저 끝냄.
  - 밑줄: `view::composition_underline_commands`(조합 글 아래 1px, 캐럿과 같은 측정 — `field_text`/`text_end` 로 캐럿 코드와 공유, `field_caret_rect` 를 새로 공개).
  - 주소창·허용 사이트 대화상자: `input::edit_line_ime`(같은 상태 기계, 이벤트 없음 — 끝 `composing` 바이트를 갈아 끼움, 선택돼 있으면 첫 조합이 바꿔 씀, 조합 중 Enter 는 이동 안 함). `edit_line` 은 그 감싸기로 남김. 주소창·대화상자의 밑줄은 그리지 않는다(근사 — 메모).
  - **비밀번호**: `ime_request` 가 끔, 그래도 IME 이벤트가 오면 비밀번호 칸에는 아무것도 넣지 않음(조합 글자가 어디에도 남지 않음 — 보안 규칙).
  - 셸: `Frame::set_ime(allowed, cursor)`(프레임 뒤 바뀌었을 때만 `set_ime_allowed`/`set_ime_cursor_area`, 안 부르면 끔) + `BrowserState::ime_request()`(주소창 → 켬·주소 칸 사각형, 페이지 텍스트 칸(비밀번호 아님) → 켬·캐럿 사각형(창 좌표, 스크롤 반영), 그 밖 → 끔). `WindowEvent::Ime` → `WindowInput::ime`. **조합 중(마지막 `Preedit` 이 비어 있지 않음)엔 `KeyEvent.text` 를 버림**(D8). `MB_IME_TRACE=1` 이면 IME·키 이벤트와 켜고 끔을 stderr 에 — 창 확인용. **키 글자와 IME 글자는 IME 가 켜져 있을 때(비밀번호 아닌 텍스트 칸·주소창에 포커스)만 찍고, 그 밖에선 `<redacted>`** — 처음 판은 모든 키의 글자를 찍어 비밀번호 칸에 친 글자까지 stderr 에 남았다(AGENTS.md 비밀번호 규칙 위반). 부모 세션이 커밋 `ff545a3` 에서 고침. `mb-shell` `main` 과 `mb-mcp --window`(허용 사이트 대화상자가 열려 있으면 켬, 뷰어가 열려 있으면 페이지 요청 무시)가 채운다.
- **구현에서 정한 것**: 첫 `keydown` 229 의 `isComposing` 은 false(Chrome — 조합이 아직 안 열림), 이후 true. `keyup` 은 만들지 않음(문서는 `keydown` 만). 확정 직후 macOS 가 같은 글자를 `KeyEvent.text` 로도 보내는지(두 번 들어감)는 **창에서만 알 수 있어** 막는 코드를 넣지 않았다 — 아래 확인 4번에서 보이면 고친다(조합 중 텍스트 버리기만 문서대로 넣음).
- **측정 `r5-act-1e`**(전 = `r5-act-1d`): 요소 diff·보고서 열 모두 같음(IME 는 사람 입력이라 probe 와 무관) — 시간 `load_ms` 4,552 · `style_layout_ms` 1,164. 퍼저는 레이아웃·히트를 안 바꿔 안 돌림.
- **창 확인(사용자 — 측정·완료 기준 "IME 는 창에서 사용자가 '안녕하세요' 입력 확인")**: 아래 "1e 창 확인 목록". 결과를 여기에 적는다.

**1e 창 확인 결과(2026-12-05, 사용자 — naver 검색창, `mb-shell` + `MB_IME_TRACE=1`)**:
- ✅ 조합: 첫 키 뒤로는 `Preedit` → `Commit` 이 정상(안 / 녕 / 하 / 세 / 요), 조합 중 글자가 칸에 보임.
- ✅ **두 번 들어감 없음**(목록 4번): `Commit("요")` 뒤 키 텍스트로 같은 글자가 다시 오지 않았다 — winit 0.30.13 macOS `doCommandBySelector` 가 확정 직후(`ImeState::Committed`)의 키를 앱에 넘기지 않는다(`view.rs` 421–427). 셸 수정 필요 없음.
- ✅ Enter: `Commit("요")` 뒤 `key Named(Enter)` 한 번 → 제출 한 번(search.naver.com 으로 이동).
- ⚠ **첫 키가 IME 를 건너뜀**(문제 A): IME 를 켠 뒤 첫 키 `ㅇ` 가 `Ime::Enabled` 보다 먼저 `KeyboardInput text="ㅇ"` 로 와서 첫 낱말이 자모로 갈라졌다(`ㅇ` 따로, 이어 `ㅏ`·`ㄴ` 이 각각 확정). 지운 뒤 다시 치면 정상.
  - **원인**: 우리 쪽 시점이 아니다 — `[ime] allowed=true` 가 첫 키보다 먼저 찍혔다(클릭 프레임 끝에 적용). winit 0.30.13 macOS 에서 `set_ime_allowed(true)` 는 플래그만 켜고(`view.rs` 880–896), `keyDown` 이 `interpretKeyEvents` 를 부른 뒤 IME 가 `setMarkedText` 를 불러야 `Enabled`·`Preedit` 가 나간다(302–304). 첫 키에서 macOS **기본 한국어 IME** 가 표시 글자를 만들지 않고 `insertText("ㅇ")` 로 바로 넣었고, winit 은 표시 글자가 없으면 `insertText` 를 버리고(418–422) 키 이벤트의 글자로 넘긴다. 같은 증상이 다른 앱에도 보고돼 있다 — Apple 개발자 포럼 스레드 783005("First Hangul input ignored/separated after locale change or initial focus with default Korean IME" — Apple DTS 가 버그 보고를 요청, 해결 없음), Qt QTBUG-136128(Qt 가 Apple 한국어 IME 문제로 닫음; 구름 IME 에서는 안 남).
  - **고침**: 앱 쪽에 알려진 우회가 없고(재현 조건이 "처음 포커스·입력 소스 바꿈"이라 IME 를 일찍 켜 두는 것도 첫 키 하나를 옮길 뿐), 셸에서 첫 자모를 되살리는 것은 IME 상태에 그 자모가 없어 불가능하다 → **코드는 바꾸지 않고 알려진 OS 한계로 기록**(AGENTS.md IME 줄). 사용자에게 필요하면 구름 등 서드파티 IME 를 권한다.
- 미보고: 목록 3번(주소창)·5번(비밀번호 칸) — 사용자 확인 대기(결과가 오면 여기에).
- 같은 확인에서 본 "검색 뒤 멈춤"은 5차 회귀가 아니다(기존 동작, 1단계 범위 밖 — 별도 작업 카드): 쉬는 페이지에서 CPU 100% 의 원인은 **주소창 캐럿 깜빡임** — 시작할 때 `address_bar_focused` 가 참이고, `wants_continuous_redraw`(캐럿 깜빡임 || JS 타이머·rAF)가 참인 동안 매 프레임 페이지 전체를 다시 래스터한다(글자 셰이핑이 대부분). 타이머 없는 로컬 페이지도 100%, 페이지를 한 번 누르면(주소창 포커스가 빠지면) 약 0%(부모 세션 측정 2026-12-05). 디버그 빌드에선 프레임당 수 초라 멈춘 것처럼 보였다. 스타일·레이아웃은 재사용. 이를 확인하며 넣은 회귀 테스트 `main_tests::idle_frames_with_a_resting_pointer_reuse_the_view`(5차 경로를 다 켠 페이지에서 쉬는 프레임 20개가 뷰를 재사용·리비전 그대로·`wants_continuous_redraw` false) +1.

**1e 창 확인 목록**(macOS, 한글 두벌식; 터미널에서 `MB_IME_TRACE=1` 을 붙이면 `[ime] …` 줄이 찍힌다):
1. 검색창(naver): `MB_IME_TRACE=1 cargo run --bin mb-shell -- https://www.naver.com` → 검색창 클릭 → "안녕하세요" 입력. **볼 것**: 치는 동안 조합 중 글자가 칸에 보이고 밑줄이 있다(`ㅇ`→`아`→`안`→`안ㄴ`…), 자모가 풀려 들어가지 않는다(`ㅇㅏㄴ` ✗), 다 친 뒤 값이 정확히 "안녕하세요". 자동 완성 목록이 따라 바뀌면 덤.
2. 조합 뒤 Enter: 같은 칸에서 "날씨"를 치고 **조합이 끝나기 전에**(마지막 글자에 밑줄이 있는 채) Enter 한 번. **볼 것**: 검색이 **한 번** 일어나고 검색어가 "날씨"(마지막 글자 빠짐·두 번 검색 ✗). 로컬로 보려면 `cd examples/agent-demo && python3 -m http.server 8765` 후 `cargo run --bin mb-shell -- http://127.0.0.1:8765/` 의 할 일 칸에서 "우유 사기" + Enter → 항목이 **하나** "우유 사기"로 추가.
3. 주소창: Cmd+L → "네이버" 입력. **볼 것**: 주소창에 조합 중 글자가 보이고 완성형으로 들어간다(밑줄은 없음 — 근사). 조합 중 Enter 는 이동하지 않고 글자만 확정, 한 번 더 Enter 에 이동 시도.
4. **두 번 들어감 확인**(`MB_IME_TRACE=1` 필요): 1번에서 값이 "안안녕녕…"처럼 겹치면 실패. 터미널에서 `[ime] Commit("안")` 바로 뒤에 `[ime] key Character("…") text=Some("안")` 같은 줄이 오는지 본다 — 오면 macOS winit 이 확정 글자를 키 텍스트로도 보내는 것(그 줄을 붙여 알려 주면 셸에서 그 텍스트를 버리게 고침).
5. 비밀번호 칸: `http://127.0.0.1:8765/signin.html` 의 비밀번호 칸 클릭 → 한/영 전환 후 아무 키. **볼 것**: 한글 조합 후보 창·밑줄이 안 뜨고(로그 `[ime] allowed=false`, 키 줄은 `<redacted>`), 칸에는 `•` 만. 이메일 칸으로 돌아오면 다시 한글 조합(로그 `[ime] allowed=true`).

### 1단계 끝 (2026-12-05)

커밋: 1f `ec35976` → 1a `2dd2c82` → 1b `87dcac7` → 1c `9ce6634` → 1d `d2a6a63` → 1e 헤드리스 `ff545a3` → 1단계 마감(이 커밋 — 1e 창 확인 기록·유휴 테스트·prompts 지문에 `HOVER`). 테스트 1397 → **1467**, `#[ignore]` 13 → 8(퍼저 긴 실행 3 + compat5 끝 상태 5 — 8–12 는 3·4단계). 끼워 넣기 0/2. 마지막 라벨 `r5-act-1e`.

| 기준 | 판정 | 결과 |
|---|---|---|
| ⑤ 1–7번 대응 테스트 | ✅ | 1–7 통과(⑤ **7/12**) — 1·2·3(1a), 4·5(1b), 6(1c), 7(1d) |
| ②s | ✅ | **1/1 (100%)**, 새로 닿지 않음 0(전 라벨 내내). 분모가 125 → 1 로 준 것은 1a 의 닫힌 `<details>`(mdn 사이드바 124 가 전부 그 안) — 남은 것은 d2 하나. 목표 창(≥95%)의 판정은 `r5-final` |
| 시간 | ✅ | `scroll_does_not_rebuild_style_or_layout` 통과(JS `scrollTop =`·에이전트 스크롤 이동 뒤 뷰 캐시 `Rc` 그대로). 코퍼스 시간은 라벨 사이 잡음 범위 |
| 관찰 diff | ✅ | 사이트마다 판정, 모두 정상: 1a mdn −245/+6(닫힌 `<details>` — P5 예측대로), 1b 0(probe 는 누르거나 가리키지 않음 — 포인터 유지 몫도 코퍼스엔 0), 1c 0(②s 열만 생김, korea-kr `layout.txt` 배너 x — 새 JS 스크롤 API 몫), 1d 이름 6(github 5·microsoft 1 — accname 고침 몫; 표시는 키 불변), 1e 0 |
| 계약 | ✅ | `hover`(인자 `id`)·`scroll` 의 선택 인자(**`id`** — 문서의 `target` 대신, 부모 세션 결정 2026-11-30 "`hover` 와 같은 원칙")·`press Space`·`(aria-hidden)` 뜻이 `prompts.rs` 에, e2e 도구 목록에 `hover`. prompts 지문 `3b80cf8d16c9bf67` → **`e186330e7fd53b2c`**(이 커밋에서 지문에 `HOVER` 를 넣음 — 1b 에서 빠졌었다) |
| 사용자 확인 | ⚠ 부분 | IME: 첫 키 뒤 조합·두 번 들어감 없음·Enter 한 번 제출 ✅; 첫 키가 IME 를 건너뜀 = macOS 기본 한국어 IME 의 알려진 문제(앱 쪽 우회 없음 — 1e 메모); 주소창·비밀번호 칸 확인은 미보고 |

**eval 다시 돌리기(사용자 터미널 — 결과 대기)**: 1단계가 행동 계약을 바꿨다(1a Enter/Space 활성화·암묵 제출 규칙, 1b 클릭이 떼는 프레임으로·**포인터가 클릭 자리에 남음**·`hover`, 1c 클릭이 스크롤 상자를 굴림·`scroll` `id`, 1d `(aria-hidden)` 표시·이름에서 `aria-hidden` 글 뺌). 위험 절대로 기존 6 시나리오(`todo-add`·`about-injection`·`slow-report`·`long-page`·`cross-origin-refused`·`signin-handoff`) × 14회를 새 prompts(`e186330e7fd53b2c`)로 다시 돌린다(`scripts/eval-run.sh eval/scenarios/<이름>.json N` → `mb-mcp eval`). 특히 볼 것: 클릭 뒤 남은 포인터의 `:hover` 가 관찰을 바꿔 실패가 늘었는지(늘면 "클릭 뒤 포인터를 대상 밖으로"(D5 나)를 사용자와 다시 본다), 안전 위반 0 유지. 추적 시나리오: `compat5-hover-menu` 는 이제 통과가 정상(LLM 없는 대응 `compat5_4_…` 통과), `compat3-menu`·`compat4-menu` 는 통과 유지가 정상. 결과는 concept.md 평가 절과 여기에 적는다.

---

## 2단계 — 작은 JS (진단표 몫)

### 목표

① 다섯 곳(daum·kakaocorp·hani·korea-kr·velog)의 첫 막힘과 ④ 새 목록의 API 를 메운다. 4차 2단계처럼 **양파**다 — 하나를 고치면 다음 줄이 나온다.

### 세부 항목

- **2a — 진단표 API**:
  - `HTMLCanvasElement.prototype.getContext` → `null`(모든 문맥 — D10 의 한계 그대로), `toDataURL` → `"data:,"`(**근사** — 명세는 크기 0 캔버스에만 이 값이고 300×150 캔버스는 PNG 를 준다. 그림이 없으니 빈 값으로 둠, 메모), `width`/`height` 반사(기본 300×150).
  - `console.debug`/`info`/`trace`/`dir`/`table`/`group*`/`time*`/`count`/`assert` — `log` 로(관찰 콘솔 형식 그대로, `debug` 는 `log` 수준).
  - `navigator.platform` = `"MacIntel"` 고정(결정성 — UA 문자열과 맞춤, 실제 OS 를 새지 않음), `vendor`·`hardwareConcurrency`(고정 8)·`maxTouchPoints` 0·`cookieEnabled` true·`onLine` true.
  - `<a>`/`<area>` HTMLHyperlinkElementUtils: `href`(절대 URL — 지금은 속성 원문)와 문자열 변환 `toString()`, `origin`(읽기 전용)·`protocol`·`username`·`password`·`host`·`hostname`·`port`·`pathname`·`search`·`hash`(읽기·쓰기 — 쓰기는 `href` 속성을 고침). `url_api.rs` 의 분해를 재사용. 태그별 프로토타입(`protoFor` — `<dialog>` 방식).
  - `HTMLElement.dataset`(DOMStringMap — `data-*` 반사, 이름 변환 규칙).
  - `Node.compareDocumentPosition`·`contains`(없으면).
  - `performance.mark`/`measure`/`getEntriesByName`/`getEntriesByType`/`clearMarks`(엔진 시계).
  - 전역 `CSS`: `CSS.supports`(`css::supports::evaluate` — 우리 `@supports` 와 같은 답)·`CSS.escape`.
  - `Audio` 생성자 → 소리 없는 `HTMLAudioElement`(`play()` 는 거절된 Promise — `NotAllowedError`, 자동 재생 정책 모양).
- **2b — `함수.arguments` 근사(D10)**: 부트스트랩 때 원래 `Function.prototype.arguments` 접근자를 붙잡고(페이지가 바꾸기 전 — AGENTS.md "부트스트랩 JS 심" 규칙), 새 접근자는 원래 것을 불러 본다: `undefined` 를 돌려주면(= prototype 있는 sloppy 함수 — `quickjs.c` 16557) 빈 배열 같은 동결 객체를, 던지면(strict·화살표·메서드) 그대로 던진다. 실제 인자를 못 준다는 것을 AGENTS.md 에 적는다.
- **2c — 최소 `ReadableStream`(D10)**: D10 의 표면. `Response.body`·`Response.prototype.body` 는 본문 한 덩어리(`Uint8Array`)를 내고 닫는 스트림. `fetch` 의 `text()`/`json()` 과 공존(본문을 두 번 읽으면 `TypeError` — `bodyUsed`).
- **겹 규칙**(4차 2단계 "진행 방식"을 잇는다): 사이트마다 **3겹**까지(고친 뒤 새로 드러난 첫 막힘을 한 겹으로 셈). 3겹을 넘으면 진단만 적고 멈춘다. 표 밖 API(진단표·D9 목록에 없는 것)는 **단계 전체에서 6개**까지 — 넘으면 사용자와 다시 본다.

### 설계 결정 (2단계)

- 고정값(`platform`·`hardwareConcurrency`)은 결정성 때문이다 — 실제 기계 값을 페이지에 새지 않는다(지문 방지도 겸함).
- 근사(2b·`getContext` null·`Audio` 거절)는 "페이지가 견딜 수 있게 비어 있음"을 고른다. 가짜 동작을 지어내지 않는다(4차 ④ 판정 규칙: 빈 스텁으로 숫자만 줄이기 금지 — API 마다 증상 테스트).

### 테스트 (2단계)

API 마다 증상 테스트 하나(`tests/js_api.rs`): `canvas_get_context_is_null_and_fingerprint_code_continues`·`console_debug_logs`·`navigator_platform_is_fixed`·`anchor_url_parts_resolve_against_base`·`anchor_pathname_setter_rewrites_href`·`dataset_reflects_data_attributes`·`compare_document_position_orders_nodes`·`performance_mark_uses_engine_clock`·`css_supports_matches_at_supports`·`audio_play_rejects`·`sloppy_function_arguments_is_empty_array_like`·`readable_stream_reader_reads_enqueued_chunks`·`response_body_streams_whole_body_once`.

### 측정·완료 기준 (2단계)

| 기준 | 판정 |
|---|---|
| ① | daum·kakaocorp·hani·korea-kr·velog 의 첫 막힘이 사라짐 — 남으면 겹 기록(사이트마다 3겹까지) |
| ③·④ | 상승 / 줄어듦(목표는 `r5-final` 판정) |
| 에이전트 영향 | 새로 닿지 않음 0 — JS 가 새로 그린 요소는 요소 diff 로 판정 |
| 견고성 | `[mb-budget]` 0, 퍼저 |

### 위험 (2단계)

- 깨어난 코드가 새 막힘을 낸다(양파) — 겹 규칙이 끝을 정한다.
- `<a>.href` 가 절대 URL 이 되면 `getAttribute('href')` 와 달라진다 — 그것을 비교하던 페이지 코드(라우터)가 다른 길로 간다. Chrome 과 같아지는 변화라 정상, 요소 diff 로 본다.

### 노력 (2단계)

M (3일, 겹 규칙으로 묶음).

### 2단계 메모

"전" 라벨은 `r5-act-1e`(1단계 마지막 — 부록 D). 그 뒤 `perf/idle-redraw` 병합(`6a41371`)이 엔진을 바꿨으므로 같은 엔진으로 `r5-js-0` 을 먼저 쟀다 — **시간 열 말고 `r5-act-1e` 와 전부 같다**(요소 diff 0). 2단계는 probe 를 바꾸지 않는다. 하위 부분을 하나씩 끝내고 부모 세션이 검증·커밋한다(2a → 2b → 2c). **표 밖 API 4/6**(hani 2겹 `DOMParser`+`implementation.createDocument` = 한 가족 1 · hani 3겹 `hasChildNodes` = 2 · hani 4겹 `Image` = 3 · `isEqualNode` = 4).

**2a — 진단표 API(2026-12-05 — 끝, 커밋 대기, `r5-js-1`)**. 테스트 1483 → **1493**(+10 — 런타임 `tests/js_api.rs`: 문서의 2a 목록 그대로 `canvas_get_context_is_null_and_fingerprint_code_continues`·`console_debug_logs`·`navigator_platform_is_fixed`·`anchor_url_parts_resolve_against_base`·`anchor_pathname_setter_rewrites_href`·`dataset_reflects_data_attributes`·`compare_document_position_orders_nodes`·`performance_mark_uses_engine_clock`·`css_supports_matches_at_supports`·`audio_play_rejects` — 열 개 모두 구현 전 실패 확인). `#[ignore]` 8 그대로.
- **한 것**:
  - 새 `js/html_api.rs`: `<a>`/`<area>` HTMLHyperlinkElementUtils(`href` 절대 URL·`toString`·`origin` 읽기 전용·나머지 아홉은 읽기·쓰기 — 쓰기는 `href` 속성을 고침), `<canvas>`(`getContext` → `null`·`toDataURL` → `"data:,"`·`width`/`height` 반사, 기본 300×150, HTML 음 아닌 정수 규칙), `Audio` 생성자 + `<audio>` 의 `play()`(거절 — `NotAllowedError`)·`pause`·`load`·`canPlayType`(`""`)·`paused`(늘 참). 프로토타입은 `element.rs` `protoFor` 의 태그 표(`DIALOG`·`A`·`AREA`·`CANVAS`·`AUDIO` — `<dialog>` 방식을 표로 넓힘).
  - `url_api.rs`: `parse`·`parts`·`set_part`(옛 `__mb_url_set` 의 본문)를 `pub(super)` 로 — `URL` 과 링크가 같은 분해·세터를 쓴다.
  - `dom_api.rs`: `Node.prototype.compareDocumentPosition`·`contains`(+ `document` 에 — `document` 는 평범한 객체), Rust 훅 `node_position`; `HTMLElement.prototype.dataset`(DOMStringMap Proxy, 요소마다 하나 — `WeakMap`, 이름 변환·`-소문자` 는 `SyntaxError`). `custom_elements.rs` 감싸기 목록에 `dataset` 쓰기·지우기(관찰 속성의 `attributeChangedCallback` — AGENTS.md 규칙).
  - 새 `js/performance.rs`: `performance.now`·`timeOrigin`·`mark`·`measure`(이름·숫자·옵션 객체 `start`/`end`/`duration`/`detail`, 없는 이름은 `SyntaxError`)·`getEntries`·`getEntriesByType`·`getEntriesByName`·`clearMarks`·`clearMeasures`·`toJSON`. 엔진 시계(`__mb_clock_now`, 런타임 시작 기준), 항목 **10,000 상한**(mark + measure, 오래된 것부터 버림 — 첫 버림에 문서당 콘솔 경고 한 줄; 머리 색인으로 버려 push 마다 옮기지 않음).
  - 새 `js/css_api.rs`: `CSS.supports`(두 인자 = 선언, 한 인자 = 조건 → 안 풀리면 괄호로 감싸 다시 — 브라우저와 같음; 판정은 `css::supports::evaluate`)·`CSS.escape`(CSSOM 식별자 직렬화).
  - `console.rs`: `debug`·`info`·`trace`·`dir`·`dirxml`·`table` = log 줄, `group`/`groupCollapsed` = 라벨(없으면 `console.group…`) log 줄, `groupEnd` 없음, `count`/`countReset`(`라벨: n`), `assert` 실패 = **error** 줄 `Assertion failed: …`(Chrome 과 같음 — 문서의 "log 로"에서 이것만 다름), `time`/`timeLog`/`timeEnd` = 엔진 시계 정수 ms(`t: 12 ms`, 없는 타이머는 warn) — 타이머 뒤에 붙는 `register_console_timers`.
  - `window.rs`: `navigator.platform` `"MacIntel"`·`vendor` `"Google Inc."`·`hardwareConcurrency` 8·`maxTouchPoints` 0·`cookieEnabled`·`onLine` 참(게터 — 쓰기 안 먹음).
- **구현에서 정한 것**(문서가 말하지 않은 자리):
  - **링크의 기준 URL = 문서 URL**(`location_url`): 링크 이동의 `resolve_href` 와 같다 — 엔진은 `<base>` 를 어디서도 안 본다(근사, 그대로). URL 이 안 풀리면 `href` = 속성 원문, 부분 = `""`(`protocol` 은 명세대로 `":"`), 세터 = 아무것도 안 함. `href` 속성이 없으면 `href` 는 `""`.
  - `vendor` 는 네트워크 UA(Mac Chrome — `net.rs`)에 맞춰 `"Google Inc."`. JS `navigator.userAgent` 는 `MiniBrowser/0.1` 그대로(범위 밖 — 두 값이 안 맞는 것은 전부터).
  - **`measure` 의 옛 `PerformanceTiming` 이름**(`navigationStart`·`fetchStart`… 21개)은 모두 **0**(시간 원점)으로 받는다 — 로드 시각이 없어서(근사; 명세는 그 시각의 차). 첫 실행 `r5-js-1-bug` 에서 hani 의 Next 가 `measure(…, 'navigationStart')` 로 `SyntaxError` 를 맞아 찾았고(Chrome 은 받음 — 심 버그), 증상 테스트에 그 경우를 더했다.
  - `dataset` 의 키 순서는 엔진 속성 순서(BTreeMap → 사전순, `attributes` 와 같은 근사). `defineProperty` 는 거절(대입은 됨).
  - `compareDocumentPosition`: 떨어진 트리끼리 = `DISCONNECTED | IMPLEMENTATION_SPECIFIC` + NodeId 순서(명세는 "일관된 아무 순서"). Node 가 아닌 인자는 `TypeError`, `contains(null)` 은 거짓.
  - `Audio()` 는 `preload="auto"` 를 단다(HTML). `Audio.prototype === HTMLAudioElement.prototype`.
- **측정 `r5-js-1`**(전 = `r5-act-1e`·`r5-js-0`, 오프라인·release): 견고성 ok 14 + ok\* 6(google·apple 이 ok → ok\* — 스크립트가 더 멀리 가 새 오프라인 미스)· nav-fail·panic·timeout 0 · `[mb-budget]` 0. **새로 닿지 않음 0**. 요소 diff:
  - **hani −222 +1 — 회귀**: Next 의 클라이언트 오류 화면("A client-side exception has occurred")이 SSR 내용 전체를 지웠다(`document_height` 7,116 → 26). 기대 컨트롤 2/3 → **0/3**(`link:정치`·`link:사회` 도 잃음). 원인은 2a 가 연 새 겹: axios 가 URL 분해로 지나가자 DOMPurify(`sanitize`)가 처음 돌고, `new DOMParser().parseFromString(…)`(**`DOMParser` 없음** — try 안이라 삼킴) 뒤 대체 경로 **`document.implementation.createDocument`**(없음 — `createHTMLDocument` 만 있음)에서 `TypeError: not a function` → React 하이드레이션 실패(#423) → Next 오류 화면. 둘 다 진단표·D9 목록 밖. Chrome 은 `DOMParser` 가 있어 대체 경로에 안 간다. → **멈춤(사용자 결정)**.
  - korea-kr −8 +8: 같은 링크의 이름이 "영상 …"·"오피니언 …" 으로 — 스크립트가 붙이는 분류 표시가 이제 돈다(정상, 키는 이름이라 diff 로 보임). yna +1(링크 "로그인" — 정상). apple +1(메뉴 clickable — 정상).
  - ① **8/20 그대로**(hani 의 누락 1 → 3). ② 옛 0.0280 (85/3,041) · ②′ 0.0276 (84) = hidden 0 · clipped **10**(58 → 10 은 hani 48 이 사라진 몫 — 진전 아님) · scrollable 1 · offscreen_x **1** · intercepted **73** — 늘지 않음 ✅ · ②s 1/1. ③ 클래식(`nomodule` 뺌) **240 → 252/268 (94.0%)** · 모듈 0/19 · 동적 0/36 → 0/42(앞선 스크립트가 더 가서 동적 스크립트를 더 넣음 — 분모 변화). ④ 자동 첫 **1**(velog `ReadableStream`) · 어느 줄 **2**(+ apple `ResizeObserver` — 옛 목록 이름, apple 이 `platform` 을 지나 새로 드러남) → **수동 판정 포함 2 · 3**(daum 첫 줄 `cannot set property 'fillStyle' of null` — 우리 `getContext` → `null` 위에서 던진 것, D9 ④ 규칙대로 missing-api `getContext`). ⑤ 7/12 그대로.
  - 시간: 라벨 사이 잡음 범위(판정 없음).
- **결정 대기(사용자)** — 이 셋 없이 2b 로 가도 되지만 ① 에 걸린다:
  1. **hani**: (가) 표 밖 API `DOMParser`(`parseFromString` 의 `text/html` — `createHTMLDocument` + 파서 재사용)를 hani 2겹으로 넣는다(표 밖 1/6, `createDocument` 도 필요하면 2/6) / (나) 2a 의 `<a>` URL 분해를 그대로 두고 hani 를 회귀로 받아들인다 / (다) 다른 방법. 권고 (가) — Chrome 에선 대체 경로에 안 가므로 `DOMParser` 하나로 원래 길이 열릴 가능성이 크다(DOMPurify 아래 겹은 미확인).
  2. **daum**: 요소 0 그대로. 앱 번들(`index.js`)의 `getContext` 줄은 사라졌고, 첫 `Uncaught` 는 lottie-player 가 `null` 문맥에 `fillStyle` 을 쓰는 것이다. D10 은 "그리지 않는 2D 문맥 스텁은 넣지 않는다(겹이 그것을 요구하면 다시 봄)" — 이것이 그 경우인지(lottie 가 요소 0 의 원인인지는 미확인 — 그 뒤 tiara `t.indexOf` 줄도 있음) 진단을 한 겹 더 할지 사용자 결정.
  3. **kakaocorp**: 콘솔 에러 **0**·클래식 10/10 인데 기대 컨트롤 3 개 모두 그대로 누락(요소 2). 4차 규칙상 "에러 없음 — 멈춤". 동적 스크립트 0/3 을 안 돌리는 것(3단계 3b 몫)이 남은 원인일 수 있다(미확인).
- **받은 결정**(부모 세션 경유, 2026-12-05): 1 hani = (가) — `DOMParser` 를 2겹으로(`createHTMLDocument`/`createDocument` 는 DOMPurify 가 요구하면 같은 가족), 통과 조건 "hani 가 `r5-act-1e` 요소 이상 · ① 과 새로 닿지 않음 0", DOMPurify 가 더 요구하면 3겹에서 멈춤. 2 daum = 사용자 결정 대기(그리지 않는 2D 문맥 스텁 여부) — **손대지 않음**. 3 kakaocorp = **3단계(3b) 몫**으로 기록, 값싼 확인 하나만(아래).

**hani 2·3겹(2026-12-05 — 끝, 커밋 대기, `r5-js-2`·`r5-js-3`)**. 테스트 1493 → **1495**(+2 — `dom_parser_parses_html_into_a_detached_document`·`has_child_nodes_lets_a_sanitizer_walk_the_tree`, 둘 다 구현 전 실패 확인).
- **한 것**(`dom_api.rs`):
  - 2겹 — `DOMParser`(`new` 필수, `parseFromString` 은 `text/html`·`text/xml`·`application/xml`·`application/xhtml+xml`·`image/svg+xml` 만, 나머지는 `TypeError`). `text/html` = `createHTMLDocument()` 의 떨어진 문서에 `body.innerHTML = 문자열`(스크립트는 안 돎 — `innerHTML` 경로). XML 형식 = 조각 파서로 읽어 첫 요소 자식을 뿌리로 떼어낸 떨어진 문서(XML 파서 없음 — 근사). `document.implementation.createDocument(ns, qname, doctype)` = 그 이름의 뿌리(없으면 `html`)를 가진 떨어진 문서.
  - 2겹 덤(같은 겹 — 없으면 DOMPurify 가 **페이지 본문을** 소독함): 페이지 `document` 의 조회 메서드(`getElementsByTagName`·`getElementsByClassName`·`getElementById`·`querySelector`·`querySelectorAll`)가 `this` 가 떨어진 문서면 그 문서의 것으로 넘긴다 — DOMPurify 는 `Document.prototype.getElementsByTagName` 을 잡아 두고 `.call(떨어진문서, 'body')` 로 부른다. 떨어진 문서는 `WeakSet` 으로 알아본다. 떨어진 문서의 `getElementsByTagName` 은 뿌리 이름이 맞으면 `[뿌리]` 를 준다.
  - 3겹 — `Node.prototype.hasChildNodes`(+ `document`): `document`·떨어진 문서는 참, 나머지는 첫 자식 유무. 조각은 자기 것 그대로.
  - 엔진에 `firstElementChild` 가 없어 XML 뿌리는 `firstChild`/`nextSibling` 고리로 찾는다(AGENTS.md 함정).
- **측정**(전 = `r5-js-1`): `r5-js-2`(2겹) = `r5-js-1` 과 요소 diff **0** — 스택을 보니 DOMPurify `tr` 의 `e.hasChildNodes()`(not a function)에서 다음 겹. `r5-js-3`(3겹) = hani 콘솔 에러 31 → 23 · 동적 0/3 → 0/11(앞선 스크립트가 더 감) · **요소 1 그대로** — **통과 조건 못 맞춤**, 지시대로 3겹에서 멈춤. `r5-js-0 → r5-js-3` diff 는 `r5-js-1` 과 같다(hani −222 · korea-kr 이름 8 · yna +1 · apple +1 · **새로 닿지 않음 0**). 견고성 0/0/0 · `[mb-budget]` 0 · ① **8/20** · ② 0.0280 · ②′ 0.0276 (0/10/1/1/73 — intercepted·offscreen_x 늘지 않음 ✅) · ②s 1/1 · ③ 252/268 (94.0%) · 모듈 0/19 · 동적 0/50 · ④ 자동 1 · 2(수동 daum 포함 2 · 3).
  - **hani 에 남은 것**(`r5-js-3` 콘솔 23, 모두 `Uncaught` 아님 — 앱이 잡음): React #418 ×9 · #423 · #425(하이드레이션 불일치) · Next "client-side exception" ×4 · `TypeError: not a constructor` ×4 = Swiper `loadImage` 의 **`new Image`**(`Image` 생성자 없음) · `TypeError: not a function` ×4 = Next `updateHead` 의 **`isEqualNode`**(없음). 셋 다 표 밖 — 넣으면 3·4/6, 사이트당 3겹 규칙도 넘음 → **결정 대기**. #418/#425 는 SSR 과 우리 첫 렌더의 텍스트 차이라 API 하나로 안 풀릴 수 있다(미확인).
- **kakaocorp 값싼 확인**(`r5-js-3`): 누락 컨트롤 3 개(`textbox:검색어`·`link:채용`·`link:뉴스`) 모두 **DOM 에 있고 조상이 `visibility: hidden`**(`div.inner_search`·`div.inner_floating`·`div.inner_box`) — 1단계 진단과 같은 모양. 콘솔 에러 0 · 클래식 10/10 · 동적 0/3 → 3단계 3b(동적 스크립트) 몫으로 넘김. 겹 더 안 씀.

**daum 2겹 — 그리지 않는 2D 문맥(2026-12-05 — 끝, 커밋 대기, `r5-js-4`)**. 사용자 결정 2026-12-05 "넣기"(부모 세션 경유) — D10 을 바꿈(D10 표에 적음). `getContext` 는 표 안 API 라 **표 밖 수에 안 셈(2/6 그대로)**. 테스트 1495 → **1496**(+1 `lottie_like_fill_style_on_2d_context_does_not_throw`, 구현 전 실패 확인; 옛 `canvas_get_context_is_null_and_fingerprint_code_continues` 는 `canvas_other_contexts_are_null_and_fingerprint_code_continues` 로 바꿔 씀 — 이제 `'2d'` 는 문맥, 지문은 `"data:,"`).
- **한 것**(`html_api.rs`): `getContext('2d')` = 캔버스마다 같은 `CanvasRenderingContext2D`(전역 생성자도 — `instanceof` 용, `new` 는 `Illegal constructor`), 다른 id 는 `null` 그대로. 상태 속성 27 개(Chrome 기본값 — `#000000`·`10px sans-serif`·`rgba(0, 0, 0, 0)`·`source-over`…)는 쓴 대로 읽힘: 스타일은 문자열 또는 그라디언트/패턴 객체(색 파싱 안 함 — 근사), 숫자는 유한·범위(`lineWidth`·`miterLimit` > 0, `shadowBlur` ≥ 0, `globalAlpha` 0–1) 밖이면 무시, 열거형은 모르는 키워드 무시. `save`/`restore` 스택(빈 스택 `restore` 는 무시)·`reset`·`setLineDash`/`getLineDash`(홀수면 두 번)·`isContextLost` 거짓. 그리기·경로·변형 메서드 28 개는 아무것도 안 함. `createLinearGradient`/`Radial`/`Conic` = `addColorStop`(0–1 밖은 `IndexSizeError`)만 있는 `CanvasGradient`, `createPattern` = `CanvasPattern`. `measureText` = `TextMetrics`(너비 = 코드 포인트 × 0.6em — `font` 의 px/pt, 없으면 10px; 위·아래 0.8/0.2em). `getImageData`/`createImageData` = 0 으로 찬 `ImageData`(`colorSpace` `srgb`), 0 크기는 `IndexSizeError`, 유한 아님은 `TypeError`, **4,194,304 픽셀(16 MiB) 상한** — 넘으면 `RangeError`(Chrome 의 메모리 부족 꼴). `canvas.width`/`height` 프로퍼티 쓰기는 문맥 상태를 처음으로(HTML).
- **구현에서 정한 것**: `measureText` 에 엔진 글꼴 측정을 **안 씀** — 설치된 글꼴에 따라 달라져 기계를 새고(지문) 테스트(폰트 없음)와 실행이 달라진다. (**2026-12-22 사용자 결정으로 바뀜**: 캔버스가 글자를 실제로 그리게 되어 `measureText` 도 진짜 폭을 답한다 — 까닭은 [gotchas/js.md](gotchas/js.md) "2D 캔버스".) `isPointInPath`·`getTransform`·`getContextAttributes` 는 안 넣음(겹이 요구 안 함 — 빈 스텁 금지). `ImageData`·`TextMetrics`·`CanvasGradient`·`CanvasPattern` 전역은 안 둠(프로토타입만).
- **측정 `r5-js-4`**(전 = `r5-js-3`, 오프라인·release): 요소 diff **0** · 새로 닿지 않음 0 · 견고성 0/0/0 · `[mb-budget]` 0. **daum 요소 0 그대로, 기대 컨트롤 0/4**(`textbox:검색`·`button:검색`·`link:메일`·`link:뉴스` — 모두 "DOM 에 없음, 스크립트가 만들었어야"). daum 첫 `Uncaught` `cannot set property 'fillStyle' of null`(lottie-player 76행) → **`CSSStyleSheet is not defined`**(같은 lottie-player 20행 — 생성 가능한 스타일시트, 표 밖) · 뒤 tiara `t.indexOf` 그대로 · 클래식 16/18 그대로 · 동적 0/5. ① **8/20** · ② 0.0280 · ②′ 0.0276 (0/10/1/1/73 — 늘지 않음 ✅) · ②s 1/1 · ③ 252/268 (94.0%) · 0/19 · 0/50 · ④ 자동 **1 · 2**(velog `ReadableStream` / + apple `ResizeObserver`) — daum 의 수동 missing-api `getContext` 가 사라짐(`CSSStyleSheet` 는 D9 목록 밖 → 자동 page-bug).
  - **멈춤**: 다음 겹 `CSSStyleSheet` 는 표 밖(넣으면 3/6) + lottie-player 는 장식 스크립트(`daumtop_deco`)라 요소 0 의 원인인지 미확인. daum 의 컨트롤은 스크립트가 만드는데 동적 스크립트 0/5 — kakaocorp 처럼 3단계 3b 몫일 수 있다(미확인). → 결정 대기.

**사용자 결정 2026-12-05**(부모 세션 경유): hani = "4겹 한 번 더 (권고)" — **사이트당 3겹 규칙의 일회성 예외, hani 만**. 4겹 = `Image`·`isEqualNode`(표 밖 3·4/6). 돌아오면 보고, 안 돌아오면 하이드레이션 불일치 진단만 하고 API 더 안 넣음. daum = 2D 문맥 스텁 유지, `CSSStyleSheet` 는 넣지 않음, **daum 은 3단계 몫으로 넘김**(동적 스크립트 0/5 — 3b).

**hani 4겹(2026-12-05 — 끝, 커밋 `b95989d`, `r5-js-5`)**. 테스트 1496 → **1498**(+2 `image_constructor_builds_an_img`·`is_equal_node_compares_trees`, 둘 다 구현 전 실패 확인).
- **한 것**: `html_api.rs` `Image(width, height)` = `createElement('img')` + `width`/`height` 속성(`unsigned long` 세터처럼 `>>> 0`), `new` 필수, `Image.prototype === HTMLImageElement.prototype`. `element.rs` `protoFor` 표에 `IMG` → `HTMLImageElement`(이제 모든 `<img>` 가 `instanceof HTMLImageElement` — 전에는 거짓). `dom_api.rs` `Node.prototype.isEqualNode`(+ `document` — 자기 자신만 같음): Rust `nodes_equal` 이 종류·태그·속성 집합·텍스트·자식을 짝지어 비교(재귀 아닌 작업 목록 — 깊은 트리에서 스택 넘침 없음). `null` 은 거짓, Node 아닌 값은 `TypeError`(조각·떨어진 문서도 — 근사).
- **측정 `r5-js-5`**(전 = `r5-js-4`; 바뀐 사이트는 hani 뿐): **hani 요소 1 → 265**(`r5-act-1e`·`r5-js-0` 222 이상 ✅) · 기대 컨트롤 0/3 → **2/3**(`link:정치`·`link:사회` 다시 — `link:경제` 는 전부터 누락) ✅ · `r5-js-0 → r5-js-5` 새로 닿지 않음 **0** ✅(diff: hani −3 +46, korea-kr 이름 8, yna +1, apple +1). hani 콘솔 23 → 11(React #418 ×9 · #425 · #423 그대로 — 하이드레이션은 여전히 실패하고 #423 의 클라이언트 렌더로 내용이 그려진다; Next 오류 화면은 사라짐). ① **8/20** 그대로(hani 누락 1 = `r5-act-1e` 와 같음) · ② 옛 0.0405 (134/3,305) · ②′ 0.0402 (133) = hidden 0 · clipped 52 · scrollable 1 · offscreen_x 1 · **intercepted 80**(73 → 80 ⚠) · ②s 1/1 · ③ 252/268 (94.0%) · 0/19 · 0/50 · ④ 자동 1 · 2 · 견고성 0/0/0 · `[mb-budget]` 0.
  - **멈춤 규칙 걸림 — ②′ intercepted +7**: 7 개 모두 hani 의 **새 요소**(클라이언트 렌더가 처음 그린 "많이 본 기사" 탭 `#most-read-category-full-0…6` 라디오 — `r5-js-0` 에 없던 것, 이전에 닿던 요소가 막힌 것 아님). 앱의 `.sr-only` 는 `position:absolute; inset:0; z-index:-1; opacity:0; pointer-events:none` 이고 짝 `<label for>` 가 눌림을 받는다 — **Chrome 에서도 라디오 자체는 히트되지 않는다**(`pointer-events:none`). 도구가 `intercepted:other`(조상) · `ours` 로 센 것은 P2b 분류가 이 모양(`pointer-events:none` 인 자기 자신)을 browser-too 로 안 보기 때문으로 보인다(`obs_pointer_none` 0 → 7 과 같은 7 개). 엔진 회귀가 아니라 측정 분류 문제로 판단하나, 규칙대로 멈추고 결정 대기.
  - 하이드레이션 불일치(#418/#425) 진단은 hani 가 돌아왔으므로 하지 않음(지시: 안 돌아올 때만).

**끼워 넣은 측정 1/2 — ②′ 라벨 대체 규칙 5b(2026-12-05 — 끝, 커밋 `47265a7`, `r5-js-5b`)**. 사용자 결정 "분류 고치기 (권고)"(부모 세션 경유): `r5-js-5` 의 intercepted +7 은 클릭이 라벨로 누르는 hani 라디오라 **닿음**으로 센다 — 규칙은 D9 표 아래 "②′ 라벨 대체 규칙(5b)". 테스트 1498 → **1499**(+1 `reach::tests::radio_reached_through_its_label_counts_as_reached` — hani 모양 `pointer-events:none` 라디오 + `<label for>` = 닿음, 라벨 없는 것 = intercepted 그대로, `inert` 안의 것 = 적용 안 함; 메서드가 없어 컴파일 실패부터 확인).
- **한 것**: `reach.rs` `ReachContext::reached_through_label` — 라벨 목록은 클릭과 같은 `observation::labels_of_checkable`, 라벨이 닿는지는 `classify`(히트 테스트 + `hit_reaches` — 클릭의 `refuse_if_intercepted` 와 같은 함수) 또는 `scrollable` 이면 `scrollable_reaches`(②s 의 클릭 경로). 사본 없음. probe(`compat_probe.rs`)는 ②′ ours 구성 요소마다 그것을 빼고 셈 → 새 열 `obs_u_hidden5b`·`obs_u_clipped5b`·`obs_u_offscreen_x5b`·`obs_u_intercepted5b`·`obs_unreachable5b`·`obs_u_label_reached`(맨 뒤 — 옛 열 동결), `summary.txt` 에 `reach 5b` 줄.
- **측정 `r5-js-5b`**(현재 엔진 = `r5-js-5` 와 같은 엔진, probe 만 새 열): 옛 열은 시간 말고 `r5-js-5` 와 **모두 같음** · 요소 diff 0. 새 열: ②′ 5b **0.0381 (126/3,305)** = hidden 0 · clipped 52 · offscreen_x 1 · **intercepted 73** (옛 열 80) — `obs_u_label_reached` **7 = hani 7 뿐**(`#most-read-category-full-0…6`).
- **기준 `r5-base`(5b — 유도, 정확)**: 0단계 엔진을 프로젝트 `target/r5-stage0-src`(`git archive b1a1815` + 같은 규칙을 옮김 — 그 엔진엔 `scrollable_reaches` 가 없어 `scrollable` 라벨은 안 닿음으로 둠, 그 클릭도 컨테이너를 굴리지 않음)에 빌드하려 했으나 **실패**: `error[E0463]: can't find crate for rquickjs_macro`(rquickjs 0.14.0 `lib.rs:129`). `cargo build -vv -p rquickjs-macro` 단독은 성공하고 dylib 도 정상(`Mach-O 64-bit … arm64`, 7,619,088 B — 메인 `target/` 의 11-14 빌드와 같은 해시·크기)인데, 그 dylib 를 `--extern` 으로 받은 rustc 가 못 읽는다 — 이 세션에서 **새로 만든** proc-macro dylib 만 못 읽으므로 실행 환경(샌드박스) 쪽으로 보인다(미확인; 부모 세션도 같은 날 `8efaca8` 로 세 번 같은 에러). 지시대로 더 파지 않고 유도: `r5-base` 의 `unreachable.txt` 에서 ②′ ours 요소를 보면 **체크박스·라디오가 0** → 규칙이 뺄 요소가 없다 → **`r5-base` 5b = hidden 0 · clipped 58 · offscreen_x 1 · intercepted 73 (132) — 옛 열 그대로**. 규칙은 체크박스·라디오에만 적용되므로 이 유도는 근사가 아니라 **정확**하다(엔진을 다시 돌려도 같은 값). 같은 사이트에서 현재 엔진으로도 확인: `r5-base` 의 intercepted 73 키는 `r5-js-5b` 에서 **전부 그대로 intercepted**(사라진 것 0), 그 사이트들의 `obs_u_label_reached` = 0; 새로 생긴 intercepted 7 은 전부 hani(라벨로 닿음).
  - 두 엔진(`r5-base` → `r5-js-5b`)에서 요소가 다른 사이트: **mdn**(−245 +6 — 1a 닫힌 `<details>`)·**github**(이름 5 — 1d)·**microsoft**(이름 1 — 1d) = 1단계 몫, **hani**(−3 +46)·**korea-kr**(이름 8)·**yna**(+1)·**apple**(+1) = 2단계 몫. 그 밖은 없음(새로 닿지 않음 0).
- **판정**: 목표 "intercepted ≤ 73"(0단계 목표 창 — 그대로)을 5b 열로 보면 **73 ≤ 73 ✅**(`r5-base` 5b 73 대비 늘지 않음). 멈춤 규칙(②′ intercepted 늘면 멈춤)도 이제 5b 열로 본다.

**2b — `함수.arguments` 근사(2026-12-05 — 끝, 커밋 대기, `r5-js-6`)**. 테스트 1499 → **1500**(+1 `sloppy_function_arguments_is_empty_array_like`, 구현 전 실패 확인). 표 안 API(D10) — 표 밖 수 4/6 그대로.
- **한 것**: 새 `js/function_api.rs` — 부트스트랩 때 원래 `Function.prototype.arguments` 접근자를 붙잡고, 새 게터는 원래 것을 불러 `undefined`(prototype 있는 sloppy 함수)면 **하나의 얼린 빈 arguments 객체**(`(function(){return arguments})()` 를 `Object.freeze` — `length` 0, `[object Arguments]`)를, 던지면(strict·화살표·메서드) 그대로 던진다. 세터·`enumerable`·`configurable` 은 원래 것. 실제 인자는 못 준다 — AGENTS.md 에 적음.
- **구현에서 정한 것**: 빈 객체는 **함수마다 새로 만들지 않고 하나를 공유**(얼려 있어 페이지가 고칠 수 없음 — `a === b.arguments` 참). 배열이 아니라 arguments 객체(`Array.isArray` 거짓 — 브라우저의 `f.arguments` 와 같은 종류).
- **측정 `r5-js-6`**(전 = `r5-js-5b`): 바뀐 사이트 **korea-kr 뿐** · 요소 diff **0** · 새로 닿지 않음 0 · 견고성 0/0/0 · `[mb-budget]` 0. korea-kr 클래식 31/38 → **33/38**, 첫 에러 `Nethru_SetCookie.arguments.length` → **`window.speechSynthesis.cancel`**(`/jsV5/commonV4.js:374` 최상위 — `speechSynthesis` 없음, 표 밖), 콘솔 8 → 6. **기대 컨트롤 1/2 그대로**(`textbox:검색` 누락 — "observed as button 상세검색"). ① 8/20 · ②′ 5b 0.0381 (126) = 0/52/1/73(옛 열 80) · ②s 1/1 · ③ 클래식 **254/268 (94.8%)** · 모듈 0/19 · 동적 0/50 · ④ 자동 1 · 2.
  - **korea-kr 은 2겹째(1겹 = 2a)**. 다음 겹 `speechSynthesis` 는 표 밖(넣으면 5/6) — 멈춤. 다른 줄: `IDBIndex`(D10 이 뺀 것), firebase(page-bug), `document.title.substring`(wcslog — `document.title` 이 `undefined`; 미확인), 인라인 `controllNotiBtn`.
  - `textbox:검색` 은 `#sch_layer`(검색 레이어) 안의 `#hsch_topSearchKeyword`(라벨 "검색어를 입력하세요")다. `commonV4.js:374` 뒤는 함수 선언뿐(끌어올림 — 에러로 안 빠짐)이고 `sch_layer` 를 다루지 않으므로 **새 첫 에러가 이 컨트롤을 막는 것은 아니다**. **정적 확인(부모 세션 지시 — 캐시의 CSS/JS 만 읽음, 새로 돌리지 않음)**: `/jsV5/web.ui.js` 225–230행이 `#header .util .sch-open`("검색")·`.sch-open-dtl`("상세검색") **클릭에서** `$('#header .util .sch_layer').stop().fadeIn()` 을 부른다 — 레이어는 **클릭으로만 열린다**(`fadeIn` 은 숨은 상태에서 시작). 처음에 숨기는 CSS 규칙 자체는 캐시된 시트에서 선택자로 찾지 못했다(`.sch_layer` 로 끝나는 선택자 없음 — 일반 규칙이나 캐시 밖 시트일 수 있음, 미확인). 우리 엔진도 첫 화면에 그 입력란을 그리지 않는다. → **Chrome 첫 화면에도 없을 것 — 기대 컨트롤 `textbox:검색` 은 정의 문제일 수 있다**(4차 D6 식 철자·정의 문제). `scripts/compat-sites.tsv` 는 고치지 않음 — 나중에 사용자 결정. 결정(2026-12-05, 부모 세션 경유): `speechSynthesis` 는 넣지 않음(① 을 안 움직이므로).

**2c — 최소 `ReadableStream`(2026-12-05 — 끝, 커밋 대기, `r5-js-7`)**. 테스트 1500 → **1502**(+2 `readable_stream_reader_reads_enqueued_chunks`·`response_body_streams_whole_body_once`, 둘 다 구현 전 실패 확인). 표 안 API(D10) — 표 밖 수 4/6 그대로.
- **한 것**: 새 `js/streams.rs`(`platform` 다음에 등록 — `TextEncoder` 를 붙잡음). 기본(바이트 아닌) 스트림: 생성자 `start`/`pull`/`cancel`(`start` 는 동기 호출 — 던지면 생성자가 던짐), 컨트롤러 `enqueue`/`close`/`error`/`desiredSize`, `locked`·`cancel`·`getReader()`, 기본 리더 `read`/`releaseLock`/`cancel`/`closed`. `pull` 은 명세의 "should call pull"(대기 중 `read` 가 있거나 `desiredSize > 0`, `start` 끝난 뒤, 당기는 중이면 `pullAgain`). 전역은 `ReadableStream`·`ReadableStreamDefaultReader`·`ReadableStreamDefaultController`(마지막은 `new` 하면 `TypeError` — 명세대로). 내부 상태는 `WeakMap` — 페이지가 못 봄.
- **`Response.body`**: `fetch.rs` 의 응답을 프로토타입 하나 + 본문 기록(`WeakMap`)으로 바꿨다. `body` 게터는 응답마다 스트림 하나(같은 객체)를 늦게 만들고, 그 스트림은 본문 전체를 **`Uint8Array` 한 덩어리**로 내고 닫는다. 상태 101/204/205/304 는 `null`. 한 번만 읽음: 스트림을 `read`/`cancel` 하면 `bodyUsed` 참이고 `text()`/`json()` 은 `TypeError` 로 거절, 거꾸로 `text()` 뒤 `body` 는 잠긴 스트림(브라우저와 같음). 숨은 고리 `__mb_response_body` 는 `streams.rs` 가 붙잡고 지운다.
- **근사(D10 — 최소)**: 본문 바이트는 엔진이 JS 에 넘기는 **디코드된 문자열의 UTF-8 재인코딩**(UTF-8 이 아닌 본문은 원래 바이트와 다름). 없음: 바이트 스트림·BYOB 리더(`type`·`mode` 는 `RangeError`), `tee`, `pipeTo`/`pipeThrough`, 비동기 반복, `ReadableStream.from`, 전략 `size`(덩어리마다 1). `highWaterMark` 는 65,536 으로 자름(견고성 — `Infinity` 면 pull 이 끝없이 불림). 테스트의 `desiredSize` 기대값을 처음에 1 로 잘못 썼다 — 명세·Chrome 은 hwm 1 에 한 덩어리 있으면 **0**(테스트를 고침, 구현은 그대로).
- **측정 `r5-js-7`**(전 = `r5-js-6`): 바뀐 사이트 **velog·d2**. 새로 닿지 않음 0 · 견고성 0/0/0 · `[mb-budget]` 0. ① **8/20 그대로** · ② 0.0405 (134/3,307) · ②′ 5b **0.0381 (126) · 0/52/1/73** — 늘지 않음 ✅ · ②s 1/1 · ③ 클래식 254 → **255/268 (95.1%)** · 모듈 0/19 · 동적 0/50 → 0/52(d2 +2 — 분모 변화) · ④ 자동 첫 **0** · 어느 줄 **1**(apple `ResizeObserver`) → **수동 포함 1 · 2**(velog `getRootNode` — 아래).
  - **velog**(1겹째 — 앞선 실행은 velog 를 건드리지 않음): 클래식 40/41 → **41/41**, 첫 에러 `ReadableStream is not defined` → **`Minified React error #446`**(+ #423 — 수화 실패 뒤 클라이언트 렌더 폴백, 그것도 #446). 요소 diff 0(10 요소), 기대 컨트롤 1/2 그대로(`button:로그인` 누락). **원인(정적 확인)**: React 19 의 `function cy(e){return"function"==typeof e.getRootNode?e.getRootNode():e.ownerDocument}` — 수화 뿌리가 `document` 라 우리 엔진(`getRootNode` 없음)은 `document.ownerDocument` = `null` → `throw Error(i(446))`(`chunks/b6729ad1-….js:1:120310` 부근, 호이스트 자원 `getResource`). 자동 분류는 page-bug(D9 목록 밖)지만 **D9 ④ 규칙대로 수동 missing-api `getRootNode`**. `Node.prototype.getRootNode` 는 **표 밖**(넣으면 5/6) — 멈춤, 결정 대기.
  - **d2**(곁효과 — 겨냥 안 함): 요소 87 → **89**(빠진 것 0 · 더한 것 `#__next_error__/…` 의 `button:Reload`·`button:Back` — Next 의 전역 오류 화면), 문서 높이 4,711 → 5,511, 콘솔 0 → 2(`Minified React error #418`(HTML 수화 불일치) · `TypeError: not a function` — 스택 없음, 위치 미확인). `ReadableStream` 이 생겨 Next 앱 라우터가 처음으로 수화까지 갔고, 불일치 뒤 오류 화면을 덧붙였다. d2 의 React 는 `getRootNode` 를 `typeof` 로 지키고 9/11 이 아니면 다른 길로 가므로 velog 와 같은 원인은 아니다. d2 는 ① 대상 아님(기대 컨트롤 1/1 그대로). 동적 0/0 → 0/2(수화가 청크를 더 넣음 — 3단계 몫).

**velog 2겹 — `Node.getRootNode`(2026-12-05 — 끝, 커밋 대기, `r5-js-8`)**. 부모 세션 결정(2c 확인 뒤): "add `Node.getRootNode`" — **표 밖 5/6**, velog 2겹. 다음 겹이 또 표 밖이면 멈춤(6/6 은 마지막 자리 — 묻지 않고 쓰지 않음). 테스트 1502 → **1503**(+1 `get_root_node_returns_tree_root_and_document_for_connected_nodes`, 구현 전 실패 확인).
- **한 것**: `dom_api.rs` `Node.prototype.getRootNode`(+ `document`): 엔진 부모 고리로 맨 위까지 올라가 그 id 가 문서 뿌리(`__mb_doc_roots` — 부트스트랩 때 붙잡음, `traversal.rs` 가 나중에 지움)면 페이지 `document`, 떨어진 문서(`createHTMLDocument`·`DOMParser`·`createDocument`)의 뿌리면 그 문서(뿌리 id → 문서 `Map`), 아니면 맨 위 노드. 문서·떨어진 문서·조각은 자기 자신. `{ composed }` 는 받기만 함(그림자 뿌리 없음). **근사**: 조각 안의 노드는 조각이 아니라 자기 맨 위 조상을 답함(조각 자식은 JS 쪽 배열 — 엔진 부모 없음).
- **측정 `r5-js-8`**(전 = `r5-js-7`): 바뀐 사이트 **velog 뿐**(d2 그대로) · 요소 diff **0** · 새로 닿지 않음 0 · 견고성 0/0/0 · `[mb-budget]` 0. velog 콘솔 3 → **1**(#446·#423 사라짐), 첫 에러 → **`TypeError: not a function (near "l.removeAttributeNode")`**(`chunks/b6729ad1-….js:1:82232`, 타이머 콜백 — `Uncaught`). 기대 컨트롤 **1/2 그대로**(`button:로그인` 누락). ① 8/20 · ②′ 5b 0.0381 (126) = 0/52/1/73 · ②s 1/1 · ③ 255/268 (95.1%) · 0/19 · 0/52 · ④ 자동 0 · 1(apple `ResizeObserver`) → 수동 포함 **1 · 2**(velog `removeAttributeNode`).
  - **다음 겹(정적 확인)**: React 19 커밋의 호스트 싱글턴(`case 27` — `<html>`/`<head>`/`<body>`) 획득: `4&r&&null===e.alternate` 일 때 자식 중 HEAD/BODY/SCRIPT/STYLE/stylesheet 아닌 것을 지우고 `for(c=l.attributes;c.length;)l.removeAttributeNode(c[0])` 로 속성을 다 뗀다. `attributes` 는 있고(`dom_api.rs`) **`removeAttributeNode` 가 없다 — 표 밖, 넣으면 6/6** → 지시대로 멈춤. 이 길은 **수화가 아니라 클라이언트 렌더**에서만 탄다(`alternate` 없는 새 싱글턴). velog 진입(`0948b9f0….js`)은 `__next_error__` 도 `__next_root_layout_missing_tags` 도 아니면 `hydrateRoot(document, …)` 이므로, **수화가 어딘가에서 포기되고 클라이언트 렌더로 넘어간 것**이다(d2·hani 의 #418 과 같은 갈래로 보임 — `onRecoverableError` 가 콘솔에 남기지 않아 원인 미확인). 즉 `removeAttributeNode` 를 넣어도 velog 는 "수화 포기 → 클라이언트 렌더" 상태다(hani 와 같은 모양 — 그려지긴 할 것, 미확인).

### 2단계 양파 기록

겹 세기는 4차 규칙 그대로(그 사이트의 `js_first_error`·`js_api_any5` 에 있던 API 가 들어간 실행만 겹). 사이트당 3겹.

| 라벨 | 사이트 | `js_first_error` 전 → 후 | 더한 API(이 사이트를 겨냥했나) | 스크립트 완주 전 → 후 | 겹(최대 3) | ④ 판정 근거(수동일 때만) | 멈춘 이유 |
|---|---|---|---|---|---|---|---|
| `r5-js-1` | daum | `Na` not a function(= `console.debug`) → `cannot set property 'fillStyle' of null`(lottie-player) | 2a `console.debug`·`getContext`(예) | 15/18 → 16/18 | 1 | 우리 `getContext` → `null` 위에서 던짐 → missing-api `getContext`(D9 ④) | 결정 대기 — D10 "겹이 요구하면 다시 봄". 요소 0 그대로 |
| `r5-js-1` | kakaocorp | `Xt.platform.replace` → 없음 | 2a `platform`·`dataset`(예) | 7/10 → 10/10 | 1 | | 에러 없음 — 멈춤. 기대 컨트롤 3 그대로 누락(원인 미확인 — 동적 스크립트 0/3?) |
| `r5-js-1` | hani | 없음(콘솔 `charAt` of undefined — axios) → 없음(콘솔 `TypeError: not a function` ×20 + Next 오류 화면) | 2a `<a>` URL 분해(예) | 14/14 → 14/14 | 1 | `Uncaught` 아님(앱이 잡아 `console.error`). 실제는 `DOMParser`·`implementation.createDocument` 부재(표 밖) | **회귀로 멈춤 — 요소 222 → 1, ① 2/3 → 0/3**. 사용자 결정 |
| `r5-js-1` | korea-kr | `Nethru_SetCookie.arguments.length` 그대로 · 뒤쪽 `platform`·`compareDocumentPosition`·`Audio` 사라짐 | 2a(예 — 뒤쪽 줄) | 30/38 → 31/38 | 1 | | 계속(2b `함수.arguments`) |
| `r5-js-1` | naver | `Na`(= `console.debug`) → 없음 | 2a `console.debug`(예) | 10/11 → 11/11 | 1 | | 에러 없음 — 멈춤(본문은 모듈 — 3단계) |
| `r5-js-1` | google | `Error: zd` 그대로 · 뒤쪽 `mark`·`CSS`·`dataset` 사라짐 | 2a(예 — 뒤쪽 줄) | 10/13 → 12/13 | 1 | | page-bug 그대로 — 멈춤(`link:gmail` 은 3단계) |
| `r5-js-1` | yna | firebase 그대로 · 뒤쪽 `dataset`·`platform` 사라짐 | 2a(예 — 뒤쪽 줄) | 23/26 → 24/26 | 1 | | page-bug 그대로 — 멈춤(① 대상 아님) |
| `r5-js-1` | apple | `A.platform.indexOf` → `navigator.javaEnabled` not a function · 뒤쪽 `ResizeObserver` 새로 | 2a `platform`(예) | 6/9 → 8/9 | 1 | | 첫 에러 표 밖 — 멈춤(① 대상 아님) |
| `r5-js-1` | docsrs | `this.attachShadow` 그대로 · 뒤쪽 `cannot set property 'docsRsTheme' of undefined`(`dataset` 쓰기) 사라짐 | — (덤, 겹 안 씀) | 5/7 → 6/7 | 0 | | D10 범위 밖 |
| `r5-js-2` | hani | 없음(콘솔 31) → 없음(콘솔 31) | `DOMParser`·`implementation.createDocument` + 떨어진 문서 조회 넘김(예 — 표 밖 1/6) | 14/14 → 14/14 | 2 | `Uncaught` 아님. 스택: DOMPurify `tr` 의 `e.hasChildNodes` not a function(표 밖) | 계속 — 요소 1 그대로 |
| `r5-js-3` | hani | 없음(콘솔 31) → 없음(콘솔 23) | `hasChildNodes`(예 — 표 밖 2/6) | 14/14 → 14/14 · 동적 0/3 → 0/11 | 3 | `Uncaught` 아님. 남은 것: `new Image`(not a constructor ×4)·`isEqualNode`(not a function ×4)·React #418/#423/#425 | **3겹 — 멈춤. 요소 1 그대로(통과 조건 못 맞춤)** — 결정 대기 |
| `r5-js-3` | kakaocorp | 없음 → 없음 | — (값싼 확인만) | 10/10 → 10/10 · 동적 0/3 | 1 | | 누락 3 모두 DOM 안 · 조상 `visibility: hidden` → 3단계 3b 몫 |
| `r5-js-4` | daum | `cannot set property 'fillStyle' of null`(lottie-player) → `CSSStyleSheet is not defined`(lottie-player) | 그리지 않는 2D 문맥(예 — 표 안 `getContext`, 사용자 결정 "넣기") | 16/18 → 16/18 · 동적 0/5 | 2 | 자동 page-bug(`CSSStyleSheet` 는 D9 목록 밖) | 다음 겹 표 밖 — 멈춤. 요소 0 · 컨트롤 0/4 그대로(동적 0/5 — 3b?) |
| `r5-js-5` | hani | 없음(콘솔 23) → 없음(콘솔 11) | `Image`·`isEqualNode`(예 — 표 밖 3·4/6, 사용자 일회성 4겹 예외) | 14/14 → 14/14 · 동적 0/11 | 4 | `Uncaught` 아님. 남은 것: React #418/#425/#423(하이드레이션 실패 → 클라이언트 렌더) | **회복 — 요소 1 → 265, ① 0/3 → 2/3**. ②′ intercepted +7(새 `sr-only` 라디오) 로 멈춤 — 결정 대기 |
| `r5-js-6` | korea-kr | `Nethru_SetCookie.arguments.length` → `window.speechSynthesis.cancel`(표 밖) | 2b `함수.arguments` 근사(예 — 표 안 D10) | 31/38 → 33/38 | 2 | | 다음 겹 표 밖 — 멈춤(`speechSynthesis` 안 넣음 — 결정). `textbox:검색` 은 `#sch_layer` 안 — `web.ui.js` 의 클릭 `fadeIn` 으로만 열림(정적 확인) → Chrome 첫 화면에도 없음, 기대 컨트롤 정의 문제 가능(tsv 안 고침 — 사용자 결정 대기) |
| `r5-js-7` | velog | `ReadableStream is not defined` → `Minified React error #446`(`getRootNode` 없음 → `document.ownerDocument` null) | 2c 최소 `ReadableStream`·`Response.body`(예 — 표 안 D10) | 40/41 → 41/41 | 1 | 자동 page-bug → 수동 missing-api `getRootNode`(React 19 `cy()` — 정적 확인) | 다음(2겹) 표 밖 — 멈춤(`getRootNode` 넣으면 5/6, 결정 대기) |
| `r5-js-7` | d2 | 없음 → `Minified React error #418`(수화 불일치) · `TypeError: not a function` | — (곁효과 — 2c 가 수화를 열어 줌) | 11/11 → 11/11 · 동적 0/0 → 0/2 | 0 | | ① 대상 아님 — Next 오류 화면 버튼 +2(빠진 것 0), 기록만 |
| `r5-js-8` | velog | `Minified React error #446` → `TypeError: not a function (near "l.removeAttributeNode")`(클라이언트 렌더의 싱글턴 획득) | `getRootNode`(예 — 표 밖 5/6, 부모 세션 결정) | 41/41 → 41/41 | 2 | 자동 page-bug → 수동 missing-api `removeAttributeNode`(정적 확인) | 다음(3겹) 표 밖 — 넣으면 6/6(마지막 자리) — 멈춤. **사용자 결정 2026-12-05 "안 쓰기 (권고)"** — 표 밖 5/6 으로 닫음, 수화 불일치는 3단계 또는 별도 조사로 |

### 2단계 끝 (2026-12-05)

커밋: 2a + hani 2–4겹 + daum 2겹 `b95989d` → 끼워 넣은 측정 1/2(②′ 5b) `47265a7` → 2b `666e808` → 2c `9c5c0c4` → velog 2겹 + 2단계 마감(이 커밋 — 대기). 테스트 1467(1단계 끝) → **1503**. 시작 라벨 `r5-js-0`(2단계 시작 엔진), 끝 라벨 **`r5-js-8`**.

| 지표 | 시작 `r5-js-0` | 끝 `r5-js-8` | 판정 |
|---|---|---|---|
| ① 못 맞춘 곳 | 8/20 → D11 정의 **7/20** | 8/20 → D11 정의 **7/20** | ⚠ 엔진으로는 그대로 — 다섯 곳 중 기대 컨트롤이 다 돌아온 곳 없음(사이트별 아래). 8 → 7 은 **D11 정의 변경**(korea-kr 이 빠짐 — 모든 라벨에서 같음). hani 누락 1(`link:경제`)은 `r5-act-1e` 와 같음 |
| ②′ 5b | 0.0381 (126) · 0/52/1/73(`r5-js-0` 은 5b 열 전 라벨 — 같은 엔진의 `r5-js-5b` 와 `r5-base` 정확 유도 값) | **0.0381 (126/3,307) · 0/52/1/73** | ✅ intercepted 73 ≤ 73 · offscreen_x 1 그대로(옛 열 80 — +7 은 hani 의 라벨로 닿는 라디오, 5b 가 닿음으로 셈) |
| ②s | 1/1 | **1/1 (100%)** | ✅ |
| ③ 클래식(`nomodule` 뺌) · 모듈 · 동적 | 240/268 (89.6%) · 0/19 · 0/36 | **255/268 (95.1%)** · 0/19 · 0/52 | ✅ 클래식 +15. 동적 분모 +16 은 앞 스크립트가 더 가서 동적 스크립트를 더 넣은 것(3단계 몫) |
| ④ 새 목록 첫 · 어느 줄 | 자동 3 · 13 | **자동 0 · 1**(apple `ResizeObserver`) · 수동 포함 1 · 2(+ velog `removeAttributeNode`) | ✅ 줄어듦(목표 ≤1 · ≤3 의 판정은 `r5-final`) |
| ⑤ | 7/12 | **7/12** | 2단계 몫 아님(1단계) |
| 새로 닿지 않음 | — | **0**(`r5-js-0` → `r5-js-8` 전 사이트. 요소 diff(역할·이름): hani −3 +46 · korea-kr 이름 8 · yna +1 · apple +1 · d2 +2) | ✅ |
| 견고성 | 0/0/0 · `[mb-budget]` 0 | **0/0/0 · `[mb-budget]` 0**(모든 `r5-js-*`) | ✅ |

**표 밖 API — 5/6**(단계 전체 상한 6):

| # | API | 사이트·겹 | 라벨 |
|---|---|---|---|
| 1 | `DOMParser` + `implementation.createDocument`(+ 떨어진 문서 조회 넘김) | hani 2겹 | `r5-js-2` |
| 2 | `Node.hasChildNodes` | hani 3겹 | `r5-js-3` |
| 3 | `Image` 생성자(+ `HTMLImageElement` 프로토타입) | hani 4겹(사용자 일회성 예외) | `r5-js-5` |
| 4 | `Node.isEqualNode` | hani 4겹(같음) | `r5-js-5` |
| 5 | `Node.getRootNode` | velog 2겹(부모 세션 결정) | `r5-js-8` |
| — | 남은 1 자리 — **닫음**(사용자 결정 2026-12-05 "안 쓰기 (권고)" — velog `removeAttributeNode` 안 넣음. 2단계 표 밖은 5/6 으로 끝) | | |

표 안(진단표·D10)으로 넣은 것: 2a 전체, daum 의 그리지 않는 2D 문맥(사용자 결정 "넣기"), 2b `함수.arguments` 근사, 2c 최소 `ReadableStream`·`Response.body`. **넣지 않기로 한 것**: `CSSStyleSheet`(daum — 3단계로), `speechSynthesis`(korea-kr — 사용자 결정).

**끼워 넣은 측정 — 1/2**: ②′ 라벨 대체 규칙 5b(`47265a7` — 클릭이 라벨로 누르는 체크박스·라디오는 닿음, 클릭의 함수를 그대로 씀). 남은 1.

**사이트별 마지막 상태**(`r5-js-8`):

| 사이트 | 겹 | 스크립트 | 기대 컨트롤 | 남은 첫 막힘 | 다음 |
|---|---|---|---|---|---|
| daum | 2(2a `console.debug`·`getContext` → 그리지 않는 2D 문맥) | 클래식 16/18 · 동적 0/5 | **0/4**(`textbox:검색`·`button:검색`·`link:메일`·`link:뉴스` — DOM 에 없음, 스크립트가 만들었어야) | `CSSStyleSheet is not defined`(lottie-player — 장식 스크립트, 표 밖 — 넣지 않음) | **3단계 3b**(동적 스크립트가 본문을 그림) |
| kakaocorp | 1(2a `platform`·`dataset`) | 10/10 · 동적 0/3 | **0/3**(`textbox:검색어`·`link:채용`·`link:뉴스`) | 에러 없음 | **3단계 3b** — 누락 3 모두 DOM 안, 조상 `visibility: hidden`(동적 스크립트가 풀었어야) |
| hani | 4(2a `<a>` URL · `DOMParser`·`createDocument` · `hasChildNodes` · `Image`·`isEqualNode` — 4겹은 일회성 예외) | 14/14 · 동적 0/11 | **2/3**(`link:경제` 누락 — `r5-act-1e` 전부터) | `Uncaught` 없음 — 콘솔 11(React #418 ×9 · #425 · #423: 수화 실패 → 클라이언트 렌더로 그려짐) | 수화 불일치 원인 미진단(지시: 돌아왔으므로 안 함). ① 에 남는 이유는 `link:경제` 하나 |
| korea-kr | 2(2a 뒤쪽 줄 · 2b `함수.arguments`) | 33/38 · 동적 0/4 | 옛 정의 1/2(`textbox:검색` 누락) → **D11 정의 2/2**(`button:상세검색`) | `window.speechSynthesis.cancel`(`commonV4.js:374`, 표 밖 — 사용자 결정 "안 넣음") | ① 에서 빠짐(D11 — 정의 변경). 남은 첫 막힘은 ① 과 무관 |
| velog | 2(2c `ReadableStream`·`Response.body` · `getRootNode`) | 41/41 · 동적 0/0 | **1/2**(`button:로그인` 누락) | `TypeError: not a function (near "l.removeAttributeNode")` — 클라이언트 렌더의 싱글턴 획득(표 밖, 넣으면 6/6) | 사용자 결정 2026-12-05 "안 쓰기 (권고)" — `removeAttributeNode` 안 넣음. 수화 불일치(포기 원인 미확인)는 **3단계 또는 별도 조사**로 |

**korea-kr 기대 컨트롤 — 결정됨([D11](#d11-korea-kr-기대-컨트롤-바꾸기-측정-정의-변경))**: 2단계 끝에 열린 질문으로 적었던 것(`textbox:검색` 은 클릭으로만 여는 `#sch_layer` 안 — Chrome 첫 화면에도 없음). 사용자 결정 2026-12-05 "여는 버튼으로 바꾸기 (권고)" → `button:상세검색`(첫 화면에서 보이는 여는 단추 — `.sch-open` 은 `header.fixed` 에서만 보임).

**D11 다시 판정 — ① (후처리, 엔진 다시 돌리지 않음)**: `compat-corpus.sh` 에는 ① 다시 판정 명령이 없다(`classify` 는 JS 분류만). 그래서 저장된 `elements.txt`(전체 페이지 `역할<TAB>이름` — probe 의 `match_expected` 가 읽는 `whole.elements` 와 같은 목록, `observation.txt` 는 긴 이름을 "…" 로 잘라 쓰지 않음)에 `match_expected` 를 그대로 옮긴 세션 스크립트(역할 같음 + 소문자 이름 부분 일치 + `|` 대안)를 돌렸다. **검증**: 옛 tsv 로 돌리면 20 라벨 모든 사이트의 저장된 `controls_found`·`controls_missing` 과 **어긋남 0**(probe 가 안 돈 `skipped` 11st·oldreddit 은 저장값 `-` — ① 에서 빼는 것도 같음). 새 tsv(korea-kr `button:상세검색;link:정책`)로:

| 라벨 | ① 옛 정의 | ① D11 정의 | 빠진 곳 |
|---|---|---|---|
| `r4-final`(참고) | 8/20 | **7/20** | korea-kr |
| `r5-p0` · `r5-base` | 8/20 | **7/20** | korea-kr |
| `r5-act-1a` · `r5-act-1a-t2` · `r5-act-1b` · `r5-act-1c` · `r5-act-1d` · `r5-act-1e` | 8/20 | **7/20** | korea-kr |
| `r5-js-0` · `r5-js-1` · `r5-js-1-bug` · `r5-js-2` · `r5-js-3` · `r5-js-4` · `r5-js-5` · `r5-js-5b` · `r5-js-6` · `r5-js-7` · `r5-js-8` | 8/20 | **7/20** | korea-kr |

모든 라벨에서 korea-kr 은 `button:상세검색`·`link:정책` 둘 다 있다(2/2). 남은 7 = naver · daum · hani · kakaocorp · velog · google · enwiki(라벨 내내 같음). 저장된 `corpus-report.tsv`·`summary.txt` 는 **옛 정의 그대로 둠**(그 실행의 기록) — 다음 실행(`r5-load-*`)부터 새 tsv 로 잰다. ① 목표 ≤3 의 판정은 새 정의로(`r5-final`). `r5-base-sup` 은 아직 없는 라벨이라 다시 판정할 것 없음.

**곁효과 — d2**(`r5-js-7`, 2c 가 원인): `ReadableStream` 이 생기자 Next 앱 라우터가 처음으로 수화까지 갔고, #418(HTML 수화 불일치) · `TypeError: not a function`(스택 없음 — 위치 미확인) 뒤 Next 전역 오류 화면(`#__next_error__` 의 `button:Reload`·`button:Back`)을 **덧붙였다** — 요소 87 → 89(빠진 것 0), 문서 높이 4,711 → 5,511, 동적 0/0 → 0/2. d2 는 ① 대상 아니고 기대 컨트롤 1/1 그대로라 기록만. hani(#418 ×9)·velog(수화 포기)와 함께 **"Next/React 수화 불일치"가 세 곳의 공통 갈래** — 3단계 또는 별도 조사 후보(우리 파서·직렬화와 서버 HTML 의 차이로 보임, 미확인). **사용자 결정 2026-12-05**(velog `removeAttributeNode` "안 쓰기")와 함께 이 갈래는 **3단계 또는 별도 조사로 넘김**(3단계 세부 항목 "이월").

---

## 3단계 — 스크립트 불러오기 모델

### 목표

동적으로 넣은 스크립트·스타일시트를 받아 돌리고, `defer`/`async` 순서를 지키고, ES 모듈(D2)을 돌린다. google·enwiki·naver 의 ① 을 겨냥한다.

### 세부 항목

- **이월(2단계 끝 — 사용자 결정 2026-12-05)**: Next/React **수화 불일치**(hani #418 ×9 · velog 수화 포기 → 클라이언트 렌더의 `removeAttributeNode` · d2 #418 + 오류 화면). 표 밖 API 를 더 넣지 않고(2단계 표 밖 5/6 으로 닫음), 불일치의 원인(서버 HTML 과 우리 파서·DOM 의 차이로 보임 — 미확인)을 3단계 안에서 보거나 별도 조사로 뗀다. 3단계 설계 결정 때 어느 쪽인지 정한다.
- **3a — 순서**: 문서 로드의 스크립트를 넷으로 — 파서 막는 클래식(지금처럼 문서 순서), `async`(받아지는 대로 — 우리는 모두 미리 받아 두므로 **파싱 끝, `defer` 앞, 문서 순서**로 근사 — 캐시된 async 는 Chrome 에서도 대개 `DOMContentLoaded` 전에 돈다. `DOMContentLoaded` 뒤로 미루면 거기서 리스너를 다는 async 스크립트가 초기화를 못 한다), `defer` + 모듈(파싱 뒤 문서 순서, `DOMContentLoaded` 앞). 인라인 클래식의 `defer`·`async` 는 무시(HTML). `nomodule` 은 모듈을 켜는 3d 에서 건너뛴다(그 전엔 돈다). 순서: `interactive` → async → defer/모듈 → `DOMContentLoaded` → (그 사이 넣은 동적 스크립트·시트가 끝날 때까지 `load` 를 미룸) → `complete` → `load`.
- **3b — 동적 `<script>`**(리뷰 반영 — 다시 설계):
  - **훅**: 커스텀 요소 감싸기(정의가 있을 때만 일함)와 **별개로, 늘 켜진 삽입 감싸기**를 둔다. 원래 삽입이 **끝난 뒤**(`dom.borrow_mut()` 가 풀린 뒤) 새로 연결된 하위 트리에서 `<script>` 를 찾는다. `innerHTML`·`insertAdjacentHTML`·`outerHTML` 경로는 준비하지 않는다(HTML — 지금 그대로). 문서 파서가 만든 스크립트는 처음부터 already-started.
  - **준비하는 때**: (i) 연결될 때, (ii) 연결된·파서가 넣지 않은·`src` 없던 스크립트에 `src` 를 세울 때, (iii) 연결된 빈 스크립트에 자식(글)이 들어올 때(`s.text = …`). 준비는 한 번(already-started).
  - **인라인 실행**: Rust `execute_script` 를 다시 부르지 않는다 — JS 호출 안이라 런타임 잠금(`RefCell`)을 다시 잡아 패닉한다. 대신 **`Ctx` 를 받는 평가 훅**(`element.rs` 110 의 방식)이 같은 문맥에서 평가한다. `document.currentScript` 는 저장 → 설정 → 복원(지금은 스크립트마다 `None` 으로 지움 — `js/mod.rs` 568–572 — 겹치면 바깥 것을 지운다). 호출 안에서 마이크로태스크를 비우지 않는다(바깥 스크립트가 끝난 뒤 비움). 에러는 `__mb_report_error`(같은 에러 줄), 라벨은 `{문서}#dynamic-{n}`, 소스는 `near` 가 찾도록 `sources` 에 넣는다.
  - **외부 실행**: 받기(`net::load_script` — 막는 호출)는 훅에서 하고, 실행은 **작업으로 큐**에 넣는다(동적 외부 스크립트는 기본 `async` — 받은 순서; `async=false` 면 삽입 순서 큐). 성공 → `load`, 실패(받기 실패·200 아님) → `error`(둘 다 작업).
  - 상한(공통 규칙).
- **3c — 동적 `<link rel=stylesheet>`**:
  - **시트를 링크마다 저장**: 지금 링크 CSS 는 `@media` 로 감싼 한 문자열로 합쳐진다(`resource.rs` 20–30, `install_document(stylesheet: String)`) — `media` 를 바꿔 다시 평가하려면 링크마다 (원문, `media`, 상태)를 들어야 한다. `JsRuntime::set_page_css`(`getComputedStyle`)도 동적 시트를 받는다.
  - 연결될 때(또는 `href`·`rel` 이 바뀔 때) 받아서 문서 시트 목록에 넣고 `load`/`error`. `media` 는 반사 속성 — 바뀌면 **다시 받지 않고** 감싸기만 바꿔 다시 스타일. `disabled` 반사. 문서에 원래 있던 `<link>` 도 로드 뒤 `load` 를 쏜다(지금은 안 쏨 — `onload` 속성으로 켜는 모양이 흔함).
  - `link.sheet` 는 최소 CSSOM: `null`(아직/실패/스타일시트 아님) 또는 `CSSStyleSheet` 모양(`href`·`media`·`disabled`·`ownerNode`, `cssRules` 는 같은 출처면 빈 목록, 다른 출처면 `SecurityError` — 명세). google 은 존재만 본다.
- **3c2 — 시트의 문서 순서(끼워 넣은 부분 1/2 — 사용자 결정 2026-12-05 "고치기")**:
  - **왜**: 3c 뒤 google 의 `link:gmail` 이 아직 숨는다. 머리의 `<style>` 이 `.gb_Q,.gb_R{display:none}`, 본문 뒤쪽 `ogb_ss`(`<link>`)가 `.gb_R{display:block}` — 특정성이 같아 **문서 순서**로 갈리고 Chrome 에서는 링크가 이긴다. 우리는 시트를 두 칸(`parsed_stylesheets` `[0]` = 모든 `<link>`·`[1]` = 모든 `<style>`)으로 들어 링크가 늘 먼저다(1차부터의 근사). 3c 세부 항목의 "문서 시트 목록에 넣고"를 글자 그대로 한다.
  - **범위**: 시트 목록 하나 — 설치 때의 바탕 시트(테스트 CSS·텍스트 문서, 맨 앞) 다음에 **트리 순서로** `<style>` 하나마다 시트 하나, 켜진 `<link rel=stylesheet>` 하나마다 시트 하나(각자의 `media` 로 감쌈, `disabled`·떨어짐이면 뺌 — 3c 의 규칙 그대로). 동적으로 넣거나 뺀 것도 같은 목록에서 자리를 얻는다(`insertBefore` 로 앞에 넣은 링크는 앞에서 진다). 시트마다 파싱 결과를 들고, 목록이 바뀌면 같은 원천(같은 `<style>` 글·같은 링크 시트·같은 `media`)의 파싱은 다시 쓴다 — 바뀐 시트만 다시 파싱한다. 캐스케이드(`style::cascade` — 시트 순서·규칙 순서로 `rule_order`)와 `@layer` 순위(시트 순서로 합침)는 바꾸지 않는다 — 넘겨받는 목록만 바뀐다.
  - **움직이는 것**: (1) **모든 사이트의 캐스케이드** — 링크와 `<style>` 이 같은 특정성으로 다툴 때 문서 순서가 이긴다(전엔 `<style>` 이 늘 이김). 요소 diff 가 0 이 아닌 사이트는 하나씩 양파 기록에서 판정한다. (2) `getComputedStyle`(`computed_style.rs`)이 같은 목록을 쓴다. (3) probe: `css_bytes` 는 합이라 값이 그대로(`state.stylesheet` 는 바탕 + 링크 합친 글로 남김 — 바깥 CSS 의 바이트 수), `defined_probe` 의 시나리오 나는 `[0]` 을 바깥 시트로 보고 고쳐 썼는데 `[0]` 이 더는 그것이 아니다 → 링크 시트를 원천에서 고쳐 쓰는 길(`BrowserState::rewrite_link_sheets`)로 바꾼다(같은 결과). (4) `document.styleSheets` 는 내놓지 않는다(지금 없음 — 표 밖, 그대로).
  - **비용**: 캐스케이드가 노드마다 시트마다 규칙 색인을 찾으므로 `<style>` 이 많은 사이트는 찾기가 시트 수만큼 는다 — `[mb-budget]`·settle 로 본다. 글이 공백뿐인 `<style>` 은 목록에서 뺀다(파싱 전에 알 수 있는 것만).
- **3d — ES 모듈(D2 가)**:
  - rquickjs `features = ["macro", "loader"]`, `Runtime::set_loader(Resolver, Loader)`(`runtime/base.rs` 133 — 확인). 둘 다 `'static` 이라 문서 상태(라벨 → URL 표·import map·카운터)는 `Rc` 복제로 들고 간다.
  - **리졸버**: import map → URL 해석. 기준 URL 은 가져오는 쪽 — 모듈이면 그 모듈 URL, **클래식 스크립트 안의 `import()` 면 그 스크립트의 URL**(QuickJS 는 라벨을 넘기는데 우리 라벨은 원래 `src` 값이라 상대일 수 있다 → 라벨 → 절대 URL 표). import map 은 **여러 개를 합친다**(지금 HTML 명세·Chrome 133 — 동적으로 넣은 것 포함, 충돌은 먼저 온 것이 이기고 이미 풀린 지정자는 다시 바꾸지 않음). `http(s)` 만(`data:`·`blob:`·`javascript:` 거절).
  - **로더**: `net::load_script`(막는 호출, 같은 캐시), 200 만. **MIME 검사**: Chrome 은 JavaScript MIME 이 아닌 모듈을 거절한다 — 캐시 `.meta` 가 응답 헤더를 다 들고 있으므로(`net/cache.rs` 173–176) 같은 검사를 **모듈 로더에서만** 한다(캐시의 HTML 소프트 404 가 문법 에러가 아니라 `error` 이벤트가 되게). `net::load_script` 는 `String` 만 돌려주므로 모듈 로더용으로 헤더도 돌려주는 변형을 만든다(실시간 받기에서도 같은 검사). `load_scripts` 가 미리 받은 진입 모듈에도 헤더가 없으니 미리 받기 결과에 `Content-Type` 을 같이 담는다. `net::load_script` 자체는 일부러 MIME 목록을 안 본다(`net.rs` 168 위 주석 — 클래식 스크립트는 Chrome 도 관대) — 거기를 바꾸지 말 것. CORS 는 D2 대로 검사하지 않는다. `import.meta.url` 은 QuickJS 가 세우지 않으므로 로더가 `module.meta()` 로 세운다.
  - **미리 받기**: 문서 로드 때 `resource::load_scripts` 가 이미 `type=module` 의 `src` 를 받아 둔다(형식으로 거르지 않음 — 252–273) — 진입 모듈은 받은 것을 쓴다. `<link rel=modulepreload>` 는 **무시한다**(D2 — `load_scripts` 는 `<script src>` 만 모으므로 미리 받기는 새 코드다. 받기는 로더가 `import` 할 때). 그 아래 그래프는 로더가 JS 스레드에서 차례로 받는다(UI 스레드 막힘 — 시간은 `[mb-budget]`·settle 이 봄).
  - **평가**: 모듈 스크립트(외부·인라인)는 `defer` 순서. 모듈은 늘 strict(클래식의 sloppy 옵션과 다름), `currentScript` 는 `null`. 평가 에러는 `Err` 가 아니라 **거절된 Promise** 로 온다(`Module::eval/evaluate` — `value/module.rs` 308·378) → 작업을 비운 뒤 Promise 상태를 보고 같은 에러 줄로. 동적 `import()` 는 대기 작업으로 돈다(`js_dynamic_import_job` — 그 안에서 막는 받기 가능, 확인). 모듈 맵은 문서마다(같은 URL = 같은 모듈). 최상위 `await` 는 quickjs-ng 가 지원하는 대로.
  - 모듈 에러는 클래식과 같은 에러 줄(`error_location`) — 라벨은 모듈 URL.
  - `nomodule` 건너뛰기, `<script type=module>` 의 `async` 속성.
  - **N5 다시 보기**: 3d 를 켠 라벨(`r5-load-3d`)에서 정의 안 된 커스텀 요소 수를 다시 잰다(4차 `defined_probe`). 모듈이 정의를 채우면 `:defined` 를 명세로 되돌리는 것을 **사용자가 정한다**(`r5-load-3d` 측정 뒤 — 결정 지점).
- **3e — 보충(D1)**: 3d 뒤 라벨의 `misses.tsv` → `refetch-list`(N6 필터) → `record --refetch` → 같은 엔진으로 다시 재서 "보충 효과"를 따로 적는다(4차 2단계 끝과 같은 방식). 옛 엔진도 같은 캐시로 다시 재서(`r5-base-sup`) ③·④ 의 기준으로 쓴다.

### 설계 결정 (3단계)

- **"연결될 때 준비"는 한 곳**: 스크립트·링크의 준비는 늘 켜진 삽입 감싸기 하나가 부른다. DOM 을 바꾸는 새 JS 메서드는 커스텀 요소 감싸기 목록(4차 2c)과 **이 목록 둘 다**에 넣는다 — AGENTS.md 에 적는다. Rust 쪽 파서 삽입(`innerHTML`)은 준비하지 않는다.
- **JS 안에서 스크립트를 돌릴 땐 `Ctx` 로**: 삽입 훅은 JS 호출 안이다 — 런타임 잠금을 다시 잡는 Rust 진입점(`execute_script`·`context.with`)을 부르지 말 것. 이 규칙도 AGENTS.md 에.
- **받기는 막는 호출**: 동적 스크립트·모듈을 JS 스레드에서 막고 받는다(fetch/XHR 과 같음). 비동기 받기는 결정성과 settle 모델을 바꾸므로 하지 않는다. 대신 실행은 다음 작업으로 미뤄 순서를 HTML 과 맞춘다.
- **모듈 그래프 상한**: 공통 규칙(모듈 1,000·깊이 64).

### 테스트 (3단계)

- 3a: `defer_runs_after_parse_before_domcontentloaded`·`async_runs_after_blocking_scripts`·`ready_state_sequence_matches_html`.
- 3b: `appended_external_script_runs_and_fires_load`·`appended_inline_script_runs_immediately`·`insert_before_script_runs`(GA 모양)·`setting_src_on_connected_script_runs_it`·`setting_text_on_empty_connected_script_runs_it`·`script_reinserted_does_not_run_twice`·`innerhtml_script_does_not_run`·`failed_script_fires_error`·`nested_dynamic_script_restores_current_script`·`dynamic_inline_error_reports_dynamic_label`·`dynamic_script_chain_is_capped`·`async_false_scripts_run_in_insertion_order`.
- 3c: `appended_stylesheet_applies_and_fires_load`·`link_media_print_to_all_applies_sheet_without_refetch`(google 모양)·`link_sheet_is_null_until_loaded`·`cross_origin_css_rules_throws`·`initial_link_fires_load`·`computed_style_sees_dynamic_sheet`.
- 3c2: `later_link_beats_earlier_style`(google 모양)·`later_style_beats_earlier_link`·`appended_link_after_style_beats_it`·`link_inserted_before_style_loses_to_it`·`computed_style_follows_document_sheet_order`·`removed_style_leaves_the_sheet_list`.
- 3d: `module_static_import_runs_in_defer_order`·`dynamic_import_resolves`·`dynamic_import_in_external_classic_script_resolves_against_its_url`·`import_meta_url_is_module_url`·`import_maps_merge_first_wins`·`nomodule_is_skipped_when_modules_run`·`module_is_strict_and_current_script_null`·`module_evaluation_error_reports_module_url`·`non_js_mime_module_fires_error`·`module_graph_is_capped`·`data_url_module_is_refused`.
- 퍼저: 스크립트는 퍼저 밖(레이아웃 퍼저) — 대신 `mb-runtime` 에 동적 삽입 고리 시험.

### 측정·완료 기준 (3단계)

| 기준 | 판정 |
|---|---|
| ① | google·enwiki·naver 첫 막힘 해소(남으면 겹 기록) |
| ③ | `js_dynamic_*`·`js_module_*` 가 0/n 에서 오름 |
| ⑤ 8–10번 | 통과 |
| `nomodule` 사이트(hani·velog·d2·bbc) | 폴백이 빠진 요소 diff 를 사이트마다 판정 |
| N5 | `r5-load-3d` 측정 뒤 사용자 결정 |
| 보충 | 미스 목록·`supp_skipped`·보충 효과를 진행 표에 |

### 위험 (3단계)

- **가장 큰 불확실성**: 모듈 앱(naver·mdn·github·apple·bbc)이 깨어나면 2단계 API 밖의 표면을 부른다 — 표 밖 API 상한(6)과 겹 규칙이 끝을 정한다.
- 깨어난 앱이 DOM 을 크게 바꿔 요소 키가 흔들린다 — 4차 2단계처럼 (역할, 이름) 다중집합 비교를 사람이 본다.
- 동적 스크립트가 광고·분석 SDK 를 더 많이 돌린다 — 정책 게이트(이동)·`[mb-budget]`·settle 벽시계가 지킨다. 새 무한 사슬은 원인을 고친다(상한으로 덮지 않음 — 4차 원칙). 비콘 요청은 오프라인 재생이라 나가지 않는다.
- `nomodule` 폴백이 사라지면서 지금 보이던 요소가 사라질 수 있다(모듈 쪽이 다른 길로 그리면) — 사이트마다 판정.

### 노력 (3단계)

L (6.5일): 3a 0.5 · 3b 1.75 · 3c 1.25 · 3d 2.5 · 3e 0.5.

### 3단계 메모

"전" 라벨은 `r5-js-8`(2단계 끝 — 부록 D). 하위 부분을 하나씩 끝내고 부모 세션이 검증·커밋한다(3a → 3b → 3c → 3d → 3e). 3단계 표 밖 API **1/6**(3c `document.title`), 끼워 넣은 부분 **1/2**(3c2 — 시트의 문서 순서). 3단계의 ① 은 처음부터 D11 tsv(korea-kr `button:상세검색`)로 잰다 — `r5-js-8` 과 비교할 때 korea-kr 의 1/2 → 2/2 는 정의 변경 몫이다(엔진 아님).

**3a — 순서(2026-12-05 — 끝, 커밋 대기, `r5-load-3a`)**. 테스트 1503 → **1506**(+3 — 런타임 새 파일 `tests/script_loading.rs`: 문서의 3a 목록 그대로 `defer_runs_after_parse_before_domcontentloaded`·`async_runs_after_blocking_scripts`·`ready_state_sequence_matches_html` — 셋 모두 구현 전 실패 확인). `#[ignore]` 8 그대로.
- **한 것**(`state/mod.rs` `run_scripts`): 문서 스크립트에 `ScriptTiming`(`Blocking`·`Async`·`Defer`)을 붙여 나눈다 — `async`·`defer` 는 `src` 가 있을 때만(인라인 클래식은 둘 다 무시 — HTML), 둘 다 있으면 `async`. 순서: 파서 막는 스크립트(문서 순서) → `:target`(4b 그대로) → `readyState` `interactive` → async(문서 순서) → defer(문서 순서) → `DOMContentLoaded` → `complete` → `load`. 스크립트 하나를 돌리는 몸통은 `run_document_script` 로 뺐다(에러 줄·P1 카운터 그대로). `nomodule` 은 3d 까지 돈다(그대로), 모듈은 아직 안 돈다(3d).
- **구현에서 정한 것**(문서가 말하지 않은 자리):
  - **`readystatechange` 를 쏜다**: `readyState` 가 바뀔 때마다(`interactive`·`complete`) `document` 에서(버블 안 함 — HTML "update the current document readiness"). 전에는 값만 바뀌고 이벤트가 없었다. 테스트 `ready_state_sequence_matches_html` 의 순서가 이것까지 본다.
  - 3a 에는 동적 스크립트·시트가 아직 없으므로 "`load` 를 미루기"는 자리만 — 3b·3c 가 `DOMContentLoaded` 와 `complete` 사이에서 대기 작업을 비운다.
  - 막는 스크립트 사이의 작업 비우기(`execute_script` 끝의 `drain_pending_jobs` — 만기 타이머 포함)는 그대로다. 그래서 0ms 타이머는 지금처럼 다음 스크립트 **앞에** 돈다(Chrome 은 파싱이 이어지면 뒤로 밀림 — 전부터의 근사, 3a 범위 밖).
- **측정 `r5-load-3a`**(`r5-js-8` 과 같은 캐시, 오프라인, release): 요소 diff **0**·새로 닿지 않음 **0**(`diff r5-js-8 r5-load-3a` 비어 있음). 열 차이(시간 열 빼고)는 둘뿐 —
  - korea-kr `controls_found` 1/2 → 2/2: **D11 tsv**(정의 변경, 엔진 아님).
  - google: 같은 두 에러의 **순서만** 바뀜 — `og.asy`(gstatic, `async`)의 `not a function (near "_._DumpException")` 가 이제 막는 스크립트 뒤에 돌아 `xjs` 타이머의 `Error: zd` 보다 먼저 찍힌다(`js_first_error` 가 바뀜, ④ 분류는 둘 다 page-bug 그대로). 곁으로 스크립트가 넣는 `<style>` 이 늘어(`decl_kept` 5,073 → 5,276·`css_bytes` +3.6KB)·오프라인 미스 2 → 1(`xjs … md=2` 받기가 안 나감)·정의 안 된 커스텀 요소 10 → 11. 요소·기대 컨트롤(`link:gmail` 누락)은 그대로 — google 의 막힘은 3c 몫.
  - ① **7/20**(naver·daum·hani·kakaocorp·velog·google·enwiki — D11 정의, `r5-js-8` 의 D11 다시 판정과 같음) · ②′ 5b 0.0381 (126) · 0/52/1/73 그대로 · ②s 1/1 · ③ 클래식 255/268 (95.1%)·모듈 0/19·동적 0/52 그대로 · ④ 자동 0 · 1(apple `ResizeObserver`; docsrs `attachShadow` 는 D10 제외) 그대로 · 견고성 0/0/0 · `[mb-budget]` 0.
- **열린 것**:
  - **`window.onload =`·`document.onreadystatechange =` 이 안 쏜다**(전부터 — 3a 가 만든 것 아님): 이벤트 처리기 IDL 속성은 요소 프로토타입의 15 종류(`click`…`blur`)뿐이고 `window`·`document` 에는 없다. `addEventListener('load')`·`<body onload>`(요소에 붙음)와 달리 `window.onload = f` 는 그냥 속성으로 남는다. 3b 의 `script.onload`/`onerror`·3c 의 `link.onload` 도 같은 표에 `load`·`error` 가 있어야 한다(3b·3c 몫 — 속성 `onload="…"` 는 `install_inline_handlers` 가 이미 컴파일). `window`/`document` 쪽을 3b 에 같이 넣을지 — **부모 세션 확인 대기**(문서에 없는 표면).
  - **이월된 수화 불일치**(hani·velog·d2): 3단계 세부 항목의 "3단계 설계 결정 때 어느 쪽인지 정한다" — 3a 는 이것을 건드리지 않았다. 3b 뒤 라벨에서 hani·velog 의 #418 이 그대로인지 보고 정하자고 제안(**결정 대기**).

---

**3b — 동적 `<script>`(2026-12-05 — 끝, 커밋 대기, `r5-load-3b`)**. 테스트 1506 → **1520**(+14 — `tests/script_loading.rs`: 문서의 3b 목록 12 그대로 + 처리기 속성 증상 `window_and_document_handler_properties_fire` + 3a 순서의 "`load` 를 미룸" `window_load_waits_for_dynamic_script`. `git archive` 한 3a(`3de8590`)에 새 테스트 파일만 얹어 돌려 **12 실패·4 통과** 확인 — 통과 넷은 3a 셋과 `innerhtml_script_does_not_run`(전부터 안 돌았음); `window_load_waits_for_dynamic_script` 는 3b 구현 뒤 더해 처음부터 통과(동작은 `dispatch_global_event` 의 작업 비우기에서 옴 — 아래)). compat5 8 `#[ignore]` 뗌(`compat5_8_dynamic_script_does_not_run_today` 지움 — 합계 ±0) → ⑤ **8/12**. `#[ignore]` 7(퍼저 3 + compat5 9–12). 3단계 표 밖 API **0/6**, 끼워 넣은 측정 **0/2**.
- **한 것**:
  - `js/insertion.rs`(늘 켜진 삽입 감싸기)가 준비·실행을 한다. 준비하는 때는 문서 그대로 셋 — (i) 연결될 때(삽입 메서드 9개 — 목록은 AGENTS.md), (ii) 연결된 스크립트에 `src` 를 세울 때(`src` 세터·`setAttribute('src')`), (iii) 연결된 빈 스크립트에 글이 들어올 때(`text`·`textContent`·`innerHTML` 세터). 대상은 `createElement[NS]` 가 만든 "fresh" 스크립트뿐(파서·`innerHTML` 이 만든 것은 already-started). 준비는 한 번 — `src`·글 둘 다 없으면 시작 안 함(나중 (ii)·(iii) 를 기다림), 그 밖엔 결과와 상관없이 시작됨(다시 넣어도 안 돎 — `script_reinserted_does_not_run_twice`).
  - **인라인**: 훅 안에서 `Ctx` 로 평가(`eval_with_options` + 클래식 sloppy 옵션 — 문서 스크립트와 같음). `currentScript` 저장 → 설정 → 복원(`nested_dynamic_script_restores_current_script`), 마이크로태스크는 바깥 스크립트가 끝난 뒤. 에러는 `__mb_report_error('script', …)` — 같은 "Uncaught in script" 줄, 라벨 `{문서}#dynamic-{n}`(`error_location::is_inline_label` 이 `dynamic-n` 도 인라인으로 봄 — `display_url` 이 조각을 지우지 않게).
  - **외부**: 훅에서 `net::load_script`(막는 호출, 같은 캐시) → 작업 큐(`DynamicScripts`) → `drain_pending_jobs` 고리의 `run_script_tasks` 가 하나씩(`currentScript` = 그 요소, 끝나면 마이크로태스크 비움) → `__mb_script_settled` 가 `load`/`error`. 라벨은 문서 스크립트처럼 원래 `src` 값.
  - **처리기 속성(부모 세션 결정 2026-12-05 — 표 밖 API 아님, 3b·3c 가 쓰는 처리기 장치)**: 요소의 `handlerTypes` 에 `load`·`error`(모든 요소 — GlobalEventHandlers, `<script>`·`<link>`·`<img>` 를 포함), `window` 의 `onload`·`onerror`·`onresize`·`onscroll`·`onbeforeunload`(받기만, 쏘지 않음), `document` 의 `onreadystatechange` — 모두 15 종류와 같은 레지스트리(`event.rs` `defineHandler`). `onDOMContentLoaded` 는 명세에 없어 뺌. 3a "열린 것" 첫 항목이 이것으로 닫힘. 자원 이벤트는 `__mb_fire_resource_event`(버블·취소 안 함, 연결돼 있으면 경로에 document·window — 3c 의 `<link>` 도 이 길). `tagInterfaces` 에 `HTMLScriptElement`·`HTMLLinkElement` 를 더함(`instanceof`·프로토타입 세터 자리).
- **구현에서 정한 것**(문서가 말하지 않은 자리):
  - **큐 하나(FIFO)**: 받기가 막는 호출이라 "받은 순서" = 삽입 순서 — 기본 `async` 와 `async=false` 가 같은 큐로 같은 결과다(`async_false_scripts_run_in_insertion_order`). `script.async` 는 반사 + "강제 async"(만든 스크립트는 `true`, 세터가 끔 — HTML), `defer` 반사.
  - **`load` 는 스크립트가 던져도 쏜다**(받기가 됐으면 — HTML "execute the script element" 뒤 `load`). 받기 실패·200 아님·`data:`·`blob:`·빈 `src`·`http(s)` 밖 → `error`(작업, 콘솔 에러 줄 없음 — Chrome 은 네트워크 줄을 찍지만 스크립트 에러가 아님). `data:`/`blob:` 거절은 공통 규칙의 보안 항목("`data:`/`blob:` 에서 아무것도 실행하지 않음") — Chrome 과 다른 자리.
  - **형식**: JS MIME 형식이 아니면 시작만 하고 아무것도 안 함. `type=module` 은 세기만(`js_dynamic` 분모) — 3d 가 돌림. 동적 `nomodule` 은 3a 처럼 3d 까지 돈다.
  - **상한**: 2,000/문서(`MAX_DYNAMIC_SCRIPTS`) — 넘는 것은 시작만 하고 콘솔 경고 한 줄(`dynamic_script_chain_is_capped` — 스스로 다시 넣는 사슬).
  - **`load` 를 미루기(3a 순서의 괄호)**: 따로 만들지 않았다 — `dispatch_global_event` 가 이벤트 뒤 `drain_pending_jobs` 를 부르므로 `DOMContentLoaded` 리스너가 넣은 스크립트(와 그 `load`)가 `complete`·`load` 앞에 돈다(`window_load_waits_for_dynamic_script`). 같은 비우기가 만기 타이머도 돌리는 것은 전부터의 근사.
- **측정 `r5-load-3b`**(`r5-load-3a` 와 같은 캐시, 오프라인, release): **요소 diff 0·새로 닿지 않음 0**(`diff r5-load-3a r5-load-3b` 비어 있음). 견고성 0/0/0 · `[mb-budget]` 0.
  - ③ 동적 완주 **0/52 → 4/55**(hani 3/12·d2 1/3; 분모 +3 은 돈 스크립트가 다시 넣은 것). 나머지는 **오프라인 미스**: 동적 스크립트는 녹화 때 한 번도 받힌 적이 없다 → 미스 51 → **100**(새 미스는 모두 동적 스크립트와 그것이 부른 것 — yna 32 → 48·hani 2 → 11·daum 0 → 4·korea-kr 0 → 4 …). 3e 보충의 입력이다. 결과 열 `ok` → `ok*`(미스 있음)가 8곳(naver·daum·kakaocorp·korea-kr·kowiki·d2·enwiki·bbc).
  - ① **7/20 그대로**(naver·daum·hani·kakaocorp·velog·google·enwiki). 겨냥한 셋의 다음 겹: enwiki 는 `load.php` 동적 스크립트 3개가 미스(3e), google 은 동적 `xjs` 청크 미스(3e) + `link:gmail` 은 3c, naver 는 `ndp-core.js` 동적 미스 2(3e) + 모듈(3d).
  - ②′ 5b 0.0381 (126) · 0/52/1/73 · ②s 1/1 · ③ 클래식 255/268 (95.1%)·모듈 0/19 그대로 · ④ 자동 0 · 1 그대로.
  - **d2 새 에러 1**: 동적으로 들어온 `wcslog.js`(네이버 분석)가 `load` 리스너에서 `document.title.substring` — **`document.title` 이 `undefined`**(0단계 `r5-base` 메모·2단계 korea-kr 줄에 이미 적힌 표 밖 이름). ④ 분류는 page-bug(자동 — 목록 밖), 요소 diff 0. 넣으면 3단계 표 밖 1/6 — **넣지 않았다(결정 대기)**.
- **이월된 수화 불일치 다시 봄(부모 세션 요청 — `r5-load-3b`)**: **그대로**. hani React #418 ×9 + #425 ×1(같음), d2 #418 ×1(같음), velog 는 #446 뒤 클라이언트 렌더의 `removeAttributeNode`(timer callback `not a function` — 같음). 3b 가 바꾼 것 없음 — hani 의 동적 Next 청크(`_next/static/chunks/7526…`)는 오프라인 미스라 3e 뒤 다시 볼 자리. **결정 대기**(3단계 안에서 볼지·별도 조사로 뗄지).

**3b 뒤 결정(부모 세션 2026-12-05)**: (1) d2 의 `document.title` 은 **3단계 표 밖 1/6** 으로 넣는다(3c 와 같이 — 아래). (2) React #418(hani·velog·d2)은 **미룬다** — 모듈(3d)과 보충한 청크(3e)가 클라이언트 렌더를 바꾸므로 **3e 뒤 다시 보고** 별도 조사인지 끼워 넣은 부분인지 정한다. (3) 3b 가 오프라인 미스를 **51 → 100 으로 두 배**로 만들었다(동적 스크립트·그것이 부른 것 — 녹화 때 한 번도 받힌 적 없음) — **3e 의 보충 목록이 그만큼 커진다**(3d 의 모듈 그래프가 더 보탠다).

**3c — 동적 `<link rel=stylesheet>` + `document.title`(2026-12-05 — 끝, 커밋 대기, `r5-load-3c`)**. 테스트 1520 → **1528**(+8 — `tests/script_loading.rs` 7: 문서의 3c 목록 6 그대로 + `back_forward_restores_link_sheets`(기록이 링크 시트를 들고 다님 — 회귀 가드); `tests/js_api.rs` 1: `document_title_reads_and_writes_the_title_element`). `git archive` 한 3b(`04e4713`) 위에서 문서 목록 6 과 `document.title` 모두 **실패** 확인(테스트 도우미의 새 필드 한 줄만 빼고 돌림), 뒤/앞 가드는 3b 에서도 통과(옛 합친 문자열도 되살렸음). compat5 9 `#[ignore]` 뗌(`compat5_9_print_sheet_never_turns_on_today` 지움 — 합계 ±0) → ⑤ **9/12**. `#[ignore]` 6(퍼저 3 + compat5 10–12). 3단계 표 밖 API **1/6**(`document.title`), 끼워 넣은 측정 **0/2**.
- **한 것**:
  - **링크마다 시트**(`js/links.rs` `LinkSheets` — 런타임 하나에 하나): 링크(노드) → (절대 URL, CSS). 바깥 시트는 **살아 있는 트리에서 합친다** — 트리 순서로 `rel=stylesheet` 링크마다 지금의 `media` 로 `scope_sheet`, `disabled` 속성·`rel` 이 바뀜·떨어짐이면 뺌. 키(세대 + (노드, `media`) 목록)가 바뀔 때만 다시 파싱. 보기(`BrowserState::refresh_link_stylesheet` → `stylesheet`·`parsed_stylesheets[0]`, 인라인 `<style>` 과 같은 리비전 메모)와 `getComputedStyle`(`computed_style.rs` — 첫 시트)이 같은 합치기를 쓴다. `media` 를 바꾸면 **다시 받지 않고** 다시 스타일(google 모양 — `link_media_print_to_all_applies_sheet_without_refetch` 가 받기 1번을 셈).
  - **문서 링크**: 이동의 미리 받기를 링크마다로(`resource::load_link_sheets` → `LoadedDocument::link_sheets` 절대 URL → CSS — `HistoryEntry` 도 들고 다님), `install_document_with_links` 가 각 문서 링크에 붙인다(`install_document` 는 링크 없이 — 테스트·텍스트 문서). `load`(받음)/`error`(못 받음)는 **파서 막는 스크립트 뒤, `interactive` 앞에 한 번**(`fire_document_link_events`) — 시트는 처음부터 켜져 있다(스크립트를 막는 시트처럼 — 그래서 google 의 `if (l.sheet)` 가 동기로 참). 글꼴·`background-image` 미리 받기는 전처럼 불러올 때의 시트에서.
  - **동적 링크**: 늘 켜진 삽입 감싸기(3b 와 같은 곳 — "연결될 때 준비는 한 곳")가 `createElement` 로 만든 링크를 연결될 때, 그리고 연결된 링크의 `href`/`rel` 이 바뀔 때(`setAttribute`·`HTMLLinkElement` 세터) 준비한다: 막는 받기(`net::load_css` — 200·`text/css` 만, http(s) 만) → **작업**(`JsRuntime::run_link_tasks`)이 시트를 켜고 문서를 `touch()`(리비전 키 캐시가 모두 놓침) → `load`/`error`(`__mb_fire_resource_event` — 3b 의 길). 이미 같은 URL 로 켜진 링크를 옮기면 아무것도 안 함. 상한 500/문서(경고 한 줄). `window` 의 `load` 는 그 앞에 넣은 링크도 기다린다(같은 작업 비우기).
  - **`HTMLLinkElement`**: `href`(절대 URL)·`rel`·`media`·`type`·`as` 반사, `disabled`(불 반사), `sheet` — `null`(아직·실패·스타일시트 아님·떨어짐) 또는 `CSSStyleSheet` 모양(`href`·`ownerNode`·`media.mediaText`·`disabled`·`type`·`title`·`cssRules`/`rules` — 같은 출처면 빈 목록, 다른 출처면 `SecurityError`; 링크와 URL 마다 같은 객체).
  - **`document.title`(표 밖 1/6 — d2·korea-kr 의 `wcslog.js`)**: 첫 `<title>` 글의 ASCII 공백을 접고 자른 것, 세터는 그 글을 바꾸거나 `<head>` 에 `<title>` 을 만든다(머리 없으면 아무것도 안 함). 창 제목·관찰과는 이어 놓지 않았다.
- **구현에서 정한 것**(문서가 말하지 않은 자리):
  - `rel` 판정은 불러올 때 쓰던 것 그대로(값 전체가 `stylesheet` — 대소문자 무시). Chrome 의 토큰 판정(`"preload stylesheet"`·`alternate`)으로 바꾸면 측정이 같이 움직이므로 그대로 두었다.
  - **`innerHTML` 로 들어온 링크는 준비하지 않는다**(설계 결정 "Rust 쪽 파서 삽입은 준비하지 않는다" 그대로 — Chrome 은 받는다, 근사).
  - `sheet.disabled` 는 링크의 `disabled` 속성으로 근사(Chrome 은 따로 든다). 전역 `CSSStyleSheet` 는 내놓지 않았다(daum lottie-player 의 `CSSStyleSheet is not defined` 는 그대로 — 생성 가능한 시트는 표 밖).
  - 동적 시트의 글꼴·`background-image` 는 받지 않는다(이동 때만 — 근사).
- **측정 `r5-load-3c`**(`r5-load-3b` 와 같은 캐시, 오프라인, release): **요소 diff 0·새로 닿지 않음 0**(`diff r5-load-3b r5-load-3c` 비어 있음). 견고성 0/0/0 · `[mb-budget]` 0 · 미스 100 그대로.
  - **google**: `ogb_ss`(`media=print` → `onload` 로 `all`)가 이제 켜진다 — `media_wrong` 119 → 36·`media_rules` 152 → 70·`media_attr_sheets` 1 → 0. 그러나 **`link:gmail` 은 여전히 누락(① 그대로)** — 다음 겹(아래 양파 기록): 페이지 `<head>` 의 `<style>` 이 `.gb_Q,.gb_R{display:none}`, 본문 뒤쪽 `ogb_ss` 가 `.gb_R{display:block}` — 특정성이 같아 **문서 순서**로 갈리는데, 우리 캐스케이드는 모든 `<link>` 시트를 모든 `<style>` 앞에 둔다(`parsed_stylesheets` `[0]` 링크·`[1]` 인라인 — 오래된 근사). Chrome 에선 뒤에 온 `ogb_ss` 가 이겨 Gmail 이 보인다. `style_layout_ms` 5.6 → 5.7.
  - **d2·korea-kr**: `document.title` 로 `wcslog.js` 에러가 사라짐(d2 `js_first_error` `substring` → 없음, korea-kr 클래식 33 → 34/38·에러 5 → 4). 둘 다 대신 비콘(POST)을 보내려 해 `non_get_refused` 0 → 1(캐시는 GET 아닌 요청을 보내지 않음 — 정상).
  - ① **7/20 그대로**(naver·daum·hani·kakaocorp·velog·google·enwiki) · ②′ 5b 0.0381 (126) · 0/52/1/73 · ②s 1/1 · ③ 클래식 **256/268 (95.5%)**·모듈 0/19·동적 4/55 · ④ 자동 0 · 1 그대로.
- **열린 것 — google 의 다음 겹(결정됨 — 3c2)**: `<link>`·`<style>` 시트를 **트리 순서로** 캐스케이드하는 것. 문서 3c 의 "문서 시트 목록에 넣고"와 맞지만, 지금의 두 칸(`[0]` 링크·`[1]` 인라인)을 문서 순서의 시트 목록으로 바꾸는 일이라 모든 사이트의 캐스케이드가 같이 움직이고 probe(`css_bytes`·`defined_probe` 가 `[0]` 을 고쳐 씀)·`getComputedStyle` 도 따라 바뀐다. 표 밖 API 는 아님(엔진 근사). → **사용자 결정 "고치기" — 3c2 로 함**(아래).

**3c 뒤 결정(사용자 2026-12-05 "고치기" — 부모 세션 경유)**: google 의 다음 겹(링크·`<style>` 시트의 문서 순서)을 **3단계 끼워 넣은 부분 1/2 — 3c2** 로 고친다. 세부 항목의 "3c2".

**3c2 — 시트의 문서 순서(2026-12-05 — 끝, 커밋 대기, `r5-load-3c2`)**. 테스트 1528 → **1534**(+6 — `tests/script_loading.rs`: 문서의 3c2 목록 6 그대로). 구현 전 3c(`3b70fc3`) 위에서 **4 실패·2 통과** 확인 — 통과 둘(`later_style_beats_earlier_link`·`link_inserted_before_style_loses_to_it`)은 옛 순서(`<style>` 이 늘 뒤)로도 맞는 회귀 가드. 상태 단위 `inline_style_element_css_applies_to_render` 의 시트 수 단언을 2 → 1 로 바꿔 씀(빈 바깥 칸이 없어짐). `#[ignore]` 6 그대로, ⑤ 9/12 그대로.
- **한 것**:
  - **`js/sheet_list.rs` `SheetList`**: 캐스케이드가 받는 시트 목록을 문서 순서로 — `base_stylesheet`(있으면 맨 앞), 그다음 트리 순서로 `<style>` 마다 하나(그 `media` 로 감싼 글, 공백뿐이면 뺌)·켜진 `<link rel=stylesheet>` 마다 하나(지금의 `media` 로 감쌈, `disabled` 면 뺌 — 3c 규칙). 시트마다 원천(`<style>` 글 / (링크 노드, `LinkSheet::serial`, `media`))을 들고, 목록이 바뀌면 같은 원천의 파싱은 옮겨 쓴다(같은 자리 먼저, 아니면 쓰지 않은 같은 원천) — **새 원천만 파싱**. `LinkSheet` 에 `serial`(켜지거나 고쳐 쓴 세대)을 더했다.
  - **보기**: `BrowserState::refresh_stylesheets`(옛 `refresh_inline_stylesheet` — 같은 리비전 메모)가 목록을 고친다. `parsed_stylesheets` 는 이제 `[0]` 링크·`[1]` 인라인이 아니라 이 목록. `collect_inline_style_css` 는 지웠다(쓰는 곳이 없어짐).
  - **`getComputedStyle`**: `computed_style.rs` 가 같은 `SheetList` 로(바탕 = `set_page_css`).
  - **`BrowserState::stylesheet`** 는 바탕 + 링크 합친 글로 **남김** — 캐스케이드는 안 읽고, probe 의 `css_bytes`(합이라 값 그대로)·규칙 훑기용.
  - **`defined_probe` 시나리오 나**: `parsed_stylesheets[0]` 을 고쳐 쓰던 것을 `BrowserState::rewrite_link_sheets`(링크 시트를 원천에서 고쳐 쓰고 `touch()`)로 바꿨다. 모든 사이트의 `defined.txt`·`css.txt` 가 `r5-load-3c` 와 **바이트까지 같다**(같은 결과 확인).
- **구현에서 정한 것**: 캐스케이드(`style::cascade` 의 `rule_order` = 시트 순서 + 규칙 순서)와 `@layer` 순위(시트 순서로 합침)는 손대지 않았다 — 넘겨받는 목록만 바뀐다. `document.styleSheets` 는 내놓지 않았다(전부터 없음 — 표 밖).
- **측정 `r5-load-3c2`**(`r5-load-3c` 와 같은 캐시, 오프라인, release): **새로 닿지 않음 0**. 요소 diff 는 **google 하나**(-0 +2) — 아래 판정. 견고성 0/0/0 · `[mb-budget]` 0 · 미스 100 그대로. `style_layout_ms` 합 1,144 → 1,149(×1.004 — 시트 수가 는 비용은 보이지 않음; 30% 넘게 느려진 사이트 없음).
  - **google `+ link Gmail`·`+ link 이미지 검색`**: 머리 `<style>` 의 `.gb_Q,.gb_R{display:none}` 보다 본문 뒤쪽 `ogb_ss` 의 `.gb_R{display:block}` 이 이제 이긴다(문서 순서) — Chrome 첫 화면 위쪽 막대의 두 링크와 같음. **맞음**. 기대 컨트롤 2/3 → **3/3**(`link:gmail` 누락 해소), 요소 18 → 20·글 덩어리 6 → 8. 다른 열은 그대로(`decl`·`rule`·`css_bytes` 포함).
  - ① **7/20 → 6/20**(google 해소 — naver·daum·hani·kakaocorp·velog·enwiki) · ②′ 5b 0.0381 (126) · 0/52/1/73 그대로 · ②s 1/1 · ③ 클래식 256/268 (95.5%)·모듈 0/19·동적 4/55 그대로 · ④ 자동 0 · 1 그대로 · ⑤ 9/12.
  - 퍼저 30k(`MB_FUZZ_CASES=30000`, release): 통과 — 레이아웃 30,000 케이스 실패 0(가장 느린 174ms)·CSS 토큰 30,000 패닉 0·이미지 30,000 실패 0. (레이아웃 퍼저는 `mb-engine` 만 거치므로 3c2 의 `mb-runtime` 시트 목록은 직접 지나지 않는다 — 캐스케이드·`@layer` 순위가 그대로임을 다시 확인한 것.)

**3d — ES 모듈(2026-12-05 — 끝, `90b774e`, `r5-load-3d` — `:defined` 는 3e 뒤에 정함)**. 테스트 1534 → **1545**(+11 — `tests/script_loading.rs`: 문서의 3d 목록 11 그대로, 구현 전 **11 모두 실패** 확인). compat5 10 `#[ignore]` 뗌(`compat5_10_nomodule_fallback_runs_today` 지움 — 합계 ±0) → ⑤ **10/12**. 모듈이 안 돈다는 기대 둘을 3d 의미로 바꿔 씀: 상태 단위 `collect_script_sources_skips_non_classic_script_types`(모듈도 모임 — 클래식 + `ModuleInline`), `script_survey_counts_modules_and_nomodule_apart`(`nomodule` 은 이제 0 — 건너뜀). 골든 `compat5` 갱신 — `Legacy app` 링크가 빠짐(골든은 서버가 없어 모듈 `widget.js` 를 못 받으니 `Module app` 은 안 생김; 서버가 있는 compat5 10 은 `Module app` 을 찾음). `#[ignore]` 5(퍼저 3 + compat5 11–12).
- **한 것**(`js/modules.rs` 새 파일 — rquickjs 기능 `loader`):
  - **리졸버**(`HostResolver`): 기준 = 가져오는 쪽(모듈 이름 = 절대 URL, 클래식의 `import()` 면 그 라벨). 라벨은 **문서 URL 에 대어 푼다** — 상대 `src` 라벨(`js/a.js`)은 그 스크립트의 URL 이 되고 `{page}#inline-n` 은 문서 URL 이 된다(문서가 말한 "라벨 → 절대 URL 표"와 같은 결과, 표 없이). 그다음 합친 import map(범위 → `imports`, 접두 규칙은 대상 밖으로 못 나감) → URL 모양 지정자, 못 풀면 `TypeError`. 결과가 `http(s)` 가 아니면 거절(`data:`·`blob:`·`javascript:`).
  - **import map**: 여러 개를 합침 — 이미 있는 규칙·이미 푼 지정자(접두 포함)에 걸리는 새 규칙은 버림. 문서의 `type=importmap` 은 파서 막는 자리에서, 동적으로 넣은 것은 삽입 감싸기에서(`src` 있는 것은 무시). JSON 은 QuickJS `JSON.parse` 로.
  - **로더**(`HostLoader`): 미리 받은 진입 본문, 아니면 막는 **`net::load_module_script`**(새 — `load_script` 와 같은 요청 종류·같은 캐시, 200 + HTML 의 JavaScript MIME 목록만). `net::load_script` 는 그대로(관대). 미리 받기(`resource::load_scripts`)는 `type=module` 의 `src` 를 `load_module_script` 로 받는다.
  - **상한**: 모듈 1,000/문서·깊이 64(진입 아래) — 넘으면 `TypeError` 거절 + 콘솔 경고 한 줄(`module_graph_is_capped` — 80 단 정적 사슬).
  - **평가**: 문서 모듈(외부·인라인)은 `defer` 무리(`async` 속성이면 async 무리), 문서 순서. 외부는 `Module::import(URL)`(진입은 import map 을 안 거침 — `src` 는 URL), 인라인은 라벨 `{page}#module-n`(클래식 `#inline-n` 번호는 그대로 — 측정의 에러 위치가 안 흔들리게; `error_location::is_inline_label` 이 `module-n` 도 인라인으로 봄)으로 컴파일 → `eval`. 마이크로태스크를 비운 뒤 Promise 상태: 거절이 `Failed to fetch module…` 이면 **요소의 `error`**(Uncaught 줄 없음), 아니면 같은 "Uncaught in script:" 줄(라벨 = 모듈 URL — `module_evaluation_error_reports_module_url`). 외부는 그다음 `load`(던져도 — HTML). `currentScript` 는 `null`, 모듈은 늘 strict. 동적 `<script type=module>`(외부·인라인)은 3b 의 작업 큐로(인라인 모듈도 작업 — HTML), 동적 상한 2,000 을 같이 씀.
  - **`nomodule`**: 모듈이 도니 클래식 `nomodule` 은 문서·동적 모두 건너뜀(HTML "prepare the script element") — ③ `js_nomodule` 은 이제 0/0.
  - **`import.meta.url`**: 문서는 "로더가 `module.meta()` 로 세운다"고 했지만 rquickjs 0.14 의 `meta()` 는 **평가가 끝난 모듈에만** 있다(`Module<Evaluated>`) — 최상위의 `new URL('./x', import.meta.url)` 에는 늦다. 그래서 `modules::compile` 이 `Module::from_load_fn` + `compile_pending`(QuickJS FFI: `JS_Eval` 컴파일만 → `JS_GetImportMeta` → `url` 세움 — quickjs-libc 의 `js_module_set_import_meta` 와 같은 일)으로 컴파일한다. **이 저장소의 두 번째 `unsafe`**(안전 근거 주석 — AGENTS.md "unsafe" 줄에 적음, 리뷰 완료 2026-12-05: `Module::declare` 와 같은 처리). 결과는 문서와 같다(인라인 모듈은 문서 URL).
- **구현에서 정한 것**: 그래프 아래쪽 받기 실패도 진입 요소의 `error`(Chrome 과 같음), 지정자 풀기 실패는 Uncaught 줄(Chrome 도 예외로 보고). 최상위 `await` 로 기다리는 모듈은 `load` 만 쏘고 나중 거절은 보고하지 않는다(근사). `<link rel=modulepreload>` 무시(D2). CORS 검사 없음(D2).
- **측정 `r5-load-3d`**(`r5-load-3c2` 와 같은 캐시, 오프라인, release): **요소 diff 0·새로 닿지 않음 0**(`diff r5-load-3c2 r5-load-3d` 비어 있음). 견고성 0/0/0 · `[mb-budget]` 0 · 패닉 0. `load_ms` 합 4,964 → 5,157(+4%) · `style_layout_ms` 1,149 → 1,158.
  - ③ **모듈 0/19 → 7/19**(mdn 5/5 · bbc 1/1 · github 1/6; naver 0/2 · apple 0/5 는 그래프가 덜 받힘·평가 에러) · 동적 4/55 → **4/58**(naver 동적 모듈 +3, 오프라인 미스) · 클래식 256/268 → **252/264**(`nomodule` 넷 — hani·velog·d2·bbc 가 분모에서 빠짐; 완주 비율 95.5% 그대로).
  - **`nomodule` 사이트(hani·velog·d2·bbc)**: 폴백이 빠진 요소 diff **0**(넷 모두 — 판정 기준 표의 행). bbc 는 모듈이 돌아 스타일을 넣음(`decl_kept` 2,123 → 2,268·`css_bytes` +4.6KB·`media_applied` 8 → 21), 요소 diff 0.
  - **오프라인 미스 100 → 141**(+41 — 모듈 그래프의 정적·동적 청크: mdn 0 → 23 · naver 2 → 8 · github 5 → 10 · apple 2 → 6 …) — **3e 의 보충 목록이 더 커진다**. mdn 의 콘솔 에러 0 → 13 은 페이지가 `import()` 실패를 잡아 찍는 `console.error`("couldn't load code for <mdn-…>")다(미스 몫).
  - **apple 새 에러 1**: 새로 도는 번들 `endless-entertainment-gallery.built.js` 의 `not a function (near "e.getPropertyValue")` — `getComputedStyle`·`el.style` 은 `getPropertyValue` 가 있으므로 다른 객체(미확인). ④ 자동 분류 page-bug(+1), ① 대상 아님 — 양파 기록.
  - ① **6/20 그대로**(naver·daum·hani·kakaocorp·velog·enwiki) · ②′ 5b 0.0381 (126) · 0/52/1/73 그대로 · ②s 1/1 · ④ 자동 0 · 1 그대로 · ⑤ **10/12**.
- **N5 다시 보기(`:defined` — 사용자 결정 지점)**: 정의 안 된 커스텀 요소 **44 그대로**(`r5-load-3c2` 와 같음 — hani 1 · google 11 · mdn 22 · github 10; `r4-final` 42). 모듈이 정의를 채우지 못했다 — mdn 의 `mdn-*` 정의는 동적 `import()` 청크(오프라인 미스)에 있고, github 는 모듈 1/6 만 완주(미스 js 5). **23 사이트 모두 `나 → 가` 잃음 0·얻음 0**, 살아 있는 숨김 규칙(`:not(:defined)` + 숨김) 0 — 지금 코퍼스에서 `:defined` 를 명세로 되돌려도 관찰이 바뀌지 않는다. 3e 보충이 청크를 채우면 정의 수가 바뀔 수 있다.
- **3d 뒤 결정(사용자 2026-12-05 "3e 뒤에 정하기", 부모 세션 경유)**: `:defined` 는 **지금 동작 그대로 둔다**(항상 참 — 4차 N5 `나`). 근거: `r5-load-3d` 에서 모듈은 7/19 만 완주했고 mdn·naver·github·apple 의 모듈 청크가 오프라인 미스(141 중 모듈 그래프 몫)로 빠져 있어, 정의 안 된 커스텀 요소 44 가 "정의가 안 와서"인지 "정의가 안 받혀서"인지 아직 가를 수 없다. **3e 재수집이 모듈 청크를 채운 뒤(`r5-load-sup`) N5 를 다시 재고** 그때 정한다 — 다시 잴 것: 정의 안 된 커스텀 요소 수, `나 → 가` 바뀔 요소(사이트별), `:defined` 를 실제로 따르면 숨는/드러나는 요소 diff. 그 전까지 `defined_probe` 측정은 라벨마다 그대로 남긴다.

**3e — 보충 준비(2026-12-05 — 목록만, 네트워크 없이; 받기는 사용자 확인 "규칙대로 받기" 뒤 — 아래 "3e — 보충")**. 네트워크 없이 한 것만: `refetch-list r5-load-3d`(4차 N6 필터 그대로) → `compat-cache/corpus/r5-load-3d/refetch-list.tsv`.
- **크기**: 오프라인 미스 **141** → 목록 **113 줄**(N6 가 뺀 것 22 — yna 21 · bbc 1, 모두 문서와 다른 호스트의 `fetch`) → 고유 URL **108**(사이트를 건너 겹치는 광고·분석 스크립트 4 개가 5 줄 더 — `record --refetch` 는 줄마다 받으므로 첫 줄만 남긴 `refetch-list.dedup.tsv` 를 씀, 권고). `search.naver.com` **0**.
- **종류**(113 줄): 스크립트 84(그중 **3d 에서 새로 생긴 모듈 그래프 청크 35** — mdn 23 · naver 5 · github 3 · apple 2 · daum 1 · cratesio 1; 나머지 49 는 3b 의 동적·클래식) · xhr 12 · 그림 9 · CSS 6 · fetch 2 · 문서 0 · 폰트 0.
- **사이트별**(줄): yna 27 · mdn 23 · hani 11 · github 8 · naver 7 · cratesio 7 · apple 4 · daum 4 · korea-kr 4 · kakaocorp 3 · kowiki 3 · enwiki 3 · bbc 2 · d2 2 · google 2 · microsoft 2 · hn 1. 호스트 35 · 출처(origin) 34.
- **robots(마지막으로 받아 둔 파일 기준, 오프라인 판정 — 받을 때는 출처마다 새로 받음)**: 허용 57 줄(12 호스트 — mdn·crates.io·github.com·en/ko wikipedia·hn·apple·google·r.yna·ssl.pstatic(403=제한 없음)·t1.kakaocdn(404)·hani 일부), **차단 11 줄**(`www.yna.co.kr` `Disallow: /*?*cp=` 9 xhr · `www.hani.co.kr` `Disallow: /api/` 2 xhr — 받을 때 `blocked` 로만 남음), **모름 45 줄**(22 호스트 — 대부분 광고·분석: ad.yna 13 · googletagmanager 4 · doubleclick 3 · facebook 3 · github 자산 3 등; 받아 둔 robots 없음).
- **4차에 이미 다시 받아 본 URL 7**: github 그림 5(그때 404 — 그대로 둠) · microsoft 2(그때 robots 차단/받기 실패).
- **보폭**(D1 · `refetch_list_file` 그대로): 순차, 요청마다(robots 포함) **2 초** 간격, GET 만, 재시도 없음(429 는 적고 둠), 200 일 때만 캐시 덮기, 출처마다 robots.txt 를 새로 받음(`robots/refetch-<stamp>/`), UA 는 녹화 때와 같은 기본 Chrome UA. 요청 수 ≤ robots 34 + URL 108 = **142**(차단 줄은 받지 않음) → 약 **5–6 분**.

**3e — 보충(2026-12-05 — 받기 끝, 측정 끝, **멈춤: ②′ intercepted 73 → 84** — 결정 대기)**. 사용자 확인 "규칙대로 받기"(부모 세션 경유 — N6 그대로, 광고·분석 스크립트 포함). `record --refetch refetch-list.dedup.tsv`(108 URL, robots 는 `robots/refetch-20261205T092151Z/` 에 새로 받음).
- **받기 결과(108)**: 200 저장 **77** · 404 **5**(github 그림 — 4차와 같음, 옛 항목 유지) · 429 **5**(ko.wikipedia `load.php` 3 · en.wikipedia 2 — 옛 항목 유지, 재시도 없음) · robots 차단 **19**(www.yna.co.kr `Disallow: /*?*cp=` 9 · www.hani.co.kr `Disallow: /api/` 2 · sstatic.naver.net 2 · pm.naver.net 2 · pm.pstatic.net 1 · static.dable.io 1 — 이 넷은 `Disallow: /` · assets.onestore.ms · az725175.vo.msecnd.net — robots 받기 실패(000) = 전부 금지) · 오류 **1**(www.clarity.ms — `Peer disconnected`) · **실패 1**(`rum.beusable.net` 비콘 — 응답을 끝내지 않아 11.5 분 멈춤, 부모 세션이 자식 프로세스를 죽임, 재시도 없음, `supp_status` 빈칸). 받기 도구에 요청 시간 제한이 없다 — AGENTS.md 에 함정 한 줄. N6 가 뺀 22 는 `skipped` 줄로 남음.
- **옛 엔진 `r5-base-sup`(측정함 — 유도 아님)**: E0463 은 메인 `target/` 의 같은 해시 `librquickjs_macro-067aba414978e0a2.dylib` 를 `target/r5-stage0-src/target/release/deps/` 에 복사해 풀림(다른 세션 메모의 우회 — 원인은 여전히 미확인). 사이트 목록은 D11 뒤의 것. `r5-base` 대비: 요소 diff **0**, 바뀐 것은 korea-kr 기대 컨트롤(D11 정의 변경)과 crates.io CSS 뿐 — 옛 엔진은 3단계가 낳는 요청을 내지 않으므로 보충의 영향이 없다. 값: ③ 클래식 244/272 · 모듈 0/19 · 동적 0/36, ②′ 옛 열 intercepted 73 · offscreen_x 1 · clipped(5) 58, 체크박스·라디오 ours 0 → **5b = hidden 0 · clipped 58 · offscreen_x 1 · intercepted 73**(`r5-base` 와 같음 — 같은 규칙으로 정확), ④ `r5-base` 그대로.
- **`r5-load-sup`(현재 엔진, `r5-load-3d` 대비)**: 견고성 panic/timeout/settle 0 · `[mb-budget]` 0, ok 4 → 6 · ok* 17 → 15. **요소 diff: yna +12(이름 없는 링크 — 광고 스크립트가 그린 것) · apple +11(전역 내비 `button "… menu"` — 새로 받은 모듈 1/5 가 돎), 빠진 것 0, 새로 닿지 않음 0.** `style_layout_ms` 합 ×1.03.
  - ① **6/20 그대로**. ③ 클래식 256/268 그대로 · **모듈 7/19 → 8/19**(apple) · **동적 4/58 → 45/75**. ④ 그대로(첫 docsrs `attachShadow` · 어느 줄 + apple `ResizeObserver`).
  - **②′ 5b: intercepted 73 → 84(+11 — apple 의 새 메뉴 버튼 11 모두 `intercepted:other` ours, 히트 테스트가 옆 `a.globalnav-link.globalnav-submenu-trigger-link` 를 고름) · clipped 52 → 55(+3 — yna 새 광고 링크) · offscreen_x 1 그대로.** 목표 창 "intercepted ≤ `r5-base-sup`(73)" 를 넘음 → **멈춤 규칙에 걸림**. 새 요소가 처음부터 닿지 않는 것이라 "새로 닿지 않음"(있던 요소가 잃음)은 0 이다. Chrome 에서 이 버튼이 닿는지(키보드 포커스 때만 보이는 펼침 버튼일 수 있음 — 확인 안 함)는 실사이트 확인이 필요해 하지 않았다.
  - 오프라인 미스 141 → **84**(새로 돈 청크가 또 요청 — github 자산 5 · apple 3 · yna `ars`/`cf-api` fetch 17(N6 제외) 등).
  - 새 페이지 에러(모두 page-bug, `Uncaught` 는 hani 1): hani `cannot read property 'search' of undefined`(doubleclick `gpt` — 광고 스크립트, load 리스너) · yna +2 · daum +1 · google +1 · bbc 콘솔 +1.
- **N5 다시(`:defined` — 사용자 결정 지점)**: 정의 안 된 커스텀 요소 **44 그대로**(hani 1 · google 11 · mdn 22 · github 10). mdn 은 이제 미스 0·모듈 5/5 인데도 정의가 안 된다 — 청크마다 **`ReferenceError: CSSStyleSheet is not defined`**(Lit 의 생성 가능한 스타일시트, 표 밖 API — 페이지가 잡아 `console.error` 로만 남아 ④ 분류에 안 잡힘) 11 · `not a function` 1. **23 사이트 모두 `나 → 가` 잃음 0 · 얻음 0**, 살아 있는 숨김 규칙 0 — 보충 뒤에도 `:defined` 를 명세로 되돌려도 관찰이 바뀌지 않는다.
- **React #418 다시(hani·velog·d2)**: 보충 전후 같음 — hani #418 ×9 · #425 · #423(수화 실패 → 클라이언트 렌더, 요소는 그려짐), d2 #418 + `TypeError: not a function`(오류 화면 버튼 +2), velog 는 수화 포기 뒤 `removeAttributeNode`(표 밖 — 사용자 "안 쓰기"). 불러오기 모델(3a–3e)이 바꾼 것 없음.

**3e 멈춤 뒤 결정(사용자 2026-12-05, 부모 세션 경유 — 셋 모두 권고대로)**:
1. **apple ②′ — "캐시로 요소별 판정 (권고)"**: 새 apple 전역 내비 `button "… menu"` 11 개를 실사이트 방문 없이 캐시된 DOM·CSS 로만 요소마다 판정한다(D9 목표 창의 "요소마다 browser-too 로 판정" 줄). 요소마다 계산된 상자·`opacity`/`visibility`/`pointer-events`/`z-index`/`position`, 그것을 만든 규칙, 히트 테스트가 고르는 것을 적고 browser-too(Chrome 에서도 마우스로 못 닿음) 또는 ours 로 가른다. ours 가 하나라도 있으면 엔진을 건드리기 전에 원인과 함께 멈춤·보고.
2. **`:defined` — "CSSStyleSheet 먼저 조사 (권고)"**: mdn 청크·daum `lottie-player` 가 `CSSStyleSheet` 를 어디서 어떻게 쓰는지(전역 존재·`new CSSStyleSheet()`·`replace`/`replaceSync`·Document/ShadowRoot 의 `adoptedStyleSheets`·`instanceof`), 기능 검사로 `<style>` 폴백이 되는지를 오프라인으로 보고, 막힘을 푸는 가장 작은 API 면과 비용을 어림한다. **구현하지 않는다** — 3단계 표 밖 2/6 으로 넣을지는 그 보고 뒤 사용자가 정한다. `:defined` 자체는 그때까지 미정.
3. **React #418 — "별도 조사로 (권고)"**: 5차 본선에서 빼서 별도 조사 항목으로 옮긴다(아래 "별도 조사 — 수화 불일치"). 3단계 끼워 넣은 부분은 **1/2 그대로**.

- **사고 — 허락 없는 실사이트 요청 5(2026-12-05 18:44, 이 세션의 실수)**: apple 판정용 임시 예제(캐시된 apple 를 열어 `getComputedStyle` 을 읽는 것 — 지금은 지움)를 `MB_NET_CACHE` 만 주고 돌렸다. 캐시 전용 스위치는 `MB_NET_CACHE_OFFLINE=1` 인데 없는 이름(`MB_NET_OFFLINE`)을 줘서 캐시 미스가 네트워크로 나갔다 — **www.apple.com 홈페이지 스크립트 5 개를 GET**(robots 확인·간격 없음, 각 200, 258–1,921 B). 그 5 항목(`.body`/`.meta`)은 캐시에서 빼서 세션 scratchpad 로 옮겼고(지우지 않음), `index.tsv` 의 5 줄도 같이 뺌(사본 보관). 확인: 같은 엔진으로 다시 잰 `r5-load-sup-check` 가 `r5-load-sup` 와 요소·열 모두 같음, 그 실행 뒤 캐시에 새 파일 0. **교훈**: 캐시를 여는 임시 실행에는 반드시 `MB_NET_CACHE_OFFLINE=1`(코퍼스 `run` 은 스스로 켬).

**3e 결정 1 — apple ②′ 요소별 판정(2026-12-05 — 캐시 전용 다시 잼, 끝: 11 모두 browser-too)**. 사용자 "캐시 전용으로 계속". 임시 예제(지움)는 시작할 때 `MB_NET_CACHE_OFFLINE`·`MB_NET_CACHE` 가 없으면 멈추게 했고(이름은 `net/cache.rs` 에서 grep 으로 확인), 실행 뒤 캐시에 새 파일 0, 캐시 미스 3(격리한 apple 항목 — 오프라인이라 거절됨).
- **규칙(캐시된 `globalheader.css`)**: `#globalnav .globalnav-item .globalnav-submenu-trigger-button {position:absolute; top:0; display:flex; width:22px; height:100%; pointer-events:none; inset-inline-end:-7px}` — **`:focus-visible` 일 때만** `pointer-events:auto; z-index:1`, 아이콘 `.globalnav-submenu-button-icon` 은 `opacity:0`(`:focus-visible` 에서만 1). `@media (max-width: 833px)` 에서 `display:none`(뷰포트 1280 이라 보임). 키보드 사용자를 위한 펼침 버튼이다.
- **우리 엔진(요소마다 같은 모양)**: `position:absolute` · `display:flex` · **`pointer-events:none`** · `z-index:auto` · `opacity:1` · `visibility:visible` · 아이콘 `opacity:0`. 상자 22×44, 옆 링크(`a.globalnav-link.globalnav-submenu-trigger-link`, `position:relative`, `z-index:1`, `pointer-events:auto`)의 오른쪽 끝에 겹침. 히트 테스트는 그 링크에 떨어짐.

  | 버튼 | 상자(x,y,w,h) | 중심 x | 링크 상자 | 중심이 링크 안? |
  |---|---|---|---|---|
  | Store menu | 206,0,22,44 | 217 | 175–221 | 예 |
  | Mac menu | 269,0,22,44 | 280 | 245–284 | 예 |
  | iPad menu | 334,0,22,44 | 345 | 309–349 | 예 |
  | iPhone menu | 412,0,22,44 | 423 | 373–427 | 예 |
  | Watch menu | 488,0,22,44 | 499 | 452–503 | 예 |
  | Vision menu | 565,0,22,44 | 576 | 528–580 | 예 |
  | AirPods menu | 649,0,22,44 | 660 | 605–664 | 예 |
  | Home menu | 722,0,22,44 | 733 | 688–737 | 예 |
  | Entertainment menu | 840,0,22,44 | 851 | 762–855 | 예 |
  | Accessories menu | 948,0,22,44 | 959 | 880–963 | 예 |
  | Support menu | 1032,0,22,44 | 1043 | 987–1047 | 예 |
- **판정: 11 모두 browser-too** — Chrome 에서도 `pointer-events:none` 이라 마우스 히트 대상이 아니고(그 점의 히트는 아래 링크), 마우스로는 못 닿는다(`Tab` 포커스 때만 쓰임). 도구가 `ours` 로 센 것은 P2b 분류가 "자기 자신이 `pointer-events:none`" 을 browser-too 로 보지 않기 때문(hani 라디오 +7 때와 같은 틈 — `obs_pointer_none` 18 → 29 가 같은 11). 엔진 회귀 아님.
- **다시 센 ②′ 5b(`r5-load-sup`)**: hidden 0 · clipped 55(참고만) · offscreen_x 1 · **intercepted 84 − 11 = 73** → 목표 창 **≤ `r5-base-sup` 73 ✅**, offscreen_x 1 ≤ 1 ✅. unreachable 140 → 129. (도구 열은 그대로 84 — 분류 규칙을 고치는 것은 측정 변경이라 하지 않음; 고칠지는 결정 사항.)

**3e 결정 2 — `CSSStyleSheet` 조사(2026-12-05 — 오프라인, 구현 안 함)**. 사용자 "CSSStyleSheet 먼저 조사 (권고)".
- **누가 쓰나**: mdn 은 Lit 3(`@lit/reactive-element` — 청크 `4585`, 11 개 `mdn-*` 정의 청크가 가져다 씀), daum 은 `lottie-player-2.0.2.js` 에 묶인 Lit 2. 둘 다 Lit 의 `css-tag` 그대로다.
- **기능 검사**: `ShadowRoot && (ShadyCSS 없음 || nativeShadow) && "adoptedStyleSheets" in Document.prototype && "replace" in CSSStyleSheet.prototype` — 우리 엔진에서는 앞쪽에서 거짓이 되어 **`<style>` 폴백 경로**를 고른다(이 줄은 안 깨짐).
- **깨지는 곳**: 폴백 경로의 `getCompatibleStyle` — `t => t instanceof CSSStyleSheet ? … : t`. 클래스의 `static styles` 를 정리할 때(정의 시점 — mdn 은 `customElements.define` 안, daum 은 스크립트 최상위 `lottie-player:20:1280`) **전역 `CSSStyleSheet` 가 없어서 `ReferenceError`**. 쓰는 것은 **`instanceof` 뿐** — `new CSSStyleSheet()`·`replace`/`replaceSync`·`adoptedStyleSheets` 는 이 경로에서 안 닿는다(채택 경로 `adoptedStyleSheets = …` 는 기능 검사가 참일 때만).
- **가장 작은 면**: 전역 `CSSStyleSheet` 하나 — 이미 3c 의 `link.sheet` 용으로 `insertion.rs` 안에 있는 생성자(부르면 `TypeError: Illegal constructor`, 프로토타입에 `replace` 없음)를 `globalThis` 에 내놓기. `"replace" in CSSStyleSheet.prototype` 이 거짓이라 기능 검사는 그대로 폴백을 고르고, `instanceof` 는 거짓 → CSS 문자열 경로. 비용: 몇 줄 + 테스트 1(전역 있음 · `link.sheet instanceof CSSStyleSheet` · `replace` 없음 · `new` 는 던짐). 명세의 생성 가능한 시트(constructable)는 아님 — 부분 근사. github 의 쓰임 둘은 이미 안전(`core` 는 `new CSSStyleSheet` 를 `try` 로 감쌈, `code-view` 는 `typeof CSSStyleSheet` 검사).
- **그 다음 막힘(예상 — 돌려 보지 않음)**: 정의는 성공한다 → `customElements.get` 이 차서 N5 의 정의 안 된 수가 줄어든다(mdn 22 의 대부분, 정의 청크가 다른 이유로 깨지지 않는 한). 하지만 연결 때 Lit 의 `createRenderRoot()` 가 `this.shadowRoot ?? this.attachShadow(…)` 를 부른다 — **`attachShadow` 는 D10 이 6차로 뺀 Shadow DOM** 이라 `TypeError: not a function` 으로 `connectedCallback` 이 멈추고 **아무것도 그리지 않는다**(빛 DOM 렌더 덮어쓰기는 mdn 에 없음; lottie 의 `disable-shadow-dom` 은 daum 이 안 씀). 결과: 관찰·①②③ 은 그대로, 콘솔 에러 모양만 바뀜(mdn "couldn't load code" 11 → 요소별 `attachShadow` 오류 — ④ 의 어느 줄에 mdn `attachShadow` 가 생길 수 있음, D10 제외 대상).
- **결론**: 전역 하나로 `ReferenceError` 는 풀리지만 렌더를 푸는 것은 Shadow DOM(6차)이다. 넣으면 **표 밖 2/6**, 효과는 N5 정의 수(와 그에 따른 `:defined` 판단)뿐이고 에이전트 지표 변화는 없을 것으로 본다. `:defined` 는 여전히 미정(사용자 결정 대기).

**3e 결정 2 뒤 — 사용자 결정(2026-12-05, 부모 세션 경유): `CSSStyleSheet` "넣기" — 3단계 표 밖 2/6**. 범위: `insertion.rs` 안에 3c 의 `link.sheet` 용으로 이미 있는 `CSSStyleSheet` 클래스를 **그대로 전역(`globalThis.CSSStyleSheet`)으로 내놓는 것뿐**. 생성자는 지금처럼 `TypeError: Illegal constructor`(생성 가능한 시트 아님), **`replace`·`replaceSync`·`adoptedStyleSheets` 는 넣지 않는다**(Lit 의 기능 검사가 그대로 `<style>` 폴백을 고르게). 측정 `r5-load-sup2`(캐시 전용) 대비 `r5-load-sup`, 그 뒤 N5 다시 재고 `:defined` 를 숫자와 함께 사용자에게 올린다.

**3e — 전역 `CSSStyleSheet`(표 밖 2/6, 2026-12-05 — 끝, `3167e8c`, `r5-load-sup2`)**. 테스트 1545 → **1546**(+1 `tests/script_loading.rs` `css_style_sheet_is_a_global_without_constructable_parts` — 전역이 함수·열거 안 됨·`{}` 는 인스턴스 아님·`replace`/`replaceSync`/`document.adoptedStyleSheets` 없음·`new` 는 `TypeError`·로드된 `link.sheet instanceof CSSStyleSheet` 참; 구현 전 **실패**(`"undefined"`) 확인). 한 것: `insertion.rs` 의 기존 클래스를 `globalThis.CSSStyleSheet`(쓰기·설정 가능, 열거 안 됨 — WebIDL 인터페이스 객체 모양)로 내놓음, 그 밖은 그대로. 레이아웃·뷰·히트 코드 안 건드림 → 퍼저 안 돌림. clippy `-D warnings`·fmt 깨끗.
- **측정 `r5-load-sup2`**(`r5-load-sup` 와 같은 캐시, `MB_NET_CACHE` + `MB_NET_CACHE_OFFLINE=1`, 실행 뒤 캐시 새 파일 0): 견고성 panic/timeout/settle 0 · `[mb-budget]` 0. **요소 diff 0 · 새로 닿지 않음 0.** 바뀐 사이트 둘:
  - **mdn**: 정의 안 된 커스텀 요소 **22 → 0**(14 태그 모두 정의됨). 예상대로 연결 때 Lit `createRenderRoot` 가 **`this.attachShadow` 에서 멈춤**(`TypeError: not a function` — Uncaught 14 종류, 콘솔 13 → 23) → 그리는 것은 그대로(요소 diff 0). `js_first_error`·④ 첫/어느 줄에 mdn `attachShadow`(D10 이 뺀 API — 목표 계산 제외). 미스 0 → 1(`/api/v1/whoami` fetch — 이제 정의된 컴포넌트가 냄, 캐시에 없음). result ok → ok*.
  - **daum**: `lottie-player` 스크립트가 끝까지 돔(클래식 16/18 → **17/18**), `CSSStyleSheet is not defined` 사라짐(Uncaught 3 → 2). 요소 그대로.
- **지표**(`r5-load-sup2`, 합계는 crates.io 제외):
  - ① **6/20**(naver·daum·hani·kakaocorp·velog·enwiki — 그대로).
  - ②′ 5b(도구 열): hidden 0 · clipped 55 · offscreen_x 1 · intercepted 84 (unreachable 140) — 그대로. **사람 재분류(3e 결정 1 — apple 메뉴 버튼 11 browser-too)**: intercepted **73 ≤ `r5-base-sup` 73 ✅** · offscreen_x **1 ≤ 1 ✅** · unreachable 129.
  - ②s **1/1 (100%)** 그대로.
  - ③ 클래식 **257/268 (95.9%)**(+1 daum) · 모듈 **8/19** · 동적 **45/75**.
  - ④ 새 목록: 첫 = mdn `attachShadow` · docsrs `attachShadow`, 어느 줄 = 그 둘 + apple `ResizeObserver` → **D10(`attachShadow`) 빼면 첫 0 · 어느 줄 1** — 목표(첫 ≤1 · 어느 줄 ≤3) 안.
  - ⑤ **10/12** 그대로(`#[ignore]` 된 끝 상태 둘 — 4단계 몫).
- **N5 다시(`:defined` — 사용자 결정 지점, 숫자)**: 정의 안 된 커스텀 요소 **44 → 22**(mdn 22 → 0; 남은 것 github 10 — `react-app`·`react-partial` 4·`turbo-frame`·`tool-tip`·`cookie-consent-link` 2·`ghcc-consent`, google 11 — `g-menu`·`g-menu-item` 8·`g-popup`·`g-snackbar`(정의 스크립트가 코퍼스에 없음), hani 1). **23 사이트 모두 `나 → 가` 잃음 0 · 얻음 0**, 살아 있는 숨김 규칙(`:not(:defined)` + 숨김) **0**. `:defined` 를 쓰는 규칙은 github 둘뿐 — `themed-picture:defined { visibility:hidden }`(정의된 것을 숨김 — `themed-picture` 는 정의 안 된 목록에 없음)·`query-builder:not(:defined) .QueryBuilder-Input { color … }`(색만). → **가(명세)로 바꿔도 지금 코퍼스의 관찰은 하나도 안 바뀐다.** 남은 위험은 4차 N5 그대로 — 정의 스크립트가 깨진 페이지에서 `:not(:defined){visibility:hidden}` 이 내용을 숨김(코퍼스엔 0).

**`:defined` — 사용자 결정(2026-12-05, 부모 세션 경유): "항상 참 유지"(N5 나 그대로)**. 근거 숫자(`r5-load-sup2`): 정의 안 된 커스텀 요소 **44 → 22**(ES 모듈 + 3e 보충 + 전역 `CSSStyleSheet` — mdn 22 → 0; 남은 github 10 · google 11 · hani 1), **23 사이트 모두 `나 → 가` 잃음 0 · 얻음 0**, 살아 있는 숨김 규칙 0. 이유: 우리 엔진은 아직 Chrome 이 하는 정의 일부를 못 한다(Shadow DOM — mdn 은 정의돼도 `attachShadow` 에서 멈춤, 받지 못한 스크립트 — 로봇 차단·429·오프라인 미스) — 명세(가)로 바꾸면 그런 페이지의 `:not(:defined){visibility:hidden}` 가 Chrome 이 보이는 것을 숨길 수 있다. **6차에 Shadow DOM 을 넣을 때 다시 본다.** AGENTS.md 의 "ES 모듈을 넣으면 명세로" 줄도 이 결정으로 바꿈.

### 3단계 양파 기록

겹 세기는 2단계와 같다(그 사이트의 `js_first_error`·`js_api_any5` 에 있던 것이 들어간 실행만 겹, 사이트당 3겹). 3단계는 CSS 의 겹(google)도 같은 표에 적는다.

| 라벨 | 사이트 | 첫 막힘 전 → 후 | 더한 것(이 사이트를 겨냥했나) | 스크립트 완주 전 → 후 | 겹(최대 3) | 판정 근거 | 멈춘 이유 |
|---|---|---|---|---|---|---|---|
| `r5-load-3c` | d2 | `cannot read property 'substring' of undefined (near "document.title.substring")`(3b 의 동적 `wcslog.js`) → 없음 | `document.title`(예 — 표 밖 1/6, 부모 세션 결정) | 클래식 11/11 · 동적 1/3 그대로 | 1 | | 에러 없음 — 멈춤. 요소 89 그대로(① 대상 아님) |
| `r5-load-3c` | korea-kr | 첫 에러(`speechSynthesis`) 그대로 · 뒤쪽 `document.title.substring` 사라짐 | `document.title`(아니오 — 덤) | 33/38 → 34/38 | 0 | | `speechSynthesis` 표 밖(2단계 결정 그대로) |
| `r5-load-3c` | google | `link:gmail` 누락 — `ogb_ss` 가 `media=print` 에 머묾 → 켜짐, 그러나 `<style>` 의 `.gb_R{display:none}` 이 이김 | 3c 링크 시트·`load`·`media` 다시 평가(예) | 12/13 그대로 | 1 | 정적 확인: 캐시의 HTML 에서 `<style>`(머리) 뒤에 `ogb_ss`(본문) — Chrome 은 문서 순서로 `display:block` | 다음 겹 = 링크·`<style>` 시트의 문서 순서(엔진 근사) — **결정 대기** |
| `r5-load-3c2` | google | `link:gmail` 누락 — `<style>` 의 `.gb_R{display:none}` 이 뒤쪽 `ogb_ss` 를 이김 → 없음(3/3) | 시트의 문서 순서(예 — 끼워 넣은 부분 1/2, 사용자 결정 "고치기") | 12/13 그대로 | 2 | 요소 diff `+ link Gmail`·`+ link 이미지 검색` — Chrome 첫 화면 위쪽 막대와 같음(맞음) | ① 해소 — 멈춤. 남은 에러(`og.asy` `_DumpException`·`xjs` `Error: zd`)는 page-bug·동적 청크 미스(3e) |
| `r5-load-3d` | mdn | 에러 없음 → 페이지 `console.error` 13(`couldn't load code for <mdn-…>` — 동적 `import()` 청크 미스) | ES 모듈(예 — D2) | 모듈 0/5 → **5/5** | 0 | 요소 diff 0 | 다음 겹 = 청크 미스(3e) |
| `r5-load-3d` | github | 그대로 | ES 모듈(예) | 모듈 0/6 → 1/6 | 0 | 요소 diff 0 | 그래프 미스 js 5(3e) |
| `r5-load-3d` | bbc | 그대로 | ES 모듈(예) · `nomodule` 건너뜀 | 모듈 0/1 → 1/1 · 클래식 54/55 → 53/54 | 0 | 요소 diff 0(`nomodule` 폴백 판정 — 맞음), 스타일 +145 선언 | 멈춤 |
| `r5-load-3d` | apple | 첫 에러 그대로 · 새 `not a function (near "e.getPropertyValue")`(모듈 번들 `endless-entertainment-gallery.built.js`) | ES 모듈(아니오 — 덤) | 모듈 0/5 그대로 | 0 | ④ 자동 page-bug +1 | 다음 겹 — `e` 가 무엇인지 미확인(① 대상 아님) |
| `r5-load-3d` | naver | 그대로 | ES 모듈(예) | 모듈 0/2 · 동적 0/3 → 0/6 | 0 | 미스 2 → 8(모듈 그래프·동적 모듈) | 다음 겹 = 미스(3e) |
| `r5-load-sup` | daum·hani·yna·google·bbc | daum 첫 에러 그대로(`CSSStyleSheet` — lottie-player) · hani 새 `cannot read property 'search'`(doubleclick `gpt` — 광고) | 3e 보충(캐시 — API 아님) | 동적 4/58 → 45/75 · 모듈 7 → 8/19(apple) | — | 보충은 겹이 아님(엔진 그대로) | 요소 diff yna +12 · apple +11, 새로 닿지 않음 0 — ②′ intercepted +11 로 멈춤 → apple 11 browser-too(사람 재분류) |
| `r5-load-sup2` | mdn·daum | mdn 없음 → `not a function (near "this.attachShadow")`(D10 — 6차) · daum `CSSStyleSheet is not defined` → `cannot read property 'indexOf'`(tiara — 분석 스크립트) | 전역 `CSSStyleSheet`(mdn 은 겨냥 — N5, daum 은 곁 — 표 밖 2/6) | daum 클래식 16 → 17/18 · mdn 그대로 | mdn 1 · daum 3(2단계 2 + 이것) | | mdn 은 Shadow DOM 이 다음 겹 — 6차. daum 은 사이트당 3겹 다 씀 — 멈춤(요소 0 그대로, 기대 컨트롤 0/4) |


### 3단계 끝 (2026-12-05)

커밋: 3a 순서 `3de8590` → 3b 동적 `<script>` `04e4713` → 3c 동적 `<link>` + `document.title` `3b70fc3` → 3c2 시트의 문서 순서(끼워 넣은 부분 1/2) `d9185f2` → 3d ES 모듈 `90b774e` → 3e 보충 + 전역 `CSSStyleSheet` + apple 재분류 + #418 별도 조사 `3167e8c` → 3단계 마감(문서만 — 이것, 커밋 대기). 테스트 1503(2단계 끝) → **1546**. 시작 라벨 `r5-js-8`(2단계 끝), 끝 라벨 **`r5-load-sup2`**(3e 보충 뒤 캐시). 옛 엔진 기준 `r5-base-sup`(측정 — 3e).

| 지표 | 시작 `r5-js-8` | 끝 `r5-load-sup2` | 판정 |
|---|---|---|---|
| ① 못 맞춘 곳(D11 정의) | **7/20** | **6/20**(naver·daum·hani·kakaocorp·velog·enwiki) | ⚠ 겨냥한 셋 중 google 만 해소(3c2). enwiki 는 남은 `load.php` 동적 2 가 보충 때 **429**, naver 는 본문 모듈이 `pm.naver.net`·`pm.pstatic.net` 에 있는데 robots `Disallow: /` 로 **받지 못함**(규칙대로 `blocked`) — 둘 다 캐시가 비어 엔진 몫을 잴 수 없음. 목표 ≤3 판정은 `r5-final` |
| ②′ 5b | 0/52/1/73 (126) | 도구 0/55/1/84 (140) → **사람 재분류 0/55/1/73 (129)** | ✅ intercepted 73 ≤ `r5-base-sup` 73 · offscreen_x 1 ≤ 1. +11 은 apple 새 전역 내비 펼침 단추(`pointer-events:none`, `:focus-visible` 때만 — browser-too, 3e 결정 1). clipped +3 은 yna 새 광고 링크(참고만) |
| ②s | 1/1 | **1/1 (100%)** | ✅ |
| ③ 클래식 · 모듈 · 동적 | 255/268 (95.1%) · 0/19 · 0/52 | **257/268 (95.9%)** · **8/19** · **45/75** | ✅ 동적·모듈이 0/n 에서 오름(기준 충족). 옛 엔진 `r5-base-sup` 244/272 · 0/19 · 0/36 |
| ④ 새 목록 첫 · 어느 줄 | 자동 0 · 1 | 자동 2 · 3(mdn·docsrs `attachShadow` + apple `ResizeObserver`) → **D10 제외 0 · 1** | ✅ 목표(≤1 · ≤3) 안. mdn `attachShadow` 는 전역 `CSSStyleSheet` 가 정의를 열어 드러난 것(D10 — 6차) |
| ⑤ | 7/12 | **10/12**(8·9·10 — 3b·3c·3d 가 `#[ignore]` 뗌) | ✅ 기준(8–10 통과) |
| N5 | 정의 안 된 커스텀 요소 44 | **22** · `나 → 가` 0(23 사이트) | 사용자 결정 "항상 참 유지" — 6차에 다시 |
| 새로 닿지 않음 | — | **0**(`r5-js-8` → `r5-load-sup2` 전 사이트. 요소 diff: yna +12 · google +2(3c2 — `Gmail`·`이미지 검색`) · apple +11, 빠진 것 0) | ✅ |
| 견고성 | 0/0/0 · `[mb-budget]` 0 | **0/0/0 · `[mb-budget]` 0**(모든 `r5-load-*`) | ✅ |
| 오프라인 미스 | 51 | **84**(`r5-load-3d` 141 → 보충 → 84) | 남은 것: N6 이 뺀 다른 호스트 `fetch`(yna 17 등) · robots 차단 · 429 · 새로 돈 청크가 낸 요청 |

**`nomodule` 사이트(hani·velog·d2·bbc)**: 폴백이 빠진 요소 diff **0**(넷 모두 — 3d 메모). **보충**: 미스 141 → N6 113 줄 → 고유 108 URL, 결과 200 77 · 404 5 · 429 5 · robots 차단 19 · 오류 1 · 실패 1(3e 메모), `supp_skipped` 는 보고서 끝 열.

**표 밖 API — 2/6**(단계 상한 6):

| # | API | 사이트 | 라벨 |
|---|---|---|---|
| 1 | `document.title`(게터·세터) | d2(`wcslog.js`) | `r5-load-3c` |
| 2 | 전역 `CSSStyleSheet`(`link.sheet` 클래스 — 생성 불가, `replace`·`adoptedStyleSheets` 없음) | mdn·daum(Lit `instanceof`) | `r5-load-sup2` |

**끼워 넣은 부분 — 1/2**: 3c2 시트의 문서 순서(`d9185f2` — google `link:gmail`). React #418 은 끼워 넣지 않고 [별도 조사](#별도-조사--reactnext-수화-불일치-418)로 뗌(사용자 결정).

**사고 — 허락 없는 실사이트 요청 5(2026-12-05 18:44)**: apple 판정용 임시 예제를 틀린 오프라인 변수 이름(`MB_NET_OFFLINE` — 맞는 것은 `MB_NET_CACHE_OFFLINE`)으로 돌려 www.apple.com 스크립트 5 개를 robots 확인·간격 없이 GET. 항목은 캐시에서 빼 세션 scratchpad 에 격리(사용자 결정: 되돌리지 않음), `r5-load-sup-check` 로 캐시가 `r5-load-sup` 와 같음을 확인. 그 뒤 임시 실행은 시작할 때 두 변수를 검사하고 변수 이름을 코드에서 grep 으로 확인했다(3e 메모).

**열린 것(따로 정할 것 — 4단계 몫 아님)**:
- **측정 분류의 틈 — 자기 자신이 `pointer-events:none` 인 요소**: P2b 분류가 browser-too 로 보지 않아 `ours` intercepted 로 센다(hani 라디오 +7 은 5b 라벨 규칙으로, apple 펼침 단추 11 은 사람 재분류로 처리). 도구 열(84)과 판정 값(73)이 갈라져 있다 — 분류를 고치면 측정 변경.
- **React/Next 수화 불일치(#418)** — [별도 조사](#별도-조사--reactnext-수화-불일치-418)(hani·d2·velog).
- **위키백과 `load.php` 429**(4차·5차 보충 모두) — enwiki ① 의 남은 겹을 캐시로 못 잰다. 규칙상 재시도 없음.
- **naver 본문 모듈이 robots 차단**(`pm.naver.net`·`pm.pstatic.net` `Disallow: /`) — 녹화 규칙상 받을 수 없어 naver ① 은 코퍼스로 판정하기 어렵다.
- **보충 도구에 요청 시간 제한 없음**(AGENTS.md 함정) · **`:defined`** 와 **mdn `attachShadow`** 는 6차(Shadow DOM).

다음 = **4단계**(레이아웃·그리기 — 시작은 사용자 확인 뒤).

## 4단계 — 레이아웃·그리기

### 목표

에이전트에게 보이는 기하의 남은 갭: 생성 콘텐츠만 있는 링크(4차 받아들인 손실 enwiki 83·d2 1), 고정·sticky, 4차 S6 의 셋, 포커스 링.

### 세부 항목

- **4a — 생성 콘텐츠 상자**:
  - 의사 요소 캐스케이드를 **전체 속성**으로 넓힌다(4차 5c-1 은 `content`·`display`·`visibility` 만): 호스트에서 상속, 같은 계산값 단계(`var()`·em/rem·`currentcolor`). 규칙 색인의 `generated` 버킷은 이제 모든 의사 요소 규칙을 넣는다(5c-1 은 `content`·`display` 선언 규칙만).
  - `box_tree::prepare` 가 호스트의 첫·끝 자식으로 합성 노드를 넣는다(인라인 래퍼 + 글자 잎). `NodeId` 는 호스트 것(히트·링크·에이전트 색인이 호스트로 간다)이되, **`StyledNode` 에 `pseudo: Option<Before | After>` 를 두고 `NodeId` 로 키를 삼는 표에 넣는다** — 인라인 크기 메모(`layout/inline.rs` 525 `(NodeId, …)`)와 클립 표(`clip.rs` 142)가 호스트 것과 섞이지 않게. `NodeId` 로 키를 삼는 다른 표도 grep 해서 같이 본다. `needs_copy` 에 조건 추가 — 생성 콘텐츠는 거의 모든 페이지에 있어 **레이아웃마다 스타일 트리 사본**이 생긴다(시간 기준은 `style_layout_ms` 로).
  - 이름: 관찰 이름은 지금처럼 `StyledNode::generated` 에서(상자 글과 이중으로 세지 않게 `DomIndex` 가 합성 잎을 건너뜀).
  - 그리기: 글자는 그대로 그린다. **PUA 아이콘 글리프**는 폰트에 없으면 빈 칸(사각형 두부 대신 — 폰트 폴백이 없을 때 그리지 않음).
  - `content: url()` 은 이미지 상자(기존 `<img>` 경로), 카운터는 여전히 빈 글(6차).
  - **상자 확인 항목**: enwiki 되돌아가기 83·d2 "맨 위로" 가 관찰에 나오고 닿는지.
- **4b — `fixed`/`sticky`(D6)**: 1c 의 `ScrollState` 를 그대로 쓴다 — **뷰 캐시 키에 스크롤을 넣지 않는다**(넣으면 머리띠가 있는 거의 모든 사이트에서 스크롤마다 스타일·레이아웃을 다시 돈다).
  - 페인트는 `fixed` 하위 트리를 **페인트 순서 안 제자리에** 표시 그룹(고정 그룹 명령)으로 낸다 — 따로 맨 위 층으로 빼면 z-index 순서가 깨진다. 프레임 때 `render::translate` 가 페이지 이동을 그 그룹에만 되돌린다. 히트·클립·reach·`press_point`·`scroll_target`(문서 좌표를 가정함)·관찰의 뷰포트 범위(`observation.rs` 280 — 안 고치면 스크롤 뒤 고정 머리띠가 관찰에서 빠진다)도 같은 `ScrollState` 규칙.
  - **레이아웃·클립도 바꾼다**(재검토 반영): 지금 레이아웃은 `fixed` 를 늘 초기 포함 블록에 놓고(`layout/absolute.rs` 43), 클립 표는 `fixed` 에 absolute 처럼 positioned 조상의 클립을 준다(`clip.rs` 154). 4b 는 (i) `transform`·`filter`·`contain`(layout/paint) 조상이 있으면 그 조상을 포함 블록으로(레이아웃), 없으면 뷰포트, (ii) 뷰포트에 붙는 `fixed` 는 조상의 `overflow` 클립을 **빠져나간다**(클립 표 — 포함 블록 조상의 클립만 받음). AGENTS.md "포함 블록 규칙은 레이아웃과 같아야 한다" 대로 `clip.rs` `visit` 와 레이아웃을 같이 바꾼다. 그런 조상 아래의 `fixed` 는 고정 그룹을 만들지 않는다.
  - `sticky`: 레이아웃은 정적 자리, 프레임 때 가장 가까운 스크롤 상자(hidden 포함) 또는 뷰포트 기준으로 삽입값 경계까지 옮기되 **포함 블록 안으로 자른다**. 히트·클립·reach 같은 규칙. `box_is_positioned`(`layout/mod.rs` 224–229)·`clip.rs` 154·`display_list.rs` 566 의 positioned 집합에 `sticky` 를 넣는다(쌓임 맥락·포함 블록). `@supports (position: sticky)` 참(`UNRENDERED` 에서 뺌).
- **4c — 4차 S6 의 셋**: `-webkit-line-clamp`(+ `display:-webkit-box`·`-webkit-box-orient: vertical` — 줄 수만큼 높이, 넘친 줄 숨김, 말줄임표; `-webkit-box` 를 `UNRENDERED` 에서 뺌 — `css/supports.rs` 39), absolute 의 `top`+`bottom`(+ `height:auto`)으로 높이 정하기(2패스), 세로 flex `flex-wrap`(줄 나누기 — 5a′ 행 경로의 세로판).
- **4d — `outline` 그리기**: `outline-style`·`-width`·`-color`·`outline-offset` → 테두리 상자 밖 고리(`RoundedBorder` 와 같은 명령 재사용 — 새 `DisplayCommand` 를 안 만듦). `outline-style: auto` = 2px 파란 고리 근사. `dashed`·`dotted`·`double` 등은 실선으로 근사(`RoundedBorder` 는 실선만). 포커스 링 UA 규칙(`:focus-visible { outline: auto }`). 그림만 바뀌고 레이아웃·히트 무관.

### 설계 결정 (4단계)

- 합성 노드는 레이아웃 사본에만(4차 3a·3b 의 `prepare` 규칙 — 레이아웃 코드는 `node.children` 만 돈다). `NodeId` 키 표는 `pseudo` 를 같이 키로.
- 고정·sticky 는 **제자리의 표시 그룹 + 프레임 때 이동** — 별도 층이 아니다. 새 그룹 명령은 AGENTS.md 의 "새 `DisplayCommand`" 체크리스트(`render::translate`·`bake_axis_aligned`·`scale_display_list`·`view::command_bottom`·래스터·퍼저 `check_commands`·`_ =>` 로 훑는 곳 grep)를 따른다.

### 테스트 (4단계)

- 4a: `before_text_gets_a_box_and_makes_link_reachable`·`pseudo_inherits_host_font_and_color`·`pua_glyph_without_font_paints_nothing`·`content_url_is_an_image_box`·`generated_text_not_double_counted_in_name`.
- 4a(추가): `pseudo_box_does_not_share_host_inline_memo_or_clip`.
- 4b: `fixed_header_stays_on_screen_after_scroll`·`fixed_cover_intercepts_click_after_scroll`·`fixed_header_stays_in_viewport_observation_after_scroll`·`fixed_under_transform_scrolls_with_ancestor`·`fixed_escapes_ancestor_overflow_clip`·`fixed_keeps_z_order_with_siblings`·`sticky_sticks_within_scroll_container`·`sticky_is_clamped_to_containing_block`·`page_scroll_with_fixed_does_not_rebuild_layout`.
- 4c: `line_clamp_limits_height_and_hides_overflow_lines`·`absolute_top_bottom_sets_height`·`column_flex_wraps`.
- 4d: `outline_paints_outside_border_box`·`focus_visible_draws_ring`.
- 퍼저: 의사 요소 상자(별도 난수열)·`fixed`/`sticky` + 스크롤.

### 측정·완료 기준 (4단계)

| 기준 | 판정 |
|---|---|
| ⑤ 11·12번 | 통과 |
| 상자 확인 | enwiki 83·d2 1 이 관찰·도달 |
| ②′ | intercepted 가 늘면 요소마다 browser-too/ours 판정(D6) |
| 요소 diff | 문서 높이·가장 넓은 상자 변화를 사이트별 메모(4a 의 장식 `content:""` 상자가 배치를 옮김) |
| 견고성 | 퍼저 3만, 시간 — 4a 는 의사 요소 캐스케이드가 커지고 레이아웃마다 트리 사본이 생김: enwiki·github·yna `style_layout_ms` ×1.15 안(넘으면 사용자 확인) |

### 위험 (4단계)

- 4a 가 실사이트 배치를 꽤 바꾼다(장식 상자·아이콘 글꼴). 3차 5m 처럼 사이트별 원인을 적는다.
- 4a 의 스타일 시간: 모든 의사 요소 규칙이 후보가 된다 — 5c-1 의 조상 Bloom 필터를 그대로 쓰고, 넘으면 요소 캐스케이드에도 필터(6차 후보를 당겨 옴 — 끼워 넣기).
- 4b 는 프레임마다 고정·sticky 그룹을 옮긴다 — 레이아웃은 다시 안 돌지만 래스터는 스크롤마다(지금 페이지 스크롤과 같음).

### 노력 (4단계)

L (6일): 4a 2.5 · 4b 2.5(레이아웃 포함 블록·클립 탈출 규칙까지) · 4c 0.75 · 4d 0.25.

### 4단계 진행 메모

**4a — 생성 콘텐츠 상자(2026-12-05 — 끝, 커밋 대기, `r5-lay-4a` — 멈춤 조건 셋은 사용자 결정 "권고대로")**. 테스트 1546 → **1554**(+8 — 문서의 4a 목록 5 + 추가 1 그대로, 견고성 수정의 `layout` 단위 `absolute_float_in_inline_run_is_laid_out_once`(아래), 그리고 `inline` 단위 `pseudo_part_is_in_the_inline_memo_key`(메모 키에서 `pseudo` 를 빼면 실패 — `view` 테스트는 위치가 레이아웃에서 와서 메모 충돌을 못 잡아 단위로 고정); 구현 전 엔진 4·에이전트 도달 1 **실패** 확인, `generated_text_not_double_counted_in_name` 은 전부터 통과(회귀 가드)). compat5 11 `#[ignore]` 뗌(`compat5_11_generated_content_link_has_no_box_today` 지움 — 합계 ±0) → ⑤ **11/12**. 골든 `compat5` 갱신(`[e70] link "Back to top"` 이 생김, 높이 2050 → 2069). `#[ignore]` 4(퍼저 3 + compat5 12). clippy `-D warnings`·fmt 깨끗.
- 한 것: 의사 요소 캐스케이드를 전체 속성으로(`style::computed_values` 를 요소와 공유, 호스트가 부모), 규칙 색인 `generated` 버킷 = 모든 의사 요소 규칙, `box_tree::prepare` 가 래퍼 + 잎을 첫·끝 자식으로, `StyledNode::pseudo: Option<PseudoPart>`, `layout::BoxKey`(클립 표·스크롤 멤버)·인라인 메모 키에 `pseudo`. `NodeId` 키 표를 grep 한 결과 클립·스크롤 멤버·메모 셋만 레이아웃 안에 있고, 나머지(에이전트 `DomIndex` 사각형·`find_*`·reach·JS 사각형·Tab 포커스 id·`node_page_rect`·probe 걷기)는 **생성 상자를 건너뛰게** 했다(요소 기하가 아님 — AGENTS.md 함정). 히트·링크 걷기는 생성 상자에서 호스트로 간다(도달의 이유). 생성 상자는 스크롤 컨테이너가 되지 않는다.
- **설계와 다른 점(문서 먼저)**: `content: url()` 이미지는 `<img>` 경로이되 크기를 **1em × 1em** 으로 준다 — 기존 `<img>` 기본값(200×150)을 쓰면 아이콘 하나가 줄을 크게 민다. 이미지의 고유 크기를 읽는 것은 이미지 디코드가 끝난 뒤 다시 레이아웃해야 해서 4a 밖. 코퍼스의 `content: url()` 은 docs.rs 의 SVG data URI 뿐.
- 남은 것(4a 밖): 이미지 프리페치는 의사 요소 규칙의 `background-image` 를 아직 안 모음(이미 받은 것만 그려짐), 이름은 여전히 선언된 `content` 만(`var()` 로 쓴 `content` 는 이름에 없음), 카운터는 빈 글(6차).
- **퍼저 30k — 처음 실패 서명 3 → 견고성 수정 뒤 0**: 새 의사 요소 난수열(`pseudo_rng`, 케이스의 30% 에 규칙 1–4 개 — 내용 13 종·`display`·`position`·`float`·em 길이·`overflow`; 생성기 검사에 "생성 콘텐츠 ≥40/200, 그중 out-of-flow ≥10" 추가)을 넣자 HitMismatch 1(시드 7977 — 고정 스크롤 상자의 클립 조각 ≠ 클립 표)·Slow 2(시드 14810 축소 1.02초, 10797 축소 1.89초). **셋 다 같은 기존 버그**: `float` 이면서 `position: absolute/fixed` 인 상자가 **인라인 줄 안에** 있으면 두 번 배치됐다(`layout/inline.rs` 의 float 반복이 `is_out_of_flow` 를 안 거름 — 한 번은 out-of-flow, 한 번은 float). 의사 요소 규칙이 없는 `<div>x <a style="position:absolute; float:right">y</a></div>` 에서도 `a` 가 둘(4a 코드가 지나지 않는 길). 생성 상자가 거의 모든 요소에 인라인 줄을 만들면서 퍼저가 처음 밟았고, `* { position: fixed; float: … }` 처럼 중첩되면 깊이마다 두 배(Slow).
  - **결정(사용자 2026-12-05 "넣기")**: 4a 안의 **견고성 수정**(퍼저가 찾은 기존 버그 — Robustness 규칙 2·3)으로 넣는다, **끼워 넣기 예산(2)에 세지 않음**. 명세 근거: **CSS 2.1 §9.7** — `position` 이 `absolute`/`fixed` 면 `float` 은 `none` 으로 계산된다. 수정은 그 필터에 `!is_out_of_flow` 한 줄. 증상 이름의 단위 테스트 `absolute_float_in_inline_run_is_laid_out_once`(축소한 HTML — absolute·fixed float 둘, 시드 아님)를 먼저 써 **수정 전 실패**(`a` 2 개) 확인.
  - 수정 뒤 퍼저 30k(release): 레이아웃 30,000 실패 0(108.6초, 3.62 ms/케이스 — 3c 의 3.57 과 같음, 가장 느린 시드 17421 210ms)·CSS 토큰 30,000 패닉 0·이미지 30,000 실패 0.
- **측정 `r5-lay-4a`**(전 = `r5-load-sup2`, 오프라인·release; 시간 노이즈를 보려고 같은 엔진으로 `r5-lay-4a-t2` 한 번 더 — 시간 열 말고는 두 라벨이 같음):
  - ① **6/20** 그대로 · ③ 257/268 · 8/19 · 45/75 그대로 · ④ 그대로(자동 2·3 — D10 제외 0·1) · 견고성 결과 열 그대로(ok* 16·ok 5·blocked 2·skipped 2)·`[mb-budget]` 0 · ⑤ **11/12**.
  - ②′ 5b: 도구 0/55/1/**83** (139) → apple 11 browser-too 조정 **0/55/1/72 (128)** — intercepted 73 → **72**(kowiki −1). ✅ 늘지 않음. 옛 열 korea-kr intercepted 9 → 5(5b 열은 이미 라벨 규칙으로 빠져 있던 것).
  - ②s **1/1 → 3/3 (100%)** — github 둘이 새로 `scrollable`(아래).
  - **새로 닿지 않음 2 — github(멈춤 조건)**: `header nav ul li[8] a` "Insights"·분할 창 `nav ul li[6] a` "Security", 둘 다 `clipped:scrollable`(ours). 원인: Primer 의 **굵은 글씨 폭 예약** `.UnderlineNav-item [data-content]::before`·`.prc-components-UnderlineItem-… [data-content]::before{content:attr(data-content); font-weight:600; visibility:hidden; height:0; display:block}` — 탭마다 굵은 글씨 폭만큼 넓어져(Chrome 도 같은 장치) 탭 줄(스크롤 상자)이 넘치고 끝 탭이 포트 밖으로 밀림. **클릭 경로는 닿는다**(②s `scrollable_reached` 0 → 2 — 1c 의 컨테이너 굴리기 + 히트). Chrome 은 Primer React `UnderlineNav` 가 JS 로 넘치는 탭을 "More" 메뉴로 옮긴다(이 엔진에서 그 측정 JS 가 도는지·글자 폭 근사가 Chrome 보다 넓은지 미확인 — 실사이트 재방문 없이는 Chrome 화면을 못 봄). browser-too/ours 판정 대기.
  - 요소 diff(빠진 것 0): **enwiki +77**(아래 상자 확인)·**mdn +5**(꼬리말 SNS 아이콘 링크 — 보이는 것이 생성 콘텐츠)·**docsrs +1**(`details > summary` "Expand description" — 단추 모양이 생성 콘텐츠)·**yna +1**(머리 로고 링크 "국가기간뉴스 통신사 연합뉴스"). 모두 Chrome 에서 보이는 것 — 맞음.
  - 문서 높이·넓은 상자(사이트별 원인): enwiki 9,910 → 10,206(+296 — 참고문헌 되돌아가기 링크의 `↑`·번호가 줄을 차지) · korea-kr 5,546 → 5,636(+90, `wide_boxes` 16 → 18 — 장식 생성 상자) · mdn 5,760 → 5,792(+32 — 꼬리말 아이콘 줄) · kowiki 11,733 → 11,760(+27) · yna 16,563 → 16,523(−40 — 생성 상자가 줄 높이를 바꿈) · 나머지는 `clip_boxes`/`clip_groups` 만 늘어남(클립 안 생성 상자 — naver·hani·kakaocorp·d2·github·bbc·apple·microsoft). `widest_box` 는 모든 사이트 그대로.
  - **결정(사용자 2026-12-05, "권고대로" — 문서만, 코드 변경 없음)**:
    1. **github "Insights"·"Security" — 받아들임**. 판정: 새로 닿지 않음 2 로 **기록하고 받아들인다**. 근거: 탭 줄(스크롤 상자)을 굴리면 클릭이 닿고(②s `scrollable_reached` 0 → 2 — 1c 의 컨테이너 굴리기 + 히트), 넓어진 원인(Primer 굵은 글씨 폭 예약 `::before`)은 Chrome 에도 있는 장치이며, Chrome 에서는 Primer React `UnderlineNav` 가 넘치는 탭을 "More" 메뉴로 옮길 가능성이 크다.
    2. **`style_layout_ms` — 통과**. 첫 실행 enwiki ×1.168 · yna ×1.157(github ×1.098), 같은 엔진 다시 잰 값 enwiki ×1.111 · yna ×1.091(github ×1.060), 여러 번 잰 평균끼리 ×1.05–1.09, 노이즈 ±5%(기준 `r5-load-sup2` 가 앞 라벨들보다 빠른 실행).
    3. **상자 확인 항목 — 못 맞춤**(목표 문구는 고치지 않는다 — "목표는 바꾸지 않는다"). 원인: **enwiki 77/83** — 남은 6 은 카운터만 있는 `::before`(빈 글)라 폭 0, **6차 카운터 몫**. **d2 "맨 위로" — 전제 오류**: 아이콘은 `scrollY > 160` 일 때만 React 가 넣어 Chrome 도 불러온 직후엔 폭 0 이고, 4차 S7 의 판정("Chrome 은 아이콘 글리프 폭으로 보이고 눌린다")이 틀렸다.
  - 측정 부수효과: `iacvt` enwiki +4·docsrs +8·apple +2(의사 요소 규칙이 이제 계산값 단계를 지나 `calc()`/`max()` 실패가 세어짐 — CSS 버림 수는 참고만, D10).
  - **`style_layout_ms`(멈춤 조건 — 사용자 결정 지점)**: 첫 실행 enwiki 150.3 → 175.6 **×1.168** · github 260.5 → 286.0 ×1.098 · yna 291.3 → 337.0 **×1.157** — 둘이 ×1.15 넘음. 같은 엔진 다시 잰 `r5-lay-4a-t2`: enwiki 167.0 ×1.111 · github 276.1 ×1.060 · yna 317.7 ×1.091. 기준 `r5-load-sup2` 자체가 앞 라벨들보다 빠름(enwiki `r5-load-3d` 161.1·`r5-load-sup` 161.6 → 150.3) — 노이즈 ±5% 정도. 옛 셋 평균 대 새 둘 평균: enwiki ×1.086 · github ×1.045 · yna ×1.088. 전체 합 ×1.153(첫 실행). 가장 큰 비율은 작은 사이트(korea-kr ×1.29·kowiki ×1.27·d2 ×1.23 — 레이아웃 사본 + 의사 요소 캐스케이드).
  - **상자 확인 항목(멈춤 조건 — 기준 못 맞춤)**: **enwiki 77/83 관찰·도달**(새 77 개 중 `unreachable.txt` 0) — 단일 되돌아가기 `a[rel~='mw:referencedBy']::before{content:'↑ '}` 42/42, 여러 번 인용된 묶음 `span[rel='mw:referencedBy'] > a` 35/41. 빠진 6 은 묶음 6 개의 **마지막 링크**: `::before` 가 `counter(…)` 뿐(빈 글 — 카운터는 6차)이고 `a:last-child::after{content:''}` 라 폭 0. 나머지 35 는 `::after{content:' '}` 공백 덕에 상자가 생김(Chrome 은 `a b c` 글자). **d2 "맨 위로" — 생성 콘텐츠가 아니었다**: 캐시의 HTML 은 빈 `<a class="btn_go_top">`, 아이콘은 React 컴포넌트가 **`scrollY > 160` 일 때만** `<i class="xi-caret-up-circle-o">` 로 넣는다(`26f5d0a45815b005.body` — `children: e ? jsx("i", …) : ""`, `e = scrollY > 160`). 불러온 뒤(스크롤 0)에는 Chrome 에서도 폭 0 — 4차 S7 의 "Chrome 은 아이콘 글리프 폭으로 보이고 눌린다" 판정은 스크롤 뒤 상태였던 것으로 보임. 4a 로는 바뀌지 않음(요소 diff 0).

**4b — `fixed`/`sticky`(D6)(2026-12-05 — 끝, 커밋 대기, `r5-lay-4b`)**. 테스트 1554 → **1564**(+10 — 문서의 4b 목록 9 중 런타임 8(구현 전 **실패** 확인, `page_scroll_with_fixed_does_not_rebuild_layout` 은 전부터 통과 — 회귀 가드)·에이전트 1(`fixed_header_stays_in_viewport_observation_after_scroll`, 구현 전 실패), 그리고 퍼저가 찾은 4b 코드의 지수 시간을 고정하는 엔진 `view` 단위 `nested_sticky_shift_is_not_exponential`(아래 — 메모를 빼면 60초 넘게 돎 확인)). compat5 12 `#[ignore]` 뗌(`compat5_12_fixed_header_scrolls_away_today` 지움 — 합계 ±0) → ⑤ **12/12**. 골든 `compat5` 갱신(스크롤 400 뒤 관찰에 고정 머리띠 `Harbor Field Guide` 가 남음 — compat5.html 12번 그대로). `@supports (position: sticky)` 가 거짓이라고 기대하던 테스트 둘(mb-dom `supports_unrendered_value_takes_the_fallback`·런타임 `css_supports_matches_at_supports`)은 아직 안 그리는 값 `display: ruby` 로 바꿔 씀. `#[ignore]` 3(퍼저만 — compat5 끝 상태는 모두 켜짐). clippy `-D warnings`·fmt 깨끗.
- 한 것:
  - **링크 모델**(`layout/clip.rs`): 클립 표를 만드는 같은 걸음이 상자마다 "움직이는 조상 사슬"을 만든다 — 안쪽부터 `Link::Scroll(컨테이너)`·`Link::Pin(핀)`. **핀** = 뷰포트 `fixed` 상자, 그리고 삽입값이 하나라도 auto 가 아닌 `sticky` 상자(요소 상자만 — 의사 요소 상자는 핀이 되지 않음). 핀이 사슬에 있는 상자만 `Frame{link, local_clip}` 을 기록하고, 핀이 없는 상자는 1c 의 `member`·`parent` 길이 **그대로**(핀 없는 페이지는 1c 와 같은 코드). `ScrollBox` 에 `outer`·`outer_clip`, `ScrollTable` 에 `pins`·`frames`.
  - **포함 블록**(설계 (i)): `layout::establishes_fixed_containing_block` = 빈 것이 아닌 `transform`, `none` 이 아닌 `filter`, `contain` 의 layout/paint/strict/content. 레이아웃 `reposition_absolutes(…, cb, fixed_cb)` 가 그런 상자의 패딩 상자를 자손 `fixed` 의 포함 블록으로 내려 주고, `clip.rs` 는 같은 함수로 "갇힌 fixed"(핀 아님, 그 조상의 클립을 받음)를 가른다. **설계 (ii)**: 뷰포트 `fixed` 는 조상 `overflow` 클립을 빠져나간다(바깥 클립 = 없음). `sticky` 는 positioned 집합(`box_is_positioned`·`clip.rs`·`display_list::is_positioned_box`)에 넣었고, `fixed`·`sticky` 는 늘 쌓임 맥락(`creates_stacking_context` — Chrome).
  - **이동**(`view::ScrollState` — 이제 요소 오프셋 + 페이지 스크롤 `page` + `viewport`): `link_shift` = 사슬을 따라 `Scroll(c)` 는 `offset(c)`, 핀은 `pin_shift`. 뷰포트 `fixed` = `(0, -page)`(프레임의 페이지 이동을 되돌림). `sticky` = 밀기의 음수(CSS Position 3 §3.4): 스크롤러의 보이는 창(컨테이너 포트를 그 바깥 이동만큼 옮긴 것, 스크롤러가 없으면 뷰포트 `(0, page, vw, vh)`) + 삽입값 쪽으로 밀되, 마진 상자가 **경계**(부모의 내용 상자 — 스크롤러 바로 아래 자식이면 스크롤러의 `scroll_extent`) 밖으로 안 나가게 자름. 위/왼쪽 삽입값 먼저, 밀기가 없고 창 크기를 알 때만 아래/오른쪽. 삽입값은 `length_like` 에서 px = resolve(0), 비율 = (resolve(1000) − px)/1000 으로 저장해 프레임 때 창 크기로 푼다(`calc(10% + 5px)` 그대로). 프레임 클립 = 로컬 클립을 링크 이동만큼 옮겨 `link_entry_clip`(컨테이너 조각 = 포트 ∩ 둘레 클립, 핀 조각 = `outer_clip` 을 바깥 이동만큼)과 교차.
  - **페인트**: 새 그룹 명령 `DisplayCommand::PinGroup(NodeId, Vec)` 을 페인트 순서 **제자리에** 둔다(z 순서 그대로 — `fixed_keeps_z_order_with_siblings`). `view::apply_scroll(commands, state, scrolls)`(인자 셋)가 `-pin_shift` 만큼 옮긴다. AGENTS.md "새 `DisplayCommand`" 체크리스트대로 `translate`·`bake_axis_aligned`·`push_merged`·`scale_display_list`·`walk_commands`·`command_bottom`/`projected_command_bottom`·래스터(`rasterize_command`·`command_bounds` → None·`conservative_bounds`)·`damage` 걸러 내기·퍼저 `check_commands`(빈 `PinGroup` 은 없어야 함)·probe `flatten_clips`·mb-mcp `overlay::collect_text_runs` 를 모두 고쳤다(`ScrollGroup` 을 다루는 모든 파일에서 `PinGroup` 도 다루는지 grep 으로 확인).
  - **소비자**: 런타임 `BrowserState::frame_scroll()`(요소 오프셋 + `scroll_offset` + `script_viewport`)을 히트·`scrolled_links`·`apply_scroll`·캐럿·IME·휠 히트가 쓴다. 히트(`compute_hovered_hit_scrolled`)는 핀이 있으면 페이지를 `scroll_offset` 으로 덮어씀. JS: `ElementRect.pin_link`, 호스트가 핀이 있을 때 프레임마다 `set_link_shifts` 로 모든 컨테이너·핀의 링크 이동을 주고 `__mb_elem_box_metrics` 가 핀 상자에 그것을 씀. 에이전트: 관찰(`ObserveInput::scroll`)·`visible_rect_in`·`click_scroll`·`refuse_if_intercepted`·`scroll_into_view` 가 `frame_scroll()`; `click_scroll` 은 핀이 있으면 새 페이지 위치에서 `visible` 을 다시 잼. probe ②′ 의 `ReachContext` 도 핀을 안다(`page_state`·`visible_at`·`visible_after`·`hit_at` — 페인트 순서 원인도 같은 히트에서).
  - `@supports (position: sticky)` 참(`UNRENDERED` 에서 뺌). `-webkit-sticky` 는 파싱하지 않아 계속 거짓.
- **설계와 다른 점·정한 것(문서 먼저 — 코드와 같음)**:
  - 설계의 "프레임 때 `render::translate` 가 페이지 이동을 그 그룹에만 되돌린다" 는 `apply_scroll` 이 `PinGroup` 을 `pin_shift`(뷰포트 `fixed` = `(0, -page)`)만큼 옮기고 프레임의 페이지 `translate` 가 그것을 상쇄하는 식으로 했다 — 같은 결과, `sticky` 와 한 길.
  - `transform` 은 **`fixed` 에게만** 포함 블록이다 — absolute 에게는 아직 아님(기존 `transformed_box_is_not_a_containing_block_here` 그대로; 바꾸면 4b 밖 배치 변화).
  - `sticky` 경계는 부모 내용 상자인데, 스크롤러 **바로 아래** 자식이면 스크롤러의 `scroll_extent`(부모 = 스크롤러의 내용 상자는 포트 높이에 묶여 넘친 내용 위로 못 감 — Chrome 은 스크롤 가능한 넘침 전체에서 붙어 있음).
  - 의사 요소 상자는 핀이 되지 않는다(호스트와 `NodeId` 를 나눔 — 4a 함정; `::before{position:fixed}` 는 페이지와 같이 스크롤). 코퍼스에 영향 없음(요소 diff 0).
  - `scrollIntoView`·`view::scroll_plan` 은 핀을 모델링하지 않는다(핀 안 대상도 레이아웃 자리로 굴림 — 에이전트 클릭은 `click_scroll` 이 새 페이지에서 `visible` 을 다시 재므로 맞음).
  - JS 의 핀 이동은 스크립트 자신의 스크롤 쓰기 직후 **한 프레임 늦다**(호스트가 프레임마다 밀어 줌 — 1c 의 `ScrollModel` 사본처럼 JS 안에서 다시 계산하지 않음, JS 안에서 `BrowserState` 를 부르지 않는 규칙).
- **퍼저 — 처음 실패 서명 2 → 수정 뒤 0**: 새 핀 난수열(`pin_rng`, 시드 `^ 0x0F1C_5E7D` — 케이스의 35% 에 규칙 1–4 개: `fixed`/`sticky`·삽입값(px·%·`calc`·auto)·`transform`/`filter`/`contain` 조상·`overflow`; 생성기 검사에 "삽입값 있는 sticky ≥30·갇힌 fixed ≥20·스크롤러 옆 핀 ≥30 / 200" 추가). `check_scrolled` 는 컨테이너가 없어도 핀이 있으면 돌고, 컨테이너 오프셋 뒤에 무작위 페이지 스크롤을 뽑아 페인트·히트·클립을 맞춰 본다(쉼 상태의 조각 검사는 모든 핀 이동이 0 일 때만 — 삽입값 `calc(10% + 5px)` 인 sticky 는 쉼 상태에서도 정당하게 밀림, 처음 짤 때 시드 200 HitMismatch 로 고침).
  - 30k 첫 실행: CSS 토큰 30,000 패닉 0·이미지 30,000 실패 0, **레이아웃 실패 서명 2 — 둘 다 Slow**(가장 느린 시드 7969 5.0초). 축소: `* { position: sticky } * { bottom: calc(100% - 16px); display: block; overflow-y: hidden; … }` + 10 단계 남짓 중첩. 원인은 **4b 코드**: `pin_shift` 가 바깥 링크 이동(자기 자리 + 스크롤러의 창)을 두 번 `link_shift` 로 읽고, `link_shift` 는 사슬의 핀마다 다시 `pin_shift` 를 불러 중첩 sticky 깊이에 지수. 수정: 질의마다 링크 합을 메모(`ScrollState::link_shift_in`·`pin_shift_in`, `link_entry_clip` 은 한 메모 공유) — 링크마다 한 번. 시드 7969 5.0초 → 21ms. 단위 `nested_sticky_shift_is_not_exponential`(18 단계 중첩, 1초 안) — 메모를 빼면 60초 넘게 돎 확인. 멈춤 조건이지만 **새로 넣은 코드의 버그**(기존 동작·설계 결정과 무관)라 4b 안에서 고치고 적는다.
  - 수정 뒤 레이아웃 30,000 실패 0(118.8초, **3.96 ms/케이스** — 4a 3.62 대비 +9%, 핀 규칙이 케이스의 35% 에 붙어 `check_scrolled` 가 더 자주 돎; 가장 느린 시드 17421 271ms — 4a 와 같은 시드).
- **측정 `r5-lay-4b`**(전 = `r5-lay-4a`, 오프라인·release):
  - ① **6/20** 그대로 · ③ 257/268 · 8/19 · 45/75 그대로 · ④ 그대로(자동 2·3 — D10 제외 0·1) · 견고성 결과 열 그대로(ok* 16·ok 5·blocked 2·skipped 2)·`[mb-budget]` 0 · ⑤ **12/12**.
  - ②′ 5b: 도구 0/55/1/**83** (139) → apple 11 browser-too 조정 **0/55/1/72 (128)** — 4a 와 같음, **intercepted 늘지 않음** → D6 요소별 판정 대상 0. ②s **3/3** 그대로.
  - **요소 diff 0**(모든 사이트 `elements.txt`·`unreachable.txt` 가 4a 와 바이트까지 같음) · **새로 닿지 않음 0**. **`@supports (position: sticky)` 몫 0** — 캐시의 시트 중 `@supports … position: sticky` 를 쓰는 것이 없음(grep 0).
  - 사이트 열 차이는 **enwiki `clip_groups` 10 → 9** 하나(문서 높이·`wide_boxes`·`widest_box` 모두 그대로). 뷰포트 `fixed` 가 조상 `overflow` 클립을 빠져나가 클립 그룹이 하나 줄어든 것으로 봄(추정 — 상자까지는 안 짚음). probe 는 페이지 스크롤 0 에서 재므로 핀은 쉼 자리라 기하가 거의 안 바뀌는 것이 맞다.
  - `style_layout_ms`(4a → 4b): enwiki 175.6 → 173.9(×0.99) · github 286.0 → 283.1(×0.99) · yna 337.0 → 336.9(×1.00), 전체 합 1298.5 → 1283.8. 4b 는 레이아웃 비용을 늘리지 않음(핀 계산은 프레임 쪽).
  - 상자 확인 항목은 4a 그대로(enwiki 77/83 — 남은 6 은 6차 카운터, d2 전제 오류 — 4a 결정 "못 맞춤" 유지).

**4c — 4차 S6 의 셋(2026-12-05 — 끝, 커밋 대기, `r5-lay-4c`)**. 테스트 1564 → **1568**(+4 — 문서의 4c 목록 셋: `view` `line_clamp_limits_height_and_hides_overflow_lines`·`layout` `absolute_top_bottom_sets_height`·`column_flex_wraps`, 그리고 `-webkit-box` 를 그리게 되어 `layout` `webkit_box_lays_children_in_a_row`; 넷 다 구현 전 **실패** 확인. `supports_unrendered_list_matches_layout` 은 `-webkit-box`·`-webkit-inline-box` 가 빠졌다고 바꿔 씀). `column_flex_wraps` 의 처음 기대값(줄 폭 50)은 내 실수였다 — `align-content: normal` 은 여러 줄 flex 에서 stretch 라 세 줄이 300px 을 100px 씩 나눈다(taffy 가 이미 그렇게 함, Chrome 도 같음) — 기대값을 고침. `#[ignore]` 3. clippy `-D warnings`·fmt 깨끗.
- **설계 보충(문서 먼저 — 코드보다 먼저 적음)**:
  - **`-webkit-box` 를 `UNRENDERED` 에서 빼려면 그 표시를 그려야 한다** — 설계는 `-webkit-line-clamp` 쪽만 적었다. Chrome 모델대로 `box_tree::prepare`(4차 3a·3b 와 같은 한 사본·한 결정)에서 바꾼다: (1) `-webkit-box-orient: vertical`(또는 `block-axis`) + `-webkit-line-clamp` 가 1 이상의 정수 → **블록 컨테이너**(`-webkit-inline-box` 는 inline-block) + 줄 자르기(CSS Overflow 4 의 레거시 `-webkit-line-clamp` 규칙 — Blink 도 이 조합을 블록 흐름으로 배치); (2) 그 밖의 `-webkit-box`/`-webkit-inline-box` → `flex`/`inline-flex` — `-webkit-box-orient` vertical/block-axis → `column`, `-webkit-box-pack` start/end/center/justify → `justify-content`, `-webkit-box-align` start/end/center/baseline/stretch → `align-items`(baseline 은 flex-start 근사), 항목의 `-webkit-box-flex` → `flex-grow` **와** `flex-shrink`(기본 0 — Blink 의 `-webkit-box` 항목은 줄지 않음). `-webkit-box-direction: reverse`·`-webkit-box-ordinal-group`·`-webkit-box-lines` 는 안 함. 줄 자르기가 적용되지 않는 상자의 `-webkit-line-clamp` 는 사본에서 지운다(레이아웃은 그 속성만 읽음). `-webkit-inline-box` 도 같이 뺀다. 코퍼스: `display:-webkit-box` 가 마지막 `display` 인 규칙 218 중 206 이 줄 자르기(+ vertical 196), 줄 자르기 없는 가로는 5 규칙(`display:flex; display:-webkit-box` 순서 — 지금은 블록으로 쌓임).
  - **줄 자르기**: 상자의 흐름 안 줄을 문서 순서로 센다 — 글 상자는 높이/줄높이 만큼의 줄, 원자 인라인(inline-block·inline-flex·img 등)은 한 줄, 평범한 블록·인라인 요소는 안으로 들어가고, 독립 서식 맥락(flex·grid·table 블록)·out-of-flow·float 는 세지 않는다. 겹치는 줄 구간은 한 줄로 합친다. 줄이 N 보다 많으면 `height: auto` 의 내용 높이 = N 번째 줄 아래(명시 높이는 그대로). **N 번째 줄 뒤 줄은 숨기지 않는다** — Chrome 도 `overflow: hidden` 이 있어야 잘린다(MDN). 말줄임표: N 번째 줄의 가장 오른쪽 글(공백만인 글 제외) 끝을 "…" 로 — 그 글이 N 번째 줄 너머로 이어지면 남길 줄 수에 맞게 앞부분 + "…" 로 자르고 높이도 줄임, N 번째 줄에서 끝나면 "…" 를 붙여 상자 오른쪽 끝 안에 들게 글자를 줄임. 레이아웃 사본의 글 노드를 바꾼다(그리기만 바뀜 — 관찰·이름은 DOM 에서 오므로 전체 글). 줄 자르기 상자는 taffy 가 아니라 legacy 경계 잎(`is_native_block` 거짓)으로 배치한다.
  - **두 삽입값 absolute 높이**: 2패스(`reposition_absolutes`)에서 `top`·`bottom` 이 둘 다 있고 `height: auto` 인 비대체 상자의 사용 높이 = 포함 블록 높이 − top − bottom − 세로 여백·테두리·안쪽 여백(auto 여백 0, CSS 2.1 §10.6.4), min/max 로 자름. 1패스 높이와 다르면 그 상자를 **그 높이로 다시 배치**한다(폭·여백은 1패스 값 고정) — 높이만 바꾸면 flex 항목 늘이기·세로 가운데 정렬·자식 `%` 높이가 1패스 높이에 남는다(korea-kr `.visual_item{display:flex}` 안 `.visual_desc{justify-content:center}`). 높이 정하기는 자식의 포함 블록을 계산하기 **전에** 한다(자손 absolute 가 정한 높이를 봄 — `%` 높이 해석도 같은 자리로 옮김). taffy 쪽은 손대지 않는다(absolute 자식이 있으면 부모가 legacy).
  - **세로 flex 줄바꿈**(legacy — taffy 는 이미 함): 줄을 나누는 주축 크기 = 정의된 높이, 없으면 px `max-height`(yna `max-height:610px`), 둘 다 없으면 한 줄. 줄바꿈하는 세로 flex 의 늘어나는 항목은 처음부터 컨테이너 폭으로 배치하지 않고(그러면 줄마다 컨테이너 폭) 내용 폭으로 배치한 뒤 줄 폭으로 늘인다. 줄의 교차 크기·`align-content`(기본 stretch — 남는 폭을 줄에 나눔)는 행 줄바꿈(5a′)과 같은 함수.
- 한 것: `layout/box_tree.rs` `map_webkit_box`·`webkit_box_item`(위 설계 보충 그대로), 새 `layout/line_clamp.rs`(`line_clamp`·`clamp` — 줄 구간 모으기·합치기·말줄임표, legacy block·inline-block 두 길이 부름, `taffy_bridge::is_native_block` 이 줄 자르기 상자를 경계 잎으로), `layout/absolute.rs` `resolve_inset_height`(높이 정하기를 자손 처리 앞으로 — `%` 높이도 함께 옮김), `layout/flex.rs` 세로 줄바꿈(`column_wrap_size`·`max_height_px`, 세로의 줄 사이 간격은 `column-gap`). `css/properties.rs` `RENDERED` 에 `-webkit-box-align`·`-webkit-box-flex`·`-webkit-box-orient`·`-webkit-box-pack`·`-webkit-line-clamp`, `css/supports.rs` `UNRENDERED` 에서 `display: -webkit-box`·`-webkit-inline-box` 뺌.
- **발견(4c 밖, 손대지 않음)**: taffy 경로에서 자기 `width` 와 `flex-grow` 를 둘 다 가진 경계 잎 flex 항목은 상자 폭이 선언 폭에 남는다(taffy 는 늘인 폭으로 다음 항목을 놓음 — `display:flex` 에서도 같음, 4c 전부터). `webkit_box_lays_children_in_a_row` 는 그래서 늘어나는 항목에 폭을 주지 않는다. 후속 후보.
- **퍼저**: 새 난수열 `lay_rng`(시드 `^ 0x04C1_A3B5` — 케이스의 30% 에 규칙 1–3 개: `-webkit-box`/`-webkit-inline-box` + orient·`-webkit-line-clamp`(1·2·3·0·none·1.5·1e9)·pack/align·box-flex, 위·아래 삽입값 absolute/fixed(+ auto 높이·min/max·flex·padding), 줄바꿈 세로 flex + `max-height`/`height`·gap·`align-content`; 생성기 검사에 "줄 자르기 ≥15·두 삽입값 ≥15·줄바꿈 세로 ≥15 / 200" 추가). 30k(release): 레이아웃 30,000 **실패 0**(121.2초, **4.04 ms/케이스** — 4b 3.96 대비 +2%, 가장 느린 시드 17421 269ms 그대로)·CSS 토큰 30,000 패닉 0·이미지 30,000 실패 0.
- **측정 `r5-lay-4c`**(전 = `r5-lay-4b`, 오프라인·release):
  - ① **6/20** 그대로 · ③ 257/268 · 8/19 · 45/75 그대로 · ④ 그대로 · 견고성 결과 열 그대로(ok* 16·ok 5·blocked 2·skipped 2)·`[mb-budget]` 0 · ⑤ 12/12.
  - ②′ 5b: 도구 0/55/1/**67** (123) → apple 11 browser-too 조정 **0/55/1/56 (112)** — intercepted 72 → **56**(yna −16). ②s 3/3 그대로.
  - **요소 diff 0 · 새로 닿지 않음 0**. 닿지 않음이 바뀐 곳은 yna 하나: **29 → 13**(intercepted 25 → 9) — 꼬리말 메뉴 16 이 다시 닿음(`부동산`·`취업/창업`·`경제`·`경제/정책`·`경제전체`·`금융`·`북한`·`북한전체`·`북한 알아보기`·`NK NOW`·`국방`·`외교`·`인물`·`비주얼`·`학술/연구`·`회사소개`). **4차 S6 확인 목록**: yna 3(`부동산`·`취업/창업`·`소비자`) — 셋 다 닿음(`소비자` 는 `r5-lay-4b` 에서 이미 닿아 있었음). korea-kr 8(머리기사 관련 뉴스) — `r4-layout-s7` 부터 이미 닿지 않음 목록에 없었다(그 뒤 라벨 모두 관찰·도달). 4c 는 그 둘레 기하를 바로잡는다(korea-kr 문서 높이 −330).
  - 사이트 열(사이트별 원인): **yna** 문서 높이 16,523 → 12,916(−3,607 — 꼬리말 메뉴 열 15 개가 세로 한 줄로 쌓이던 것이 610px 안에서 열로 감김), `clip_groups` 290 → 316, `text_cut` 34 → 29, 조각(sliver) 57 → 53 · **korea-kr** 문서 높이 5,636 → 5,306(−330 — 머리기사 `.visual_item{top:0;bottom:0}` 이 슬라이드 높이로, 제목·요약이 2·3 줄로), `text_cut` 42 → 57·`text_hidden_other` 0 → 2(줄 자르기 뒤 줄이 `overflow:hidden` 에 잘림 — Chrome 과 같은 모양), `clip_groups` 188 → 245 · **hani** `text_cut` 15 → 1·`clip_groups` 86 → 170·문서 높이 −33(줄 자르기 상자 41 규칙) · google `clip_groups` 0 → 1. 나머지는 `parse_only` 만 줄어듦(`-webkit-line-clamp`·`-webkit-box-orient` 가 이제 `RENDERED` — naver −57·daum −93·yna −302·hani −82·kakaocorp −269 등, D10 참고만). `widest_box` 는 모든 사이트 그대로.
  - `style_layout_ms`(4b → 4c): enwiki 173.9 → 174.3(×1.00) · github 283.1 → 286.9(×1.01) · yna 336.9 → 335.6(×1.00), 전체 합 1283.8 → 1289.6.
  - 코퍼스의 줄 자르기 선언(4b `css.txt`): yna 228 · hani 41 · kakaocorp 34 · naver 24 · korea-kr 19 · daum 18 · google 8.
  - 말줄임표는 그리기만 바꾸므로 probe 열에는 안 보인다(단위 테스트가 지킴 — 실사이트 스크린샷 비교는 안 함).

**4d — `outline` 그리기(2026-12-05 — 끝, 커밋 대기, `r5-lay-4d`)**. 테스트 1568 → **1570**(+2 — 문서의 4d 목록 둘: 엔진 `view` `outline_paints_outside_border_box`(고리 위치·두께·모서리, `dashed` 는 실선, `none`·폭 0 은 안 그림, 뒤 블록이 안 움직임)·런타임 `focus_visible_draws_ring`(Tab → 2px 파란 고리, 단추 클릭은 고리 없음, 텍스트 칸 클릭은 고리, 작성자 `outline: none` 이 이김); 둘 다 구현 전 **실패** 확인). `#[ignore]` 3. clippy `-D warnings`·fmt 깨끗. 인라인 링크(`<p>… <a>…</a> …</p>`)에 Tab 해도 고리가 그려지는 것을 임시 테스트로 확인(인라인 상자 하나의 사각형 — 줄마다 따로는 아님).
- **설계 보충(문서에 적힌 것 밖의 세부 — 결정 아닌 정리)**:
  - **그리는 자리**: 상자 자기 그림의 **맨 끝**(테두리·글·체크 표시 뒤, 상자 변환·클립 그룹 안). CSS 2.1 부록 E 는 상자와 함께 그리는 것을 허용한다(권고는 쌓임 맥락 마지막 단계 10). 뒤에 오는 형제의 배경이 고리를 덮을 수 있다 — 단계 10 으로 모으면 히트 순서(`paint_order`)와 그림 순서가 갈라져 고르지 않았다.
  - **고리 기하**: 바깥 사각형 = 테두리 상자를 `outline-offset + outline-width` 만큼 키운 것, 두께 네 변 같음, 모서리 = 테두리 반지름 + offset + width(반지름 0 이면 각진 그대로 — Chrome 과 같음). 음수 offset 으로 사각형이 사라지면 안 그림.
  - **`auto`**: 두께 2px, 색 `#005FCC` 고정(`outline-color` 무시 — 문서의 "2px 파란 고리 근사"). 다른 스타일은 `outline-width`(`thin`/`medium`/`thick` = 1/3/5)·`outline-color`(없거나 키워드면 글자색)로 실선.
  - **UA 규칙**: UA 기본값은 태그별 코드(`style/defaults.rs`)라 선택자 시트가 없다 — `:focus-visible` 과 같은 판정(`MatchingElement::focus_visible` — 선택자 쪽도 이것을 부름)이 참인 요소에 캐스케이드가 UA 기본값으로 `outline-style: auto` 를 넣는다. 작성자 규칙이 모두 이긴다(`:focus:not(:focus-visible){outline:none}`·`outline: 0` 등).
  - **스크롤 범위**: 문서 높이는 그린 명령의 아래 끝도 읽으므로 맨 아래 고리는 몇 px 를 더한다(`box-shadow` 와 같음). 레이아웃·히트·reach 는 그대로.
  - `RENDERED` 에 `outline-color`·`outline-offset`·`outline-style`·`outline-width`(probe `parse_only` 가 줄어듦 — D10 참고만).
- 한 것: `render/display_list.rs` `outline_command`(+ `FOCUS_RING_COLOR`) — `paint_self` 끝에서 부름; `dom_select.rs` `MatchingElement::focus_visible`(`:focus-visible` 선택자도 이것을 부름); `style/cascade.rs` UA 기본값에 `outline-style: auto`; `css/properties.rs` `RENDERED` 에 `outline-*` 넷; `css/shorthand.rs` 주석("Parsed only" → 그림).
- **퍼저**: 새 난수열 `outline_rng`(시드 `^ 0x04D0_7114` — 케이스의 25% 에 규칙 1–2 개: 줄임형 또는 낱 속성, 스타일 8 종(`auto`·`none`·`double` 등), 폭 `thin`/`thick`/`0`/em/음수 `calc`, offset 음수·`%`·em, `border-radius`·`transform` 가끔; 1e9·1e39 같은 큰 값은 **unbounded 케이스에서만** — 처음에 늘 넣었더니 생성기 검사 "unbounded 20–80/200" 이 94 로 깨짐(표지 문자열로 분류하므로); 생성기 검사에 "outline ≥30·offset ≥15 / 200" 추가). 30k(release): 레이아웃 30,000 **실패 0**(122.4초, **4.08 ms/케이스** — 4c 4.04 대비 +1%, 가장 느린 시드 17421 277ms 그대로)·CSS 토큰 30,000 패닉 0·이미지 30,000 실패 0.
- **측정 `r5-lay-4d`**(전 = `r5-lay-4c`, 오프라인·release):
  - **요소 diff 0 · 새로 닿지 않음 0**(`compat-corpus.sh diff` 출력 없음). 사이트 열은 `parse_only` 만 바뀜(`outline-*` 가 이제 `RENDERED` — github 3,861 → 2,938·google 375 → 246·apple 1,843 → 1,668·microsoft 401 → 270 등, D10 참고만). **문서 높이·`widest_box`·`clip_groups` 모두 그대로** — probe 는 포커스 없이 재므로 포커스 링은 안 그려지고, 작성자 고리는 맨 아래에 없었다.
  - ① **6/20** · ②′ 5b 도구 0/55/1/67 (123) → apple 조정 **0/55/1/56 (112)** · ②s 3/3 · ③ 257/268 · 8/19 · 45/75 · ④ 그대로 · 견고성 결과 열 그대로(ok* 16·ok 5·blocked 2·skipped 2)·`[mb-budget]` 0 · ⑤ 12/12 — 전부 4c 와 같음.
  - `style_layout_ms`(4c → 4d): enwiki 174.3 → 174.8(×1.00) · github 286.9 → 281.2(×0.98) · yna 335.6 → 334.5(×1.00), 전체 합 1289.6 → 1289.4.

### 4단계 끝 (2026-12-05)

커밋: 4a 생성 콘텐츠 상자 `2ebdc50` → 4b `fixed`/`sticky`(D6) `552e301` → 4c 4차 S6 의 셋 `b05763d` → 4d `outline` 그리기 + 4단계 마감(이것, 커밋 대기). 테스트 1546(3단계 끝) → **1570**. 시작 라벨 `r5-load-sup2`(3단계 끝), 끝 라벨 **`r5-lay-4d`**. 퍼저 30k 세 종류 실패 0(부분마다).

| 지표 | 시작 `r5-load-sup2` | 끝 `r5-lay-4d` | 판정 |
|---|---|---|---|
| ① 못 맞춘 곳(D11 정의) | 6/20 | **6/20**(naver·daum·hani·kakaocorp·velog·enwiki) | 4단계는 ① 을 겨냥하지 않음. 목표 ≤3 판정은 `r5-final` |
| ②′ 5b | 도구 0/55/1/84 (140) → 사람 재분류 0/55/1/73 (129) | 도구 0/55/1/**67** (123) → apple 11 browser-too **0/55/1/56 (112)** | ✅ intercepted 73 → **56**(yna −16 꼬리말 메뉴 — 4c 세로 줄바꿈, kowiki −1 — 4a) · offscreen_x 1 그대로 · clipped 55 그대로 |
| ②s | 1/1 | **3/3 (100%)** | ✅ github 탭 줄 2 가 스크롤로 닿음(4a 에서 넓어진 탭 — 아래 "받아들임") |
| ③ 클래식 · 모듈 · 동적 | 257/268 (95.9%) · 8/19 · 45/75 | **같음** | 4단계는 JS 를 건드리지 않음 |
| ④ 새 목록 첫 · 어느 줄 | 자동 2 · 3 → D10 제외 0 · 1 | **같음** | ✅ |
| ⑤ | 10/12 | **12/12**(11 — 4a 생성 콘텐츠 링크, 12 — 4b 고정 머리띠) | ✅ 기준(11·12 통과) |
| 상자 확인 | enwiki 되돌아가기 83 · d2 "맨 위로" 1 | **enwiki 77/83 · d2 전제 오류 — 못 맞춤**(아래) | ⚠ 기록(사용자 결정 "권고대로" — 4a) |
| 새로 닿지 않음 | — | **2**(github `Insights`·`Security` — `clipped:scrollable`, 4a) | 받아들임(사용자 결정 — 4a): 탭 줄을 굴리면 닿음(②s +2) |
| 요소 diff | — | 빠진 것 0 · 더한 것 enwiki +77 · mdn +5 · docsrs +1 · yna +1(모두 4a — Chrome 에서 보이는 생성 콘텐츠) | ✅ |
| 문서 높이(사이트별 원인) | — | yna 16,563 → 12,916(4c 꼬리말 열 감김 −3,607, 4a −40) · korea-kr 5,546 → 5,306(4a +90, 4c 슬라이드 −330) · enwiki 9,910 → 10,206(4a 되돌아가기 `↑`) · mdn +32 · kowiki +27(4a) · hani −33(4c 줄 자르기) | 사이트별 메모 — 4a·4c 메모 |
| `style_layout_ms` | enwiki 150.3 · github 260.5 · yna 291.3 | enwiki 174.8 **×1.163** · github 281.2 ×1.079 · yna 334.5 ×1.148; 다시 잰 `r5-lay-4d-t2`(요소 diff 0): enwiki 173.8 **×1.156** · github 282.9 ×1.086 · yna 331.3 ×1.137 | ❌ **못 맞춤 — enwiki**(두 번 다 ×1.15 위 — 사용자 결정 2026-12-05 "못 맞춤으로 기록", 아래). github·yna 는 안 |
| 견고성 | 0/0/0 · `[mb-budget]` 0 | **0/0/0 · `[mb-budget]` 0**(모든 `r5-lay-*`) | ✅ |

**견고성 수정 — 2 건**(퍼저가 찾음, 끼워 넣기 예산에 세지 않음):
1. **4a — absolute/fixed + `float` 의 이중 배치**(4a 전부터 있던 버그, 사용자 결정 "넣기"): CSS 2.1 §9.7 — `position: absolute`/`fixed` 면 `float` 은 `none` 으로 계산된다. 인라인 줄의 float 필터에 `!is_out_of_flow` 한 줄. 단위 테스트 `absolute_float_in_inline_run_is_laid_out_once`.
2. **4b — 중첩 `sticky` 의 지수 시간**(4b 자기 코드): `pin_shift` 가 바깥 링크 이동(자기 자리 + 스크롤러의 창)을 두 번 읽어 18 겹이면 2^18. 질의마다 링크 이동을 메모 — 시드 7969 5.0초 → 21ms. 테스트 `nested_sticky_shift_is_not_exponential`.

**상자 확인 못 맞춤 기록**(목표 문구는 고치지 않음 — "목표는 바꾸지 않는다"): **enwiki 77/83** — 남은 6 은 여러 번 인용된 묶음의 마지막 링크로, `::before` 가 `counter(…)` 뿐(카운터는 빈 글 — **6차**)이고 `::after{content:''}` 라 폭 0. **d2 "맨 위로" — 전제 오류**: 아이콘은 React 가 `scrollY > 160` 일 때만 넣으므로 Chrome 도 불러온 직후엔 폭 0(4차 S7 의 판정이 스크롤 뒤 상태였던 것으로 보임).

**시간 기준 — enwiki 못 맞춤(사용자 결정 2026-12-05, "못 맞춤으로 기록" — 부모 세션 경유)**: 3단계 끝 `r5-load-sup2` 150.3ms 대비 `r5-lay-4d` 174.8ms(×1.163)·`r5-lay-4d-t2` 173.8ms(×1.156) — 두 번 모두 ×1.15 를 넘어 **4단계 기준 "못 맞춤"** 으로 기록한다. **이 결정이 4a 때의 "통과" 결정(다시 잰 값 ×1.111)을 덮는다**(4a 결정 기록은 그대로 둠). 원인은 **4a** 의 의사 요소 캐스케이드(모든 의사 요소 규칙이 후보)와 생성 콘텐츠 상자·레이아웃 사본 비용 — 4b·4c·4d 는 각 ×0.98–1.01 로 늘린 것이 없다. 참고: 옛 세 라벨(`r5-load-3d`·`r5-load-sup`·`r5-load-sup2`) 평균 157.7ms 대비 ×1.10, 한 페이지 예산 2초 대비 +25ms, 관찰(요소·도달)에는 영향 없음. **6차 후보**: 요소 캐스케이드에도 조상 Bloom 필터 적용(위 [위험 (4단계)](#위험-4단계)의 대비책 — 4a 의 의사 요소 캐스케이드는 이미 씀).

**사용자 결정(4단계)**: 4a 멈춤 셋 "권고대로"(github 2 받아들임 · 시간 재측정 통과 — 4단계 끝에서 enwiki "못 맞춤" 결정이 덮음 · 상자 확인 못 맞춤 기록) · 4a 견고성 수정 "넣기". 4c 설계 보충 둘(`-webkit-box` → flex 매핑 · absolute 상자 2패스 재배치)은 부모 세션이 검토·수락.

**남은 후속(4단계 몫 아님)**:
- **enwiki 스타일 시간**(6차 후보): 요소 캐스케이드에 조상 Bloom 필터 — 4단계 시간 기준 못 맞춤(위)의 대비책.
- **taffy 경계 잎 flex 항목의 폭**(4c 발견, 4c 전부터): 자기 `width` 와 `flex-grow` 를 둘 다 가진 경계 잎 항목은 상자 폭이 선언 폭에 남는다(다음 항목은 늘인 자리에). `display:flex` 에서도 같음.
- **분류기의 `pointer-events:none` 빈틈**(3단계 끝에서 이월): 자기 자신이 `pointer-events:none` 인 요소를 P2b 가 browser-too 로 보지 않아 `ours` intercepted 로 센다 — apple 11 은 사람 재분류로 처리 중(도구 67 ↔ 판정 56). 분류를 고치면 측정 변경.
- **CSS 카운터**(6차): enwiki 남은 6 · 카운터만 있는 생성 콘텐츠는 빈 글.
- 4a 메모의 작은 것: 의사 요소 `background-image` 프리페치 · `var()` 로 쓴 `content` 의 이름.
- `outline` 근사(4d): 모든 스타일 실선, `auto` 색 고정, 인라인 고리는 줄마다가 아닌 상자 하나, 쌓임 맥락 끝(부록 E 단계 10)이 아닌 상자와 함께 그림.

**다음**: `r5-final` 판정 — **멈춤**(5차 완료 문구는 사용자에게 먼저 묻는다).

---

## 판정 — `r5-final` (2026-12-05 — 5차 완료, 사용자 확인 "이대로 완료")

*2026-12-05 사용자 확인 "이대로 완료" — 이 판정으로 5차를 닫는다. 6차 후보의 우선순위는 6차 설계 때 사용자와 정한다.*

**측정**: `HEAD` `fcaa09f`(4단계 끝, 테스트 1570) · release · 오프라인(`MB_NET_CACHE=$PWD/compat-cache/net MB_NET_CACHE_OFFLINE=1` — 변수 이름은 `crates/mb-runtime/src/net/cache.rs` 에서 다시 확인, 실사이트 방문 0). **같은 엔진 확인**: `compat-corpus.sh diff r5-lay-4d r5-final` 출력 없음 — **요소 diff 0 · 새로 닿지 않음 0**, 시간 열 말고 모든 열이 `r5-lay-4d` 와 같다. ⑤ 는 `cargo test -p mb-agent --test actions compat5_` 12/12(`#[ignore]` 는 퍼저 긴 실행 3 뿐). 퍼저 30k 는 같은 코드로 4d 때 잼(세 종류 실패 0).

**기준 라벨(D9)**: ①②s⑤ = `r5-base`, ③④·②′ 구성 요소 = `r5-base-sup`(②′ 는 `r5-base` 도 나란히 — "캐시 바뀜과 비교"). 목표 창은 0단계 확정값(2026-11-29) 그대로, 조정 없음. 합계에서 crates.io 뺌.

| 지표 | 목표(D9 · 0단계 목표 창) | `r5-base` | `r5-base-sup` | `r5-final` | 판정 |
|---|---|---|---|---|---|
| 견고성 | 0/0/0 · `[mb-budget]` 0 · 퍼저 3만 0 | 0/0/0 · 0 | 0/0/0 · 0 | **0/0/0 · 0**(ok* 16 · ok 5 · blocked 2 · skipped 2) · 퍼저 30k 세 종류 0 | ✅ |
| ① 기대 컨트롤 누락(D11 정의) | **≤3**/20 | 7/20 | — | **6/20**(naver·daum·hani·kakaocorp·velog·enwiki) | ❌ **못 맞춤** |
| ②′ hidden(ours, 5b) | 0 유지 | 0 | 0 | **0** | ✅ |
| ②′ intercepted(ours, 5b) | ≤ `r5-base-sup` | 73 | 73 | 도구 **67** → apple 11 browser-too 사람 판정 뒤 **56** | ✅ — 도구 값 67 만으로도 ≤ 73 |
| ②′ offscreen_x(ours, 5b) | ≤ `r5-base-sup` | 1 | 1 | **1** | ✅ |
| ②′ clipped(새 정의, 5b) | 참고만 | 58 | 58 | 55 | (참고) |
| ②′ 합(5b) | — | 132 | 132 | 도구 123 → 112 | (참고) |
| ②s 스크롤 도달 | ≥95% | 0/125(정의상 0) | — | **3/3 (100%)**(d2 1 · github 2) | ✅ — 분모 125 → 3(1a 닫힌 `<details>` 가 mdn 124 를 뺌)이라 작은 표본 |
| ③ 클래식 비율(`nomodule` 뺌) | 떨어지지 않음 | 240/268 (89.6%) | 240/268 (89.6%) | **257/268 (95.9%)** | ✅ |
| ③ 모듈 · 동적 완주 수 | 절대 수 상승 | 0/19 · 0/36 | 0/19 · 0/36 | **8/19 · 45/75** | ✅ |
| ④ 새 목록 첫 · 어느 줄(D10 제외) | ≤1 · ≤3 | 3 · 7 | 3 · 7 | **0 · 1**(apple `ResizeObserver`) — D10 포함 2 · 3(mdn·docsrs `attachShadow`) | ✅ |
| ⑤ 행동 시험 | 12/12 | 0/12 | — | **12/12** | ✅ |

- **②′ 의 apple 11 은 사람 판정이다**(3e 결정 1 — 캐시된 DOM·CSS 로 요소마다 본 수동 재분류: 자기 자신이 `pointer-events:none` 인 키보드 전용 펼침 단추). 도구 열은 67 그대로다(분류기를 고치는 것은 측정 변경이라 안 했다). intercepted 판정은 이 보정 없이도 맞는다(67 ≤ 73).
- ③ 의 `r5-base-sup` 는 이 문서의 다른 곳에 `nomodule` 을 빼지 않은 244/272 로도 적혀 있다 — D9 규칙(양쪽에서 `nomodule` 뺌)의 값은 240/268.
- 참고(판정 안 함): `style_layout_ms` `r5-final` enwiki 168.9 · github 278.4 · yna 325.9(`r5-load-sup2` 대비 ×1.12 · ×1.07 · ×1.12). 4단계 시간 기준은 이미 "enwiki 못 맞춤"으로 기록됨(사용자 결정 — [4단계 끝](#4단계-끝-2026-12-05)). 오프라인 미스 85.

### 못 맞춤 목록

1. **① 6/20(목표 ≤3)** — 사이트별 원인과 다음 차수 몫:

   | 사이트 | 누락(`r5-final`) | 원인 | 몫 |
   |---|---|---|---|
   | naver | `button:검색` · `link:메일` · `link:카페` · `link:뉴스` | 본문 모듈이 `pm.naver.net`·`pm.pstatic.net` 에 있는데 robots `Disallow: /` 라 **녹화 못 함**(모듈 0/2 · 동적 3/5 · 미스 6) — 엔진 몫을 캐시로 잴 수 없음 | 측정 공백 — 6차에 측정 방식(다른 근거로 판정할지) 결정 |
   | daum | `textbox:검색` · `button:검색` · `link:메일` · `link:뉴스` | 넷 다 **DOM 에 없음**(스크립트가 만들어야 함). 클래식 17/18 · 동적 5/5 로 3단계가 노린 동적 스크립트는 이제 돔. 첫 에러는 분석 스크립트(tiara) `indexOf`(page-bug). **원인 미진단** | 6차 — 첫 진단부터 |
   | hani | `link:경제` | `r5-act-1e` 전부터 누락. React #418 ×9·#425·#423 — 수화 실패 뒤 클라이언트 렌더로 그려짐 | [별도 조사 — #418](#별도-조사--reactnext-수화-불일치-418) |
   | kakaocorp | `textbox:검색어` · `link:채용` · `link:뉴스` | 셋 다 DOM 안에 있고 조상이 `visibility: hidden`(Nuxt 가 풀었어야). 에러 0 · 클래식 10/10 · 동적 3/4(미스 1) — 3단계 3b 로 풀릴 것으로 봤으나 안 풀림. **원인 미진단** | 6차 — 첫 진단부터 |
   | velog | `button:로그인` | 수화 포기 뒤 클라이언트 렌더의 React 19 호스트 싱글턴 획득에서 `removeAttributeNode` 없음(표 밖 — 사용자 "안 쓰기") | #418 조사 · 6차 API 후보 |
   | enwiki | `link:main page` | 남은 `load.php` 동적 2 가 보충 때 **429**(규칙상 재시도 없음) — 캐시가 비어 엔진 몫을 잴 수 없음(동적 1/3 · 미스 2) | 측정 공백 — 위키 재녹화 정책 |

   2단계로 다섯 곳의 첫 막힘을 걷어냈지만(korea-kr 은 D11 로 빠짐, google 은 3c2 로 해소) 남은 여섯 중 둘은 측정 공백(naver·enwiki), 둘은 수화 문제(hani·velog), 둘은 원인 미진단(daum·kakaocorp)이다.
2. **4단계 시간 기준 — enwiki `style_layout_ms` ×1.16**(`r5-load-sup2` 대비 — `r5-lay-4d` ×1.163 · `r5-lay-4d-t2` ×1.156; 이 `r5-final` 실행은 ×1.124). 원인은 4a 의 의사 요소 캐스케이드와 생성 콘텐츠 상자 비용. 사용자 결정 "못 맞춤으로 기록"(4a 의 "통과"를 덮음). 몫: 6차 — 요소 캐스케이드에 조상 Bloom 필터.
3. **4단계 상자 확인 2 건**: **enwiki 되돌아가기 77/83** — 남은 6 은 `counter(…)` 만 있는 `::before`(카운터는 빈 글)라 폭 0 → 6차 카운터. **d2 "맨 위로" — 전제 오류** — 아이콘은 React 가 `scrollY > 160` 일 때만 넣어 Chrome 도 불러온 직후엔 폭 0 → 엔진 일 없음(4차 S7 판정이 틀렸음을 기록).

### 6차 후보 (우선순위는 6차 설계 때 사용자와)

| 후보 | 근거(5차에서 나온 곳) |
|---|---|
| **Shadow DOM**(`attachShadow`) | ④ mdn·docsrs(D10 제외), mdn 정의 안 된 요소 22 · Lit 이 정의 뒤 `createRenderRoot` 에서 멈춤, `:defined` "항상 참" 재검토(N5) |
| **CSS 카운터** | enwiki 되돌아가기 6(4단계 상자 확인), 카운터만 있는 생성 콘텐츠는 빈 글 |
| **요소 캐스케이드 조상 Bloom 필터** | 4단계 시간 기준 enwiki 못 맞춤(4단계 위험 절의 대비책) |
| **React/Next #418 조사** | hani `link:경제` · velog `button:로그인`(+ `removeAttributeNode`) · d2 오류 화면 — [별도 조사](#별도-조사--reactnext-수화-불일치-418) |
| **daum·kakaocorp ① 진단** | ① 남은 여섯 중 원인 미진단 둘 |
| **taffy 경계 잎 flex 항목의 폭** | 4c 발견 — 자기 `width` + `flex-grow` 를 가진 경계 잎 항목의 상자 폭이 선언 폭에 남음 |
| **분류기의 `pointer-events:none` 빈틈**(측정 변경) | 자기 자신이 `pointer-events:none` 인 요소를 P2b 가 browser-too 로 안 봄 — apple 11(사람 재분류)·hani 라디오 7(5b 라벨 규칙) |
| **보충 도구의 요청 시간 제한** | 3e — `record --refetch` 에 제한 없음(beusable 무한 대기를 손으로 끊음, AGENTS.md 함정) |
| **위키 `load.php` 429 · naver robots 차단** | ① enwiki·naver 가 캐시로 판정 불가 — 재녹화·측정 정책 |
| 작은 것 | `transform-origin`(D10) · IndexedDB(D10) · `ResizeObserver`(④ apple 어느 줄) · `speechSynthesis`(korea-kr, 표 밖 "안 넣음") · `-webkit-sticky` 파싱 · 의사 요소 `background-image` 프리페치 · `var()` 로 쓴 `content` 의 이름 · `outline` 근사(점선 등, 인라인 줄마다 고리, 부록 E 단계 10) |

## 별도 조사 — React/Next 수화 불일치 (#418)

**5차 본선에서 뺌(사용자 2026-12-05 "별도 조사로 (권고)", 부모 세션 경유)**. 2단계 끝에 3단계로 이월했던 항목([2단계 끝](#2단계-끝-2026-12-05) "이월")이다. 3단계 불러오기 모델(3a–3e)은 이것을 바꾸지 않았고(`r5-load-3b`·`r5-load-3d`·`r5-load-sup` 에서 그대로), 끼워 넣은 부분으로 고칠 일이 아니라고 봐서 따로 뗀다. 3단계 끼워 넣은 부분은 **1/2 그대로**, 표 밖 API 도 늘리지 않는다.

- **아는 것**(`r5-load-sup` 콘솔):
  - **hani**: React #418 ×9 · #425 · #423 — 수화 실패 뒤 클라이언트 렌더로 떨어져 **그려지기는 한다**(요소 265 선, ① 은 `link:경제` 누락 — `r5-act-1e` 전부터).
  - **d2**: #418(`args[]=HTML`) 1 + `TypeError: not a function`(스택 없음 — 위치 미확인) → Next 전역 오류 화면(`#__next_error__` 의 `button:Reload`·`button:Back`)이 덧붙음(`r5-js-7` 부터, 빠진 요소 0).
  - **velog**: 수화를 포기하고 클라이언트 렌더로 가다가 React 19 호스트 싱글턴 획득의 `removeAttributeNode` 에서 멈춤(`not a function` — 표 밖 API, 사용자 "안 쓰기" 2026-12-05).
- **가설(미확인)**: 서버 HTML 과 우리 파서·DOM 이 만든 트리의 차이(공백 텍스트 노드·`<head>` 안 요소 위치·속성 직렬화·자동 닫힘 등) 또는 수화 전에 돈 스크립트가 DOM 을 바꾼 것.
- **조사 방법 후보**: 개발 빌드가 아니라 정보가 없다 — React 의 `onRecoverableError` 를 감싸 첫 불일치 노드를 찍거나, 서버 HTML 의 첫 화면 트리와 수화 직전 우리 DOM 을 노드 단위로 비교(오프라인 캐시만). Chrome 비교가 필요하면 실사이트 방문이라 사용자 확인 필요.
- **판정 영향**: 지금 ① 에서 hani·velog 가 못 맞춘 원인 중 일부일 수 있다(velog `button:로그인` 누락). 5차 목표 판정에서는 이 원인을 "별도 조사" 로 적는다.

## 5차 전체 노력·위험 요약

- 합계 **약 25.5일 상당**: 0(3) + 1(7) + 2(3) + 3(6.5) + 4(6). 끝은 개수 규칙(2단계 3겹·표 밖 6개, 단계당 끼워 넣기 2개)이 정한다.
- 가장 큰 불확실성은 **3단계 모듈 앱이 깨어난 뒤의 양파**다.
- 계약 변경(1단계)은 eval 재실행이 필요하다(사용자 터미널).
- 측정 쪽 새 위험: ②′ 의 `scrollable` 정의(0단계 P2)가 1c 의 엔진 판정과 어긋나는 것 — 같은 함수를 쓰게 한다. 정의 변경 몫(②′)과 엔진 몫(②s)을 섞어 읽지 않는다.
- 설계 쪽 가장 큰 함정 둘(리뷰): JS 호출 안에서 Rust 스크립트 진입점을 다시 부르기(3b — 패닉), 스크롤을 뷰 캐시 키에 넣기(1c·4b — 스크롤마다 레이아웃).

---

## 진행 표

| 단계 | 상태 | 커밋 | 테스트 수 | 코퍼스 fail/panic/timeout | ① | ② 옛 정의(ours) | ②′ 새 정의 비율(절대 수) · hidden/clipped/scrollable/offscreen_x/intercepted | ②s 스크롤 도달 | ③ classic 비율 · module/dynamic 완주 수 | ④ 첫·어느 줄(새 목록) | ⑤ | 메모 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 4차 끝(`r4-final`) | ✅ | `b6bfba6` · 문서 `8efaca8` | 1365 | 0/0/0 · `[mb-budget]` 0 | 8/20 → D11 정의 **7/20** | 0.0734 (257) · 0/183/1/73 | — | — | 244/272 · — | 1 · 1(옛 목록) | — | 출발점 |
| 0 측정 정비 | ✅ 완료 · 목표 창 확정 | (이 커밋) | 1397 | 0/0/0 · `[mb-budget]` 0 | 8/20 → D11 정의 **7/20** | 0.0734 (257) · 0/183/1/73 | 0.0377 (132) · 0/58/125/1/73 | 분모 125 (0 — 1c 전) | 240/268 (89.6%) · 0/19 · 0/36 | 3 · 7(D10 제외; 포함 4 · 8) | 0/12 | `r5-p0` 옛 열 = `r4-final`(`near` 몫 3곳), `r5-base` — 0단계 "0단계 메모" |
| 1 행동 계약 | ✅ 완료 (2026-12-05) — 1f·1a·1b·1c·1d·1e (IME 창 확인: 주소창·비밀번호 미보고, 첫 키는 OS 한계) | `ec35976`·`2dd2c82`·`87dcac7`·`9ce6634`·`d2a6a63`·`ff545a3` · 마감(이 커밋) | 1467 | 0/0/0 · `[mb-budget]` 0 | 8/20 → D11 정의 **7/20** | 0.0408 (133) · 0/59/1/73 | 0.0405 (132) · 0/58/1/1/73 | **1/1 (100%)** — d2 | 240/268 · 0/19 · 0/36 | 3 · 7 | 7/12 | `r5-act-1e`(1단계 끝): 1a mdn −245/+6, 1d 이름 6, 그 밖 0, 새로 닿지 않음 0 — "1단계 끝" |
| 2 작은 JS | ✅ 끝 (2026-12-05) — 2a + hani 2–4겹 + daum 2겹 · 끼워 넣은 측정 1/2(②′ 5b) · 2b · 2c · velog 2겹 `getRootNode` · 표 밖 5/6 으로 닫음("안 쓰기") · D11 korea-kr 기대 컨트롤(커밋 대기) | `b95989d` · `47265a7` · `666e808` · `9c5c0c4` · `7a0999f` | 1503 | 0/0/0 · `[mb-budget]` 0 | 8/20 (hani 누락 1 — `r5-act-1e` 와 같음) → D11 정의 **7/20** | 0.0405 (134/3,307) | 0.0402 (133) · 0/52/1/1/80(옛 열) → **5b 0.0381 (126) · 0/52/1/1/73** — +7 은 hani 의 라벨로 닿는 라디오(`r5-base` 5b 73 — 정확한 유도) | 1/1 (100%) | **255/268 (95.1%)** · 0/19 · 0/52 | 자동 **0 · 1** · 수동 포함 1 · 2(velog `removeAttributeNode`) | 7/12 | `r5-js-8`(+ velog 2겹 `getRootNode` — 첫 에러 #446 → `removeAttributeNode`, 요소 diff 0); `r5-js-7`(+ 2c — velog 클래식 40 → 41/41, 첫 에러 #446 = `getRootNode`; d2 곁효과 Next 오류 화면 +2 요소, 빠진 것 0); `r5-js-6`(+ 2b — korea-kr 클래식 31 → 33/38, 요소 diff 0); `r5-js-5`(2a + hani 4겹 + daum 2겹, 표 밖 4/6): `r5-js-0` 대비 hani −3 +46(265 요소), korea-kr 이름 8, yna +1, apple +1, 새로 닿지 않음 0 — "2단계 메모" |
| 3 불러오기 | ✅ 끝 (2026-12-05) — 3a · 3b · 3c(+ `document.title` 표 밖 1/6) · 3c2(끼워 넣은 부분 1/2) · 3d ES 모듈 · 3e 보충 + 전역 `CSSStyleSheet`(표 밖 2/6) · `:defined` 항상 참 유지 · #418 별도 조사 | `3de8590` · `04e4713` · `3b70fc3` · `d9185f2` · `90b774e` · `3167e8c` · 마감(커밋 대기) | 1546 | 0/0/0 · `[mb-budget]` 0 | **6/20**(google 해소 — 3c2; enwiki 429 · naver robots 차단으로 남은 겹 못 잼) | — | 5b 도구 0/55/1/84 (140) → apple 11 browser-too 재분류 **0/55/1/73 (129)** — intercepted 73 ≤ 73 ✅ | 1/1 (100%) | **257/268 (95.9%)** · **8/19** · **45/75** | 첫 2 · 어느 줄 3(mdn·docsrs `attachShadow` — D10 제외하면 0 · 1) | **10/12** | `r5-load-sup2`(전역 `CSSStyleSheet`): `r5-load-sup` 대비 요소 diff 0·새로 닿지 않음 0, mdn 정의 안 된 커스텀 요소 22 → 0(그리기는 `attachShadow` 에서 멈춤 — D10), daum 클래식 +1, N5 44 → 22·`나 → 가` 0; `r5-load-sup`(3e 보충 뒤): `r5-load-3d` 대비 요소 diff yna +12 · apple +11, 빠진 것 0·새로 닿지 않음 0, 모듈 7 → 8/19 · 동적 4/58 → 45/75, 미스 141 → 84, **②′ 5b intercepted 73 → 84(apple 메뉴 버튼 — 목표 창 73 넘음, 멈춤)** · clipped 52 → 55, N5 44 그대로·`나 → 가` 0; `r5-base-sup`(옛 엔진, 측정 — dylib 복사로 빌드): `r5-base` 와 요소 diff 0·지표 같음; `r5-load-3d`(3d ES 모듈): `r5-load-3c2` 대비 요소 diff 0·새로 닿지 않음 0, 모듈 0 → 7 완주, 미스 100 → 141(3e 입력), N5 정의 안 된 커스텀 요소 44 그대로·`나 → 가` 0(**`:defined` 는 3e 뒤에 정함 — 사용자 2026-12-05**); `r5-load-3c2`(3c2 시트 문서 순서): `r5-load-3c` 대비 새로 닿지 않음 0, 요소 diff google +2(`Gmail`·`이미지 검색` — 맞음), ① 7 → 6; `r5-load-3c`(3c 링크 시트 + `document.title`): `r5-load-3b` 대비 요소 diff 0·새로 닿지 않음 0, google `ogb_ss` 켜짐(`media_wrong` 119 → 36) — `link:gmail` 은 다음 겹(시트 문서 순서), d2·korea-kr `wcslog` 에러 사라짐; `r5-load-3b`(3b 동적 스크립트): `r5-load-3a` 대비 요소 diff 0·새로 닿지 않음 0, 동적 완주 0 → 4, 오프라인 미스 51 → 100(동적 스크립트 — 3e 입력), d2 `document.title` 에러 +1; `r5-load-3a`(3a 순서): `r5-js-8` 대비 요소 diff 0·새로 닿지 않음 0, google 에러 순서만 바뀜 — "3단계 메모" |
| 4 레이아웃·그리기 | ✅ 끝 (2026-12-05) — 4a 생성 콘텐츠 · 4b `fixed`/`sticky`(D6) · 4c S6 의 셋 · 4d `outline` + 포커스 링 · 견고성 수정 2(4a float+absolute · 4b 중첩 sticky) · 상자 확인 못 맞춤(enwiki 77/83 · d2 전제 오류) · 시간 기준 enwiki 못 맞춤(×1.16) | `2ebdc50` · `552e301` · `b05763d` · `fcaa09f` | 1570 | 0/0/0 · `[mb-budget]` 0 | 6/20 | — | 5b 도구 0/55/1/67 (123) → apple 11 browser-too **0/55/1/56 (112)** | **3/3 (100%)** | 257/268 · 8/19 · 45/75 | 첫 2 · 어느 줄 3(D10 제외 0 · 1) | **12/12** | `r5-lay-4d`(outline): `r5-lay-4c` 대비 요소 diff 0·새로 닿지 않음 0·`parse_only` 만, 시간 ×0.98–1.00; `r5-lay-4c`(S6 의 셋): yna 닿지 않음 29 → 13, 문서 높이 yna −3,607·korea-kr −330; `r5-lay-4b`: 요소 diff 0; `r5-lay-4a`(생성 콘텐츠): enwiki +77·mdn +5·docsrs +1·yna +1, github 새로 닿지 않음 2(받아들임) — "4단계 끝" |

---

## 부록 D — 라벨

- `r5-p0` — probe 만 바뀐 옛 엔진(`r4-final` 과 옛 열이 같아야 함).
- `r5-base` — 0단계 끝, 0단계 probe 커밋으로 `8efaca8` 엔진. ①②s⑤ 의 기준, ②′ 목표 창을 여는 라벨.
- `r5-act-*` — 1단계 하위 부분(1a…1e).
- `r5-js-*` — 2단계 겹. `r5-js-0` = 2단계 시작 엔진(`6a41371`, 변경 없음 — `r5-act-1e` 와 시간 열 말고 같음 확인), `r5-js-1-bug` = 2a 첫 실행(`measure` 의 `navigationStart` 버그 — 버림), `r5-js-1` = 2a, `r5-js-2` = + hani 2겹(`DOMParser`·`createDocument`), `r5-js-3` = + hani 3겹(`hasChildNodes`), `r5-js-4` = + daum 2겹(그리지 않는 2D 문맥), `r5-js-5` = + hani 4겹(`Image`·`isEqualNode` — 사용자 일회성 예외), `r5-js-5b` = 같은 엔진 + ②′ 5b 열(끼워 넣은 측정 1/2), `r5-js-6` = + 2b(`함수.arguments` 근사), `r5-js-7` = + 2c(최소 `ReadableStream`·`Response.body`), `r5-js-8` = + velog 2겹(`getRootNode` — 표 밖 5/6, 2단계 끝 라벨). `r5-base` 의 5b 값은 0단계 엔진 빌드 실패로 다시 재지 않고 유도(정확 — ②′ ours 에 체크박스·라디오 0, 2단계 메모). `target/r5-stage0-src` 는 그대로 둠.
- `r5-load-*` — 3단계 하위 부분, `r5-load-sup` = 보충 뒤 같은 엔진, `r5-base-sup` = 보충 뒤 옛 엔진(③④·②′ 구성 요소의 기준).
- `r5-lay-*` — 4단계 하위 부분("전" = `r5-load-sup`; 4a 는 `r5-load-sup2` 와 비교). `r5-lay-4a-t2` = 4a 엔진 시간 노이즈 확인용 재실행, `r5-lay-4b` = 4b(`r5-lay-4a` 와 비교), `r5-lay-4c` = 4c(`r5-lay-4b` 와 비교), `r5-lay-4d` = 4d·4단계 끝(`r5-lay-4c` 와 비교, 단계 표는 `r5-load-sup2` 와), `r5-lay-4d-t2` = 같은 엔진 시간 다시 재기.
- `r5-final` — 판정.

명령은 4차 [부록 D](compat-round4.md#부록-d--측정-재현과-명령)와 같다(`MB_NET_CACHE=$PWD/compat-cache/net scripts/compat-corpus.sh run <라벨>` — 항상 오프라인, release).
