# 함정 — DOM·파서

> HTML 파서·DOM 트리·NodeId. `AGENTS.md` 의 함정 절에서 **글자 그대로** 옮겼다(2026-12-06, 5.5차 2단계 — [compat-round5.5.md D4](../compat-round5.5.md#d4-agentsmd-줄이기)). 이 영역을 만지기 전에 읽는다. 새 함정은 여기에 소절로 쓰고 `AGENTS.md` 색인에 한 줄을 더한다.

### 테스트 HTML 과 루트
- `html::parse` 는 `<html>`/`<body>` 가 없으면 fragment 로 파싱해서 **최상위 형제가 각각 루트**가 되고, 화면에 그리는 건 `roots().last()` 뿐이다. `<input>…<script>` 처럼 최상위에 여러 개를 두면 마지막(`<script>`)만 레이아웃 루트가 되어 클릭·getElementById 가 다 빗나간다 → 테스트 HTML 은 `<div>` 하나로 감싸거나 완전한 문서로 쓸 것.
- 원문이 doctype 으로 시작하면(BOM·공백·주석·`<?xml …?>` 뒤라도) `<html>` 을 안 써도 완전한 문서다(WPT reftest 러너, 2026-12-19 — [wpt-reftest.md](../wpt-reftest.md)). 픽스처에 doctype 을 붙이면 루트가 `<html>` 하나로 바뀐다.
- 완전한 문서(원문에 `<html` 또는 doctype)의 루트는 **`<html>` 하나**다 — `<head>`·`<body>` 는 그 자식(호환성 3차 1r 에서 고침; 전엔 `<html>` 을 버려 `:root` 가 `<head>` 에만 맞았다). `<body>`/`<head>` 는 인덱스가 아니라 `Document::body()`/`head()`/`document_element()` 로 찾을 것. `<html` 없이 `<head>`/`<body>` 만 쓴 원문은 옛 동작(쓴 래퍼가 루트, 문서 요소 없음) — 픽스처에서 `:root`·`html{}`·rem 을 시험하려면 `<html>` 을 쓸 것. 커스텀 속성(`--*`)은 `StyledNode` 의 맵에 없다(`style/variables.rs::CustomScope` 사슬로만 상속).

### 레이아웃 경로 ≠ DOM 경로
- 레이아웃 트리는 `display:none` 자식(`<head>`, `<script>`, `<style>`)과 공백 텍스트를 뺀다. 그래서 레이아웃 자식 인덱스로 만든 경로를 DOM 에서 풀면 엉뚱한 노드가 나온다 (G1 에서 hover/포커스가 이 버그였음). 노드를 가리킬 땐 **NodeId** 를 쓴다(6차 4a 부터 hover·focus 도 `BrowserState::hovered_node`/`focused_node` — NodeId; `dom_path_for_node` 는 없어졌다, 테스트는 `node_at_dom_path`).

### NodeId 는 문서마다 재사용
- 이동·뒤로·새로고침마다 새 `Document` 가 생기고 NodeId 가 0 부터 다시 매겨진다. NodeId 를 문서 밖으로 들고 다니면(에이전트 요소 ID 등) 반드시 `BrowserState::document_generation()` 과 짝지을 것.

### 평탄 트리 — 새 걷기는 `flat_children`/`flat_parent` (호환성 6차 4a·4b)
- 아레나는 DOM 을 쓴 그대로 둔다: host 의 light 자식은 여전히 `children`, shadow root 는 부모 없는 조각(`Document::shadow_root(host)`). **그려지고 관찰되고 눌리는 것은 평탄 트리**다 — host 의 평탄 자식 = shadow root 의 자식, `<slot>` 의 평탄 자식 = 배정된 노드(없으면 자기 자식 = 대체 내용), 어느 슬롯도 안 받은 light 자식은 평탄 트리에 없다. 스타일 걷기·관찰 색인·활성화·링크 판정·히트 사슬·`inert`/`aria-hidden`/`lang`·포커스 순서가 모두 `Document::flat_children`/`flat_parent` 를 쓴다. **화면·입력·관찰에 닿는 새 걷기는 `node.children`/`node.parent` 가 아니라 이 둘을 쓸 것** — 안 그러면 shadow 안이 안 보이거나 안 붙은 light 자식이 보인다.
- "붙어 있음"은 shadow-including(`Document::is_connected` — shadow root → host 를 건넘), 깊이 상한(`MAX_DOM_DEPTH`)도 root → host 를 건너 센다. `<template>` 의 내용도 그 템플릿의 한 단계 아래다(2027-01-01 전수 점검 A2: 따로 세던 때에는 스크립트가 템플릿을 끝없이 겹쳤고, 복제·해제·직렬화가 그 안으로 내려가다 스택이 넘쳐 프로그램이 꺼졌다). 안으로 내려가는 걷기를 새로 만들면 `host_including_parent` 로 셀 수 있는 곳만 내려갈 것. 평탄 걷기는 `MAX_FLAT_DEPTH`(= `MAX_DOM_DEPTH + 32`)에서 멈춘다(슬롯을 거치면 DOM 깊이보다 깊어질 수 있다).
- 슬롯 배정은 `revision` 마다 한 번(모든 host 를 한꺼번에) 메모 — 속성을 `element_data_mut` 로 바꾸면 `touch()` 를 불러야 배정이 다시 계산된다.
- `id`·`label for` 는 **트리 범위별**(mb-agent `DomIndex::by_id_attr`·`label_for`) — shadow 안 `id="input"` 과 문서의 `id="input"` 은 다른 것.
- 이벤트 경로는 `Document::event_path`(슬롯 → shadow root → host, `composed` 가 아니면 대상 자신의 root 에서 멈춤, 항목마다 다시 겨눈 대상). JS 디스패처의 모든 진입점(`__mb_dispatch_chain`·`__mb_fire_internal`·`dispatchEvent`)이 이것을 쓴다 — 새 진입점도 `pathOf` 를 거칠 것.
- 닫힌 root 는 열린 root 처럼 다룬다(`mode` 만 "closed", `host.shadowRoot` 도 돌려줌 — D5 가, 근사).
