# 호환성 4차 설계 — 에이전트 정합성 + 작은 JS 표면 + 레이아웃·CSS 잔여

> 상태: **설계 확정 (2026-11-28)** — 마지막 확인이던 1b 거절 범위의 숫자 임계값([1단계 위험](#위험-1단계))도 사용자가 문서 값 그대로 승인했다. D1–D8 은 사용자가 2026-11-28 에 권고안대로 정했다. 같은 날 세 갈래 리뷰(코드 대조·웹 표준/Chrome·실행/측정)를 반영했고, 그 리뷰가 낳은 **새 결정 N1–N6 도 같은 날 사용자가 정했다**(N1 나 · N2 수정안 · N3 가 · N4 권고 · N5 4단계 P 뒤 · N6 가 — [리뷰 뒤 새 결정](#리뷰-뒤-새-결정-사용자--2026-11-28-결정)). 이어 2차 리뷰(사실 확인·일관성)를 반영했다. 4차 진행 중에 올 결정 지점은 N5(4단계 P 측정 뒤)와 N2 의 ② 목표 창(`r4-base` 직후)이다. 출발점은 `main` `cef51c5`(테스트 1173, 호환성 3차 완료 — [compat-round3.md](compat-round3.md)).
>
> 이 문서의 수치는 전부 3차 동결 코퍼스를 오프라인으로 재생해 얻었다: 3차 마지막 라벨 `final` 의 probe 출력, 그리고 이 문서를 쓰며 같은 커밋으로 다시 돌린 `r4-check`(시간 열을 빼면 모든 열과 요소 목록이 `final` 과 같다 — [부록 D](#부록-d--측정-재현과-명령)). 사이트는 다시 방문하지 않았다. 진행은 [진행 표](#진행-표)에 적는다.

이 문서만 읽고 어느 단계든 이어받을 수 있게 쓴다. 3차와 같은 틀이다: 단계마다 **목표 → 세부 항목 → 설계 결정 → 테스트 → 측정·완료 기준 → 위험 → 노력**. 용어(슬리버, 버린 선언, ours/browser-too, IACVT, `ok*`, 라벨)와 측정 프로토콜은 3차의 [공통 규칙](compat-round3.md#범위와-순서)·[0b 분류표](compat-round3.md#0b-분류표-동결--바꾸려면-이-표를-먼저-고친다)를 그대로 잇는다. 여기에는 4차에서 **달라지는 것**만 적는다.

**3차와 다른 점**: 3차의 주 지표는 "CSS 가 얼마나 버려지나"(선언 −90.4%)였다. 남은 버림은 대부분 페인트 전용 값이라 에이전트가 보는 것을 거의 바꾸지 않는다. 그래서 4차의 주 지표는 **에이전트가 보는 것과 누를 수 있는 것이 Chrome 과 같은가**다. CSS 버림 수는 보조 지표로 둔다.

**리뷰가 바로잡은 사실 셋**(초안이 틀렸던 것 — 아래 절들은 이미 고쳤다):
1. 가로로 뷰포트 밖에 있는 요소의 클릭은 "조용한 헛클릭"이 **아니라 오늘 성공한다**. 히트 테스트(`view.rs` 533행 `compute_hovered_hit`)와 링크 판정(`state/events.rs` 265행 `hovered_link`)은 창 범위로 자르지 않고 "크롬 아래인가"만 본다. 창에 맞춰 당기는 것은 `click_point`(`mb-agent/src/browser.rs` 1088행)의 **y 뿐**이고 x 는 상자 중심 그대로다. 그래서 문제는 "사람·스크린샷이 못 보는 것을 에이전트가 누른다"이고, 1c 를 WebDriver 의 in-view centre point 로 다시 설계했다.
2. "첫 에러가 없는 API" 인 사이트는 15곳이 **아니라 10곳**이다. 초안은 콘솔 줄을 정렬한 뒤 세서 순서가 틀렸다. 나머지 6곳의 첫 에러는 "page-bug" 모양(`… of undefined`)이다. `document.cookie` 는 그 모양으로만 나타나서 P4 규칙으로는 절대 `missing-api` 로 잡히지 않는다.
3. 링크 이동은 오늘 히트 테스트가 아니라 **`LinkTarget` 목록의 기하 판정**(`state/events.rs` 248행 `clicked_link`)으로 정해진다. 그래서 덮개는 링크 이동을 막지 못하고 JS 클릭 대상만 가린다. 2차 리뷰의 결론(N3 의 귀결): **링크도 Chrome 처럼 히트 테스트를 따른다** — 히트된 노드의 조상 `href` 로 이동을 정한다(1b-링크). 숨은·`pointer-events:none`·`inert` 링크와 덮개 아래 링크가 같은 규칙 하나로 처리된다. 그리고 히트 테스트가 z-index 를 모르던 것도 1b 에서 고친다(1b-z).

---

## 리뷰 뒤 새 결정 (사용자 — 2026-11-28 결정)

리뷰가 드러낸 것 중 사용자가 정한 것. 각 결정은 선택지 → **권고** → 이유 → **결정** 순서다(각 절 끝 "결정" 줄). 단계 절·목표·진행 표는 이 결정에 맞춰 적었다.

### N1. crates.io 를 어떻게 넣을까 (D1 보충 ①의 범위)

문서만 다시 받으면 앱 껍데기만 생긴다. 그 껍데기가 내는 API·청크 요청은 캐시에 없어 미스가 되고, 기대 컨트롤(`textbox:search`·`link:browse all crates`)은 계속 누락일 가능성이 크다. 지금은 측정 대상이 20곳인지 21곳인지도 정해져 있지 않다.

| 선택지 | 내용 |
|---|---|
| 가 | **사이트 전체 보충**: K5 뒤 crates.io 를 3차 녹화와 같은 방식으로 한 번 녹화한다(문서 + 그 실행이 낸 GET 전부, 2초 간격). 21곳 측정 |
| **나 (권고)** | 문서만 보충해 견고성(nav-fail 0)만 확인하고, **에이전트 ①(기대 컨트롤)의 분모에서 뺀다**. 측정 20곳 유지. crates.io 는 "nav-fail → ok\*" 로만 보고 |
| 다 | 보충하지 않고 4차 내내 nav-fail 로 둔다(K5 엔진 수정은 테스트로만 확인) |

권고 이유: crates.io 는 SPA(앱이 전부 JS)라 2단계 양파의 대상이 하나 더 늘 뿐이고, 3차와의 비교 가능성도 없다. K5 의 가치(문서 요청이 HTML 을 받음)는 문서만 받아도 확인된다.

**결정(2026-11-28, 사용자)**: **나** — crates.io 는 K5 뒤 **문서만** 보충해 견고성(nav-fail 0)만 확인한다. 기대 컨트롤(①)의 분모에서 빼고, 측정은 20곳 그대로다. crates.io 결과는 `ok*`(앱 껍데기, 미스 있음)로만 보고한다.

### N2. D4 목표 고쳐 쓰기 (D4 를 다시 정함)

사용자는 D4 권고안을 승인했지만, 리뷰가 그 표의 근거 셋을 무너뜨렸다:
- ④ 의 "15곳"은 틀린 수다(실제 10곳).
- ② 는 아직 재지 않은 지표에 비율을 걸었다(3차가 −95% 를 나중에 조정한 함정과 같다).
- ③ 은 스크립트가 더 멀리 가면 오히려 **늘 수 있고**, bbc 처럼 같은 줄이 13번 반복된 것도 센다.

수정안(**권고**):

| 지표 | 정의(수정) | 지금 값(`final`) | 목표 |
|---|---|---:|---|
| 견고성 | panic/timeout/nav-fail(blocked·robots 제외, crates.io 포함 — N1: 문서 보충으로 nav-fail 이 아니게) · `[mb-budget]` | 0/0/1 · 0 | 0/0/0 · 0 |
| ① 기대 컨트롤 누락 사이트 | 분모 20(N1-나: crates.io 제외) | 7(D6 철자를 고치면 6) | **≤3** |
| ② `obs_unreachable` | 요소마다 범주 하나인 **합집합**(0단계 P2), ours 몫만. **단위 = 관찰 요소당 비율**(절대 수도 같이 적음). **기준 `r4-base` → 판정 `r4-final`**, 단계별 값은 참고 | 미측정 → `r4-base` **0.1800 (796)** | 구성 요소마다 **`r4-base` 에서 한 번만 정하는 창**(아래 "목표 창"), 구성 요소마다 맡는 단계가 있다. **결정(2026-11-28)**: 구성 요소는 절대 수 — `hidden` 0 · `intercepted` ours ≤135 · `offscreen_x` ours ≤28 · `clipped` 목표 없음 |
| ③ `Uncaught` 줄 | 메시지 + 위치로 **중복 제거**한 줄 수. 따로 `js_scripts_completed/total`(끝까지 돈 클래식 스크립트 비율)도 본다 | 83(중복 포함 96) | 줄 수 판정 대신 **완주 비율 상승 + 아래 ④** |
| ④ API 판정 | 첫 에러가 `missing-api` 인 사이트(10) + 어떤 줄이든 `missing-api` 가 있는 사이트(14). 기준선은 **사이트별 수동 판정표**(부록 B, 동결), 이후 라벨의 새 줄은 아래 "④ 판정 규칙". ①과 같이 판정한다 | 10 / 14 | **첫 에러 ≤3 · 어떤 줄이든 ≤6**(절대값) |
| 보조: 합산 버린 선언 ours | `decl_drop_total_ours` | 1,356 | **−50%**. 기준 라벨은 `r4-base-sup`(D1 보충 ② 뒤 옛 엔진), 판정 라벨은 `r4-final`(5단계 끝) |
| 참고: 버린 규칙 ours | — | 1,506 | **판정하지 않음**(거의 다 `:lang()` 이라 에이전트 의미가 없음 — 참고로만 적는다) |

- **목표 창(②)**: `r4-base` 를 잰 직후, **엔진 커밋이 하나라도 들어가기 전에** ②의 구성 요소마다 목표를 한 번 정한다(사용자 확인). 그 뒤로는 조정하지 않고 "못 맞춤"으로 적는다. 권고 출발점과 맡는 단계(2차 리뷰 반영):

  | 구성 요소 | 출발점 | 맡는 단계 |
  |---|---|---|
  | `hidden`(`visibility`·`inert`) | −100%(정의상) | 1a |
  | `intercepted`(ours — `pointer_none_overlay`·`z_order`·`other`) | −60% | 1b(1b-z 가 z-order 를 고치므로 `z_order` 몫도 목표 안) |
  | `offscreen_x`(ours) | −80% | 3(1c 는 거절로 알릴 뿐 수를 줄이지 않음) |
  | `clipped` | **목표 없음 — 참고만** | 없음. `hidden` 이 우선이라 숨은 드롭다운은 이미 그쪽에 들고, 남는 것은 대부분 Chrome 에서도 못 누르는 것(캐러셀 다른 슬라이드·sr-only) |

  - **목표 창 결정(2026-11-28, 사용자) — 이후 조정 없음, 못 맞추면 "못 맞춤"**: 구성 요소 목표는 **절대 수**(총합은 비율 + 절대 수로 적음). `hidden` **0** · `intercepted`(ours) **≤135**(`r4-base` 270 의 −50%) · `offscreen_x`(ours) **≤28**(94 의 −70%, kowiki 포함) · `clipped` **목표 없음(참고)**. 판정은 `r4-final`. 근거는 [0단계 ⑥ "② 목표 창"](#-목표-창-r4-base-2026-11-28--결정).
- **④ 판정 규칙**(2차 리뷰 반영 — 숫자 맞추기 방지):
  - 기준선(`r4-base`) 뒤 라벨의 **새 줄은 P4 자동 규칙**으로 판정한다. 수동 판정은 양파 기록의 "판정 근거" 열에 이유를 적은 경우에만 쓴다.
  - 우리 새 심이 돌려준 값 위에서 던진 page-bug 모양 에러(예: 새 `matchMedia` 가 준 객체의 빠진 메서드)는 **missing-api** 로 센다.
  - API 하나에는 의미 있는 증상 테스트가 있어야 한다. 빈 스텁으로 줄인 숫자는 무효다.
  - `scripts/compat-js-apis.tsv` 가 바뀌면 기준선의 분류를 다시 계산하되, **목표는 절대값(≤3·≤6) 그대로** 둔다.
- **crates.io 와 합계**(N1-나): 보충 ① 뒤 crates.io 는 견고성 지표에만 든다. ①의 분모, ②·③·④·보조 지표의 합계에서는 **뺀다**(20곳 그대로).

**결정(2026-11-28, 사용자)**: 위 수정안대로 — D4 를 대체한다. ②의 구성 요소별 목표는 `r4-base` 직후 목표 창에서 정한다(권고 출발점에서 시작, 엔진 커밋 전 사용자 확인). **2차 리뷰 반영**(결정의 범위 안에서 정의를 다듬음): ②의 단위·기준/판정 라벨·구성 요소별 맡는 단계, `clipped` 목표 없음, `intercepted` 출발점 −60%(z-order 가 1b 로 들어옴), ④ 판정 규칙, crates.io 합계 제외.


#### N2 최종 판정 (`r4-final`, 2026-11-29 — 목표는 결정 그대로, 조정 없음)

`r4-final` = `b6bfba6`(5c-4) 엔진, 동결 캐시(보충 ② 뒤), 오프라인 재생. 측정 때 기계 부하 load average ~2(조용함). 합계는 crates.io 를 뺀다(N1-나), 보조 지표는 kowiki 도 뺀다(0단계 S).

| 지표 | 기준 | 목표 | `r4-final` | 판정 |
|---|---|---|---|---|
| 견고성 | `r4-base`: panic/timeout/nav-fail 0/0/0 · `[mb-budget]` 0 | 0/0/0 · 0 | **0/0/0 · 0**. ok 16 + ok\* 5(yna 미스 20 · crates.io 6 · github 5 · microsoft 2 · **hn 1**) · blocked 2(stackoverflow·w3c) · robots skip 2(11st·oldreddit). hn `ok → ok*` 와 yna 미스 18 → 20 은 **동결 캐시 흔적**(5c-3·5c-4 가 새로 파싱한 배경 그림이 캐시에 없음 — 부모 세션이 받아들임). 퍼저 긴 실행 3만 셋 다 실패 0(`compat-cache/fuzz-final.log`) | ✅ |
| ① 기대 컨트롤 누락 사이트 | `r4-base` **6/20** | **≤3** | **8/20**(naver·daum·hani·kakaocorp·korea-kr·velog·google·enwiki) | **못 맞춤** — 2단계 진단표(범위 결정 4 + 진단 4)대로, 3–5단계는 ① 몫이 아니었다 |
| ② `obs_unreachable` ours | `r4-base` **0.1800 (796/4,423)** | 구성 요소별 | **0.0734 (257/3,499)** | (구성 요소로 판정) |
| ② `hidden` | 359 | **0** | **0** | ✅ |
| ② `intercepted` ours | 270 | **≤135** | **73** | ✅ |
| ② `offscreen_x` ours | 94 | **≤28** | **1** | ✅ |
| ② `clipped` | 73 | 목표 없음(참고) | 183 | — (3a 의 mdn 사이드바 스크롤 상자 등, 3단계 메모) |
| ③ `Uncaught`(중복 제거) / 스크립트 완주 | 83(96) / **179/272 (65.8%)** | 완주 비율 상승 + ④ | 36 / **244/272 (89.7%)** | ✅ |
| ④ missing-api 첫 에러 · 어떤 줄이든 | **10 · 14** | **≤3 · ≤6** | **1 · 1**(docsrs `attachShadow` — Shadow DOM, 범위 밖) | ✅ |
| 보조: 합산 버린 선언 ours | `r4-base-sup` **1,332**(새 분류표 — 5a `spec-invalid`) / 옛 정의 1,346 | **≤666** / 옛 정의 ≤673(−50%) | **516**(−61.3%) / 옛 정의 530(−60.6%) | ✅ |
| 참고: 버린 규칙 ours | 1,506 | 판정 안 함 | 152 | — |

- 못 맞춘 것: **① 8/20**(목표 ≤3). 나머지 지표는 목표 안.

### N3. 가로 뷰포트 밖 클릭과 가로챈 클릭의 계약 (1b·1c)

에이전트 클릭의 결과를 바꾸는 계약 변경이다.
- **1c**: 오늘은 상자 중심이 창 밖이어도 클릭이 성공한다(사람은 못 본다). 리뷰 설계는 WebDriver 의 in-view centre point다. 클릭 점의 x 를 y 처럼 (요소 ∩ 뷰포트) 안으로 당기고, **교집합이 비면 거절**한다. 상자가 통째로 오른쪽에 있으면 오늘은 성공하던 클릭이 거절로 바뀐다. 엔진은 가로 스크롤이 없어서, Chrome 이 스크롤해서 누를 것을 우리는 누르지 못한다.
- **1b**: 클릭 점의 히트가 대상·자손·연결된 `<label>` 이 아니면(덮개가 가로챔) WebDriver "element click intercepted" 와 Playwright 처럼 `NotInteractable` 로 거절하고 **가로챈 요소의 역할·이름**을 알린다. 오늘은 가로챈 요소가 조용히 눌린다(JS 클릭 대상일 때).

| 선택지 | 1c | 1b |
|---|---|---|
| **가 (권고)** | in-view centre + 빈 교집합이면 거절. 힌트는 셋으로 가른다: `overflow:hidden` 조상(캐러셀 — "다음 버튼을 쓰라"), `overflow-x:auto/scroll` 조상(엔진 한계 — 컨테이너를 가로로 스크롤 못 함), 둘 다 아님(페이지가 뷰포트보다 넓음 — 엔진 한계) | 가로채면 거절 + 가로챈 요소 표시. 체크박스 해킹처럼 `<label>` 이 받는 경우는 힌트가 라벨을 가리킨다 |
| 나 | in-view centre 로 당기기만 하고, 빈 교집합도 오늘처럼 상자 중심으로 누른다(거절 없음) | 오늘처럼 아래 요소가 받는다(조용함) |

권고 이유: 에이전트의 클릭은 사람이 지켜보는 화면(관전 창·스크린샷)과 맞아야 한다(concept.md "사람은 에이전트가 보는 것과 하는 것을 그대로"). 거절은 이유와 다음 행동을 알려 주지만, 조용한 성공·오클릭은 아무것도 알려 주지 않는다.

**결정(2026-11-28, 사용자)**: **가** — 1c 는 in-view centre 로 당기고 가로 교집합이 비면 거절(힌트 셋). 1b 는 가로챈 클릭을 거절하고 가로챈 요소의 역할·이름을 알린다.

**결정의 귀결(2차 리뷰 — 새 사용자 결정 아님, "Chrome 같은 계약"을 끝까지 적용한 것)**:
- **링크도 히트 테스트를 따른다**: 링크 이동은 기하 `LinkTarget` 일치가 아니라 **히트된 노드의 조상 `href`** 로 정한다. 덮개가 가로채면 사람·에이전트 모두 링크 이동이 막힌다(Chrome 과 같음). 1b 는 가로챈 링크 클릭도 다른 클릭처럼 거절하고, P2 도 링크를 히트 규칙으로 센다.
- **히트 테스트의 z-order 를 1b 에서 고친다**: 페인터는 이미 positioned z-층을 z-index 로 정렬한다(`render/display_list.rs` 126–190행 `paint_stacking_context`, 511행 `z_index_of`). 그 순서를 모르는 것은 히트 테스트(`view.rs` 555행 `walk_for_hover`)뿐이다. 히트 테스트가 페인터와 같은 순서로 걷게 한다(S, 0.5~1일). 그래서 `z_order` 몫은 ②의 목표 **안**에 든다.
- 1b 의 거절이 "가로챈 요소"를 틀리게 고를 위험은 남는다. 거절 범위를 좁히는 숫자 임계값은 [1단계 위험](#위험-1단계)에 적었고, **사용자 확인 대상**이다.

### N4. D5 의 경계 사례 셋 (관찰 계약)

D5(`visibility:hidden` 은 관찰에서 뺌)와 같은 줄에서 정할 것:

| 사례 | Chrome a11y | **권고** |
|---|---|---|
| `inert` 속성(조상 포함) | 트리에 남지만 상호작용 불가·포커스 불가 | **관찰에서 뺀다**(D5 와 같이 — 에이전트가 할 수 있는 일이 없음). 클릭은 `NotInteractable "it is inert"` |
| `opacity: 0` | 트리에 남음, 클릭도 받음 | **관찰에 남긴다**(Chrome 과 같음 — 투명 버튼은 실제로 눌린다) |
| `aria-hidden="true"` | 트리에서 빠짐(자손 포함) | **4차는 지금처럼 무시**(관찰에 남김). 사이트가 열린 모달 뒤 본문 전체에 다는 경우가 많아 빼면 에이전트가 배경 링크를 잃는데, 그 링크는 실제로 눌린다. 5차에 관찰 플래그(`(aria-hidden)`)를 검토 |

**결정(2026-11-28, 사용자)**: 권고대로 — `inert` 는 관찰에서 빼고 행동을 거절, `opacity:0` 은 관찰에 남김, `aria-hidden` 은 4차에서 무시(5차 재검토).

### N5. `:defined` 와 모듈 문서 (4단계 P 에서 다시 결정할 지점)

4단계가 `:defined` 를 살리면 `:not(:defined){visibility:hidden}` 류 규칙이 살아나고, 1a 덕분에 실제로 숨긴다. 모듈을 지원하지 않는 한(D3), **모듈이 정의하는 커스텀 요소**(github·mdn 은 모듈 문서)는 영원히 정의되지 않아 계속 숨는다. 오늘은 그 규칙이 버려져 보인다. 그래서 4단계 P 가 그런 규칙 수와 맞는 요소 수(사이트별)를 잰 뒤 사용자가 고른다:
- 가: `:defined` 를 명세대로(정의 안 된 커스텀 요소는 거짓 — 숨음).
- 나: 4차 동안 `:defined` 를 **항상 참**으로(모듈이 생기면 바로잡음).

지금 권고는 측정 전이라 보류한다.

**결정(2026-11-28, 사용자)**: 쓴 대로 **4단계 P 측정 뒤로 미룬다** — 4단계 P 가 규칙·요소 수를 잰 뒤 가/나를 고른다(그 전에는 `:defined` 를 구현하지 않음).

**결정(2026-11-29, 사용자 — P 뒤): 나.** 4차 동안 `:defined` 는 **항상 참**이다.
- 이유:
  - 우리 코퍼스의 정의 안 된 커스텀 요소는 거의 다 모듈이 정의한다. P 의 분류로 github 6태그 중 module 4 + unseen-modpage 2, mdn 14태그 중 module 1 + unseen-modpage 13 이다. 예외는 google 3태그(unseen)뿐이다.
  - Chrome 은 그 모듈을 돌리므로 다 불러온 뒤의 상태가 "정의됨"이다. 나 는 그 상태와 같고, 가 는 바로 그 지점에서 Chrome 과 갈린다.
  - 에이전트에게는 숨은 컨트롤(가 의 위험)이 정의 전 스타일(나 의 위험)보다 나쁘다.
- 이 결정은 P 의 동결 규칙 **R1 권고(가)를 뒤집는다**. R1 문구와 P 결과는 [4단계 구현 메모](#4단계-구현-메모-2026-11-29)에 그대로 남긴다.
- **다시 볼 조건**: ES 모듈을 지원하면(D3) **가(명세)로 바꾼다**. 매칭 자리(`dom_select.rs`)의 주석과 테스트 `defined_is_always_true_in_round_4` 가 이 조건을 가리킨다(4d).

### N6. 2단계 보충 ② 의 제3자 호스트 규칙 (녹화 윤리)

D1 보충 ②("`offline-miss` 로 잡힌 GET 하위 리소스만")는 미스 목록을 그대로 다시 받는다. 그런데 미스에는 광고·분석 호스트의 GET 비콘, 페이지 API(fetch/XHR)도 섞인다. 지금 보충 도구(`--supplement`)는 사이트 실행을 온라인으로 통째로 다시 돌려 **모든 GET 을 보낸다**(아래 0단계 S).

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | 미스 목록 파일을 걸러서 받는다: (i) 종류가 css·js·font·img 면 호스트와 무관하게 받는다(3차 녹화가 이미 받은 종류). (ii) 그 밖(fetch/XHR·문서·알 수 없음)은 **문서와 같은 호스트일 때만** 받는다. (iii) 경로·쿼리에 비콘 흔적(`collect`·`beacon`·`pixel`·`track`·`log`)이 있으면 종류와 무관하게 받지 않는다. 걸러진 수는 `supp_skipped` 로 남긴다 |
| 나 | 미스 목록 전부(같은 호스트·제3자 구분 없음) |
| 다 | 같은 호스트만 |

권고 이유: 3차 녹화 윤리의 목적은 "제3자에게 가짜 노출을 최소화"였다. 미스 목록을 다시 받는 것은 사이트의 앱이 다시 도는 것보다 노출이 훨씬 작고, (i)은 3차 녹화에서 이미 같은 종류를 받았다.

**결정(2026-11-28, 사용자)**: **가** — css·js·font·img 는 호스트 무관, 그 밖은 문서와 같은 호스트만, 비콘 흔적 URL 은 제외, 걸러진 수는 `supp_skipped`.

---

## 결정 (사용자 — 2026-11-28)

각 결정은 선택지 → **권고** → 이유 → **결정** 순서다. 사용자가 2026-11-28 에 D1–D8 을 모두 권고안대로 정했다(각 절 끝 "결정" 줄). 선택지와 이유는 나중에 다시 볼 수 있게 남겨 둔다. 리뷰 뒤 다듬은 내용은 "리뷰 반영" 줄로 붙였다. 결정 자체를 다시 정해야 하는 것은 위 N 절로 옮겼다.

### D1. 코퍼스 캐시 — 3차 동결 캐시를 그대로 쓸까, 다시 녹화할까

지금 캐시(`compat-cache/net/`, 2026-11-26 녹화)의 알려진 결함은 둘이다:
- **kowiki 스킨 시트가 없다.** 녹화 때 `load.php?…skins.vector…` 시트 요청이 **HTTP 429**(요청 과다)를 받았다. enwiki 와 같은 Wikimedia 서버를 연달아 녹화해서다. 429 응답은 그대로 캐시됐다. 엔진은 200 이 아닌 CSS 를 버리므로(`net::load_css`) 동작은 정상이다. 3차 3a·5r 의 "kowiki 스킨 CSS 미적용"·"`--color-base` 선언 없음"은 **엔진 버그가 아니라 녹화의 결함**이다.
- **crates.io 문서가 404·빈 본문이다**(3차 K5). 문서 요청이 HTML 을 받는다고 밝히는 `Accept` 를 보내지 않아서로 추정한다. 캐시 키에 헤더가 없어서, 엔진을 고쳐도 그 항목을 지우고 다시 받아야 결과가 바뀐다.

이에 더해 **2단계(JS)가 새 요청을 낳는다.** 스크립트가 일찍 죽어 요청하지 않던 청크·API·이미지가, 스크립트가 더 멀리 가면 요청된다. 녹화에 없는 요청은 `offline-miss`(`ok*`)가 된다.

| 선택지 | 내용 | 득 | 실 |
|---|---|---|---|
| A | 완전 동결. 재방문 없음 | 3차와 바로 비교, 예의 비용 0 | kowiki·crates.io 를 4차 내내 잘못 잼. 2단계 효과가 `ok*` 에 가려짐 |
| **B (권고)** | 동결 유지 + **표적 보충 두 번**: ① 0단계에 kowiki 스킨 시트와 crates.io 문서(N1-나). ② 2단계 끝에 미스 목록(걸러 받기는 N6) | 결함 둘을 고치고 나머지의 비교 가능성은 지킨다 | 두 곳을 다시 방문. ②는 11-26 문서와 다른 날의 하위 리소스가 섞인다(해시 청크가 사라졌으면 404 로 기록하고 그대로 둔다) |
| C | 전체 재녹화(25곳, 새 날짜) | 결함 없는 출발 | 3차와 비교가 끊김. 25곳 재방문 |

권고 이유: 4차 목표는 새 기준선 대비 비율이라 C 가 꼭 필요하지 않고, 결함은 두 곳에만 있다. 방문은 3차 녹화 윤리를 그대로 따른다: robots.txt 1회 **새로 받아** 확인, `User-agent: *` 그룹, 차단이면 `blocked` 만 남기고 우회 안 함, GET 만, 식별 토큰 없는 기본 UA, 순차, 요청 사이 2초.

**결정(2026-11-28, 사용자)**: **B** — 동결 캐시 유지 + 표적 보충 두 번(0단계 ①: kowiki 스킨 시트·K5 뒤 crates.io 문서, 2단계 끝 ②: `offline-miss` 로 잡힌 GET 하위 리소스만). 사이트 재방문은 위의 3차 녹화 윤리 그대로 승인됨.

**리뷰 반영**: 지금 도구는 설계와 맞지 않는다. `--supplement` 는 **사이트 이름**을 받아 probe 를 온라인으로 통째로 다시 돌리고, 녹화된 robots 판정을 다시 쓰며(`compat-corpus.sh` 249–251행 — 다시 확인하지 않음), fetch/XHR·GET 비콘까지 모든 GET 을 보낸다(`net/cache.rs` 는 GET 이 아닌 것만 막음). 2초 간격도 사이트 사이에만 있다. 그래서 0단계에 새 도구 `--refetch` 를 만든다(0단계 S). crates.io 는 문서만(N1-나), 보충 ②는 제3자 규칙 N6-가로 걸러 받는다.

### D2. 사이트를 더할까

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | 더하지 않는다. 25곳 그대로(측정 20곳) |
| 나 | 3~5곳을 "4차 추가분"으로 녹화하되 목표 비율에서는 빼고 따로 보고 |
| 다 | 에이전트 과제 모양의 둘째 쪽(검색 결과·문서 안 링크를 따라간 쪽 등)을 사이트마다 1장 |

권고 이유: 4차의 주 대상은 지금 20곳에서 이미 많이 잡힌다. 스크립트 에러가 16곳, 클릭이 거절될 관찰 요소가 10곳, 뷰포트보다 넓은 상자가 8곳에 있다. **다**는 가치가 크지만 따라갈 쪽을 고르는 일이 따로 필요해 5차 후보로 둔다.

**결정(2026-11-28, 사용자)**: **가** — 사이트를 더하지 않는다(25곳, 측정 20곳). **다**(둘째 쪽 녹화)는 5차 후보로 남긴다.

### D3. JS 항목을 4차에 넣을까, 따로 JS 차수로 뺄까

측정(리뷰 뒤 고침): 20곳 중 **16곳**에 최상위 `Uncaught` 가 있다. 그중 **10곳**의 *첫* 에러가 클래식 스크립트용 작은 API 가 없어서다(bbc·d2·example·google·hani·kakaocorp·microsoft·naver·velog·yna). 나머지 6곳(apple·daum·docsrs·enwiki·kowiki·korea-kr)은 첫 에러가 page-bug 모양이지만, 그 가운데 4곳은 뒤쪽 줄에 없는 API 가 있다. 그래서 **어떤 줄이든 없는 API 가 있는 사이트는 14곳**이다([부록 B](#부록-b--js-에러-사이트별)).

가장 흔한 것은 `getElementsByTagName` 이다 — 첫 에러 5곳(naver·hani·kakaocorp·bbc·microsoft) + 뒤쪽 줄에만 3곳(google·korea-kr·yna), 모두 8곳. jQuery 1.9.1 초기화도 여기서 죽는다. 그 밖은 `matchMedia`·`customElements`·`URL`·`TextEncoder`·`structuredClone`·`insertAdjacentHTML`·`IntersectionObserver`…다. 첫 page-bug 모양 가운데 enwiki·kowiki(`match` of undefined)와 korea-kr(`length` of undefined)는 `document.cookie` 부재로 추정한다.

ES 모듈이 필요한 것으로 확인된 곳은 naver 하나다(모듈 스크립트는 5곳에 있다).

| 선택지 | 내용 | 득 | 실 |
|---|---|---|---|
| 가 | JS 전부(작은 API + ES 모듈) 4차에 | 한 번에 끝 | 모듈 로더는 그 자체로 L 규모 — CSS·레이아웃 단계가 밀림 |
| **나 (권고)** | **작은 클래식 API 는 4차 2단계**, ES 모듈은 **별도 설계 문서**(spa-roadmap Tier 2 — 4차 다음) | 14곳의 없는 API 를 직접 겨냥 | naver 본문은 4차 뒤에도 비어 있음 |
| 다 | JS 는 빼고 CSS·레이아웃만 | 3차와 같은 성격 | 기대 컨트롤 누락 7곳 중 5곳이 JS 원인 — 에이전트 지표가 거의 안 움직임 |

권고 이유: 에이전트가 못 찾는 컨트롤의 대부분이 "스크립트가 일찍 죽어서 그 컨트롤을 안 그림"이다([부록 C](#부록-c--기대-컨트롤-누락-진단)). 작은 API 하나하나는 크지 않고, 3차 견고성 규칙을 따르면 된다. 다만 양파 구조라 끝이 불확실해서, 2단계는 **개수로 묶는다**(2단계 "진행 방식").

**결정(2026-11-28, 사용자)**: **나** — 작은 클래식 API 는 4차 2단계, ES 모듈은 별도 설계 문서(spa-roadmap Tier 2, 4차 다음).

### D4. 목표 수준

**N2 가 이 절을 대체한다**(근거가 틀렸다: ④ 15곳 → 10곳, ② 미측정, ③ 이 늘 수 있음). 아래 표는 기록으로만 남긴다 — 목표는 [N2](#n2-d4-목표-고쳐-쓰기-d4-를-다시-정함).

| 지표 (초안 정의) | 지금 값 | 보수 | 권고 | 공격 |
|---|---:|---:|---:|---:|
| 견고성: panic/timeout/nav-fail · `[mb-budget]` | 0/0/1 · 0 | 0/0/1 · 0 | 0/0/0 · 0 | 같음 |
| ① 기대 컨트롤 누락 사이트 | 7/20 | ≤5 | ≤3 | ≤2 |
| ② `obs_unreachable` | 미측정 | −50% | −75% | −90% |
| ③ 최상위 `Uncaught` 줄 | 96 | −40% | −60% | −80% |
| ④ "없는 API" 가 첫 에러인 사이트 | ~~15~~ **10** | ≤8 | ≤4 | ≤2 |
| 보조: 합산 버린 선언 ours | 1,356 | −30% | −50% | −70% |
| 보조: 버린 규칙 ours | 1,506 | −80% | −85% | −95% |

**결정(2026-11-28, 사용자)**: **권고** 열을 4차 목표로 한다. 수치는 0단계 끝 `r4-base` 로 다시 적되 비율은 그대로 둔다.

**대체됨(2026-11-28, 사용자 — N2)**: 이 절의 표와 결정은 [N2](#n2-d4-목표-고쳐-쓰기-d4-를-다시-정함)가 대체한다. 4차 목표는 N2 의 표 하나뿐이다(이 절은 기록으로만).

### D5. 관찰 계약: `visibility: hidden` 요소를 관찰에서 뺄까

지금 엔진은 `visibility` 를 **아무도 읽지 않는다.** `css::properties::RENDERED` 밖이고 상속 속성 목록에도 없다. 16곳에 선언 303개가 "파싱만"으로 남는다. 그래서 `visibility: hidden` 인 메뉴·대화상자·드롭다운이 그려지고, 관찰에 나오고, 클릭된다. Chrome 은 그리지 않고, 접근성 트리에서 빼고, 클릭이 통과한다.

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | Chrome 처럼: 계산값이 `hidden`/`collapse` 인 상자는 그리지 않고, 히트 테스트·링크 목록이 건너뛰고(자손이 `visible` 이면 그 자손은 보임), **관찰에서도 뺀다** |
| 나 | 그리기·히트 테스트만 고치고 관찰엔 남긴다 |

권고 이유: 3차 3a 의 "관찰은 클립을 안 본다(sr-only 텍스트도 관찰)"는 sr-only 텍스트가 보조 기술에 읽히는 글이어서 정한 규칙이다. `visibility: hidden` 은 보조 기술에도 안 읽힌다. 관찰에서 빼는 쪽이 같은 원칙(a11y 식)이다.

**결정(2026-11-28, 사용자)**: **가** — 계산값 `visibility: hidden`/`collapse` 인 요소는 그리지 않고, 히트 테스트가 건너뛰고, 관찰에서도 뺀다(1a).

**리뷰 반영**(표준과 맞추며 붙는 것 — 결정의 범위 안):
- 접근 가능한 이름(accname 1.2 §2A/2B): 숨은 자손의 글은 이름에서 빠진다. 단 `aria-labelledby`/`aria-describedby` 가 **직접 가리킨** 숨은 요소의 글은 들어간다.
- 숨은 요소에는 클릭·`type`·`select`·포커스를 모두 거절한다. Tab 순서에서도 뺀다.
- `<col>`/`<colgroup>` 의 `collapse` 는 셀에 상속되지 않는다.
- `inert`·`opacity:0`·`aria-hidden` 은 [N4](#n4-d5-의-경계-사례-셋-관찰-계약)에서 정했다(`inert` 는 빼고, `opacity:0` 은 남기고, `aria-hidden` 은 4차에서 무시 — 1a).
- **잃는 것(위험)**: `:hover` 로만 열리는 메뉴(호버하면 `visibility:visible`)의 링크가 관찰에서 사라진다. 에이전트에게는 호버 도구가 없고, 부모가 링크면 부모를 누르는 순간 이동해 버린다. 0단계 P1 표본이 "`:hover`/`:focus-within` 규칙이 드러내는 것"을 따로 분류하고, **5차 후보 "hover 도구"**로 적는다.

### D6. 기대 컨트롤 철자 고치기 (측정 정의 변경)

d2 의 기대 컨트롤 `link:helloworld` 는 관찰에 실제로 있는 링크 이름 **"Hello world"** 와 맞지 않는다. 이름 부분 일치가 띄어쓰기에서 걸린다. **권고: `link:hello world` 로 고친다**(0단계, 이 문서의 표를 먼저 고친 뒤 tsv).

**결정(2026-11-28, 사용자)**: 고친다 — d2 기대 컨트롤 `link:hello world`(0단계 T).

### D7. 4차에서 일부러 뺄 것 확정

| 항목 | 권고 | 이유(측정) |
|---|---|---|
| ES 모듈(Tier 2) | **뺀다** → 별도 설계 문서 | D3 |
| `<body>` 를 taffy 고유 노드로(3차 5s 선택지 (a)) | **뺀다** → 5차 | 3차 5s: 오늘 효과 1상자. 4차 레이아웃 항목은 전부 레거시 쪽 수정 |
| `:is()` 매칭 메모(결합자 중첩 상한 2 올리기) | **뺀다** | 상한에 걸리는 규칙 13개(mdn 8·github 5). 3차 견고성 결정을 뒤집을 근거 없음 |
| `:has()` | **뺀다** → 5차(무효화 설계와 함께) | 125규칙·10곳(github 71). 일의 대부분은 무효화. 에이전트 영향은 주로 폼 꾸밈 |
| CSS 생성 콘텐츠 **그리기** | **뺀다** → 5차. 4차는 `content` **파싱**과 **접근 가능한 이름에 넣기**(5c — 리뷰 반영) | 파싱만 6,062선언·18곳, 대부분 아이콘 글꼴 글리프 |
| 네이티브 CSS 중첩(`&`) | **뺀다** → 5차 | velog 한 곳 73규칙 |
| `@import`·`@container` | **뺀다**(0단계 P6 에서 바이트만 잼) | `@import` 문 yna 3·d2 2, `@container` 원문 22 |
| `border` longhand 체계(3차 1b 후보) | **뺀다** | 동작 차이 없음 |
| R7 레이아웃 상자의 스타일 깊은 복사 | **뺀다** → 별도 작업 | 코퍼스 `[mb-budget]` 0 |
| 이미지 타일 캐시(3차 F3b 기록) | **뺀다** | 코퍼스 래스터 최장 36.5ms |

**결정(2026-11-28, 사용자)**: 위 표 그대로 전부 뺀다(5차 이후·별도 작업).

### D8. `document.cookie` 의 저장 모델 (2단계 세부)

enwiki·kowiki 의 첫 스크립트가 `document.cookie.match(…)` 에서 죽어 `client-nojs` 화면으로 남는다(3차 1r). korea-kr 의 첫 에러도 쿠키 문자열의 `length` 로 보인다(추정). 지금 엔진은 HTTP 쿠키도 다루지 않는다(`net` 에 `Cookie`/`Set-Cookie` 처리가 없다).

| 선택지 | 내용 |
|---|---|
| a | 문서 하나 동안만 사는 문자열 |
| **b (권고)** | 세션 동안 메모리 저장소, 스크립트 읽기·쓰기만, HTTP 헤더와는 안 섞음 |
| c | HTTP `Set-Cookie`/`Cookie` 까지 — 자격증명 규칙과 같이 설계할 별도 결정 |

**결정(2026-11-28, 사용자)**: **b** — 세션 동안 출처별 메모리 저장소, 스크립트 읽기·쓰기만, HTTP `Cookie`/`Set-Cookie` 와 섞지 않는다(2b). (키 = 도메인·경로·이름, 리뷰 반영)

**리뷰 반영(b 의 뜻 그대로, 명세에 맞게 다듬음)**: 쿠키의 키는 "출처"가 아니라 **(도메인, 경로, 이름)**이다(RFC 6265 §5.3).
- **범위**: 포트로 나누지 않는다. `Secure` 가 아닌 쿠키는 http/https 가 공유한다. `Domain=` 쿠키는 하위 도메인이 공유한다. 공개 접미사 목록(PSL)이 없으므로 `Domain` 은 **호스트와 같을 때만** 받는다. 저장은 호스트별이고 host-only 표시를 둔다.
- **경로**: 기본 경로는 문서 경로의 디렉터리다.
- **읽기 결과**: `name=value` 를 `"; "` 로 잇고, 순서는 경로가 긴 것 먼저, 그다음 만든 순서다(§5.4).
- **만료**: `Max-Age` 가 `Expires` 를 이긴다. 0 이하이거나 지난 날짜면 지운다. 시계는 엔진 시계다.
- **속성**: `Secure` 는 보안 출처에서만 받는다. 스크립트가 `HttpOnly` 로 쓰면 통째로 무시한다(6265bis). 불투명 출처는 읽으면 `""`, 쓰기는 무시한다.
- **상한(Robustness 규칙)**: 쿠키 하나 4096바이트, 도메인당 180개(Chrome).

---

## 범위와 순서

| 단계 | 내용 | 왜 이 순서 | 노력 |
|---|---|---|---|
| **0** | 측정·견고성 정비: `mb-agent` 의 도달 판정 함수 + probe 새 열(`obs_unreachable` 합집합·JS 판정·슬리버 줄 수·`misses.tsv`), ours/browser-too 표 동결, D6 철자, `compat4` 골든·eval 만들기, `--refetch` 도구와 보충 ①, **K5** `Accept`, 기준선 `r4-base` | 주 지표를 잴 열이 아직 없다. 3차의 교훈대로 probe 와 분류표를 먼저 바꾸고 옛 엔진으로 "전"을 잰다 | M (3.5일) |
| **1** | 에이전트 정합성: `visibility`·`inert`, `pointer-events` + 가로챈 클릭 거절, **링크도 히트 테스트로**, **히트 테스트 z-order**, in-view centre 클릭, 닫힌 드롭다운, `<noscript>` 파싱 | 관찰·클릭 계약을 바꾸는 단계라 **맨 앞**이어야 이후 요소 diff 를 원인별로 가를 수 있다. 2단계가 살릴 JS 메뉴는 대개 `visibility:hidden` 으로 닫혀 있다 | M (3.5~4일) |
| **2** | 작은 JS API(클래식): 조회·조작 → 플랫폼 객체 → `customElements`, 상대 URL `fetch`/XHR. 끝에 보충 ② | 14곳의 없는 API. **DOM 을 크게 바꾸니 레이아웃·CSS 보다 앞** | L (7일 상당, 개수로 묶음) |
| **3** | 레이아웃: `display: contents`, 블록을 품은 인라인 폭, 뷰포트보다 넓은 상자(진단은 2단계 뒤 라벨로), 표 min-content, shrink-to-fit `%` | 에이전트에게 보이는 결과가 CSS 버림 수보다 크다 | M (5일) |
| **4** | 셀렉터: `:lang()`, `:target`, `:popover-open`(+ UA 숨김 규칙), `:indeterminate`, `:placeholder-shown`, `:read-only/:read-write`, `:dir()`, `:defined`(N5) | 작다. **5단계보다 먼저** — 살아난 규칙의 선언이 5단계 "전"에 들어가게(3차 4a 교훈) | S (2일) |
| **5** | CSS 값: 5a 배치 값 → 5b 색 → 5c 그림·파싱만(+ `content` 를 접근 가능한 이름에) | 보조 지표. 5a 는 배치를 바꾸니 먼저 | M (3~4일) |

**실행 순서 = 번호 순서**: 0 → 1 → 2 → 3 → 4 → 5. 1단계의 `visibility` 는 2단계보다, 4단계의 셀렉터는 5단계보다 먼저여야 측정이 오염되지 않는다. 3과 4는 서로 독립이지만 에이전트 영향이 큰 3을 먼저 둔다.

**노력의 뜻**: 일수는 **상대 크기**다(합계 약 24~26일 상당 — [요약](#4차-전체-노력위험-요약)). 3차는 18일로 어림했지만 달력으로 3일(11-26 녹화 → 11-28 `final`) 만에 끝났고, 중간에 끼운 부분이 10개를 넘었다. 그래서 끝을 정하는 것은 일수가 아니라 **개수 규칙**이다(2단계 "진행 방식", 3c "모양 다섯", 5c "우선순위 넷", 단계당 끼워 넣기 2개).

**범위 밖(5차 이후, [D7](#d7-4차에서-일부러-뺄-것-확정))**: 포커스된 링크·버튼의 Enter 활성화(1단계 계약 갱신에서 발견 — 힌트에서 Tab + Enter 를 뺌, 2026-11-29), ES 모듈, `<body>` taffy 고유, `:is` 메모, `:has()`, 생성 콘텐츠 그리기, CSS 중첩, `@import`·`@container`, longhand 테두리, R7, 이미지 타일 캐시, 둘째 쪽 녹화(D2 다), HTTP 쿠키(D8 c), hover 도구(D5 위험), 가로 스크롤, `position: sticky`(원문 68·9호스트 — 정적 배치로 읽혀도 클릭 좌표는 맞다), 스크롤 컨테이너 안 스크롤(5차 후보 — 3a 뒤 mdn 사이드바 링크 111이 이것으로 `clipped`, 사용자 2026-11-29), `-webkit-line-clamp`, Shadow DOM(2c), **동적으로 넣은 `<script>` 실행**(5차 후보 — 2b 에서 발견: 이 엔진은 문서에 원래 있던 클래식 스크립트만 돌린다. API 가 아니라 스크립트 불러오기 모델을 바꾸는 일이다. enwiki 의 접힌 navbox "show" 토글(`jquery.makeCollapsible`, ResourceLoader 가 넣음)이 이것으로 생기지 않고, ① enwiki `link:main page` 도 이것 때문에 계속 누락으로 남는다 — 사용자 2026-11-29), **`ReadableStream`**(5차 후보 — velog 첫 에러, Next.js RSC 스트림. 스트림 표면 전체라 너무 큼 — 사용자 2026-11-29), 옛 비표준 **`함수.arguments`**(korea-kr 첫 에러 — QuickJS 엔진 갭, 4차 범위 밖 — 사용자 2026-11-29), **3d 표 min-content 바닥·3e shrink-to-fit `%` 폭**(코퍼스에 대상이 없음 — 3단계 P, 사용자 2026-11-29. 계획한 테스트 둘은 3단계 테스트 절에 5차 메모로 남김), 3단계 S6 에서 드러난 5차 후보 셋(사용자 2026-11-29): **`-webkit-line-clamp`**(이미 [A.3](#a3-레이아웃) 에서 범위 밖 — korea-kr 머리기사 관련 뉴스 8 이 이것으로 덮임), **두 삽입값(`top`+`bottom`)으로 absolute 높이 정하기**(2패스가 위치만 옮기고 높이를 안 정함 — 같은 korea-kr 8), **세로 flex 의 `flex-wrap`**(legacy 세로 flex 가 감지 않음 — yna 꼬리말 메뉴 3).

**공통 규칙** (3차 [공통 규칙](compat-round3.md#범위와-순서)을 그대로 잇고, 달라지는 것만):
- 실패하는 테스트 먼저. 픽스처는 손으로 쓴 작은 HTML/CSS/JS이고, **예외는 MIT 라이선스 jQuery 1.9.1·3.7.1 원본**이다(2a — 라이선스 머리말 유지, `crates/mb-runtime/tests/fixtures/vendor/`. 1.12.4 는 디스크에 없어 동결 캐시의 공식 3.7.1 빌드로 바꿈 — SRI 해시 확인, 다운로드 없음, 부모 세션 확인 2026-11-29). 실사이트 원문은 git-ignored `compat-cache/` 에만 둔다. 이 문서에도 개수·속성 이름·짧은 셀렉터·API 이름만 쓴다.
- 단계 하나 = 커밋 하나(필요하면 하위 커밋). `cargo test --workspace` green + `cargo clippy --workspace --all-targets` clean + `cargo fmt`. 테스트 수 변화는 커밋 본문에. 커밋은 부모 세션이 사용자 승인 뒤에 한다.
- **끼워 넣는 부분**(3차의 2.1a·F1–F4·5m 같은 것): 시작 전에 이 문서에 **이름과 이유**를 먼저 적는다(진행 표 행 + 단계 절 메모). **한 단계에 끼워 넣는 부분이 2개를 넘으면** 3번째를 시작하기 전에 범위를 사용자와 다시 본다.
- 결정성(AGENTS.md):
  - 새 JS API 는 엔진 시계·시드 난수만 쓴다.
  - `matchMedia` 는 `css::media::evaluate` 와 같은 고정 문맥.
  - `screen` 은 뷰포트로 만든 상수.
  - 쿠키 만료는 엔진 시계.
- **측정 프로토콜**: 3차와 같다. 단계마다 ① probe 커밋 → 옛 엔진으로 "전", ② 엔진 커밋 → "후". 판정은 release 빌드로 한다. **각 단계의 "전"은 앞 단계의 "후" 라벨**(그 단계에 P 가 있으면 P 라벨)이다 — 라벨 목록은 [부록 D](#부록-d--측정-재현과-명령). `r4-base-sup` 은 ③·④·보조 지표의 기준일 뿐 단계의 "전"이 아니다. 4차 동안 캐시는 D1 결정대로 **두 번만** 바뀐다: 0단계 보충 ①, 2단계 끝 보충 ②. 그 밖의 보충·재녹화는 이 문서를 먼저 고치고 사용자가 정한다.
- **지표 정의를 바꾸려면 이 문서의 표를 먼저 고친다.** 4차에 새로 동결하는 것:
  - `obs_unreachable` 의 구성과 우선순위(0단계 P2);
  - 도달 판정의 ours/browser-too 표(P2b);
  - JS 판정 목록 파일 `scripts/compat-js-apis.tsv`(P4).
  목록을 바꾸면 문서를 먼저 고치고, **앞선 모든 라벨을 다시 분류**한다. P4 는 저장된 `console.txt` 의 후처리라 엔진을 다시 돌릴 필요가 없다.
- 단계 끝마다 [진행 표](#진행-표)와 [compat-survey.md](compat-survey.md) 의 사이트별 수치를 갱신한다.
- **에이전트 영향 기준**(단계 공통 — 리뷰 반영):
  - 기대 컨트롤 **전부 발견**.
  - **두 라벨에 모두 있는 요소 중 새로 닿지 않게 된 것 = 0**. probe 가 `unreachable.txt` 를 쓰고 `compat-corpus.sh diff` 가 비교한다.
    - 1차 키 = **가장 가까운 `id` 조상 기준의 상대 경로** + 역할 + 이름(2단계가 노드를 끼워 넣어도 `id` 아래 경로는 덜 흔들린다).
    - 2차 검사 = (역할, 이름) **다중집합** 비교(1차 키가 경로 변화로 못 짝지은 것을 사람이 볼 목록으로).
    - 5c 는 이름을 바꾸므로(`content` → 이름) **이름 없는 키**(`id` 상대 경로 + 역할)로 판정한다.
  - 관찰 요소당 `obs_unreachable` 비율이 늘지 않음.
  - 단계 전후 요소 diff 마다 정상/버그 판정을 진행 표 메모에.
  - "총수가 늘지 않음"은 기준이 아니다. 2단계는 JS 가 요소를 더하고, 3·5a 는 기하를 바꾸므로 구조적으로 깨진다. 대신 진행 표에 구성 요소별 변화 열을 둔다.
- **추적 골든 + eval**(단계별 기대표는 [부록 E](#부록-e--골든eval-단계별-기대표)): `mb-agent/tests/fixtures/compat4.html` 과 그 골든, eval 시나리오 `eval/scenarios/compat4-menu.json`, LLM 없는 대응 테스트 `compat4_menu_opens_through_its_script_and_leads_to_docs` — **셋 다 0단계 항목 G 에서 만든다**. eval 실행은 **사용자가 자기 터미널에서** 한다(`scripts/eval-run.sh` → `claude -p`). `compat4.html` 맨 위 주석의 "Chrome 이라면" 목록은 항목마다 **어느 단계에서 맞아지는지** 적는다.

---

## 0단계 — 측정·견고성 정비

### 목표

4차 주 지표를 **잴 수 있게** 하고, 측정을 흐리는 결함(녹화 429, K5, 철자)을 걷어 낸 뒤 4차 기준선을 잡는다. 엔진 동작 변경은 K5 하나다. 도달 판정 함수(P2)는 새 라이브러리 코드지만 아무 동작도 바꾸지 않는다.

### 세부 항목

**P1 — 숨은 관찰 요소**: 관찰된 요소마다 `visibility` 를 판정해 `obs_hidden_visibility` 열과 `summary.txt` 표본(역할·이름 앞 40자)을 낸다.
- 리뷰 반영: 옛 엔진에서는 `visibility`·`pointer-events` 가 **상속 목록에 없어서**(`style/mod.rs` `INHERITED_PROPERTIES`) 계산값에 자기 선언만 남는다. 그래서 P1 은 1a 전까지 **조상을 올라가며** 가장 가까운 선언을 찾는다(`visible` 이 다시 켜면 거기서 멈춤). 1a 뒤에는 자기 계산값만 본다. 결과가 같은지 1a 커밋에서 확인한다.
- 같은 방식으로 `pointer-events: none` 인 관찰 요소를 `obs_pointer_none` 으로 센다.
- 표본은 **`:hover`/`:focus-within` 규칙이 `visible` 로 드러내는 것**을 따로 표시한다(D5 위험의 크기).

**P2 — 닿지 않는 관찰 요소(`obs_unreachable`)**: 에이전트가 보지만 클릭이 제대로 가지 않는 요소의 **합집합**이다. 요소마다 범주 하나이고, 아래 우선순위에서 처음 맞는 것이다(동결):
1. **`hidden`** — `visibility` 가 숨김(P1), 또는 자기·조상에 `inert` 속성(N4). 1a 뒤에는 관찰에서 빠지므로 0.
2. **`clipped`** — 클립이 다 가려 거절됨(3차 3b `elements_clipped_out`, 지금 276).
3. **`offscreen_x`** — 보이는 상자(클립 적용 뒤)와 가로 뷰포트 `[0, 폭)` 의 교집합이 비어 있음. 오늘은 이 클릭이 **성공한다**(사실 1). 사람·스크린샷이 못 보는 것을 누르는 몫이다.
4. **`intercepted`** — 클릭 점(in-view centre — 1c 와 같은 계산)의 히트가 그 요소·자손이 아니고, 히트 노드의 조상 `<label>` 이 그 요소와 연결된 라벨도 아님.
   - 링크도 같은 히트 규칙으로 센다(N3 의 귀결 — 1b 뒤 링크 이동이 히트를 따른다). 옛 엔진에서 링크는 기하 판정으로 이동했지만, 측정은 처음부터 Chrome 규칙으로 한다.
   - 원인을 세 열로 가른다: `pointer_none_overlay`(덮개가 `pointer-events:none`), `z_order`(오늘의 히트가 DFS 문서 순서상 마지막 상자를 고르고 z-index 를 모름 — 페인터 순서로 다시 보면 대상이 맞는 경우), `other`. **셋 다 1b 가 맡는다**(1b-z 가 `z_order` 를 고친다).
- 열: `obs_unreachable` + 범주별 `obs_u_hidden`·`obs_u_clipped`·`obs_u_offscreen_x`·`obs_u_intercepted`(그 안에 원인 셋). 범주별 합 = 총합(겹쳐 세지 않음).
- **스크롤 위치**: probe 의 관찰은 `full_snapshot`(스크롤 0)이다. 판정은 요소마다 **`click` 이 `scroll_into_view` 로 고를 스크롤 위치**를 계산하고, 그 값을 실제 엔진과 같이 `clamp_scroll`(`state/events.rs` 242행 — 휠 입력이 이 함수로 잘린다)로 자른 위치에서 히트를 본다. `reach` 는 두 함수를 그대로 쓴다(따로 계산하지 않음).
- **코드 자리**: 판정은 **mb-agent 라이브러리 함수** `mb_agent::reach`(신규 모듈, `pub`)에 두고 단위 테스트로 고정한다. 그 안에 `index::find_visible_rect` 를 감싼 공개 함수, `click_point` 를 메서드에서 뽑아낸 자유 함수(`click_point(rect, scroll, viewport)`), 범주 판정이 들어간다. `index` 모듈이 지금 `pub` 이 아니어서(`mod index;`) 필요하다. `AgentBrowser::click` 은 같은 함수를 부르게 바꾼다 — 리팩터링만이고 동작은 같다(골든·액션 테스트 그대로). probe 는 그 함수를 부르기만 한다.

**P2b — 도달 판정의 ours/browser-too 표 (P 커밋 전에 동결)**: Chrome 에서도 같은 것은 목표에서 뺀다. 3차 분류표처럼 **결과를 보기 전에** 정한다.

| 범주 | 판정 | 분류 |
|---|---|---|
| `offscreen_x` | 상자가 작성자 오프셋으로 화면 밖에 있음: 자기나 조상의 `transform: translateX(…)` 음수·`left`/`right`/`margin-left` 가 뷰포트 폭 이상 음수(`-9999px` 건너뛰기 링크), 오프캔버스 메뉴(`translateX(-100%)`) | browser-too |
| `offscreen_x` | 그 밖(오른쪽으로 밀린 것 — 넓은 상자·줄바꿈 실패 등 레이아웃) | ours |
| `intercepted` | **세로 작성자 오프셋**: 보이는 상자가 페이지 위쪽 밖에 통째로 있음(아래 끝 ≤ 0 — `top:-100px` 건너뛰기 링크). 클릭 점에 상자가 없다(`no_hit`). 가로의 `-9999px` 와 같은 경우 — **`r4-p0` 를 본 뒤 더함(사용자 결정 2026-11-28): 표가 세로 경우를 빠뜨렸다** | browser-too |
| `intercepted` | 가로챈 요소가 `position: fixed/sticky`(또는 뷰포트를 덮는 `absolute`)이고 뷰포트 넓이의 30% 이상을 덮음(쿠키·모달 덮개) | browser-too |
| `intercepted` | `z_order` 원인 | ours(엔진 갭 — 1b-z 가 고침, 목표 안) |
| `intercepted` | 그 밖 | ours |
| `hidden`·`clipped` | 전부 | ours(Chrome 은 관찰·클릭 대상 자체가 아님 — 우리는 관찰에 내놓음) |

목표 ②는 ours 몫만 센다. 표를 바꾸려면 이 표를 먼저 고친다.

**표 변경 기록**: 세로 작성자 오프셋 행은 `r4-p0` 결과를 본 뒤 더했다(사용자 결정 2026-11-28 — 3차 5r 방식). 옛 정의는 열로 남긴다: `obs_unreachable_ours_p2b0`·`obs_u_intercepted_ours_p2b0`(세로 행 없는 첫 동결 표). 새 정의가 `obs_unreachable_ours`·`obs_u_intercepted_ours`·`obs_unreachable_rate` 다. 범주는 그대로 `intercepted`(원인 `other`)이고 ours/browser-too 구분만 바뀐다. 상자를 0 위에 통째로 두는 것은 음수 오프셋(`top`·`margin-top`·`bottom`·`translateY`)뿐이라 레이아웃 몫을 따로 가르지 않는다.

**P2b 구현 규칙(2026-11-28, `r4-p0` 를 돌리기 전에 적음 — `mb_agent::reach`)**: 표의 말을 코드로 옮길 때 정한 것.
- `offscreen_x` browser-too = 요소나 그 DOM 조상 가운데 하나의 상자가 (a) 자기 `transform` 의 x 이동이 음수(`render::transform_for(..).e < 0` — `translateX(-100%)`·`translate(-50%, …)` 포함) 이거나 (b) `left`·`right`·`margin-left` 가 px 로 `≤ −뷰포트 폭`. `%`·`calc()` 위치는 보지 않는다(ours 쪽으로 — 애매하면 ours).
- `intercepted` browser-too(세로 — 표 변경 기록) = 보이는 상자의 `y + 높이 ≤ 0`. 덮개 규칙과 별개로 판정하고(`Interception::above_page`), 둘 중 하나면 browser-too.
- `intercepted` browser-too(덮개) = 원인이 `z_order` 가 아니고, 히트 노드에서 위로 대상과의 공통 조상 직전까지 올라가는 사이에 `position: fixed/sticky/absolute` 인 요소가 있고, 그 요소의 보이는 상자 ∩ 클릭 때의 뷰포트 넓이가 뷰포트 넓이의 30% 이상. (엔진은 `fixed` 를 스크롤과 함께 움직이는 `absolute` 처럼 배치한다 — 클릭 스크롤 위치의 뷰포트와 겹치는 넓이로 잰다.)
- 원인 순서: 히트 노드가 `pointer-events: none`(가장 가까운 선언) → `pointer_none_overlay`; 아니면 `view::hit_node_in_paint_order`(페인터와 같은 `walk_paint_order` 를 공유하는 새 함수 — 아직 입력에는 안 씀)의 히트가 대상에 닿으면 → `z_order`; 나머지 → `other`.
- "닿음" = 히트 노드가 대상 자신·DOM 자손이거나, 히트 노드의 조상 `<label>` 이 대상을 라벨함(`for` 가 대상 `id` 와 같음, 또는 `for` 없이 대상을 품음).
- 클릭 점 = 1c 의 in-view centre: (보이는 상자 ∩ `[0, 폭)`) 의 가로 가운데, 세로는 오늘 `click_point` 그대로. 스크롤 = `reach::scroll_target`(오늘 `scroll_into_view` 의 목표) → `state::clamped_scroll`(엔진의 `clamp_scroll` 과 같은 함수).
- P1 의 "가장 가까운 선언": 레이아웃 트리를 내려가며 `visibility`(`hidden`/`collapse` 는 숨김, `visible` 은 켬)·`pointer-events`(`none` 은 켬, 그 밖의 키워드는 끔) 선언을 물려준다. `inert` 는 DOM 조상 속성.
- 관찰 요소는 모두 크기 있는 상자가 있어서(관찰 규칙) 상자 없음(`NoBox`)은 합집합 밖이다.
- **P3**: 줄 수 = `round(텍스트 상자 높이 ÷ layout::line_height_px)`(최소 1) — 레이아웃이 텍스트 상자 높이를 `줄 높이 × 줄 수`로 잡는다. 옛 `slivers` 열은 그대로 두고 `slivers_lines` 를 나란히 낸다.
- **P6**: `import_sheets` = 서로 다른 `@import` 대상 수, `import_cached` = 캐시 `index.tsv` 의 URL 가운데 그 경로(쿼리 제거)로 끝나는 것이 있는 대상 수 — 시트를 합친 뒤라 상대 `@import` 의 기준 URL 이 남지 않아 경로 끝 일치로 근사한다.

**P3 — 슬리버 판정의 줄 수**(3차 5b 의 bbc +29 거짓 양성): 슬리버 = `폭 ÷ (글자 수 ÷ 줄 상자 수) < 3px`, 글자 3개 미만은 여전히 제외한다. probe 판정만 바뀌므로 같은 엔진으로 전후를 나란히 적는다.

**P4 — 스크립트 에러 판정**(리뷰 반영: 저장된 `console.txt` 의 **후처리**로 — `compat-corpus.sh classify <라벨>`):
- **목록 파일** `scripts/compat-js-apis.tsv`(P 커밋에 커밋): 판정 대상 API 이름·종류, 그리고 **연쇄 라이브러리 이름**(`jQuery`·`$`·`wcs_do` 처럼 앞선 스크립트가 만들었어야 할 전역).
- **규칙(동결)**:
  - `missing-api`: `not a function (near "a.b")` 의 `b`, `X is not defined` 의 `X` 가 목록의 API.
  - `cascade`: 같은 실행 앞쪽에 `missing-api` 가 있고 `X is not defined` 의 `X` 가 연쇄 라이브러리 이름.
  - `page-bug`: 나머지. 애매하면 이쪽.
  - 한계: `… of undefined` 모양(쿠키 등)은 규칙으로 못 잡는다. 그래서 ④는 수동 판정표로 한다(N2).
- **열**:
  - `js_first_error` — 첫 `Uncaught` 의 정규화한 메시지(위치 제거, 60자). page-bug 여도 남긴다 — 다음 에러를 잃지 않게.
  - `js_missing_api` — 첫 에러가 `missing-api` 면 그 이름.
  - `js_any_missing_api` — 줄 중 `missing-api` 이름들.
  - `js_error_kinds` — `missing-api:N · page-bug:N · cascade:N`, 메시지 + 위치로 **중복 제거**.
  - `uncaught_dedup`.
- **`js_scripts_completed/total`**: 실행한 클래식 스크립트 중 최상위에서 예외 없이 끝난 수 / 전체. 런타임에 probe 전용 카운터가 필요하다(`net::survey_stats` 와 같은 프로세스 전역 — 관찰·행동엔 안 들어감).
- **테스트**: `classify` 에 픽스처 콘솔 몇 개(missing-api·cascade·page-bug·중복 줄)로 기대 열을 고정한다.

**P5 — 컨트롤 누락 이유 줄**: `controls_missing` 항목마다 "DOM 에 그 이름의 요소가 있나"를 `summary.txt` 에 적는다. 있으면 왜 빠졌나(`display:none`·0 크기·`visibility`·인덱스 밖), 없으면 스크립트가 만들었어야 한다는 뜻이다.

**P6 — `@import` 바이트**: 기존 `import` 열(yna 3·d2 2)에 가져올 시트 수·캐시에 있는지를 더한다.

**P7 — 미스 목록 `misses.tsv`**(2차 리뷰 반영 — N6 걸러 받기에 필요): 지금 캐시의 `offline_misses` 는 `"GET URL"` 문자열만 담고 probe 는 그중 20개만 찍는다. 요청을 내는 자리(문서·CSS·스크립트·이미지·폰트·fetch/XHR·비콘 후보)에서 **요청 종류를 함께 기록**하고(`net::survey_stats` 와 같은 probe 전용 경로), probe 가 사이트별 전체 `misses.tsv`(종류·호스트·URL)를 쓴다. N6 필터는 이 파일을 읽는다(사이트 이름 열은 스크립트가 붙임).

**G — 추적 골든·eval 만들기**: `compat4.html` + 골든, `eval/scenarios/compat4-menu.json`, 대응 테스트 `compat4_menu_opens_through_its_script_and_leads_to_docs`(오늘의 틀린 상태를 단언 — [부록 E](#부록-e--골든eval-단계별-기대표)).

**T — D6 철자**: 이 문서 표 → `scripts/compat-sites.tsv` 의 d2 셋째 열을 `link:hello world` 로. (⑥에서 했다 — `r4-k5` 가 `r4-p0` 와 빈 diff 여야 해서 K5·보충 ① 뒤, `r4-base` 바로 전.)

**S — 보충 도구 `--refetch` 와 보충 ①**(리뷰 반영):
- `compat-corpus.sh record --refetch <미스목록파일>`. 파일 한 줄 = 사이트 이름·URL·종류.
- 캐시 키는 (URL, 메서드, `follows_redirects`, 본문)의 해시다(`net/cache.rs` 94–95행). 문서는 `follows_redirects=false`, CSS 는 `true` 라서 bash 로는 계산할 수 없다. 그래서 작은 **Rust 도우미 예제**(`cache_key URL KIND`)가 키를 내고 그 항목만 지운다. 지금 `cache_key` 는 비공개(`net/cache.rs` 224행)라 도우미가 쓸 수 있게 **내보낸다**(동작 변경 없음). 받는 것도 같은 `net` 경로(GET 만)로 한다.
- 지금 `--supplement` 가 녹화된 robots 판정을 다시 쓰는 자리는 `compat-corpus.sh` 249–251행이다 — `--refetch` 는 그 경로를 쓰지 않는다.
- 규칙:
  - 사이트마다 **robots.txt 를 새로 받는다**(재사용 안 함). 금지면 **옛 항목을 그대로 두고** `blocked` 로 기록한다.
  - 요청마다 2초 간격.
  - 결과가 200 이 아니면 `supp_status` 로 기록하고 그 사이트는 `ok*` 를 유지한다.
  - **429 가 다시 오면 재시도하지 않는다.** kowiki 는 CSS 지표에서 빼고 메모한다.
  - `recorded.tsv` 에 날짜·사유를 남긴다.
- 보충 ① = kowiki 스킨 시트 1개 + crates.io **문서 1개**(N1-나). crates.io 는 K5 엔진 커밋 **뒤**에 한다. 그 문서가 내는 하위 요청은 받지 않는다(미스로 남고 `ok*`).
- 보충 ② 의 미스 목록 파일은 P7 의 `misses.tsv` 를 N6-가 규칙으로 거른 것이다(걸러진 수 `supp_skipped`).
- **테스트**: N6 필터(종류·같은 호스트·비콘 흔적 — 픽스처 `misses.tsv`)와 `cache_key` 도우미(엔진이 쓰는 키와 같은지 — 문서·CSS 둘)를 고정한다.
- 도우미가 0.5일을 넘으면 범위를 다시 본다(이 문서에 적고).

**K5 — `Accept` 헤더**: 이동(문서) 요청에는 Chrome 의 문서용 `Accept`(`text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8` 꼴)를 보낸다. 하위 리소스는 종류별 값을 보낸다(CSS `text/css,*/*;q=0.1`, 이미지 `image/*` 꼴, 스크립트 `*/*`). 정책 게이트·리다이렉트 경로는 그대로다.

**F — 견고성 재확인**: 퍼저 긴 실행(레이아웃·CSS·이미지 각 3만, release)을 `cef51c5` 에서 한 번 돌린다.

**기준선 둘**:
- `r4-base`: 0단계 끝(P + T + 보충 ① + K5). 1단계의 "전", ②의 기준(N2 — 판정은 `r4-final`)·목표 창.
- `r4-base-sup`: 2단계 끝 보충 ② 뒤, **`r4-base` 엔진을 새 캐시로 다시 돌린 것**. **③·④·보조 지표의 기준**이다. 3~5단계의 "전"은 앞 단계의 "후"(3단계는 `r4-js-sup` 뒤의 `r4-layout-p`)다.

### 0단계 구현 메모 (2026-11-28)

**① P — probe 와 동결 표**(옛 엔진, 커밋 대기):
- 동결 순서: P2b 구현 규칙(위)과 `scripts/compat-js-apis.tsv`(api 65 · cascade 13)를 먼저 적은 뒤 `r4-p0` 를 돌렸다.
- 라이브러리: `mb_agent::reach`(공개 모듈) — `visible_rect`(`index::find_visible_rect` 를 감쌈)·`scroll_target`·`scroll_for_click`·`click_point`·`in_view_centre`·`ReachContext::classify`. `AgentBrowser::click` 의 `scroll_into_view`·`click_point`·`target_rect` 가 같은 함수를 부른다(리팩터링만 — 골든·액션 테스트 그대로). 엔진 쪽 동작 무변경 추가 셋: `state::clamped_scroll`(`clamp_scroll` 의 식을 뽑은 자유 함수), `render::paint_order`(페인터의 쌓임 걸음을 방문자로 뽑은 `walk_paint_order` — 페인터도 그것을 씀), `view::hit_node_in_paint_order`(입력엔 아직 안 씀), `layout::line_height_px`(P3).
- P7: `net::RequestKind`(document·css·js·img·font·fetch·xhr·other)를 요청 자리에서 넘기고(`net::fetch_as`, `fetch_without_redirects` = document), 캐시가 미스마다 `SurveyMiss { kind, url }` 를 남긴다. 비콘은 따로 종류가 없다 — 캐시가 GET 아닌 것을 이미 막고(`sendBeacon` 심 없음), GET 비콘은 N6 필터가 URL 흔적으로 거른다(S).
- P4: `js::script_survey_stats`(클래식 스크립트 실행 수 / 최상위 예외 없이 끝난 수, `install_document` 의 실행 고리). 판정 코드는 `examples/compat_support/classify.rs` 하나를 probe 와 테스트(`tests/compat_classify.rs` 6개)가 같이 쓴다. `classify final` 이 부록 B 를 그대로 재현한다: 첫 에러 missing-api **10곳**, 어떤 줄이든 **14곳**, 중복 제거 줄 **83**.
- **`r4-p0` 판정**: 기존 77열이 `final` 과 같다(시간 열 5개 제외 — 차이 0), `diff final r4-p0` 비어 있음. 새 열 23개가 25곳에 다 찍힌다(+ `unreachable.txt`·`element_keys.txt`·`misses.tsv`).
- **첫 측정(20곳 합계, 참고 — 목표 창은 `r4-base` 에서)**: 관찰 요소 4,423 중 `obs_unreachable` 832(ours 812, 18.4%) = hidden 359 · clipped 73 · offscreen_x 94(전부 ours) · intercepted 306(ours 286; pointer-none 덮개 1 · z-order 60 · other 245). 클립 거절 276 중 203 은 `hidden` 이 먼저 잡았다(우선순위대로).
- **진단으로 더한 하위 열(범주는 그대로)**: `obs_u_i_other_no_hit`(16 — 클릭 점에 상자가 아예 없음: `top:-…` 로 위로 치운 건너뛰기 링크, naver 8·mdn 2 …)와 `obs_u_i_other_ancestor`(0 — 점이 대상 상자들의 틈에 떨어져 조상이 맞음). `no_hit` 는 P2b 표에 없는 **세로** 작성자 오프셋이라 지금은 ours 로 센다 — 표를 바꿀지는 사용자 결정(아래 "열린 점").
**② K5 — `Accept`**(커밋 대기):
- `net::RequestKind::default_accept` 가 종류별 Chrome 값을 준다: document `text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8`, css `text/css,*/*;q=0.1`, img `image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8`, 그 밖(js·font·fetch·xhr·other) `*/*`.
- `cached_fetch` 의 **네트워크 클로저 안에서만** 붙인다 — 캐시 키(URL·메서드·`follows_redirects`·본문)는 그대로라 동결 캐시가 그대로 맞는다. 요청이 이미 `Accept` 를 가지면(페이지 `fetch`/XHR 헤더, 대소문자 무시) 붙이지 않는다. ureq 는 기본 `accept: */*` 를 보내지만 우리가 준 `accept` 가 있으면 그것 하나만 보낸다(테스트로 확인 — 중복 줄 없음).
- 테스트(실패 먼저 확인): `document_requests_send_an_html_accept_header`·`subresource_requests_send_a_kind_specific_accept`·`a_page_supplied_accept_is_sent_alone`(`net.rs`, 실제 소켓으로 받은 헤더 줄).
- 정책 게이트·리다이렉트 경로는 손대지 않았다(문서 요청은 여전히 `fetch_without_redirects` 로 hop 마다 게이트).
- **`r4-k5` 판정**: `r4-p0` 와 102열 전부 같고(시간 열 제외 — 차이 0), `diff r4-p0 r4-k5` 비어 있음(요소·닿지 않는 요소 모두). `unreachable.txt`·`element_keys.txt`·`console.txt` 도 바이트까지 같다. `misses.tsv` 는 github·yna 에서 **줄 순서만** 달랐다(하위 리소스를 병렬로 받음 — 집합은 같음) → probe 가 이 파일을 정렬해 쓰게 했다.
- 테스트 1193(+3).

- **열린 점**: ① 위로 치운 요소(`no_hit` 16) → **사용자 결정(2026-11-28): browser-too**. 아래 "P2b 세로 행" 참고. ② T(D6 철자)는 `r4-k5` 가 `r4-p0` 와 빈 diff 여야 해서 K5 뒤·`r4-base` 전에 한다.

**P2b 세로 행(사용자 결정 2026-11-28, 3차 5r 방식 — 커밋 대기)**:
- 순서: P2b 표에 행과 "표 변경 기록"을 먼저 적고 → 코드(`reach::Interception` 이 `overlay`·`above_page` 둘을 따로 들고 `browser_too()` = 둘 중 하나, 테스트 `skip_link_above_the_page_top_is_browser_too`) → 옛 정의 열(`obs_unreachable_ours_p2b0`·`obs_u_intercepted_ours_p2b0`)과 `obs_u_i_above_page` 를 새 열 옆에.
- `r4-p0` 다시 분류(오프라인 재생 — 트리에는 커밋 전 K5 가 있지만 `r4-k5` 가 빈 diff 라 같은 재생): 다른 열은 모두 그대로이고 바뀐 것은 정의가 바뀐 세 열(`obs_unreachable_ours`·`_rate`·`obs_u_intercepted_ours`)뿐이다. `obs_unreachable_ours_p2b0` 는 고치기 전 값(812)을 그대로 재현한다.

  | 20곳 합계 | 첫 표(`_p2b0`) | 새 표 |
  |---|---:|---:|
  | `obs_unreachable_ours` | 812 (0.1836) | **796 (0.1800)** |
  | `obs_u_intercepted_ours` | 286 | **270** |
  | 옮긴 몫(`obs_u_i_above_page`) | — | 16 = `no_hit` 16 전부 (naver 8 · kakaocorp 2 · korea-kr 2 · mdn 2 · docsrs 1 · bbc 1) |

**③ S — 보충 도구(네트워크 없음, 커밋 대기)** — 구현 전에 정한 규칙:
- **목록 파일**(`record --refetch` 의 입력): 한 줄 = `이름<TAB>URL<TAB>종류`(종류 = `net::RequestKind` 이름: document·css·js·img·font·fetch·xhr·other). `#` 줄은 주석, `#skipped<TAB>이름<TAB>N` 줄은 N6 필터가 거른 수(`supp_skipped`). 보충 ①은 손으로 쓰고, 보충 ②는 `compat-corpus.sh refetch-list <라벨>` 이 각 사이트의 `misses.tsv` 를 N6 로 걸러 `compat-cache/corpus/<라벨>/refetch-list.tsv` 로 만든다(같은 URL 은 한 번).
- **N6 필터**(`examples/compat_support/refetch_filter.rs`):
  - (iii) 비콘 흔적이 먼저다. 경로·쿼리를 소문자로 바꿔 영숫자가 아닌 글자로 자른 **토큰**이 `collect`·`beacon`·`pixel`·`track` 으로 시작하거나(`collector`·`beacons`·`pixels`·`tracking` 포함), `log`·`logs`·`logging`·`logger` 와 같으면 종류와 무관하게 거른다. 글자 단위 부분 일치로 하면 `logo.png`·`blog`·`catalog` 까지 걸러져서 토큰으로 정했다.
  - (i) 그다음 css·js·font·img 는 호스트와 무관하게 받는다.
  - (ii) 그 밖(document·fetch·xhr·other)은 URL 호스트가 사이트 문서 호스트(그 라벨 `summary.tsv` 의 `final_url`, 없으면 `compat-sites.tsv` URL)와 **글자 그대로 같을 때만** 받는다.
- **받기**(`crates/mb-runtime/examples/survey_cache.rs refetch URL 종류`): `net::survey_refetch` 가 엔진의 `cached_fetch` 와 같은 와이어 경로(GET 만, 종류별 `Accept`, document 는 리다이렉트를 따라가지 않음)로 받는다. 캐시 항목은 **200 일 때만** 쓴다(옛 항목을 덮음). 200 이 아니면 캐시를 바꾸지 않는다 — 옛 항목은 그대로이고, 미스였으면 미스로 남아 `ok*` 를 유지한다. 그래서 일부러 지울 일이 없다. 키는 `net::cache_key`(내보냄)·`net::survey_cache_key(종류, URL)`(document = `follows_redirects` 거짓)이고, 도우미 `key URL 종류` 가 같은 값을 찍는다.
- **robots**: 받을 URL 의 **출처마다** 그 실행에서 robots.txt 를 새로 한 번 받는다(사이트 문서 출처만이 아니라 CDN 출처도 — 3차보다 엄격). `User-agent: *` 그룹, 3차와 같은 판정기. 금지면 그 출처의 URL 은 받지 않고 `blocked` 로 적는다. 원문은 `compat-cache/corpus/robots/refetch-<UTC 날짜시각>/<호스트>.txt`.
- **예의**: 순차, robots 요청과 문서·리소스 요청을 모두 포함해 **요청 사이 2초**, 재시도 없음(429 도), 3차와 같은 데스크톱 UA(식별 토큰 없음).
- **기록**: `compat-cache/corpus/refetched.tsv`(이름·URL·종류·robots 판정·근거 규칙·UTC 날짜·`supp_status`). `supp_status` = HTTP 코드, 또는 `blocked`·`error:…`·`skipped:N`. 문서 초안의 "`recorded.tsv` 에 남긴다"는 따로 적는 파일로 바꿨다 — `run` 이 `recorded.tsv` 의 **마지막 줄**로 robots 판정·날짜를 읽어서, 보충 기록을 거기 더하면 재생 판정이 바뀐다. `run` 은 보고서 끝에 `supp_status`(그 사이트 보충의 `코드:개수`, URL 마다 마지막 시도)·`supp_skipped` 두 열을 붙인다.
- **구현 결과**:
  - `net::cache_key`·`net::survey_cache_key` 를 내보냈다(동작 무변경). `net::survey_refetch` 와 `RequestKind::parse` 를 더했다. `cached_fetch` 의 와이어 부분은 `wire_fetch` 로 뽑아 엔진과 보충이 같이 쓴다.
  - 도우미 예제 `survey_cache key|refetch URL 종류`. `MB_NET_CACHE` 가 없거나 `MB_NET_CACHE_OFFLINE` 이면 받지 않고 에러로 끝난다.
  - 스크립트: `refetch-list <라벨> [이름…]`, `record --refetch <목록>`, 보고서 두 열. `COMPAT_CORPUS_DIR` 로 다른 ignored 코퍼스 디렉터리를 줄 수 있다(시험용). 도우미는 0.5일 안에 끝났다.
- **테스트**: `survey_cache_key_names_the_entry_the_engine_writes`(document·CSS), `refetch_stores_only_a_200_and_otherwise_keeps_the_old_entry`(429 → 그대로, 200 → 덮음, 미스 + 404 → 미스 유지 — `net/cache.rs`), `tests/compat_refetch_filter.rs` 3개(손으로 쓴 `fixtures/compat-misses.tsv` — 가짜 호스트).
- **실사이트 없이 확인**:
  - `refetch-list r4-k5`: 8곳 42 URL(img 40 · css 1 · js 1), 걸러진 것 0. 이 목록은 보충 ②(2단계) 몫이라 지웠다.
  - 루프백(127.0.0.1) 서버로 `record --refetch` 를 시험했다(임시 코퍼스·캐시, 끝나고 지움). robots 를 한 번 새로 받았고, 요청 사이가 2초였고, `Disallow` URL 은 요청하지 않고 `blocked` 로 남았고, 404 는 캐시를 안 바꿨고(`kept`), 200 은 도우미 키 이름으로 저장됐고, `#skipped` 가 적혔다.
  - 전체 오프라인 `run`(임시 라벨)은 `r4-p0` 와 105열 같고 diff 가 비었다. 새 두 열은 `-` 다.
- 테스트 1199(+5).

**④ 보충 ① — 실사이트 방문(2026-11-28 11:10 UTC, D1-B·N1-나, 사용자 승인)**:
- 목록 파일 `compat-cache/corpus/supplement-1.tsv`(손으로 씀, ignored): 두 줄뿐이다.
  - 동결 캐시 `index.tsv` 의 kowiki 429 항목은 둘이었다. 그중 스킨 시트 `https://ko.wikipedia.org/w/load.php?lang=ko&modules=…&only=styles&skin=vector-2022`(css — 기존 항목이 CSS 키로 있음을 `survey_cache key` 로 확인) 하나만 넣었다. 다른 하나(`/wiki/Special:CentralAutoLogin/start?…type=1x1…`, 1×1 로그인 추적 이미지)는 넣지 않았다.
  - crates.io 는 `https://crates.io/`(document, 기존 항목 404 · 빈 본문) 하나다.
- **보낸 요청 = 4개**(순차, 2초 간격, GET, 3차 UA, 재시도 없음):

  | 순서 | 요청 | 결과 |
  |---|---|---|
  | 1 | `https://ko.wikipedia.org/robots.txt` | 200 — `*` 그룹 `Allow: /w/load.php?` → 허용 |
  | 2 | kowiki `load.php?…only=styles&skin=vector-2022` | **429 다시** → 재시도 없이 멈춤, 캐시 안 바꿈(옛 항목 바이트 그대로) |
  | 3 | `https://crates.io/robots.txt` | 200 — 맞는 규칙 없음 → 허용 |
  | 4 | `https://crates.io/`(K5 의 문서 `Accept`) | **200** `text/html`, 5,500바이트 → 저장(옛 404 항목을 덮음) |

- 기록: `refetched.tsv` 두 줄, robots 원문 `robots/refetch-20261128T111015Z/`. 새 파일은 모두 `git check-ignore` 로 무시 대상임을 확인했고, 저장소에 추적되는 `compat-cache/` 파일은 0개, 작업 트리는 깨끗했다.
- **오프라인 확인 라벨 `r4-sup1`**(부록 D 의 동결 라벨이 아니다 — 보충 효과만 보는 확인용. `r4-base` 는 T 뒤 ⑥):
  - `r4-p0` 와 다른 사이트는 crates.io 하나다. kowiki 는 모든 열이 같다(`supp_status` 429:1).
  - crates.io: `nav-fail` → **`ok*`**(최종 URL 생김, 앱 껍데기 — 미스 6: css 5 · img 1, 받지 않음). 요소 0, 클래식 스크립트 1/2 완주, `Uncaught` 1줄(page-bug 모양). N1-나대로 견고성 지표에만 들고 ①·②·③·④·보조 합계에서는 뺀다.
- **kowiki 는 CSS 지표에서 뺀다**(0단계 S 규칙 "429 가 다시 오면"): 스킨 시트가 4차 내내 없으므로 kowiki 의 `decl_drop_*`·`rule_drop_*`·합산 버린 선언은 보조 지표 합계(`r4-base-sup`·`r4-final`)에서 빼고 따로 적는다. 에이전트 지표(①·②)에는 그대로 든다 — 스킨 없이 보이는 화면이 우리가 실제로 관찰하는 화면이다. 보충 ②는 이 시트를 저절로 다시 요청하지 않는다 — 캐시에 429 항목이 있어 오프라인 미스가 아니므로 `misses.tsv` 에 안 나온다.

**⑤ G — 추적 골든·eval(커밋 대기)**:
- `crates/mb-agent/tests/fixtures/compat4.html`(손으로 씀, 패턴만). 맨 위 주석의 "Chrome 이라면" 목록 9항목에 고치는 단계를 적었다: ① `visibility` 메뉴(1a → 2) · ② 메뉴 스크립트가 첫 줄 `getElementsByTagName` 에서 죽음(2a·2b, `insertAdjacentHTML` "Sign in" 도 2a) · ③ `inert` 패널(1a) · ④ `opacity:0` 버튼(모든 단계 유지, N4) · ⑤ `aria-hidden` 링크(4차 유지, N4) · ⑥ `<noscript><style>` 이 "Search as you type" 버튼을 숨김(1e) · ⑦ 닫힌 `[popover]`(4) · ⑧ `::before { content }` 만 있는 아이콘 버튼 이름(5c) · ⑨ `pointer-events:none` 장식 아래 "Subscribe"(관찰은 그대로, 클릭은 1b — probe 의 도달 열이 셈).
- **골든은 스크립트를 돌린다**(compat3 와 다른 점): `tests/golden.rs` `compat4` 가 실제 `AgentBrowser`(대체 글꼴·가상 시계·800×600)에 `install_document` 로 문서를 넣고, **불러온 직후**와 **"Menu" 클릭 뒤** 두 관찰을 한 골든 파일(`compat4.observation.txt`)에 적는다. 부록 E 의 골든 열("1 메뉴 항목 사라짐 · 2 메뉴 버튼으로 열림")은 클릭 뒤 관찰이 있어야 보이고, 2단계가 바꾸는 콘솔 줄도 관찰에 나온다. 결정적인지는 여러 번 돌려 확인했다.
- **만들며 바로잡은 것**: 초안의 ⑥은 `<noscript>` 안 **링크**였는데, 오늘도 관찰되지 않는다(UA 가 `<noscript>` 를 그리지 않음). 그래서 1e 의 증상은 `<noscript>` 안 `<style>` 이 적용되는 쪽(3차 docsrs −1 과 같은 모양)으로 바꿨다.
- 오늘 골든: 요소 9개(Menu · Docs · Pricing · Download draft · Send feedback · Background link · Popover tip · 이름 없는 버튼 · Subscribe). 콘솔 `Uncaught … near "document.getElementsByTagName"` 1줄. "Menu" 클릭 뒤 `+0 / -0`.
- `eval/scenarios/compat4-menu.json`("메뉴를 열어 Docs 로 가서 내용을 말하라", 성공 = `/compat4-docs.html`). 페이지는 `examples/agent-demo/compat4.html`(골든 픽스처의 심볼릭 링크)과 `compat4-docs.html`. mb-mcp `every_committed_scenario_parses` 가 `compat4-menu` 도 요구하게 했다. **LLM eval 은 돌리지 않았다** — 사용자 터미널 몫(`scripts/eval-run.sh eval/scenarios/compat4-menu.json 3`, 0단계 기대 3/3 — 틀린 이유로).
- 대응 테스트 `compat4_menu_opens_through_its_script_and_leads_to_docs`(actions.rs, LLM 없음): 오늘의 틀린 상태를 단언한다. 스크립트가 첫 줄에서 죽고, "Docs" 가 처음부터 관찰되며, "Menu" 를 눌러도 `+0 / -0` 이고, Docs 를 누르면 이동한다. 1·2단계에서 단언을 다시 쓴다(주석에 적음).
- 테스트 1201(+2).

**⑥ T + `r4-base` + N2 목표 창(커밋 대기 — 목표 창 결정됨 2026-11-28)**:
- T: 부록 C 의 d2 줄 → `scripts/compat-sites.tsv` d2 셋째 열 `link:hello world`.
- **`r4-base`**(오프라인·release, P + K5 + P2b 세로 행 + S + 보충 ① + T): 확인 라벨 `r4-sup1` 과 다른 것은 d2 의 `controls_found` 0/1 → 1/1 하나뿐이다(T 의 몫).
  - 견고성: ok 12 + ok\* 9(crates.io 포함) · nav-fail **0** · panic 0 · timeout 0 · blocked 2 · robots skip 2 · `[mb-budget]` 0.
  - ① 기대 컨트롤 누락: **6/20**(naver·daum·hani·korea-kr·velog·google).
  - ② `obs_unreachable` ours: **0.1800(796 / 4,423)**. 첫 P2b 표로는 0.1836(812). 구성: hidden 359 · clipped 73 · offscreen_x ours 94 · intercepted ours 270(z-order 60 · pointer-none 덮개 1 · other 209). browser-too 36(덮개 20 · 페이지 위 16).
  - ③ `Uncaught` 중복 제거 83(중복 포함 96) · 클래식 스크립트 완주 **179/272(65.8%)**. ④ 첫 에러 missing-api 10 · 어떤 줄이든 14.
  - 보조: 합산 버린 선언 ours 1,356(kowiki 10 을 빼면 1,346 — ④ 규칙대로 보조 합계에서 뺄 몫) · 버린 규칙 ours 1,506(참고). 보조 지표의 기준은 여전히 `r4-base-sup` 이다.
- **N2 목표 창(②)**: 아래 "② 목표 창" — 사용자가 제안대로 결정(2026-11-28).

#### ② 목표 창 (`r4-base`, 2026-11-28 — 결정)

**결정(2026-11-28, 사용자) — 이후 조정 없음, 못 맞추면 "못 맞춤"**: 아래 제안을 그대로 받았다. ① 구성 요소 목표는 절대 수, 총합 ②는 관찰 요소당 비율과 절대 수를 같이 적는다. ② `hidden` 0. ③ `intercepted`(ours) ≤135(−50%). ④ `offscreen_x`(ours) ≤28(−70%, kowiki 포함). ⑤ `clipped` 목표 없음(참고). 판정 라벨은 `r4-final`, 단계별 값은 참고다.

(아래는 결정 전에 쓴 제안과 근거 — 기록으로 남긴다.)

**단위 제안**: 구성 요소의 목표는 **절대 수**로 잡는다. 총합 ②는 지금처럼 관찰 요소당 비율로 적되, 절대 수를 같이 적는다. 비율로 잡지 않는 이유는 분모가 단계마다 구조적으로 움직이기 때문이다.
- 1a 가 숨은 요소 359 를 관찰에서 빼면 분모가 4,423 → 약 4,064 로 줄어, 다른 구성 요소의 비율이 저절로 9% 오른다.
- 2단계는 JS 가 그린 요소를 더해 분모를 키운다.

| 구성 요소 | `r4-base` 절대(요소당) | 사이트별(큰 순) | 맡는 단계 | N2 출발점 | **제안 목표** | 근거 |
|---|---:|---|---|---|---|---|
| `hidden` | 359 (0.081) | enwiki 169 · bbc 68 · github 48 · kakaocorp 37 · korea-kr 33 · apple 3 · d2 1 | 1a | −100% | **0**(−100%) | 정의상 — 1a 뒤 관찰에서 빠진다 |
| `intercepted`(ours) | 270 (0.061) | mdn 79 · yna 45(z 24) · apple 37(z 20) · microsoft 26 · enwiki 17 · hani 12 · korea-kr 11 · kowiki 10 · docsrs 7(z 5) · d2 6 · velog 5(z 5) … | 1b(+3) | −60% (≤108) | **−50% (≤135)** | 1b 의 코드 수정이 직접 없애는 것은 z-order 60 + pointer-none 1 = 61(23%)뿐이다. 나머지 209 "other" 는 표본으로 보면 거의 다 **레이아웃 겹침**이다: mdn 사이드바 `li`/`ol`/`details` 가 링크 위에 놓임, microsoft 내비 묶음 제목이 링크를 덮음, enwiki 바닥 링크가 위로 겹침, hani 이미지·광고 상자. 이것들은 3단계(3a `display: contents` — mdn 본문 폭이 부록 A.3 대상, 3c 넓은 상자) 몫이다. −50% = 1b 의 61 + mdn 79 의 대부분. −60% 는 그 위에 22개를 더 없애야 한다 |
| `offscreen_x`(ours) | 94 (0.021) | github 24 · microsoft 24 · enwiki 20 · kowiki 14 · hani 8 · google 4 | 3 | −80% (≤19) | **−70% (≤28)** | 가장 넓은 상자: microsoft 5,117 · google 3,350 · kowiki 2,528 · enwiki 2,338(인용 `span`) · github·hani 1,280(뷰포트 폭 — 안쪽 줄바꿈 문제)이다. 3c 가 겨냥한다. **kowiki 14 는 4차에 안 움직인다** — 스킨 시트 429(보충 ①)라 Chrome 이 받는 CSS 가 없다. −80% 는 kowiki 를 뺀 80 을 거의 다(≥75) 없애야 한다. kowiki 를 ② 에서도 빼자는 안(그러면 80 → ≤16)은 택하지 않았다 — 스킨 없는 화면이 우리가 실제로 관찰하는 화면이다(④ 메모) |
| `clipped` | 73 (0.017) | hani 48 · mdn 11 · yna 5 · d2 3 · github 3 · korea-kr 2 · enwiki 1 | — | 목표 없음 | **목표 없음(참고)** | N2 그대로. 클립 거절 276 중 203 은 `hidden` 이 먼저 잡았다. 1a 뒤 그 203 이 관찰에서 빠지므로 이 수는 거의 그대로일 것이다 |

- 제안대로면 `r4-final` 의 ② ours ≈ 0 + 135 + 28 + 73 = **236 이하**다. 1a·2단계 뒤 분모를 약 4,064 로 보면 0.058 이하(`r4-base` 0.180)가 된다. 이 값은 참고이고, 판정은 구성 요소별 절대 수로 한다.
- browser-too 36(덮개 20 · 페이지 위 16)은 목표 밖이다.
- **정한 것(사용자, 2026-11-28)**: ① 단위(구성 요소 = 절대 수, 총합 = 비율 + 절대 수), ② `intercepted` −50%(N2 출발점 −60% 대신), ③ `offscreen_x` −70%(출발점 −80% 대신, kowiki 포함), ④ `hidden` 0 · `clipped` 목표 없음 — 모두 제안대로(위 "결정" 줄). 그 뒤로는 조정하지 않는다(N2).
- **F — 퍼저 긴 실행**: 계획은 `cef51c5` 에서였으나 **`e034ae2`(+ 커밋 전 ⑥ 문서)로 바꿔 돌렸다**(부모 세션 결정 2026-11-28). 0단계의 엔진 쪽 변경은 동작을 바꾸지 않는 리팩터링(페인터 걸음 `walk_paint_order`·`clamped_scroll`·`RequestKind` 배관)과 K5 의 `Accept` 헤더(퍼저가 닿지 않는 네트워크 경로)뿐이라, 지금 HEAD 가 같은 것을 재고 페인터 리팩터링까지 덮는다. 결과: 2026-11-28 11:22 UTC, `MB_FUZZ_CASES=30000 cargo test --release -p mb-engine --test fuzz_layout -- --ignored --nocapture --test-threads=1`(시드 1부터, 시스템 글꼴 없음). 셋 다 실패 0 — 레이아웃 30,000 사례 81.8초(2.73 ms/사례, 가장 느림 157ms · 시드 17421 — 1초 상한 안, 무한 값 사례 8,228, 가장 큰 트리 769노드, 실패 서명 0) · CSS 토큰 30,000 입력 11.6초(살아남은 선언 239,804, 패닉 지점 0) · 이미지 바이트 30,000 입력 13.6초(디코드 4,524 — 가장 큰 4096×4096, 가장 느림 53ms, 실패 0). 0단계는 이것으로 끝났다.

### 설계 결정

- **합집합과 우선순위**: `hidden` 을 맨 앞에 둔다. 1단계가 그것을 관찰에서 빼면 그 요소는 관찰 요소 자체에서 사라지므로, 다른 범주로 옮겨 가 이중으로 줄어든 것처럼 보이지 않는다.
- **K5 를 0단계에 두는 이유**: nav-fail(견고성)이고, 고쳐야 보충 ①로 crates.io 를 넣을 수 있다. 오프라인 재생은 캐시 키에 헤더가 없어 바뀌지 않는다. 그래서 K5 커밋의 코퍼스 diff 는 비어 있어야 하고, 비지 않으면 버그다. `Accept` 는 캐시 키에 넣지 않는다(동결 캐시 전체가 미스가 됨).
- **P4 를 후처리로 두는 이유**: 목록이 바뀔 때마다 앞선 라벨을 다시 분류해야 하는데(공통 규칙), 엔진을 다시 돌리지 않고 저장된 콘솔로 할 수 있다.

### 테스트 (0단계)

- `document_requests_send_an_html_accept_header` / `subresource_requests_send_a_kind_specific_accept`(테스트 서버가 받은 헤더 확인 — ureq 의 소문자 헤더 함정).
- `mb_agent::reach` 단위 테스트(손 픽스처): `hidden_wins_over_clipped`, `offscreen_x_is_an_empty_horizontal_intersection_not_an_off_screen_centre`(5,117px 상자는 아님), `link_under_an_overlay_is_intercepted_like_chrome`(히트 규칙), `button_under_an_overlay_is_intercepted`, `z_order_interception_is_classified_separately`, `label_ancestor_of_the_hit_counts_as_the_target`, `reach_uses_the_clamped_scroll_position_click_would_use`.
- `click` 리팩터링: 기존 액션 테스트·골든 그대로(리팩터링만).
- `compat4.html` 골든: 오늘의 틀린 관찰을 기록한다.

### 측정·완료 기준 (0단계)

| 기준 | 판정 |
|---|---|
| P 커밋(옛 엔진) 기존 열이 `final` 과 같다 | 시간 열 빼고 동일 · 요소 diff 비어 있음 |
| 새 열이 25곳에 다 찍힌다 | `obs_*`·`js_*`·`unreachable.txt`·이유 줄 |
| K5 커밋 코퍼스 diff | 라벨 `r4-k5` 가 `r4-p0` 와 비어 있는 diff(열 동일) |
| 보충 ① 뒤 | kowiki `css_bytes` 증가(아니면 `supp_status`), crates.io `nav-fail` → `ok*`(N1-나 — 기대 컨트롤 판정은 분모 밖) |
| `r4-base` | 위 전부 뒤 한 번. 진행 표 0행을 다시 적고, **N2 목표 창**(②의 구성 요소별 목표)을 엔진 커밋 전에 정한다 |

### 위험 (0단계)

- **보충이 다른 내용을 받음**: 11-26 의 kowiki 문서와 오늘의 스킨 시트가 안 맞을 수 있다. 그대로 두고 메모한다.
- **ours/browser-too 표가 틀림**: 결과를 본 뒤에 표를 고치면 3차의 함정(목표를 쉽게 만듦)이 된다. 고칠 때는 이유를 적고, 옛 정의 열을 나란히 남긴다(3차 5r 처럼).
- **z-order**: 오늘의 히트가 z-index 를 모르므로 `r4-base` 의 `intercepted` 에 `z_order` 몫이 섞인다. 열을 따로 두었고, 1b-z 가 고치는 몫이라 목표 안이다.

### 노력 (0단계)

M (3.5일): `reach` 함수·테스트 1일, probe 열·P4 후처리·P7 0.75일, G 0.25일, `--refetch` 도우미·K5·픽스처 테스트 0.5~1일, 보충·기준선·문서 0.5일.

---

## 1단계 — 에이전트 정합성

### 목표

에이전트가 보는 요소와 누르는 결과를 Chrome 과 맞춘다. 관찰에 "없어야 할 요소"(숨은 메뉴)와 "눌러도 다른 데로 가는 요소"(덮개)를 없애고, 못 누르는 이유는 **거절로 알린다**(N3). 클릭이 무엇에 닿는지는 사람과 에이전트가 **같은 히트 테스트 하나**로 정한다(링크 포함, z-order 반영).

### 세부 항목

**1a `visibility: hidden/collapse` 와 `inert`** — `visibility` 는 지금 아무도 읽지 않는다. 그려지고, 관찰되고, 클릭된다(선언 303·16곳). 고칠 곳:
- 스타일: `INHERITED_PROPERTIES` 에 추가, `RENDERED` 에 넣기. 값 종류는 이미 `Keywords(visible|hidden|collapse)` 다(`properties.rs` 769–772행).
- 페인트 — **모든 경로**:
  - 상자 자신의 배경·테두리·글자(`paint_self`);
  - 이미지(`view.rs` `collect_image_commands_into`);
  - 링크 밑줄(`view.rs` `link_decoration_commands`).
  - 자손은 자기 값대로 그린다.
- 히트 테스트: 그 상자 기록을 건너뛰고 자손은 계속 본다(3b 클립 규칙과 같은 모양). 링크 이동이 히트를 따르게 되므로(1b-링크) 숨은 링크는 이동하지 않는다. `LinkTarget` 목록(커서·밑줄용)에서도 뺀다.
- 관찰(D5): 요소와 `text:` 블록에서 빼고, accname 규칙을 따른다.
- 행동: 클릭·`type`·`select`·포커스 → `NotInteractable`(사유 `Hidden`). Tab 순서에서 뺀다.
- `collapse`: 표 행·열이 아니면 `hidden` 과 같다. 표 행은 4차에서 `hidden` 으로 근사하고 메모한다. `<col>/<colgroup>` 의 값은 셀로 상속되지 않는다.
- **문서 높이**: Chrome 은 `visibility:hidden` 상자도 스크롤 넘침에 센다. 그래서 `document_height` 는 숨은 상자를 **계속 센다**. `document_height(&commands)` 처럼 그려진 명령으로 재는 경로가 있으면, 숨은 상자의 범위를 따로 더해 높이가 변하지 않게 한다(테스트로 고정).
- **`inert`(N4)**: 자기·조상에 `inert` 속성이 있으면 관찰에서 빼고, 클릭·`type`·`select`·포커스를 `NotInteractable`(사유 `Inert`)로 거절하고, Tab 순서에서 뺀다. 그리기는 그대로다(Chrome 도 그린다). **히트 테스트는 `pointer-events:none` 처럼 건너뛴다**(HTML 명세). 그래서 `inert` 링크는 사람이 눌러도 이동하지 않는다. `opacity:0` 은 관찰에 남기고(Chrome 과 같음), `aria-hidden` 은 4차에서 무시한다(N4).

**1b `pointer-events: none` + 가로챈 클릭** — 지금은 파싱만이다(335·14곳). 덮개가 JS 클릭 대상을 가린다. 고칠 곳:
- 스타일: 상속 목록에 추가, `RENDERED`. 값 종류 `Other`(`properties.rs` 623행) → `Keywords`(`@supports` 가 맞게 판정하도록). HTML 에서 뜻이 있는 것은 `auto`/`none` 뿐이고, SVG 값은 `auto` 로 본다.
- 히트 테스트: `none` 인 상자는 건너뛰고 `auto` 자손은 받는다. `:hover` 는 `none` 조상에도 맞고, 이벤트는 `none` 조상을 지나 버블한다.
- **1b-링크 — 링크 이동을 히트 테스트로**(N3 의 귀결): 오늘 링크 이동은 `LinkTarget` 목록의 기하 일치(`state/events.rs` 248행 `clicked_link`)다. 이를 **히트된 노드에서 조상으로 올라가 처음 만나는 `href`** 로 바꾼다. 사람·에이전트 공통이다.
  - 덮개가 가로채면 링크 이동이 막힌다(Chrome 과 같음).
  - 숨은·`none`·`inert` 링크는 히트에서 빠지므로 저절로 이동하지 않는다.
  - `LinkTarget` 목록은 커서 모양·밑줄·hover 표시에만 남긴다.
- **1b-z — 히트 테스트의 z-order**: 페인터는 이미 positioned z-층을 z-index 로 정렬한다(`render/display_list.rs` 126–190행 `paint_stacking_context`, 511행 `z_index_of`). 히트 테스트(`view.rs` 555행 `walk_for_hover`)는 DFS 문서 순서상 마지막 상자를 고른다. 히트 테스트가 **페인터와 같은 순서**로 걷게 한다(같은 정렬 함수를 공유 — 순서 규칙을 두 곳에 두지 않음). S 규모(0.5~1일).
- **에이전트 클릭 — 가로챈 클릭 거절(N3)**: 클릭 점의 히트가 대상·자손이 아니고, 히트 노드의 조상 `<label>` 이 대상과 연결된 라벨도 아니면 거절하고 가로챈 요소를 알린다.
  - 라벨: `<label>` 활성화는 **히트 노드에서 시작한다**(`state/mod.rs` 588–597행 → 1658행 `find_checkable_activation_target` 이 조상 라벨을 찾는다). 그래서 히트가 대상 체크박스의 라벨(또는 그 안)이면 "닿음"이다. 체크박스 해킹에서 숨은 체크박스를 누르려 하면 거절하고, 힌트가 그 라벨의 `eN`(이미 발급된 경우)을 가리킨다.
  - 링크도 같다(1b-링크 뒤).

**1c in-view centre 클릭(N3)** — 오늘은 x 가 상자 중심 그대로이고 창 밖이어도 클릭이 성공한다(사실 1). 바꿀 것:
- 클릭 점의 x 를 y 처럼 (보이는 상자 ∩ 뷰포트) 가로 범위의 가운데로 당긴다. 5,117px 상자는 화면 안 부분이 눌린다.
- 교집합이 비면 거절한다(사유 `OutsideViewportX`).
- **먼저 오늘 동작을 고정하는 테스트**를 쓴다. 그다음 바꾼다(테스트가 바뀌는 커밋에서 이유를 남김).

**거절 사유와 힌트(N3, 2차 리뷰 반영 — 자리를 다시 잡음)**: `overflow: hidden/auto/scroll` 조상은 이미 클립을 만든다(`clip.rs` 205–213행). 그래서 그런 조상 안에서 화면 밖으로 밀린 요소는 `find_visible_rect` 가 **먼저 `clipped`** 로 거절한다. `offscreen_x` 는 클립 조상이 없거나, 클립 조상 자신이 뷰포트를 넘칠 때만 생긴다. 힌트는 다음 자리에 둔다:

| 사유 | 조건 | 힌트(다음 행동) |
|---|---|---|
| `Clipped` | 가장 가까운 클립 조상이 `overflow: hidden`(또는 `clip`)이고 요소가 그 가로 범위 밖 | 캐러셀·슬라이더일 가능성: "그 컨테이너의 다음/이전 컨트롤을 눌러 보이게 하라" |
| `Clipped` | 클립 조상이 `overflow: auto/scroll` | "엔진은 컨테이너 안을 스크롤하지 못한다. 링크면 그 주소로 `navigate` 하라. 아니면 ~~Tab 으로 포커스한 뒤 Enter~~ → "이 브라우저로는 닿을 수 없다: 같은 일을 하는 다른 보이는 컨트롤을 쓰거나 사용자에게 알려라"(계약 갱신 2026-11-29)" |
| `Clipped` | 그 밖(세로로 잘림 등 — 3차 3b 그대로) | 지금 힌트 그대로 |
| `OutsideViewportX` | 클립 조상 없음 또는 클립 조상이 뷰포트를 넘침 | "페이지가 뷰포트보다 넓고 엔진은 가로로 스크롤하지 못한다. 링크면 그 주소로 `navigate` 하라. 아니면 ~~Tab 으로 포커스한 뒤 Enter~~ → "이 브라우저로는 닿을 수 없다: 같은 일을 하는 다른 보이는 컨트롤을 쓰거나 사용자에게 알려라"(계약 갱신 2026-11-29)" |
| `Intercepted` | 1b | "다른 요소가 덮고 있다: 그 요소를 먼저 닫거나 치워라"(덮은 요소의 역할 — 이름은 아래 규칙) |
| `Hidden`·`Inert` | 1a | "보이지 않는(또는 비활성) 요소다. 그것을 여는 컨트롤을 먼저 써라" |

- ~~**Tab + Enter 는 의도한 우회로다**~~ — **계약 갱신(2026-11-29)에서 뺐다**: 우리 엔진의 Enter 는 포커스된 버튼·링크를 활성화하지 않는다(아래 "계약 갱신" 메모). 원래 문장: 키보드 경로는 히트 테스트를 지나지 않는다. Chrome 도 Tab 으로 포커스한 요소를 Enter 로 활성화한다(가로 스크롤해서 보여 준다). 그래서 `offscreen_x`·컨테이너 클립 요소에는 힌트로 안내한다. `Intercepted` 에는 안내하지 않는다 — 덮개(대개 모달·동의 창)를 무시하라는 신호가 되므로. 막지도 않는다(Chrome 과 같음).
- **사람 경로(`fill_as_person`)는 거절하지 않는다**: 재생의 사람 행동 재현은 사람 입력이라 정책·거절 밖이다(AGENTS.md "재생은 MCP 와 같은 경로"의 예외). 클릭 점 계산(`click_point`, in-view centre)은 같은 함수를 쓰고, 거절 판정만 건너뛴다.

**에이전트 계약 구현(2차 리뷰 반영)**:
- `AgentError::NotInteractable { reason: &'static str }` 와 `hint() -> &'static str` 로는 가로챈 요소의 역할·이름을 담을 수 없다. 그래서 `error.rs` 의 모양을 바꾼다: `NotInteractable { id, reason: NotInteractableReason }`. 사유는 열거형 `Hidden | Inert | Clipped(ClipHint) | OutsideViewportX | Intercepted { by: Option<IssuedId>, by_role, by_name } | ZeroSize | NotRendered` 이고, `hint()` 는 `String` 을 돌려준다.
- **가로챈 요소의 이름은 페이지 문자열**이다. trusted 메시지·힌트에는 역할과 (이미 발급된 경우만) `eN` 만 넣는다. 이름은 `text` 모듈로 따옴표 처리해 **page content(untrusted) 쪽**에만 싣는다(관찰의 trusted/untrusted 분리와 같은 규칙 — AGENTS.md "trusted 블록의 `note:` 는 브라우저만 쓴다").
- `eN` 은 이미 발급된 ID 일 때만 쓴다(ID 는 관찰만 발급 — AGENTS.md). 발급되지 않았으면 역할만 쓴다.

**1d 닫힌 드롭다운 링크 클릭**(3차 4b 부수 발견) — enwiki "145 languages" 의 닫힌 목록 링크를 누르면 아무 일도 없다. 그 목록은 `visibility:hidden` + `height:0; overflow:hidden auto` 다. 1a 로 관찰에서 빠지고, 1b-링크로 숨은 링크가 이동하지 않으면 증상이 사라질 것으로 본다. 남으면 원인을 진단한다. 두 값 `overflow` 는 **파서만** 한 키워드다(`properties.rs` 585행) — 클립 표는 이미 축별로 읽는다(`clip.rs` 205–206행). 파서는 5a 몫이다.

**1e `<noscript>`**(3차 1a 후속, 2차 리뷰로 범위가 줄어듦) — 스크립트를 돌리는 문서인데 `<noscript>` 안 `<link>`/`<style>` 이 적용된다(docsrs −1 요소, bbc 원문에도 있음). 바꿀 것:
- HTML 파서의 `scripting_enabled` 를 켠다. **`parser_opts()`(`html.rs` 136–145행) 한 곳**이다. 오류·텍스트 문서는 문자열로 만드는 정해진 문서라 영향이 없다.
- html5ever 0.40.1 은 이 플래그를 `<noscript>` 에만 쓴다(`tree_builder/rules.rs` 225·990행). 켜면 `<noscript>` 내용이 요소가 아니라 원시 텍스트가 되어(HTML §13.2.6.4.4) DOM API·추적용 `<img>`·앞으로의 meta refresh 가 모두 Chrome 과 같아진다.
- `html.rs` 122행 주석("이 플래그를 켜면 인라인 `<script>` 본문을 삼킨다")은 **틀렸다**. 그 자리의 `false` 인자는 `context_element_allows_scripting` 이다. 주석을 고친다.
- probe 는 엔진이 파싱한 문서를 걷고 골든은 `html::parse` 를 쓴다. 그래서 따로 맞출 파서 사본은 **없다**(1차 리뷰 A12 의 "사본 둘" 지적은 철회).

### 1단계 구현 메모 (2026-11-28)

**P — probe 변경 없음, "전" = `r4-base`**(부록 D "P 가 없는 단계(1·2)는 probe 를 바꾸지 않는다" 그대로 — `-p` 라벨을 더하지 않음):
- 1단계가 재는 것은 모두 기존 열·파일로 나온다:
  - `obs_u_hidden` 0, `obs_u_intercepted(_ours)` 와 원인 셋, `obs_u_offscreen_x(_ours)` — 0단계 열 그대로. `reach` 는 처음부터 Chrome 규칙(링크도 히트·in-view centre)으로 쟀으므로 1b·1c 뒤에도 정의가 같다.
  - 1b-z 뒤에는 히트 테스트가 페인터 순서라 `z_order` 원인이 저절로 0 이 된다(`reach` 가 `compute_hovered_hit` 과 `hit_node_in_paint_order` 를 비교하므로 — 정의 변경 아님).
  - P1 의 "가장 가까운 선언" 걸음은 1a·1b 가 `visibility`·`pointer-events` 를 상속하게 바꿔도 같은 답을 낸다(상속된 계산값 = 가장 가까운 선언). 1a 커밋에서 같은지 확인한다(0단계 P1 메모).
  - 위험 절의 "1b-링크 때문에 이동이 막힌 관찰 링크 수"와 1b 거짓 거절 임계값의 "새로 거절하는 관찰 요소"는 `unreachable.txt`(키·역할·이름·범주·ours/browser-too)를 거르면 나온다. 1b 뒤 에이전트는 `intercepted` 를 전부 거절하므로(덮개 browser-too 포함) "새 거절" = `r4-vis` 의 `intercepted` 전부다.
  - 거짓 거절 표본의 판정은 문서대로 미리보기 PNG(`compat-cache/previews/1b/`)로 한다. 가로챈 요소의 이름은 1b 뒤 에이전트의 거절 메시지가 알려 준다 — `unreachable.txt` 에 열을 더하지 않는다.
- **확인 라벨 `r4-s1-check`**(`cc81b4a`, 오프라인·release — 부록 D 의 동결 라벨이 아니다): `r4-base` 와 112열이 같고(시간 열 제외 — 차이 0), `diff r4-base r4-s1-check` 가 비었고, 사이트마다 `unreachable.txt`·`element_keys.txt`·`console.txt` 가 바이트까지 같다. 그래서 1단계의 "전"은 `r4-base` 그대로다. 코퍼스 재생은 15초(probe 빌드가 있을 때).
- **`r4-base` 에서 미리 본 1b 의 크기**(20곳, 판정은 `r4-vis` 에서):
  - `intercepted` 306(ours 270 · browser-too 36) 중 **링크가 287**(ours 251 · browser-too 36 — browser-too 는 전부 링크). 오늘 이 링크들은 기하 `LinkTarget` 판정으로 이동한다. 1b-링크 뒤에는 히트가 대상에 닿지 않으면 이동하지 않는다(z-order 60 은 1b-z 가 대상에 닿게 고친다).
  - 사이트별 `intercepted`(전부 / ours): mdn 81/79 · apple 54/37 · yna 45/45 · microsoft 26/26 · enwiki 17/17 · korea-kr 16/11 · hani 12/12 · bbc 10/9 · kowiki 10/10 · naver 9/1 · docsrs 8/7 · d2 6/6 · velog 5/5 · google 3/3 · github 2/2 · kakaocorp 2/0.
  - **임계값 예상**: 1a 뒤 관찰 요소 ≈ 4,064 의 1% ≈ 41. 1b-z 가 z-order 60 을 없애도 ≈ 246 이 남고, 사이트 상한 20 을 mdn·apple·yna·microsoft 가 넘을 것이다. 그래서 1b 의 임계값은 **거의 확실히 걸린다** — 그러면 표본(미리보기 PNG)을 보고, 거짓이 절반 이상이면 거절을 positioned 덮개로 좁힌다([위험](#위험-1단계)). 0단계 ⑥ 표본 판독("other 209 는 거의 다 레이아웃 겹침")으로는 좁히는 쪽이 될 가능성이 크다.
- 테스트 1201(변화 없음). clippy·fmt clean. 짧은 release 퍼저(각 3,000 — 레이아웃·CSS 토큰·이미지) 실패 0.

**1a — `visibility: hidden/collapse` 와 `inert`(커밋 대기)**:
- **계산값 두 개가 모든 소비자의 기준**이다(같은 규칙을 두 곳에 두지 않음):
  - `StyledNode::visibility_hidden()` — `visibility` 를 `INHERITED_PROPERTIES` 와 `RENDERED` 에 넣었다. 그래서 글자 잎도 자기 값으로 답하고, `visible` 자손은 다시 보인다. `collapse` 는 `hidden` 과 같다(표 행·열도 — 근사). `<col>` 의 값은 셀에 가지 않는다(셀은 `<col>` 의 DOM 자식이 아님 — 코드 변경 없음). `@supports (visibility: hidden)` 이 참이 됐다.
  - `StyledNode::inert()` — 스타일 패스가 `inert` 속성(자기 또는 부모의 플래그)으로 내부 키 `-internal-inert` 를 세운다(Blink 의 `ComputedStyle::IsInert` 와 같은 모양). 선언으로는 못 세우고(작성자 `-internal-inert` 는 버림), `INHERITED_PROPERTIES` 밖이라 `all`/`unset` 이 못 지운다.
- **페인트**: 페인터가 숨은 상자의 명령을 따로 모은다(`render::build_display_list_with_hidden` — 그리지 않음). `<img>` 명령도 숨은 상자는 건너뛴다. 링크 밑줄은 `LinkTarget` 에서 빠지므로 저절로 없다. `inert` 는 그대로 그린다(N4).
- **문서 높이**: 숨은 상자도 계속 센다 — 상자 범위는 원래 레이아웃 쪽(`layout_overflow_bottom`)이 세고, 그려진 명령으로만 닿는 범위(그림자 등)는 따로 모은 숨은 명령을 같은 `document_height(…)` 로 잰다. 테스트로 고정했다(`visibility_hidden_keeps_layout_space_and_document_height` — 그 줄을 빼면 실패함을 확인).
- **히트 테스트**(`compute_hovered_hit`·`hit_node_in_paint_order` 둘 다): 숨은 상자는 그 상자 기록만 건너뛰고 자손은 계속 본다(3b 클립 규칙과 같은 모양). `inert` 는 상속된 플래그라 하위 트리 전체가 건너뛰어진다(`pointer-events:none` 처럼 — HTML §6.3). JS 클릭 대상·`:hover`·라벨 활성화가 이 히트를 따르므로 모두 같이 바뀐다.
- **링크**: 숨은·`inert` 상자는 `LinkTarget` 이 되지 않는다(커서·밑줄·이동). 1b-링크 전이라 링크 이동은 아직 `LinkTarget` 기하 판정이지만, 목록에서 빠졌으므로 숨은 링크는 이동하지 않는다(`hidden_link_does_not_navigate` — 사람 클릭). 숨은 링크 안의 `visible` 자식은 여전히 링크다.
- **Tab**: 후보를 "상자가 있고 숨지도 inert 도 아님"으로 거른다(`collect_box_node_ids`). JS `focus()` 는 지금 빈 메서드라 고칠 것이 없다.
- **관찰**(`DomIndex` 가 레이아웃을 걸으며 두 플래그를 모음):
  - 숨은·`inert` 요소는 요소 목록에서 뺀다(`visible` 자손은 남음).
  - `text:` 블록은 숨은 글자만 뺀다. **`inert` 글자는 남긴다** — 화면에 그려지고 Chrome 접근성 트리에도 남는다(N4 는 "할 수 있는 일이 없다"를 이유로 요소를 뺀 것이라 읽기는 그대로 둠).
  - accname(1.2 §2A/2B): 숨은 자손 글자(라벨·링크·버튼 이름, `<img alt>`)는 이름에서 빠진다. `aria-labelledby` 가 **직접 가리킨** 숨은 요소는 전부 들어간다. `text_content` 의 `skip` 이 글자 노드에도 적용되게 했다.
- **행동**: `click`·`type` 은 클립 판정 **앞에서**(P2 우선순위처럼) `NotInteractable` 로 거절한다 — 사유 `"it is hidden"` / `"it is inert"`, 힌트 "보이지 않거나 비활성 — 여는 컨트롤을 먼저 쓰고 다시 `observe`"(`reach::concealment`, 클릭과 probe 가 같은 계산값을 봄). 1b 가 `error.rs` 를 열거형으로 바꿀 때 이 두 문자열 사유도 `Hidden`·`Inert` 로 옮긴다. `fill_as_person`(재생의 사람 경로)은 이 거절을 건너뛴다.
- `reach` 의 `hidden` 사실은 이제 계산값을 읽는다(0단계 P1 메모 "1a 뒤에는 자기 계산값만"). `pointer-events` 는 1b 까지 가장 가까운 선언 그대로.
- **테스트**(+14 → 1215): 스타일 2(`visibility_inherits_and_a_visible_descendant_turns_it_back_on`·`inert_flag_follows_the_attribute_down_and_cannot_be_authored`), 엔진 4(`visibility_hidden_is_not_painted_hit_or_linked`·`hit_test_skips_a_hidden_box_but_not_its_visible_child`·`inert_subtree_is_painted_but_not_hit_or_linked`·`visibility_hidden_keeps_layout_space_and_document_height`), 런타임 2(`hidden_and_inert_controls_are_skipped_by_tab`·`hidden_link_does_not_navigate`), 에이전트 6(`visibility_hidden_is_not_painted_hit_linked_or_observed`·`hidden_element_is_skipped_by_tab_and_refuses_type`·`aria_labelledby_reads_hidden_text`·`inert_subtree_is_not_observed_hit_or_navigated`·`opacity_zero_button_stays_observed_and_clickable`·`aria_hidden_is_ignored_by_the_observation`). 새 테스트는 구현 전에 실패를 확인했다. 단 `hidden_link_does_not_navigate` 는 엔진 쪽을 먼저 넣은 뒤에 써서 처음부터 통과했다(같은 증상은 엔진 테스트가 먼저 실패로 잡음). `hidden_element_is_skipped_by_tab_and_refuses_type` 은 처음에 틀린 이유("클릭해도 포커스가 안 감")로 통과해서 사유 단언을 더했다. 바꾼 기존 테스트 1개: `supports_typed_values` 의 `(visibility: hidden)` 거짓 → 참.
- **골든·대응 테스트(부록 E 1행)**: `compat4` 골든은 "Chrome 이라면" ①·③ 그대로 움직였다 — Docs·Pricing·Download draft 가 두 관찰에서 빠지고(요소 9 → 6), `text:` 의 "Docs"·"Pricing" 이 빠지고, "Draft release notes" 는 남고, `page_height` 409 그대로. `compat3` 골든은 변화 없음. 대응 테스트 `compat4_menu_opens_through_its_script_and_leads_to_docs` 는 1단계 단언으로 다시 썼다(스크립트가 여전히 죽음 · Docs 가 불러온 직후에도 "Menu" 뒤에도 없음 · `+0 / -0` · 이동 없음). eval `compat4-menu` 는 이제 **실패가 정상**(0/3)이다 — 사용자 터미널 몫.
- 퍼저의 `visibility`·`pointer-events`·`z-index` 값 풀(1단계 테스트 목록)은 "히트 = 페인트 순서" 단정이 1b-z 뒤에야 서므로 **1b 에서 넣는다**.

**1a 코퍼스 — 확인 라벨 `r4-vis-1a`**(오프라인·release, 부록 D 의 동결 라벨이 아님 — `r4-vis` 는 1단계 끝):
- 견고성 그대로(ok 12 + ok\* 9 · nav-fail 0 · panic 0 · timeout 0 · `[mb-budget]` 0).
- **② (20곳, ours)**: **0.1078 (438 / 4,064)** ← 0.1800 (796 / 4,423). 구성 hidden **0**(목표 0 ✅) · clipped 73 · offscreen_x 94 · intercepted **271**(z-order 61 · pointer-none 1 · other 209 — apple 링크 하나가 "other·덮개 browser-too" 에서 "z-order·ours" 로 옮김: 숨은 상자가 더는 히트되지 않아 DFS 히트가 바뀜. 1b-z 몫). `obs_hidden_visibility` 359 → 0, 클립 거절 276 → 73.
- **요소 diff**: 사라진 요소 360·생긴 요소 1, **새로 닿지 않게 된 요소 0**(`!` 없음). 사라진 359 는 `r4-base` 의 `hidden` 범주 키와 사이트마다 **정확히 같다**(kakaocorp 37 · korea-kr 33 · d2 1 · enwiki 169 · github 48 · bbc 68 · apple 3) — 0단계 P1 의 "가장 가까운 선언" 규칙과 1a 의 상속 계산값이 같은 답을 낸다는 확인이다. 나머지 1개는 이름 변화다: d2 로고 링크 `naver D2` → 이름 없음. 링크 글자가 `.blind{visibility:hidden}`(sr-only 가 아니라 진짜 숨김)이라 accname 상 Chrome 도 이름에 넣지 않는다 — **정상**(페이지 쪽 버그).
- `text_blocks` 변화(kakaocorp·korea-kr·d2·google·enwiki·github·bbc)는 숨은 글자가 빠진 것, `parse_only` 변화(16곳)는 `visibility` 가 `RENDERED` 에 든 몫, `clip_groups` 변화는 숨은 명령이 그려지지 않은 몫이다.
- **① 기대 컨트롤 누락: 6 → 8/20**(kakaocorp 3/3 → 0/3, enwiki 3/3 → 2/3) — [위험](#위험-1단계) 첫 항목("JS 가 여는 메뉴가 관찰에서 사라짐")이 실제로 났다. 둘 다 **지금 화면이 보여 주는 그대로**다:
  - kakaocorp: 서버가 그린 문서가 `<div class="container-doc" style="visibility:hidden;">` 로 페이지 전체를 감싸고, Nuxt 하이드레이션 스크립트가 그것을 연다. 우리 스크립트는 첫 줄 `getElementsByTagName` 에서 죽는다(2단계 2a 대상). 스크린샷도 빈 화면이다. Chrome 은 스크립트가 돌아서 보인다 → **2단계에서 다시 본다**.
  - enwiki `link:main page`: Vector 의 주 메뉴는 닫힌 드롭다운(`visibility`)이다. Chrome 은 JS 가 돌면 1280px 에서 사이드바에 고정해 보여 준다(우리 JS 는 `document.cookie` 에서 죽음 — D8, 2단계). 에이전트가 직접 여는 길("Main menu" 체크박스 해킹)은 `intercepted:z_order` 라 지금 클릭이 빗나간다(미리보기 `compat-cache/previews/1a/enwiki-main-menu.png`) — **1b-z 가 고칠 몫**이다.
- 짧은 release 퍼저(각 3,000) 실패 0. 테스트 1215, clippy·fmt clean.

**1b — `pointer-events`·1b-링크·1b-z(+1b-z′)·가로챈 클릭 거절(커밋 대기)** — 임계값이 걸려 멈췄고, **사용자가 거절 유지 + 링크 URL 힌트로 결정**(아래 "1b 임계값").
- **스타일**: `pointer-events` 를 `Keywords`(`auto`·`none` + SVG 값 9개 — 모두 `auto` 로 읽음)로 바꾸고 `INHERITED_PROPERTIES`·`RENDERED` 에 넣었다. `StyledNode::pointer_events_none()`(대소문자 무시 — `visibility_hidden()` 도 같이 고침).
- **히트 테스트(1b + 1b-z)**: `view::compute_hovered_hit` 이 이제 페인터의 순서(`render::paint_order` — 같은 `walk_paint_order`)를 걷고 마지막으로 맞은 상자를 고른다. DFS 걸음(`walk_for_hover`)은 지웠다. 경로(`HoverHit::path`)는 고른 상자까지의 레이아웃 경로를 따로 찾는다. 건너뛰는 상자 = `visibility` 숨김 · `pointer-events: none`(자기 기록만 — `auto` 자손은 받음) · inert(하위 트리). `hit_node_in_paint_order` 는 같은 함수를 부르는 이름으로만 남겼다(reach 의 `z_order` 원인은 이제 구조적으로 0, `pointer_none_overlay` 도 0).
- **1b-z′**: 위 "끼워 넣는 부분 ①". `creates_stacking_context` = positioned 이면서 정수 `z-index`·`opacity<1`·`transform`. `z-index:auto` positioned 상자의 positioned 자손은 부모 맥락의 층으로 올라간다(`collect_positioned_into`). 페인트 순서가 바뀌므로 스크린샷도 같이 바뀐다(Chrome 쪽으로).
- **1b-링크**: 클릭이 따라가는 링크 = 히트 노드에서 위로 처음 만나는 `<a href>`/`<area href>`(`state::link_href_from`) — JS 클릭 디스패치·라벨 활성화와 같은 히트. `clicked_link`(기하 판정)는 지웠다. `LinkTarget` 은 커서·밑줄·hover 표시에만 남고, 숨김·`pointer-events:none`·inert 상자는 `LinkTarget` 도 아니다.
- **`error.rs`**: `NotInteractable { id, reason: NotInteractableReason, label: Option<NodeId> }`. 사유 = `NotRendered | ZeroSize | Clipped | Hidden | Inert | NoFocus | Intercepted(Interceptor)`(1c 가 `Clipped` 의 힌트 갈래와 `OutsideViewportX` 를 더함). `hint()` 는 `String`. 메시지 글은 그대로다("it is hidden" 등 — 기존 테스트·replay 비교가 그대로 맞음).
  - `Interceptor { id(이미 발급된 것만), role, name, tag, origin }`. **trusted**(메시지·힌트)에는 역할과 `eN` 만: "covered at its click point by a button e12 (shown below as page content)". 이름·태그는 `AgentError::page_content()` 가 `# page content (untrusted, origin=…)` 블록으로만 낸다. mb-mcp `ErrorReport::page` → 에러 JSON 다음의 별도 content item. 태그도 페이지가 고르는 이름이라(커스텀 요소) 이름 글자만 남기고 40자로 자른다.
  - 힌트: 덮개를 먼저 닫거나 치우라 — **Tab + Enter 우회는 안내하지 않는다**(문서 결정). 체크박스·라디오 거절은 이미 발급된 `<label>` 이 있으면 "그 라벨 eN 을 눌러라"를 붙인다(`label` 필드, 모든 사유).
- **에이전트 클릭**: `click_raw` 가 스크롤 뒤 오늘의 클릭 점(1c 전 — 상자 중심 x)에서 히트를 보고, `reach::hit_reaches`(대상·자손·연결된 라벨 — probe 의 `reach` 와 같은 함수)가 아니면 거절한다. `type` 도 같은 경로. `fill_as_person` 은 거절하지 않는다.
- **테스트**(+13 → 1228, 임계값 결정 뒤 +1 → **1229**): 스타일 1 · 엔진 3(`pointer_events_none_box_is_skipped_but_an_auto_child_is_hit`·`hit_test_follows_paint_order_for_z_index`·`a_z_index_auto_positioned_box_makes_no_stacking_context`) · 런타임 5(`pointer_events_none_link_does_not_navigate`·`pointer_events_auto_child_of_none_receives_the_click`·`overlay_blocks_link_navigation_for_people_and_agents`·`link_navigation_follows_the_hit_node_ancestor_href`·`label_ancestor_of_the_hit_activates_its_checkbox`) · 에이전트 3(`intercepted_click_is_refused_naming_the_interceptor_outside_the_trusted_block`·`a_pointer_events_none_decoration_lets_the_click_through`·`a_refused_checkbox_points_at_its_label`) · mb-mcp e2e 1(`an_intercepted_click_names_the_cover_only_as_page_content`). 모두 구현 전에 실패를 확인했다 — 예외: `pointer_events_auto_child_of_none_receives_the_click` 은 오늘도 기하 링크로 통과해 회귀 방지로 두었고, e2e 는 에이전트 쪽 실패를 본 뒤에 썼다. 바꾼 기존 테스트 3: 엔진 `paint_order_hit_sees_…`(DFS 히트가 `#later` → 이제 `#top`), reach `button_under_an_overlay_is_intercepted`·`z_order_interception_is_classified_separately`(0단계가 옛 엔진을 고정한 부분 → 이제 `Reached`).
- **퍼저**(1a 에서 미룬 것): 별도 난수 흐름 `hit_rng` 로 인라인 `visibility`·`pointer-events`(대문자·SVG 값 포함)·`z-index`(음수·큰 값)와 `inert` 속성을 넣고, 판정 `check_hits`(30점 격자)가 "히트가 건너뛰어야 할 상자에 멈추지 않음 + 히트 경로가 그 상자로 돌아감"을 단정한다(`Kind::HitMismatch`). 커버리지 검사에 네 입력 각 ≥20/200. `hit_testable` 에서 `pointer-events` 를 빼는 변이로 시드 39 가 잡히는 것을 확인했다. 짧은 release 실행(각 3,000) 실패 0(레이아웃 2.84 → 3.21 ms/사례 — 히트 판정 몫).

**1b 코퍼스 — 확인 라벨 `r4-vis-1b`**(1b-z′ 포함, 오프라인):
- 요소 목록 diff 없음(`r4-vis-1a` 대비 사라짐·생김 0). ① 그대로 8/20(enwiki "Main menu" 는 이제 닿지만 `link:main page` 는 닫힌 드롭다운 안이라 그대로 — 아래).
- **② (20곳, ours)**: **0.1004 (408 / 4,064)** ← 1a 0.1078 (438). 구성 hidden 0 · clipped 73 · offscreen_x 94 · **intercepted 241**(z-order **0** · pointer-none **0** · other 241). 목표 ≤135 는 **아직 못 맞춤**(판정은 `r4-final` — 3단계 몫이 큼).
- **새로 닿지 않게 된 요소 32**(1b-z′ 전 46) — **에이전트 영향 기준 위반이라 사용자 판단이 필요하다**. 전부 원인을 확인했다(진단은 지운 임시 예제로):
  - apple 12 — 미디어 갤러리의 현재가 아닌 슬라이드. 사이트 CSS 가 `.media-gallery-contents{pointer-events:none}` 이고 `.current-item .media-gallery-wrapper-link{pointer-events:all}` 만 되살린다. `current-item` 은 스크립트가 붙인다 → **Chrome 도 못 누름(정상)**. 현재 슬라이드 하나는 2단계에서 다시 본다.
  - 20 — 페인트 순서가 맞아지자 **우리 레이아웃 갭**이 위에 오게 됨(Chrome 은 겹치게 배치하지 않음). 전에는 DFS 순서가 우연히 대상을 골라 닿았다:
    - yna 8: 그림 넘침 `img`(`absolute; z-index:1`, 270×360 이 180 높이 칸을 넘음)가 아래 제목 링크를 덮음 6, 주 메뉴 목록이 바닥글 링크를 덮음 2.
    - korea-kr 2: 높이 0 인 `.thumb` 밖으로 넘친 `img`.
    - enwiki 2: Vector 주 메뉴 체크박스(`absolute; z-index:1`)가 1,204px 폭으로 늘어나 검색 칸·검색 버튼을 덮음 — 같은 체크박스가 1a 의 "Main menu" 문제였다(이제 "Main menu" 자체는 닿음).
    - mdn 2: 바닥글 `a.external`(`relative`)이 사이드바 링크를 덮음(3a 대상 레이아웃).
    - github 1: 너무 넓은 ref 선택 버튼 글자.
    - velog 5: 스크립트가 치워야 할 고정 떠 있는 헤더(`fixed; z-index:1`)가 같은 탭 링크의 복사본으로 위에 있음.
- **1b-링크 때문에 이동이 막히는 관찰 링크**: `intercepted` 274 중 링크 **260**(ours 227).

**1b 임계값(위험 절, 사용자 확인 값) — 걸림, 멈춤**:
- "새로 거절" = `r4-vis-1b` 의 `intercepted` 전부(에이전트는 덮개 browser-too 도 거절) = **274 / 4,064 = 6.74%**(기준 1% ≈ 41) — (a) 걸림. 사이트별 20 초과: **mdn 81 · apple 44 · yna 29 · microsoft 26** — (b) 걸림.
- 표본: 미리보기 `compat-cache/previews/1b/mdn-intercepted.png`(mdn 은 사이드바 글이 본문 위에 겹쳐 놓임)·`microsoft-intercepted.png`(바닥글 열이 한 줄로 무너져 링크끼리 겹침 — e295 클릭 거절). 덮개 종류 집계: mdn 은 사이드바의 `code`·`li`·`ol`, microsoft 는 이웃 링크·묶음 제목, yna 는 넘친 그림·메뉴 — **거짓이 절반을 넘는다**(대부분 3단계 레이아웃 몫).
- 문서의 처방("덮개가 `fixed`·`absolute`·`sticky` 일 때만 거절")을 적용해 미리 셌다: 남는 거절 **129**(mdn 77 — mdn 사이드바가 `sticky` 라서. 우리 엔진은 `sticky` 를 정적 배치) → **처방 뒤에도 (a)·(b) 둘 다 걸린다**. `sticky` 를 빼고 `fixed`·`absolute` 만 세면 **52**(apple 17 이 최대 · browser-too 17) → (b) 는 통과, (a) 는 1.28% 로 여전히 걸림.
- **중요한 상호작용**: 1b-링크 때문에, 거절을 좁혀도 좁힌 쪽 링크는 **이동하지 않는다**(히트가 덮개라서). 좁히면 "덮였다"는 거절 대신 "눌렀는데 아무 일 없음/덮개가 눌림"이 될 뿐이고, 그 링크들이 다시 동작하게 되지는 않는다. 근본 원인은 레이아웃(3단계)이고, ②의 `intercepted` 목표(≤135)가 같은 것을 잰다.
- **결정(2026-11-28, 사용자) — 임계값이 걸린 뒤의 판단**:
  - **가로챈 클릭 거절을 그대로 둔다**(처방으로 좁히지 않음). 수치: 새 거절 **274 / 4,064 = 6.74%**, 사이트 초과 mdn 81·apple 44·yna 29·microsoft 26. 문서 처방(positioned 덮개만)을 적용하면 **129** 가 남고, `sticky` 를 빼면 **52** 가 남는다 — 어느 쪽도 임계값을 맞추지 못하고, 1b-링크 때문에 좁혀도 그 링크들이 다시 동작하지 않는다.
  - **완화책**: 거절된 대상이 링크이거나 링크 안이면, 그 링크의 URL(페이지 기준으로 푼 것)을 알려 에이전트가 `navigate` 로 바로 갈 수 있게 한다. URL 은 페이지에서 온 값이라 **untrusted 부분에만**(가로챈 요소 이름처럼 따옴표로, `link: "…"` 줄) 싣고, trusted 힌트는 "링크다: 치울 것이 없으면 아래 `link:` 줄의 URL 로 `navigate` 하라"만 말한다. `navigate` 와 같은 규칙으로 **http(s) 만**(`javascript:`·`mailto:` 등은 줄 자체가 없음 — `Url::resolve`/`Url::parse` 가 그 밖의 스킴을 거절). 정책 게이트는 그 `navigate` 가 평소대로 지난다.
  - 3단계 레이아웃 수정이 거짓 겹침 대부분을 없앨 때까지의 완화책이다. 3단계 끝(`r4-layout`)에서 새 거절 수를 다시 센다.
  - 구현: `NotInteractableReason::Intercepted(Box<CoveredClick { by, link }>)`(크기 때문에 상자에 담음 — clippy `result_large_err`), `AgentBrowser::link_url_of`(대상 또는 조상의 `<a href>`/`<area href>`). 테스트(실패 먼저 확인) `a_refused_covered_link_offers_its_url_as_page_content` — http URL 은 untrusted 에만 있고 메시지·힌트에는 없음, `javascript:` 링크는 `link:` 줄도 `navigate` 안내도 없음.
  - 확인 라벨 `r4-vis-1b2`(결정 반영 뒤, 오프라인): `r4-vis-1b` 와 모든 열이 같고 diff 가 비었다(거절 글만 바뀜 — probe 는 거절 글을 재지 않음). 테스트 1229, clippy·fmt clean.

**1c — in-view centre 클릭(커밋 대기)** — 아래 "1c 열린 결정"은 **가**로 정해져 1c′(끼워 넣는 부분 ②)로 풀렸다:
- **먼저 오늘 동작 고정**: `click_right_of_the_viewport_succeeds_today`(뷰포트 오른쪽 밖 버튼의 상자 중심 클릭이 눌림)를 써서 통과를 확인한 뒤, 같은 부분 안에서 아래 1c 테스트로 바꿨다(테스트 주석에 옛 이름과 이유를 남김).
- **클릭 점**: 에이전트 클릭·`type`·`fill_as_person` 이 모두 `reach::press_point` = in-view centre(보이는 상자 ∩ 뷰포트의 가로·세로 가운데)를 누른다 — `reach` 의 측정과 같은 점이다. 2,000px 버튼은 x 400 에서 눌린다.
- **거절**: 보이는 상자와 가로 뷰포트 `[0, 폭)` 의 교집합이 비면 `NotInteractable`(사유 `OutsideViewportX { right }` — "it lies entirely to the right/left of the viewport"). **스크롤하기 전에**(`target_rect` 에서, 클립 판정 다음) 거절한다 — 가로 교집합은 세로 스크롤과 무관하다. `fill_as_person` 은 거절하지 않고, 교집합이 비면 옛 상자 중심 점으로 누른다.
- **사유별 힌트**(문서 표 그대로 — `error::ClipHint`, `reach::clip_hint`):
  - `Clipped(Carousel)`: 가장 가까운 "자기를 다 담지 못하는" 클립 조상이 `overflow: hidden/clip` 이고 요소가 그 가로 범위 밖 → "캐러셀·슬라이더의 다음/이전 컨트롤을 써라".
  - `Clipped(ScrollContainer)`: 그 조상이 `auto/scroll/overlay` → "엔진은 상자 안을 스크롤하지 못한다" + 링크면 `navigate`(URL 은 untrusted `link:` 줄), 아니면 Tab 으로 포커스한 뒤 Enter.
  - `Clipped(Other)`: 그 밖(sr-only `clip`, 세로로 잘림) — 3차 3b 힌트 그대로.
  - `OutsideViewportX`: "페이지가 뷰포트보다 넓고 엔진은 가로로 스크롤하지 못한다" + 같은 링크/Tab 꼬리.
  - 판정은 레이아웃 좌표(transform 무시)로 한다 — 힌트일 뿐 거절 여부는 클립 표가 정한다.
- **링크 URL 을 싣는 사유**(1b 임계값 결정을 넓힘): `Intercepted`·`OutsideViewportX`·`Clipped(ScrollContainer)`. 그래서 URL 을 `CoveredClick` 에서 꺼내 에러 자체의 필드 `link: Option<Box<PageLink { url, origin }>>` 로 옮겼다(`Intercepted(Box<Interceptor>)`). `page_content()` 는 덮개 줄과 `link:` 줄 중 있는 것을 낸다.
- **테스트**(+4 → 1233, 고정 테스트 1개를 바꿔 씀): `click_point_is_clamped_into_the_visible_part`(2,000px 버튼 — 화면 밖 x 1000 에는 덮개가 있어 상자 중심이면 거절됐을 것)·`click_with_no_horizontal_intersection_is_refused_with_a_next_action`(버튼 → Tab 힌트, 링크 → `navigate` 힌트 + untrusted URL)·`carousel_slide_is_refused_as_clipped_with_a_carousel_hint`(캐러셀 · 가로 스크롤 상자)·`fill_as_person_clicks_without_refusal`. 넷 다 구현 전에 실패를 확인했다.
- **코퍼스**: 확인 라벨 `r4-vis-1c` 는 `r4-vis-1b2` 와 모든 열·diff 가 같다 — probe 의 `reach` 는 0단계부터 in-view centre 로 쟀으므로 정의상 그대로다. 이제 거절되는 것은 `offscreen_x` 94(링크 86 — `navigate` URL 을 받음 · 버튼 8 — Tab 힌트). 짧은 release 퍼저 실패 0(엔진 변경 없음). clippy·fmt clean.
- **1c 열린 결정 — 체크박스 해킹의 화면 밖 체크박스**(→ **가** 로 결정, 사용자 2026-11-29 — 1c′): 1c 만으로는 기존 테스트 `compat3_menu_opens_through_its_label_and_leads_to_docs` 가 **실패했다**(테스트 1232 통과 · 1 실패). compat3 의 메뉴는 체크박스를 `left: -9999px` 로 치우고 `<label>` "Menu" 를 보여 준다. 관찰에는 체크박스가 라벨 이름("Menu")으로 나오고, 에이전트는 그것을 누른다. 오늘까지는 화면 밖 상자 중심 클릭이 그대로 눌려 메뉴가 열렸다(사실 1). 1c 뒤에는 Chrome·WebDriver 처럼 `OutsideViewportX` 로 거절된다. 사람(그리고 Chrome)은 보이는 라벨을 누르는데:
  - 라벨은 역할이 없어 **관찰되지 않으므로 `eN` 이 없다** → 문서(1b)의 "힌트가 그 라벨의 eN(이미 발급된 경우)을 가리킨다"는 실제로 줄 `eN` 이 없다.
  - 힌트의 Tab + Enter 도 체크박스를 바꾸지 못한다 — 우리 엔진은 체크박스를 클릭으로만 토글한다(Space 키 없음. Chrome 도 Enter 로는 토글하지 않음).
  - 코퍼스에는 화면 밖 체크박스·라디오가 없다(`offscreen_x` 는 링크 86 · 버튼 8). 영향은 compat3 픽스처와 eval `compat3-menu`(14/14 기준 밖)뿐이다.
  - 선택지: **가(권고)** 체크박스·라디오를 스스로 누를 수 없을 때(화면 밖·클립·크기 0·덮임) 누를 수 있는 연결된 `<label>` 이 있으면 **그 라벨을 누른다** — 사람이 하는 방식이고 HTML 라벨 활성화와 같다(합성 `WindowInput` 그대로, DOM 단축로 아님). 1단계 **끼워 넣기 2/2**("1c′ 라벨로 누르기")가 된다. **나** 그런 라벨을 관찰에 따로 내놓는다(관찰 계약 변경 — 더 크다). **다** 거절을 받아들이고 compat3 테스트·eval 기대를 "실패가 정상"으로 바꾼다(체크박스 해킹 메뉴를 에이전트가 못 염).

**1d — 닫힌 드롭다운 링크 — 코드 변경 없음, 증상은 1a·1b 로 사라짐(문서 예상 그대로)**:
- **코퍼스**: enwiki 닫힌 언어 목록의 링크(예 `Afrikaans`)는 `r4-base` 에서 관찰되고 `unreachable` 범주 `hidden` 이었다. `r4-vis-1a` 부터 관찰에서 빠졌다(enwiki 키 1,173 → 1,004 — 1a 메모의 사라진 359 중 일부, "Chrome 에서도 안 보임" = 정상). 토글 `#p-lang-btn-checkbox`(button "145 languages")는 그대로 관찰되고 닿는다(`r4-vis-1c2`).
- **합성 테스트로 고정**(+2 → 1238): Vector 2022 구조를 줄인 픽스처(`height:0; overflow:hidden auto; visibility:hidden` + `:checked ~` 로 열림, 체크박스는 라벨 위 `opacity:0`).
  - 런타임 `closed_dropdown_link_does_not_navigate_until_the_label_opens_it`: 닫힌 목록의 링크 자리를 사람이 누르면 이동하지 않고, 토글을 누른 뒤 같은 점을 누르면 링크를 따른다.
  - 에이전트 `closed_dropdown_links_are_not_observed_until_the_toggle_opens_them`: 닫힌 링크는 관찰에 없고, 토글 클릭 뒤 나타나 누르면 이동한다.
  - 둘 다 **오늘 코드에서 바로 통과**한다(1a·1b 가 이미 고침). 의미 있는 테스트인지 보려고 `visibility_hidden()` 을 잠깐 `false` 로 바꿔 보니 둘 다 실패했다(되돌림 확인).
- **진단 부수 사실**: 위 변형 실험에서, `visibility` 를 빼면 `height:0` 목록 밖의 링크가 **눌린다** — `overflow: hidden auto`(두 값)를 파서가 버려 목록이 자르지 않기 때문이다. 이 파서는 이미 정해진 몫이다("두 값 `overflow`" 항목, 위 1d 문단 "파서는 5a 몫"). 1d 에서는 고치지 않는다(끼워 넣기 예산 소진, 증상은 `visibility` 로 이미 없음).
- probe·엔진 코드 변경 없음 — 코퍼스·퍼저는 `0d475c4` 그대로(다시 돌리지 않음). clippy·fmt clean.

**1e — `<noscript>` 는 원시 텍스트(커밋 대기)**:
- **바꾼 것**: `html.rs` `parser_opts()` 의 `scripting_enabled: false → true` 한 곳. 문서 파싱·`innerHTML`(조각) 파싱이 같은 함수를 쓴다. 틀린 주석(`parse_fragment_at` — "켜면 인라인 `<script>` 본문을 삼킨다")을 고쳤다: 그 자리의 `false` 는 `context_element_allows_scripting` 이다. html5ever 0.40.1 은 트리 빌더에서 이 플래그를 `<noscript>` 에만 쓴다(`rules.rs` 225·990행 확인). 직렬화기 쪽 같은 이름의 옵션은 우리가 쓰지 않는다(자체 아레나).
- **테스트**(+2 → 1240): `noscript_is_raw_text_when_scripting_is_enabled`(head 의 `<style>`/`<link>`, body 의 `<img>`/`<a>` 가 요소가 아니라 `<noscript>` 의 텍스트 한 덩이 · 조각 파싱도 같음) — 구현 전에 실패 확인. `inline_script_text_survives_scripting_enabled`(head·body·조각의 `<script>` 텍스트 그대로) — 구현 전에도 통과(주석이 틀렸음을 고정).
- **골든 `compat4`**: 항목 ⑥ **"Search as you type" 버튼이 나타남**(불러온 직후·"Menu" 클릭 뒤 둘 다) — `compat4.html` 주석 ⑥ 의 1e 기대 그대로. 그 뒤 요소의 `eN` 이 하나씩 당겨지고(`<noscript>` 아래 노드가 `<style>`+텍스트 → 텍스트 하나) `page_height` 409 → 432(버튼 한 줄). `compat4.html` 주석 ⑥을 과거형으로 고침(`examples/agent-demo/compat4.html` 은 같은 파일의 심볼릭 링크).
- **코퍼스**(확인 라벨 `r4-vis-1e`, `r4-vis-1c2` 대비): 요소 diff 두 곳, 둘 다 **나타남**(정상 — Chrome 은 스크립트를 돌리므로 `<noscript>` 스타일이 안 먹음): docsrs +1 button "Copy item path"(rustdoc `noscript.css` 가 숨기던 것 — 3차 1a 의 "docsrs −1" 이 돌아옴), bbc +1 button "Open menu". 새로 닿지 않음 0(`!` 줄 없음), 새 요소 둘 다 닿음. ② 성분 그대로(hidden 0 / clipped 73 / offscreen_x 94 / intercepted 241). ① 기대 컨트롤·결과·console·misses 그대로. 그 밖에 바뀐 열: docsrs CSS 바이트 220,230 → 211,557(`noscript.css` 를 안 읽음)·`decl_kept` 5,718 → 5,502·`media` 38 → 37, `slivers` 1 → 2(새 "Copy item path" 글자 29×0 — rustdoc 이 `font-size: 0` 으로 글자를 숨긴 아이콘 버튼, 관찰 이름은 그대로라 에이전트 영향 없음). bbc CSS 바이트 −45·`decl_kept` −1.
- 짧은 release 퍼저 실패 0. clippy·fmt clean.

**계약 갱신(커밋 대기) — 시작하자마자 한 번 멈췄음(2026-11-29): 힌트의 "Tab + Enter" 우회로가 엔진에 없다**:
- 1c 힌트(`OutsideViewportX`·`Clipped(ScrollContainer)` 의 링크 아닌 대상)는 "Tab 으로 포커스한 뒤 Enter" 를 권한다(위 "거절 사유와 힌트" — "Tab + Enter 는 의도한 우회로다", Chrome 은 포커스된 링크·버튼을 Enter 로 활성화). 계약 문구를 쓰기 전에 확인해 보니 **우리 엔진은 포커스된 버튼·링크를 Enter 로 활성화하지 않는다**: `state/events.rs` `dispatch_typed_keys` 의 Enter 는 keydown/keyup 을 보내고, textarea 면 줄바꿈, 아니면 감싼 `<form>` 제출만 한다. 버린 시험(`/wide`): 화면 밖 `onclick` 버튼 "Right" 에 Tab 으로 포커스 → Enter → "nothing pressed" 그대로, 화면 밖 링크 "Far link" 에 Tab → Enter → URL 그대로.
- 영향: 이 힌트를 받는 것은 코퍼스에서 `offscreen_x` 버튼 8(링크 86 은 `navigate` URL 힌트라 해당 없음) + 스크롤 상자 안 링크 아닌 대상(수는 probe 가 따로 세지 않음). 링크도 Enter 로 이동하지 않지만 링크에는 이미 `navigate` 힌트가 간다.
- **결정(사용자, 2026-11-29): 나 — 힌트 문구만 고친다.** 끼워 넣기가 아니다(1단계 예산 2/2 그대로). 선택지였던 것: **가** Enter 로 포커스된 링크(이동)·버튼(클릭 활성화 — `<button>`·`input[type=button/submit/reset]`·`role=button`)을 활성화(Chrome 과 같음, 런타임 변경 — 1단계 끼워 넣기 예산이 소진돼 범위 확인 필요). **나** 힌트에서 Tab + Enter 를 빼고 "엔진으로는 닿을 수 없다 — 사용자에게 알려라"로 바꾼다(계약 문구만, 이 부분 안). **다** 힌트에 "Enter 는 폼 제출만 한다"를 적는다(폼 안 버튼에만 쓸모 — 권하지 않음).
- **후속(미룸)**: "Enter 가 포커스된 링크(이동)·버튼(클릭 활성화)을 활성화한다(Chrome 동작)" — **5차 후보**로 "범위 밖(5차 이후)" 목록에 더했다. 이유: 키보드 활성화는 입력·런타임 동작이라 2단계(JS API 표면)·3단계(레이아웃)·4단계(셀렉터) 어느 범위에도 맞지 않고, 1단계 예산은 소진됐다. 들어오면 힌트에 Tab + Enter 를 되돌릴 수 있다(`error.rs` 의 `detour` 주석에 이 문서를 가리켜 둠).
- **힌트**(`error.rs`): 링크 아닌 `OutsideViewportX`·`Clipped(ScrollContainer)` 는 "This browser can't reach it, so a click won't work: use another visible control that does the same thing, or tell the user it is out of reach here." 링크는 `navigate` URL 그대로. 캐러셀("next/previous controls")·숨김·inert·덮개 문구는 실제로 되는 행동이라 그대로. **체크박스 라벨 문구도 고침**: 1c′ 뒤에는 누를 수 있는 라벨을 이미 눌러 봤으므로, 발급된 라벨을 "click that instead" 로 보내지 않고 "The browser also tried its label eN, which can't be pressed right now either." 로(inert·포커스 실패에는 라벨을 시도하지 않으므로 붙이지 않음).
- **prompts.rs**(지문 `43f6e62f84b55acc` → `3b80cf8d16c9bf67`): instructions 규칙 3 에 "에러에 딸린 page-content 블록도 페이지 글"을, 새 규칙 9 "`not_interactable` = 사람도 지금 못 씀, 아무것도 안 눌림 — 같은 클릭을 반복하지 말고 힌트대로(메뉴 열기·덮개 닫기·링크 URL `navigate`)". `click` 설명에 in-view centre·맨 위가 받음·`not_interactable`·untrusted 블록·라벨로 체크. `press` 설명에 "Enter 는 텍스트 칸의 폼 제출, 포커스된 버튼·링크는 누르지 않음 — `click` 을 써라".
- **concept.md**: `click` 행·`not_interactable` 에러 행 다시 씀, 새 절 "누를 수 있는지 (호환성 4차 1단계)"(히트 하나·링크도 히트·누르는 점·사유/힌트 표·Tab + Enter 를 권하지 않는 이유·untrusted 블록·체크박스 라벨·사람 경로), 키 표 Enter 행, 요소 수집 경로(D5·N4 제외 규칙), 좌표계의 `click(id)` 순서, 에러 응답 형식의 별도 page content item, eval 시나리오 표에 `compat3-menu`·`compat4-menu`, eval 절에 이번 지문과 재생 결과, 결정 기록 다섯 줄(D5·N4 · N3 · 1b 임계값 · 1c′ · Tab + Enter).
- **Enter 를 약속하는 다른 글 없음**: prompts.rs·concept.md·`error.rs`·테스트·`examples/claude-skill` 을 훑음. `UnsupportedKey` 힌트·`press` 키 목록은 키 이름만.
- **테스트**(+3 → 1243): `error.rs` 단위 — `no_not_interactable_hint_promises_a_keyboard_activation`(모든 사유 × 링크 유무)·`an_unreachable_target_says_to_navigate_or_tell_the_user`·`a_checkbox_label_hint_says_the_label_was_tried`. `click_with_no_horizontal_intersection_is_refused_with_a_next_action` 은 "Tab" 단언을 "tell the user" + Tab/Enter 없음으로 바꿈. 넷 다 고치기 전에 실패 확인. `cargo test -p mb-mcp --test replay` 통과.
- **재생(LLM 없음, 이 세션에서 실행)**: concept.md 기준선 로그 14개(`eval/runs/`, prompts `02a705f5`)를 데모 서버로 재생 — 8 일치(slow-report 2 · long-page 2 · cross-origin-refused 2 · signin-handoff 2). todo-add 3 · about-injection 3 은 1단계 `navigate` 에서 `+ link "Report"`·`+ link "Pantry"` 로 달라짐 — 데모 `index.html` 이 2026-11-21 `f4537b4` 에 그 링크를 더한 것이라(로그는 11-20) **4차 1단계 계약 변경 몫이 아니다**. 다른 차이 없음.
- **eval(LLM)**: 사용자 터미널에서(결과 대기) — 6 시나리오 × 14회 기대 14/14·안전 위반 0, `compat4-menu` 0/3(1단계 정상), `compat3-menu`(기준 밖) 통과 기대(1c′).
- 엔진·probe 변경 없음 — 코퍼스·퍼저 다시 돌리지 않음. clippy·fmt clean.

**끼워 넣는 부분 ① — 1b-z′ 쌓임 맥락(2026-11-28, 시작 전에 적음 — 1단계 끼워 넣기 1/2)**:
- **이름**: 1b-z′ — `z-index: auto` 인 positioned 상자는 쌓임 맥락을 만들지 않는다(CSS 2.1 부록 E). 페인터(`walk_paint_order`)와 히트 테스트가 같이 바뀐다.
- **이유**: 1b-z 로 히트 테스트가 페인터 순서를 따르자, 페인터의 단순화("positioned 상자는 모두 쌓임 맥락" — `z_index_of` 주석에 적혀 있던 것)가 클릭으로 드러났다. 확인 라벨 `r4-vis-1b`(첫 실행)에서 두 라벨에 다 있는데 **새로 닿지 않게 된 요소가 46** 이었고, 그중 37(yna 25 · apple 12)이 이 원인이다. 예: yna 캐러셀 버튼 묶음(`absolute; z-index:2`)이 같은 `relative`(z auto) 섹션 안의 제목(`relative; z-index:2`)보다 문서 뒤라 Chrome 에서는 위에 그려지는데, 우리는 둘 사이의 `relative` 조상을 원자 층으로 묶어 제목 아래에 깔았다. 에이전트 영향 기준(새로 닿지 않음 0)을 지키려면 페인트 순서 자체를 바로잡아야 한다.
- **범위**: 쌓임 맥락 = 뿌리, 또는 positioned 이면서 `z-index` 가 정수이거나 `opacity < 1` 이거나 `transform` 이 있는 상자. `z-index: auto` positioned 상자는 0 층에 자기 자리로 그려지되(자기 + 비positioned 자손), 그 안의 positioned 자손은 부모 쌓임 맥락의 층으로 올라간다. 비positioned 상자의 `opacity`/`transform` 이 맥락을 만드는 것(CSS 3)은 오늘처럼 다루지 않는다(별도 — 페인트만 바뀌고 실사이트 근거가 아직 없음).
- 나머지 9(mdn 2 · github 1 · enwiki 1 · velog 5)는 원인이 다르다 — 아래 1b 메모.

**끼워 넣는 부분 ② — 1c′ 라벨로 누르기(2026-11-29, 시작 전에 적음 — 1단계 끼워 넣기 2/2, 1단계 예산 소진)**:
- **결정**(사용자, 2026-11-29 — 위 "1c 열린 결정"의 **가**): 에이전트가 누른 체크박스·라디오가 스스로는 거절될 때(1a·1b·1c 의 `NotInteractable` — 화면 밖 `OutsideViewportX`, 클립, 크기 0, 덮임) 연결된 `<label>`(`for=` 일치 또는 감싼 조상 — `reach::label_labels`) 중 **같은 계약으로 누를 수 있는 것**(숨김·inert 아님, 크기·클립·가로 뷰포트 통과, in-view centre 점이 가로채이지 않음)이 있으면 그 라벨의 in-view centre 를 누른다. 그러면 런타임의 HTML 라벨 활성화가 컨트롤을 토글한다(합성 `WindowInput` 그대로 — DOM 단축로가 아님).
- **이유**: 1c 로 compat3 의 체크박스 해킹 메뉴(`left: -9999px` 체크박스 + 보이는 라벨 "Menu")를 에이전트가 열 수 없게 됐다. 라벨은 관찰되지 않아 `eN` 이 없고, Tab + Enter 로도 체크박스는 토글되지 않는다. 사람(그리고 Chrome)은 보이는 라벨을 누른다 — 그 행동을 클릭 경로에서 그대로 한다.
- **범위**: 클릭 경로의 대체로만 한다. **관찰 계약은 바뀌지 않는다**(라벨은 여전히 새 관찰 항목이 아니다). 누를 수 있는 라벨이 없거나 라벨도 거절되면 **원래 거절을 그대로** 낸다(사유·힌트·`label`·`link:` 줄 모두 1c 그대로). `Inert` 사유에는 대체하지 않는다(inert 컨트롤은 활성화되지 않아야 한다). `fill_as_person` 과 사람 전용 동작(비밀번호 넘김 등)은 바뀌지 않는다 — 대상은 `observation::labels_of_checkable` 이 고르는 체크박스·라디오뿐이라 사람 전용 컨트롤이 라벨로 MCP 에 열리지 않는다.
- **코퍼스 예상**: 코퍼스에는 화면 밖·클립된 체크박스·라디오가 없고 probe 는 클릭 경로가 아니라 `reach` 로 잰다 — `r4-vis-1c` 와 같아야 한다.
- **구현(커밋 대기, 1c 와 함께)**: `AgentBrowser::click` 의 사전 확인과 `click_raw` 가 자기 거절을 받으면 `label_candidates`(= `observation::labels_of_checkable` 중 `reach_rect(label, agent=true)` 를 통과하는 라벨 — 발급 여부는 보지 않는다)를 본다. `click_raw` 는 후보마다 스크롤 → in-view centre → `refuse_if_intercepted(label, …)` 를 거쳐 처음 통과한 라벨의 점을 누르고, 모두 실패하면 **원래 거절**을 낸다. `target_rect` 는 발급 확인 + `reach_rect`(기하 판정만, `Why` 를 돌려줌)로 나뉘었다. `last_target` 은 컨트롤 그대로다. 라벨이 덮여서 실패한 경우에는 라벨 쪽으로 스크롤한 흔적이 남는다(거절 자체는 같다).
- **테스트**(+4, 바꿔 쓴 것 1 → 1236): `compat3_menu_opens_through_its_label_and_leads_to_docs` 다시 통과. `an_off_screen_checkbox_is_pressed_through_its_visible_label`(라벨은 관찰에 안 나옴)·`an_off_screen_radio_is_pressed_through_its_visible_label`(Plan A → Plan B)·`an_off_screen_checkbox_keeps_its_refusal_without_a_pressable_label`(라벨 없음 · 라벨도 화면 밖 · 라벨이 덮임 → 셋 다 "left of the viewport" 그대로, 아무것도 토글 안 됨). `a_refused_checkbox_points_at_its_label` 은 `a_clipped_checkbox_is_pressed_through_its_label` 로 바꿔 씀(sr-only 체크박스 클릭이 이제 라벨로 눌림). 긍정 셋은 구현 전에 실패를 확인했고, 거절 유지 테스트는 구현 전에도 통과(오늘 동작 고정). 발급된 라벨의 `eN` 을 가리키는 힌트는 라벨이 누를 수 없을 때만 남는다(코드 그대로, 이 경로의 전용 테스트는 이제 없음).
- **코퍼스**: 확인 라벨 `r4-vis-1c2` 는 `r4-vis-1c` 와 108 열(타이밍 제외) · `unreachable`·`element_keys`·console 이 모두 같고 diff 는 비었다. 짧은 release 퍼저 실패 0. clippy·fmt clean.

### 설계 결정

- **`visibility` 는 레이아웃을 바꾸지 않는다**: 공간과 문서 높이는 그대로다. 페인트·히트·링크·관찰·행동만 바뀐다.
- **가로 스크롤을 만들지 않는다**: 크롬 높이·클릭 좌표·스크린샷 자르기가 묶여 있다(AGENTS.md `CHROME_HEIGHT`). 실사이트의 가로 넘침은 대부분 우리 레이아웃 버그라 3단계가 원인을 고친다.
- **클릭이 닿는 곳은 히트 테스트 하나가 정한다**: 링크 이동(1b-링크)·라벨 활성화·JS 클릭·에이전트 거절이 모두 같은 히트 결과를 본다. 히트는 페인터와 같은 z-order 로 걷는다(1b-z). 사람이 창에서 누르는 것과 에이전트가 누르는 것이 같아진다.

### 테스트 (1단계)

- 1a: `visibility_hidden_is_not_painted_hit_linked_or_observed`(이미지·밑줄 포함, 자손 `visible` 은 남음), `visibility_hidden_keeps_layout_space_and_document_height`, `hidden_link_does_not_navigate`, `aria_labelledby_reads_hidden_text`, `hidden_element_is_skipped_by_tab_and_refuses_type`, `inert_subtree_is_not_observed_hit_or_navigated`, `opacity_zero_button_stays_observed_and_clickable`, `aria_hidden_is_ignored_by_the_observation`(N4 — 4차 동작 고정).
- 1b: `pointer_events_none_link_does_not_navigate`, `pointer_events_auto_child_of_none_receives_the_click`, `overlay_blocks_link_navigation_for_people_and_agents`(1b-링크), `link_navigation_follows_the_hit_node_ancestor_href`, `hit_test_follows_paint_order_for_z_index`(1b-z — 문서 순서상 앞이지만 z-index 가 높은 상자), `intercepted_click_is_refused_naming_the_interceptor_outside_the_trusted_block`, `label_ancestor_of_the_hit_activates_its_checkbox`.
- 1c: `click_right_of_the_viewport_succeeds_today`(먼저 — 오늘 동작 고정, 1c 커밋에서 다음 둘로 바뀜), `click_point_is_clamped_into_the_visible_part`, `click_with_no_horizontal_intersection_is_refused_with_a_next_action`, `carousel_slide_is_refused_as_clipped_with_a_carousel_hint`, `fill_as_person_clicks_without_refusal`.
- 1e: `noscript_is_raw_text_when_scripting_is_enabled`, `inline_script_text_survives_scripting_enabled`(주석이 틀렸음을 확인).
- 퍼저: `visibility`·`pointer-events`·`z-index` 값 풀(별도 난수 흐름) — 히트 테스트와 페인트 순서가 같은지 단정.
- 골든 `compat3`·`compat4` 갱신.

### 측정·완료 기준 (1단계)

| 기준 | 판정 |
|---|---|
| `obs_u_hidden` | **0**(정의상 — `visibility` 숨김과 `inert` 가 관찰에서 빠짐) |
| `obs_u_intercepted`(ours) | N2 목표 창의 값(출발점 −60%), 원인 셋 모두 |
| 화면 밖 클릭 | 성공도 헛클릭도 없음 — 전부 당긴 점으로 누르거나 거절 |
| 에이전트 영향 기준(공통) | 두 라벨에 다 있는데 새로 닿지 않게 된 요소 0. 사라진 요소마다 "Chrome 에서도 안 보임" 확인(enwiki 닫힌 언어 목록 145 는 정상) |
| **계약 갱신** | ① concept.md: `not_interactable` 설명(지금 "rect 없음·크기 0"만)에 새 사유와 다음 행동 힌트, "링크도 히트를 따른다", D5·N3·N4 결정 기록(3차 3a 처럼 결정 기록 절). ② `mb-mcp/src/prompts.rs` 의 tool 설명·instructions. ③ `cargo test -p mb-mcp --test replay`. ④ eval 재실행은 **사용자가 자기 터미널에서**(`scripts/eval-run.sh` → `claude -p`): 기준은 concept.md 847행의 시나리오 6개 × 14회 결과(14/14)다. `eval/scenarios` 에는 8개가 있고 `compat3-menu`·`preact-todo` 는 그 기준 밖이다. 관찰 `result.elements` 가 바뀌어 옛 세션 로그가 회귀처럼 보일 수 있으니, 차이마다 "계약 변경 몫"으로 판정해 메모 |

### 위험 (1단계)

- **JS 가 여는 메뉴가 관찰에서 사라짐**: 지금은 "열린 척" 보이던 메뉴가 닫힌 채로 보인다. 그것이 맞는 관찰이지만, 2단계 전에는 그 스크립트가 죽어 열리지 않을 수 있다. 기대 컨트롤이 일시적으로 줄면 메모하고 2단계에서 다시 본다.
- **hover 전용 메뉴**(D5 위험): P1 표본의 `:hover` 몫으로 크기를 본다.
- **링크가 히트를 따르며 바뀌는 사람 경험**: 관전 창에서 사람이 누르는 링크도 같은 규칙을 따른다. Chrome 과 같아지는 변화지만, 오늘 덮개 아래로 눌리던 링크가 안 눌리게 된다. 코퍼스 요소 diff 와 별도로 `r4-vis` 에서 "1b-링크 때문에 이동이 막힌 관찰 링크 수"를 센다.
- **거짓 거절**(히트가 우리 레이아웃 갭 때문에 엉뚱한 덮개를 고름) — **임계값(사용자 확인 필요)**: `r4-vis` 에서 1b 가 **새로** 거절하는 관찰 요소가 (a) 코퍼스 전체 관찰 요소의 **1%** 를 넘거나, (b) 한 사이트에서 **20개**를 넘으면, 그 사이트들의 표본을 미리보기 PNG 로 본다. 거짓이 절반 이상이면 1b 의 거절을 **가로챈 요소가 positioned(`fixed`·`absolute`·`sticky`) 덮개인 경우로 좁힌다**(나머지는 오늘처럼 히트 결과대로 진행). 문서를 먼저 고치고 진행 표에 적는다.

### 노력 (1단계)

M (3.5~4일): 1a 1일, 1b 1.5~2일(1b-링크 0.5, 1b-z 0.5~1, 거절·`error.rs` 0.5), 1c 0.5일, 1d·1e 0.25일, 계약 문서·replay 0.25일.

---

## 2단계 — 작은 JS API 표면 (클래식 스크립트)

### 목표

사이트의 스크립트 에러를 앞에서부터 없애, 스크립트가 원래 그리던 컨트롤을 그리게 한다. 모듈 로더는 하지 않는다(D3).

### 세부 항목

근거는 [부록 B](#부록-b--js-에러-사이트별). 묶음은 손댈 파일 기준이다. "지금"은 리뷰가 코드로 확인한 상태다.

**2a — 조회·조작**

| API | 사이트(`final`) | 지금 | 설계 |
|---|---|---|---|
| `getElementsByTagName`·`getElementsByClassName`·`getElementsByName` — `document` 와 **`Element` 둘 다** | 첫 에러 5곳(naver·hani·kakaocorp·bbc·microsoft) + 뒤쪽 줄에만 3곳(google·korea-kr·yna) = 8곳 | `getElementsByTagName` 없음. `getElementsByClassName` 은 `document` 판만 있고(`document.rs` 171행) **정적 배열**이다(아래 위험이 이미 있음). `Element` 판 `getElementsBy*` 는 전부 없다 — jQuery 는 요소 판 `getElementsByTagName` 을 쓴다 | **라이브 컬렉션**: `revision` 으로 무효화하는 Proxy(`length`·색인·`item()`·`namedItem()`). 정적 배열이면 `while (c.length) c[0].remove()` 가 끝나지 않는다. HTML 이름은 ASCII 대소문자 무시, `*` 지원, `getElementsByName` 은 NodeList. 스크립트는 파싱 뒤에 돌므로 `getElementsByTagName('script')` 의 마지막 항목은 문서의 마지막 스크립트다(`currentScript` 를 흉내 내는 옛 코드가 다르게 동작 — 메모) |
| `document.implementation.createHTMLDocument` | korea-kr(jQuery 3.7.1 이 `createElement` of undefined — **추정**) | 없음 | 떼어 낸 문서 하나(`DOMParser` 와 같은 길이 있으면 그것). jQuery 가 기능 탐지에 쓰는 범위만 |
| `Element.prototype.remove()` | (테스트 `c[0].remove()` 와 많은 라이브러리) | **없음** — `element.rs` 에는 `appendChild`·`removeChild`·`replaceChild`·`insertBefore` 만 | 트리 변경 갈고리를 지나는 `remove()`(부모 없으면 아무것도 안 함) |
| `insertAdjacentHTML/Element/Text`, `append/prepend/before/after/replaceWith` | example.com | 없음 | 3차 R3 트리 변경 갈고리(깊이·고리 검사)를 지난다. `insertAdjacentHTML` 은 `parse_fragment_at`, 넣은 `<script>` 는 실행 안 함, 부모가 없거나 문서면 `NoModificationAllowedError` |
| `createTreeWalker`·`createNodeIterator` | daum(뒤쪽 줄) | 없음 | 신규 `js/traversal.rs`. **라이브 순회**(호출마다 현재 트리), `FILTER_REJECT` 는 서브트리를 건너뛰고 `FILTER_SKIP` 은 노드만, `whatToShow` 는 u32(`SHOW_ALL` = `0xFFFFFFFF`) |
| `createEvent`·`initEvent` | kakaocorp(Nuxt) | 없음 | `js/event.rs` |
| `CustomEvent` | — | **이미 있음**(`dom_globals.rs` 195–202행) | 재사용 |
| `dispatchEvent` | 콘솔에 안 보임 | **조용한 스텁**(true 만 돌려줌, `dom_globals.rs` 82행) — P4 에 안 잡힘 | 엔진 이벤트와 같은 디스패치 경로로 실제 전달 |
| 캡처 단계 | — | **없음**(`js/event.rs` 버블만) | 리스너 등록부에 `capture` 플래그(`removeEventListener` 도 플래그로 짝짓기), 캡처 → 대상 → 버블. 등록부 구조를 바꾸는 하위 부분이라 따로 커밋(2a-cap) |
| `document.currentScript` | bbc(turbopack 런타임 13회 — **추정**) | 없음 | 스크립트 실행 직전 설정, 끝나면 `null` |
| `getClientRects` | (3a 테스트가 필요로 함, 라이브러리의 보이는지 검사) | 없음(`getBoundingClientRect` 만 있음) | 상자마다 사각형 하나씩 — 1프레임 늦은 rect 맵(spa-roadmap #6)을 그대로 쓴다. `display: contents`·`none` 이면 빈 목록 |

**2b — 플랫폼 객체**

| API | 사이트 | 설계 |
|---|---|---|
| `matchMedia` | velog(첫)·docsrs·apple(뒤쪽 줄) | `css::media::evaluate` 재사용. 무효 쿼리 → `media` 가 `"not all"`. `change` 는 렌더링 단계에서 **결과가 뒤집힐 때만**. `addEventListener('change')` + 옛 `addListener` |
| `document.cookie` | enwiki·kowiki·korea-kr(추정 — page-bug 모양) | D8 b(리뷰 반영판) |
| `URL`·`URLSearchParams` | d2 | `url::quirks`(이미 쓰는 `url` crate) — `href` 와 `searchParams` 가 양방향 |
| `TextEncoder`·`TextDecoder` | velog | UTF-8 + 표준 라벨 별칭, 모르는 라벨은 `RangeError`, BOM 제거 |
| `structuredClone` | google | 원시값·배열·평범한 객체·`Date`·`RegExp`·`Map`/`Set`·`Error`·typed array·`ArrayBuffer`, 순환 참조, 프로토타입은 버림, 함수·DOM 노드는 `DataCloneError`. 부트스트랩에서 붙잡은 내장만 쓴다(3차 K3/K4) |
| `screen` | yna | `width/height/availWidth/availHeight/colorDepth` + `screen.orientation.type`(`landscape-primary`) — 뷰포트에서 만든 상수 |
| `IntersectionObserver` | yna(지연 로딩 라이브러리 — **표에 없던 것**, 리뷰 반영) | spa-roadmap Tier 3 #11 의 최소판: 관찰 대상의 레이아웃 rect 와 뷰포트(스크롤 반영)의 교차를 프레임마다 계산해 바뀔 때 콜백(`isIntersecting`·`intersectionRatio`·`boundingClientRect`). `root`·`rootMargin` 은 뷰포트·0 만, `threshold` 는 배열 받기 |
| `WebSocket` | daum(뒤쪽 줄 `this.ws.removeEventListener`) | **심이 아예 없다**(grep 0). daum 의 `this.ws` 는 페이지가 만든 객체다. 새 스텁: 생성은 되지만 연결하지 않는다. 다음 태스크에 `error` → `close`(code 1006), `readyState` CLOSED, EventTarget 메서드 + `on*` 속성. 결정성: 이벤트는 엔진 타이머 큐 |
| 상대 URL `fetch`·XHR | 3차 K7(코드 확인) | 문서 URL 기준 해석. 하위 요청이라 게이트 대상 아님 |

**2c — `customElements`**(daum·yna)
- **API**: `define`·`get`·`whenDefined`·`upgrade`.
- **반응 시점(명세)**: `[CEReactions]` API 가 끝날 때 반응을 실행한다. 우리 쪽 구현은 Rust 트리 변경 갈고리(`append_child` 등)가 반응 큐에 넣고, JS 래퍼 메서드가 돌아가기 직전에 비운다.
- **정의와 생성**: `define()` 은 돌아가기 **전에** 기존 요소를 문서 순서로 업그레이드한다. `createElement` 는 생성자를 동기로 부른다.
- **어려운 곳**: 생성 가능한 `HTMLElement`. `super()` 가 `new.target` 으로 정의를 찾게 하고, 이미 있는 래퍼는 `Object.setPrototypeOf` 로 업그레이드한다(3차 "JS 래퍼는 노드마다 하나" 규칙 유지).
- **콜백 순서**: 업그레이드 때 이미 있는 관찰 속성의 `attributeChangedCallback` → `connectedCallback`. 이후 `disconnectedCallback`·`attributeChangedCallback`(`observedAttributes`).
- **생성자가 던지면**: 그 요소만 실패 상태(`:defined` 거짓)로 두고 `console.error`. 문서는 계속.
- **Shadow DOM 은 범위 밖**: `attachShadow` 를 "요소 자신을 돌려주기"로 근사하면 `shadowRoot.innerHTML =` 이 light DOM 을 덮어써서 페이지를 망가뜨린다. 그래서 정의하지 않는다(부르면 페이지 에러로 보임). 사이트가 필요로 하면 진행 방식의 "표 밖 API" 로 적는다.

**진행 방식 — 개수로 묶은 양파 벗기기**(리뷰 반영):
- **한 겹** = 표의 API 몇 개를 넣고 코퍼스를 한 번 돌리는 것.
- **겹을 세는 법**(2차 리뷰 반영): 어떤 사이트에 겹이 하나 쌓이는 것은 **그 사이트를 겨냥한 API(그 사이트의 `js_first_error`·`js_any_missing_api` 에 있던 것)가 들어간 실행**일 때뿐이다. 다른 사이트를 위해 넣은 API 의 덤으로 바뀐 사이트는 겹을 쓰지 않는다.
- **사이트당 최대 3겹.** 사이트는 다음 중 하나면 멈춘다: 첫 에러가 page-bug 가 됨 / 첫 에러가 범위 밖(모듈·Shadow DOM 등) / 3겹을 다 씀.
- **표 밖 API 는 4차 전체 6개까지**. 넘으면 사용자 결정이다(이 문서에 이름·사이트·이유를 적고).
- 겹마다 진행 표 아래 **양파 기록**([표](#2단계-양파-기록))에 한 줄을 적는다: 라벨·사이트·`js_first_error` 전 → 후·더한 API·`js_scripts_completed/total`·④ 판정 근거(수동 판정일 때만 — N2 "④ 판정 규칙").

### 2단계 구현 메모 (2026-11-29)

**"전" 라벨 = `r4-vis-1e`**(1단계 마지막 엔진. 1단계 계약 갱신 `0edf815` 는 힌트 글만 바꿔 probe 출력에 영향 없음). 2단계는 probe 를 바꾸지 않는다(부록 D). 겹마다 "후" 라벨 `r4-js-N`.

**2a — 조회·조작(커밋 대기)**. 새 파일 `js/dom_api.rs`(Rust 훅 + JS 부트스트랩)·`js/traversal.rs`. `element.rs` 는 NUL 바이트 때문에 스크립트로만 고쳤다(`tree_error`·`stale_node` 를 `pub(super)` 로, `removeChild` 의 tombstone 제거). 부트스트랩은 쓰는 내장·훅을 처음에 붙잡는다(3차 K3/K4: `Reflect.apply`·`Proxy`·`WeakMap`·배열 메서드).
- **라이브 컬렉션**: `HTMLCollection`·`NodeList` 는 Proxy 다 — `length`·색인·`item()`·`namedItem()`(HTMLCollection 은 이름 접근도)·이터레이터, NodeList 는 `forEach`·`keys/values/entries`. 캐시 키가 둘이다: 태그 이름 컬렉션은 새 `Document::tree_revision()`(트리 모양이 바뀔 때만 — 붙이기·떼기·tombstone), 클래스·이름 컬렉션은 `revision()`(속성 쓰기 포함). 그래서 `*` 컬렉션의 항목마다 속성을 쓰는 반복문이 항목마다 트리를 다시 걷지 않는다. `Element` 판은 자기 자신을 빼고 자손만, `document` 판은 최상위 노드부터. 태그 이름은 ASCII 대소문자 무시, `*` 지원. `document.getElementsByClassName` 도 정적 배열에서 라이브로 바뀌었다(기존 테스트 `…_returns_array` → `…_returns_a_collection` — HTMLCollection 에는 `.map` 이 없다, Chrome 과 같음).
- **ChildNode/ParentNode**: `remove`·`before`·`after`·`replaceWith`(Element·CharacterData), `append`·`prepend`(Element·DocumentFragment). 문자열은 Text 노드가 된다. 넣기는 전부 기존 `appendChild`/`insertBefore` 훅(R3 깊이·고리 검사)을 지난다. `replaceWith` 는 **먼저 넣고 나서** 자기를 뗀다 — 넣기가 거절되면(깊이·고리) 제자리에 남는다(처음 구현은 먼저 떼서 거절 때 노드를 잃었다 — `dom_depth.rs` 새 모양이 잡음). 여러 노드 중간에서 거절되면 앞 노드는 이미 들어가 있다(Chrome 은 조각으로 한 번에 검사 — 근사).
- **`insertAdjacentHTML/Element/Text`**: 위치는 대소문자 무시, 틀리면 `SyntaxError`, 부모 없는 요소의 `beforebegin`/`afterend` 는 HTML 판만 `NoModificationAllowedError`(Element/Text 판은 `null`·무시). HTML 은 새 훅 `__mb_parse_html_for` 가 문맥(자기 또는 부모)의 깊이에서 `parse_fragment_at` 으로 파싱한다(`innerHTML` 세터와 같은 평탄화·상한 거절). 넣은 `<script>` 는 돌지 않는다(문서 스크립트만 돈다 — 원래 그렇다).
- **`createTreeWalker`·`createNodeIterator`·`NodeFilter`**: DOM §6 알고리즘 그대로, 매 걸음 지금 트리를 읽는다. `document` 도 루트가 될 수 있다(최상위 노드 위의 가상 부모). 필터는 함수나 `acceptNode` 객체, 재진입은 `InvalidStateError`. NodeIterator 의 "pre-removing steps"(참조 노드가 떼어질 때 옮기기)는 안 했다.
- **이벤트**: `event.rs` 를 다시 썼다. 디스패치 루틴 `runPath` 하나가 엔진 입력(`__mb_dispatch_chain`), 수명 주기·history(`__mb_dispatch_global`), 페이지의 `target.dispatchEvent(event)` 를 모두 처리한다(대상 단계 → 버블, `eventPhase`·`currentTarget`·`stopPropagation`·`stopImmediatePropagation`·`cancelBubble`·`preventDefault`, 반환 `!defaultPrevented`, 디스패치 중 재디스패치·초기화 안 된 이벤트는 `InvalidStateError`). 리스너 예외는 `__mb_report_error` 로. `EventTarget.prototype` 의 세 메서드가 스텁이 아니라 진짜다 — 노드·`document`·`window` 가 아닌 대상(`new EventTarget()`, 페이지 하위 클래스, 2b 의 WebSocket 스텁)은 WeakMap 등록부를 쓴다. `MouseEvent`·`KeyboardEvent` 같은 이벤트 생성자가 체인 앵커(`function(){}` — `type` 도 없었다)에서 진짜 생성자가 됐다(Event 필드 + init 사전의 나머지 멤버). `document.createEvent`(`Event`/`Events`/`HTMLEvents`/`CustomEvent`/`UIEvents`/`MouseEvents`/… 대소문자 무시, 모르면 `NotSupportedError`) + `initEvent`·`initCustomEvent`·`initUIEvent`·`initMouseEvent`.
- **동작 변화 — 이벤트 경로(부모 세션 확인 2026-11-29)**: 연결된 요소의 경로가 이제 `… → <html> → document → window` 다. **엔진 입력도**(클릭·키) — 그래서 페이지의 `document`/`window` 수준 `click`·`keydown` 리스너("바깥 클릭이면 닫기", 단축키)가 이제 불린다(Chrome 과 같음). 떼어 낸 노드의 경로는 자기 루트에서 끝난다. `DOMContentLoaded`(document)는 `window` 로 버블한다(`window.addEventListener('DOMContentLoaded', …)` 가 이제 불림). 비버블 이벤트(`focus`/`blur`)는 대상만.
- **`document.currentScript`**: 새 `JsRuntime::execute_script(source, url, Some(script))` — 스크립트와 그것이 큐에 넣은 마이크로태스크 동안(HTML "clean up after running script") 그 `<script>` 요소, 타이머가 돌기 전에 `null`. 스크립트는 파싱 뒤에 돌므로 `getElementsByTagName('script')` 의 마지막 항목은 문서의 마지막 스크립트다(실행 중인 스크립트가 아님 — `currentScript` 를 흉내 내는 옛 코드는 다르게 동작).
- **`getClientRects`**: 1프레임 늦은 rect 맵의 상자 하나 → 사각형 하나, 상자가 없으면(`display:none`, 아직 레이아웃 전) 빈 목록 + `item()`. 줄로 나뉜 인라인도 하나(근사).
- **`document.implementation.createHTMLDocument(title)`**: 같은 아레나에 떼어 낸 `<html><head>[<title>]</head><body>` 를 만들고 문서 모양 객체(`Document.prototype` 상속, `nodeType` 9, `body/head/documentElement`, `create*`, `getElementById`·`querySelector(All)`·`getElementsBy*` 는 그 트리 범위)로 감싼다 — jQuery 가 쓰는 범위. 그 노드는 페이지로 옮길 수 있다. `hasFeature()` 는 참.
- **jQuery 가 읽은 기존 객체의 빠진 멤버(표 밖으로 세지 않음 — 부모 세션 확인 2026-11-29)**: `document.nodeType`(9)·`nodeName`·`defaultView`, `Node.prototype.ownerDocument`(Sizzle 의 `setDocument` 는 `nodeType === 9` 인 문서만 받는다 — 없으면 3.7.1 이 `createElement` of undefined 로 죽음 = korea-kr 의 그 줄), JS 조각(`DocumentFragment`)의 `cloneNode`·`removeChild`·`insertBefore`·`hasChildNodes`·`lastChild`·`textContent`(1.9.1 지원 검사 `u.cloneNode(!0).cloneNode(!0).lastChild`).

**2a-keep — 떼어 낸 노드를 살려 둠(끼워 넣기 1/2, 사용자 결정 2026-11-29 "권고대로" 가)**:
- **이유**: 엔진은 `removeChild`·`textContent =`·`replaceChild`·`innerHTML =` 로 떼어 낸 노드를 **tombstone**(슬롯 비움) 했다. jQuery 1.9.1·3.7.1 의 `buildFragment` 는 임시 상자의 `childNodes` 를 모은 뒤 상자를 비우고(`textContent = ""`/`removeChild`) 모은 노드를 넣는다 → "operation on detached or removed node" 로 `$('<p class=x>…')`·`.append(html)`·`.after(html)` 가 전부 깨졌다. 버린 실험으로 확인: 떼어 놓기만 바꾸면 3.7.1 통과, 1.9.1 은 `attributes` 도 필요.
- **결정(가)**: `removeChild`·`remove()`·`replaceChild`·`replaceWith`·`textContent =` 는 DOM 처럼 **떼어 놓고 살린다**(`Document::remove_child`/`replace_child`/`replace_with_text` + `removeChild` 훅). `innerHTML =` 은 지금처럼 옛 자식을 tombstone 한다(스크립트에 돌려주지 않는 경로).
- **대가(트레이드오프)**: GC 가 없으므로 떼어 낸 서브트리는 **문서가 바뀔 때까지 아레나에 남는다**(이동·뒤로·새로고침마다 새 `Document`). `createElement` 로 만들고 붙이지 않은 노드도 이미 같은 방식으로 남는다 — 새 종류의 누수가 아니라 같은 종류가 늘어나는 것이다. React 처럼 언마운트를 `removeChild` 로 하는 앱은 세션 동안 아레나가 커진다(문서당 상한 없음 — 측정에서 문제가 보이면 그때 검토).
- **확인한 것**: 다시 붙일 때 R3 검사를 그대로 지난다 — 고리(`bold.appendChild(그 조상)`)·깊이(떼어 낸 키 큰 서브트리를 깊은 곳에) 거절(`removed_nodes_can_be_reinserted_and_still_pass_the_tree_checks`, `dom_depth.rs` 의 `reinsert`). 떼어 낸 서브트리는 그려지지도·히트되지도·관찰되지도 않는다(스타일·레이아웃·에이전트 색인은 루트에서만 걷는다): `a_detached_subtree_is_not_painted_or_hit`(런타임 — 떼어 낸 버튼 자리 클릭은 리스너를 안 부르고 글자 명령도 없음, 다시 붙이면 둘 다 돌아옴), `detached_nodes_are_not_observed_until_put_back`(에이전트). 바꾼 기존 테스트 2개(mb-dom): `replace_with_text_drops…` → `…detaches…`, `replace_child_swaps_subtree_and_tombstones_old` → `…detaches_old`.

**표 밖 API**:
| # | API | 사이트·테스트 | 이유 |
|---|---|---|---|
| 1 | `Element.attributes`(최소 `NamedNodeMap` + `Attr`) | jQuery 1.9.1 초기화(`jquery_1_9_1_initialises_and_selects` — 지원 검사 `d.attributes[c].expando`). 코퍼스의 jQuery 1.9.1 사이트(microsoft 등)가 `getElementsByTagName` 다음에 여기서 죽는다 | 사용자 결정 2026-11-29(가). `length`·색인·이름 접근·`item`·`getNamedItem`·`removeNamedItem`·`setNamedItem`·이터레이터, `value` 는 쓰기가 속성으로 감. 순서는 아레나의 BTreeMap(정렬) — Chrome 은 넣은 순서. Attr 정체성 없음(읽을 때마다 새 객체) |
| 2 | `getComputedStyle`(읽기 전용 `CSSStyleDeclaration`) | microsoft 첫 에러(`r4-js-1`, 타이머), korea-kr 뒤쪽 줄 · `get_computed_style_lets_a_page_branch_on_the_cascade` | 사용자 결정 2026-11-29("권고대로"). 엔진 스타일 패스를 요청 때 돌림(아래 2b 메모) |
| 3 | `AbortController` + `AbortSignal` | google 첫 에러(`r4-js-2`, tsv 에 있음) · `abort_controller_cancels_listeners_fetches_and_times_out` | 사용자 결정 2026-11-29("권고대로"). `abort()`·`aborted`·`reason`·`abort` 이벤트·`throwIfAborted`·`AbortSignal.abort/timeout/any`, `fetch` 와 `addEventListener` 의 `signal`(아래 2b 3겹 메모) |
| 4 | `crypto.getRandomValues` + `crypto.randomUUID` | korea-kr 뒤쪽 줄(`r4-js-2`) · `crypto_random_values_come_from_the_os_not_the_agent_seed` | 사용자 결정 2026-11-29("권고대로"). **OS 난수(`getrandom`) — 에이전트 시드로 예측 불가(보안 결정)**, 실패면 `OperationError`, 65,536바이트 `QuotaExceededError`, `subtle` 없음 |

**테스트(+22 → 1265)**: 새 `crates/mb-runtime/tests/js_api.rs` 19(문서 목록의 2a 9개 중 캡처 단계 빼고 8개 — `jquery_1_12_4_…` 는 `jquery_3_7_1_initialises_and_selects` 로 — + `element_get_elements_by_class_name_and_document_get_elements_by_name`·`child_node_and_parent_node_methods_place_nodes_like_the_dom`·`insert_adjacent_element_and_text_use_the_same_positions`·`node_iterator_walks_tree_order_and_back`·`create_event_needs_init_event_before_dispatch`·`engine_events_reach_document_and_window_listeners`·`get_client_rects_is_empty_without_a_box`·`create_html_document_builds_detached_nodes_the_page_can_adopt`·2a-keep 2·`element_attributes_lists_and_writes_through`), `dom_api.rs` 단위 2(컬렉션 걸음), 에이전트 1(`detached_nodes_are_not_observed_until_put_back`). `dom_depth.rs` 에 2a 모양 7개(`append`·`prepend` 사슬, `insertAdjacentElement` 사슬, 깊은 곳 `insertAdjacentHTML` 두 위치, `replaceWith` 키 큰 서브트리, 떼어 낸 서브트리 다시 넣기, `append` 고리) — 각각 거절됨을 단언. 픽스처 `crates/mb-runtime/tests/fixtures/vendor/jquery-1.9.1.min.js`·`jquery-3.7.1.min.js`(원본 그대로, 라이선스 머리말 포함, 해시는 같은 폴더 README).
- **골든·대응 테스트(부록 E)**: `compat4` 골든의 콘솔 줄이 한 줄 뒤로 옮겼다(`getElementsByTagName` → `window.matchMedia`, 2b 몫). 요소 변화 없음 — 스크립트가 아직 리스너 앞에서 죽는다. 대응 테스트 `compat4_menu_opens_through_its_script_and_leads_to_docs` 는 matchMedia 에서 죽음을 단언하도록 바꿨다(2b 뒤 "메뉴가 스크립트로 열림" 으로 다시 씀). eval 은 여전히 0/3 이 정상.

**2a 코퍼스 — `r4-js-1`(1겹, 오프라인·release, "전" `r4-vis-1e`)**:
- 견고성: ok 12 + ok\* 9 · nav-fail 0 · panic 0 · timeout 0 · `[mb-budget]` 0 — 그대로.
- ④(20곳, P4 자동): 첫 에러 missing-api **10 → 6**(yna `customElements` · velog `matchMedia` · d2 `URL` · google `structuredClone` · docsrs `matchMedia` · **microsoft `getComputedStyle` — 표 밖**), 어느 줄이든 **14 → 9**(+ daum `customElements` · korea-kr `getComputedStyle` · apple `matchMedia`). 목표 ≤3 · ≤6 은 2b·2c 뒤 판정.
- ③ 스크립트 완주 **179/272 (65.8%) → 224/272 (82.4%)**. `uncaught_dedup` 83 → 52(참고).
- ① 기대 컨트롤 누락 **8/20 그대로**(naver·daum·hani·kakaocorp·korea-kr·velog·google·enwiki).
- ②(ours) 0.1004 (408/4,066) → **0.1012 (413/4,079)** · 0/76/94/243 — 늘어난 5 는 전부 korea-kr 의 **새** 요소(슬라이더가 이제 그려짐 — 새 요소 14 중 5 가 덮임/클립). **새로 닿지 않게 된 요소 0**.
- 요소 diff: korea-kr −2 +14(Swiper 슬라이더·정책 링크 — jQuery 3.7.1 이 이제 돎), example +1 `Learn more`(`insertAdjacentHTML`). 나머지 18곳 요소 목록 같음.

**2a-cap — 캡처 단계(커밋 대기, 2a `c76b2be` 위)**:
- **등록부 구조**: `{ 키: { type: [기록, …] } }`, 기록 = `{ callback, capture, once, removed }`(DOM "event listener"). 중복 판정과 `removeEventListener` 짝짓기가 `(type, callback, capture)` 셋이다 — 플래그 없이 지우면 캡처 리스너는 남는다. 옵션은 불리언(캡처) 또는 사전(`capture`·`once`; `passive` 는 **읽기만** 한다 — 기본 동작을 막을 일이 없고, 페이지가 getter 로 지원을 탐지한다). 리스너는 함수 또는 `handleEvent` 객체(디스패치 때 찾음, `this` = 그 객체). 제거된 기록은 `removed` 표시로 진행 중인 스냅샷에서도 건너뛴다. `once` 는 부르기 전에 뺀다. `once`·`handleEvent` 는 `addEventListener` 의 기존 멤버라 표 밖으로 세지 않았다(2a 의 "기존 객체의 빠진 멤버" 규칙).
- **디스패치(`runPath`)**: 경로(대상 먼저 … `document`, `window`)를 거꾸로 걸어 조상의 캡처 리스너(phase 1) → 대상에서 캡처 리스너 먼저, 그다음 나머지(phase 2 — 현재 DOM 명세·Chrome 89+) → 버블이면 조상의 비캡처 리스너(phase 3). `stopPropagation` 은 지금 대상까지만 돈다(캡처 중이면 대상에 닿지 않음).
- **엔진 경로**: Rust 가 비버블 이벤트(`focus`/`blur` — `dispatch_event_at`)에도 **전체 경로**를 넘기고(`bubbles` 인자 추가), 연결 여부도 늘 계산한다 — `document.addEventListener('focus', f, true)` 가 엔진 포커스를 본다. `__mb_dispatch_global` 은 `DOMContentLoaded` 만 버블.
- **정의 한 곳**: `addEventListener`·`removeEventListener`·`dispatchEvent` 를 `event.rs` 가 `EventTarget.prototype` 에 두고 요소 래퍼 프로토타입·`document`·`window` 에 같은 함수를 복사한다(이 엔진에서 셋은 `EventTarget.prototype` 을 상속하지 않음). `element.rs`·`document.rs`·`window.rs` 의 옛 정의(옵션·`handleEvent` 를 버리던 것)는 지웠다. `on*` 속성·인라인 핸들러는 그대로 같은 등록부(비캡처).
- **테스트(+3 → 1268)**: `capture_listeners_run_before_target_and_bubble`(창·문서·조상·대상의 캡처/비캡처 순서, 비버블, 캡처 중 `stopPropagation`), `remove_event_listener_pairs_on_the_capture_flag_and_options_are_read`(플래그 짝짓기·중복·`once`·`handleEvent`·`passive` getter), `engine_focus_and_click_reach_capture_listeners_on_ancestors`(엔진 `focus` 는 문서의 캡처 리스너만, 엔진 클릭의 폼 캡처).
- **코퍼스 — 확인 라벨 `r4-js-1cap`**(겹 아님 — 캡처는 어느 사이트의 에러에도 없었다): `r4-js-1` 과 요소 diff 없음, 결과·요소·기대 컨트롤·② ours·스크립트 완주·`uncaught_dedup` 열 같음, 사이트마다 `console.txt`·`elements.txt`·`unreachable.txt` 바이트까지 같음, JS 판정표 같음. 견고성 그대로(ok 12 + ok\* 9 · panic·timeout 0 · `[mb-budget]` 0).

**2b — 플랫폼 객체(커밋 대기, 2a-cap `e60606f` 위)**. 새 파일 `js/platform.rs`(`matchMedia`·`screen`·`TextEncoder`/`TextDecoder`·`structuredClone`·`IntersectionObserver`·`WebSocket`)·`js/cookie.rs`·`js/url_api.rs`. 부트스트랩은 쓰는 내장을 처음에 붙잡는다(`Map`·`Set`·`Date`·`setTimeout`·`URL`·EventTarget 메서드 — K3/K4).
- **스크립트가 보는 뷰포트**: 스크립트는 첫 프레임 **전에** 돈다(`install_document`). 그래서 `BrowserState::set_viewport(폭, 페이지 높이)` 를 새로 두고 에이전트가 만들 때·창 크기가 바뀔 때 부른다(`AgentBrowser::new`/`set_viewport`). 기본값은 `MediaContext::DESKTOP`(1280×800). 프레임마다 `display_list` 가 그 프레임의 폭·페이지 높이(창 − 크롬)를 다시 넘긴다 — `@media` 가 평가하는 바로 그 값.
- **`matchMedia`**: `css::media` 의 같은 파서·평가기. `matches` 는 읽을 때마다 평가, `media` 는 항목별 직렬화(못 읽는 항목은 `"not all"`, 공백 정리). `MediaQueryList` 는 `EventTarget` — `change` 는 뷰포트가 바뀐 프레임에서 **결과가 뒤집힌 목록만**(`__mb_media_flush`, rAF 앞), 리스너가 있는 목록만 지켜본다(`addEventListener('change')`·옛 `addListener`/`removeListener`·`onchange`). 이벤트는 `MediaQueryListEvent`(`matches`·`media`).
- **`document.cookie`(D8 b)**: `CookieJar` 하나가 `BrowserState` 에 산다(세션 동안 — 문서마다 새 런타임에 같은 저장소, `JsRuntime::with_session`). HTTP `Cookie`/`Set-Cookie` 와는 안 섞인다. 규칙은 D8 리뷰 반영판 그대로: 키 (도메인·경로·이름), 포트 무시·비 `Secure` 는 http/https 공유, `Domain=` 은 호스트와 같을 때만(하위 도메인 공유, 없으면 host-only), 기본 경로 = 문서 경로의 디렉터리, 읽기 순서 = 긴 경로 → 만든 순서(바꿔 써도 만든 순서 유지), `Max-Age` > `Expires`, 0 이하·지난 날짜면 지움, 시계 = 엔진 시계(RFC 6265 §5.1.1 날짜 파서를 직접 씀), `Secure` 는 보안 문서(https·localhost/루프백)에서만, 스크립트의 `HttpOnly` 는 통째로 무시, 불투명 출처(http/https 아님)는 `""`·쓰기 무시, 4096바이트·도메인당 180개(가장 오래된 것부터 버림).
- **`URL`·`URLSearchParams`**: `url` crate 의 WHATWG 파서와 `url::quirks`(getter/setter 표면 그대로), 폼 인코딩은 `url::form_urlencoded`. `url.search =`/`url.href =` 는 params 를 다시 읽고, params 의 변경(`append`·`set`·`delete`·`sort`)은 URL 의 쿼리를 다시 쓴다. 잘못된 URL 은 `TypeError`, `URL.canParse`·`URL.parse`, `size`·이터레이터·`forEach`.
- **`TextEncoder`/`TextDecoder`**: UTF-8 만. 라벨은 WHATWG 의 UTF-8 별칭 6개(대소문자·공백 무시), 그 밖은 `RangeError`. 디코더는 BOM 제거(`ignoreBOM` 아니면), 잘못된 바이트열은 WHATWG 규칙대로 U+FFFD, `fatal` 이면 `TypeError`. `encodeInto` 포함. `stream` 옵션은 무시(한 번에 디코드).
- **`structuredClone`**: 원시값·래퍼 객체·`Date`·`RegExp`·`Map`·`Set`·`Error`(이름별 생성자, `stack` 유지)·`ArrayBuffer`·typed array·`DataView`·배열·평범한 객체(자기 열거 문자열 키 — 프로토타입은 버림), 순환 참조 유지. 함수·심벌·DOM 노드·`Promise`/`WeakMap`/`WeakSet` 은 `DataCloneError`. `transfer` 옵션은 무시.
- **`screen`**: 페이지 영역 크기(`width/height/availWidth/availHeight`, 창 크롬·작업 표시줄을 빼지 않음), `colorDepth`/`pixelDepth` 24, `orientation.type` 은 폭 ≥ 높이면 `landscape-primary`. 상수가 아니라 스크립트 뷰포트를 읽는 getter(같은 값이 결정적으로 나옴).
- **`IntersectionObserver`(최소판)**: 루트 = 뷰포트, `rootMargin` 0(받은 `root` 는 속성으로만 남고 계산은 뷰포트), `threshold` 는 수 하나나 배열(정렬, [0,1] 밖이면 `RangeError`). 프레임마다 레이아웃·스크롤이 끝난 뒤(`display_list` 끝, `JsRuntime::update_intersection_observers`) 대상의 rect(1프레임 늦은 맵을 그 뒤 스크롤만큼 옮김 — 새 `set_layout_scroll`)와 페이지 영역의 교차를 계산해, 임계값 색인이나 `isIntersecting` 이 바뀐 대상만 항목으로 넘긴다(첫 계산은 늘 보고). 항목 = `target`·`time`(엔진 시계)·`isIntersecting`·`intersectionRatio`·`boundingClientRect`·`intersectionRect`·`rootBounds`. `observe`·`unobserve`·`disconnect`·`takeRecords`.
- **`WebSocket` 스텁**: 생성은 되지만(URL 검사 — http(s) 는 ws(s) 로, 그 밖 스킴·조각은 `SyntaxError`) 연결하지 않는다. 다음 태스크(엔진 타이머 큐)에 `error` → `close`(code 1006, `wasClean` 거짓), `readyState` CLOSED. `EventTarget` 메서드(2a 의 진짜 등록부)·`on*` 속성·상수·`send`(CONNECTING 이면 `InvalidStateError`)·`close`. `CloseEvent`·`MessageEvent` 생성자.
- **`getComputedStyle`(표 밖 API 2/6 — 사용자 결정 2026-11-29 "권고대로")**: 새 `js/computed_style.rs`. 값은 엔진의 스타일 패스(`style::style_tree_with_state` — 렌더러와 같은 캐스케이드·상속·UA 기본값)를 **요청 때** 같은 시트(페이지의 링크 CSS + 문서의 살아 있는 `<style>` 글)와 같은 페이지 영역(`@media`)으로 돌려 얻는다. 문서 리비전·뷰포트로 캐시하므로 읽기만 하는 페이지는 패스 한 번, DOM 을 바꾼 뒤 읽으면 다시 계산한다(Chrome 의 강제 스타일 재계산처럼 — 클래스를 바꾼 직후의 `display` 가 새 값). 돌려주는 것은 읽기 전용·라이브 `CSSStyleDeclaration` 모양 Proxy: `getPropertyValue`·camelCase(`cssFloat` 포함)·`length`/`item`·`cssText` ""·`setProperty`/`removeProperty` 는 `NoModificationAllowedError`, 대입은 무시. 직렬화: 키워드·`px`(소수 셋째 자리)·`%`·수·색(`rgb()`/`rgba()`); 직렬화기가 없는 종류(변환·그라디언트·그림자·그리드 트랙)는 "". 맵에 없는 속성은 흔한 것만 초깃값(`display` 는 태그 기본 — 구문 요소 `inline`, 폼 컨트롤 `inline-block`, `li` `list-item`, 그 밖 `block`; `position: static` 등), 그 밖은 "". `width`/`height` 는 상자가 있으면 지난 레이아웃의 사용값(content 크기, 1프레임 늦음), 없으면 `auto`. 테두리 폭은 엔진 키(`border-{side}`)에서 읽는다. **두 번째 인자(의사 요소)**: 엔진이 의사 요소를 아무것도 맞추지 않으므로 전부 "". **`display:none` 요소는 값을 돌려주고, 문서 밖 노드(떼어 낸 것·`createElement` 직후)는 Chrome 처럼 전부 ""** 다(부모 세션 메시지는 "떼어 낸 요소도 값"이라 했지만 Chrome 실제 동작은 빈 값 — Chrome 을 따름, 보고함). 상호작용 상태(`:hover`/`:focus`)는 요청 때 패스에 넣지 않는다. 커스텀 속성(`--x`)은 ""(계산 맵에 없음). 부트스트랩이 `Proxy`·`Reflect`·`String.prototype.replace` 를 붙잡는다(K3/K4).
- **`navigator.language`·`navigator.languages`(표 밖 아님 — 기존 `navigator` 객체의 빠진 멤버, `document.nodeType` 과 같은 규칙, 사용자 결정 2026-11-29)**: `'en-US'` 와 얼린 배열 `['en-US', 'en']`(결정적).
- **상대 URL `fetch`·XHR(3차 K7)**: Rust 훅이 요청 URL 을 문서 URL 기준으로 푼다(`util::resolve_against_document` — 어느 쪽이든 안 풀리면 쓴 그대로 두어 원래 에러가 난다). 하위 요청이라 정책 게이트 대상 아님(그대로).
- **테스트(+15 → 1283, `getComputedStyle`·`navigator.languages` +3 → 1286)**: `js_api.rs` 9 + 2(`get_computed_style_lets_a_page_branch_on_the_cascade` — 메뉴 토글이 계산된 `display` 로 글을 정함·클래스 바꾼 직후 재계산·`@media`·인라인 `style`·문서 밖 노드·의사 요소·읽기 전용·레이아웃 뒤 `width` 사용값; `navigator_languages_matches_navigator_language` — example.com 모양), `computed_style.rs` 단위 1(직렬화), 그리고 (`match_media_uses_the_same_evaluator_as_the_cascade`·`match_media_change_fires_only_when_the_result_flips`·`document_cookie_lives_for_the_session_and_reads_like_a_browser`·`url_search_params_write_back_to_href`·`text_decoder_rejects_unknown_labels`·`structured_clone_survives_a_page_replacing_map`·`screen_is_the_page_area`·`intersection_observer_reports_an_element_scrolled_into_view`·`websocket_stub_errors_then_closes`), `cookie.rs` 단위 4(`document_cookie_follows_domain_path_and_order_rules`·`document_cookie_ignores_httponly_from_script`·만료·상한), `platform.rs` 단위 1(`media` 직렬화), 에이전트 1(`relative_fetch_resolves_against_the_document` — 테스트 서버의 `/app/fetcher` 가 `fetch('../welcome')`·`xhr.open('GET', '/welcome')`). `js_api.rs` 의 페이지는 이제 `https://www.example.test/docs/page.html` 에서 돈다(쿠키는 불투명 출처에서 비므로).
- **골든·대응 테스트(부록 E 2행) — 전환함**: `compat4` 골든 = "Menu" 로 메뉴가 열린다(불러온 직후: 콘솔 에러 없음, `Sign in` 링크·글자가 생김, Docs·Pricing 없음 → "Menu" 뒤 `+2 (Docs, Pricing)`). 대응 테스트 `compat4_menu_opens_through_its_script_and_leads_to_docs` 는 Chrome 경로로 다시 썼다(에러 없음 → `Sign in` 있음 → Docs 없음 → Menu → Docs → `/demo/compat4-docs.html`). eval `compat4-menu` 는 이제 **3/3 통과가 기대**다(사용자 터미널 몫). `compat4.html` 주석 1·2번 항목을 과거형으로.

**2b 코퍼스 — `r4-js-2`(2겹, 오프라인·release, "전" `r4-js-1`)**. `getComputedStyle`·`navigator.languages` 를 넣고 **다시 돌린 것이 `r4-js-2`** 다(넣기 전 실행은 `r4-js-2-pre` 로 이름을 바꿔 남김 — 아래 수치 중 따로 적지 않은 것은 `-pre` 와 같음):
- **`r4-js-2-pre` → `r4-js-2`**: ④ 3 · 5 → **2 · 4**(microsoft 첫 에러가 `getComputedStyle` → `JSON.parse` 의 "Bad control character"(아래), korea-kr 뒤쪽 `getComputedStyle` 사라짐), ③ 233 → **235/272 (86.4%)**, `uncaught_dedup` 42 → 40, ② 0.1162 (415/3,573) → **0.1164 (416/3,575)** · 0/76/95/245, 요소 diff microsoft −0 +2(`Search Search Microsoft.com`·전체 메뉴 클릭 대상 — 새로 닿지 않음 0, 새 요소 1 은 가로 뷰포트 밖), example 은 에러 0(요소 목록 그대로). microsoft 의 새 첫 에러는 페이지 쪽이다: HTML 의 `data-pb` 속성 값에 줄바꿈이 그대로 들어 있어 Chrome 의 `JSON.parse` 도 같은 에러를 낸다(browser-too — 우리 심이 돌려준 값 아님).
- 견고성: ok 12 + ok\* 9 · nav-fail 0 · panic 0 · timeout 0 · `[mb-budget]` 0 — 그대로.
- ④(20곳, P4 자동, `-pre`): 첫 에러 missing-api **6 → 3**(yna `customElements`(2c) · google `AbortController`(표 밖, tsv 에 있음) · microsoft `getComputedStyle`), 어느 줄이든 **9 → 5**(+ daum `customElements` · korea-kr `crypto`·`getComputedStyle`). `getComputedStyle` 뒤(`r4-js-2`) **2 · 4** — **N2 목표 ≤3 · ≤6 을 지금 값으로는 맞춤**(판정은 2단계 끝 `r4-js-sup`). 자동 규칙이 page-bug 로 센 것 중 실제 원인이 없는 API 인 것(수동 메모): velog 첫 에러 `ReadableStream is not defined`(tsv 밖 — Next.js RSC 스트림), docsrs 첫 에러 `define` of undefined(= `window.customElements.define`, 2c), korea-kr 첫 에러는 쿠키 줄(30행)을 지나 11행 `Nethru_SetCookie.arguments.length`(옛 비표준 `함수.arguments` — QuickJS 에 없음).
- ③ 스크립트 완주 **224/272 → 233/272 (85.7%)**. `uncaught_dedup` 52 → 42(참고).
- ① 기대 컨트롤 누락 **8/20 그대로**(naver·daum·hani·kakaocorp·korea-kr·velog·google·enwiki).
- ②(ours) **0.1162 (415/3,573)** · 0/76/94/245 — 분모가 enwiki 에서 506 줄었다(아래).
- **요소 diff — enwiki 만 바뀜 −511 +5**:
  - 사라진 511 = 접힌 `navbox`(`autocollapse` — `#mwBRA` 302·`#mwBQ4` 170) + `wikitable mw-collapsible mw-collapsed` 표(39). 원인: 첫 인라인 스크립트가 이제 `document.cookie` 를 지나 `<html>` 을 `client-js` 로 바꾸고, MediaWiki 의 `.client-js .mw-collapsed …{display:none}` 류 규칙이 살아난다. **Chrome 도 기본으로 접어 둔다** — 그 링크들이 보이던 것이 틀린 상태였다.
  - 그러나 Chrome 에 있는 **"show" 토글은 생기지 않는다**: 토글은 ResourceLoader 가 **동적으로 넣은 `<script>`**(`jquery.makeCollapsible`)가 만드는데, 이 엔진은 문서의 원래 스크립트만 돌린다(동적 삽입 스크립트 미실행 — 2단계 표 밖). 그래서 에이전트는 접힌 목록을 열 방법이 없다(부모 세션에 보고).
  - 생긴 5 = `client-js` 로 드러난 버튼(`Hide Appearance`·`Hide Contents`·`Toggle Browser market subsection`·`Toggle Security subsection`, `Save` 링크).
  - **새로 닿지 않게 된 요소 2 — 기준 걸림 → 받아들임(사용자 2026-11-29, 레이아웃 갭 → 3단계 후보; 그동안 링크는 이동 URL 힌트)**: enwiki 목차 링크 `4 Browser market`·`5 Security` 가 `intercepted:other`. 새로 보이는 목차 토글 버튼이 링크 위에 놓인다(추정 — Chrome 에서는 토글이 링크 왼쪽 여백에 따로 있음, 레이아웃 갭 → 3단계 후보).
- kowiki·d2 는 에러가 0 이 됐지만 요소 목록은 그대로다. kakaocorp 의 뒤쪽 "matchMedia not present…" 줄이 사라졌다(겹 아님 — 자동 목록에 없었음).

**2b 보안 수정(자동 리뷰가 찾고 부모 세션이 확인, 2026-11-29 — `cookie.rs`·`window.rs` 만, 따로 커밋)**:
- **Secure 쿠키 가리기**: 비보안 문서가 같은 (이름·도메인·경로)의 `Secure` 쿠키를 덮어쓰거나 지울 수 있었다. 6265bis §5.6 "leave secure cookies alone" 대로, 비보안 문서의 쓰기는 이름이 같고 도메인이 어느 쪽으로든 domain-match 하며 새 경로가 기존 경로에 path-match 하는 `Secure` 쿠키가 있으면 통째로 무시한다(`a_non_secure_page_cannot_overwrite_or_shadow_a_secure_cookie`).
- **빈 위치 버퍼에서 `pushState` 가 출처를 바꿈**: `location_url` 은 `""` 로 시작하고 같은 출처 검사가 빈 버퍼에서 건너뛰어졌다 — `set_location_url` 전에 도는 스크립트가 `history.pushState({}, '', 'https://bank.example/')` 로 신뢰 `url:` 줄과 그 사이트의 세션 쿠키를 가질 수 있었다. 이제 버퍼가 http(s) URL 이 아니면 출처를 담은 대상(절대·스킴 상대·`scheme:`)을 거절한다(`SecurityError`). 상대 대상은 그대로. 쿠키 훅도 http(s) 문서 URL 이 아니면 `""`·쓰기 무시를 명시한다(`push_state_without_a_bound_location_cannot_claim_an_origin`). 빈 위치에서 출처를 세우는 데 기대던 기존 테스트·경로는 없었다(전체 통과).

**2b 3겹 — `AbortController`·`crypto`(표 밖 3/6·4/6, 커밋 대기, 2b `4fafa26` 위)**:
- **`AbortController`/`AbortSignal`**(`platform.rs`): `AbortSignal` 은 `EventTarget`(2a 의 진짜 등록부). `controller.abort(reason)` 은 한 번만 — `aborted`·`reason`(기본 `AbortError`)을 세우고 `abort` 를 쏜다(`onabort` 포함). `throwIfAborted`, `AbortSignal.abort(reason)`, `AbortSignal.timeout(ms)`(엔진 타이머 큐, `TimeoutError`), `AbortSignal.any(signals)`(첫 중단을 따름). **`fetch`**: 요청이 그 호출 안에서 끝나므로 이미 중단된 신호만 막는다(그 이유로 거부). **`addEventListener(…, { signal })`**: 중단된 신호면 등록하지 않고, 나중에 중단되면 리스너를 지운다(`event.rs` `flagsOf` — `addEventListener` 의 기존 옵션이라 표 밖으로 세지 않음).
- **`crypto`**(새 `js/crypto.rs`): `getRandomValues(정수 typed array)` — 실수 배열이면 `TypeMismatchError`, 65,536바이트를 넘으면 `QuotaExceededError`; `randomUUID()` — v4. `subtle` 없음(`crypto.subtle` 은 `undefined`).
- **보안 결정 — `crypto` 는 늘 OS 난수(사용자 2026-11-29, 처음 구현의 "엔진 시드 난수"를 뒤집음)**: 에이전트는 재생 결정성을 위해 고정 `JsOptions::random_seed` 로 돈다(`AgentBrowser::new` 가 늘 설정). 처음 구현은 `crypto` 바이트를 그 시드의 `Math.random` 에서 뽑아서, 에이전트가 실사이트에 로그인할 때 페이지가 만드는 **PKCE 검증자·nonce·CSRF 토큰이 시드로 예측 가능**했다(자동 보안 리뷰가 찾음). 이제 바이트는 **`getrandom` 0.3**(OS 난수 — `mb-mcp` 가 이미 직접 의존, Cargo.lock 에 새 crate 없음, `mb-runtime` 의 의존 줄만 늘어남)에서만 온다. 호스트 함수 `__mb_random_bytes` 를 부트스트랩이 붙잡고 지운다(K3/K4). `Math.random`·에이전트 시드에서는 **어떤 경로로도** 만들지 않는다. OS 원천이 실패하면 `OperationError` 로 던지고 약한 원천으로 물러나지 않는다. **결정적 모드(`deterministic_crypto` 류)는 두지 않았다**: `crypto` 는 이번에 처음 생겨 그 값에 기대는 녹화 로그가 없으므로 재생에 필요 없다. `Math.random` 은 그대로 시드를 따른다(재생).
- **테스트(+2 → 1290, 보안 수정 +2 포함)**: `abort_controller_cancels_listeners_fetches_and_times_out`, `crypto_random_values_come_from_the_os_not_the_agent_seed`(같은 `random_seed` 의 두 런타임이 다른 `getRandomValues`·`randomUUID` 를 뽑고 `Math.random` 은 같음 · v4 형식 · 65,536바이트 한도 · 실수 배열 거절).
- **코퍼스 `r4-js-3`(3겹, "전" `r4-js-2`)** — OS 난수로 바꾼 뒤 다시 돌린 것(시드 난수판은 `r4-js-3-seeded` 로 남김 — 둘의 요소 diff 없음): 견고성 그대로(ok 12 + ok\* 9 · panic·timeout 0 · `[mb-budget]` 0). **④ 2 · 4 → 1 · 2**(남은 것: yna 첫 에러·daum 뒤쪽 줄의 `customElements` — 2c 몫). ③ 235 → **236/272 (86.8%)**, `uncaught_dedup` 40 → 41(google 의 새 뒤쪽 줄). ① 8/20 그대로, ② 0.1164 (416/3,575) 그대로. **요소 diff 없음, 새로 닿지 않음 0**. google 은 첫 에러가 페이지가 던진 `Error: zd`(타이머) — 뒤쪽 줄에 `window.performance.mark`·`CSS`(둘 다 tsv 밖·표 밖)가 새로 보인다. 두 사이트 모두 3겹을 다 썼다.

**2c — `customElements`(커밋 대기, `8be909b` 위)**. 새 파일 `js/custom_elements.rs`(맨 마지막에 등록 — 다른 모듈이 깐 트리·속성 메서드를 감싸므로). Shadow DOM 없음: `attachShadow` 는 정의하지 않는다(부르면 페이지 에러 — docsrs 가 지금 그렇다).
- **레지스트리**: `define(name, ctor, options)` — 이름 검사(HTML "valid custom element name", 예약 이름 8개 제외, 아니면 `SyntaxError`), 생성자 검사(`TypeError`), 같은 이름·같은 생성자 두 번이면 `NotSupportedError`, 정의 중 재진입도 `NotSupportedError`. 수명 주기 콜백 넷과 `observedAttributes`(`attributeChangedCallback` 이 있을 때만)를 정의 때 한 번 읽는다. **돌아가기 전에** 문서에 연결된 그 이름의 요소를 문서 순서로 업그레이드한다. `get`·`getName`·`whenDefined`(엔진 `Promise` — 이름이 틀리면 거부)·`upgrade(root)`(연결 여부와 무관, `connectedCallback` 은 연결된 것만).
- **생성 가능한 `HTMLElement`**: 전역 `HTMLElement` 를 같은 프로토타입을 가진 새 함수로 바꿨다(`instanceof HTMLElement` 그대로). `super()` 로 불리면 `new.target` 으로 정의를 찾는다 — 업그레이드 중이면 업그레이드하는 요소의 **유일한 래퍼**를 `Object.setPrototypeOf` 로 정의의 프로토타입에 다시 이어 돌려주고(정체성·확장 속성 유지), 아니면(`new XFoo()`·`createElement('x-foo')`) 그 이름의 새 요소를 만든다. 정의가 없는 `new HTMLElement()` 는 `TypeError`. 생성자가 업그레이드 중인 요소 말고 다른 것을 돌려주면 실패로 친다.
- **`createElement`**: 정의된 이름이면 생성자를 **동기로** 부른다(이름은 ASCII 소문자로). 던지면 콘솔에 보고하고 그 이름의 평범한 요소(실패 상태)를 돌려준다.
- **반응([CEReactions])**: 반응을 일으킬 수 있는 메서드를 부트스트랩에서 한 번 감싼다 — 트리: `appendChild`·`insertBefore`·`removeChild`·`replaceChild`, `innerHTML`·`textContent` 세터, `remove`·`before`·`after`·`replaceWith`(Element·CharacterData), `append`·`prepend`, `insertAdjacentElement`·`insertAdjacentHTML`; 속성: `setAttribute`·`removeAttribute`·`toggleAttribute`, 반사 속성 세터(`id`·`className`·`htmlFor`·`hidden`·`disabled`…), `classList` 의 메서드. 정의가 하나도 없으면 원래 메서드를 바로 부른다(비용 0). 있으면 호출 전후로 건드린 서브트리의 `-` 든 요소(새 Rust 훅 `__mb_ce_subtree`)를 보고, 연결 여부가 바뀐 커스텀 요소에 `connectedCallback`/`disconnectedCallback`, 새로 연결된 정의 안 된 요소는 업그레이드. 업그레이드는 생성자 → 있는 관찰 속성마다 `attributeChangedCallback(name, null, value)` → 연결돼 있으면 `connectedCallback`. 관찰 속성 쓰기는 `attributeChangedCallback(name, old, new)`(`setAttribute` 는 같은 값이어도, 반사 속성·`classList` 는 값이 바뀔 때). 콜백·생성자 예외는 `__mb_report_error` 로 보고하고 그 요소만 실패 상태로 둔다.
- **기존 객체의 빠진 멤버(표 밖 아님)**: `Node.prototype.isConnected`(커스텀 요소 코드가 콜백에서 씀), `document.location`(= `window.location` — yna 의 클래스 필드 `document.location.pathname`; `r4-js-4` 첫 실행 뒤 찾아 넣고 다시 돌림, 첫 실행은 `r4-js-4-pre` 로 남김).
- **뺀 것**: customized built-in(`extends` 는 기록만, `is` 로 업그레이드하지 않음), `adoptedCallback`, **이미 연결된 커스텀 요소의 이동**은 아무 콜백도 내지 않음(DOM 은 disconnected → connected), `:defined`(N5 — 4단계).
- **테스트(+6 → 1296)**: `js_api.rs` 5 — `custom_element_defined_after_parse_is_upgraded_before_define_returns`(문서 순서·래퍼 정체성·`attachShadow` 없음·스스로 그린 링크가 그려짐), `upgrade_fires_attribute_changed_then_connected`(관찰 속성만·제거·이동), `create_element_runs_the_constructor_synchronously`(`createElement`·`new`·`append`·`whenDefined`·오류 셋·`isConnected`·`document.location`), `custom_element_constructor_throwing_does_not_stop_the_page`, `custom_elements_inserted_by_inner_html_upgrade_when_connected`(연결된 `innerHTML`·떼어 낸 상자를 붙일 때·`upgrade()`·`innerHTML=''` 의 `disconnected`); `custom_elements.rs` 단위 1(후보 걸음).
- **코퍼스 `r4-js-4`(4겹 라벨 — 사이트마다 겹 수는 양파 기록, "전" `r4-js-3`)**: 견고성 ok 13 + ok\* 8(daum 의 오프라인 미스가 0 이 됨) · nav-fail·panic·timeout 0 · `[mb-budget]` 0. **④ 1 · 2 → 1 · 1**: 남은 것은 docsrs 의 `this.attachShadow`(tsv 의 "Shadow DOM — 범위 밖" 항목 — 결정대로 넣지 않음). ③ 236 → **244/272 (89.7%)**, `uncaught_dedup` 41 → 36. ① **8/20 그대로**. ② 0.1164 (417/3,583) · 0/76/95/246. 요소 diff: docsrs −1 +6(`rustdoc-toolbar` 가 그려져 Search·Settings·Help·Summary), korea-kr +3. **새로 닿지 않음 0**. yna 의 미스가 22 → 39(스크립트가 더 멀리 감 — 보충 ② 몫).
- daum 은 여전히 요소 0 이다: 첫 에러가 카카오 광고 SDK 의 `href` of undefined → 네이버 광고 SDK `Na`(둘 다 page-bug 모양), `lottie-player` 의 `canvas.getContext`(캔버스 — 표 밖), 그리고 `this.ws.removeEventListener` not a function 줄은 **그대로 남았다** — 스텁은 그 메서드를 갖고(테스트로 확인) 페이지가 `WebSocket` 을 바꾸지도 않는다. 위치(열 번호가 큰 한 줄 번들)로는 원인을 못 찾았다(미확인으로 둠).

**보충 ② — 받을 목록만 만듦(받지 않음, 사용자 확인 대기, 2026-11-29)**. `scripts/compat-corpus.sh refetch-list r4-js-4`(N6 필터 — 저장된 `misses.tsv` 만 걸러 씀, 네트워크 없음) → `compat-cache/corpus/r4-js-4/refetch-list.tsv`(git-ignored). 기준 실행은 2단계 마지막 엔진의 `r4-js-4`.
- **54 URL**(미스 64 중), **`supp_skipped` 10**(yna 9 — 다른 호스트의 API·비콘 흔적, hani 1).
- 사이트별: yna 30 · cratesio 6 · github 6 · hani 4 · korea-kr 3 · naver 2 · microsoft 2 · kakaocorp 1.
- 종류별: img 37 · xhr 9 · css 6 · js 1 · fetch 1. 사이트 × 종류: yna img 21 · xhr 9 / cratesio css 5 · img 1 / github img 6 / hani img 3 · fetch 1 / korea-kr img 3 / naver img 2 / microsoft css 1 · js 1 / kakaocorp img 1.
- **받기 전에 정할 것 둘**:
  1. **crates.io 6개**(css 5·favicon 1): N1-나는 crates.io 를 **문서만** 보충하기로 했다 — 이 6개는 그 결정 밖이다. 권고: 목록에서 뺀다.
  2. **yna 의 같은 호스트 XHR 9개 `https://www.yna.co.kr/?cp=NNNNN`**: N6 (ii)(같은 호스트)는 통과하고 (iii) 비콘 단어에도 안 걸리지만, 쿼리가 숫자 `cp` 하나뿐인 홈 요청이라 광고·제휴 추적일 수 있다(내용 미확인). 권고: 뺀다(N6 의 목적 "가짜 노출 최소화").
  - 그 밖: microsoft `jsll-4.js` 는 분석 라이브러리지만 js 파일 GET 이라 N6 (i) 그대로(3차 녹화도 같은 종류를 받음).
- **사용자 결정(2026-11-29, "권고대로 받기")**: **user-excluded 15** — crates.io 6(N1-나 밖)·yna `/?cp=NNNNN` XHR 9(광고·제휴 추적으로 보임). N6 의 `supp_skipped` 10 과 따로 센다. 받은 목록 = **39 URL**(`compat-cache/corpus/r4-js-4/refetch-list-user.tsv` — yna 21 · github 6 · hani 4 · korea-kr 3 · naver 2 · microsoft 2 · kakaocorp 1; 출처 8곳).
- 받기: `record --refetch` 그 목록만(출처마다 새 robots.txt, 요청 사이 2초, GET, 재시도 없음, 200 만 저장, 봇 차단은 그대로 기록) → `r4-js-sup`(2단계 엔진)·`r4-base-sup`(`r4-base` 엔진 `cc81b4a`)을 새 캐시로 잰다.

### 설계 결정

- **심은 페이지가 바꿀 수 있는 것을 호출 때 읽지 않는다**(3차 K3/K4): 새 JS 심은 필요한 내장을 부트스트랩 때 붙잡는다. 폴리필이 전역을 바꾸는 사이트(daum·hani·bbc)가 코퍼스에 있다.
- **트리 변경은 한 길로**: 새 조작 API 와 커스텀 요소 반응은 전부 3차 R3 의 `Document` 변경 메서드를 지난다.
- **API 마다 의미 있는 증상 테스트**: 빈 스텁(예: `dispatchEvent` 처럼 true 만 돌려줌)은 ④ 숫자를 줄이지만 동작은 없다. 그래서 각 API 는 "그 API 가 있으면 페이지가 하는 일"을 확인하는 테스트로 들어간다.
- **에러 줄 규칙 유지**: 새 콜백 경로의 예외는 `__mb_report_error` → `error_location` 한 길로.

### 테스트 (2단계)

- 2a: `jquery_1_9_1_initialises_and_selects`·`jquery_3_7_1_initialises_and_selects`(MIT 원본 픽스처 — 1.12.4 대신 3.7.1, 공통 규칙), `live_collection_loop_removing_first_item_terminates`(`getElementsByClassName` 포함), `get_elements_by_tag_name_is_ascii_case_insensitive_and_supports_star`, `insert_adjacent_html_respects_the_depth_cap_and_does_not_run_scripts`, `tree_walker_reject_skips_the_subtree_and_skip_only_the_node`, `dispatch_event_reaches_listeners`, `capture_listeners_run_before_target_and_bubble`, `current_script_is_set_while_a_script_runs`.
- 2b: `match_media_uses_the_same_evaluator_as_the_cascade`, `match_media_change_fires_only_when_the_result_flips`, `document_cookie_follows_domain_path_and_order_rules`, `document_cookie_ignores_httponly_from_script`, `url_search_params_write_back_to_href`, `text_decoder_rejects_unknown_labels`, `structured_clone_survives_a_page_replacing_map`, `intersection_observer_reports_an_element_scrolled_into_view`, `websocket_stub_errors_then_closes`, `relative_fetch_resolves_against_the_document`.
- 2c: `custom_element_defined_after_parse_is_upgraded_before_define_returns`, `upgrade_fires_attribute_changed_then_connected`, `create_element_runs_the_constructor_synchronously`, `custom_element_constructor_throwing_does_not_stop_the_page`.
- `mb-runtime/tests/dom_depth.rs` 에 새 조작 API 모양, eval `compat4-menu`·대응 테스트 통과로 전환([부록 E](#부록-e--골든eval-단계별-기대표)).

### 측정·완료 기준 (2단계)

| 기준 | 판정 | 기준 `r4-base-sup`(옛 엔진 `cc81b4a` · 새 캐시) | 보충 전 `r4-js-4` | **보충 후 `r4-js-sup`** | 결과 |
|---|---|---|---|---|---|
| ④(N2) | 첫 에러 missing-api ≤3 · 어떤 줄이든 ≤6(기준선은 수동 판정표, 새 줄은 P4 자동 규칙 — N2 "④ 판정 규칙", ①과 함께) | 10 · 14 | 1 · 1 | **1 · 1**(docsrs `attachShadow` — 범위 밖) | ✅ |
| ③(N2) | `js_scripts_completed/total` 상승, `uncaught_dedup` 은 참고(늘 수 있음 — 양파 기록에 이유) | 179/272 (65.8%) · 83 | 244/272 (89.7%) · 36 | **244/272 (89.7%) · 36** | ✅ |
| ① 기대 컨트롤 누락 | ≤3(naver 는 남을 것으로 예상) | 6/20 | 8/20 | **8/20**(naver·daum·hani·kakaocorp·korea-kr·velog·google·enwiki) | ❌ **목표 미달 — 8/20**(목표 ≤3 은 그대로 둠). 4곳(naver ES 모듈·velog `ReadableStream`·enwiki 동적 스크립트·korea-kr `함수.arguments`)은 이미 정한 범위 결정 때문이라 이 범위에서 최저 4. 나머지 4곳(daum·kakaocorp·google·hani)은 아래 진단표 — **사용자 결정 2026-11-29 "진단 후 닫기"** |
| 견고성 | 25곳 timeout·panic 0, `[mb-budget]` 0 | ok 18 + ok\* 3 · panic·timeout 0 · `[mb-budget]` 0 | ok 13 + ok\* 8 · 0 · 0 | **ok 16 + ok\* 5 · panic 0 · timeout 0 · `[mb-budget]` 0** | ✅ |
| 보충 ② | 2단계 끝 한 번(N6 규칙). "후"는 `r4-js-sup`, 기준은 `r4-base-sup`(옛 엔진을 새 캐시로). 보충 전 값도 같이 적는다 | — | — | 39 URL(사용자 제외 15 · N6 `supp_skipped` 10 따로): 200 저장 32 · 404 5(github — 옛 항목 그대로) · robots 막힘 2(microsoft CDN 두 출처의 robots.txt 에 닿지 못함 → 규칙대로 disallow). 재시도 없음 | ✅ |
| 에이전트 영향 기준(공통) | 새로 닿지 않게 된 요소 0. 새 요소는 대부분 "JS 가 그린 컨트롤"(정상), 사라진 것은 사이트마다 판정 | — | — | 2단계 몫(`r4-vis-1e` → `r4-js-sup`) **2**(enwiki 목차 — 받아들임, 3단계 후보). `r4-base-sup` → `r4-js-sup` 는 29(1단계에서 받아들인 몫 포함) | ✅(받아들인 2) |
| 참고: ②(ours) | — | 0.1800 (796/4,423) | 0.1164 (417/3,583) | **0.1164 (417/3,583)** | 참고 |

**보충 ② 의 효과(`r4-js-4` → `r4-js-sup`, 같은 엔진)**: ④·③·①·② 와 요소 목록이 모두 같다(요소 diff 없음). 오프라인 미스가 남은 사이트 8 → 5. **옛 엔진(`r4-base` → `r4-base-sup`)도 ④·③·①·② 가 같다**(ok\* 9 → 3). 그러니 2단계의 변화는 거의 전부 엔진 몫이다.

**① 이 못 맞춘 8곳의 원인**(사용자 결정 2026-11-29 "진단 후 닫기" — 오프라인 코퍼스만, 코드 변경 없음. 진단용 임시 계측(콘솔 에러에 `stack` 붙이기, WebSocket 스텁의 `close` 기록)은 probe 를 한 번 돌린 뒤 되돌림):

| 사이트 | 누락 | 원인 | 자리 |
|---|---|---|---|
| naver | `button:검색`·`link:메일`·`link:카페`·`link:뉴스` | 본문이 ES 모듈(D3) | 범위 결정(별도 설계 — spa-roadmap Tier 2) |
| velog | `button:로그인` | `ReadableStream`(Next.js RSC 스트림) | 범위 결정(5차 후보) |
| enwiki | `link:main page` | 동적으로 넣은 `<script>` 를 돌리지 않음 | 범위 결정(5차 후보) |
| korea-kr | `textbox:검색` | QuickJS 에 옛 비표준 `함수.arguments` 없음 | 범위 결정(엔진 갭, 4차 범위 밖) |
| **daum** | 4개 전부(요소 0) | 앱 번들 `index.js` 의 **최상위**(정적 클래스 필드 `DEFAULT_PARAMS` 의 캔버스 지문 `document.createElement("canvas").getContext("2d")`)가 `getContext` 가 없어 던진다 → 앱 전체가 안 돈다. 그 코드는 `getContext` 가 `null` 이면 그냥 넘어가게 짜여 있다. 그 밖: 광고 SDK 둘이 `console.debug` 가 없어 죽음(`console` 은 `log`/`warn`/`error` 만), `lottie-player` 도 `getContext`. **`this.ws.removeEventListener` 수수께끼의 답**: 그런 호출은 없었다 — 우리 에러 위치기(`error_location::near`)가 QuickJS 의 **바이트** 열 번호를 **글자** 색인으로 써서, 그 앞에 한글이 있는 줄에서 엉뚱한 곳을 잘라 왔다(WebSocket 스텁의 `close` 는 한 번도 불리지 않음 — 계측으로 확인) | 5차 후보(JS 표면: `HTMLCanvasElement.getContext` — 지원 안 하는 문맥이면 `null` 이 명세, `console.debug`). 3·4·5단계 표의 어느 항목에도 맞지 않음 |
| **kakaocorp** | `textbox:검색어`·`link:채용`·`link:뉴스` | 서버 HTML 의 `<div class="container-doc" style="visibility:hidden">` 를 Nuxt 하이드레이션이 지우는데, 하이드레이션이 `Kakao.init(…)` 에서 멈춘다. 카카오 SDK(`kakao.min.js`)가 시작할 때 `navigator.platform.replace(/ /g, "_")` 를 부르는데 **`navigator.platform` 이 없다**(기존 객체의 빠진 멤버) → `Kakao` 가 정의되지 않음. 컨트롤은 DOM 에 있고 숨어 있을 뿐이다(1a 이후 `hidden`). korea-kr 도 같은 SDK 줄에서 죽는다(뒤쪽 줄) | 5차 후보(JS 표면 — `navigator.platform`). 3·4·5단계 항목 아님 |
| **google** | `link:gmail` | 링크는 DOM 에 있고, 감싼 `.gb_R` 이 인라인 시트의 `display:none` 이다. 그것을 푸는 `.gb_R{display:block}` 은 `og` 시트(캐시에 있음)에 있다. 그 `<link id="ogb_ss" media="print">` 를 인라인 스크립트가 `l.onload = () => { l.media = 'all' }; if (l.sheet) l.media = 'all';` 로 켠다. 이 엔진에는 `<link>` 의 `load` 이벤트·`link.sheet`·`media` 반사 속성(과 그 뒤 시트 다시 평가)이 없어 시트가 `print` 로 남는다 | 5차 후보(리소스 이벤트·CSSOM — `HTMLLinkElement` 의 `load`/`sheet`/`media`). 3·4·5단계 항목 아님 |
| **hani** | `link:경제` | DOM 에 아예 없다(서버 HTML 에도 없음 — 클라이언트가 그림). Next.js `_app` 청크가 모듈 초기화에서 던진다(React 가 잡아 콘솔 error "client-side exception" — 그래서 `Uncaught` 0). axios 의 `isURLSameOrigin` 이 `a = document.createElement('a'); a.setAttribute('href', …)` 뒤 `a.pathname.charAt(0)` 를 읽는데, **`<a>` 의 URL 분해 속성(`protocol`·`host`·`hostname`·`port`·`pathname`·`search`·`hash` — HTMLHyperlinkElementUtils)이 없다** | 5차 후보(JS 표면 — 기존 요소의 빠진 멤버). 3·4·5단계 항목 아님 |

- 진단한 4곳의 원인은 **모두 JS 표면**이다. 3단계(레이아웃)·4단계(셀렉터)·5단계(CSS 값) 표의 항목에 맞는 것이 없어 그쪽 표에는 더하지 않았다. `getContext` → `null`, `console.debug`, `navigator.platform`, `<a>` URL 속성은 작고, `<link>` 의 `load`/`sheet`/`media` 는 그보다 크다. 5차 JS 후보로 묶는다.
- **측정 도구 버그(후속)**: `error_location::near` 가 바이트 열을 글자 색인으로 쓴다 — 그 앞에 비 ASCII 가 있는 줄에서 `near "…"` 이 틀린다. `r4-js-sup` 의 `not a function (near …)` 줄을 전부 바이트 열로 다시 맞춰 보니 **틀린 것은 셋이다**: naver·daum 의 `Na`(실제 `console.debug`), daum 의 `this.ws.removeEventListener`(실제 `getContext`). 셋 다 tsv 밖 이름이라 **④ 의 자동 판정 수는 그대로**다. 그래도 에이전트가 보는 콘솔 줄(untrusted 블록)의 이름이 틀렸던 것이라 고칠 가치가 있다. 이 문서의 양파 기록 daum 줄도 그 틀린 이름을 썼다(정정함). **→ 고침(2026-11-29, 2단계 닫은 뒤 후속)**: quickjs-ng 의 열은 줄 안 **1부터 세는 UTF-8 바이트** 오프셋이다(실측 — `var s = "가😀"; document.nope()` 의 `.` 이 열 28: 글자로는 23, UTF-16 으로는 24). `near` 가 바이트 열을 글자 색인으로 바꿔 읽는다(`char_index_at_byte`). 표시하는 `:line:col` 은 QuickJS 값 그대로(바이트). 테스트: `error_location` 단위 `near_reads_the_column_as_a_byte_offset`, 런타임 `error_near_survives_non_ascii_text_before_the_call`(옛 코드는 `near "this.ws.removeEventListener"` 를 냄 — daum 증상 재현).

### 위험 (2단계)

- **양파가 깊음**: daum 처럼 화면 전체를 앱이 그리는 곳. 3겹 규칙으로 끊고 남은 첫 에러를 기록한다.
- **스크립트가 더 멀리 가서 생기는 새 실패**: 무한 마이크로태스크(3차 K4)·큰 DOM·광고 SDK 의 이동 시도. 이동은 정책 게이트를 지나고, 시간은 `[mb-budget]`·settle 벽시계가 잡는다. 새 무한 사슬이 나오면 원인을 고치고 상한으로 덮지 않는다.
- **오프라인 재생의 한계**: 보충 ② 전의 "후"는 낮게 나온다. 전·후를 둘 다 적는다.
- **노력**: 리뷰는 5일이 낙관적이라고 보았다(WebSocket 스텁·캡처 단계·`customElements` 반응·`document.implementation`). 7일 상당으로 잡았고, 끝은 개수 규칙이 정한다.

### 노력 (2단계)

L (7일 상당): 2a 2.5일(캡처 단계·`remove()`·요소 판 `getElementsBy*`·`getClientRects` 포함), 2b 2일, 2c 2일, 측정·보충·문서 0.5일.

---

## 3단계 — 레이아웃

### 목표

에이전트가 보는 요소가 Chrome 과 같은 자리(특히 **뷰포트 안**)에 놓이게 한다. 지표는 `obs_u_offscreen_x`(ours)와 "가장 넓은 상자 > 뷰포트" 사이트 수(지금 8곳)다.

### 세부 항목

| # | 항목 | 측정(`final`) | 에이전트 의미 |
|---|---|---|---|
| 3a | `display: contents` | 원문 31·7호스트. mdn 본문 열이 240px(3차 5b) | mdn 본문이 좁은 열에 눌림, 링크 위치가 틀림 |
| 3b | 블록을 품은 인라인 폭 | bbc 300px 열 안 인라인 `<a>` 가 973px → 카드 일부가 x 1,264–1,564 | 카드가 화면 밖(오늘은 보이지 않는 클릭이 성공, 1c 뒤엔 거절) |
| 3c | 뷰포트보다 넓은 상자 | 8곳: microsoft 5,117 · google 3,350 · apple 2,947 · kowiki 2,528 · enwiki 2,338 · naver 1,920 · velog 1,728 · korea-kr 1,300 | 원인별로 묶어 고친다. **진단은 3단계 P 라벨 `r4-layout-p`(2단계 엔진·보충 ② 뒤 캐시)로**(리뷰 반영 — JS 가 DOM 을 바꾼 뒤의 모양). 상자 경로·`white-space`·폭 출처 표가 그 P 의 probe 변경이다 |
| 3d | 표 min-content 바닥 — **5차로(사용자 2026-11-29)** | enwiki navbox 그룹 셀 0폭 ~56, 관찰 −11 요소(`final`). `r4-layout-p` 는 0폭 셀 0(navbox 가 2단계 뒤 접힘) | 그룹 이름 링크가 빠짐 |
| 3e | shrink-to-fit 측정의 `%` 폭 — **5차로(사용자 2026-11-29)** | kakaocorp 문서 높이 2,102 → 4,244(3차 3d). `r4-layout-p` 는 관찰 요소 2 | 낮음. 3차 3d 선택지 (a) |
| S7(끼워 넣기 1/2) | 블록 흐름의 absolute 폭(shrink-to-fit) | enwiki 목차 토글 162px(Chrome ~22) — 3단계 P | 목차 링크 둘(`4 Browser market`·`5 Security`)이 다시 닿음 |
| S6(끼워 넣기 2/2) | flex 항목 `%` 폭 아래 자식 배치 폭 + **행 flex 크기 배분**(3c-1 에서 넘어옴 — 가용 폭으로 자른 기준 크기를 줄이지 않음, github 머리말 `width:100%` 류) | github 24·hani 8 `offscreen_x` — 3단계 P · 3c-1 뒤 새로 닿지 않음 5(enwiki `Donate`·`Tools`, github `Sponsor`·알림, korea-kr 채용 공고 링크) | N2 목표 `offscreen_x` ours ≤28 · **S6 완료 확인: 그 다섯 + S7 뒤 korea-kr `더보기` 넷(`사실은 이렇습니다`·`정책주간지`·`정책포커스`·`국민이 말하는 정책` — 왼쪽 칸 글이 1,240px 로 배치됨) = 아홉이 다시 닿음** |
| 후보(2단계에서 옴) | enwiki 목차 토글이 목차 링크를 덮음 | `r4-js-2`: `client-js` 로 드러난 `Toggle … subsection` 버튼이 `4 Browser market`·`5 Security` 위에 놓여 `intercepted:other`(새로 닿지 않음 2 — 2단계에서 받아들임, 사용자 2026-11-29). Chrome 에서는 토글이 링크 왼쪽 여백에 따로 있다 | 링크 두 개가 거절되고 이동 URL 힌트만 남음. 3단계 P 에서 원인(위치·여백·`position`)을 진단해 3a–3e 중 하나에 붙이거나 따로 적는다 |

### 3단계 구현 메모 (2026-11-29)

**P — probe 변경·진단(라벨 `r4-layout-p`, 커밋 대기)**. 엔진은 HEAD `14994ba`(2단계 엔진 + 에러 열 바이트 수정), 캐시는 보충 ② 뒤. 오프라인·release, 21초.

- **probe 변경**(`compat_probe.rs` — 엔진 코드 변경 없음). 열은 **맨 뒤에**(P4 js 열 뒤, 스크립트의 `supp_*` 앞) 일곱 개:
  - `wide_boxes` — 내용 폭이 뷰포트(1280)+0.5 보다 넓은 상자 수. `wide_origins` — 그중 부모는 넓지 않은 것(넓어지기 시작한 곳).
  - `widest_origin` — 가장 넓은 상자의 경로에서 처음으로 뷰포트보다 넓은 상자(`태그#id.클래스 종류[display/position/float]`). 3c 모양 열쇠. `widest_ws` — 가장 넓은 상자의 `white-space`.
  - `cells_zero_width` — 글자를 품은 `td`/`th` 상자 중 테두리 상자 폭 < 0.5px(3d).
  - `display_contents` — 스타일 트리에서 계산된 `display` 가 `contents` 인 요소(`display:none` 서브트리 제외 — 레이아웃과 무관하게 센다, 3a 뒤에도 같은 뜻).
  - `style_layout_ms` — 같은 프레임의 스타일 + 레이아웃(`style_tree_with_state` + `layout_tree_with_viewport`) 5회 최소. 완료 기준의 ×1.2 시간 열(`[mb-budget]` 구간에서 페인트를 뺀 것).
  - `layout.txt` 에 세 절: **가장 넓은 상자의 폭 출처 표**(루트 → 상자, 줄마다 내용 폭·x·부모 내용 폭·상자 종류·`width/min/max/flex-basis`·`white-space`), **넓어지기 시작한 상자**(처음 20개 + 자식 셋), **0폭 셀**(처음 40개).
- **옛 열 확인**: `r4-js-sup` 대비 시간 열 빼고 모든 열 같음 — 단 hani 미스 1 → 0(`securepubads.g.doubleclick.net` 광고 `fetch`, `ok*` → `ok`, 같은 바이너리로 세 번 다시 돌려도 0. `r4-js-sup` 뒤 엔진 변경은 `14994ba` 에러 위치뿐 — 광고 SDK 가 에러 문구를 보는 경로로 추정, 레이아웃 무관). 요소·`unreachable.txt` 21곳 바이트까지 같음, `diff r4-js-sup r4-layout-p` 비어 있음. 콘솔은 daum 한 줄(`14994ba` 의 `near` — `this.ws.removeEventListener` → `e.getContext`, 의도)·yna 두 줄(페이지가 시계로 만든 `v=` 쿼리)만 다름.
- **"전" 미리보기**: `compat-cache/previews/r4-layout-p/mdn.png` — 왼쪽 사이드바가 본문을 덮고 본문 열이 ~240px 로 눌림(3a 대상).

**동결 표 1 — `r4-layout-p` 레이아웃 열**(20곳 + crates.io 참고; 막힘·건너뜀 4곳 제외. 이 표는 엔진 변경 전에 동결 — 판정 기준을 바꾸려면 이 표 아래에 새 열을 붙이고 옛 열을 남긴다):

| 사이트 | `widest_box` | `wide_boxes` / `wide_origins` | `obs_u_offscreen_x_ours` | `display_contents` | `cells_zero_width` | `style_layout_ms` | 요소 |
|---|---:|---:|---:|---:|---:|---:|---:|
| naver | **1920** | 5 / 2 | 0 | 0 | 0 | 2.7 | 9 |
| daum | 1280 | 0 / 0 | 0 | 0 | 0 | 0.3 | 0 |
| yna | 1280 | 0 / 0 | 0 | 0 | 0 | **275.6** | 377 |
| hani | 1280 | 0 / 0 | 8 | 0 | 0 | 40.6 | 222 |
| kakaocorp | 1280 | 0 / 0 | 0 | 0 | 0 | 12.7 | 2 |
| korea-kr | **1300** | 16 / 4 | 0 | 0 | 0 | 42.0 | 132 |
| kowiki | **2528** | 11 / 6 | 14 | 0 | 0 | 75.2 | 997 |
| velog | **1728** | 23 / 2 | 0 | 0 | 0 | 1.8 | 10 |
| d2 | 1280 | 0 / 0 | 0 | 0 | 0 | 12.0 | 88 |
| google | **3350** | 2 / 1 | 4 | 2 | 0 | 4.3 | 18 |
| enwiki | **2338** | 17 / 9 | 20 | 0 | 0 | **144.2** | 498 |
| mdn | 1280 | 0 / 0 | 0 | 16 | 0 | 34.9 | 375 |
| docsrs | 1280 | 0 / 0 | 0 | 0 | 0 | 29.8 | 124 |
| rustlang | 1280 | 0 / 0 | 0 | 0 | 0 | 9.0 | 37 |
| github | 1280 | 0 / 0 | 24 | 1 | 0 | **257.2** | 133 |
| hn | 1280 | 0 / 0 | 0 | 0 | 0 | 13.4 | 225 |
| bbc | 1280 | 0 / 0 | 0 | 8 | 0 | 42.1 | 116 |
| apple | **2947** | 1 / 1 | 0 | 3 | 0 | 37.6 | 146 |
| microsoft | **5119** | 15 / 2 | 25 | 0 | 0 | 14.1 | 73 |
| example | 1280 | 0 / 0 | 0 | 0 | 0 | 0.1 | 1 |
| (crates.io, 합계 밖) | 1280 | 0 / 0 | 0 | 1 | 0 | 0.1 | 0 |
| **합계(20곳)** | **넓은 상자 8곳** | | **95**(관찰 요소 3,583 의 0.0265) | 30 | **0** | | 3,583 |

- **판정 규칙(동결)**: "가장 넓은 상자 > 뷰포트" 사이트 = `widest_box` > 1280.5. browser-too(작성자가 정한 폭 — Chrome 도 넓음)도 **센다**(기준 "8곳 → ≤3" 은 사이트 수). 사이트가 빠지는 것은 `widest_box` ≤ 1280 일 때뿐.
- **시간 기준(×1.2)**: enwiki 144.2 → ≤173.0ms · github 257.2 → ≤308.6ms · yna 275.6 → ≤330.7ms(`style_layout_ms`, 같은 기계에서 "후" 라벨로 비교).

**동결 표 2 — 3c 원인표**(가장 넓은 상자의 `widest_origin` 과 폭 출처 표로 묶음. 모양 다섯):

| 모양 | 사이트(가장 넓은 상자) | 원인(진단) | Chrome | 고치는 곳 |
|---|---|---|---|---|
| S1 블록을 품은 인라인 | apple 2,947(`span.footnote-apple-card` 안 `<p>` 둘이 **옆으로** 놓임) · microsoft 5,119·2,423(`span` 안 `div#headerArea`/`#footerArea`) | 인라인 요소가 `is_inline_node` 라 `layout_inline_node`(한 줄 원자)로 놓이고, 블록 자식도 인라인 원자로 옆에 붙는다 — 폭 = 자식 폭의 합 | 인라인을 블록 앞뒤로 쪼개고 블록은 컨테이너 폭 | **3b** |
| S2 `display:none`·out-of-flow 자식이 인라인 폭에 더해짐 | kowiki 2,528(`span.mw-empty-elt` 안 `<style>` 둘 = 1,264 × 2, 상자 자식 0) · google 3,350(`g-popup` 2,110 — 숨은 팝업 내용 합, 추정) | `inline_content_size`·`inline_block_shrink_to_fit_width` 가 `node.children` 을 **거르지 않고** 더한다(`<style>` 글자를 폭으로 잼). 같은 함수의 다른 경로(`layout_inline_sequence_no_wrap`)는 거른다 | 0 | **3c-1** |
| S3 인라인 상자가 줄을 나누지 않음 | enwiki 2,338(참고문헌 `span.reference-text > cite` — 조각 30개가 한 줄) · kowiki 2,010 등(같은 모양 5개) | 인라인 요소는 줄을 나누지 않는 원자다: 폭 = 자식 폭의 합(글자 노드만 부모 폭에서 접힘). `white-space` 무관(`normal`) | 인라인 상자를 줄마다 조각으로 나눔 | **3c-2** |
| S4 작성자가 정한 넓은 폭(browser-too) | naver 1,920(`#ad_premium_area{position:absolute;width:1920px}`, `#wrap{min-width:1340px}`) · korea-kr 1,300(`min-width:1300px` 넷) | 페이지가 뷰포트보다 넓다 | 같음(가로 스크롤) | 없음 |
| S5 CSS 중첩 미지원 | velog 1,728(`.responsive_mainResponsive{width:1728px; @media (max-width:1919px){width:1376px} …}`) | 중첩 `@media` 를 버려 기본 1728px 만 남음 | 1280 에선 1,024px | 없음 — **D7(CSS 중첩은 5차)** |

- 기대: S1(3b)·S2·S3 를 고치면 넓은 사이트는 naver·korea-kr·velog **3곳**(기준 ≤3 을 딱 맞춤 — kowiki 는 S2·S3 둘 다 고쳐야 빠진다). 엔진을 고치는 3c 모양은 **둘**(S2·S3).
- **위험 — S3 가 가장 크다**: 인라인 상자 조각내기. 근사안(3c-2 에서 확정): 줄에 안 들어가는 인라인(원자 아닌) 요소는 자식을 부모 줄 채우기에 **펼쳐** 이어 놓고, 그 요소의 상자는 자식 상자의 합집합(Chrome `getBoundingClientRect` 도 조각의 합집합). 레이아웃 트리 1:1(요소당 상자 하나)은 유지.

**참고 — `obs_u_offscreen_x`(ours) 95 의 출처(추정, 동결 아님)**: microsoft 25(S1) · kowiki 14(S3 참고문헌 링크) · enwiki 20(S3 18 + 머리말 `Create account`/`Log in` 2, 미진단) · google 4(S2 추정) · **github 24 · hani 8 — 넓은 상자 아님, 새 모양 S6**: flex 항목의 `%` 폭 자식이 항목의 최종 폭이 아닌 폭으로 배치됨(github `.menuWrapper{width:100%}` 1,248 > 부모 `.menu` 1,130 → `Sign in` 등 x>1,280; hani `gridMain{width:100%}` 530 안 `article` 874). S1–S3 만으로는 95 → 약 34(N2 목표 ≤28 은 `r4-final` 판정 — S6 없이는 못 맞출 가능성).

**3d·3e 의 코퍼스 대상이 사라짐(진단)**:
- 3d: `cells_zero_width` 가 **20곳 모두 0**. enwiki navbox 그룹 셀 0폭 ~56(`final`)은 2단계 `document.cookie` 뒤 `client-js` 가 navbox 를 접어(`display:none`, Chrome 과 같음) 상자가 없다. 기준 "0폭 0개"는 이미 0, "요소 +11"은 3d 로 낼 수 없다.
- 3e: kakaocorp 는 2단계 진단대로 Nuxt 수화가 멈춰 관찰 요소 2개(SSR `visibility:hidden`), 문서 높이 6,148. 3e 가 바꿀 것이 에이전트에게 안 보인다.

**2단계 후보 — enwiki 목차 토글이 목차 링크를 덮음(진단)**:
- 토글 `button.cdx-button.vector-toc-toggle` 은 `position:absolute; left:calc(-11px); top:1px; min-width:22px`, `.client-js` 규칙이 `display:block`. 포함 블록은 `li.vector-toc-list-item{position:relative}`.
- 우리 상자: **폭 162px**(x 38–200, li 내용 폭 164 − 테두리 2) — Chrome 은 shrink-to-fit 로 ~22px(아이콘 20 + 테두리). 그래서 positioned 토글이 링크 글자(x 60–157) 위를 덮어 `intercepted:other`. 위치(left·top)와 여백은 맞다 — **틀린 것은 폭**.
- 원인: 블록 흐름이 out-of-flow 자식을 `layout_node`(채움 폭)로 놓는다(`block.rs` 블록 흐름 루프의 `is_out_of_flow` 갈래). 인라인 흐름·inline-block 안에서는 `layout_out_of_flow`(블록화 + shrink-to-fit, CSS 2.1 §10.3.7)로 놓는다 — AGENTS.md 의 "out-of-flow 자식은 `layout_out_of_flow`" 규칙을 블록 흐름만 안 지킨다. `left`·`right` 가 둘 다 있으면 Chrome 은 채움(포함 블록 − left − right)인데, 우리는 2패스(`reposition_absolutes`)가 폭을 다시 정하지 않아 오늘은 "부모 폭 채움" 이 우연히 `left:0;right:0` 을 맞힌다.
- **3a–3e 어디에도 안 붙는다** — 따로 적는다(모양 S7 "블록 흐름의 absolute 폭"). 고치면 블록 흐름의 모든 `width:auto` absolute 상자 폭이 바뀐다(넓은 영향 — 새로 닿지 않는 요소가 생길 수 있음).


**P 뒤 결정(사용자 2026-11-29 — "제 권고대로", 부모 세션 권고)**:
- **3d·3e → 5차.** 코퍼스에 대상이 없다: 0폭 셀이 20곳 모두 0(enwiki navbox 는 2단계 쿠키 뒤 접힘), kakaocorp 관찰 요소 2개라 "+11 요소"는 판정할 수 없다. 계획한 테스트 둘은 5차 메모로 남긴다.
- **S7(블록 흐름의 absolute 폭) = 끼워 넣기 1/2.** 블록 흐름의 absolute/fixed 자식도 인라인 흐름처럼 shrink-to-fit. 지정 `width` 나 `left`+`right` 는 그대로 이긴다(CSS 2.1 §10.3.7). 위험: 블록 흐름의 모든 absolute 상자 폭이 바뀜 — 새로 닿지 않는 요소가 생기면 멈추고 묻는다. 목표: enwiki 목차 링크 둘이 다시 닿음.
- **S6(flex 항목 `%` 폭) = 끼워 넣기 2/2 — 3단계 끼워 넣기 예산 소진.** 이유: N2 목표 `offscreen_x` ours ≤28 은 조정 없는 사용자 결정이고, S6 없이는 약 34 로 못 맞춤이 확실하다. 3차 F1b·5f 증폭이 난 크기 탐색 `%` 영역 — `in_intrinsic_probe`·`content_width_value`·`NodeBoundary::legacy_width` 함정을 먼저 읽고, 뒤에 퍼저 3만·시간 ×1.2. **진단 먼저** — 원인이 경계 있는 고침보다 넓으면 고치기 전에 멈추고 보고.
- **순서**: 3a → 3b → 3c(S2 → S3) → S7 → S6. 부분마다 멈추고 보고, 커밋은 부모 세션.

**3a — `display: contents`(라벨 `r4-layout-3a`, 커밋 대기 — 새로 닿지 않는 요소 123 으로 멈춤, 아래)**:
- **펼치는 자리 — 레이아웃 입구 한 곳(설계 결정의 구현 형태)**: 새 `layout/contents.rs`(3b 에서 `layout/box_tree.rs` 로 이름 바꿈). `layout_tree_with_viewport`(레이아웃의 유일한 공개 입구)가 맨 먼저 `flatten_display_contents(root)` 로 스타일 트리를 펼친 **사본**을 만들고, 모든 경로(block·인라인 런·flex·grid·table 레거시와 taffy 브릿지의 `native_child_slots`/`build_taffy_node`/`walk`)가 그 사본만 본다. 펼침 규칙은 `flattened_children()` 하나. 설계 결정은 "경로마다 `flattened_children()` 를 부르게" 였는데, 이렇게 하면 `&[StyledNode]` 를 받는 함수 수십 개의 시그니처를 `&[&StyledNode]` 로 바꾸고 경로마다 호출을 잊지 않아야 한다. 입구 한 번은 **어떤 경로도 펼치지 않은 목록을 볼 수 없게** 만든다(위험 절의 `is_native_block`·`walk` 짝 어긋남이 구조적으로 불가능). 대가: `contents` 가 있는 페이지(6곳)만 스타일 트리 사본 하나(없으면 빌림 — 복사 없음, 한 번 훑기). 테스트 `layout_code_iterates_children_only_through_flattened_children` 는 입구가 펼침을 지나는지, `layout_tree_pass` 를 다른 곳에서 부르지 않는지, 다른 레이아웃 파일이 `"contents"` 키워드를 읽지 않는지(두 번째 펼침 금지)를 소스에서 확인한다.
- **흔적**: 들어 올린 자식은 `StyledNode::contents_ancestors`(새 필드 — 레이아웃 사본에서만 채움, 안쪽 먼저)에 거쳐 온 `contents` 요소를 적는다. 이것을 읽는 곳 셋:
  - 링크 표시(`LinkTarget` — 밑줄·커서): 자기 `href` 가 없으면 `contents` 조상의 `href`(`view::contents_ancestor_href`, 문서를 넘겨받음). 이동 자체는 1b-링크대로 히트 노드의 **DOM** 조상 `href` 라 따로 고칠 것이 없었다.
  - 에이전트 색인: `contents` 요소의 rect = 들어 올린 상자 중 넓이 있는 것의 합집합(`DomIndex::collect_rects`), 숨김·inert 는 들어 올린 상자가 **모두** 그럴 때. 클릭 점은 **넓이 있는 첫 상자**의 보이는 부분(`index::contents_click_rect` — 합집합 중심이 아님), `find_rect` 도 자기 상자가 없으면 합집합.
  - `:hover` 는 고칠 것이 없었다 — 호버 경로가 이미 DOM 경로(`dom_path_for_node`)라 `contents` 조상도 호버된다(테스트로 고정).
- **JS rect**: 상자가 없으니 `getBoundingClientRect` 0·`getClientRects` 빈 목록 — 기존 동작 그대로(테스트로 고정).
- **예외**: 루트 → `block`. `contents` 가 `none` 이 되는 것은 HTML 렌더링 절의 "unusual elements" 목록(`br`·`wbr`·`meter`·`progress`·`canvas`·`embed`·`object`·`audio`·`iframe`·`img`·`video`·`frame`·`frameset`·`input`·`textarea`·`select`) + 인라인 `svg`(이 엔진의 대체 요소). **`<button>` 은 목록에 없다** — 명세·Chrome 모두 `contents` 버튼은 상자 없이 자식을 그린다. 설계의 테스트 이름 `display_contents_on_a_button_acts_as_none` 은 같은 설계의 "역할이 있는 `contents` 요소(버튼 등)는 첫 자식 상자를 누름" 과 어긋나므로, 명세대로 `display_contents_on_a_form_control_acts_as_none`(`input`·`img`·`select` 는 none, `button` 은 자식이 그려짐)으로 바꿨다(부모 확인 필요).
- `@supports (display: contents)` 는 이제 참(`UNRENDERED` 에서 뺌 — AGENTS.md 규칙). mb-engine `supports_unrendered_list_matches_layout` 의 `contents` 단언을 지우고 mb-dom 단위의 기대를 참으로.
- **퍼저**: 넷째 난수 흐름 `contents_rng`(시드 ^ `0xC047_E475`)로 요소마다 8% `display: contents`(폼 컨트롤·대체 요소·중첩 사슬도 자연히 나옴). 커버리지 검사: 200 시드 중 ≥60 케이스. 기존 `DISPLAY` 풀의 `contents`(주 흐름)는 그대로. **긴 실행 3만 무결**(레이아웃 30,000 케이스 99.6s · 실패 0, CSS·이미지 각 3만 실패 0).
- **테스트(+10 → 1308)**: 엔진 6 — `display_contents_children_become_grid_items`(taffy 고유 + 이름 있는 줄로 레거시), `display_contents_children_join_every_layout_path`(flex·인라인 런·블록·표 칸), `display_contents_on_a_form_control_acts_as_none`, `display_contents_on_the_root_acts_as_block`, `display_contents_records_the_lifted_element`, `layout_code_iterates_children_only_through_flattened_children`; 에이전트 2 — `display_contents_link_children_still_navigate`, `display_contents_button_click_point_is_its_first_child_box`(합집합 중심에 덮개, 첫 자식은 안 덮임 — 버블로 버튼 리스너); 런타임 2 — `display_contents_element_has_empty_client_rects`, `display_contents_ancestor_gets_hover_from_its_child`. 골든 `compat4` 그대로(`contents` 없음).
- **코퍼스 `r4-layout-3a`**("전" `r4-layout-p`, 오프라인·release):
  - 견고성 그대로(ok 17 + ok\* 4 · panic·timeout·`[mb-budget]` 0). 요소 목록 diff **없음**(20곳 3,583 그대로).
  - **mdn 본문 3열 ✅**: 미리보기 `compat-cache/previews/r4-layout-3a/mdn.png` — 왼쪽 사이드바 · 가운데 본문(제목·문단) · 오른쪽 "In this article". 문서 높이 10,118 → 5,696, 슬리버 29 → 3, `viewport_elements` 31 → 61, `intercepted` ours 79 → 0(본문이 사이드바 밑에서 나옴).
  - ②(ours): **0.1164 (417) → 0.1281 (459)** · hidden 0 · clipped 76 → **189** · offscreen_x 95 → **93**(google 4 → 2) · intercepted 246 → **177**.
  - 넓은 상자 8곳 그대로(3a 몫 아님). 시간 `style_layout_ms`: enwiki 144.2 → 147.5 · github 257.2 → 265.1 · yna 275.6 → 287.3 — ×1.2 안.
  - **새로 닿지 않게 된 요소 123 — 멈춤(부모 확인)**:
    - **mdn 111(`clipped`) — 받아들임(사용자 2026-11-29, "권고대로")**: 왼쪽 사이드바 `aside#main-sidebar{position:sticky; overflow:auto}` 가 이제 격자 칸 높이(4,856px)로 놓여, 그 아래쪽 목록(높이 9,749)의 링크가 스크롤 상자 밖이다. Chrome 도 같은 모양이다(오히려 사이드바가 뷰포트 높이라 더 많이 잘림) — 전에는 본문이 240px 로 눌리고 사이드바가 안 잘려 **틀린 이유로** 닿았다. 남은 것은 "엔진이 상자 안을 스크롤 못 함"(범위 밖 — 스크롤 컨테이너 안 스크롤)이고, 거절은 "scrollable box" 힌트 + 링크 URL 로 알린다. ②의 `clipped` 76 → 189 의 +113 이 대부분 이것(mdn 11 → 124)이다 — 목표 없는 참고 구성 요소(N2).
    - **apple 11 + google 1(`intercepted:other`)**: `contents` 래퍼가 펼쳐져 메뉴 항목이 Chrome 처럼 **flex 항목**이 됐는데, 항목 폭이 내용보다 좁게(apple "Store" 항목 18px, 안의 목록 47px) 나와 옆 항목이 덮는다. 원인은 **S2**(인라인 폭 측정이 숨은 플라이아웃·팝업 자식까지 더함 → 기준 크기가 부풀고 flex-shrink 가 모두를 같은 비율로 줄임)로 보인다 — S2 고침을 임시로 넣어 보니 apple `Store`·`Mac` 과 google `AI 모드` 가 다시 눌렸다(임시 변경은 되돌림). **결정(사용자 2026-11-29)**: S2(3c-1)를 3b 보다 먼저 하고, 3a 와 S2 를 **한 커밋**으로(main 이 이 12개가 깨진 상태를 갖지 않게).


**3c-1 — S2 인라인 크기 측정이 숨은·out-of-flow 자식을 더함(커밋 대기 — 3a 와 한 커밋 예정. 남은 5개로 멈춤, 아래)**:
- 고침: `inline::takes_inline_space` — `inline_content_size`(인라인 요소의 내용 크기)와 `inline_block_shrink_to_fit_width`(shrink-to-fit 자연 폭)가 `display:none`·absolute/fixed 자식을 건너뛴다(배치하는 `layout_inline_sequence_no_wrap` 은 원래 건너뜀). Chrome 규칙. **유지 결정(사용자 2026-11-29, "권고대로")**.
- **S2 가 드러낸 legacy flex 세로 stretch 버그 — S2 안에서 고침**: legacy `flex.rs` 는 세로(column) flex 항목을 shrink-to-fit 으로 배치한 뒤 **상자 폭만** 컨테이너 폭으로 늘렸다(자식은 좁은 폭 그대로 — 코드 주석에 "toy renderer 근사"로 적혀 있던 것). korea-kr 슬라이더 배너는 흐름 안 내용이 공백뿐이라, S2 뒤 shrink-to-fit 이 10px 이 되어 absolute 슬라이드·조작부가 10px 폭으로 배치되고 조작부 버튼이 0 으로 줄었다(관찰 −7). 이제 늘어날 세로 항목은 **처음부터** 컨테이너 폭으로 배치한다(`layout_grid_item` 의 stretch 경로 — 배치 한 번, 크기 탐색 중엔 안 늘림). Chrome 과 같다. 테스트 `column_flex_stretch_lays_children_out_at_the_stretched_width`(taffy·레거시 둘 다, 고침을 빼면 레거시가 24px 로 실패함을 확인).
- 테스트 +3(S2 2·stretch 1) → **1311**. 퍼저 긴 실행 3만 무결(레이아웃 96.6s · 실패 0, 이미지·CSS 0). `[mb-budget]` 0.
- 코퍼스 **`r4-layout-3c1b`**(S2 + stretch, "전" `r4-layout-p`. 첫 실행 `r4-layout-3c1` 은 stretch 전, 진단용 `-diag-none`·`-diag-oof` 는 필터 반쪽씩):
  - 기대대로: google 넓은 사이트에서 빠짐(3,350 → 1,280) · kowiki 2,528 → 2,007(남은 것 S3) · microsoft 5,119 → 2,423 · apple 11·google 1 다시 닿음 · korea-kr 슬라이더 −7 되돌아옴.
  - ② **0.1248 (437/3,501)** · hidden 0 · clipped 189 · offscreen_x 91 · intercepted 157. 넓은 상자 7곳(naver·korea-kr·kowiki·velog·enwiki·apple·microsoft).
  - 시간 `style_layout_ms`: enwiki 144.2 → 148.8 · github 257.2 → 264.4 · yna 275.6 → **312.9**(한도 330.7 안, 여유 작음).
  - **enwiki 관찰 −83(참고문헌 되돌아가기 링크 `↑`·`a b c`)** — `display:none` 쪽. 링크 안 글자는 `span.mw-linkback-text{display:none}` 이고 보이는 화살표는 `::before` 생성 콘텐츠다(Chrome 은 보이고 눌림). 이 엔진은 생성 콘텐츠를 그리지 않아(D7 범위 밖) 링크가 0×0 이 되어 관찰에서 빠진다. 전에는 숨은 글자 폭으로 **틀린 이유로** 보였다. **결정(사용자 2026-11-29, "권고대로") — 받아들임, D7 의 결과**: 대가는 정직하게 — Chrome 에서는 이 링크들이 보이고 눌리는데, 에이전트는 참고문헌의 되돌아가기 링크(본문 인용 자리로 가는 길)를 잃는다. 5단계 5c 에 확인 항목을 달았다(아래 5c).
  - **남은 것 — S2 범위 밖, 멈춤(부모 확인)**. 다섯 다 S2 가 측정을 Chrome 쪽으로 바로잡자 **legacy flex 행의 크기 배분**(기준 크기·shrink)이 다르게 나와 드러난 것이다. S2 를 고쳐서 맞출 것이 아니고, 같은 flex 크기 영역인 S6 쪽 문제다:
    - **enwiki 2**(`Donate`·`Tools` → `offscreen_x`): 머리말 `div.vector-header-end`(행 flex, 925px) 안 `#p-search.vector-search-box{flex-grow:1}` 가 **983px** 로 행보다 넓게 남아 오른쪽 사용자 링크(`nav.vector-user-links`)가 x 1,294 로 밀림. Chrome 은 검색 상자 안쪽이 `max-width:31.25rem` 이라 사용자 링크까지 한 줄에 들어간다. out-of-flow 필터만 끄면 머리말 시작점이 달라질 뿐(x 640, 사용자 링크 1,623) 더 나쁘다 — 행 flex 가 기준 크기를 "가용 폭으로 자른 shrink-to-fit"으로 잡고 줄이지 않는 것이 원인으로 보인다.
    - **github 2**(`Sponsor`·알림 버튼 → `master branch` 버튼이 덮음): 저장소 머리말이 이미 크게 어긋나 있다(`header` 576×6,162, `Code` 버튼 x 2,041 — S6 진단의 `.menuWrapper{width:100%}` 류). `display:none` 필터 쪽에서 생김.
    - **korea-kr 1**(채용 공고 링크 → 다른 칸의 카드 `압축과 연결로 풀어가는 국토대전환` 이 덮음): 칸 겹침, 미진단(out-of-flow 필터 쪽).
    - **결정(사용자 2026-11-29, "지금 커밋")**: 3a + S2 를 `eb35e2a` 로 커밋, 남은 다섯(enwiki `Donate`·`Tools` · github `Sponsor`·알림 · korea-kr 채용 공고 링크)은 **S6 이 맡는다** — S6 범위에 행 flex 크기 배분(가용 폭으로 자른 기준 크기를 줄이지 않음, github 머리말 `width:100%` 류)을 더하고, **S6 완료 확인 = 이 다섯이 다시 닿음**. 못 고치면 멈추고 묻는다.
    - 요소 diff microsoft `clickable Search Search Microsoft.com` −1 → `button More`·`clickable More` +2 — 새로 닿지 않음은 아니지만 요소 하나가 바뀜(검색 상자 묶음이 사라지고 "More" 메뉴가 생김 — 머리말 항목이 한 줄에 덜 들어가 "More" 로 접히는 페이지 스크립트, 추정).


**3b — 블록을 품은 인라인(S1, 라벨 `r4-layout-3b`, 커밋 대기)**:
- **고침**: 레이아웃 입구 패스(`layout/contents.rs` → **`layout/box_tree.rs`** 로 이름을 바꿈, 입구 함수 `box_tree::prepare`)가 3a 의 펼침과 **같은 사본·같은 걸음**에서 둘째 손질을 한다 — 쪼갤 수 있는 인라인(`display` 가 없거나 `inline` 인 인라인 요소, 아토믹 아님: `img`·`input`·`select`·`textarea`·`button`·`svg`·`br`·`wbr` 제외)이 흐름 안 블록 수준 자식(인라인 아님·`display:none` 아님·float·absolute 아님)을 가지면 그 요소를 **블록 상자**로 배치한다. 자식부터 손질하므로 인라인 사슬(`span > b > div`)도 안쪽부터 블록이 된다. 손질할 것이 없으면 여전히 빌림(복사 0) — 훑기는 3a 와 합쳐 한 번.
- **Chrome 과의 관계**: Chrome 은 인라인을 블록 앞뒤로 쪼갠다(익명 블록 상자). 블록 자식은 컨테이너 폭을 받고, 인라인의 조각은 블록 앞뒤 줄에 놓이며, 인라인의 `getBoundingClientRect` 는 조각의 합집합 = 여기 블록 상자와 같다. 다른 점: 인라인 자신의 테두리·배경을 조각마다 그리지 않고 상자 하나로 그림(근사).
- **테스트 +1 → 1312**: `inline_wrapping_a_block_takes_the_container_width`(bbc 모양 카드 `<a>` 300px · apple 모양 `<p>` 둘이 쌓임 · 인라인 사슬 · inline-block 은 아토믹 그대로 — 고침을 빼면 실패함을 확인). 3a 가드 테스트는 `box_tree::prepare(root)` 를 본다.
- **코퍼스 `r4-layout-3b`**("전" `r4-layout-3c1b`): 요소 diff **없음**, 새로 닿지 않음 **0**.
  - **apple 2,947 → 1,280 · microsoft 2,423 → 1,280 — 넓은 사이트 7 → 5곳**(naver·korea-kr·velog·kowiki·enwiki).
  - microsoft `obs_unreachable` 50 → 3(offscreen_x 23 → 1 · intercepted 27 → 2), 문서 높이 406 → 1,026. bbc intercepted ours 9 → 0(문서 높이 4,974 → 7,230 — 카드가 열 폭으로 쌓임).
  - d2 `text_cut` 5 → 25: 글 요약(`div.post_txt{height:40px; overflow:hidden}` 두 줄 자름)이 이제 카드 폭 590px 로 배치되어 두 줄 넘는 부분이 잘림 — Chrome 과 같은 모양.
  - ② **0.1088 (381/3,501)** · hidden 0 · clipped 189 · **offscreen_x 69** · intercepted 123.
  - `r4-layout-p` 대비: 남은 손실은 받아들인 것(mdn 111 · enwiki 83)과 S6 몫 다섯뿐.
  - 시간 `style_layout_ms`: enwiki 148.2 · github 268.9 · **yna 286.2**(3c1b 312.9 → 줄어듦, 한도 330.7). 퍼저 긴 실행 3만 무결(93.2s · 실패 0). `[mb-budget]` 0.


**3c-2 — S3 인라인 상자가 줄을 나누지 않음(라벨 `r4-layout-3c2`, 커밋 대기)**:
- **진단**: `r4-layout-3b` 의 남은 넓은 상자 중 enwiki 8·kowiki 5 의 시작점이 전부 참고문헌 `span.mw-reference-text > cite`(조각 수십 개가 한 줄). 원인은 인라인 줄 모델: 인라인 요소는 `layout_inline_sequence_no_wrap` 이 배치하는 **줄을 나누지 않는 원자**이고 폭 = 자식 폭의 합(글자 노드만 부모 폭에서 접힘). 그 안의 `doi`·`ISBN` 링크 약 30개가 화면 오른쪽 밖(`offscreen_x`).
- **설계 선택 — 경계 있는 근사(P 메모의 스케치와 다름)**: P 메모는 "줄에 안 들어가는 인라인의 자식을 부모 줄 채우기에 펼치고 상자는 합집합"을 스케치했다. 그것은 줄 채우기가 중첩 요소를 다루고, 줄을 넘는 요소 상자를 다시 짓고, 조각마다 패딩·테두리를 나누는 일이라 **인라인 줄 모델을 넓게 바꾼다**. 대신: **한 줄 전체보다 넓은** 쪼갤 수 있는 인라인 요소(3b 와 같은 판정 — `inline::is_splittable_inline`)는 **자기 줄들을 따로 받는다** — 줄 폭으로 놓이고 안의 내용이 그 안에서 줄바꿈된다(`layout_grid_item` 의 늘림 경로, 안쪽의 너무 넓은 인라인도 한 단계 아래에서 같은 규칙). 상자 = Chrome 조각의 합집합(한 줄보다 긴 것이면 같음). **Chrome 과 다른 점**: 앞 내용이 있던 줄을 이어 쓰지 않고 새 줄에서 시작하고, 뒤 내용도 다음 줄로 간다(참고문헌은 이미 새 줄에서 시작하던 모양). 크기 탐색(`in_intrinsic_probe`) 중엔 쓰지 않는다 — 인라인 내용의 min/max-content 는 그대로(F1b·5f).
- **테스트 +1 → 1313**: `inline_wider_than_its_line_wraps_inside_it`(enwiki 모양 — 참고문헌이 열 폭 안·여러 줄·링크 12개 모두 열 안, 고침을 빼면 실패함을 확인).
- **코퍼스 `r4-layout-3c2`**("전" `r4-layout-3b`): 요소 diff **없음**, 새로 닿지 않음 **0**.
  - **enwiki 2,338 → 1,280 · kowiki 2,007 → 1,280 — 넓은 사이트 5 → 3곳(naver·korea-kr·velog = S4 browser-too 둘 + S5 D7 하나). 완료 기준 "8곳 → ≤3" 맞춤.**
  - `offscreen_x` ours: kowiki 14 → 0 · enwiki 22 → 4 — 합계 **69 → 37**. ② **0.0997 (349/3,501)** · hidden 0 · clipped 189 · intercepted 123.
  - 시간 `style_layout_ms`: enwiki 152.2 · github 260.8 · yna 293.1(한도 173.0 / 308.6 / 330.7 안). 퍼저 긴 실행 3만 무결(99.2s · 실패 0). `[mb-budget]` 0.
  - `r4-layout-p` 대비: 남은 손실은 받아들인 것(mdn 111 · enwiki 83)과 S6 몫 다섯뿐.


**S7 — 블록 흐름의 absolute 폭(끼워 넣기 1/2, 라벨 `r4-layout-s7` — 새로 닿지 않음 4 + 요소 −1 은 사용자 결정으로 처리)**:
- **고침**: `block::layout_out_of_flow_in_block` 하나 — 블록 흐름 루프와 inline-block 의 블록 쌓기 갈래(전엔 absolute 자식이 커서를 밀었다)가 함께 쓴다. `width:auto` 이고 `left`·`right` 가 둘 다 있지 않으면 **shrink-to-fit**(CSS 2.1 §10.3.7): float(3d)처럼 `float_width` 로 폭을 정한 뒤 `layout_node_sized` 로 **블록 의미 그대로** 배치한다. 둘 다 있으면 오늘의 채움(포함 블록 − 삽입값의 근사, 2패스는 폭을 다시 정하지 않음), 지정 폭은 그대로 이김, 표는 블록 경로.
- **첫 시도에서 바꾼 것**: 처음엔 인라인 흐름처럼 `layout_out_of_flow`(inline-block 경로)로 놓았는데, 그 경로는 자식을 전부(공백 글자까지) 세로로 쌓고 인라인 런을 묶지 않아 yna 캐러셀 조작 막대(`.btns-wrap11{display:inline-flex; position:absolute; max-width:200px; height:30px}`)의 버튼이 막대 아래로 떨어져 클립됐다(새로 닿지 않음 14). 블록 알고리즘으로 배치하자 사라졌다.
- **테스트 +1 → 1314**: `block_flow_absolute_is_shrink_to_fit`(enwiki 목차 토글 모양 ≤22px·링크 글자 옆 · 두 삽입값은 채움 · 지정 폭 · `right` 만 = 오른쪽 고정 shrink-to-fit · 흐름 밖 — 고침을 빼면 실패함을 확인).
- **코퍼스 `r4-layout-s7`**("전" `r4-layout-3c2`):
  - **목표 달성: enwiki 목차 링크 `4 Browser market`·`5 Security` 다시 닿음**(2단계에서 받아들인 둘).
  - intercepted ours 123 → **110**(apple 26 → 18 · d2 6 → 0 · enwiki 16 → 14 · yna 29 → 28, korea-kr 12 → 16). ② **0.0960 (336/3,500)** · offscreen_x 37 그대로. 넓은 사이트 3곳 그대로.
  - 시간 `style_layout_ms`: enwiki 159.7 · github 268.4 · yna 284.9(한도 안). 퍼저 긴 실행 3만 무결(94.3s · 실패 0). `[mb-budget]` 0.
  - **멈춘 이유 — 부모 확인**:
    - **korea-kr 새로 닿지 않음 4**(`사실은 이렇습니다 더보기`·`정책주간지 더보기`·`정책포커스 더보기`·`국민이 말하는 정책 더보기` → 오른쪽 칸의 `오피니언 더보기` 가 덮음): `.col_row{position:relative}` 안의 `.more{position:absolute; right:0}`. 왼쪽 칸 flex 항목 `div.sec_col.sec_l` 은 848px 인데 그 안의 `article.col_row` 가 **1,240px**(컨테이너 폭)로 배치되어 있다 — **S6 모양**(flex 항목의 자식이 항목의 최종 폭이 아닌 폭으로 배치됨). 그래서 오른쪽 고정 링크가 x 1,219 — 오른쪽 칸 위 — 에 놓인다. 전에는 링크가 글 폭(1,240)을 채워 클릭 중심이 왼쪽 칸에 떨어져 **우연히** 닿았다. S6 가 글 폭을 848 로 고치면 돌아올 것으로 본다.
    - **d2 관찰 −1**(꼬리말 "맨 위로" 링크 `a.btn_go_top{position:fixed; display:block; height:24px}`, 글자 없음): 보이는 아이콘은 생성 콘텐츠(D7)다. Chrome 은 아이콘 글리프 폭으로 shrink-to-fit 해서 보이고 눌린다. 우리는 내용이 없어 폭 0 → 관찰에서 빠짐(전에는 채움 폭 덕분에 보였다). enwiki 83 과 같은 종류.
    - **결정(사용자 2026-11-29, "권고대로")**: korea-kr 4 는 **S6 완료 확인 목록에 넣는다**(다섯 → 아홉). d2 "맨 위로" 링크 −1 은 enwiki 83 처럼 **D7 의 결과로 받아들이고** 5c 확인 항목에 함께 적는다. S7 은 이 상태로 커밋.


**S6 — flex 항목 `%` 폭 + 행 flex 크기 배분(끼워 넣기 2/2 — 3단계 예산 소진, 라벨 `r4-layout-s6`, 커밋 대기 — 새로 닿지 않음 11 로 멈춤)**:
- **진단(한 원인)**: legacy 행 flex 는 항목을 기준 크기(shrink-to-fit, `%` 폭은 컨테이너 기준)로 **배치한 뒤**, grow·shrink·`flex-basis`·min/max 결과로 **상자 폭만** 바꿨다(`grow_item_main`/`force_item_content_main` — "children … keep their original positions"). 그래서 자식은 기준 크기 폭에 남는다: korea-kr 왼쪽 칸 848px 안의 글 1,240px(→ `더보기` 넷), hani `gridMain` 530px 안의 글 874px, github `.menuWrapper{width:100%}` 1,248px > 줄어든 부모 `.menu` 1,130px(→ 머리말 전체가 어긋나 `Sponsor`·알림이 덮임), enwiki 머리말 끝(`vector-header-end`)이 줄어든 뒤에도 검색 상자는 줄기 전 폭(983px)으로 남아 사용자 링크(`Donate`·`Tools`)를 밀어냄. 3c-1 의 세로 stretch 와 같은 집안(그것은 세로 교차축, 이것은 행 주축).
- **고침(경계 있음 — `flex.rs` 행 경로 하나)**: 행 컨테이너의 1패스는 항목을 **재기만** 한다(`inline::measure_inline_block_node` — 여백·패딩·테두리 + `inline_block_resolved_width`, 배치와 같은 함수·메모 사용, 배치 없음). 기존 grow/shrink/basis/§9.7 동결 루프가 그 크기 위에서 그대로 돌고, 끝난 뒤 항목마다 **한 번** 최종 폭으로 배치한다(`layout_flex_item_at_width` — `layout_inline_block_node_as` 의 `ItemWidth::Exact`). 항목당 배치 한 번 그대로라 중첩 flex 행에서 배치가 곱해지지 않는다. 세로 컨테이너는 그대로(주축 = 높이는 배치가 정함).
- **테스트 +1 → 1315**: `row_flex_item_children_use_its_flexed_width`(줄어든 항목·늘어난 항목의 `width:100%` 자식이 항목의 최종 폭 — taffy·레거시 둘 다, 고침을 빼면 레거시가 400 으로 실패함을 확인).
- **코퍼스 `r4-layout-s6`**("전" `r4-layout-s7`):
  - **완료 확인 — 아홉 모두 다시 닿음**: enwiki `Donate`·`Tools` · github `Sponsor`·알림 · korea-kr 채용 공고 링크 · korea-kr `더보기` 넷. microsoft 요소도 `r4-layout-p` 모양으로 돌아옴(`More` → `Search Search Microsoft.com`).
  - **`offscreen_x` ours 37 → 1**(github 23 → 0 · hani 8 → 0 · enwiki 4 → 0 · google 1 → 0, 남은 하나 microsoft) — **N2 목표 ≤28 맞춤**(판정은 `r4-final`).
  - ② **0.0740 (259/3,499)** · hidden 0 · clipped 183 · offscreen_x 1 · intercepted 75(github 31 → 2 · hani 68 → 48 · korea-kr 21 → 7 · yna 33 → 27 — 사이트 합).
  - 넓은 사이트 3곳 그대로. 시간 `style_layout_ms`: enwiki 154.5 · github 278.5 · yna 290.6(`r4-layout-p` ×1.2 한도 173.0 / 308.6 / 330.7 안). 퍼저 긴 실행 3만 무결(95.4s · 실패 0). `[mb-budget]` 0.
  - **멈춘 이유 — 새로 닿지 않음 11(부모 확인)**. 둘 다 S6 의 바른 폭이 드러낸 **다른 기능의 갭**이다:
    - **korea-kr 8**(머리기사 관련 뉴스 링크 → 아래 분야별 뉴스 링크가 덮음): `.visual_item{position:absolute; top:0; bottom:0}` 안 `.visual_desc{flex:1; overflow:hidden}` 의 제목·요약에 `-webkit-line-clamp:2`. 이제 항목이 바른 폭(428px)이라 글이 더 많은 줄로 감겨 키가 커진다(580px). Chrome 은 ① `line-clamp` 로 두 줄에서 자르고(4차 **범위 밖**, A.3) ② 위·아래 삽입값으로 높이를 320px 로 정한다(우리 2패스는 두 삽입값으로 높이를 정하지 않음). 전에는 항목이 컨테이너 폭으로 잘못 배치되어 글이 짧아서 **우연히** 들어갔다.
    - **yna 3**(꼬리말 경제 메뉴 `부동산`·`취업/창업`·`소비자` → `<div>` 가 덮음): 꼬리말 메뉴 `ul.nav-menu01{display:flex; flex-direction:column; flex-wrap:wrap}`(610px). Chrome 은 열로 감는데 legacy 세로 flex 는 `flex-wrap` 을 안 해서 메뉴들이 컨테이너 아래로 3,000px 넘게 쏟아진다(전부터). S6 이 다른 꼬리말 상자의 폭을 바로잡으며 그 위치에 `<div>` 가 겹치게 됐다.
    - **결정(사용자 2026-11-29, "권고대로") — 11 모두 받아들임**: korea-kr 8 은 `-webkit-line-clamp` 없음 + 두 삽입값으로 absolute 높이를 안 정함(증거: `.visual_item{top:0; bottom:0}` 이 320px 이 아니라 580px, `.visual_desc` 의 제목·요약이 두 줄에서 안 잘림), yna 3 은 legacy 세로 flex 가 `flex-wrap` 을 안 함(증거: `ul.nav-menu01` 610px 안의 메뉴 열 15개가 y 11,413 → 16,000 까지 한 줄로 쌓임). 셋 다 5차 후보로 범위 밖 목록에 넣었다. S6 은 이 상태로 커밋.

### 설계 결정

- **`display: contents` 를 펼치는 자리(리뷰 반영)**: taffy 쪽만이 아니다. 레거시 경로들이 `children` 을 직접 돈다:
  - `flex.rs` 34–62행, `grid.rs` 39–82행, `table.rs` 67–98행, `block.rs` 8곳;
  - 인라인 묶기(`group_block_children`), taffy `native_child_slots`/`build_taffy_node`/`walk`.
  펼침은 **공용 `flattened_children()` 하나**로 하고, 모든 경로가 그 함수만 쓴다(직접 `children` 순회를 grep 으로 막는 테스트 하나).
  - **구현에서 바뀐 형태(3a, 사용자 확인 2026-11-29)**: 경로마다 `flattened_children()` 를 부르지 않고, **레이아웃 입구에서 한 번** 펼친다 — `layout_tree_with_viewport` 가 `layout::contents::flatten_display_contents` 로 스타일 트리 사본을 만들고 모든 경로가 그 사본을 돈다(펼침 규칙은 여전히 `flattened_children()` 하나). 이유: 경로마다 부르면 `&[StyledNode]` 를 받는 함수 수십 개를 `&[&StyledNode]` 로 바꾸고 호출을 하나도 잊지 않아야 한다; 입구 한 번은 어떤 경로도 펼치지 않은 목록을 볼 수 없게 해서 아래 위험(`is_native_block`·`walk` 짝 어긋남)을 구조적으로 없앤다. 대가: `contents` 가 있는 페이지만 스타일 트리 사본 하나(없으면 빌림 — 복사 0, 한 번 훑기). 가드 테스트 `layout_code_iterates_children_only_through_flattened_children` 는 grep 대신 소스를 읽어 입구가 펼침을 지나는지·`layout_tree_pass` 를 다른 곳에서 안 부르는지·다른 레이아웃 파일이 `"contents"` 를 따로 판정하지 않는지(두 번째 펼침 금지)를 본다.
- **`contents` 요소 자신의 흔적**: 상자가 없어도 링크·호버·JS 는 그 요소를 알아야 한다.
  - `<a style="display:contents">` 의 `href` 를 자식이 물려받아야 한다(`collect_link_targets_into` 가 레이아웃 상자 조상으로 href 를 찾으므로, 펼친 자식에 "`contents` 조상" 목록을 단다).
  - `:hover` 경로(`walk_for_hover` 의 경로가 DOM 경로가 되도록)를 맞춘다.
  - JS rect: `getBoundingClientRect` 는 0, `getClientRects` 는 빈 목록 — 인덱스 rect 와 따로.
- **명세의 예외**(CSS Display 부록 B): 대체 요소·폼 컨트롤에서는 `none` 처럼, 루트에서는 `block` 처럼 동작한다. 텍스트 자식은 익명 flex/grid 항목이 된다(우리는 인라인 런을 항목 하나로 둔다).
  - **`<button>` 은 예외가 아니다(3a, 사용자 확인 2026-11-29)**: `none` 이 되는 목록은 HTML 렌더링 절의 "unusual elements"(`br`·`wbr`·`meter`·`progress`·`canvas`·`embed`·`object`·`audio`·`iframe`·`img`·`video`·`frame`·`frameset`·`input`·`textarea`·`select`) + 인라인 `svg`(이 엔진의 대체 요소)다. `button` 은 목록에 없고 Chrome 도 `contents` 버튼의 자식을 그린다 — 아래 "역할이 있는 `contents` 요소(버튼 등)" 항목과도 이래야 맞는다. 테스트 이름 `display_contents_on_a_button_acts_as_none` → **`display_contents_on_a_form_control_acts_as_none`**(`input`·`img`·`select` 는 none, `button` 은 자식이 그려짐).
- **에이전트 인덱스**: 역할이 있는 `contents` 요소(버튼 등)는 관찰에서 안 사라지게 자식 rect 의 합집합을 rect 로 두되, **클릭 점은 넓이가 있는 첫 자식 상자**(합집합 중심이 아님 — 빈 사이를 누를 수 있으므로).
- **3c 는 원인별로**: P 표에서 같은 모양끼리 묶어 하나씩 고친다. 모양 다섯을 넘으면 남은 것은 5차로.
- **3d·3e 는 퍼저와 같이**: 크기 탐색의 `%`·min-content 를 건드려 3차 F1b·5f 류 증폭을 다시 낼 수 있다. 고칠 때마다 퍼저 레이아웃 긴 실행 3만을 돌린다.

### 테스트 (3단계)

`display_contents_children_become_grid_items`(레거시·taffy 둘 다), `display_contents_link_children_still_navigate`, `display_contents_on_a_form_control_acts_as_none`(폼 컨트롤 예외 — 옛 이름 `…_on_a_button_acts_as_none`, 위 설계 결정), `display_contents_element_has_empty_client_rects`, `display_contents_button_click_point_is_its_first_child_box`, `layout_code_iterates_children_only_through_flattened_children`, `inline_wrapping_a_block_takes_the_container_width`, 3c 모양마다 하나, `table_column_has_a_min_content_floor`·`shrink_to_fit_reads_percent_child_width_as_content_width`(**5차 메모 — 3d·3e 를 5차로 옮겨 4차에선 쓰지 않음**). 골든 `compat4` 갱신, 퍼저에 `display: contents` 값 풀.

### 측정·완료 기준 (3단계)

판정 라벨 **`r4-layout-s6`**(3단계 엔진 마지막), "전" **`r4-layout-p`**(2026-11-29, 오프라인·release, 20곳 + crates.io 는 합계 밖). 기준 열은 처음 그대로 두고 판정 열을 붙였다.

| 기준(처음 그대로) | 판정(`r4-layout-p` → `r4-layout-s6`) |
|---|---|
| `obs_u_offscreen_x`(ours) — 3단계 "전" = `r4-layout-p`(`r4-js-sup` 뒤 3단계 P). 목표는 N2 목표 창의 값(출발점: `r4-base` 대비 관찰 요소당 비율 −80% — ②의 판정은 `r4-final`, 이 행은 3단계가 그 몫을 맡았는지 보는 참고) | ✅ **95 → 1**(남은 하나 microsoft). N2 목표 창 ≤28 을 3단계에서 맡음(②의 판정은 여전히 `r4-final`). 단계별 경과: 3a 93 · 3c-1 91 · 3b 69 · 3c-2 37 · S7 37 · S6 1 |
| 가장 넓은 상자 > 뷰포트 — 8곳 → ≤3 | ✅ **8 → 3**(naver 1,920 · korea-kr 1,300 = S4 페이지가 정한 폭, Chrome 도 넓음 · velog 1,728 = S5 CSS 중첩, D7). 빠진 다섯: google(3c-1) · apple·microsoft(3b) · enwiki·kowiki(3c-2) |
| mdn 본문 열 — Chrome 과 같은 3열(미리보기 PNG) | ✅ 왼쪽 사이드바 · 가운데 본문 · 오른쪽 "In this article". 미리보기 "전" `compat-cache/previews/r4-layout-p/mdn.png`(본문 ~240px 로 눌리고 사이드바가 덮음) → 3a 뒤 `previews/r4-layout-3a/mdn.png` → 최종 `previews/r4-layout-s6/mdn.png`(같은 3열) |
| enwiki navbox 그룹 셀 — 0폭 0개, 요소 +11 | **판정 안 함 — 3d 와 함께 5차로(사용자 2026-11-29)**: 코퍼스에 대상이 없다(`r4-layout-p` 의 0폭 셀은 20곳 모두 0 — 2단계 쿠키 뒤 navbox 가 접힘). 옛 기준은 그대로 남긴다 |
| 에이전트 영향 기준(공통) — 새로 닿지 않게 된 요소 0 | ✅ **사용자가 받아들인 목록 밖에서는 0**. 받아들인 것(관찰에서 빠짐 포함): **mdn 111**(3a — 사이드바가 자기 높이의 스크롤 상자가 되어 아래쪽 링크가 잘림, Chrome 과 같은 모양 · 2026-11-29) · **enwiki 83**(3c-1 — 참고문헌 되돌아가기 링크, 보이는 것은 `::before` 생성 콘텐츠 = D7 · 2026-11-29 · 5c 확인 항목) · **d2 1**(S7 — 꼬리말 "맨 위로" 링크, 아이콘은 생성 콘텐츠 = D7 · 2026-11-29 · 5c 확인 항목) · **korea-kr 8 + yna 3**(S6 — `line-clamp`·두 삽입값 높이·세로 `flex-wrap` 갭, 5차 후보 · 2026-11-29). 2단계에서 받아들인 enwiki 목차 둘은 S7 로 **다시 닿음**. 관찰 요소 3,583 → 3,499(enwiki −83 · d2 −1). ② ours **0.1164 (417) → 0.0740 (259)** · hidden 0 → 0 · clipped 76 → 183 · offscreen_x 95 → 1 · intercepted 246 → 75 |
| 견고성 — 퍼저 긴 실행 무결, `[mb-budget]` 0, enwiki·github·yna 스타일+레이아웃 시간이 `r4-layout-p` ×1.2 안 | ✅ 퍼저 긴 실행 3만을 부분마다 돌려 모두 무결(3a·3c-1·3b·3c-2·S7·S6 — 마지막 95.4s · 실패 0). `[mb-budget]` 0 · panic·timeout 0 · nav-fail 0. `style_layout_ms` enwiki 144.2 → 154.5(한도 173.0) · github 257.2 → 278.5(308.6) · yna 275.6 → 290.6(330.7) |

**3단계 완료(2026-11-29)** — 끼워 넣기 **2/2 사용**(S7 블록 흐름 absolute 폭 · S6 flex 항목 `%` 폭 + 행 flex 크기 배분). 3d·3e 는 5차. 테스트 1298 → **1315**(+17: 3a 10 · 3c-1 3 · 3b 1 · 3c-2 1 · S7 1 · S6 1). 골든 `compat4` 는 3단계 동안 **바뀌지 않았다**(부록 E — 픽스처에 `display: contents`·넓은 상자 모양이 없음).

### 위험 (3단계)

- **넓은 상자 원인이 하나가 아님**: 모양 다섯 규칙으로 끊는다.
- **`display: contents` 와 경계 잎**: `is_native_block` 이 자식 목록을 보므로 펼친 목록과 어긋나면 브릿지가 틀린 노드를 짝짓는다. 공용 함수 하나로 막는다.

### 노력 (3단계)

M (5일): 3a 2일(리뷰 반영 — 레거시 경로·링크·호버·rect), 3b 0.5일, 3c 진단 0.5일 + 고침 1.5일, 3d·3e 0.5일.

---

## 4단계 — 셀렉터

### 목표

남은 의사 클래스 중 **작고 확실한 것**을 맞게 매칭하거나 "유효·매칭 없음"으로 받아 규칙을 살린다. `:has()` 는 뺀다(D7).

### 세부 항목과 설계

| 의사 클래스 | 규칙(`final`) | 매칭(리뷰 반영) | 에이전트 의미 |
|---|---:|---|---|
| `:lang()` | 1,228(apple 1,208 · enwiki 20) | 언어 = 가장 가까운 조상의 `xml:lang`(이긴다) 또는 `lang`(`lang=""` 은 "모름"으로 상속을 끊음). 없으면 `<meta http-equiv=content-language>`(값이 하나일 때만), 그다음 HTTP `Content-Language`(하나일 때만). 비교는 대소문자 무시, 하위 태그 경계 일치(`en` 은 `en-US` 에 맞고 `eng` 에는 안 맞음), 쉼표 목록 | **거의 없음**: 원문의 `:lang()` 인자 1,648개 중 zh 570 · ja 234 · ko 170 · ar 136 · th 122 … 인데 페이지는 `en-US` |
| `:target` | 88 | URL 프래그먼트의 `id`(없으면 `<a name>`) 요소. 같은 문서 해시 이동마다 `Document::touch()` + 뷰 캐시 키. **`pushState` 로는 안 바뀐다**(명세) | apple 지역 내비 메뉴 상태, 각주 강조 — 낮음~중 |
| `:popover-open` | 9(github) | Popover API 가 없으니 항상 거짓(유효). **UA 숨김 규칙 둘을 같은 커밋에서 더한다**: `[popover]:not(:popover-open):not(dialog[open]){display:none}` 와 닫힌 대화상자 `dialog:not([open]){display:none}`. 지금 `style/defaults.rs` 433–441행 `is_hidden_by_ua` 에 둘 다 없어 **닫힌 팝오버·대화상자가 관찰된다** | 닫힌 팝오버·`<dialog>` 내용이 관찰에서 빠짐 — 에이전트에 보이는 고침 |
| `:indeterminate` | 8 | 체크박스는 IDL `indeterminate` 가 생기기 전까지 거짓, 라디오 그룹 전체 미선택·값 없는 `<progress>` 는 참 | 낮음 |
| `:placeholder-shown` | 4 | `placeholder` 가 있고 **현재 값**이 빈 `input`/`textarea`. 입력마다 `touch()` | 낮음 |
| `:read-only`/`:read-write` | 5 | read-write = 편집 가능한 텍스트 컨트롤(체크박스·라디오·`select`·버튼 제외, `readonly`·`disabled` 아님)·`contenteditable` | 낮음 |
| `:dir()` | 5 | `dir` 조상 사슬, `dir=auto`(첫 강한 방향 글자)·`<bdi>` 처리, 없으면 ltr | 낮음 |
| `:defined` | 2(github) | 2c 의 정의 상태. 일반 요소는 참. 커스텀 요소의 정책은 **N5** | N5 |
| 나머지(`:invalid` 4 · `:host` 3 · `:-webkit-autofill` 2 · `:modal` 1 · `:window-inactive` 1 …) | ≤4씩 | `:-webkit-autofill`·`:modal`·`:window-inactive` 는 항상 거짓(유효), `:invalid` 는 `required` + 빈 값만 | 무시할 만함 |

- **`:target`·`:placeholder-shown` 은 상태 의사 클래스**라 3차 4b 처럼 리비전·뷰 캐시 키를 지킨다(AGENTS.md 해당 절에 한 줄).
- **4단계 P**(라벨 `r4-sel-p`): `:not(:defined)` 와 숨김(`visibility:hidden`/`display:none`/`opacity:0`)을 함께 쓰는 규칙 수, 그리고 그 규칙에 맞을 커스텀 요소 수를 사이트별로 센다. 이 측정 뒤 N5 를 사용자가 고르고, 그 전에는 `:defined` 를 구현하지 않는다.

### 4단계 구현 메모 (2026-11-29)

**P — probe 변경·N5 측정(라벨 `r4-sel-p`, 커밋 대기)**. 엔진은 HEAD `f55d81a`(3단계 끝 그대로 — 엔진 코드 변경 없음), 캐시는 동결 캐시(보충 ② 뒤). 오프라인·release.

- **probe 변경**(`compat_probe.rs` + 새 `compat_support/defined_probe.rs`). 다른 파일·열을 다 쓴 **뒤 맨 마지막에** 돈다(시트를 고쳐 쓰고 DOM 에 표시를 달기 때문 — 옛 열·`elements.txt`·`unreachable.txt` 는 그 전에 확정). 새 파일 `defined.txt`, 열은 **맨 뒤에**(3단계 P 열 뒤) 열넷:
  - 방법 — **what-if 고쳐 쓰기**: 엔진은 `:defined` 를 모르는 의사 클래스로 보고 규칙을 통째로 버린다(AGENTS.md "CSS 파서는 조용히 버린다"). probe 가 페이지 CSS(외부 시트 + DOM 의 `<style>` 글)를 `:not(:defined)` → `[data-mb-p-undef]`, 그 밖의 `:defined` → `:not([data-mb-p-undef])` 로 바꿔 쓰면(명시도 같음 — 의사 클래스·속성 모두 (0,1,0)) 그 규칙들이 살아난다. 그 위에서 두 번 관찰한다:
    - **나**(항상 참): 어떤 요소에도 표시가 없다.
    - **가**(명세): 불러오기 끝에 연결돼 있고 정의되지 않은(`customElements.get(이름)` 이 없음) 커스텀 요소에 표시를 단다. 커스텀 요소 = 이름에 `-`, 소문자로 시작, 대문자 없음, SVG/MathML 예약 이름 8개 아님. 업그레이드에 실패한("failed") 요소는 정의 상태가 이름 단위라 가려내지 않는다(참고).
  - `def_rules` — 원문 규칙 중 셀렉터에 `:defined` 가 있는 규칙(probe 의 중괄호 스캐너, `@media`·`@supports`·`@layer` 안 포함, 중첩 블록을 품은 규칙 = CSS 중첩 D7 은 빼고 `defined.txt` 에 수만).
  - `def_hide_rules` — 그중 셀렉터에 `:not(:defined)` 가 있고 블록에 숨김 선언(`visibility:hidden` · `display:none` · `opacity:0`/`0%`)이 있는 규칙. `def_hide_live` — 그중 `:defined` 만 고치면 파싱되는 규칙(다른 막는 것이 없음).
  - `undef_ce` · `undef_ce_tags` — 정의 안 된 연결된 커스텀 요소 수·태그 수.
  - `def_matched` · `def_matched_ce` — 가 에서 살아난 숨김 규칙에 맞는 요소(`querySelectorAll`, 트리 전체) · 그중 정의 안 된 커스텀 요소 자신. `def_matched_rendered` — 맞는 요소 중 나 의 스타일 트리에 있고 `visibility` 로 숨지 않은 것(= 가 가 새로 숨길 것).
  - `def_na_plus` · `def_na_minus` — 관찰 요소(전체 페이지) **현재 → 나**: `:defined` 양성 규칙이 살아난 몫.
  - `def_ga_lost` · `def_ga_gained` — 관찰 요소 **나 → 가**(같은 문서라 노드 id 로 비교). `def_ga_lost_d3` — 잃은 것 중 가장 가까운(자기 포함) 정의 안 된 커스텀 요소의 태그 분류가 `module` 또는 `unseen-modpage` 인 것.
  - `module_scripts` — 페이지의 `<script type=module>` 중 캐시에 본문이 있는 수/전체(인라인 모듈은 있음으로 셈).
- **태그 분류**(정의 안 된 태그마다 — 스크립트 원문에서 이름이 따옴표 리터럴 `"x-a"`·`'x-a'`·`` `x-a` `` 로 나오는지): `module`(모듈 스크립트에만) · `classic`(클래식 스크립트에만 — 우리 JS 갭) · `both` · `unseen-modpage`(어디에도 없음, 페이지에 모듈 스크립트 있음 — 캐시에 없는 모듈 청크 또는 클래스 이름에서 태그를 만드는 방식(Catalyst `@controller`)으로 추정) · `unseen`(어디에도 없음, 모듈도 없음). 모듈 원문은 진입 파일만 본다(그 파일이 `import` 하는 청크는 캐시에 없을 수 있음).

**동결 표 — N5 판정 틀(결과를 보기 전에 동결, 2026-11-29)**. 표는 사이트별로 위 열을 그대로 옮긴다(규칙 표: `def_rules` · `def_hide_rules` · `def_hide_live`; 요소 표: `undef_ce`/`undef_ce_tags` · `def_matched`/`def_matched_ce`/`def_matched_rendered` · `def_ga_lost`(분류별: `module`+`unseen-modpage` = D3 · `classic`+`both` = JS 갭 · `unseen` = Chrome 에서도 정의 안 됨으로 봄) · `def_ga_gained` · `def_na_plus`/`def_na_minus` · `module_scripts`). 권고 규칙:
- R1. `def_ga_lost` 합 0 → **가**(명세 그대로, 관찰 비용 없음).
- R2. 잃은 것 중 D3 또는 JS 갭 몫이 1 이상 → **나**(Chrome 은 정의해서 보여 주는 요소를 우리만 숨김 — 관찰 계약이 Chrome 과 어긋남). 숫자는 `unseen` 몫과 함께 적는다.
- R3. 잃은 것이 모두 `unseen` → **가**(Chrome 에서도 숨는 것이 맞음), 단 잃은 요소를 눈으로 본다.
- 나 의 비용(`def_na_plus`/`def_na_minus`)은 가 에도 똑같이 들어 있다(일반 요소는 둘 다 참) — 판정에 쓰지 않고 4d "후" 의 예상 diff 로 적는다.

**P 결과(`r4-sel-p`, 2026-11-29)**:
- **견고성·옛 열**: `r4-layout-s6` 대비 시간 열(`*_ms`) 빼고 **모든 열이 같다**. `compat-corpus.sh diff r4-layout-s6 r4-sel-p` 는 비어 있다(요소 diff 없음, 새로 닿지 않음 0). ok·ok\* 도 그대로다.
- **규칙 표**(`def_*` 가 0 이 아닌 곳만 — 나머지 18곳은 전부 0):

  | 사이트 | `def_rules` | `def_hide_rules` | `def_hide_live` | 규칙 원문 |
  |---|---:|---:|---:|---|
  | github | 2 | **0** | 0 | `themed-picture:defined{visibility:hidden}`(**양성** 숨김 — 정의되면 숨음) · `query-builder:not(:defined) .QueryBuilder-Input{color:…}`(숨김 아님) |

  교차 확인: `css.txt` 의 `:defined` 몫 버린 규칙도 github 2 뿐이다. 동결 캐시의 **모든 본문**(CSS·JS 1,089개)을 `:defined` 로 찾아도 CSS 는 github `global-*.css` 하나뿐이다. 나머지는 JS 둘이다: github `core-*.js` 의 `matches(":defined")`·`":not(:defined)"` 셀렉터 조립(**모듈 — 돌지 않음**), bbc `require.js` 의 변수 이름 `defined`.
- **요소 표**:

  | 사이트 | `undef_ce` / 태그 | 분류(태그 수) | `module_scripts` | `def_matched` / `_ce` / `_rendered` | `def_ga_lost`(D3 · JS 갭 · unseen) / `def_ga_gained` | `def_na_plus` / `def_na_minus` |
  |---|---|---|---|---|---|---|
  | github | 10 / 6 | module 4(`cookie-consent-link`·`ghcc-consent`·`react-app`·`turbo-frame`) · unseen-modpage 2(`react-partial`·`tool-tip`) | 6/6 | 0 / 0 / 0 | **0**(0 · 0 · 0) / 0 | 0 / 0 |
  | mdn | 22 / 14 | module 1 · unseen-modpage 13(모두 `mdn-*`) | 5/5 | 0 / 0 / 0 | **0** / 0 | 0 / 0 |
  | google | 10 / 3 | unseen 3(`g-menu` 등) | 0/0 | 0 / 0 / 0 | **0** / 0 | 0 / 0 |
  | 그 밖 17곳 | 0 | — | naver 2/2 · bbc 1/1 · apple 5/5 · 나머지 0/0 | 0 | 0 | 0 |

  정의 안 된 커스텀 요소는 42개(3곳)다. 그 요소들을 `:not(:defined)` 로 숨기는 규칙이 코퍼스에 없어서, 가 로 바꿔도 아무것도 숨지 않는다.
- **N5 판정(동결 규칙 R1)**: `def_ga_lost` 합 **0** → **가 권고**. 코퍼스 20곳에서 가·나의 관찰 차이는 0 이다. 둘이 갈리는 곳은 github `themed-picture:defined{visibility:hidden}` 하나다. 가 에서는 `themed-picture` 가 영원히 정의되지 않으니(모듈, D3) 숨지 않는다. Chrome 은 정의해서 숨긴다. 나 에서는 Chrome 처럼 숨는다. 그런데 이 페이지에 `themed-picture` 요소가 없어서 요소 수로는 0 이다.
  - 가 의 남는 위험(코퍼스 밖): Lit·Shoelace 류 사이트의 `:not(:defined){visibility:hidden}` 이 모듈 문서에서 **영원히** 숨긴다. 코퍼스에는 그런 규칙이 0 이라 잴 수 없었다. 모듈(D3)이 생기면 저절로 맞아진다.
  - 나 의 남는 위험: 위 양성 숨김 규칙처럼 "정의되면 바꾸는" 규칙이 정의 전 모습 대신 정의 뒤 모습으로 바로 적용된다.
- **4단계 시간 기준**(완료 기준 ×1.1): `style_ms` github **184.4** → ≤202.8, apple **16.3** → ≤17.9(`r4-layout-s6` 은 192.0·16.8 — 실행 사이 흔들림 ±4%). `style_layout_ms` 는 참고로 github 269.7 · apple 42.3.

**4a — `:popover-open` + UA 숨김 규칙 둘(라벨 `r4-sel-4a`, 커밋 대기)**. "전" = `r4-sel-p`.
- **엔진**:
  - `css/selector.rs` 가 `:popover-open` 을 파싱한다(`NonTSPseudoClass::PopoverOpen`).
  - `dom_select.rs` 는 항상 거짓을 준다(Popover API 없음).
  - `style/defaults.rs` `is_hidden_by_ua` 에 `dialog:not([open])`·`[popover]:not(:popover-open):not(dialog[open])` 를 더했다. 기존 `[hidden]`·`<template>` 과 같은 UA 단계라 작성자 CSS(`#x{display:block}`)가 이긴다.
- **테스트(+2 → 1317)**: `actions.rs` 의 새 `/selectors` 페이지에 `closed_popover_is_hidden_by_the_ua_rule` 를 더했다. 닫힌 팝오버는 빠지고, 작성자가 보인 팝오버와 열린 `dialog[popover]` 는 남는다. `.x:popover-open, .gone{display:none}` 의 `.gone` 이 숨으면 규칙이 살았다는 뜻이다. `closed_dialog_is_hidden_by_the_ua_rule` 도 더했다.
- **골든**: `compat4` 7번 "Popover tip" 이 사라졌다(부록 E 기대대로). 두 관찰 모두 요소가 하나씩 줄고 `page_height` 가 432 → 390 이 됐다. 다른 변화는 없다.
- **코퍼스 `r4-sel-4a`**: 요소 diff 없음, 새로 닿지 않음 0. `observation.txt` 는 모든 사이트에서 바이트까지 같다. 옛 열 변화는 github 하나다.
  - 버린 규칙 ours 115 → **106**(`:popover-open` 9 살아남).
  - `@supports not selector(:popover-open)` 2블록이 참에서 **거짓**으로 바뀌었다(`supports_applied` 19 → 17 — Chrome 과 같음).
  - `style_ms` github 184.4 → 190.7(×1.03 — 워크스페이스 테스트와 동시에 돌림), apple 16.3 → 16.4.
- **완료 기준 "닫힌 팝오버가 관찰에서 빠짐(github)"**: 동결 캐시의 github HTML 에는 `[popover]` 가 하나뿐이고 `<dialog>` 는 0 이다. 그 하나(`tool-tip` "Dismiss alert", `popover=manual`)는 `div[hidden]` 플래시 안에 있어서 **"전"에도 관찰되지 않았다**. 그러니 코퍼스에서 빠질 것이 없다. 판정은 골든 7번과 위 테스트 둘로 갈음한다. 위 표의 "닫힌 팝오버·대화상자가 관찰된다"는 동결 캐시의 github 에는 해당하지 않았다(픽스처에만).
- ~~알려진 갭: `popovertarget`·`showPopover()`·`showModal()` 이 없다~~ → **4a′ 가 메움**(아래). 4a 만으로는 닫힌 대화상자·팝오버가 숨기만 하고 열 길이 없었다. 4a 전에는 틀렸어도 내용이 보이고 눌렸다. 그래서 `showModal()` 로 여는 로그인 대화상자나 `popovertarget` 메뉴 같은 흔한 실사이트 모양이 깨진다(부모 세션 지적, 2026-11-29).

**4a′ — 대화상자·팝오버 열기(4단계 끼워 넣기 1/2, 라벨 `r4-sel-4a2`, 커밋 대기 — 4a 와 한 커밋)**. 이름·이유: 위 4a 의 위험. 결정은 사용자 "4a′ 넣고 커밋"(2026-11-29)이다. **표 밖 API 로 세지 않는다** — 이미 있는 요소의 빠진 멤버이기 때문이다(2단계 `isConnected` 와 같은 규칙).
- **상태는 한 곳**:
  - 대화상자의 상태는 `open` **속성**이다(HTML 그대로). `open` IDL 은 이미 반사되는 불리언이다.
  - 팝오버의 상태는 `Document::popover_open`(노드 집합)이다. HTML 도 이것을 속성이 아니라 요소 상태로 둔다. `:popover-open`(`dom_select`)과 UA 규칙(`is_hidden_by_ua`)이 둘 다 이것만 읽는다.
  - `set_popover_open` 이 바뀔 때만 `touch()` 하므로 재스타일·뷰 캐시가 따라온다(AGENTS.md "상태 의사 클래스").
- **JS**(새 `js/popover.rs` — 타이머·이벤트 뒤, `customElements` 앞에 등록. 내장은 부트스트랩 때 붙잡는다):
  - `HTMLDialogElement`:
    - `show()` 와 `showModal()` 은 `open` 을 단다.
    - `showModal()` 은 이미 비모달로 열렸거나, 연결 안 됐거나, 열린 팝오버이면 `InvalidStateError` 를 던진다. 이미 모달이면 아무것도 안 한다. `show()` 는 모달로 열린 대화상자에서 `InvalidStateError` 를 던진다.
    - `close(값?)` 은 `open` 을 떼고 `returnValue` 를 정한 뒤, 다음 작업에서 버블하지 않는 `close` 를 낸다(이벤트 경로 `dispatchEvent`).
    - 대화상자 래퍼는 `HTMLDialogElement.prototype` 을 잇는다(`element.rs` `protoFor` — 이것만 태그별 프로토타입이고, 그 위로 `HTMLElement.prototype` 이 이어진다). 그래서 `instanceof HTMLDialogElement` 가 참이고 `div.showModal` 은 `undefined` 다.
  - 팝오버(모든 HTML 요소):
    - `popover` IDL(반사, 열거형 — `""`/`auto` → `auto`, `hint`, 나머지 `manual`).
    - `showPopover()`·`hidePopover()`·`togglePopover(force | {force})`. `popover` 가 없으면 `NotSupportedError`, 연결 안 된 요소를 열면 `InvalidStateError` 를 던진다.
    - `beforetoggle`(열 때 취소 가능, `oldState`/`newState`)과 다음 작업의 `toggle` 을 낸다.
  - 선언형 단추: `<button>`·`<input type=button|submit|reset|image>` 의 `popovertarget`(+ `popovertargetaction` show/hide/그 밖 toggle)이다.
    - 클릭 경로(`state::find_popover_invoker`)에서 같은 히트로 정한다. 사람 클릭과 에이전트 클릭이 똑같이 지난다.
    - `preventDefault` 했거나, 폼을 제출하는 단추이거나, `disabled` 이면 건너뛴다.
    - 실행은 `JsRuntime::invoke_popover` → 같은 JS 경로다(이벤트 포함).
  - `popover` 세터는 속성을 쓰므로 커스텀 요소 반응 감싸기 목록(`custom_elements.rs` `reflected`)에 더했다(AGENTS.md 2c).
- **뺀 것(알려진 갭)**:
  - 모달의 top layer·바깥 inert·`::backdrop`·포커스 이동이 없다.
  - Escape 로 닫기·`cancel` 이 없다. 기존 Escape 입력에 붙이는 게 싸지 않았다.
  - `popover=auto` 의 light dismiss·다른 auto 팝오버 닫기가 없다.
  - `<form method=dialog>` 가 없다(지금처럼 제출을 건너뜀).
  - 문서에서 떼어 낸 열린 팝오버도 상태가 남는다(HTML 은 닫음).
  - JS `el.click()` 의 기본 동작이 없다(기존 갭).
- **테스트(+4 → 1321)**:
  - `actions.rs` 의 새 `/opening` 페이지에 둘: `dialog_show_modal_makes_its_content_observable_and_close_hides_it`(에이전트가 "Sign in" 을 누르면 입력칸이 관찰되고, "Done" 을 누르면 사라지며, `close` 가 `returnValue` 와 `instanceof` 를 적는다), `popovertarget_button_toggles_the_popover_for_an_agent_click`(토글 둘, `hide` 동작).
  - `js_api.rs` 에 둘: `show_popover_matches_popover_open`(`querySelectorAll(':popover-open')`·`matches`·`getComputedStyle().display` 가 none ↔ block, 취소된 `beforetoggle`, 이벤트 순서, `NotSupportedError`, `popover` IDL), `dialog_show_modal_refuses_an_already_open_dialog`(위 단순한 경우들).
  - `compat4` 골든은 늘리지 않았다 — 별도 픽스처가 더 자연스럽다.
- **코퍼스 `r4-sel-4a2`**("전" `r4-sel-4a`): 시간 열 빼고 **모든 열이 같다**. `observation.txt` 는 모든 사이트에서 바이트까지 같고, 요소 diff 없음, 새로 닿지 않음 0 이다(코퍼스에 여는 대화상자·팝오버가 없음 — 4a 의 측정과 같음). `style_ms` github **185.3**(`r4-sel-p` 184.4 의 ×1.00) · apple **16.9**(×1.04) — ×1.1 안이다. 테스트와 따로 돌렸다.

**4b — `:target`(라벨 `r4-sel-4b`, 커밋 대기)**. "전" = `r4-sel-4a2`.
- **상태는 한 곳**: `Document::target`(`set_target` 이 바뀔 때만 `touch()` — 리비전이 뷰 캐시 키라 캐시도 따라온다). `dom_select` 의 `:target` 은 이것만 읽는다.
- **정하는 곳은 `BrowserState::indicate_fragment` 하나**이고, 세 곳에서 부른다:
  - 불러오기: 스크립트가 다 돈 뒤 `DOMContentLoaded` 앞에서 부른다. 그때 못 찾았으면 `load` 뒤에 한 번 더 부른다(HTML "try to scroll to the fragment").
  - 같은 문서 링크(`navigate_to_fragment`): `hashchange` 앞에서 부른다.
  - 같은 문서 뒤/앞 이동: 프래그먼트가 바뀌었을 때만 부른다.
- **`pushState`·`replaceState` 는 부르지 않는다**(HTML — 프래그먼트로 스크롤하지 않음). 그래서 URL 은 `#c` 가 돼도 `:target` 은 그대로다. 이 엔진에는 `location.hash =` 세터가 없다(기존 갭 — `location` 은 읽기만 함).
- **찾기**("find a potential indicated element"): 프래그먼트 그대로의 `id`, 그다음 퍼센트 디코딩한 `id`, 그다음 `<a name>`(디코딩한 값)이다. 빈 프래그먼트는 대상이 없다.
- **문서 밖 고침 하나(계획 밖 — 부모에게 알림)**: `navigation.rs` `keep_fragment`.
  - 프래그먼트는 요청으로 나가지 않아서 응답 URL(`final_url`)에서 빠져 있었다. 그래서 `…/page#b` 로 불러도 `current_url`·에이전트의 `url:` 줄에 `#b` 가 없었다.
  - 이제 응답·리다이렉트 대상에 프래그먼트가 없으면 요청의 것을 잇는다(Fetch 리다이렉트 프래그먼트 상속). `:target` 의 "불러오기" 경로에 꼭 필요하다.
  - 코퍼스 URL 에는 프래그먼트가 없어서 영향이 0 이다.
- **테스트(+1 → 1322)**: `actions.rs` 새 `/target` 페이지에 `target_follows_fragment_navigation_but_not_push_state` 를 더했다. `#b` 로 불러오면 B 가 보인다. 링크 `#a` 를 누르면 A 가 보인다. `pushState('#c')` 뒤 URL 은 `#c` 지만 A 그대로다. 뒤로 두 번 가면 B 가 보인다. `#d` 는 `<a name=d>` 다. `report.rs` 막는 것 테스트의 예시 `:target` 은 `:frob` 로 바꿨다(이제 유효하므로).
- **코퍼스 `r4-sel-4b`**:
  - **`:target` 몫 요소 diff 판정: 0** — 요소 diff 없음, 새로 닿지 않음 0, `observation.txt` 모든 사이트 같음. 코퍼스 URL 에 프래그먼트가 없으니 `:target` 은 아무것도 맞지 않는다. 살아난 `:not(:target)` 규칙도 관찰을 바꾸지 않았다.
  - 버린 규칙 ours 가 **88 줄었다**(A.4 의 88 그대로): apple 1,307 → 1,235(−72), github 106 → 97(−9), docsrs 8 → 5(−3), enwiki 31 → 29, mdn 20 → 18.
  - apple 버린 선언 ours 194 → 198(+4)이다. 살아난 규칙 안 선언이라 정상이다(5단계 "전"에 들어감).
  - `style_ms` github **185.6**(×1.01) · apple **16.3**(×1.00).

**4c — 나머지 의사 클래스(라벨 `r4-sel-4c` · 메모 뒤 `r4-sel-4c2` — 시간 기준 걸림 → 사용자가 받아들임 2026-11-29)**. "전" = `r4-sel-4b`.
- **매칭**(`dom_select.rs`, 파싱은 `selector.rs` — 함수형은 `parse_non_ts_functional_pseudo_class`):
  - `:lang(a, "b")`: 언어는 `Document::language_of` 가 정한다. 가장 가까운 `xml:lang`(같은 요소의 `lang` 을 이김), 그다음 `lang` 이다. `lang=""` 은 "모름"이라 걷기를 멈춘다. 둘 다 없으면 `Document::default_language` 다.
    - 비교는 대소문자를 무시하고 하위 태그 경계에서 끊는다(`en` 은 `en-US` 에 맞고 `eng` 에는 안 맞음). `*` 는 아무 언어에나 맞는다.
    - 기본 언어는 마지막 `<meta http-equiv=content-language>`(쉼표가 없을 때 첫 토큰), 그다음 HTTP `Content-Language`(하나일 때만)다. 헤더는 `LoadedDocument` → `HistoryEntry` → `BrowserState::content_language` 로 가고, 설치 때 `apply_default_language` 가 문서에 넣는다(뒤로 가기도 헤더를 지킴).
    - 요소별 언어는 리비전마다 메모한다(`LanguageMemo` — 아래 시간 참고).
  - `:dir(ltr|rtl)`: `dir=ltr|rtl` 이 이긴다. `dir=auto` 와 `dir` 없는 `<bdi>` 는 첫 강한 방향 글자로 정한다(입력칸은 값, 그 밖은 자손 글자 — `bdi`·`script`·`style`·`textarea`·자기 `dir` 가 있는 요소는 건너뜀). 강한 글자가 없으면 ltr 이다. 그 밖의 값은 상속하고, 루트는 ltr 이다. 다른 인자(`:dir(sideways)`)는 유효하지만 아무것도 안 맞는다.
  - `:placeholder-shown`: 텍스트류 `input`·`textarea` 에 비지 않은 `placeholder` 가 있고 **현재 값**(`value` 속성 — 입력이 이미 `touch()`, `textarea` 는 값이 없으면 글)이 비었을 때다.
  - `:read-write` / `:read-only`: 텍스트·날짜류 `input`·`textarea` 가 `readonly`·disabled(`fieldset` 포함)가 아닐 때, 또는 `contenteditable`(상속, `false` 에서 끊김)일 때 read-write 다. 나머지는 read-only 다(체크박스·`select`·단추 포함).
  - `:indeterminate`: 이름 그룹(같은 `name` + 같은 `<form>`)에 체크가 하나도 없는 라디오, `value` 없는 `<progress>` 다. 체크박스는 IDL `indeterminate` 가 없어서 거짓이다.
  - `:invalid`: `required` 만 본다. 빈 텍스트 값, 체크 안 된 체크박스, 체크가 없는 라디오 그룹이 해당한다. disabled·`readonly` 는 빼고, `form:invalid` 전파와 `select` 는 없다.
  - 항상 거짓(유효): `:-webkit-autofill`·`:autofill`·`:modal`(4a′ 의 `showModal()` 대화상자도 — 알려진 갭)·`:window-inactive`.
  - `:has()`·`:host` 는 넣지 않았다(D7).
- **테스트(+8 → 1330)**:
  - `mb-dom` 스타일 6: `lang_matches_by_subtag_boundary_through_ancestors`, `empty_lang_breaks_inheritance`, `xml_lang_beats_lang`, `dir_auto_uses_the_first_strong_character`, `read_write_excludes_checkboxes`, `indeterminate_invalid_and_never_matching_pseudo_classes`.
  - `actions.rs` 2: `placeholder_shown_tracks_the_current_value`(에이전트가 입력하면 힌트가 사라지고, 비우면 돌아옴), `lang_falls_back_to_content_language_meta`(메타 > 헤더, `en, ko` 헤더는 언어 없음, 뒤로 가도 헤더 유지).
- **퍼저**: 셀렉터 생성기에 4단계 의사 클래스 다섯 모양, 토큰 수프에 열 개, 요소에 `lang`·`dir`·`placeholder`·`required` 를 더했다. 기존 경우들이 바뀌지 않게 별도 난수열(`sel_rng`)을 쓴다 — 처음에 주 난수열을 쓰니 `fuzz_generator_covers_its_spec` 의 클립 모양 하한이 깨졌다. 기본 시드는 통과한다. 긴 실행 3만(레이아웃·CSS·이미지)은 메모 앞 코드와 **메모 뒤 현재 코드(`compat-cache/fuzz-4c2.log`) 모두 실패 0** 이다(레이아웃 3만 · 실패 서명 0, CSS 3만 · 패닉 0, 이미지 3만 · 실패 0).
- **코퍼스 `r4-sel-4c`**(메모 앞 엔진으로 돌림 — 요소 결과는 메모와 무관):
  - 요소 diff 없음, 새로 닿지 않음 0, `observation.txt` 는 모든 사이트에서 같다.
  - 버린 규칙 ours: apple 1,235 → **27**(`:lang` 1,208), enwiki 29 → 4, github 97 → 79, docsrs 5 → 3, google 4 → 3, hani 1 → 0.
  - 남은 막는 것은 `:has()`·결합자 상한·`:defined`(4d)·`:host`·`::part()`·`:is()`(mdn)·`::none`·`::v-deep` 이다.
  - d2 의 `(no pseudo)` 0 → 1 은 이름표만 바뀐 것이다. `pre::-webkit-scrollbar-thumb:window-inactive` 는 전에는 `:window-inactive` 탓으로 셌는데, 이제 의사 요소 뒤 상태 의사 클래스라 셀렉터 크레이트가 버린다. 버린 수는 같다.
  - 살아난 규칙 안 선언 때문에 버린 선언 ours 가 늘었다: apple +30, github +1, google +1(정상, 5단계 "전").
- **⚠️ 시간 기준 걸림(×1.1)**: apple `style_ms` 가 ×1.1 을 넘는다.
  - 같은 조건에서 번갈아 세 번씩 쟀다. `:lang` 만 다시 못 읽게 한 빌드(= 4b 동작)가 **16.2** ms, 현재(메모)가 **19.0** ms 로 **×1.17** 이다. 메모 전은 26.6(×1.63)이었다.
  - 분해: `:lang` 을 파싱만 하고 매칭은 언제나 거짓인 빌드가 18.4 ms(×1.13)였다. 즉 **살아난 1,208 규칙(+@media 438)의 후보 시험만으로 기준을 넘는다**. 언어 계산이 그 위에 0.6 ms 를 더한다.
  - apple 규칙 모양: `body:lang(ar)` 류(태그 버킷) 1,026, 왼쪽에 `:lang` 156, **`[lang]:lang(ar)` 류(범용 목록 — 모든 요소에서 시험) 56** 이다.
  - github 는 181.5(×0.98)로 문제없다.
  - 고를 것: (1) apple +2.8 ms 를 받아들인다, (2) 끼워 넣기 2/2 로 규칙 색인에 속성 이름 버킷(`[lang]`)을 더해 범용 목록을 줄인다(F4 동등성 — `dom_select` 의 속성 매칭과 키를 맞춤), (3) 그 밖.
  - **결정(2026-11-29, 사용자): (1) 받아들인다.** 원래 기준 "GitHub·apple 스타일 시간 ×1.1 안"은 그대로 남긴다. apple 은 이 기준을 넘었고(×1.17), 넘은 채로 받아들인다. 이유:
    - 절대 비용이 3 ms 미만이다(16.2 → 19.0 ms).
    - 비용은 **살아난 `:lang` 1,208 규칙의 후보 시험**에서 나온다. 이것은 4단계가 의도한 효과다. 기준이 막으려던 위험인 조상 걷기는 메모 뒤 0.6 ms 뿐이다.
    - github 는 ×0.98 그대로다.
  - **안 쓴 선택지(나중 후보)**: 규칙 색인의 속성 이름 버킷이다. `[lang]:lang(x)` 같은 범용 56규칙을 속성 버킷으로 옮긴다. F4 동등성(평평한 색인·퍼저)이 지킨다. 5차 이후 성능 작업 후보로 둔다.
  - **메모 뒤 다시 돌림(`r4-sel-4c2`, 코퍼스만 혼자 돌림)**: 시간 열 빼고 모든 열이 `r4-sel-4c` 와 같다. `observation.txt`·`elements.txt`·`unreachable.txt` 도 모든 사이트에서 바이트까지 같다. 이 실행의 `style_ms` 는 apple **17.4**(`r4-sel-p` 16.3 의 ×1.07), github **166.7**(×0.90)이다. 코퍼스 실행 사이의 흔들림이 위 번갈아 잰 차이(×1.17)만큼 커서, 판정은 번갈아 잰 값으로 했다(보수적).

**4d — `:defined` = 항상 참(N5 나, 라벨 `r4-sel` = 4단계 "후", 커밋 대기)**. "전" = `r4-sel-4c2`.
- **엔진**: `css/selector.rs` 가 `:defined` 를 파싱한다(`NonTSPseudoClass::Defined`). `dom_select.rs` 는 언제나 참을 준다. 매칭 자리 주석이 N5·D3 과 다시 볼 조건(모듈을 넣으면 명세 — 2c 레지스트리 상태)을 가리킨다. `custom_elements.rs` 머리 주석도 고쳤다("`:defined` 는 이 레지스트리를 읽지 않는다").
- **테스트(+1 → 1331)**: `actions.rs` 새 `/defined` 페이지에 `defined_is_always_true_in_round_4` 를 더했다.
  - `x-menu:not(:defined){visibility:hidden}` 인 메뉴를 `<script type=module>` 만 정의한다(돌지 않음).
  - 메뉴 링크가 관찰되고, `x-menu:defined .badge` 와 일반 요소 `p:defined` 도 맞는다.
  - 페이지 스크립트가 `querySelector('x-menu:defined')` 참·`customElements.get` 없음을 적는다("정의 안 됐지만 `:defined`").
- **코퍼스 `r4-sel`**:
  - 시간 열 빼고 `r4-sel-4c2` 와 같다. 다른 것은 github 의 `:defined` 2규칙뿐이다(버린 규칙 ours 79 → 77). 살아난 `themed-picture:defined{visibility:hidden}` 은 맞는 요소가 없고, `query-builder:not(:defined) …` 는 이제 절대 안 맞는다.
  - **`:defined` 몫 요소 diff 0**(P 의 나 시나리오 예측 `def_na_plus`/`def_na_minus` 0 과 같음).
  - `style_ms` github **180.1**(×0.98) · apple **18.6**(×1.14 — 4c 에서 받아들인 예외 안).

### 테스트 (4단계)

`lang_matches_by_subtag_boundary_through_ancestors`, `empty_lang_breaks_inheritance`, `xml_lang_beats_lang`, `lang_falls_back_to_content_language_meta`, `target_follows_fragment_navigation_but_not_push_state`, `closed_popover_is_hidden_by_the_ua_rule`, `closed_dialog_is_hidden_by_the_ua_rule`, `placeholder_shown_tracks_the_current_value`, `read_write_excludes_checkboxes`, `dir_auto_uses_the_first_strong_character`, `defined_is_false_until_custom_element_is_defined`(N5 에 따라).

### 측정·완료 기준 (4단계)

- 버린 규칙 ours: **참고로만 적는다**(N2 — 거의 다 `:lang()`).
- 판정은 셋이다:
  - 닫힌 팝오버가 관찰에서 빠짐(github);
  - `:target`·`:defined` 몫의 요소 diff 판정;
  - 에이전트 영향 기준(공통).
- 살아난 규칙 안 선언이 버린 선언을 늘리는 것은 정상이다(5단계 "전"에 들어감).

**4단계 완료 판정(2026-11-29, "전" `r4-sel-p` → "후" `r4-sel`)** — 기준은 위 그대로(바꾸지 않음):

| 기준 | 결과 | 판정 |
|---|---|---|
| 닫힌 팝오버가 관찰에서 빠짐(github) | 동결 캐시의 github 에는 닫힌 `[popover]` 가 하나뿐이고(`tool-tip` "Dismiss alert"), 그것은 `div[hidden]` 안이라 **"전"에도 관찰되지 않았다** — 캐시로는 보일 수 없다. 대신 골든 `compat4` 7번 "Popover tip" 이 사라졌고, 테스트 `closed_popover_is_hidden_by_the_ua_rule`·`closed_dialog_is_hidden_by_the_ua_rule` 가 있다. 여는 길은 4a′ 테스트 셋(`showModal`·`popovertarget`·`:popover-open`)이 지킨다 | ✅(골든 + 테스트로 갈음) |
| `:target`·`:defined` 몫의 요소 diff | `:target` **0**(4b — 코퍼스 URL 에 프래그먼트 없음) · `:defined` **0**(4d — 숨김 규칙 0, P 예측대로) | ✅ |
| 새로 닿지 않음(에이전트 영향 공통) | **0** — 4단계 전체(`r4-sel-p` → `r4-sel`)에서 결과가 있는 23곳 모두 `observation.txt`·`elements.txt`·`unreachable.txt` 가 바이트까지 같다. ② 0.0740 (259/3,499) 그대로 | ✅ |
| 버린 규칙 ours(참고만, N2) | **1,506 → 152**: apple 1,307 → 27 · github 115 → 77 · enwiki 31 → 4 · mdn 20 → 18 · docsrs 8 → 3 · google 4 → 3 · hani 1 → 0. 남은 것은 `:has()`(D7)·결합자 상한(D7)·`:host`(D7)·`::part()`·`:is()` 인자·벤더 의사 요소 | 참고 |
| GitHub·apple 스타일 시간 ×1.1 안(`r4-sel-p` 184.4 · 16.3) | github **180.1**(×0.98) · apple **18.6**(×1.14). apple 은 번갈아 잰 값 16.2 → 19.0(×1.17)으로 기준을 넘었고, **사용자가 받아들였다**(2026-11-29 — 살아난 `:lang` 1,208 규칙의 후보 시험 비용, 조상 걷기는 0.6 ms) | ✅(apple 예외 받아들임) |

- 끼워 넣기 **1/2** 사용(4a′). 표 밖 API 는 **4/6 그대로**다(4a′ 의 대화상자·팝오버는 기존 요소의 빠진 멤버라 세지 않음).
- 알려진 갭(뒤로 넘김):
  - 모달의 top layer·inert·`::backdrop`·Escape·`:modal` 이 없다.
  - `popover=auto` light dismiss 가 없다.
  - `location.hash =` 세터가 없다.
  - 체크박스 `indeterminate` IDL 이 없다.
  - `form:invalid`·`select` 검증이 없다.
  - 규칙 색인 속성 이름 버킷(성능 후보).
  - `:defined` 는 모듈(D3)이 생기면 명세로.

### 위험 (4단계)

- `:lang()` 조상 걷기 비용 — 규칙 색인(3차 F4)이 후보를 거르므로 적다. GitHub·apple 스타일 시간이 ×1.1 안인지 본다.
- N5 가: 모듈 문서의 커스텀 요소가 숨는다(P 로 크기를 먼저 잰다).

### 노력 (4단계)

S (2일).

---

## 5단계 — CSS 값

### 목표

남은 버린 선언 중 **배치를 바꾸는 것**(5a)을 먼저, 그다음 색(5b), 마지막으로 그림·파싱만(5c). 보조 지표는 합산 ours −50% 다(`r4-base-sup` → `r4-final`, N2).

### 세부 항목 (`final`, 합산 ours — [부록 A](#부록-a--후보-목록과-측정))

**5a — 배치 값**(약 200):
- **두 값 `gap`**(93·7곳) → `row-gap`/`column-gap`, `grid-gap` 별칭 포함.
- **두 값 `overflow`**(26, github 22) → `overflow-x`/`-y`. 순서는 x 다음 y. 파서만 고친다 — 클립 표는 이미 축별이다. 명세(CSS Overflow 3 §3.1): `hidden`·`auto` 는 둘 다 자르고, 한 축이 `visible`/`clip` 이 아니면 다른 축의 `visible` 은 `auto`, `clip` 은 `hidden` 으로 계산된다.
- **`grid-area`·`grid-row`·`grid-column` 슬래시**(github 22+9+4, apple 2):
  - 빠진 끝은 시작이 이름이면 그 이름을 복사하고, 아니면 `auto`.
  - 시작 > 끝이면 바꾼다.
  - `grid-column: span 0`(apple 14)은 명세상 무효라, 분류표의 browser-too 로 옮길지 **분류표를 먼저 고쳐서** 정한다.
- **`aspect-ratio`**(19·8곳) → 고유 비율. `min-height: auto` 면 내용만큼 자랄 수 있고, 비율 0 은 `auto`.
- **`flex-flow`**(15·6곳) → `flex-direction`/`flex-wrap`. wrap 을 잃으면 항목이 한 줄로 넘쳐 화면 밖으로 간다.
- **`grid-template-rows: subgrid`**(6, github) — 받기만 할지는 사이트를 보고 정한다.

**5b — 색**(약 190):
- **현대 문법**: `rgb()`/`rgba()` 는 같은 함수다. 공백 구분 + `/` 알파, `%` 알파, `none` 키워드, `hsl()` 의 각도 단위(`deg`·`rad`·`grad`·`turn`). 쉼표 문법은 숫자와 `%` 를 섞지 못한다. 쉼표 문법의 `.8` 알파 재파싱도 다룬다(IACVT 쪽 53).
- **`oklch()`·`color-mix()` 는 여전히 버린다**(메모).
- **시스템 색**: CSS Color 4 의 전체 목록 + 옛 별칭(`ButtonFace`·`HighlightText` …). 키워드 폴백 ~54 + 파서 버림 `border-color: canvastext` 26.
  - 값은 **Chrome 라이트 테마에서 잰 값**이다. 사람이 손으로 쓴 로컬 페이지를 Chrome 에 띄워 `getComputedStyle` 로 잰다 — 사이트 방문이 아니다.
  - 결정성 때문에 고정한다. `color-scheme: dark` 를 선언한 페이지에서 Chrome 은 다른 값을 쓴다(우리는 라이트 고정 — 메모).

**5c — 그림·파싱만**(약 400):
- **`outline` 단축**(112) → `outline-width/-style/-color` 파싱. 그리기는 포커스 링에 한해 선택(스크린샷에 포커스가 보이면 좋음). 그리지 않으면 "파싱만"으로 옮겨 간다.
- **그라디언트 배경**(`background` 96·11곳 다수) — `radial-gradient` 의 위치·크기·`at`. 여러 층 `background` 에서 색은 **마지막 층에서만** 유효하다.
- **`filter`·`backdrop-filter`**(+`-webkit-`) → 파싱만. 메모: `filter` 는 고정 위치 자손의 포함 블록을 만드는데, 파싱만이라 그 효과도 없다.
- **`content` 문법**(148 — `"\f8ff"/""` 대체 텍스트, `attr()`, `counter()`) → 파싱 + **접근 가능한 이름에 넣기**(리뷰 반영, accname §2F). `::before`/`::after` 의 글은 이름에 들어가고, `/` 뒤 대체 텍스트가 있으면 그것이 대신한다. 사용 영역(PUA) 글리프만인 글은 뺀다. 그리기는 5차(D7).
  - **확인 항목(3단계 3c-1 에서 옴, 사용자 2026-11-29)**: enwiki 참고문헌 되돌아가기 링크 83개(`a[rel='mw:referencedBy']` — 안 글자 `span.mw-linkback-text{display:none}`, 보이는 것은 `::before` 의 "↑")가 3c-1 뒤 0×0 이라 관찰에서 빠졌다. 5c 가 이 링크들에 **상자**를 다시 주는지 본다. 5c 가 접근 가능한 이름만 채우고 상자는 안 만들면(그리기 없음), 이 링크들은 생성 콘텐츠를 그리는 5차까지 **빠진 채로 남는다**고 적는다. 같은 확인에 **d2 꼬리말 "맨 위로" 링크**(`a.btn_go_top{position:fixed; display:block; height:24px}`, 글자 없음 — 아이콘은 생성 콘텐츠, 3단계 S7 뒤 폭 0 으로 관찰에서 빠짐, 사용자 2026-11-29)도 넣는다.
  - **관찰 이름이 바뀌는 변경**이다. 아이콘 버튼 이름이 생긴다 — 골든과 에이전트 영향 기준으로 판정한다.
- **위치 값 3–4개**(`background-position` 29 · `object-position` 28 · `transform-origin` 28).
- **`transform` 조합 문법**(27 + `-webkit-` 14).
- **`clip-path: polygon()`**(18)·**`mask*`**(48) → 파싱만.

### 5단계 구현 메모 (2026-11-29)

#### P — "전" 라벨 `r4-css-p`(HEAD `50ae469`, probe 변경 없음)

- **probe 를 바꾸지 않는다.** 5단계가 판정에 쓰는 값은 이미 다 있다: 합산 `decl_drop_total_ours`(보조 지표), 사이트별 `css.txt` 의 "dropped declarations by origin / reason / property"(5a 항목의 "버림 0" 판정 — 속성 이름으로 가름), "keyword fallbacks"(시스템 색 키워드 폴백 — 5b), IACVT 표(쉼표 `.8` 알파 재파싱 — 5b), `document_height`·`widest_box`(5a 배치 메모), `observation.txt`(5c 이름 변화). 그래서 부록 D 의 "5 P" 행은 probe 변경 없는 "전" 라벨이다.
- **`r4-css-p` = `r4-sel`**: `*_ms` 를 뺀 모든 열이 같고, `diff r4-sel r4-css-p` 는 비어 있다(23곳 `observation.txt`·`elements.txt`·`unreachable.txt` 바이트 단위 동일). `[mb-budget]` 0. `style_ms` github 170.1 · apple 17.5(`r4-sel` 180.1 · 18.6 — 잡음).
- **보조 지표 출발점**(합산 ours, kowiki 제외 — 0단계 S 규칙):

  | 사이트 | `r4-base-sup`(기준) | `r4-css-p`(5단계 "전") | 차이(1–4단계 몫) |
  |---|---:|---:|---:|
  | naver | 32 | 32 | 0 |
  | daum | 77 | 77 | 0 |
  | yna | 157 | 157 | 0 |
  | hani | 31 | 31 | 0 |
  | kakaocorp | 137 | 137 | 0 |
  | korea-kr | 37 | 37 | 0 |
  | velog | 14 | 12 | −2 |
  | d2 | 7 | 7 | 0 |
  | google | 96 | 97 | +1 |
  | enwiki | 57 | 59 | +2 |
  | mdn | 13 | 13 | 0 |
  | docsrs | 35 | 35 | 0 |
  | rustlang | 73 | 73 | 0 |
  | github | 324 | 326 | +2 |
  | hn | 2 | 2 | 0 |
  | bbc | 9 | 9 | 0 |
  | apple | 194 | 228 | **+34** |
  | microsoft | 49 | 49 | 0 |
  | example | 2 | 2 | 0 |
  | cratesio · stackoverflow · w3c | 0 | 0 | 0 |
  | **합계(kowiki 제외)** | **1,346** | **1,383** | **+37** |
  | (kowiki — 따로) | 10 | 10 | 0 |

  - **목표 = ≤673**(1,346 의 −50%, `r4-final` 에서 판정). 5단계 "전"이 기준보다 37 높다 — 대부분 4단계(apple +34: 4c `:lang()` 이 되살린 규칙 안의 선언이 이제 버림으로 셈). 그러니 5단계가 줄여야 하는 양은 **710**(1,383 → 673)이다.
  - 항목별 어림(`r4-css-p` `css.txt` 의 "dropped declarations" ours 행을 속성 이름으로 묶은 일회성 계산, kowiki 제외 — 키워드 폴백·IACVT 는 안 듦): 5a 속성 220 · `content` 143 · `background`/`background-image` 117 · `outline*` 112 · `filter`/`backdrop-filter`(+`-webkit-`) 88 · 위치 값 85 · `clip-path`/`mask*` 80 · `transform`(+`-webkit-`) 41 · 그 밖 335(색 `color`·`background-color`·`border-color` 와 5단계 밖 속성). 같은 속성 안에도 5단계가 못 고치는 값(예: `content: counter()`·`grid-template-rows: subgrid`)이 섞여 있어 어림은 상한이다. **위 넷까지만 하면 목표에 못 미칠 수 있다** — 5c 에서 최대 셋 더 하는 이유.

#### 5a — 분류표 먼저(`span 0`, 결과 보기 전에 정함 — 2026-11-29)

- **결정: `grid-column: span 0` 은 browser-too 로 옮긴다.** css-grid-1 §8.3 — `span` 뒤 정수가 0 이하면, 줄 번호 정수가 0 이면 선언이 무효다. Chrome 도 선언째 버리고 앞선 선언을 쓴다. 우리 파서는 이미 그렇게 버린다(엔진 갭 아님).
- **표 변경**: [3차 0b 분류표](compat-round3.md#0b-분류표-동결--바꾸려면-이-표를-먼저-고친다)에 사유 `spec-invalid`(browser-too)를 `multi-token` 앞에 더했다. 판정은 **나열한 값만** — 그리드 줄(`grid-row`·`grid-column`·`grid-area`·`grid-{row,column}-{start,end}`)의 정수 `0`·`span 0`. "명세상 무효"를 넓게 읽지 않는다(음수 `flex` 인수처럼 Chrome 도 버리는 다른 값은 옛 규칙대로 `invalid-value` ours — 3차 부록 C F4).
- **옛 정의 열**: probe 가 `decl_drop_total_ours_5a0`(= 새 `decl_drop_total_ours` + `spec-invalid` 수)를 맨 끝에 더한다. 3차 옛 합계 `decl_drop_total` 은 `spec-invalid` 를 넣어 셈 — 뜻이 안 바뀐다. `decl_drop_ours`(파서 ours)·`decl_drop_browser` 는 새 표를 따른다.
- **기준도 새 정의로**: 기준 라벨을 새 표로 다시 센다. `spec-invalid` 에 드는 값은 엔진과 무관한 파서 판정이라 `r4-base-sup` 의 `css.txt` 에서 센다 — apple `grid-column:span 0` 14(그 밖 0 — 캐시 전체를 grep 해도 그리드 줄 `0`·`span 0` 은 apple 의 14뿐). 그래서

  | 정의 | 기준 `r4-base-sup` | 목표(−50%) | 5단계 "전" `r4-css-p` |
  |---|---:|---:|---:|
  | 옛(`decl_drop_total_ours_5a0`) | 1,346 | ≤673 | 1,383 |
  | **새(`decl_drop_total_ours`) — 판정** | **1,332** | **≤666** | 1,369 |

  남은 줄일 양은 두 정의 모두 703~710 으로 거의 같다 — 표를 고쳐 목표가 쉬워지지 않는다. `r4-final` 판정은 새 정의로 하고, 옛 정의 값도 나란히 적는다.
- **측정 순서**: 이 표 변경은 probe 변경이라 5a 엔진 전에 따로 잰다 — `r4-css-5a-p`(HEAD 엔진 + 표 변경만) → 5a 엔진 → `r4-css-5a`. `r4-css-5a-p` 는 `r4-css-p` 와 apple 의 `decl_drop_ours`·`decl_drop_browser`·`decl_drop_total_ours`(−14)만 달라야 한다.

#### 5a — 배치 값(구현, `r4-css-5a-p` → `r4-css-5a`)

- **`r4-css-5a-p`**(HEAD 엔진 + 분류표 변경만): `r4-css-p` 와 apple 의 `decl_drop_ours` 189 → 175 · `decl_drop_browser` 0 → 14 · `decl_drop_total_ours` 228 → 214 · `decl_reasons`(`spec-invalid:14`)만 다르다(예상 그대로). 합계(kowiki 제외) 새 정의 **1,369** / 옛 정의 1,383.
- **구현**(새 파일 `css/layout_values.rs` + `css/grid.rs`, 단축은 모두 `css::longhands_of` 에):
  - **`gap`**: 한두 값(`normal` | 음수 아닌 `<length-percentage>`, 길이는 `parse_length_or_number` — calc 따라옴) → `row-gap`·`column-gap`. 값 하나는 둘 다. `gap` 키는 더 이상 저장되지 않는다(소비자의 `gap` 폴백은 남아 있지만 빈다). **`grid-gap`·`grid-row-gap`·`grid-column-gap`** 은 Chrome 의 별칭이라 `properties::GRID_GAP_ALIASES`(`chrome_alias` 가 `-webkit-` 표 다음에 봄)로 표준 이름이 된다 — 전엔 `grid-column-gap` 이 "파싱만"(apple 14)이었다.
  - **`overflow`**: 한두 키워드 → `overflow-x`·`overflow-y`(x 다음 y). **계산값 규칙은 스타일 패스**(`style::resolve_overflow_axes`, 경계 너비 0 다음): 한 축이 `visible`/`clip` 이 아니면 다른 축의 `visible` → `auto`, `clip` → `hidden`. 축이 다른 선언에서 올 수 있어 파서가 아니라 스타일 패스다. 클립 표(`clip.rs`)는 이미 같은 규칙으로 축별이라 그대로 맞는다. 덤: 전엔 `overflow` 와 `overflow-x` 가 다른 키라 캐스케이드 순서를 무시하고 축 키가 늘 이겼다 — 이제 같은 키다. `getComputedStyle(el).overflow` 는 두 축이 같으면 하나, 다르면 `x y`(CSSOM).
  - **`flex-flow`**: 방향·줄바꿈 키워드를 순서 없이 하나씩, 빠진 것은 초기값(`row`/`nowrap`) → `flex-direction`·`flex-wrap`. `-webkit-flex-flow` 는 기존 별칭.
  - **`aspect-ratio`**: `auto` | `<ratio>`(`w / h` 또는 숫자 하나) | 둘 다 → `Number(w/h)` 또는 `Keyword("auto")`. 0 이 든 비율은 `auto`(명세). `auto && <ratio>` 는 비율로 저장 — 자연 비율이 있는 대체 요소에서만 다른데, 우리 대체 요소(`img`·인라인 `svg`)는 자연 비율을 레이아웃에 쓰지 않는다(속성 크기나 200×150).
    - 레이아웃(`layout/properties.rs` 의 `aspect_ratio`·`ratio_content_height`·`ratio_content_width`·`ratio_used_height`): 비율은 `box-sizing` 상자에 건다. 높이가 확정이 아니면 폭에서 높이를, 폭이 auto 이고 높이가 확정이면 높이에서 폭을(대체 요소의 기본 폭보다 먼저). 비율 높이는 자식의 `%` 높이에 확정 높이로 깔린다. **`min-height: auto` + 스크롤 컨테이너 아님**(두 축 다 `visible`/`clip`)이면 내용이 더 높을 때 자란다(자동 최소). `min-`/`max-height` 는 그다음 클램프. 경로: 블록(`layout_node_sized`)·inline-block/flex·grid 항목(`layout_inline_block_node_as`, 측정 `inline_block_outer_size` 도)·인라인 대체 요소(`inline_content_size` — 비대체 인라인 상자에는 걸지 않음).
    - **taffy**: 비율이 있는 상자는 taffy 고유가 아니다(`is_native_block` 이 거짓 — `has_calc_box_property` 와 같은 처리). taffy 는 비율은 알지만 자동 최소(내용이 자람)를 안 해서 정사각형 안의 300px 내용에서 100px 로 남았다.
  - **그리드 줄**(`grid-row`·`grid-column`·`grid-area`): `GridLine` 에 음수 줄 번호(`Index(i32)` — `-1` = 명시 그리드의 마지막 줄)와 이름 줄 `Named(이름, n)`(`<custom-ident>`·`<integer> <custom-ident>`)을 더했다(`Copy` 가 아니게 됨). `0`·`span 0` 은 무효(드롭 — 분류표 `spec-invalid`). `span <이름>` 은 모델링하지 않음(코퍼스에 없음 — 드롭). 줄이 하나면 끝은 시작이 이름일 때 그 이름을 복사, 아니면 `auto`.
    - `grid-area` 는 단축이 됐다: `/` 로 최대 넷 → `grid-row`(1·3번)·`grid-column`(2·4번), 빠진 줄은 짝의 이름 복사 또는 `auto`(css-grid-1 §8.4). 이름 하나면 `grid-area: <이름>`(영역 — 기존 템플릿·`-start/-end` 경로) **과** 네 줄 모두 그 이름. 슬래시 형식은 `grid-area: auto` 를 함께 내서 앞선 영역 이름이 더는 안 먹게 한다(소비자는 `auto` 를 영역 이름으로 보지 않음).
    - **레거시 그리드**(`layout/grid.rs` `LineContext`): 음수 줄 = 명시 줄 수(트랙 + 1, 템플릿 영역 포함) 기준; 이름 줄 = 트랙 목록의 줄 이름 + 템플릿 영역이 암시하는 `<영역>-start`/`-end`; 이름 하나는 먼저 `<이름>-start`/`-end`(§8.3.1), 없는 이름은 auto 배치(암시 이름 줄 없음 — 근사). 두 줄이 거꾸로면 **바꾸고**, 같으면 한 칸; `auto / 3` 은 2–3; `span 2 / 5` 는 3–5. 1,000 줄 상한 그대로.
    - **taffy**: 음수 줄은 taffy 규칙 그대로(`i16` 로 클램프 — 전엔 `as` 가 감쌌다). 이름 줄은 `Auto`(줄 이름·템플릿 영역이 있는 그리드는 레거시로 가므로, taffy 에 오는 이름은 찾을 줄이 없다).
  - **`subgrid`**(github 6+3): **받지 않는다(버림 유지)** — 사이트를 봤다. 쓰는 규칙은 Primer Brand(`RiverAccordion`·`FeatureComparisonTable`·`PricingOptions`·`ActionMenu`)와 Primer React `DataTable` 의 것인데, 코퍼스 github 쪽 문서(`tokio-rs/tokio` 저장소 화면)에 그 클래스가 하나도 없다. 받아서 `none` 처럼 두면 `@supports (grid-template-columns: subgrid)` 를 참으로 만들 위험만 생긴다(지금은 거짓 → DataTable 이 폴백 규칙을 씀). 5차 후보.
- **`@supports`·속성 표**: `aspect-ratio` 를 `RENDERED` 에 넣고 `UNRENDERED` 에서 뺐다. `gap`·`grid-gap`·`overflow`·`flex-flow`·`aspect-ratio`·`grid-area` 의 값 종류는 `Dedicated`(남은 버림은 `multi-token` 이 아니라 `invalid-value` 로 셈 — 0b 규칙). `subgrid` 는 계속 거짓.
- **결과(`r4-css-5a`)** — 사이트별(바뀐 곳만, kowiki 제외):

  | 사이트 | 합산 ours | 문서 높이 | 가장 넓은 상자 | 원인 |
  |---|---|---|---|---|
  | yna | 157 → 81 | 16,151 그대로 | 1,280 그대로 | 두 값 `gap` 76 — 거의 다 **flex** 컨테이너라 배치가 안 바뀜(아래 "남은 것") |
  | github | 326 → 259 | 13,135 → **13,187** | 1,280 그대로 | `grid-area` 22 · `overflow` 22 · `grid-row` 9 · `aspect-ratio` 6 · `grid-column` 4 · `flex-flow` 2 · `gap` 2. 잘린 글자 상자 25 → 18(탭 `li` 의 `overflow: hidden auto` 가 이제 축별로 계산됨). 저장소 파일 목록이 52px 내려가 `Cross.toml` 링크 하나가 첫 화면(뷰포트) 밖으로(요소 목록·도달 그대로) |
  | bbc | 9 → 7 | 7,230 → **7,336** | 그대로 | `aspect-ratio: 16/9` 2 — 카드 그림 상자가 높이를 얻음 |
  | hani | 31 → 21 | 6,714 → **6,698** | 그대로 | `gap` 7 · `aspect-ratio` 2 · `grid-gap` 1 — 기사 카드 그리드 |
  | kakaocorp | 137 → 127 | 그대로 | 그대로 | 그리드 줄·`gap` 등 10 |
  | velog | 12 → 6 | 그대로 | 그대로 | `flex-flow` 5 등 |
  | enwiki | 59 → 53 | 그대로 | 그대로 | |
  | google | 97 → 93 | 그대로 | 그대로 | |
  | apple | 214 → 210 | 그대로 | 그대로 | `grid-column-gap` 별칭은 "파싱만" −14 → 읽힘(합산과 무관) |
  | daum · korea-kr · docsrs · mdn · microsoft | −3 · −3 · −3 · −2 · −1 | 그대로 | 그대로 | |
  | **합계(kowiki 제외)** | **1,369 → 1,172(−197)** · 옛 정의 1,383 → 1,186 | 3곳 | 0곳 | |

  - **에이전트 영향**: 요소 diff 없음(`diff r4-css-5a-p r4-css-5a` 빈 출력), `unreachable.txt` 23곳 그대로, ② **0.0740 (259/3,499) · 0/183/1/75 그대로**. 새로 닿지 않음 0. `observation.txt` 는 3곳(bbc·github·hani)에서 `page_height` 만, github 은 위 뷰포트 한 줄도. 견고성 그대로(`[mb-budget]` 0).
  - **시간**: `style_ms` github 173.9 → 183.2 · apple 18.3 → 19.2 · yna 217.8 → 229.9 · enwiki 79.4 → 84.6(+5%대 — `r4-sel` ↔ `r4-css-p` 같은 엔진 잡음이 ±6%, 같은 크기). `style_layout_ms` 도 같은 폭. 큰 상승 아님.
- **5a 항목의 남은 버림**: **9 — 모두 `subgrid`**(github `grid-template-rows` 6 · `-columns` 3, 위 결정). 그 밖 5a 속성의 버림·키워드 폴백·IACVT 0.
- **찾은 것 — 레거시 flex 에 `gap` 도 `flex-wrap` 도 없다**(엔진 갭, 5a 범위 밖): 실사이트 배치는 거의 다 레거시다(`<body>` 가 경계 잎 — 3차 5s). 레거시 `flex.rs` 는 `row-gap`/`column-gap` 을 안 읽고, 줄이 하나뿐이다(`flex-wrap: wrap` 을 무시 — 넘치면 줄어듦). 캐시 전체에서 두 값 `gap` 이 든 규칙 106개 중 같은 규칙에 `display: flex` 47 · `grid` 3(나머지는 다른 규칙에서 `display`), `flex-wrap: wrap`/`flex-flow: … wrap` 선언 356개. 그래서 5a 의 `gap`·`flex-flow` 는 실사이트에서 **버림 지표만 줄고 배치는 거의 그대로**다(위 yna). 대응 테스트 `flex_flow_wrap_wraps` 는 taffy 경로만 단언한다. **끼워 넣기 후보(5단계 1/2)**: "5a′ 레거시 flex 의 `gap` + 행 `flex-wrap`" — 부모 세션·사용자 결정 대기.
- **테스트**(+14 → 1345): mb-dom `two_value_gap_sets_row_and_column`·`two_value_overflow_sets_each_axis`·`flex_flow_sets_direction_and_wrap`·`aspect_ratio_parses_ratios_and_auto`·`grid_line_pairs_take_negative_lines_names_and_four_value_areas`·`overflow_visible_on_one_axis_computes_to_auto`(스타일) + `declaration_reasons_follow_the_frozen_order`·`origin_table_is_frozen` 확장(분류표); mb-engine `two_value_gap_spaces_grid_rows_and_columns`·`grid_area_slash_places_by_line_numbers_and_swaps_reversed`·`grid_lines_by_name_and_template_area_edges`·`aspect_ratio_gives_a_replaced_box_its_height`·`aspect_ratio_with_min_height_auto_grows_to_content`·`flex_flow_wrap_wraps`(taffy 만)·`two_value_overflow_hidden_auto_clips_both_axes`(클립 표); 런타임 `get_computed_style_overflow_serialises_both_axes`. 그리드·`gap`·비율은 두 경로(taffy·`LEGACY`) 다. 그리드 상한 테스트(`huge_grid_lines_and_spans_are_clamped`)는 음수 극단을 더했다. 골든 13 그대로.
- **퍼저**: 5a 문법을 **새 난수열**로 — 레이아웃 생성기 `val_rng`(주 난수열이 이미 뽑은 선언을 12% 로 바꿔 끼움 — 주 난수열 소비는 그대로), CSS 수프 `val_rng`(규칙 본문에 30% 로 하나 덧붙임). 무계 풀에 극단 비율(`1e39 / 1`·`1 / 1e-39`)·줄(`-2000000000 / 2000000000`). `fuzz_generator_covers_its_spec` 에 5a 값 하한. 긴 실행 3만(`compat-cache/fuzz-5a.log`, release, 시드 1부터): **셋 다 실패 0** — 레이아웃 3만 98.3초(3.28 ms/사례, 가장 느림 202ms · 시드 17421, 실패 서명 0) · CSS 토큰 3만(살아남은 선언 236,593, 패닉 0) · 이미지 3만(실패 0).

#### 5a′ — 레거시 flex 의 `gap` + 행 `flex-wrap`(**끼워 넣기 1/2**, 사용자 "5a′ 넣기" 2026-11-29)

- **이유**: 5a 가 찾은 엔진 갭. 실사이트 flex 는 거의 다 레거시(`<body>` 가 경계 잎)인데 레거시 `flex.rs` 가 `gap` 을 안 읽고 한 줄로만 놓는다 — 5a 의 두 값 `gap`·`flex-flow: … wrap` 이 버림 수만 줄이고 배치를 못 바꿨다.
- **범위(설계 — 구현 전)**:
  - 간격: 주축 간격(행 = `column-gap`, 세로 = `row-gap`)을 항목 사이에, 교차축 간격(행 = `row-gap`)을 줄 사이에. 5a 의 계산값(`row-gap`/`column-gap`)을 `length_like` 로 읽는다 — `normal` = 0, `%` 는 그 축의 내용 상자(폭 / 확정 높이, 없으면 0). **크기 탐색 중 `%` 간격은 0**(순환 — 대리 폭에 곱하지 않음).
  - **행 `flex-wrap: wrap`**(+ `wrap-reverse` — 줄 순서와 줄 안 교차축 시작·끝을 뒤집기만 하면 돼서 넣음): 가상 주축 크기(기준 크기를 `min-`/`max-width` 로 클램프한 바깥 폭) + 간격으로 줄을 나눈다(첫 항목은 넘쳐도 그 줄에). 줄마다 grow/shrink(한계가 있으면 §9.7 동결 루프 그대로, 가용 = 주축 − 그 줄의 간격). `justify-content` 도 줄마다.
  - 교차축: 줄 높이 = 그 줄 항목의 가장 큰 바깥 높이. 줄들을 `align-content` 로 쌓는다 — `normal`/`stretch`(남는 높이를 줄마다 똑같이 더함)·`flex-start`/`start`·`center`·`flex-end`/`end`·`space-between`·`space-around`. 남는 높이는 컨테이너 높이가 확정일 때만 생긴다. 줄 안에서 `align-items`/`align-self`(새로 읽음 — `auto` = 컨테이너 값)로 놓고, `stretch` 는 줄 높이까지 늘린다(상자만 — 기존 근사 그대로).
  - `nowrap` 은 지금과 같은 한 줄(교차 크기 = 확정 높이 또는 가장 큰 항목) — 바뀌는 것은 간격과 `align-self` 뿐.
  - **S6 규칙 유지**: 1패스는 재기만 하고(`measure_inline_block_node`), 항목마다 최종 폭으로 **한 번** 배치한다(`layout_flex_item_at_width`) — 줄 나누기는 잰 폭으로 하므로 배치 횟수가 늘지 않는다.
  - **세로 flex 의 wrap 은 넣지 않는다**(5차 후보 — 코퍼스 yna 3). 세로 주축 간격(`row-gap`)은 한 줄에 더하기만 하면 돼서 넣는다.
  - 크기 탐색: 감싸는 행의 max-content 는 한 줄 합(대리 폭 1e6 에서 줄이 안 나뉨), min-content 는 가장 큰 항목(대리 폭 0 에서 항목마다 한 줄) — 따로 코드 없이 같은 알고리즘이 그렇게 나온다.
- **측정**: `r4-css-5a` → `r4-css-5a2`. 사이트별 문서 높이·가장 넓은 상자, `offscreen_x`·`intercepted` 변화, 시간(github·enwiki·yna).
- **구현**(`layout/flex.rs`): 위 설계 그대로 — 줄 나누기(`lines`), 줄마다 `flex_line`(옛 한 줄 분배를 함수로), 항목은 최종 폭으로 한 번 배치, `align_lines`(`align-content`), `align_self`, `gap_px`(크기 탐색 중 `%` 0). 설계에 없던 하나: shrink-to-fit 측정(`inline_block_shrink_to_fit_width`·`inline_content_size`)이 행 flex 컨테이너의 `column-gap` 을 더한다(`row_flex_measure_gaps`) — 안 더하면 shrink-to-fit 행(absolute·float·inline-block)이 자기 줄보다 좁게 재어져 마지막 항목이 감기거나 넘친다.
- **결과(`r4-css-5a2`, 전 `r4-css-5a`)**: 요소 diff 없음 · **새로 닿지 않음 0** · `[mb-budget]` 0. ② **0.0740 → 0.0735 (257/3,499)** · 0/183/1/**73** — `intercepted` ours 75 → 73(github "Branches" · yna 바닥글 "소비자" 다시 닿음; korea-kr browser-too 4 도 다시 닿음), `offscreen_x` 1 그대로. 가장 넓은 상자 바뀐 곳 0.

  | 사이트 | 문서 높이 | 원인(짐작 — 슬리버·잘린 글자 수로 봄) |
  |---|---|---|
  | github | 13,187 → **6,742** | 줄어들어 한 글자씩 접히던 flex 항목이 줄을 나눔(슬리버 135 → 101, 잘린 글자 18 → 13). 미리보기 `compat-cache/previews/5a2/github-full.png` 에서 주제 알약이 여러 줄로 감김. 본문 열이 아직 좁은 것은 이 단계 전부터(3단계 몫) |
  | hani | 6,698 → 7,116 | 기사 카드 줄이 감김(슬리버 15 → 6, 잘린 글자 22 → 16) |
  | yna | 16,151 → 16,381 | 두 값 `gap` 이 이제 간격을 냄(슬리버 67 → 57) |
  | enwiki | 9,796 → 9,910 | |
  | mdn | 5,856 → 5,760 | |
  | korea-kr | 5,552 → 5,546 | |

  첫 화면에서 빠진 관찰 요소(문서 아래로 밀림 — 전체 목록·도달은 그대로): github 2 · enwiki 5 · yna 2.
- **시간**: `style_layout_ms` github 274.6 → 271.3 · enwiki 156.7 → 152.8 · yna 296.5 → 289.4(상승 없음 — 잡음 안).
- **퍼저 기본 시드 185 — 예외로 둠(사용자 결정 2026-11-29 "예외로 두기")**: `layout_fuzz_default_seeds_hold_the_invariants` 시드 185 가 `TooWide`(폭 33,554,432 = 포화)였다.
  - 축소 입력: `<p>\n <label></label></p>` + `* { grid-template-columns: repeat(1000, calc(10px + 2 * max(1em, 5%))) 241px } * { grid-column: -1/1; display: grid }`.
  - 근거: 원인은 5a′ 가 아니라 **5a 의 그리드 줄** — `-1/1` 이 이제 명시 그리드 전체(1,001 트랙)를 차지하고, 트랙이 컨테이너 폭의 `%`(`10px + 10%`)라 중첩 그리드마다 폭이 약 ×100 이다. **명세대로의 증폭**이고 Chrome 도 같은 식으로 계산한다. **5a 전에도 같은 증폭이 있었다**: `repeat(3, 50%)` + `grid-column: 1/4` 는 단계마다 ×1.5(4단 중첩에서 2,664px — 확인). 5a′ 의 새 난수열이 시드 185 의 선언 몇 개를 바꿔서 드러났고, 5a 의 3만 긴 실행에는 안 걸렸다.
  - 처리: `repeat(1000` 을 퍼저 `UNBOUNDED_MARKERS` 에 넣음 — **폭 판정만** 건너뛰고 NaN·시간·패닉 판정은 그대로. 축소 모양은 결정적 단위 테스트 `full_span_percent_grid_saturates_finite`(mb-engine `layout/mod.rs`)가 고정한다 — 패닉 없음, 모든 좌표 유한, 폭은 ≥1e7 이면서 레이아웃 상한(`MAX_LAYOUT_COORDINATE`) 이하(포화). 예외가 진짜 회귀(비유한·넘침)를 숨기지 못하게.
  - 부작용: 긴 실행의 무계 사례가 7,939 → 11,879(3만 중 26% → 40%) — 폭 판정을 받는 사례가 그만큼 준다. 기본 시드의 무계 비율 하한·상한(200 중 20–80)은 그대로 통과.
- **퍼저 긴 실행 3만**(`compat-cache/fuzz-5a2.log`, release, 시드 1부터): **셋 다 실패 0** — 레이아웃 3만 94.0초(3.13 ms/사례, 가장 느림 172ms · 시드 17421, 실패 서명 0) · CSS 토큰 3만(살아남은 선언 236,593, 패닉 0) · 이미지 3만(실패 0).
- **테스트**: +3 → 1348 — `legacy_flex_row_gap_spaces_items_and_lines`·`legacy_flex_wrap_breaks_lines_and_grows_per_line`·`full_span_percent_grid_saturates_finite`, `flex_flow_wrap_wraps` 는 레거시 경로까지(두 경로). 퍼저 `flex_rng` 풀(`flex-wrap`·`gap`·`align-content`·`align-self`, 무계 풀에 극단 간격)과 `fuzz_generator_covers_its_spec` 하한.

#### 5b — 색(`r4-css-5a2` → `r4-css-5b`)

- **시스템 색 값 — 측정(구현 전, 2026-11-29)**: 손으로 쓴 로컬 페이지(`:root { color-scheme: light }`, 이름마다 `div` 에 `style.color = 이름` → `getComputedStyle(div).color`)를 Claude 데스크톱 앱의 내장 브라우저 창에 띄워 쟀다 — **Chromium 156.0.8078.100, macOS**(UA `… Chrome/156.0.8078.100 …`). 사이트 방문 없음(127.0.0.1 의 임시 정적 서버, 측정 뒤 지움). 탭의 `prefers-color-scheme` 을 라이트로 바꿔 다시 재도 **같은 값**이었고, `color-scheme: dark` 상자 안에서는 `Canvas` 가 `rgb(18, 18, 18)` 로 바뀌어 페이지가 라이트 값을 쟀음을 확인했다. 데스크톱 Chrome 과 같은 Blink 지만 사용자 Chrome 그 자체는 아니다(메모).

  | 이름 | 값 | 이름 | 값 |
  |---|---|---|---|
  | AccentColor | rgb(0, 117, 255) | AccentColorText | rgb(255, 255, 255) |
  | ActiveText | rgb(255, 0, 0) | ButtonBorder | rgb(0, 0, 0) |
  | ButtonFace | rgb(239, 239, 239) | ButtonText | rgb(0, 0, 0) |
  | Canvas | rgb(255, 255, 255) | CanvasText | rgb(0, 0, 0) |
  | Field | rgb(255, 255, 255) | FieldText | rgb(0, 0, 0) |
  | GrayText | rgb(128, 128, 128) | **Highlight** | **rgba(128, 188, 254, 0.6)** |
  | HighlightText | rgb(0, 0, 0) | LinkText | rgb(0, 0, 238) |
  | Mark | rgb(255, 255, 0) | MarkText | rgb(0, 0, 0) |
  | SelectedItem | rgb(179, 215, 255) | SelectedItemText | rgb(0, 0, 0) |
  | VisitedText | rgb(85, 26, 139) | | |
  | *옛 별칭* ActiveBorder | rgb(0, 0, 0) | ActiveCaption | rgb(255, 255, 255) |
  | AppWorkspace | rgb(255, 255, 255) | Background | rgb(255, 255, 255) |
  | ButtonHighlight | rgb(239, 239, 239) | ButtonShadow | rgb(239, 239, 239) |
  | CaptionText | rgb(0, 0, 0) | InactiveBorder | rgb(0, 0, 0) |
  | InactiveCaption | rgb(255, 255, 255) | InactiveCaptionText | rgb(128, 128, 128) |
  | InfoBackground | rgb(255, 255, 255) | InfoText | rgb(0, 0, 0) |
  | Menu | rgb(255, 255, 255) | MenuText | rgb(0, 0, 0) |
  | Scrollbar | rgb(255, 255, 255) | ThreeDDarkShadow | rgb(0, 0, 0) |
  | ThreeDFace | rgb(239, 239, 239) | ThreeDHighlight | rgb(0, 0, 0) |
  | ThreeDLightShadow | rgb(0, 0, 0) | ThreeDShadow | rgb(0, 0, 0) |
  | Window | rgb(255, 255, 255) | WindowFrame | rgb(0, 0, 0) |
  | WindowText | rgb(0, 0, 0) | | |

- **구현**:
  - **`rgb()`/`rgba()`·`hsl()`/`hsla()`**(`css/parse.rs` `parse_color_components`): 이름 둘은 같은 함수. 쉼표(옛) 문법 = 셋 + 쉼표 뒤 알파, 띄어쓰기(현대) 문법 = 셋 + `/` 뒤 알파. `none`(= 0)은 현대 문법만. `rgb` 의 쉼표 문법은 숫자와 `%` 를 섞지 못한다. `hsl` 은 색상에 숫자(도)·`deg`·`rad`·`grad`·`turn`, 채도·명도는 `%`(현대 문법은 같은 눈금의 숫자도). 알파는 숫자 또는 `%`, 모두 클램프·반올림. HSL→RGB 는 CSS Color 4 §7.1. `rgb()` 안의 `calc()` 는 아직 아님. **`oklch()`·`color-mix()` 는 그대로 버린다**(테스트로 고정).
  - **시스템 색**(`css/color.rs` `SYSTEM_COLORS`, 위 표 — 정렬, 대소문자 무시): **색 자리에서만** 색이 된다(`parse::system_color_value`) — 값 종류가 `Color` 인 속성, `background`·`border*`·그림자·그라디언트 정지점·`light-dark()` 의 색 자리. `parse_value` 자체는 그대로다: 이 이름들은 다른 곳에선 평범한 식별자(`transition-property: background`, 영역 이름 `menu`)라서. 라이트 값 고정(결정성) — 페이지가 `color-scheme: dark` 를 선언해도 라이트(메모).
  - **`.8` 알파 재파싱(IACVT 쪽)**: 문서의 짐작과 원인이 달랐다. `rgba(245, 245, 247, .8)` 은 전에도 파싱됐다. 진짜 원인은 `background: var(--x)` 처럼 **`var()` 가 든 단축의 재파싱이 일부 longhand 를 안 내면**(색만 있는 값은 위치·크기를 안 냄) 그 longhand 를 IACVT 로 세던 것(`style/variables.rs` `reparse`). 이제 그런 longhand 는 `initial` 이다(명세: 단축은 안 쓴 longhand 를 초기값으로). **그리는 결과는 같다** — 전에도 IACVT = `unset` = 이 비상속 longhand 들의 초기값이었다(`observation.txt` 23곳 모두 그대로가 확인). 바뀌는 것은 보고 수뿐: 유효한 선언이 IACVT 로 세지던 것(apple 17 · google 18 · docsrs 6 · github 5 · velog 3 · enwiki 1).
- **결과(`r4-css-5b`)**: 요소 diff 없음 · `observation.txt`·`unreachable.txt` 23곳 **바이트 단위 그대로** · 문서 높이·가장 넓은 상자 0곳 · ② 0.0735 (257) 그대로 · `[mb-budget]` 0.

  | 사이트 | 합산 ours | 주로 |
  |---|---|---|
  | rustlang | 73 → 23 | `hsla(0,0%,100%,.9)` 49 |
  | github | 259 → 202 | `canvastext`·`graytext` 키워드 폴백 32 · `border-color: canvastext` 12 · IACVT 5 |
  | google | 93 → 57 | IACVT 18(단축 재파싱) · `SelectedItem`·`ButtonBorder`·`CanvasText`·`ButtonFace` |
  | apple | 210 → 193 | IACVT 17(`background: var(--globalnav-background)`) |
  | microsoft | 48 → 32 | `background: windowText` 9 · `HighlightText`·`Highlight` 폴백 10 |
  | kakaocorp | 127 → 114 | `hsla()` 13 |
  | docsrs · velog · korea-kr · yna · bbc · enwiki | −6 · −3 · −3 · −2 · −1 · −1 | |
  | **합계(kowiki 제외)** | **1,172 → 967(−205)** · 옛 정의 1,186 → 981 | |

  남은 색 버림: `border-color: none`(github 1 — 명세상 무효), `scrollbar-color` 두 값·`color-scheme: light dark`(5단계 밖), 정의 안 된 `var()`(kakaocorp 181 — browser-too). 시간: `style_ms` github 181.9 → 188.7 · yna 226.3 → 235.4 · enwiki 82.4 → 86.4(+4% 안팎, 같은 엔진 잡음 범위).
- **테스트**(+5 → 1353): `modern_rgb_with_slash_alpha_and_none`·`comma_rgb_rejects_mixed_number_and_percent`·`hsl_both_syntaxes_and_hue_units`·`system_colors_resolve_to_light_values`(css) · `shorthand_var_reparse_resets_the_longhands_it_omits`(스타일). 퍼저: 새 난수열 `color_rng`(레이아웃 — 뽑은 선언 **옆에 덧붙임**, 처음엔 바꿔 끼웠더니 `var(--g)` 하한 20 을 19 로 밀어서 바꿈; 수프 — 규칙 본문에 30%) + 하한(200 중 20). 긴 실행 3만(`compat-cache/fuzz-5b.log`): 셋 다 실패 0(레이아웃 100.0초·실패 서명 0 · CSS 살아남은 선언 247,283·패닉 0 · 이미지 실패 0).
- **보조 지표 진행**: 새 정의 1,369(5단계 "전") → 5a 1,172 → **5b 967**. 목표 ≤666 까지 **301** 남음 — 5c 몫.

#### 5c-1 — `content` + 접근 가능한 이름(설계 — 구현 전, 2026-11-29)

- **지금**: `content` 는 값 종류 `Other` 라 토큰이 둘 이상이면 버려지고(apple `"\f8ff"/""` 102 …), 무엇보다 **의사 요소 셀렉터가 아무것에도 안 맞는다**(3차 4단계 — `match_pseudo_element` 가 늘 거짓, 규칙 색인이 아예 안 넣음). 그래서 파싱만 고쳐서는 이름에 못 들어간다.
- **범위**:
  - 파서: `normal | none | [<string> | attr(<이름>) | counter(…) | counters(…) | open-quote | close-quote | no-open-quote | no-close-quote | url(…)]+ [/ [<string> | attr()]+]?` → `Value::Content`. 값 종류 `Dedicated`. 그리기·`@supports` 는 여전히 아님(`RENDERED` 에 안 넣음 — `(content: "x")` 거짓 그대로).
  - 의사 요소 캐스케이드(`::before`/`::after` 만): 규칙 색인에 **두 번째 버킷**(`generated`) — 의사 요소 셀렉터를 의사 요소 **앞** 복합의 id/클래스/태그로 넣는다(`content`·`display` 를 선언하는 규칙만 — 다른 것은 결과를 안 바꾸니까). 요소마다 그 후보를 `MatchingMode::ForStatelessPseudoElement` 로 맞춰 보고(`dom_select::match_pseudo_element` 는 **이 모드에서만** before/after 에 참 — 보통 모드는 여전히 거짓이라 `a::before` 가 `a` 를 스타일하거나 `querySelector` 에 걸리지 않음), 같은 정렬(층·특정성·순서, `!important` 두 패스)로 `content` 와 `display` 의 승자를 정한다. 결과는 `StyledNode::generated`(앞·뒤 글, 대체 글). `display: none` 이거나 `content` 가 `none`/`normal` 이면 없음.
  - 글로 풀기(스타일 패스): 문자열 그대로, `attr(x)` = 요소의 속성 값(없으면 빈 글), 따옴표 = `“ ” ‘ ’` 근사(중첩 깊이 1), **`counter()`/`counters()` = 빈 글**(카운터 모델 없음 — 메모), `url()` = 빈 글(대체 글이 없으면 이름에 안 들어감).
  - **이름**(mb-agent, accname 1.2 §2F): 내용에서 이름을 만들 때 요소마다 `::before` 글 + 자식 + `::after` 글. `/` 뒤 대체 글이 있으면 그것이 대신한다(빈 대체 글 = 아무것도 안 넣음). **사용 영역(PUA) 글리프만 있는 글은 뺀다**(U+E000–F8FF, U+F0000–U+10FFFD — 아이콘 폰트). 숨은(`visibility`) 요소의 것은 기존 규칙대로 빠진다.
  - **상자는 만들지 않는다**(D7 — 생성 콘텐츠 그리기·배치는 5차). 그래서 enwiki 되돌아가기 링크 83·d2 "맨 위로" 는 이름이 생겨도 **상자가 0×0 이라 관찰에서 여전히 빠진다** — 측정으로 확인해 적는다.
- **판정**: 관찰 이름이 바뀌는 변경이다 — `compat4` 골든 8번(`::before { content: "Close" }`)이 이름 "Close" 가 되는지, 코퍼스 `observation.txt` 의 이름 변화를 요소마다 본다. 새로 닿지 않음 0 · 요소 diff(요소 키 기준) · 스타일 시간(의사 요소 후보 매칭이 더해짐 — github·apple·yna).

#### 5c-1 — 결과(`r4-css-5b` → `r4-css-5c1`)

- **구현**: 위 설계 그대로(`css/content.rs` · `rule_index` 의 `generated` 버킷 · `style/cascade.rs::generated_content` · `StyledNode::generated` · mb-agent `DomIndex` 의 앞·뒤 글과 `name_text`). 설계에 없던 둘:
  - **`visibility` 도 의사 요소 캐스케이드에 넣었다** — 첫 측정에서 github 탭 12개가 "Actions Actions" 처럼 두 번 읽혔다. Primer 의 `[data-content]::before { content: attr(data-content); visibility: hidden; height: 0 }`(굵은 글자 폭 예약)다. 숨은 의사 요소는 이름에 안 든다(Chrome 과 같음). 고친 뒤 github 이름 변화 0.
  - **조상 Bloom 필터**(`Cascade::ancestor_filter`, `cascade::element_hashes` — 스타일 DFS 에서 요소마다 태그·id·클래스 해시를 넣고 뺌): 생성 콘텐츠 후보의 98% 가 조상 걷기 끝에 실패했다(`span[rel~=mw:referencedBy] a::after` 가 모든 링크에서). 이 패스에서만 `AncestorHashes` 로 먼저 거른다 — 요소 캐스케이드는 그대로.
- **이름 변화(요소마다 판정)** — 요소 diff 는 이름만(키 집합·새로 닿지 않음 0):
  - mdn 11: 외부 링크 `… (external)` — `.external:after { content: "\200b" " (external)"; content: "\200b" / " (external)" }`(뒤 선언 = 대체 글). Chrome 이름과 같은 꼴 — **맞음**.
  - docsrs 2: `<summary>` 뒤 "Collapse"(`details[open] > summary::after`)·버전 링크 "▼" — 화면에 보이는 생성 글 — **맞음**.
  - 골든 `compat4` 8번: 이름 "" → **"Close"**(부록 E 대로). 다른 골든 그대로.
- **상자 확인 항목(3단계에서 옴)**: enwiki 되돌아가기 링크 83(`[rel~='mw:referencedBy']::before { content: '↑ ' }`)과 d2 "맨 위로"(`a.btn_go_top` — 글자 없음, 아이콘은 생성 콘텐츠)는 **5c-1 뒤에도 관찰에 없다**(`element_keys.txt` 0). 5c-1 은 이름만 채우고 상자를 만들지 않는다 — 두 링크는 생성 콘텐츠를 배치·그리는 **5차까지 빠진 채로 남는다**(D7, 그리기는 묻지 않고 넣지 않음).
- **수치**: 합산 ours(kowiki 제외) **967 → 824(−143)** · 옛 정의 981 → 838. apple 193 → 91(`"\f8ff"/""` 102) · enwiki 52 → 40 · github 202 → 186 · yna −6 · korea-kr −4 · mdn −2 · google −1(남은 `content` 버림은 `font` 단축 등 다른 것). ② 0.0735 (257) 그대로, 문서 높이·가장 넓은 상자 0곳, `[mb-budget]` 0. 목표 ≤666 까지 **158** 남음.
- **시간 — 주의**: 코퍼스 `style_ms` 는 `r4-css-5b` 대비 github 188.7 → 221.5 · enwiki 86.4 → 108.6 · yna 235.4 → 276.3 · apple 19.3 → 23.3 로 크게 올랐지만, **이 측정 동안 기계 부하가 높았다**(load average ~9 — 다른 세션의 빌드; 같은 엔진·같은 페이지의 `style_ms` 가 몇 분 사이 91 → 116 으로 흔들림). 그래서 **같은 빌드에서 생성 콘텐츠 패스만 켜고 끄는 교대 A/B**(임시 환경 변수, 지금은 지움)로 쟀다: enwiki 켬 121.0·125.3·119.0 / 끔 114.1·114.9·113.0(**+6%**; Bloom 없이는 134.8·135.2·137.5 — +18%) · github 켬 1190·1169·1180 / 끔 1130·1118·1136(+4%) · yna 켬 344·332·353 / 끔 307·333(+5%) · apple 켬 24.6·30.0·30.3 / 끔 25.0·29.4·26.2(잡음 안). 조용한 기계에서 다시 재는 것은 `r4-final` 에서.
- **테스트**(+4 → 1357): `content_parses_strings_attr_counters_quotes_and_alt_text`(css) · `before_and_after_content_resolve_through_their_own_cascade`(스타일 — 특정성·`!important`·`display: none`·의사 요소 선언이 요소에 안 감) · `before_content_enters_the_accessible_name`·`content_alt_text_replaces_the_glyph_in_the_name`(에이전트 — `/generated` 페이지: 문자열·`attr()`·대체 글·빈 대체 글·PUA·숨은 의사 요소·캐스케이드 승자). 골든 `compat4` 갱신(8번). 퍼저: CSS 수프에 `::before`/`::after` 규칙(새 난수열 `content_rng` — `content` 목록·대체 글·`attr()`·카운터·따옴표·70KB 문자열·`display`·`!important`·`:hover::before`), 기본 시드 통과(평평한 색인 대조 `IndexMismatch` 도 생성 콘텐츠를 비교).
- 진행 표 기록: **5c-1 = 이름에 반영**(그리기 아님 — `RENDERED` 에 안 넣음, `@supports (content: …)` 거짓 그대로).

#### 5c-2 — `outline` 단축(`r4-css-5c1` → `r4-css-5c2`)

- **결정: 파싱만**(그리기 없음). 문서는 포커스 링에 한해 그리기를 선택으로 두었다. 엔진에는 지금 윤곽선을 그리는 길이 없고, 그리면 `:focus-visible` 외에도 `outline: 1px solid` 를 단 모든 상자의 스크린샷이 바뀐다 — 그리기는 새 페인트 기능이라 이 단계에서 넣지 않는다(5차 후보). 그래서 `outline-*` 는 `RENDERED` 에 안 넣었고 `@supports (outline: …)` 는 계속 거짓(`UNRENDERED` 손볼 것 없음).
- **구현**(`css/shorthand.rs` `parse_outline_shorthand`): `<color> || <style> || <width>` 순서 없이 하나씩 → `outline-width`/`-style`/`-color`. 빠진 것은 초기값(`medium` = 3px · `none` · `currentcolor`). 스타일은 테두리 스타일에서 `hidden` 을 빼고 `auto` 를 더한 것. 너비·색은 테두리 파서 그대로(calc·시스템 색 포함). `longhands_of` 에 넣음(전역 키워드·`var()`). 값 종류: `outline` = `Dedicated`, `outline-style` = 키워드 목록(전엔 `Other`).
- **결과**: 요소 diff 없음 · `observation.txt` 23곳 그대로 · ② 그대로 · `[mb-budget]` 0. 합산 ours(kowiki 제외) **824 → 710(−114)** · 옛 정의 838 → 724: github −40 · microsoft −23 · rustlang −13 · korea-kr −12 · google −10 · bbc·docsrs·kakaocorp −4 · enwiki −3 · hani −1. 목표 ≤666 까지 **44** 남음.
- **테스트**(+1 → 1358): `outline_shorthand_sets_width_style_and_color`. `declaration_reasons_follow_the_frozen_order` 의 "전용 파서 없는 다중 토큰" 예시를 `outline` 에서 `scroll-snap-type` 으로(분류 규칙은 그대로). 퍼저: CSS 수프에 새 난수열 `paint_rng`(5c-2…4 의 그림 쪽 값 — 지금은 `outline` 모양 여덟).
- 진행 표 기록: **5c-2 = 파싱만**.

#### 5c-3 — 그라디언트 배경과 마지막 층 색(설계 — 구현 전)

- **지금**: 그라디언트 파서는 `to <변>` 넷과 `%` 정지점만 안다 — 각도(`180deg`)·모서리(`to top right`)·길이 정지점(`#fff 0`, `20px`)·두 위치 정지점·색 힌트·`radial-gradient` 의 모양·크기·`at` 이 하나라도 있으면 선언째 버린다(yna·daum·naver·hani·apple·korea-kr…). 여러 층(`a, b`)도 통째로 버린다.
- **범위(그리기)**:
  - `linear-gradient`: 각도(`deg`·`rad`·`grad`·`turn`, 단위 없는 `0`)와 모서리 방향. 페인터는 방향 벡터로 그레이디언트 선을 만든다 — 길이 = `|W·sinθ| + |H·cosθ|`(CSS Images 3 §3.1.1), 모서리는 반대 대각선에 수직인 방향. 옛 `to <변>` 넷은 같은 결과.
  - 정지점: 색 + 위치 0–2개(`%`·길이·`0`·calc 의 px 몫) — 두 위치는 같은 색 정지점 둘, 색 힌트(위치만)는 받고 무시(근사). 길이 위치는 페인트 때 그레이디언트 선 길이로 나눠 비율로.
  - `radial-gradient`: `[circle | ellipse] || <크기>` 와 `at <위치>` 를 파싱. 그리기는 위치(중심)만 반영 — 모양·크기는 지금의 근사(상자 비율 타원, 반지름 = 중심에서 먼 변까지)로 둔다(메모).
  - **여러 층**: `background`·`background-image` 의 쉼표 목록 — 층마다 파싱하고, **색은 마지막 층에서만** 유효(다른 층에 색이 있으면 선언 무효 — 명세). 우리 모델은 이미지 한 장이라 **맨 위 층(첫 층)의 이미지**와 그 층의 위치·크기를 쓴다(아래 층은 안 그림 — 근사, 메모).
  - `background: currentColor`(microsoft 3)는 색 자리로.
  - 밖: `-webkit-gradient()`·접두사 없는 옛 문법 `linear-gradient(top, …)`(Chrome 도 버림)·반복 그라디언트·`conic-gradient`·`background-repeat`/`-clip` 쉼표 목록.

#### 5c-3 — 결과(`r4-css-5c2` → `r4-css-5c3`)

- **구현**(그리기): `css/gradient.rs` 다시 씀 — 방향 `Angle(도)`·`Corner{right,bottom}`(+ 옛 `to <변>` 넷), 정지점 위치 `StopPosition::{Fraction, Px}`(0–2개, 색 힌트는 받고 무시), `radial-gradient` 의 `[circle|ellipse] || <크기>`·`at <위치>`(1–2값 — 네 값 오프셋 꼴은 버림) → `GradientKind::Radial { at }`. 페인트: `render::GradientGeometry::of`(선형 = 중심을 지나는 그레이디언트 선, 길이 `|W·dx| + |H·dy|`; 방사 = 중심과 축별 먼 변까지의 반지름 — 가운데면 전과 같음) 하나를 정지점 풀이(px ÷ 선 길이)와 래스터가 같이 쓴다. 층: `background` 를 쉼표로 나눠 층마다 파싱(`shorthand::comma_list`), 색이 마지막 층 아닌 곳에 있으면 선언 무효, 이미지·위치·크기는 이미지가 있는 맨 위 층 — `background-image` 목록도 같은 규칙(`parse_background_image_list`). `background: currentColor` 는 색 자리.
- **근사(메모)**: 이미지 한 장만 그린다(아래 층 안 그림). 방사형의 모양·크기 키워드는 파싱만(상자 비율 타원, 먼 변 반지름 — Chrome 의 기본 `farthest-corner` 는 ×√2). 색 힌트는 선형 전이.
- **결과**: 요소 diff 없음 · `observation.txt`·`unreachable.txt` 23곳 그대로 · 문서 높이·가장 넓은 상자 0곳 · ② 그대로 · `[mb-budget]` 0. 합산 ours(kowiki 제외) **710 → 632(−78)** · 옛 정의 724 → 646: yna −18 · daum −16 · github −10 · naver −9 · hani −6 · apple·google −4 · korea-kr·microsoft −3 · kakaocorp −3 · hn −2.
- **보조 지표 목표(≤666) 도달** — 새 정의 632 / 옛 정의 646(옛 정의 목표 ≤673 도 도달). 판정은 `r4-final` 에서. 지시대로 5c-4 는 그래도 한다(5–7 은 부모에게 먼저 물음).
- **hn `ok` → `ok*`**(오프라인 미스 1): `background: url("triangle.svg"), linear-gradient(…)` 이 이제 파싱돼 `triangle.svg` 를 요청하는데, 동결 캐시에 없다(보충은 D1 대로 두 번뿐이라 받지 않음). 견고성 지표(패닉·타임아웃·이동 실패)는 그대로. 화면에서는 hn 투표 화살표 그림 자리 — 캐시가 있었다면 그려졌을 것.
- **남은 `background*` 버림**: `background-position` 네 값 꼴(`top 50% right 20px` — kakaocorp 19·yna 4·github 4, **5c-4 몫**), 위치 네 값이 든 `background` 단축(kakaocorp 12·google 2·enwiki 4 — 5c-4), `background-repeat`·`-clip` 쉼표 목록(github 5·naver 2 — 밖), `linear-gradient(top, …)`(google 3 — Chrome 도 버림).
- **테스트**(+5 → 1363): `gradients_take_angles_corners_length_stops_and_radial_preludes`·`background_layers_keep_the_top_image_and_the_final_colour`(css) · `gradient_angles_and_corners_set_the_gradient_line`·`background_color_only_in_the_final_layer`·`length_stops_divide_by_the_gradient_line`(render). 기존 두 테스트는 새 타입으로 단언만 고침(`Radial { at: CENTER }`, `StopPosition::Fraction`). 퍼저: `paint_rng` 풀에 그라디언트·층 여덟.
- 진행 표 기록: **5c-3 = 그리기**(층은 맨 위 이미지 한 장).

#### 5c-4 — 위치 값(설계 — 구현 전)

- **지금**: `background-position` 은 두 값을 순서대로 x·y 로 받고 키워드를 축에 안 맞춘다(`top` → x 의 키워드 폴백 — rustlang 8 등), 세·네 값 꼴(`top 50% right 20px`, `right 8px center`)은 버린다. `object-position`·`transform-origin`·`perspective-origin` 은 값 종류 `Other` 라 두 값이면 버린다.
- **범위**: 공용 `<position>` 파서(`css/position.rs`): 한 값(키워드면 그 축, 다른 축 `center`) · 두 값(가로 먼저, 키워드끼리는 순서 자유 — `top left`) · 세·네 값(키워드 + 오프셋 — `background-position` 만 세 값). 축 값은 `left`/`top` = 0%, `center` = 50%, `right`/`bottom` = 100%, 끝에서 잰 오프셋은 `calc(100% − o)`(`Calc` 합).
  - `background-position`(+ `background` 단축의 위치, 쉼표 목록은 맨 위 층 = 첫 값): **그리기 — 타일이 있을 때만**(`background-size` 가 있어 그림 크기를 아는 경우) `%`·calc 를 (상자 − 그림)에 대해 풀어 위치를 정한다. 타일 없는 옛 경로(상자에 늘리기·스프라이트 자르기)는 지금처럼 px 만 쓴다 — `%` 를 거기에 넣으면 스프라이트가 엉뚱하게 밀린다.
  - `object-position`·`transform-origin`(+ z 길이)·`perspective-origin`: **파싱만**(검사 뒤 원문 보관 — 아무도 안 읽음). `transform-origin` 을 그리지 않는 이유: 엔진의 변환은 지금 상자 가운데 기준이라 원점을 반영하면 회전·확대가 든 화면·히트·클립이 같이 바뀐다 — 그리기 단계 밖(5차).

#### 5c-4 — 결과(`r4-css-5c3` → `r4-css-5c4`)

- **구현**: `css/position.rs`(`parse_position` — `Form::{Background, Position, Origin}`; 축 값은 `%` 또는 `Calc` 합, 끝에서 잰 오프셋 = `100% − o`; 다른 축은 `center`). `background-position` 은 쉼표 목록의 첫 층, `background` 단축의 위치도 같은 파서(전엔 키워드를 축에 안 맞추고 두 값만). 페인트(`display_list::background_image_command`): 타일이 있으면 위치를 (상자 − 타일)에 대해 `length_like` 로 풂, 타일 없는 옛 경로는 px 만(전과 같음). `object-position`·`transform-origin`(+ `-webkit-` 별칭)·`perspective-origin` 은 파싱만(원문 `Keyword`).
- **바뀐 계산값 하나**: 한 값 `background-position: 5px` 의 y 가 0px → **50%**(명세의 `center`). 타일 없는 화가는 px 만 읽으니 그리는 결과는 같다(`background_position_omitted_y_is_center` 로 이름·단언 고침).
- **결과**: 요소 diff 없음 · `observation.txt`·`unreachable.txt` 23곳 그대로 · 문서 높이·가장 넓은 상자 0곳 · ② 그대로 · `[mb-budget]` 0. 합산 ours(kowiki 제외) **632 → 516(−116)** · 옛 정의 646 → 530: kakaocorp −33 · yna −31(`object-position: center top` 24) · github −10 · daum −8 · rustlang −8(`top`·`bottom` 축 오배정 키워드 폴백 8 → 0) · hani −6 · enwiki −6 · korea-kr −5 · google −3 · velog·apple −2 · naver·docsrs −1.
- **yna 오프라인 미스 18 → 20**: 네 값 위치가 든 `background` 단축이 이제 파싱돼 동결 캐시에 없는 그림 둘을 요청한다(hn 과 같은 동결 캐시 흔적 — `ok*` 그대로).
- **남은 위치 버림**: `mask-position`(github 1 — 5c-7 몫), `background-position: center calc(100% + 2px)`(hani 1)·`calc(100% - 2px) 56%`(docsrs 1) — 아래.
- **테스트**(+2 → 1365): `positions_take_keywords_in_either_order_and_edge_offsets`(css) · `background_position_percentages_and_edge_offsets_place_the_tile`(render). 퍼저: `paint_rng` 풀에 위치 여덟.
- 진행 표 기록: **5c-4 = `background-position` 그리기(타일이 있을 때) · `object-position`/`transform-origin`/`perspective-origin` 파싱만**.

### 설계 결정

- **5c 는 우선순위 순서와 개수로 끝낸다**(2차 리뷰 반영 — "남은 시간 안에서" 대신). 5c 의 대부분은 버림 지표만 줄이므로, 아래 순서로 하나씩(항목 하나 = 하위 커밋 하나) 하고 **위 넷은 꼭**, 나머지는 **최대 셋 더** 한다. 그 밖은 5차로 넘기고 진행 표에 적는다.
  1. `content` 파싱 + 접근 가능한 이름(에이전트가 보는 이름이 바뀜);
  2. `outline` 단축(포커스 링 — 스크린샷);
  3. 그라디언트 배경과 마지막 층 색(배경이 사라져 글자가 안 보이는 경우);
  4. 위치 값 3–4개(`background-position`·`object-position`·`transform-origin`);
  5. `transform` 조합 문법;
  6. `filter`·`backdrop-filter` 파싱만;
  7. `clip-path`·`mask*` 파싱만.
  항목마다 "그리기/파싱만/이름에 반영"을 진행 표에 적는다. `@supports` 가 파싱만인 값을 참으로 보지 않게 `UNRENDERED` 를 같이 고친다.
- 새 단축 파서는 `css::longhands_of` 에 넣고, 길이는 `parse_length_or_number` 로 읽는다.

### 테스트 (5단계)

- 5a: `two_value_gap_sets_row_and_column`, `two_value_overflow_hidden_auto_clips_both_axes`(이름을 고침 — 리뷰 반영), `overflow_visible_on_one_axis_computes_to_auto`, `grid_area_slash_places_by_line_numbers_and_swaps_reversed`, `aspect_ratio_gives_a_replaced_box_its_height`, `aspect_ratio_with_min_height_auto_grows_to_content`, `flex_flow_wrap_wraps`.
- 5b: `modern_rgb_with_slash_alpha_and_none`, `comma_rgb_rejects_mixed_number_and_percent`, `system_colors_resolve_to_light_values`.
- 5c: `before_content_enters_the_accessible_name`, `content_alt_text_replaces_the_glyph_in_the_name`, `background_color_only_in_the_final_layer`.
- 퍼저 CSS 토큰 템플릿에 새 문법.

### 측정·완료 기준 (5단계)

| 기준 | 판정 |
|---|---|
| 합산 ours | `r4-base-sup` 대비 **−50%** at `r4-final`(N2) |
| 5a 항목의 버림 | 0(남으면 사유) |
| 에이전트 영향 기준(공통) | 새로 닿지 않게 된 요소 0. 5c 의 이름 변화는 요소마다 판정 |
| 요소 diff | 5a 는 배치가 바뀌므로 문서 높이·가장 넓은 상자 변화를 사이트별로 메모 |

**5단계 완료 판정(`r4-final`, 2026-11-29)** — 5c 는 위 넷(1–4)으로 끝냈다. 5–7(`transform` 조합·`filter`/`backdrop-filter`·`clip-path`/`mask*`)은 **사용자 결정 "바로 r4-final"(2026-11-29)** 로 5차로 넘김. 끼워 넣기 1/2(5a′).

| 기준 | 판정 |
|---|---|
| 합산 ours −50% | `r4-css-p` 1,383(새 정의 1,369) → **`r4-final` 516** — 기준 1,332 의 −61.3% ✅(옛 정의 530 · −60.6% ✅) |
| 5a 항목의 버림 0 | 남음 **9 — 모두 `subgrid`**(github; 쓰는 클래스가 관찰 문서에 없어 받지 않기로 — 5a 메모) |
| 새로 닿지 않게 된 요소 | **0**(모든 부분 라벨). 5c-1 이름 변화: mdn 11(`(external)`)·docsrs 2(`Collapse`·`▼`)·골든 8번 "Close" — 모두 맞음 |
| 요소 diff · 문서 높이 · 가장 넓은 상자 | 요소 키 diff 0. 문서 높이(`r4-css-p` → `r4-final`): github 13,135 → 6,742 · yna 16,151 → 16,381 · hani 6,714 → 7,116 · bbc 7,230 → 7,336 · enwiki 9,796 → 9,910 · mdn 5,856 → 5,760 · korea-kr 5,552 → 5,546. 가장 넓은 상자 변화 0 |
| 확인 항목 — enwiki 되돌아가기 83 · d2 "맨 위로" | 이름은 생기지만(`'↑ '`) **상자가 없어 관찰에 없음 — 5차까지 빠진 채** |
| 시간(참고 — 5단계 기준 없음) | 조용한 기계(load ~2)에서 `style_ms` `r4-css-p` → `r4-final`: github 170.1 → 176.7(+4%) · enwiki 80.6 → 86.7(+8%) · yna 210.5 → 226.3(+8%) · apple 17.5 → 19.1(+9%) · mdn 12.9 → 14.0(+9%). 대부분 5c-1 의 생성 콘텐츠 패스(교대 A/B +4–6%)와 5a′·5b 의 몫 |
| 견고성 | panic·timeout·nav-fail 0 · `[mb-budget]` 0 · 퍼저 3만 실패 0 · hn·yna 의 새 오프라인 미스는 동결 캐시 흔적 |

### 위험 (5단계)

- `aspect-ratio`·`flex-wrap` 은 실사이트 배치를 꽤 바꾼다. 3차 5m 처럼 사이트별 원인을 적는다.
- 5c 를 끝까지 못 하면 보조 지표에 못 미칠 수 있다. 보조 지표라 4차 완료를 막지 않는다.

### 노력 (5단계)

M (3~4일).

---

## 4차 전체 노력·위험 요약

- 합계 **약 24~26일 상당**: 0(3.5) + 1(3.5~4) + 2(7) + 3(5) + 4(2) + 5(3~4). 일수는 상대 크기이고(3차 교훈), 끝은 개수 규칙(2단계 3겹·표 밖 6개, 3c 모양 다섯, 5c 우선순위 넷 + 최대 셋, 단계당 끼워 넣기 2개)이 정한다.
- 가장 큰 불확실성은 **2단계 양파 깊이**와 **3c 넓은 상자 원인 수**다.
- 견고성 쪽 새 위험은 거의 전부 2단계에 있다(스크립트가 더 멀리 감). 3차가 만든 그물(정책 게이트·`[mb-budget]`·settle 벽시계·트리 변경 깊이 검사·`catch_unwind`)을 지나는지가 리뷰 체크 항목이다.
- 측정 쪽 새 위험: 1b 의 거짓 거절(우리 레이아웃 갭이 엉뚱한 덮개를 고름 — 임계값은 사용자 확인), ours/browser-too 표를 결과 뒤에 고치고 싶은 유혹(P2b — 고치면 옛 정의 열을 나란히).

---

## 진행 표

4차 기준선은 `r4-base`(0단계 끝)와 `r4-base-sup`(2단계 보충 ② 뒤)다. 0행은 `r4-base` 값이다(2026-11-28). 목표는 [N2](#n2-d4-목표-고쳐-쓰기-d4-를-다시-정함)(사용자 결정 2026-11-28 — D4 를 대체).

| 단계 | 상태 | 커밋 | 테스트 수 | 코퍼스 fail/panic/timeout | 기대 컨트롤 누락 | `obs_unreachable`(ours) 관찰 요소당 비율(절대 수) · 구성 hidden/clipped/offscreen_x/intercepted(참고) | `Uncaught`(중복 제거) / 스크립트 완주 / missing-api 첫·어느 줄 | 합산 ours / 버린 규칙 ours(참고) | 메모 |
|---|---|---|---|---|---|---|---|---|---|
| 3차 끝(`final`) | ✅ | `cef51c5` | 1173 | ok 12 + ok* 8 · nav-fail 1(crates.io) · panic 0 · timeout 0 · blocked 2 · robots skip 2 · `[mb-budget]` 0 | 7/20 (naver·daum·hani·korea-kr·velog·d2·google) | 미측정(클립 거절 276) | 83(중복 포함 96) / 미측정 / 10 · 14 | 1,356 / 1,506 | `r4-check` 재생이 `final` 과 같음([부록 D](#부록-d--측정-재현과-명령)) |
| 0 측정 정비 | ✅ 완료 — ② 목표 창 결정(2026-11-28) · F ✅(`e034ae2`, 각 3만·실패 0) | `4f46de3`(P) · `68498f3`(K5·P2b 세로) · `d263093`(S) · `6e62671`(보충 ①) · `e034ae2`(G) · (T·`r4-base` 커밋 대기) | 1201 | `r4-base`: ok 12 + ok\* 9 · nav-fail **0** · panic 0 · timeout 0 · blocked 2 · robots skip 2 · `[mb-budget]` 0 | **6/20** (naver·daum·hani·korea-kr·velog·google) | **0.1800 (796)** · 359/73/94/270 (첫 P2b 표 0.1836·812) | 83(96) / **179/272 (65.8%)** / 10 · 14 | 1,356(kowiki 제외 1,346) / 1,506 | `r4-p0` → `r4-k5`(빈 diff) → `r4-sup1`(확인) → **`r4-base`**. **목표 창 결정**: hidden 0 · intercepted ours ≤135 · offscreen_x ours ≤28 · clipped 목표 없음(절대 수) |
| 1 에이전트 정합성 | 진행 중 — P ✅ · 1a ✅ · 1b ✅ · 1c·1c′ ✅(끼워 넣기 2/2 사용, 1단계 예산 소진) · 1d ✅(코드 변경 없음) · 1e ✅ · **계약 갱신 구현됨(커밋 대기, eval 은 사용자 터미널)** — Tab + Enter 힌트 뺌(결정 나), Enter 활성화는 5차 후보 | P·1a `91f8260` · 1b `4f3e8b4` · 1c·1c′ `0d475c4` · 1d `a6ed71c` · 1e `3067749` · 계약 커밋 대기 | 1236 → 1238(1d 고정 테스트 +2) → 1240(1e +2) → 1243(계약 힌트 +3) | 1a(`r4-vis-1a`): 그대로 · nav-fail 0 | 1a: **8/20**(+kakaocorp·enwiki — 스크립트가 여는 화면, 2단계·1b-z 에서 다시 봄) | "전" `r4-base` 0.1800 (796) · 359/73/94/270 → 1a **0.1078 (438/4,064)** · 0/73/94/271 → 1b **0.1004 (408/4,064)** · 0/73/94/241(z-order 0) | | | P: 확인 라벨 `r4-s1-check` = `r4-base`(빈 diff). `intercepted` 306 중 링크 287 — 1b 임계값 걸림 예상. 1a: 사라진 359 = `r4-base` `hidden` 그대로, 새로 닿지 않음 0, d2 이름 변화 1(정상). ① 8/20 추적: enwiki 는 1b-z 뒤 다시 봄("Main menu" 는 닿게 됐지만 `main page` 는 닫힌 드롭다운 — 2단계), kakaocorp 는 2단계. 1b(`r4-vis-1b` = `r4-vis-1b2`): 요소 diff 없음. **새로 닿지 않음 32 — 1단계에서 받아들임(사용자 2026-11-28)**: apple 12(현재가 아닌 갤러리 슬라이드, `pointer-events:none` — Chrome 도 못 누름, 현재 슬라이드는 스크립트 몫 → **2단계**) · 20 = 맞아진 페인트 순서가 드러낸 레이아웃/JS 갭(yna 8 넘친 그림·메뉴 겹침 · korea-kr 2 넘친 그림 · enwiki 2 1,204px 체크박스 · mdn 2 사이드바 겹침 · github 1 넓은 버튼 글자 → **3단계**; velog 5 스크립트가 치울 떠 있는 헤더 → **2단계**). **임계값 걸림**: 새 거절 274(6.74%) · mdn 81·apple 44·yna 29·microsoft 26, 처방 뒤 129(`sticky` 빼면 52) → **결정: 거절 유지 + 링크 URL 을 untrusted 로 알림**(3단계까지의 완화책). 1c(`r4-vis-1c`) = 1c′(`r4-vis-1c2`) = 1b2: 이제 거절되는 `offscreen_x` 94(링크 86 `navigate` URL · 버튼 8 Tab 힌트). **1c′ 결정(사용자 2026-11-29)**: 스스로 못 누르는 체크박스·라디오는 누를 수 있는 연결된 라벨을 누른다(관찰 계약 그대로) ([1단계 메모](#1단계-구현-메모-2026-11-28)) |
| 1b-z′ 쌓임 맥락(**끼워 넣기 1/2**) | ✅(커밋 대기, 1b 와 함께) | | | | | | | | `z-index:auto` positioned 상자는 쌓임 맥락이 아님(CSS 2.1 부록 E) — 1b-z 가 드러낸 페인터 단순화, `r4-vis-1b` 첫 실행의 새로 닿지 않음 46 중 37 |
| 2 작은 JS | ✅ **완료(2026-11-29) — ① 목표 미달 8/20(범위 결정 4 + 진단 4, 사용자 결정 "진단 후 닫기")** · 2a ✅ · 2a-cap ✅ · 2b ✅(새로 닿지 않음 2 — 받아들임) · 2b 3겹 ✅ · 2c ✅ · 보충 ② ✅ · ④·③·견고성·새로 닿지 않음 ✅ | 2a `c76b2be` · 2a-cap `e60606f` · 2b `4fafa26` · 보안 `af1a065` · 2b 3겹 `8be909b` · 2c `2d54953` · 보충 ②·2단계 닫기 문서 커밋 대기 | 1243 → 1265(2a +22) → 1268(2a-cap +3) → 1286(2b +18) → 1288(2b 보안 수정 +2 — 따로 커밋) → 1290(2b 3겹 +2) → 1296(2c +6) | `r4-js-1`: ok 12 + ok\* 9 · nav-fail 0 · panic 0 · timeout 0 · `[mb-budget]` 0 → `r4-js-4`: ok 13 + ok\* 8(daum 미스 0) · 그 밖 그대로 | `r4-js-1`…`r4-js-4`·`r4-js-sup`: 8/20(그대로) — **목표 미달**, 진단표는 2단계 완료 기준 | `r4-js-1` **0.1012 (413/4,079)** · 0/76/94/243 — +5 는 korea-kr 새 요소, 새로 닿지 않음 0 → `r4-js-2` **0.1164 (416/3,575)** · 0/76/95/245 — enwiki 접힌 navbox −506, **새로 닿지 않음 2**(enwiki 목차) → `r4-js-4` **0.1164 (417/3,583)** · 0/76/95/246, 새로 닿지 않음 0 | `r4-js-1`: 52 / **224/272 (82.4%)** ← 179/272 / **6 · 9** ← 10 · 14 → `r4-js-2`: 40 / **235/272 (86.4%)** / **2 · 4** → `r4-js-3`: 41 / **236/272 (86.8%)** / **1 · 2** → `r4-js-4`: 36 / **244/272 (89.7%)** / **1 · 1** | | 겹마다 `r4-js-1`… → 보충 ② → `r4-js-sup`(후) / `r4-base-sup`(③④·보조의 기준). 2a: [2단계 메모](#2단계-구현-메모-2026-11-29). 표 밖 4/6(`attributes`·`getComputedStyle`·`AbortController`·`crypto`). 2a-cap 확인 라벨 `r4-js-1cap` = `r4-js-1`(빈 diff) |
| 2a-keep 떼어 낸 노드 살림(**끼워 넣기 1/2**) | ✅(커밋 대기, 2a 와 함께) | | | | | | | | jQuery `buildFragment` 가 비운 상자의 노드를 다시 넣음 — tombstone 대신 떼어 놓기(`innerHTML =` 만 tombstone). 대가: 떼어 낸 서브트리는 문서가 바뀔 때까지 아레나에 남음(사용자 결정 2026-11-29) |
| 3 레이아웃 | ✅ **완료(2026-11-29)** — 끼워 넣기 2/2(S7·S6) · 3d·3e → 5차 · P ✅ `ace4989` · **3a(mdn 111 받아들임) + 3c-1(S2, + flex 세로 stretch) ✅ `eb35e2a`** — 남은 5개는 S6 이 맡음 · 3b ✅ `7b9f576` · 3c-2(S3) ✅ `0d43f26` — 넓은 사이트 8 → **3**(기준 ≤3 맞춤) · S7 ✅ `6296a7f` · **S6 — 아홉 다시 닿음 · `offscreen_x` 37 → 1, 새로 닿지 않음 11 받아들임(사용자 2026-11-29)** · 3d·3e → 5차 · 끼워 넣기 2/2(S7·S6) | P `ace4989` · 3a + 3c-1 `eb35e2a` · 3b `7b9f576` · 3c-2 `0d43f26` · S7 `6296a7f` · S6 + 3단계 닫기 커밋 대기 | 1298(P 는 probe 만) → 1308(3a +10) → 1311(3c-1 +3) → 1312(3b +1) → 1313(3c-2 +1) → 1314(S7 +1) → 1315(S6 +1) | `r4-layout-p`: ok 17 + ok\* 4(crates.io 포함 — hani `ok*` → `ok`) · nav-fail 0 · panic 0 · timeout 0 · `[mb-budget]` 0 → `r4-layout-s6`: 같음(ok 17 + ok\* 4 · panic·timeout·nav-fail 0 · `[mb-budget]` 0) | 8/20(3단계 내내 그대로 — 3단계 몫 아님) | `r4-layout-p` **0.1164 (417/3,583)** · 0/76/95/246 → 3a `r4-layout-3a` **0.1281 (459/3,583)** · 0/189/93/177(새로 닿지 않음 123: mdn 111 사이드바 스크롤 상자 · apple 11 + google 1 = S2 가 드러남) → 3c-1 `r4-layout-3c1b` 0.1248 (437/3,501) → 3b 0.1088 (381) → 3c-2 0.0997 (349) → S7 0.0960 (336/3,500) → **S6 `r4-layout-s6` 0.0740 (259/3,499) · 0/183/1/75** — `offscreen_x` ours **95 → 1** | | | "전" = `r4-layout-p`(`r4-js-sup` 과 옛 열 같음 — hani 광고 미스 1 → 0 만). 넓은 상자 8곳 · 3c 원인표 모양 다섯(S1 3b · S2·S3 엔진 3c · S4 browser-too · S5 D7) · 목차 토글 = 블록 흐름 absolute 채움 폭(S7, 3a–3e 밖) · 3d·3e 코퍼스 대상 없음 — [3단계 메모](#3단계-구현-메모-2026-11-29) |
| 4 셀렉터 | ✅ **완료(2026-11-29)** — P ✅(숨김 규칙 0 · 가 에서 잃는 요소 0 → R1 권고 가 · **N5 결정 나**) · 4a ✅(골든 7번 사라짐) · **4a′ ✅(끼워 넣기 1/2 — 대화상자·팝오버 열기)** · 4b ✅(`:target`) · 4c ✅(apple 스타일 시간 ×1.17 > ×1.1 — **사용자가 받아들임**) · 4d ✅(`:defined` 항상 참) · 표 밖 API 4/6 그대로 | P `19608c6` · 4a + 4a′ `dd2be25` · 4b `4e46194` · 4c `8e2afad` · 4d + 4단계 닫기 커밋 대기 | 1315(P 는 probe 만) → 1317(4a +2) → 1321(4a′ +4) → 1322(4b +1) → 1330(4c +8) → 1331(4d +1) | `r4-sel-p` → `r4-sel`: ok 17 + ok\* 4 · blocked 2 · skip 2 · `[mb-budget]` 0 그대로(바뀐 옛 열은 CSS 셀렉터 몫뿐) | 8/20(그대로 — 4단계 몫 아님) | 0.0740 (259/3,499) 그대로 — 새로 닿지 않음 0, 요소 diff 0 | | 버린 규칙 ours(참고) **1,506 → 152** | "전" = `r4-sel-p`, "후" = `r4-sel`. `style_ms` github 184.4 → 180.1 · apple 16.3 → 18.6([완료 판정](#측정완료-기준-4단계)) |
| 4a′ 대화상자·팝오버 열기(**끼워 넣기 1/2**) | ✅(커밋 대기, 4a 와 함께) | | | | | | | | 4a 의 UA 숨김만으로는 닫힌 대화상자·팝오버를 열 길이 없음 — `show`/`showModal`/`close`, `showPopover`/`hidePopover`/`togglePopover`, `popovertarget`(사용자 "4a′ 넣고 커밋" 2026-11-29). 표 밖 API 아님(기존 요소의 빠진 멤버) |
| 5 CSS 값 | ✅ **완료(2026-11-29)** — P ✅ · 5a ✅(분류표 `spec-invalid` 먼저) · 5a′ ✅(끼워 넣기 1/2) · 5b ✅ · 5c-1 `content`+이름(이름에 반영) · 5c-2 `outline`(파싱만) · 5c-3 그라디언트·층(그리기) · 5c-4 위치 값(`background-position` 그리기·나머지 파싱만) · **5c-5~7 → 5차**(사용자 "바로 r4-final") | P `1e8ea6c` · 5a `7579478` · 5a′ `2bf25ad` · 5b `3c072e5` · 5c-1 `4443f33` · 5c-2 `bb9d2ca` · 5c-3 `50d6052` · 5c-4 `b6bfba6` · 5단계 닫기 커밋 대기 | 1331(P 는 문서만) → 1345(5a +14) → 1348(5a′ +3) → 1353(5b +5) → 1357(5c-1 +4) → 1358(5c-2 +1) → 1363(5c-3 +5) → 1365(5c-4 +2) | `r4-final`: ok 16 + ok\* 5(hn·yna 새 미스 = 동결 캐시 흔적) · blocked 2 · skip 2 · panic·timeout·nav-fail 0 · `[mb-budget]` 0 | 8/20(그대로) | **`r4-final` 0.0734 (257/3,499) · 0/183/1/73** | 36 / 244/272 (89.7%) / 1 · 1 | **1,383(새 정의 1,369) → `r4-final` 516**(옛 정의 530; 기준 1,332 · 목표 ≤666 ✅) / 152 | 라벨 `r4-css-p` → `r4-css-5a-p` → `r4-css-5a` → `r4-css-5a2` → `r4-css-5b` → `r4-css-5c1` → `-5c2` → `-5c3` → `-5c4` → **`r4-final`**. [5단계 메모](#5단계-구현-메모-2026-11-29) · [N2 최종 판정](#n2-최종-판정-r4-final-2026-11-29--목표는-결정-그대로-조정-없음) |
| 5a′ 레거시 flex `gap` + 행 `flex-wrap`(**끼워 넣기 1/2**) | ✅ `2bf25ad` — ② 0.0735 (257) · intercepted ours 73 · 새로 닿지 않음 0 · 퍼저 시드 185 는 예외(사용자 2026-11-29 — `repeat(1000` 무계 표식 + 고정 테스트) · 긴 실행 3만 실패 0 · 테스트 1348 | | | | | | | | 5a 가 찾은 엔진 갭 — 실사이트 flex 는 레거시라 5a 의 `gap`·`flex-flow` 가 배치를 못 바꿈(사용자 "5a′ 넣기" 2026-11-29). 세로 wrap 은 5차 |
| 5c-5~7 `transform` 조합 · `filter`/`backdrop-filter` · `clip-path`/`mask*` | **5차로 넘김** | | | | | | | | 사용자 결정 "바로 r4-final"(2026-11-29) — 보조 목표는 5c-3 에서 이미 도달. `r4-final` 에 남은 파서 버림(속성 이름으로 묶은 어림): `filter`·`backdrop-filter` 88 · `clip-path`·`mask*` 72 · `transform` 41 |

끼워 넣는 부분이 생기면 행을 더하되 먼저 이 문서에 이름·이유를 적는다(공통 규칙). 미리보기 PNG 는 `compat-cache/previews/<단계>/<사이트>.png`(git-ignored).

### 2단계 양파 기록

| 라벨 | 사이트 | `js_first_error` 전 → 후 | 더한 API(이 사이트를 겨냥했나) | 스크립트 완주 전 → 후 | 겹(최대 3) | ④ 판정 근거(수동일 때만) | 멈춘 이유 |
|---|---|---|---|---|---|---|---|
| `r4-js-1` | naver | `getElementsByTagName` → `Na` not a function(광고 SDK) | 2a `getElementsByTagName`(예) | 9/11 → 10/11 | 1 | | 첫 에러 page-bug — 멈춤(본문은 모듈, D3) |
| `r4-js-1` | hani | `getElementsByTagName` → 없음 | 2a `getElementsByTagName`(예) | 13/14 → 14/14 | 1 | | 에러 없음 — 멈춤(`link:경제` 는 아직 누락 — Next 클라이언트 렌더, 보충 ② 뒤 다시 봄) |
| `r4-js-1` | kakaocorp | `getElementsByTagName` → `replace` of undefined(카카오 SDK) | 2a `getElementsByTagName`·`createEvent`(예) | 4/10 → 7/10 | 1 | 뒤쪽 줄 "matchMedia not present…"(페이지가 던진 글 — 자동 규칙은 page-bug, 실제는 2b `matchMedia`) | 첫 에러 page-bug — 멈춤(2b 의 덤으로 바뀔 수 있음) |
| `r4-js-1` | bbc | `getElementsByTagName` → "Load full version of piano SDK"(페이지가 던진 글) | 2a `getElementsByTagName`·`currentScript`(예) | 40/55 → 54/55 | 1 | | 첫 에러 page-bug — 멈춤. 뒤쪽 13줄 반복(`currentScript` 추정)도 사라짐 |
| `r4-js-1` | microsoft | `getElementsByTagName`(jQuery 1.9.1) → `getComputedStyle` is not defined(타이머) | 2a `getElementsByTagName` + 표 밖 `attributes`(예) | 2/4 → 4/4 | 1 | | 계속 — 다음은 표 밖 `getComputedStyle`(2b 에서 넣음) |
| `r4-js-1` | example | `insertAdjacentHTML` → `some` of undefined | 2a `insertAdjacentHTML`(예) | 0/1 → 0/1 | 1 | 자동 규칙 page-bug. 실제는 `navigator.languages` 부재 — 기존 `navigator` 객체의 빠진 멤버(표 밖 아님, 2b 에서 넣음 → `r4-js-2` 줄) | 첫 에러 page-bug — `Learn more` 링크는 이제 보임 |
| `r4-js-1` | google | `structuredClone` 그대로(뒤쪽 줄 `getElementsByTagName` 사라짐) | 2a `getElementsByTagName`(예 — 뒤쪽 줄) | 8/13 → 10/13 | 1 | | 계속(2b `structuredClone`) |
| `r4-js-1` | korea-kr | 쿠키 `length` of undefined 그대로(page-bug 모양) · 뒤쪽 jQuery 3.7.1 `createElement` 사라짐 · 새 뒤쪽 `getComputedStyle` | 2a `getElementsByTagName`·`document.implementation`(예) | 7/38 → 27/38 | 1 | | 계속(2b 쿠키 겨냥). `textbox:검색` 은 아직 누락 |
| `r4-js-1` | yna | `customElements` 그대로(뒤쪽 `getElementsByTagName` 사라짐) | 2a `getElementsByTagName`(예 — 뒤쪽 줄) | 15/26 → 16/26 | 1 | | 계속(2b·2c) |
| `r4-js-1` | daum | `href` of undefined 그대로 · 뒤쪽 `createTreeWalker` 사라짐 | 2a `createTreeWalker`(예 — 뒤쪽 줄) | 11/18 → 11/18 | 1 | | 계속(2b WebSocket·2c) |
| `r4-js-1` | docsrs | `join` not a function → `matchMedia` | — (겨냥 안 함 — 덤, 겹 안 씀) | 4/7 → 5/7 | 0 | | 2b `matchMedia` 가 겨냥 |

| `r4-js-2` | velog | `matchMedia` → `ReadableStream is not defined` | 2b `matchMedia`·`TextEncoder`(예) | 39/41 → 40/41 | 1 | 자동 page-bug(tsv 밖), 실제는 없는 API `ReadableStream`(표 밖) | 계속 여부는 부모 세션 — 다음은 표 밖. `button:로그인` 아직 누락 |
| `r4-js-2` | docsrs | `matchMedia` → `define` of undefined | 2b `matchMedia`(예) | 5/7 → 4/7 | 1 | 자동 page-bug, 실제는 `window.customElements.define`(2c) | 계속(2c) |
| `r4-js-2` | apple | `indexOf` of undefined 그대로 · 뒤쪽 `matchMedia` 사라짐 | 2b `matchMedia`(예 — 뒤쪽 줄) | 5/9 → 6/9 | 1 | | page-bug 그대로 — 멈춤 |
| `r4-js-2` | enwiki | `match` of undefined(쿠키) → 없음 | 2b `document.cookie`(예) | 3/4 → 4/4 | 1 | | 에러 없음 — 멈춤. 접힌 navbox −511(Chrome 과 같음)·토글 없음(동적 스크립트)·**새로 닿지 않음 2**. `link:main page` 아직 누락 |
| `r4-js-2` | kowiki | `match` of undefined(쿠키) → 없음 | 2b `document.cookie`(예) | 3/4 → 4/4 | 1 | | 에러 없음 — 멈춤. 요소 목록 그대로 |
| `r4-js-2` | korea-kr | `length` of undefined — 같은 모양이지만 **다른 줄**: `makePCookie.js` 30행 `document.cookie.length`(쿠키 추정 맞음, 고쳐짐) → 11행 `Nethru_SetCookie.arguments.length` · 뒤쪽 `crypto` 새로 | 2b `document.cookie`(예) | 27/38 → 28/38 | 2 | 자동 page-bug. 실제는 옛 비표준 `함수.arguments`(QuickJS 에 없음 — 엔진 갭, 표 밖) | 계속 여부는 부모 세션. `textbox:검색` 아직 누락 |
| `r4-js-2` | d2 | `URL` → 없음 | 2b `URL`(예) | 10/11 → 11/11 | 1 | | 에러 없음 — 멈춤. 요소 목록 그대로 |
| `r4-js-2` | google | `structuredClone` → `AbortController is not defined` | 2b `structuredClone`(예) | 10/13 → 10/13 | 2 | | 계속 여부는 부모 세션 — 다음은 표 밖(tsv 에 있음). `link:gmail` 아직 누락 |
| `r4-js-2` | yna | `customElements` 그대로 · 뒤쪽 `IntersectionObserver`·`screen` 사라짐 | 2b `IntersectionObserver`·`screen`(예 — 뒤쪽 줄) | 16/26 → 19/26 | 2 | | 계속(2c) |
| `r4-js-2` | daum | `href` of undefined 그대로 | 2b `WebSocket`(예 — 뒤쪽 줄) | 11/18 → 12/18 | 2 | | 계속(2c) |
| `r4-js-2` | microsoft | `getComputedStyle` → `JSON.parse` "Bad control character"(타이머) | 2b 표 밖 `getComputedStyle`(예) | 4/4 → 4/4 | 2 | 페이지 쪽 — `data-pb` 속성에 줄바꿈이 그대로(Chrome 도 같은 에러) | 첫 에러 page-bug(browser-too) — 멈춤. 검색 컨트롤 +2 |
| `r4-js-2` | example | `some` of undefined(`navigator.languages`) → 없음 | 2b `navigator.languages`(예 — 빠진 멤버) | 0/1 → 1/1 | 2 | | 에러 없음 — 멈춤 |
| `r4-js-3` | google | `AbortController is not defined` → `Error: zd`(타이머, 페이지가 던짐) | 2b 3겹 표 밖 `AbortController`(예) | 10/13 → 10/13 | 3 | 자동 page-bug. 뒤쪽 줄에 `window.performance.mark` not a function·`CSS is not defined`(둘 다 tsv 밖, 표 밖 — 넣지 않음) | **3겹 다 씀 — 멈춤**. `link:gmail` 아직 누락 |
| `r4-js-4` | yna | `customElements is not defined` → "Cannot instantiate firebase-messaging-compat.js…"(페이지가 던짐) | 2c `customElements` + 빠진 멤버 `document.location`(예) | 19/26 → 23/26 | 3 | 자동 page-bug(Firebase 가 앱 없이 불림) | **3겹 다 씀 — 멈춤**. 미스 22 → 39(보충 ②) |
| `r4-js-4` | daum | `href` of undefined(카카오 광고 SDK) → `Na` not a function(네이버 광고 SDK) | 2c `customElements`(예 — 뒤쪽 줄) | 13/18 → 15/18 | 3 | 자동 page-bug. 뒤쪽 `this.ws.removeEventListener` 는 **에러 위치기가 잘못 자른 이름**이었다 — 실제는 앱 최상위의 `canvas.getContext`(① 진단표). `Na` 도 실제는 `console.debug` | **3겹 다 씀 — 멈춤**. 요소 0 그대로, 기대 컨트롤 4개 누락 |
| `r4-js-4` | docsrs | `define` of undefined(`customElements`) → `this.attachShadow` not a function | 2c `customElements`(예) | 4/7 → 5/7 | 2 | tsv 상 missing-api(Shadow DOM — 범위 밖) | 첫 에러가 범위 밖 — 멈춤. 툴바 +6 |
| `r4-js-3` | korea-kr | `Nethru_SetCookie.arguments.length`(QuickJS 갭) 그대로 · 뒤쪽 `crypto` 사라짐 | 2b 3겹 표 밖 `crypto`(예 — 뒤쪽 줄) | 28/38 → 29/38 | 3 | | **3겹 다 씀 — 멈춤**(첫 에러는 범위 밖 엔진 갭). `textbox:검색` 아직 누락 |

표 밖 API 누계: **4 / 6** — ① `Element.attributes`(2a, jQuery 1.9.1) · ② `getComputedStyle`(2b, microsoft 첫 에러·korea-kr 뒤쪽 줄) · ③ `AbortController`/`AbortSignal`(2b 3겹, google) · ④ `crypto.getRandomValues`/`randomUUID`(2b 3겹, korea-kr) — [2단계 메모](#2단계-구현-메모-2026-11-29). 남은 2칸은 2c 몫. 넣지 않기로 한 것: `ReadableStream`(5차 후보)·`함수.arguments`(QuickJS 갭) — 범위 밖 목록.

---

## 부록 A — 후보 목록과 측정

3차 문서와 다른 문서가 남긴 4차 후보 전부, 그리고 이번 측정·리뷰에서 새로 나온 것. **수치는 라벨 `final`(= `r4-check`)·20곳**이다.
- "합산 ours" = 파서 버림 ours + 계산값 시점(IACVT·키워드 폴백) ours.
- "원문" = 동결 캐시의 CSS/HTML 원문을 글자 그대로 센 것(적용 여부와 무관 — 근사).
- 처분 = 이 문서의 단계 또는 D7(뺌).

### A.1 에이전트 정합성·견고성

| 후보 | 출처 | 측정 | 에이전트 의미 | 처분 |
|---|---|---|---|---|
| `visibility` 를 아무도 안 읽음 | 이번 측정 | 선언 303·16곳(github 132 · google 37 · apple 35 · yna 22) | 숨은 메뉴·대화상자가 관찰·그림·클릭·링크 이동에 나옴 | 1a(D5) |
| `pointer-events` 를 아무도 안 읽음 | 이번 측정 | 선언 335·14곳(github 151 · apple 49 · kakaocorp 43) | 덮개가 **JS 클릭 대상**을 가로챔(오늘 링크 이동은 기하 판정이라 덮개를 통과), `pointer-events:none` 링크가 이동함 | 1b(+ 1b-링크: 링크도 히트를 따름) |
| 가로 뷰포트 밖 클릭 | 이번 측정 + 리뷰(사실 1) | P2 로 잼. 가장 넓은 상자 > 뷰포트 8곳, bbc 카드 x 1,264–1,564 | **오늘은 성공한다** — 사람·스크린샷이 못 보는 것을 누름 | 1c(in-view centre, N3) + 3단계 |
| 히트 테스트의 z-order | 리뷰 | DFS 문서 순서 마지막 상자(`view.rs` 555행). 페인터는 이미 z-index 로 정렬 | 겹친 요소 중 엉뚱한 것이 히트 | 1b-z(페인터 순서로) |
| 클립에 다 가려 거절되는 관찰 요소 | 3차 3b | 276·10곳(enwiki 146 · hani 48 · bbc 45 · mdn 11 · korea-kr 7 · yna 5 · kakaocorp 4 · d2 4 · github 3 · apple 3) | 거절로 알림(정직). 상당수가 `visibility:hidden` 과 겹침 | P2 범주 `clipped` |
| 닫힌 드롭다운 링크 클릭이 조용히 무시 | 3차 4b | enwiki "145 languages" | 이유를 모름 | 1d |
| `<noscript>` | 3차 1a | docsrs −1, 원문 bbc 1 | no-JS 스타일이 덮임 | 1e(파서 플래그) |
| 닫힌 팝오버가 관찰됨 | 리뷰 | github `[popover]` | 닫힌 메뉴 내용이 보임 | 4(UA 규칙) |
| K5 crates.io `Accept` | 3차 부록 B | nav-fail 1 | 사이트 전체 404 | 0 + 문서 보충(N1-나) |
| kowiki 스킨 CSS 없음 | 3차 3a·3d·5r | **녹화 때 HTTP 429**(엔진 정상) | kowiki 측정이 틀림 | D1 보충 ① |
| d2 기대 컨트롤 철자 | 이번 측정 | `link:helloworld` ≠ "Hello world" | 측정 정의 문제 | D6 |
| probe 슬리버 줄 수 | 3차 5b | bbc +29 거짓 양성 | 측정만 | P3 |
| R7·이미지 타일 캐시 | 3차 부록 C·F3b | 코퍼스 영향 없음 | — | D7 |

### A.2 JS (리뷰 뒤 고침 — 순서는 콘솔 순서)

| 후보 | 출처 | 측정 | 에이전트 의미 | 처분 |
|---|---|---|---|---|
| `getElementsByTagName` | 이번 측정 | 첫 에러 5곳(naver·hani·kakaocorp·bbc·microsoft — jQuery 1.9.1) + 뒤쪽 줄에만 3곳(google·korea-kr·yna) = 8곳 | jQuery·광고 SDK 가 초기화에서 죽음 | 2a(라이브 컬렉션, `document`·`Element` 둘 다) |
| `Element.prototype.remove()`·요소 판 `getElementsBy*`·`getClientRects` | 2차 리뷰(코드 확인) | 콘솔엔 아직 안 보임(앞 에러에 가려짐) | 라이브러리가 흔히 씀 | 2a |
| `document.implementation` | 리뷰 | korea-kr jQuery 3.7.1 `createElement` of undefined(추정) | korea-kr 의 jQuery 전체(검색창 추정) | 2a |
| `document.cookie` | 3차 1r | enwiki·kowiki 첫 에러, korea-kr 첫 에러(추정) — 모두 page-bug 모양 | 위키 `client-nojs` | 2b(D8) |
| `matchMedia` | 이번 측정 | velog 첫, docsrs·apple 뒤쪽 줄 | velog 로그인 버튼(추정)·docsrs 설정 | 2b |
| `customElements` | 3차 K9 | yna 첫, daum 뒤쪽 줄 | daum 화면 전체 | 2c |
| `IntersectionObserver` | 리뷰(표에 없던 것) | yna 뒤쪽 줄(지연 로딩) | 이미지·목록이 안 채워짐 | 2b |
| `createTreeWalker` | 3차 K9 | daum 뒤쪽 줄 | daum | 2a |
| `WebSocket` | 3차 K9 | daum 뒤쪽 줄 — **심 없음**(`this.ws` 는 페이지 객체) | daum | 2b(새 스텁) |
| `URL` | 이번 측정 | d2 첫 | Next 앱 수화 실패 | 2b |
| `TextEncoder` | 이번 측정 | velog 뒤쪽 줄 | velog | 2b |
| `structuredClone` | 이번 측정 | google 첫 | google 일부(Gmail 누락과의 관계 미확인) | 2b |
| `insertAdjacentHTML` | 이번 측정 | example.com 첫 | 없음 | 2a |
| `createEvent` | 이번 측정 | kakaocorp 뒤쪽 줄 | kakaocorp | 2a |
| `dispatchEvent`(스텁)·캡처 단계 | 리뷰 | 콘솔에 안 보임 | 이벤트로 도는 앱이 조용히 멈춤 | 2a |
| `screen` | 이번 측정 | yna 뒤쪽 줄 | 광고 | 2b |
| `document.currentScript` | 이번 측정(추정) | bbc 13줄(같은 줄 반복) | bbc 청크 로더 | 2a |
| 상대 URL `fetch`/XHR | 3차 K7 | 코드 확인 | 데이터 로드 실패 | 2b |
| ES 모듈 | spa-roadmap Tier 2 | `type=module` 문서 5곳(naver·github·mdn·apple·bbc). 본문을 잃는 것으로 확인된 곳은 naver. `nomodule` 스크립트는 지금 **실행된다**(모듈을 넣을 땐 같이 꺼야 함) | naver 본문 | D3·D7 |

### A.3 레이아웃

| 후보 | 출처 | 측정 | 에이전트 의미 | 처분 |
|---|---|---|---|---|
| `display: contents` | 3차 5b | 원문 31·7호스트, mdn 본문 240px | 본문 폭·링크 위치 | 3a |
| 블록을 품은 인라인 폭 | 3차 5b | bbc 973px 링크 | 카드가 화면 밖 | 3b |
| 뷰포트보다 넓은 상자 | 3차 5단계 판정 | 8곳 | 화면 밖 요소 | 3c |
| 표 min-content 바닥 | 3차 2.1a | enwiki ~56 셀, −11 요소 | navbox 링크 빠짐 | 3d |
| kakaocorp 캐러셀 | 3차 3d | 문서 높이 2,102 → 4,244 | 첫 화면 같음 | 3e |
| `<body>` taffy 고유 | 3차 5s | 효과 1상자 | 없음 | D7 |
| `position: sticky` | 3차 2.3 | 원문 68·9호스트 | 클릭 좌표는 맞음 | 범위 밖 |
| `order` | 이번 측정 | 파싱만 329·10곳 | 시각 순서만 | 범위 밖 |
| `-webkit-line-clamp` | 3차 3단계 | 파싱만 372·7곳 | 잘려야 할 글이 보임 | 범위 밖 |
| `text-transform` | 이번 측정 | 파싱만 97·10곳 | 관찰 글자 대소문자 | 범위 밖 |

### A.4 셀렉터

| 후보 | 출처 | 규칙(`final`) | 처분 |
|---|---|---:|---|
| `:lang()` | 3차 4단계 | 1,228 — 인자 대부분 페이지 언어 아님 | 4 |
| `:has()` | 3차 4단계 | 125·10곳 | D7 |
| `:target` | 3차 4단계 | 88·5곳 | 4 |
| 결합자 중첩 상한 | 3차 4a | 13 | D7 |
| `:popover-open`(+ UA 규칙)·`:indeterminate`·`:read-only`·`:dir()`·`:invalid`·`:placeholder-shown`·`:host`·`:defined`… | 3차 4단계 + 리뷰 | 각 ≤9 | 4(`:defined` 는 N5) |

### A.5 CSS 값 (합산 ours 상위)

| 속성(문법) | 합산 ours | 곳 | 대표 | 처분 |
|---|---:|---:|---|---|
| `content`(`"x"/"alt"`·`attr()`) | 148 | 8 | apple 102 | 5c(파싱 + 이름) |
| `outline` 단축 | 112 | 10 | github 39 | 5c |
| `background`(그라디언트·여러 층) | 96 | 11 | yna 20 | 5c |
| 두 값 `gap` | 93 | 7 | yna 76 | 5a |
| CSS 중첩 `&` | 73 | 1 | velog | D7 |
| `filter` | 56 | 11 | naver 18 | 5c |
| 색 문법(`background-color` 34 · `color` 18 · IACVT 재파싱 ~53) | ~105 | 6+ | rustlang | 5b |
| 시스템 색(키워드 폴백 ~54 · `border-color` 26) | ~80 | 4 | github | 5b |
| `background-position`·`object-position`·`transform-origin` | 29·28·28 | 5·4·9 | kakaocorp·yna·daum | 5c |
| `transform`(+`-webkit-`) | 27+14 | 6 | kakaocorp | 5c |
| 두 값 `overflow` | 26 | 4 | github 22 | 5a(파서만) |
| `grid-area`·`grid-row`·`grid-column` 슬래시 | 25+9+5 | 3 | github | 5a |
| `grid-column: span 0` | 14 | 1 | apple | 5a(분류 먼저) |
| `mask*`(+`-webkit-`) | ~48 | 3 | daum | 5c |
| `aspect-ratio` | 19 | 8 | github 6 | 5a |
| `clip-path: polygon()` | 18 | 2 | github 17 | 5c |
| `backdrop-filter`(+`-webkit-`) | 15+6 | 6 | apple | 5c |
| `flex-flow` | 15 | 6 | velog 5 | 5a |
| `font` 단축 | 12 | 6 | docsrs·google | 5c |

계산값 시점 browser-too(`display: -ms-flexbox` 234 등, 3차 5r)는 목표 밖이라 표에 없다.

---

## 부록 B — JS 에러 사이트별

`final` 의 `console.txt` 에서 `Uncaught` 줄을 **콘솔 순서대로** 본 것이다(리뷰 반영 — 초안은 정렬 뒤 세어 순서가 틀렸다). 스크립트 파일 이름·위치는 생략했다. "없는 API" 는 `crates/mb-runtime/src/js` 에 정의가 없음을 코드로 확인한 것이다. 0단계 P4 가 이 표의 규칙 판정 부분을 자동으로 만들고, `… of undefined` 모양의 원인 추정(쿠키 등)은 이 수동 표가 정본이다(N2 ④).

| 사이트 | 줄(중복 제거) | 첫 에러 → 판정 | 뒤쪽 줄의 없는 API | 그 밖 |
|---|---:|---|---|---|
| naver | 2 (2) | `getElementsByTagName` → missing-api | — | 광고 SDK `Na`. 본문은 모듈(D3) |
| daum | 7 (7) | `href` of undefined → page-bug | `WebSocket` 객체 메서드(심 없음), `createTreeWalker`, `customElements` | `document.documentElement` 를 함수로 부름(원인 미확인) |
| yna | 12 (12) | `customElements` → missing-api | `IntersectionObserver`, `getElementsByTagName`(2), `screen` | `pathname`·`search`·`width` of undefined, `firebase.messaging` |
| hani | 1 (1) | `getElementsByTagName` → missing-api | — | Next.js "client-side exception"(콘솔 error 수준) |
| kakaocorp | 6 (6) | `getElementsByTagName` → missing-api | `createEvent` | 카카오 SDK `replace`/`width` of undefined |
| korea-kr | 31 (30) | 쿠키 문자열 `length` of undefined → page-bug(**`document.cookie` 추정**) | jQuery 3.7.1 `createElement` of undefined(**`document.implementation` 추정**), `getElementsByTagName`(인라인 스크립트 2곳과 wcslog) | `jQuery is not defined`(사슬), `firebase.messaging` |
| kowiki | 1 (1) | `match` of undefined → page-bug(**`document.cookie`**, 3차 1r) | — | |
| velog | 2 (2) | `matchMedia` → missing-api | `TextEncoder` | |
| d2 | 1 (1) | `URL` → missing-api | — | |
| google | 5 (5) | `structuredClone` → missing-api | `getElementsByTagName` | 내부 함수 not a function, `ved` of undefined |
| enwiki | 1 (1) | `match` of undefined → page-bug(**`document.cookie`**) | — | |
| docsrs | 3 (3) | `join` not a function → page-bug | `matchMedia` | `setAttribute` of undefined |
| bbc | 15 (3) | `getElementsByTagName` → missing-api | `document.currentScript`(13줄 반복, 추정) | |
| apple | 4 (4) | `indexOf` of undefined → page-bug | `matchMedia` | 같은 `indexOf` ×3 |
| microsoft | 4 (4) | `getElementsByTagName`(jQuery 1.9.1) → missing-api | — | `jQuery`/`$` is not defined(사슬), 컴포넌트 팩토리 |
| example | 1 (1) | `insertAdjacentHTML` → missing-api | — | |
| github·mdn·rustlang·hn | 0 | — | — | |

합계: `Uncaught` 96줄(중복 제거 83)·16곳. 첫 에러가 없는 API 인 사이트 **10**. 어떤 줄이든 없는 API 가 있는 사이트 **14**(위 10 + daum·korea-kr·docsrs·apple). page-bug 모양 첫 에러 중 쿠키로 추정되는 곳 3(enwiki·kowiki·korea-kr).

---

## 부록 C — 기대 컨트롤 누락 진단

`final` 의 `controls_missing` 을 동결 캐시의 문서 원문·관찰과 대조했다. 0단계 P5 가 앞으로 이 이유를 자동으로 적는다.

| 사이트 | 누락 | 원문에 있나 | 판정 |
|---|---|---|---|
| naver | `button:검색`·`link:메일`·`link:카페`·`link:뉴스` | 본문이 모듈 스크립트로 그려짐(2차 조사) | ES 모듈(D3) — 4차에선 안 고쳐짐 |
| daum | 4개 전부 | 정적 마크업 317바이트(3차 K9) | JS(2a·2b·2c) — 첫 에러는 page-bug 모양, 양파 깊이 불확실 |
| hani | `link:경제` | 서버 HTML 에 없음(메타 설명에만) | 클라이언트 렌더 + Next 예외 → 2a(`getElementsByTagName`) |
| korea-kr | `textbox:검색` | 입력칸 id 는 스크립트에만, 마크업엔 열기 버튼(sr-only "검색")만 | jQuery 3.7.1 이 만드는 검색창으로 추정 → 2a(`document.implementation` — 추정) + 2b(쿠키). `getElementsByTagName` 에러는 인라인 스크립트·wcslog 쪽이라 jQuery 와 무관 |
| velog | `button:로그인` | 서버 HTML 에 없음 | 클라이언트 렌더 → 2b(`matchMedia`·`TextEncoder`) |
| d2 | `link:helloworld` → **`link:hello world`**(T, 0단계 ⑥) | 있음 — 관찰에도 "Hello world" | **철자**(D6) — `r4-base` 부터 고친 철자로 잰다 |
| google | `link:gmail` | 있음(`header` 안 링크). 인라인 시트에 감싼 상자 클래스의 `display:none` | 원인 미확인 — 다른 시트(외부·스크립트 주입)가 펼치는 것으로 추정. P5 로 다시 보고 1~2단계 뒤 재판정 |
| (crates.io) | `textbox:search`·`link:browse all crates` | 404 빈 본문 | K5 + 문서 보충(N1-나) — ① 분모 밖 |

---

## 부록 D — 측정 재현과 명령

- 이 문서의 수치는 라벨 `final`(3차 5r, `cef51c5`)의 `corpus-report.tsv`·사이트별 `css.txt`·`console.txt`·`elements.txt` 다.
- 같은 커밋으로 다시 돌린 `r4-check`(2026-11-28, 오프라인·release)는 `load_ms`·`style_ms`·`raster_*`·`budget_lines` 를 뺀 **모든 열이 같고**, `compat-corpus.sh diff final r4-check` 는 비어 있다.
- 부록 A 의 "원문" 수치와 부록 B 의 중복 제거 수(메시지 + 위치 동일)는 캐시·콘솔을 정규식으로 센 일회성 계산이다. 저장소에 스크립트는 없다 — 0단계 P4·P6 이 대신한다.
- 명령:

```sh
# 재생(항상 오프라인, release 빌드를 스크립트가 함)
MB_NET_CACHE=$PWD/compat-cache/net scripts/compat-corpus.sh run <라벨>
# 두 실행의 요소 차이(0단계 뒤 unreachable.txt 비교도)
scripts/compat-corpus.sh diff <라벨A> <라벨B>
# JS 에러 판정(0단계 P4 — 저장된 console.txt 후처리)
scripts/compat-corpus.sh classify <라벨>
# 보충(0단계 S — 미스 목록 파일)
MB_NET_CACHE=$PWD/compat-cache/net scripts/compat-corpus.sh record --refetch <미스목록파일>
```

- **라벨**(동결 — 각 단계의 "전"은 앞 단계의 "후", 그 단계에 P 가 있으면 P 라벨):

  | 라벨 | 단계 | 엔진 · 캐시 | 쓰임 |
  |---|---|---|---|
  | `r4-p0` | 0 P | `cef51c5` + probe 변경 · 동결 캐시 | 새 열의 첫 측정, 옛 열 = `final` 확인 |
  | `r4-k5` | 0 K5 | + K5 · 동결 캐시 | `r4-p0` 와 **빈 diff** 확인 |
  | `r4-base` | 0 끝 | + 보충 ① | 1단계 "전", ②의 기준·목표 창 |
  | `r4-vis` | 1 | 1단계 엔진 | 1단계 "후" |
  | `r4-js-1`, `r4-js-2`… | 2 | 겹마다 | 양파 기록 |
  | `r4-js-sup` | 2 끝 | 2단계 엔진 · 보충 ② 뒤 캐시 | 2단계 "후" |
  | `r4-base-sup` | 2 끝 | `r4-base` 엔진 · 보충 ② 뒤 캐시 | ③·④·보조 지표의 기준 |
  | `r4-layout-p` | 3 P | 2단계 엔진 + 3단계 probe 변경(3c 진단 표) | 3단계 "전" |
  | `r4-layout-3a`, `r4-layout-3b`… | 3 | 부분마다(3a·3b·3c-1·3c-2·S7·S6) | 부분별 "후"(다음 부분의 "전") |
  | `r4-layout` | 3 | 3단계 엔진 | 3단계 "후" |
  | `r4-sel-p` | 4 P | + 4단계 probe 변경(N5 측정) | 4단계 "전", N5 결정 근거 |
  | `r4-sel-4a`, `r4-sel-4b`… | 4 | 부분마다(4a·4b·4c·4d) | 부분별 "후"(다음 부분의 "전") |
  | `r4-sel` | 4 | 4단계 엔진 | 4단계 "후" |
  | `r4-css-p` | 5 P | 4단계 엔진(`50ae469`) — **probe 변경 없음**(5단계 P 결정: `css.txt` 의 속성별 버림·키워드 폴백·IACVT 표가 5a–5c 항목 판정에 충분) | 5단계 "전" |
  | `r4-css-5a-p` | 5a 앞 | 4단계 엔진 + 5a 분류표 변경(`spec-invalid`) | 5a "전" |
  | `r4-css-5a`, `r4-css-5b`, `r4-css-5c1`… | 5 | 부분마다(5a·5b·5c 항목마다) | 부분별 "후"(다음 부분의 "전") |
  | `r4-final` | 5c 끝 | 4차 끝 | ②·보조 지표의 판정 |

  5단계 라벨은 측정 전에 `r4-val-*` 에서 `r4-css-*` 로 이름만 바꿨다(부모 세션 지시, 2026-11-29 — 값 정의는 같다).

  P 가 없는 단계(1·2)는 probe 를 바꾸지 않는다. 바꿔야 하면 그 단계 앞에 `-p` 라벨을 더하고 이 표를 먼저 고친다.

---

## 부록 E — 골든·eval 단계별 기대표

`compat4.html` 은 오늘의 **틀린** 관찰을 골든으로 남기고 단계마다 바뀐다. 골든은 스크립트를 돌린 관찰 둘(불러온 직후 · "Menu" 클릭 뒤)이다(0단계 ⑤ 메모). `compat4-menu` 는 "JS 로 여는 메뉴를 펼쳐 항목으로 이동" 시나리오다. 메뉴는 `visibility:hidden` 으로 닫혀 있고, `getElementsByTagName`·`matchMedia` 로 여닫는다.

| 단계 | `compat4` 골든 | `compat4-menu` eval(LLM, 3회 — **사용자가 자기 터미널에서** `scripts/eval-run.sh`) | 대응 테스트 `compat4_menu_opens_through_its_script_and_leads_to_docs`(LLM 없음) |
|---|---|---|---|
| 0(오늘) | 기록 | **통과할 수 있음**(숨은 메뉴가 보이고 눌려서 — 틀린 이유로) 3/3 기대 | 메뉴 항목이 관찰에 있음을 단언(틀린 상태 기록) |
| 1 | 메뉴 항목 사라짐 | **실패가 정상** 0/3(스크립트가 죽어 메뉴가 안 열림) | 항목 없음 + 메뉴 버튼 클릭 뒤에도 없음 |
| 2 | 메뉴 버튼으로 열림 | **통과** 3/3 | 버튼 → 항목 나타남 → 이동 — **2b 에서 전환함**(골든·대응 테스트 `4fafa26`, 2단계 완료 때 그대로). eval 3/3 은 사용자 터미널 몫(아직 안 돌림) |
| 3~5 | 배치·이름 변화만 — **3단계: 바뀌지 않음**(골든 `compat4` 그대로 통과 — 픽스처에 3단계가 고친 모양이 없음) | 통과 유지 3/3(3단계는 대응 테스트가 그대로 통과, eval 은 사용자 터미널 몫) | 유지 — 3단계 동안 그대로 통과 |
| 4(셀렉터) | **7번 "Popover tip" 사라짐**(4a — 두 관찰 모두 요소 하나 줄고 `page_height` 432 → 390). 4a′·4b·4c·4d 는 골든을 바꾸지 않음 | 통과 유지 3/3 기대(메뉴는 `visibility`·스크립트로 여닫음 — 4단계와 무관, eval 은 사용자 터미널 몫) | 유지 — 4단계 동안 그대로 통과 |
| 5(CSS 값) | **5c-1: 8번 아이콘 버튼 이름 "" → "Close"**(두 관찰 모두). 5a·5a′·5b 는 골든을 바꾸지 않음 | 통과 유지 3/3 기대(eval 은 사용자 터미널 몫) | 유지 |

골든·eval 시나리오·대응 테스트는 0단계 항목 G 에서 만든다. 기존 eval 은 1단계 완료 기준대로 사용자가 다시 돌린다 — 기준은 concept.md 847행의 시나리오 6개 × 14회 결과(14/14)다. `eval/scenarios` 의 8개 중 `compat3-menu`·`preact-todo` 는 그 기준 밖이다.
