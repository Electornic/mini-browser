# 함정 — CSS·캐스케이드

> CSS 파서·값·캐스케이드·셀렉터·`@media`/`@layer`/`@supports`. `AGENTS.md` 의 함정 절에서 **글자 그대로** 옮겼다(2026-12-06, 5.5차 2단계 — [compat-round5.5.md D4](../compat-round5.5.md#d4-agentsmd-줄이기)). 이 영역을 만지기 전에 읽는다. 새 함정은 여기에 소절로 쓰고 `AGENTS.md` 색인에 한 줄을 더한다.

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
- 스타일 규칙 **안의** `@media`(CSS Nesting — velog 의 폭)는 그 규칙의 셀렉터로 된 규칙이 된다(`sheet.rs` `style_rules`, 2026-12-26): 블록 뒤에 온 선언은 따로 된 규칙이라 적힌 차례가 캐스케이드 차례다. 안의 셀렉터(`&:hover {…}`)와 다른 at 규칙은 아직 버린다. 버리는 것은 그 블록까지다(`parse_qualified` 가 `false` 면 cssparser 는 다음 `;` 까지 버려서, 뒤의 `@media` 나 선언이 함께 사라진다).
- `<link media>`·`<style media>` 는 `css::media::scope_sheet` 로 `@media` 블록이 되어 들어간다 — 시트를 만드는 새 경로를 만들면 같은 함수를 지날 것. 5차 3c2 부터 시트는 `<style>`·링크마다 **하나씩, 문서 순서**다(아래 "시트 목록").
- 높이는 뷰 캐시 키에 직접 안 들어간다: 키는 `media_results`(블록 결과 비트셋)·`vh_height`(스타일 패스가 `vh`/`vmin`/`vmax` 를 풀었을 때만 페이지 높이, 아니면 0 — `style_tree_reading_viewport` → `DocumentView::style_reads_viewport_height`, 5a). 스타일이 높이를 새 경로로 읽게 되면 `Viewport::read_height` 를 세울 것.

### 노드의 속성 값 (`PropertyMap`)
- **`StyledNode` 는 제 것(`own: Arc<NodeStyle>`)과 자식으로 나뉜다**(2027-01-02 전수 점검 6번 2단계). 제 것은 나무의 사본들, 지난 패스, 상자가 나눠 갖는다 — 나무를 베껴도 값은 안 베낀다. 읽기는 `Deref` 로 그대로(`node.value(…)`), **쓰기는 `own_mut()`** 이고 나눠 갖던 것이면 그때 베낀다. 그러니 바꿀 것이 없을 때는 부르지 말 것(`box_tree::unset` 처럼 있는지 먼저 본다): 모든 노드에서 부르면 프레임마다 나무를 통째로 베낀다. 부분 레이아웃은 `Arc::ptr_eq` 로 안 바뀐 노드를 값 비교 없이 지나간다(`partial::sites`).
- `StyledNode::specified_values` 는 `BTreeMap` 을 감싼 `PropertyMap` 이다(2026-12-26): 있던 이름을 비트로 적어 두어 없는 속성은 맵을 안 뒤지고, 복사본끼리 맵을 나눠 갖다가 쓸 때 갈라진다. 레이아웃 시간의 절반이 이 둘이었다. 이름을 넣는 길은 이 타입의 메서드뿐이어야 한다(`Deref` 는 읽기만).

### `calc()` 와 뷰포트 단위 (호환성 3차 5a)
- 수학 함수는 `css/calc.rs` 가 `Value::Calc(Box<Calc>)` 로 파싱한다 — 선형 부분은 `CalcSum`(단위마다 계수, `*`·`/` 는 파싱 때 접힘), `min`/`max` 만 노드(`clamp` = `max(a, min(b, c))`). 단위 하나면 `Length`, 단위 없으면 `Number`. 무효(길이×길이·0 나누기·숫자+길이·비유한·`+`/`-` 공백 없음·중첩 32 초과)는 선언 버림. `Calc` 는 값 종류가 `Length` 인 속성에서만 받는다 — 새 단축 파서는 `parse_length_or_number`/`peek_starts_length` 를 쓰면 calc 가 따라온다. 길이를 px 로만 읽는 파서(그림자 `parse_length_token`)는 뷰포트 단위·calc 를 받지 말 것.
- 뷰포트 단위(`Unit::Vw/Vh/Vmin/Vmax`, `d/s/l`·`vi/vb` 철자는 `calc::length_unit` 한 곳)와 calc 의 em/rem/vw/vh 는 **스타일 패스**가 px 로 접는다(`Cascade::viewport`). 스타일 뒤 `Calc` 는 `%` 가 있을 때만 남는다(`px + %`) — `font-size`·`line-height` 는 완전히 px(`%`·em = 부모 / 자기 글꼴). 레이아웃은 `length_like(노드, 이름)`(`Px`/`Percent`/`Calc`, `resolve(기준)`·`has_percent`)로 읽는다 — **"폭이 있나" 를 `matches!(…, Value::Length(..))` 로 판정하지 말 것**(calc 를 auto 로 읽는다).
- **루트 제 `font-size` 의 `rem` 은 처음 값(16px)이다.** 나머지 모든 `rem` 은 그것이 계산된 값이다. `PassSetup::run` 은 루트의 `font-size` 와 `--*` 만 남겨 `computed_values` 로 구한다 — 따로 셈하면 `var()` 를 못 풀고 `1.25rem` 이 두 번 곱해진다(2027-01-02 전수 점검 D5). 이 셈은 **노드 하나만 다시 맞추는 패스도 매번** 지나므로 `--*` 는 글자 크기에 `var()` 가 있을 때만 푼다(그때는 모두 — 필요한 것만 골라 풀면 순환이 있을 때 루트의 진짜 스타일과 값이 갈린다). 늘 풀던 것이 `:root` 에 변수가 많은 사이트에서 프레임마다 0.5~1 ms 였다.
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
- `:nth-child` 들의 몇 번째인지는 `Cascade::selector_caches` 가 **스타일 패스 하나 동안** 든다(D4). 노드마다 새로 만들면 긴 표가 행 수의 세제곱이 된다(4,000행 7.9초 → 27 ms). 앞뒤 형제로 가는 걸음은 `Document::{previous,next}_{sibling,element_sibling}` 로 한다: 부모의 목록에서 자기를 찾는 `position` 을 걸음마다 부르면 제곱이다.

### 상태 의사 클래스 = 속성 + 포커스 원인 (호환성 3차 4b)
- `:checked`·`:disabled`/`:enabled` 는 **속성**을 읽는다(`checked`·`selected`·`disabled`, `fieldset[disabled]` 자손, option 은 `Document::chosen_options`). 그래서 토글은 `Document::touch()` 로 리비전을 올려야 다음 프레임이 재스타일한다 — 새 상태 변경 경로(JS `.checked =` 같은 IDL 반사를 넣을 때)도 속성을 바꾸고 `touch()`. `:focus-visible` 은 `BrowserState::focus_from_keyboard`(포커스 이동 원인 `FocusCause`, Tab = 키보드)가 정하고 **뷰 캐시 키**에 들어 있다 — 포커스를 옮기는 새 경로는 `set_focus_path(경로, 원인)` 를 지나게. 텍스트 입력류는 원인과 무관하게 참(Chrome). `:focus-within` 은 포커스가 없으면 첫 비교에서 거짓.

- UA 숨김(`style/defaults.rs` `is_hidden_by_ua` — 캐스케이드 맨 아래라 작성자 CSS 가 이김)은 `[hidden]`·`<template>`에 4a 부터 닫힌 대화상자 `dialog:not([open])`·닫힌 팝오버 `[popover]:not(:popover-open):not(dialog[open])` 가 더해졌다. 팝오버의 열림은 **속성이 아니라** `Document::popover_open` 이다(4a′ — `:popover-open`·UA 규칙이 둘 다 이것만 읽고, `set_popover_open` 이 `touch()`). 대화상자는 `open` 속성이 상태다. 여는 길은 `js/popover.rs`(`showModal`·`showPopover` 류)와 클릭 경로의 `popovertarget`(5차 1a 부터 활성화 한 곳 — `js/activation.rs` `popover_target` → `__mb_popover_invoke`; 5.5차 3단계에서 고침 — 옛 글은 `state::find_popover_invoker` → `JsRuntime::invoke_popover`) 둘뿐이다. 새 여는 길도 이 둘을 지나게. `input[type=hidden]` 만은 작성자 CSS 가 못 이긴다(HTML UA 시트의 `!important` — `is_hidden_input`, 캐스케이드 뒤 계산값에 씀): korea-kr 의 `input { display: inline-block }` 이 숨은 입력 열댓 개를 200px 상자로 놓아 헤더 메뉴를 눌렀다. `<dialog>` 래퍼만 태그별 프로토타입(`HTMLDialogElement.prototype`, `element.rs` `protoFor`)이다.
- `:target` 은 `Document::target` 하나를 읽는다(4b). 정하는 곳은 `BrowserState::indicate_fragment` 하나이고, 불러오기(`run_scripts` 끝)·같은 문서 링크(`navigate_to_fragment`)·프래그먼트가 바뀐 뒤/앞 이동에서만 부른다. **`pushState`/`replaceState` 에서 부르지 말 것**(HTML). 새 해시 이동 경로(예: 앞으로 `location.hash =` 세터)를 만들면 여기를 부르게. 불러온 URL 의 프래그먼트는 `navigation::keep_fragment` 가 응답 URL 에 다시 붙인다(요청으로 나가지 않으니). `:target` 이 옮긴 것은 `touch()` 가 아니라 변경 기록에 따로 남는다(`Document::target_moved_from`): 기록에서 뷰나 스타일을 이어 쓰는 쪽은 `attribute_changes()` 만 보지 말고 이것도 물을 것. 어디까지 닿는지는 클래스처럼 `ClassReach::of_mark` 가 말한다.
- 초점과 눌림이 옮긴 것도 부분 스타일로 받는다(`restyle.rs` `plan`). 둘 다 `ClassReach::of_mark` 로 본다: `:focus`·`:focus-visible` 은 떠난 요소와 온 요소, `:active`·`:focus-within` 은 옛 사슬과 새 사슬(그 요소와 조상) 가운데 한쪽에만 있는 것. 초점의 두 끝은 시트에 규칙이 없어도 늘 다시 맞춘다(초점 테두리는 캐스케이드가 직접 넣는다). 요소에 붙었다 떠나는 상태를 하나 더하면(`InteractionState`) `Mark` 에도 넣을 것. 빠뜨리면 옛 모습이 화면에 남는다.
- `:is()`/`:where()`/`:not()` 인자에 결합자가 있으면(`.r:focus:not(.err .r:active) + i`), 인자의 맨 오른쪽(`.r:active`)은 그 `:not()` 이 붙은 요소에서 읽으므로 바깥 compound 와 같은 자리로 적고, 그 왼쪽(`.err`)만 "어디서든"이다(`ClassReach::argument`). 인자를 통째로 "어디서든"으로 적으면 규칙 하나 때문에 모든 누름이 전체 스타일로 간다(위키, 2026-12-27 — 고친 뒤 맥북에서 enwiki 누름 55 → 20ms, 뗌 72 → 40ms).
- `<a>` 의 `href` 는 전에도 지금도 있으면 다른 주소로 바뀌어도 부분 스타일로 받는다(`:link` 은 있고 없고만 읽는다). 주소의 **값**을 읽는 상태 의사 클래스(진짜 `:visited`, `:local-link`)를 넣으면 `plan` 의 `link_stays` 도 고칠 것.
- 4c 의 의사 클래스는 모두 속성을 읽는다(`value`·`placeholder`·`readonly`·`required`·`dir`·`lang`·`contenteditable`) — 새 상태 경로도 속성을 바꾸고 `touch()`. `:lang()` 의 요소 언어는 `Document::language_of` 가 **리비전마다 메모**한다(`touch()` 없이 `element_data_mut` 로 `lang` 을 바꾸면 메모가 낡는다). 기본 언어(`Document::default_language`)는 설치 때 `BrowserState::apply_default_language` 가 메타 → HTTP `Content-Language`(`HistoryEntry` 가 들고 다님)로 정한다.

### 몇 줄로 창을 세우는 CSS (전수 점검 C1~C3·D1~D3, 2027-01-01)
- 페이지는 짧은 글로 큰 일을 시킬 수 있다. **적힌 수나 중첩이 일의 양을 곱하는 자리에는 상한이나 메모가 있어야 한다.** 지금 있는 것: `var()` 사슬은 고리마다 한 번(`variables::OwnProperties`, 너무 깊은 것은 걷기를 시작한 속성만 폴백을 쓴다), 접히지 않는 `calc()` 덧셈 256개(`calc::MAX_SUMS`, 넘으면 선언이 무효), `repeat()` 이 베끼는 줄 이름 1MB(`grid::MAX_REPEATED_NAMES`, 넘는 이름만 버림), 여러 행에 걸친 격자 아이템이 만드는 행 10,000개(`layout/grid.rs` `MAX_SPANNED_ROWS`, taffy 와 같은 수), 표의 칸 재기는 배치 한 번에 칸마다 한 번(`SizeKind::CellMaxContent`).
- **줄을 나누는 반복은 돌 때마다 글이 줄어야 한다.** 공백뿐인 조각은 줄 끝을 넘어 매달리는 것이지 쪼갤 낱말이 아니다(`line_flow.rs` `wrap_beside_floats`).

### 셀렉터 결합자 중첩 상한 (호환성 3차 4a)
- `:is()`/`:where()`/`:not()` 인자 안의 결합자가 바깥 결합자 안에 겹치면 매칭이 조상(형제) 걷기를 곱한다 — DOM 깊이^단계(200 깊이 사슬에서 4단계 20초). `css::MAX_COMBINATOR_NESTING` 2(`:is(.a .b) .c` 까지)를 넘는 셀렉터는 무효 = 규칙 통째로 버림(`parse_selector` 도 에러). 2 는 **사용자 결정**(코퍼스 실사이트 17규칙 포기) — 올리려면 먼저 `:is` 매칭 메모(후속). 상한은 파싱 **뒤** 검사라 관대한 목록 안이어도 인자 하나만 빼지 못한다(병적 입력만 해당). 블록 중첩은 cssparser 가 75 로 막는다. 규칙 색인은 의사 요소가 있는 셀렉터를 아예 버킷에 넣지 않는다(절대 안 맞음 — 평평한 색인과 결과 동일). `@supports selector()` 는 관대하지 않다(`Selector::has_forgiven_argument`). CSS 이미지 미리 받기(`resource::stylesheet_image_urls`)는 의사 요소로만 끝나는 규칙을 건너뛴다(`Selector::can_match_elements` — 그려지지 않으니).

### 논리 속성과 인라인 SVG (호환성 3차 후속 F1)
- `inline-size`·`margin-inline(-start/-end)`·`padding-block`·`inset-inline`·`border-inline(-*)`·`border-start-end-radius` 등은 **파싱 때 물리 속성으로 바뀐다**(`css/logical.rs` — 가로 쓰기·ltr 고정, 이름 바꾸기 / 한두 값을 시작·끝으로 / 같은 값을 양쪽으로). 캐스케이드·레이아웃·페인트는 물리 이름만 본다 — 소비자 코드에서 논리 이름을 찾지 말 것. 새 논리 속성은 `logical::logical` 표에(`longhands_of` 가 같은 표로 `var()` 경로도 펼친다).
- 인라인 `<svg>` 는 **대체 요소**다: 스타일 트리가 자식을 버리고(`<title>`·`<text>` 가 글자로 배치되지 않게), `width`/`height` 속성은 CSS 프레젠테이션 힌트(`style/presentational.rs` — `1em`·`%` 도), 레이아웃의 고유 크기는 `properties::svg_intrinsic_size`(변마다 해석된 CSS px, 없으면 속성 — CSS `width:auto` 여도 속성, 한 변만 있으면 `viewBox` 비율, 없으면 300×150). 인라인 SVG 는 아직 그리지 않는다(빈 상자).

### `@supports` 의 "지원" = 렌더링함 (호환성 3차 2.3)
- 조건은 파싱 때 한 번 평가된다(`css::supports::evaluate` — 뷰포트와 무관). 거짓 블록도 본문은 파싱한다(레이어 순서·보고) — 규칙만 버린다. `(prop: value)` 가 참이려면 아는 속성 + 우리가 모델링하는 값 종류(`ValueKind::Other` 는 거짓) + 그 종류의 값으로 파싱(`Keyword` 폴백·`var()` 거짓) + 펼친 longhand 가 모두 엔진이 읽는 속성(`css::properties::RENDERED` — 손으로 관리, probe 의 "파싱만" 열도 이것) + `css::supports::UNRENDERED` 에 없음. `(--x: …)` 는 참, `-webkit-` 별칭은 표준 이름으로(`properties::unprefixed`), `selector()` 는 캐스케이드와 같은 비관용 파서.
- **엔진이 새 속성을 읽기 시작하면 `RENDERED` 에 넣고, 기능을 구현하면 `UNRENDERED` 에서 빼고**(`display: contents` 는 4차 3a, `aspect-ratio` 는 4차 5a, `position: sticky` 는 5차 4b, `display: -webkit-box`·`-webkit-inline-box` 는 5차 4c 에서 뺐다 — `-webkit-sticky` 는 파싱하지 않아 계속 거짓; 4c 는 `-webkit-line-clamp`·`-webkit-box-*` 넷을 `RENDERED` 에 넣음 — `subgrid` 는 받지 않아 계속 거짓), 값 종류가 `Other` 인 속성을 모델링하면 `properties.rs` 의 종류도 바꿀 것 — 안 그러면 `@supports` 가 계속 폴백 쪽을 고른다. 값 항목은 mb-render `supports_unrendered_list_matches_layout` 이 고정한다.

### 요소가 정하는 값과 버리는 값 (전수 점검 D6–D9·D13–D21·C35, 2027-01-02)
- 그림자와 그라디언트에 `em`·`rem`·`vw` 나 `currentcolor`(색을 안 적은 그림자도) 가 있으면 파서는 `Value::Relative`(`css::relative`)로 들고, 스타일 패스(`computed_values`)가 요소의 글자 크기와 색으로 `BoxShadow`·`TextShadow`·`Gradient` 를 만든다. **스타일 트리에는 `Relative` 가 없다** — 그리는 쪽은 안 봐도 된다. `<image>` 를 받는 파서를 새로 쓰면 `ImageUrl`·`Gradient` 옆에 `Relative` 도 받을 것.
- `text-shadow` 는 목록이다(첫 것이 맨 위, 32개까지 그림). `box-shadow` 는 아직 첫 바깥 그림자 하나.
- 길이 자리에 단위 없는 수(`width: 300`)나 모르는 단위(`2foo`)가 오면 그 선언을 **버린다**. 0 으로 담으면 앞의 맞는 선언까지 덮는다. 쿼크 모드의 단위 없는 길이는 없다.
- `line-height: 150%` 는 스타일 패스에서 px 가 된다: 상속되는 것은 길이다(수 `1.5` 만 그대로 상속).
- `text-decoration` 과 `text-decoration-line` 은 늘 같은 값 둘로 담긴다. 어느 이름으로 읽어도 된다.
- `--a: var(--b, x); --b: var(--a, y)` 같은 고리는 **모두** 무효다(폴백이 있어도). 찾은 차례에 기대지 않게 `OwnProperties::cyclic` 이 고리를 기억한다.
- 인라인 `<svg>` 자손의 `fill` 같은 속성은 캐스케이드에 안 들어간다. 속성도 있고 CSS 도 있으면 `-internal-declared-paint` 에 이름이 남고 `style::svg` 가 CSS 값을 `style` 로 적는다.
- 레이아웃이나 그리기가 새 속성을 읽기 시작하면 `properties::RENDERED` 에 넣을 것(`@supports` 가 본다). 여덟 개가 빠져 있었다.
