# WPT reftest 러너 — 화면이 맞게 그려졌나를 숫자로

> 상태: **0단계(엔진 수리)·1단계(러너)·출발선 완료(2026-12-19, 라벨 `wpt-base`)**. 기대 결과의 현재 라벨은 **`shrink-157`**(72.5% — 아래 "옛 배치의 맞춤 말"). 근거는 메인 세션의 조사(2026-12-19, "화면 완성도 테스트 방안")와 그 시험 러너 — 테스트는 새로 쓰지 않고 [WPT](https://github.com/web-platform-tests/wpt) reftest 를 가져다 쓰고, 우리는 돌리는 작은 러너만 만든다(Servo·Ladybird·Blitz 와 같은 길).

## 왜

지금 장치들(단위 테스트·20곳 코퍼스·`live-smoke.md`)은 "요소가 있나·누를 수 있나·얼마나 빠른가"를 잰다. **화면이 맞게 그려졌나**는 사람 눈에만 맡겨져 있었다. WPT reftest 는 테스트 페이지와 정답 페이지를 같은 엔진으로 그려 픽셀을 비교하므로 Chrome 없이 우리 엔진 혼자 판정할 수 있다. 폴더별 통과율이 "다음에 고칠 것" 목록이 된다.

## 쓰는 법

```sh
scripts/wpt-reftest.sh fetch                  # 고정 리비전 sparse checkout → compat-cache/wpt
scripts/wpt-reftest.sh run <라벨> [폴더…]     # release 빌드 → compat-cache/wpt-runs/<라벨>/
scripts/wpt-reftest.sh update <라벨>          # 그 실행 → scripts/wpt-expectations.tsv
```

- WPT 파일은 저장소에 넣지 않는다. `scripts/wpt-reftest.sh` 의 `WPT_REV`(main `74846a0`, 2026-12-19)와 sparse 폴더 목록이 재현성을 맡는다. `WPT_DIR` 로 다른 체크아웃을 쓸 수 있다. 리비전을 올리면 같은 커밋에서 `update` 도 한다(기대 결과가 그 리비전의 테스트 경로를 적는다).
- 기본 폴더: `css/css-flexbox`, `css/CSS2/box-display`, `css/CSS2/floats`, `css/CSS2/normal-flow`. 조사 때 본 `css/css-box` 는 전부 신기능 `margin-trim` 이라 뺐다.
- `run` 은 기대 결과와 달라진 줄을 `+`(새로 통과)·`-`(새로 깨짐)·`~`(그 밖) 로 찍고, 기대 PASS 가 깨졌으면 종료 코드 1.
- 러너 본체: `crates/mb-agent/examples/wpt_reftest.rs`(`compat_probe` 와 같은 자리). 혼자 쓸 땐 `wpt_reftest WPT_DIR OUT_DIR [--expect FILE] 폴더…`.
- 2,033개가 클라우드 4코어에서 약 2분.
- 진단용 환경 변수 둘(기본은 꺼짐): `MB_WPT_ONLY=조각,조각` 은 경로에 그 조각이 든 테스트만 돌리고, `MB_WPT_DUMP=폴더` 는 그린 화면(테스트·정답 모두)을 그 폴더에 PPM(800×600, `css_CSS2_…xht.ppm` 식 이름)으로 남긴다 — 한 장 1.4MB 라 `MB_WPT_ONLY` 와 같이 쓴다. 예: `MB_WPT_DUMP=/tmp/shots MB_WPT_ONLY=col-wrap scripts/wpt-reftest.sh run diag css/css-flexbox` — 고른 테스트 밖의 기대 결과는 "안 돌림"으로 세지 않는다.

## 러너가 하는 일

- 러너가 WPT 폴더를 127.0.0.1 의 빈 포트로 스스로 띄운다(`file://` 은 정책이 안 받음). MIME 은 WPT 서버와 같게(`.xht` → `application/xhtml+xml`). `.sub.` 치환·`.headers` 파일은 없다 — 그게 필요한 테스트는 실패로 남는다.
- `AgentBrowser`(800×600, 가상 시계, `system_fonts: true` — Ahem 같은 `@font-face` 글꼴은 이것이 켜져야 들어온다)로 `navigate` 한 뒤 `screenshot`.
- 테스트 고르기는 WPT 매니페스트와 같은 갈래: `support`·`reference(s)`·`resources`·`tools`·`crashtests` 폴더와 `-ref`·`-notref`·`ref-*`·`notref-*` 파일은 정답 쪽, `-manual`·`-crash`·`-visual`·`-print`(쪽 나눔 필요)는 다른 종류라 뺀다. 남은 파일 중 `<link rel=match|mismatch>` 가 있는 것이 reftest.

### 판정 규칙 ([WPT reftest 문서](https://web-platform-tests.org/writing-tests/reftests.html) + wptrunner `check_pass`)

| 경우 | 판정 |
|---|---|
| `rel=match` 여럿 | 하나라도 맞으면 통과 |
| `rel=mismatch` | 모두 달라야 통과(퍼지 안에서 같으면 실패 — wptrunner 와 같음) |
| 정답이 또 정답을 가리킴 | 사슬 — 정답도 자기 정답과 맞아야 통과(깊이 4까지) |
| `<meta name=fuzzy content="[정답:]maxDifference=a-b;totalPixels=c-d">` | 채널 최대 차이와 다른 픽셀 수가 범위 안이면 같음. 이름 없는 `a;b`, 숫자 하나 `n` = `n-n`, 정답 이름이 붙은 값이 먼저 |
| 루트의 `class="reftest-wait"` | 빠질 때까지 settle 을 20번까지 되풀이 |

우리 판정 넷을 더한다(`results.tsv` 둘째 칸):

| 상태 | 뜻 |
|---|---|
| `BLANK` | 맞았지만 테스트가 한 가지 색뿐 — 파서가 문서를 비울 때 나던 "빈 화면끼리 통과". **통과로 세지 않는다.** 정답이 일부러 빈 페이지(`reference/blank.html`)인 정당한 테스트도 여기 들어간다(출발선 16개 대부분) — 숫자를 낮게 잡는 쪽을 골랐다 |
| `ERROR` | 테스트나 정답이 오류 화면(로드 실패) |
| `TIMEOUT` | `reftest-wait` 가 끝내 안 빠짐 |
| `CRASH` | 엔진 패닉 — 브라우저를 새로 만들고 다음 테스트로(abort 는 못 막음) |

## 0단계 — 엔진 수리

조사의 시험 러너에서 "통과" 546개 중 425개가 빈 화면끼리 같은 가짜였다. 원인 둘과, 러너를 붙이며 찾은 하나:

1. **`<html>` 없는 문서가 비거나 스타일을 잃음** — `html::parse` 는 `<html>`·`<head>`·`<body>` 가 글자로 없으면 테스트 픽스처용 조각 경로로 간다(최상위 형제가 각각 루트, 그리는 건 마지막뿐). WPT 는 `<!DOCTYPE html><title>…<style>…<div>` 식이 대부분이라 빈 화면이 됐다. **고침**: 원문이 doctype 으로 시작하면(BOM·공백·주석·`<?xml …?>` 뒤라도) 문서로 본다 — 스펙 트리(`<html>` 하나가 루트). 픽스처는 doctype 을 안 쓰니 픽스처 경로는 그대로다. 이 네 폴더 reftest 2,033개 중 doctype 도 `<html>` 도 없는 것은 3개뿐(그중 하나는 일부러 quirks 모드).
2. **`.xht` 가 "unsupported content type" 오류 화면** — `application/xhtml+xml` 을 HTML 파서로 연다. XML 파서는 없다: 대소문자 구분·`<div/>` 같은 XML 규칙은 근사다.
3. **XHTML 의 CDATA** — CSS2 `.xht` 는 `<style>`·`<script>` 본문을 `<![CDATA[ … ]]>` 로 감싼다. HTML 파서는 표시를 본문에 남겨 첫 CSS 규칙과 스크립트 전체가 깨진다. XHTML 응답에서만 표시 두 개를 지운다(XML 에선 내용만 남는다. `]]>` 는 XML 본문에 따로 올 수 없다). 공용 정답 `css/reference/ref-filled-green-100px-square.xht` 가 이것이라, 고치기 전엔 정답이 깨진 채로 맞던 "통과" 13개가 사라지고 진짜 통과 137개가 생겼다.

## 출발선 — `wpt-base` (2026-12-19, 클라우드 리눅스)

| 폴더 | 테스트 | PASS | FAIL | BLANK | TIMEOUT | 통과율 |
|---|---:|---:|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 342 | 664 | 16 | 6 | 33.3% |
| `css/CSS2/box-display` | 120 | 40 | 47 | 0 | 33 | 33.3% |
| `css/CSS2/floats` | 132 | 29 | 99 | 0 | 4 | 22.0% |
| `css/CSS2/normal-flow` | 753 | 268 | 485 | 0 | 0 | 35.6% |
| 합계 | 2,033 | 679 | 1,295 | 16 | 43 | 33.4% |

ERROR·CRASH 0. 같은 라벨을 세 번 돌려 결과가 같았다(가상 시계). 조사 때의 flexbox 26%·box-display 27% 보다 높은 것은 CDATA 수리(3번) 덕이다.

실패가 몰린 곳(이름 묶음, 10개 이상): `block-in-inline-insert` 0/38 · `aspect-ratio-intrinsic-size` 0/14 · `col-wrap` 0/15 · `flex-aspect-ratio-img-column` 0/16 · `flex-aspect-ratio-img-row` 0/15 · `flex-minimum-width-flex-items` 0/15 · `inline-replaced-height` 0/10 · `max-width-applies-to` 1/15 · `width-applies-to` 1/14 · `block-formatting-contexts` 1/13 · `flexbox-writing-mode` 2/16 · `max-height` 17/69.

TIMEOUT 43 의 대부분(box-display 33)은 `<body onload="…">` — **속성으로 단 `onload` 처리기를 엔진이 안 부른다**(`window.onload =`·`addEventListener('load')` 는 됨, 러너로 확인). 이름 붙은 요소의 전역 접근(`container` 처럼 `id` 를 전역 변수로 쓰기)도 없어 스크립트 에러가 몇 개 난다. 둘 다 엔진 쪽 할 일이다 — `onload` 는 아래에서 고쳤다.

## `<body onload>` 고침 — `wpt-onload` (2026-12-19, 클라우드 리눅스)

HTML 은 `<body>`·`<frameset>` 의 `onload`·`onerror`·`onresize`·`onscroll`·`onfocus`·`onblur` 와 `WindowEventHandlers`(`onhashchange`·`onpopstate`·`onmessage` 등) 속성을 요소가 아니라 **window 의 처리기**로 둔다(`<body onload>` = `window.onload`). 엔진은 이것을 `<body>` 요소의 리스너로 달아 window 의 `load` 에 불리지 않았다. 고친 뒤(`state/editing.rs` `WINDOW_REFLECTING_BODY_HANDLERS` → window 칸, `document.body.onload` 도 같은 칸 — [gotchas/js.md](gotchas/js.md#문서-스크립트의-순서-호환성-5차-3a)):

| 폴더 | 테스트 | PASS | FAIL | BLANK | TIMEOUT | 통과율 | `wpt-base` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 344 | 662 | 16 | 6 | 33.5% | 33.3% |
| `css/CSS2/box-display` | 120 | 58 | 62 | 0 | 0 | 48.3% | 33.3% |
| `css/CSS2/floats` | 132 | 29 | 103 | 0 | 0 | 22.0% | 22.0% |
| `css/CSS2/normal-flow` | 753 | 273 | 480 | 0 | 0 | 36.3% | 35.6% |
| 합계 | 2,033 | **704** | 1,307 | 16 | **6** | **34.6%** | 33.4% |

새로 통과 25(시간초과 → 통과 18, 실패 → 통과 7 — `block-in-inline-remove`·`-append` 처럼 `onload` 로 DOM 을 바꾸던 것), 새로 깨짐 0. 시간초과 → 실패 19 는 이제 끝까지 돌지만 그림이 다른 것 — `insert-inline-in-blocks-n-inlines-*` 9·`*-block-in-inlines-*` 6(블록-인-인라인 쪼개기, 위 실패 묶음 `block-in-inline-insert` 와 같은 갈래)·`floats-wrap-bfc-with-margin-*` 4. 남은 TIMEOUT 6 은 모두 flexbox 이고 `<body onload>` 를 안 쓴다 — `window.onload =`(3)·`img.onload`(1)·`/common/reftest-wait.js` 의 `takeScreenshot()`(2) 안에서 다른 이유로 끝까지 못 간다(원인은 아직 안 봤다 — 이름 붙은 요소의 전역 접근이 그중 하나일 수 있다). 두 번 돌려 결과가 같았다.

## 줄 앞뒤 공백 고침 — `wpt-whitespace` (2026-12-19, 클라우드 리눅스)

통과 0개 묶음 셋(`block-in-inline-insert` 0/38·`flex-aspect-ratio-img-*` 0/32·`col-wrap` 0/16)을 진단해 원인이 가장 넓은 첫째를 고쳤다. 원인은 블록-인-인라인 쪼개기가 아니라 **공백 처리**였다 — 테스트 쪽은 맞게, 정답(`*-nosplit-ref`, `<span>⏎ <span>One` 식)은 "One" 앞에 공백 한 칸을 그렸다:

1. **줄 첫머리의 공백이 첫 줄에선 안 지워졌다.** CSS Text 3 §4.1.2 는 줄 첫머리의 접히는 공백을 지운다 — 어느 인라인 요소 안에 있든. `line_flow` 는 줄바꿈 뒤의 줄만 지웠다. 이제 첫 줄도(`<p>⏎  글` 의 들여쓰기 한 칸이 사라진다).
2. **요소 경계를 넘는 공백이 안 접혔다.** `One <span> Two</span>` 는 두 칸이었다(§4.1.1 — 접힘은 인라인 경계를 무시한다). `Packer.trailing_space` 가 줄의 마지막이 접히는 공백인지 들고 다음 글의 첫 공백을 지운다. 요소의 시작·끝은 이 사슬도 "줄 첫머리"도 끊지 않는다.
3. **줄 끝 공백이 남아 가운데·오른쪽 정렬을 반 칸 밀었다.** 1 을 고치자 앞 공백만 사라져 `anonymous-box-generation-001`(가운데 정렬)이 깨졌다 — 줄을 닫을 때 마지막 글의 끝 공백도 지운다(`trim_line_end`).
4. **`&nbsp;` 가 공백으로 접혔다.** `collapsed_text`·`is_layout_whitespace_text` 가 `char::is_whitespace`(U+00A0 포함)를 써서 `&nbsp;&nbsp;` 가 한 칸이 되고, 1 뒤엔 줄 첫머리에서 아예 사라졌다(`inline-block-zorder-003`). 접히는 공백은 공백·탭·줄바꿈·CR·FF 뿐이다(`layout::is_document_white_space`).

`white-space: nowrap` 글이 통째로 한 원자(`Item::Atom`)로 들어갈 때와 글꼴 시스템 없이 도는 단위 테스트의 글(자기 상자 안에서 줄바꿈)은 예전 규칙 그대로다 — 잘라 낸 글은 한 줄짜리 `Item::Text` 가 되는데 그 경로의 글은 여러 줄일 수 있어서.

| 폴더 | 테스트 | PASS | FAIL | BLANK | TIMEOUT | 통과율 | `wpt-onload` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 433 | 573 | 16 | 6 | 42.1% | 33.5% |
| `css/CSS2/box-display` | 120 | 80 | 40 | 0 | 0 | 66.7% | 48.3% |
| `css/CSS2/floats` | 132 | 31 | 101 | 0 | 0 | 23.5% | 22.0% |
| `css/CSS2/normal-flow` | 753 | 318 | 435 | 0 | 0 | 42.2% | 36.3% |
| 합계 | 2,033 | **862** | 1,149 | 16 | 6 | **42.4%** | 34.6% |

새로 통과 159 — `block-in-inline-insert` 29(1/38 → 30/38)·`block-in-inline-remove` 4·`insert-inline-in-blocks-n-inlines-*` 9·`inline-block-*`/`inline-table-width` 6, 그리고 flexbox 89(대부분 `flexbox_flex-*` — `<div>⏎ 글` 의 들여쓰기 칸). 새로 깨짐 1: `floats/float-nowrap-1`(mismatch) — 엔진이 `nowrap` 줄 뒤의 float 도 줄 위쪽에 놓아(float 는 늘 포함 블록 위에서 시작 — 알려진 근사) 테스트와 "달라야 하는" 정답이 원래 같은 그림인데, 앞 공백 한 칸 차이로 우연히 달랐다. 두 번 돌려 결과가 같았다.

**남은 `block-in-inline-insert` 8**: `012`~`017`(쪼개진 인라인의 테두리 + 그 안 `::after { display: block }`)·`010`·`016b` — 공백과 다른 원인.

**알아 둘 것**: XHTML 의 `<style>` 안 `&gt;`(`body &gt; span`)는 XML 이면 `>` 인데 HTML 파서로 여니 글자 그대로 남아 그 규칙이 통째로 버려진다. `block-in-inline-insert` 는 이 규칙이 테두리를 그리므로 지금은 테두리 없이 비교된다(테스트·정답 모두 — 판정은 공정하지만 쉬워진 셈). 고치면 쪼개진 인라인의 테두리(`notstart`·`notend`)를 그려야 맞는다.

### 다른 0개 묶음 둘 — 진단만

- **공통 원인(8px)** — 아래 `wpt-margins` 에서 고침: 둘 다 `#reference-overlapped-red`(빨간 `position: absolute` 칸)를 `<body>` 에 둔다. 자식에 absolute·float·clear 가 있으면 블록은 taffy 대신 옛 블록 경로(`block::layout_block_flow_children`)로 가는데 거기엔 **부모–첫 자식 여백 겹침이 없다** — `<body>` 의 8px 와 `<p>` 의 12px 가 겹치지 않아 페이지 전체가 정답보다 8px 내려간다. 실패 중 이 무늬를 쓰는 테스트가 99개다(이것만 고쳐 통과할 수는 없고, 각 테스트의 진짜 원인과 겹쳐 있다).
- **`flex-aspect-ratio-img-*` 0/32**: 플렉스 항목 `<img>` 의 크기에 그림 비율이 안 쓰인다 — 예: `row-001` 은 `height: 100px` 인 100×100 그림을 200px 폭(그림 기본 폭)으로 그린다. 그림 비율을 taffy 측정 콜백에 넘겨야 한다.
- **`col-wrap` 0/16**: `flex-flow: column wrap` 컨테이너의 max-content 폭 — `width: max-content` 인데 줄 전체 폭으로 늘어난다(정답 100px). taffy 의 열 감싸기 고유 크기 문제라 손이 가장 크다.

## 레거시 블록 경로의 여백 겹침 — `wpt-margins` (2026-12-19, 클라우드 리눅스)

위 "공통 원인(8px)" 을 고쳤다. 자식에 absolute·float·clear 가 있는 블록은 taffy 가 아니라 경계 잎(옛 블록 경로)으로 배치되는데, 거기엔 형제끼리의 여백 겹침만 있고 **부모–첫 자식·부모–마지막 자식** 겹침(CSS 2.1 §8.3.1)이 없었다. 실사이트의 `<body>` 는 거의 늘 이 경로라([gotchas/layout.md](gotchas/layout.md)) 페이지 전체가 `<body>` 여백만큼 내려가 있었다.

- 블록 흐름 안에서 배치되는 상자(`block::layout_block_box(…, in_flow: true)`)는 위 테두리·안쪽 여백이 없고 새 블록 서식 맥락을 만들지 않으면(float·absolute·`overflow` 가 `visible`/`clip` 아님·`flow-root`·flex/grid/table·루트가 아니면) 첫 흐름 자식의 위 여백(그 자식에 겹친 것까지)을 자기 여백에 합친다. 상자의 `margin.top` 이 겹친 값이고 자식의 테두리 위 끝이 상자의 것과 같다 — Chrome 과 같다. 아래도 같은 규칙에 `height: auto`·`min-height` 0 을 더해 마지막 흐름 자식과 겹친다.
- 경계 잎은 블록 부모(flex·grid 항목이 아님) 안일 때만 겹치고, 자식 쪽 여백 집합을 taffy 잎 출력의 `top_margin`/`bottom_margin` 으로 넘긴다 — taffy 가 잎 자기 여백과 합쳐 자리를 잡는다(`taffy_bridge` `NodeBoundary::in_flow`).
- 겹칠지는 스타일로 미리 정하고(자식마다 그 자식의 내용 폭으로 `%` 를 풂, 한 패스 동안 메모), 형제 겹침은 앞 상자의 아래 여백을 양수·음수 집합으로 넘긴다.
- 안 하는 것: 내용 없는 상자를 통과하는 겹침, 클리어런스의 정확한 판정(앞에 float 형제가 있는 `clear` 첫 자식이면 안 겹침으로 근사).

| 폴더 | 테스트 | PASS | FAIL | BLANK | TIMEOUT | 통과율 | `wpt-whitespace` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 456 | 550 | 16 | 6 | 44.4% | 42.1% |
| `css/CSS2/box-display` | 120 | 83 | 37 | 0 | 0 | 69.2% | 66.7% |
| `css/CSS2/floats` | 132 | 31 | 101 | 0 | 0 | 23.5% | 23.5% |
| `css/CSS2/normal-flow` | 753 | 326 | 427 | 0 | 0 | 43.3% | 42.2% |
| 합계 | 2,033 | **896** | 1,115 | 16 | 6 | **44.1%** | 42.4% |

새로 통과 34, 새로 깨짐 0 — flexbox 23(`gap`·`flex-wrap`·`flexbox-safe-overflow-position`·`display-none` 등)·normal-flow 8·box-display 3. 위쪽 겹침만으로 34 가 모두 나왔고 아래쪽 겹침은 숫자를 바꾸지 않았다(맞는 규칙이라 같이 넣음). `#reference-overlapped-red` 를 쓰는 테스트(이 네 폴더 102개)는 16 통과·84 실패·2 시간초과 — 나머지는 각자의 원인(예: `flex-aspect-ratio-img-*` 는 그림 비율)이 남았다. 두 번 돌려 결과가 같았다.

**실사이트 영향**: 거의 모든 페이지의 `<body>` 가 이 경로라 첫 블록 자식에 위 여백이 있는 페이지는 위쪽이 `<body>` 여백(보통 8px)만큼 올라간다 — Chrome 쪽으로 가는 변화지만 코퍼스 회귀 확인(MacBook)에서 차이가 날 것이다.

## 그림의 원래 크기와 비율 — `wpt-images` (2026-12-19, 클라우드 리눅스)

`flex-aspect-ratio-img-*`(0/32)의 원인은 플렉스가 아니라 더 아래였다: **레이아웃이 그림의 원래 크기를 몰랐다.** 페이지가 받은 그림(`LoadedImage`)은 paint 만 썼고, 레이아웃은 모든 `<img>` 를 `width`/`height` 속성이나 200×150 으로 놓았다 — 100×100 그림에 `height: 100px` 를 주면 200×100 상자가 됐다.

- `layout::with_natural_image_sizes`: 뷰 빌더(`view::build_document_view`)가 한 레이아웃 동안 그림들의 픽셀 크기를 빌려준다. 열쇠는 paint 와 같다(`src` 가 `://` 를 담으면 그대로, 아니면 페이지 URL 로 푼 것). 그림이 늦게 오면(창의 `progressive_load`) 뷰 캐시가 비워져 다시 배치된다 — 이미 그런 길.
- `intrinsic_width`/`intrinsic_height`: `<img>` 는 속성 → 원래 크기 → 200×150 순. SVG 는 래스터 크기(올림·4096 상한)가 아니라 자기 크기(`LoadedImage::natural`). `aspect_ratio`: CSS `aspect-ratio` 가 비율이 아니면 `<img>` 의 원래 비율(받은 그림, 없으면 `width`/`height` 속성 — HTML 의 `aspect-ratio: auto w / h`). 그래서 한 변만 정해지면 다른 변이 비율로 따라오고(5a 의 비율 길 그대로), 비율이 있는 `<img>` 는 taffy 에선 경계 잎이 된다.
- 높이 한계의 전이(CSS 2.1 §10.4 표의 높이 줄): `height` 없이 원래 크기로 놓일 때 `max-height`/`min-height` 가 비율을 거쳐 폭을 정한다(`transfer_height_limits`). 폭 한계는 원래대로 `clamp_width` 가 맡고 높이가 비율로 따라온다.
- 옛 플렉스(`flex.rs`): 한 줄짜리 행에서 정해진 높이로 늘어나는 비율 있는 항목은 그 높이에서 비율로 기본 크기를 얻는다(css-flexbox §9.2 3B). taffy 쪽은 이미 그렇게 한다.

| 폴더 | 테스트 | PASS | FAIL | BLANK | TIMEOUT | 통과율 | `wpt-margins` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 478 | 528 | 16 | 6 | 46.5% | 44.4% |
| `css/CSS2/box-display` | 120 | 84 | 36 | 0 | 0 | 70.0% | 69.2% |
| `css/CSS2/floats` | 132 | 31 | 101 | 0 | 0 | 23.5% | 23.5% |
| `css/CSS2/normal-flow` | 753 | 333 | 420 | 0 | 0 | 44.2% | 43.3% |
| 합계 | 2,033 | **925** | 1,086 | 16 | 6 | **45.5%** | 44.1% |

새로 통과 33 — `flex-aspect-ratio-img-*` 17(0 → 17/32), 그 밖에 normal-flow 의 대체 요소 높이·폭 7(`block-replaced-height-002`·`inline-replaced-width-017` 등)·flexbox 6. 새로 깨짐 1: `flex-abspos-inset-nested-001` — `top: 0; bottom: 0` 인 absolute 플렉스 안의 1×1 그림이 200×200 으로 늘어나야 하는데, absolute 상자의 shrink-to-fit 폭을 높이가 정해지기 전에 재서(2패스 `resolve_inset_height` 가 1패스 폭을 고정) 폭이 그림 원래 폭(1px)에 남는다. 예전엔 그림이 늘 200px 폭이라 우연히 맞았다. 두 번 돌려 결과가 같았다.

**남은 `flex-aspect-ratio-img` 15** — 원인이 따로다: `src="data:image/svg+xml,…"` 그림 8개(`data:` URL 그림을 아예 안 받는다 — `Url` 이 http(s) 만), 인라인 `<svg viewBox>` 2개(원래 크기 없는 SVG 의 크기), `writing-mode: vertical-lr` 1개, 스크립트가 이름 붙은 요소를 전역으로 쓰다 끝나지 않는 시간초과 2개, `%` 높이 그림의 세로 플렉스 1개(`column-004`), `min-width: auto` 의 지정 크기 제안 1개(`row-017`).

**실사이트 영향**: 크기 속성도 CSS 크기도 없는 그림이 200×150 대신 원래 크기로 놓인다(Chrome 과 같음) — 추적 픽셀(1×1)은 빈 칸을 남기지 않고, 큰 그림은 `max-width` 가 없으면 원래 폭이 된다. 코퍼스 비교에서 차이가 크게 날 것이다.

## `width: max-content` 와 감싸는 세로 플렉스의 폭 — `wpt-colwrap` (2026-12-19, 클라우드 리눅스)

`col-wrap-*`(0/16)의 원인은 taffy 가 아니었다. 테스트 컨테이너는 `<body>` 의 absolute 자식 때문에 옛 경로에 있고, 거기서 둘이 비었다:

1. **`width: max-content`/`fit-content` 를 `auto` 로 읽었다.** 파서는 받지만 레이아웃은 길이만 봐서 줄 전체로 늘어났다. 옛 블록 경로가 이제 max-content 폭(`inline_block_shrink_to_fit_width` 를 큰 대리 폭으로)·fit-content 폭(남은 자리로 shrink-to-fit)을 쓴다(`block::content_keyword_width`). taffy 는 이 키워드를 `auto` 로 읽으므로 taffy 경로에선 상자를 그대로 두고 같은 측정으로 잰 폭을 넘긴다(`taffy_bridge::apply_content_keyword_width` — fit-content 는 `max-width` 상한으로 주되 가로 플렉스 항목에선 상한 없이 `auto`(`flex-grow` 를 막지 않게); border-box 에 좌우 퍼센트 안쪽 여백이 있거나, fit-content 의 퍼센트 `max-width` 가 쓸 수 있는 자리를 넘을 수 있으면(100% 초과·calc·좌우 바깥 여백 등) 포함 폭이 필요해 옛 경로로(`keyword_width_needs_containing_width`); 경계 잎으로 보내면 안쪽의 거꾸로 방향 플렉스·`space-around` 가 옛 경로로 가서 틀어졌다). `min-content` 는 글의 min-content 를 잴 수단이 없어 아직 `auto` 다. 대체 요소(자기 원래 폭이 곧 내용 크기)·그리드·표(트랙·열에서 나오는 폭을 이 측정이 못 봄)는 예전 크기 그대로 둔다. 가로 플렉스의 max-content 폭에서 줄어들 수 없는 항목(`flex-shrink: 0`)은 적어도 자기 flex base size 만큼 센다(§9.9.1 의 한쪽 — `width: 0; flex: 0 0 100px` 둘이 0 이 아니라 200).
2. **감싸는 세로 플렉스의 max-content 폭이 가장 넓은 항목이었다.** 정해진 높이(`min/max-height` 로 클램프한 것 — 레이아웃이 줄을 나누는 높이와 같게, 또는 `max-height` — border-box 면 내용 상자로)에서 줄을 나눠 줄마다 가장 넓은 항목을 더하고 `column-gap` 을 더한다(`flex::column_wrap_natural_width`, css-flexbox §9.9.1). 항목 폭은 blockify 된 상자로(`inline_block_outer_size` — 블록 자식 사이 공백을 안 셈), 높이는 컬럼이 놓는 그대로 배치해서(`layout_flex_item`, 컬럼 자기 높이를 포함 블록으로) 잰다. `flex-basis`(항목의 box-sizing 상자로, `min-height: auto`·`height` 없는 항목은 내용 높이 아래로 안 내려감, 퍼센트는 컬럼의 정해진 높이에 대해 — px `max-height` 만 있으면 정해지지 않았으니 내용 크기)가 있으면 그것이 항목의 세로 크기다. 퍼센트 `row-gap` 도 정해진 높이에 대해 푼다(측정은 intrinsic probe 안에서 돌지만 이 기준은 대리 값이 아니다). 컬럼 측정과 항목 시험 배치는 레이아웃 한 번 동안 메모한다(`flex::with_column_wrap_memo`) — 없으면 겹친 컬럼이 깊이마다 두 배로 다시 쟀다. 옛 플렉스는 `column-reverse` 를 행으로 읽었다 — 이제 세로 축으로 놓는다(순서는 뒤집지 않음 — 그건 taffy 만; 이것으로 `col-wrap-016` 통과). taffy 트리를 만들 때의 측정은 각 상자의 정해진 높이를 포함 블록 높이로 깔고 한다(퍼센트 높이가 뷰포트에 대해 풀리지 않게).
3. **블록 흐름의 블록 자식을 인라인처럼 쟀다.** shrink-to-fit 이 블록 자식을 한 줄씩 보지만, 그 자식 안의 블록들은 `inline_total_size` 가 옆으로 더했다(블록 둘을 감싼 상자가 60 대신 120). 평범한 블록 자식과 블록 수준 플렉스 자식은 이제 블록 흐름·자기 축으로 잰다(`inline::block_flow_outer_width` — 세로 플렉스는 가장 넓은 항목; 표·그리드는 예전 측정 그대로).
4. **플렉스·그리드 측정이 항목 사이 공백을 항목으로 셌다.** 배치(`native_child_slots`·`layout_flex_children`)는 공백 글 노드를 버리는데 측정(`natural_children_width`)은 그 폭을 더해 max-content 플렉스 행이 공백만큼 넓었다(`space-between` 이면 틈이 생김). 이제 버리고, 항목은 blockify 된 상자라 블록 항목은 블록 흐름으로 잰다(`block_flow_outer_width` — 블록 둘이 쌓인 항목이 120 이 아니라 60). fit-content 에 퍼센트 `max-width` 가 붙으면 taffy 쪽에선 잰 폭을 원하는 폭으로 주고 그 최대를 taffy 가 푼다(`max-width: 100%` 짝).

| 폴더 | 테스트 | PASS | FAIL | BLANK | TIMEOUT | 통과율 | `wpt-images` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 509 | 497 | 16 | 6 | 49.5% | 46.5% |
| `css/CSS2/box-display` | 120 | 84 | 36 | 0 | 0 | 70.0% | 69.2% |
| `css/CSS2/floats` | 132 | 31 | 101 | 0 | 0 | 23.5% | 23.5% |
| `css/CSS2/normal-flow` | 753 | 333 | 420 | 0 | 0 | 44.2% | 44.2% |
| 합계 | 2,033 | **957** | 1,054 | 16 | 6 | **47.1%** | 45.5% |

새로 통과 30 — `col-wrap-*` 12(0 → 12/16)·`gap-019`~`021`·`multiline-shrink-to-fit`·`block-in-inline-001`(3번)·`intrinsic-size/row-002`·`007`·`009`·`010`·`flexbox-flex-basis-content-003a`·`003b`·`flexbox-flex-wrap-horiz-002`·`flexbox-gap-position-absolute`·`flexbox-sizing-vert-002`·`flexbox-writing-mode-016`·`percentage-padding-002`(4번 — 플렉스·그리드 측정에서 항목 사이 공백을 항목으로 셌다)·`intrinsic-size/row-006`·`inline-flex-min-content-height`(4번 — 항목을 블록 흐름으로)·`flex-item-percentage-in-nested-flex-bsize-001`·`002`·`position-fixed-001`(3번 — 블록 흐름 안의 플렉스 자식을 자기 축으로). 새로 깨짐 1: `align-baseline` — 정답 쪽이 `width: max-content; margin-left: auto` 로 오른쪽에 붙는데 예전엔 그것이 줄 전체로 늘어 왼쪽에 그려져, `wrap-reverse` 세로 플렉스의 교차축 뒤집기를 안 하는 테스트 쪽과 우연히 같았다. 이제 정답이 맞게 그려진다. 두 번 돌려 결과가 같았다.

**남은 `col-wrap` 4**: `order`(옛 플렉스가 안 봄)·`min-content`·늘어나서 높이가 정해진 플렉스 항목(`009` — CSS `height` 가 없어 줄을 못 나눔)·스크립트로 높이를 바꾸는 `dynamic`.

## 실사이트 회귀 — `wpt-realsite` (2026-12-19, 맥)

`wpt-onload` 부터 `wpt-colwrap` 까지(PR #2–#7)를 맥의 오프라인 코퍼스로 `r7-final` 과 비교해 찾은 셋. 맥 글꼴의 `wpt-colwrap` 통과 수는 클라우드 리눅스와 같았다(957).

1. **인라인 `<img>` 가 `min-/max-width` 를 안 읽었다**(rustlang — 원래 크기를 쓰기 시작하면서 512px SVG 아이콘이 카드를 화면 밖으로 밀었다). `inline_content_size` 가 폭을 자른 뒤 비율로 높이를 얻는다.
2. **`<img>` 를 페인트 걸음 밖에서 그렸다**(apple·yna·korea-kr). `transform` 이 빠져 그림이 옮기기 전 자리에 있었고, 늘 맨 위라 `z-index` 높은 제목을 덮었다. 이제 상자 자기 그림이다(`display_list::img_command`). 같은 자리에서 플렉스·그리드 항목의 `z-index`(css-flexbox §5.4)도 쌓임에 넣었다.
3. **작성자 CSS 가 `input[type=hidden]` 을 보이게 했다**(korea-kr — `wpt-colwrap` 이 폭을 바르게 재면서 헤더 메뉴가 더 눌렸다). 계산값에서 늘 `display: none`.

| 폴더 | 테스트 | PASS | FAIL | BLANK | TIMEOUT | 통과율 | `wpt-colwrap` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 511 | 495 | 16 | 6 | 49.7% | 49.5% |
| `css/CSS2/box-display` | 120 | 84 | 36 | 0 | 0 | 70.0% | 70.0% |
| `css/CSS2/floats` | 132 | 31 | 101 | 0 | 0 | 23.5% | 23.5% |
| `css/CSS2/normal-flow` | 753 | 337 | 416 | 0 | 0 | 44.8% | 44.2% |
| 합계 | 2,033 | **963** | 1,048 | 16 | 6 | **47.4%** | 47.1% |

새로 통과 6 — `flex-item-z-ordering-001`·`002`·`inline-replaced-height-010`·`011`·`inline-replaced-width-016`·`max-width-110`. 새로 깨짐 0.

## `data:` 그림과 `srcset` — `wpt-data-srcset` (2026-12-19, 클라우드 리눅스)

`<img src="data:…">` 는 크기·이벤트만 맞고 화면엔 안 그려졌다(그림 표는 http(s) 로 받은 그림만 든다). 레이아웃의 원래 크기도 그림 표에서 읽어 `data:` 그림은 200×150 기본 크기였다. 이 네 폴더에서 `data:` `<img>` 를 쓰는 reftest 는 14개, 모두 실패였다.

1. **`data:` 그림을 그 자리에서 디코드**한다 — `mb-render` `image_source::data_image`(뷰 스레드 캐시, 원래 `mask-image` 의 것을 옮겨 공유). 레이아웃이 원래 크기를 읽으며 채우고 페인트가 같은 픽셀을 쓴다. SVG 는 자기 크기(`width` + `viewBox` 비율)가 원래 크기다.
2. **`srcset`·`sizes` 를 읽는다**(HTML "selecting an image source", 기기 픽셀 비 1) — `image_source::img_source`. 후보 밀도는 `x`, 또는 `w` ÷ `sizes` 의 슬롯 폭(첫 번째로 맞는 미디어 조건, 기본 `100vw`). 1 이상 중 가장 작은 것, 없으면 가장 큰 것. `1x` 후보도 `w` 후보도 없으면 `src` 가 `1x` 로 낀다. 고른 그림의 원래 크기는 밀도로 나눈다(`2x` 는 반). 내비게이션의 받기·페인트·레이아웃·스크립트(`currentSrc`·`naturalWidth`)가 같은 함수와 같은 키(`image_key`)를 쓴다. `img.srcset`·`img.sizes` 를 속성에 반영한다. 이 폴더들엔 `srcset` 테스트가 없다 — 실사이트(지연 로딩이 `src` 에 1×1 자리표시, `srcset` 에 진짜 그림)용.

| 폴더 | 테스트 | PASS | FAIL | BLANK | TIMEOUT | 통과율 | `wpt-realsite` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 520 | 487 | 16 | 5 | 50.6% | 49.7% |
| `css/CSS2/box-display` | 120 | 84 | 36 | 0 | 0 | 70.0% | 70.0% |
| `css/CSS2/floats` | 132 | 31 | 101 | 0 | 0 | 23.5% | 23.5% |
| `css/CSS2/normal-flow` | 753 | 337 | 416 | 0 | 0 | 44.8% | 44.8% |
| 합계 | 2,033 | **972** | 1,040 | 16 | 5 | **47.8%** | 47.4% |

새로 통과 9 — `flex-aspect-ratio-img-column-013`·`014`·`015`·`row-008`·`010`·`011`·`inline-flex-column-image-load`·`intrinsic-size/auto-min-size-001`·`percentage-max-height-003`. 새로 깨짐 0. 두 번 돌려 같았다. `data:` 그림을 쓰는데 아직 실패인 7개(`flex-aspect-ratio-img-row-009`·`016`·`image-nested-within-definite-column-flexbox`·`percentage-max-height-002`·`flexbox-min-width-auto-006`·`flex-aspect-ratio-intrinsic-padding-001`·`flex-item-aspect-ratio-svg-use-symbol-002`)는 이제 그림이 그려지고 다른 원인으로 남았다(안 봄).

**못 한 것**: `<picture>`·`<source>`(고르기는 `<img>` 자기 속성만), `sizes` 의 `calc()`·`auto`(건너뜀 → 다음 항목, 없으면 `100vw`), `background-image: url(data:…)`(아직 안 그림).

## 값 파서 세 가지 — `wpt-value-parser` (2026-12-21, 클라우드 리눅스)

실패 영역 정리(2026-12-20)에서 고른 첫 묶음. 셋 다 `mb-style` 파서 쪽이라 레이아웃 코드는 안 건드린다.

1. **절대 단위** — `in`·`cm`·`mm`·`Q`·`pc` 를 몰라 `Keyword("1in")` 로 남았다(`pt` 만 알았다). CSS 는 `1in = 96px` 로 못박으니 파서가 바로 px 로 바꾼다(`css::calc::length` — 일반 값·`calc()` 안·그리드 트랙이 같은 함수). `pt` 는 예전대로 `Unit::Pt` 로 두고 캐스케이드가 바꾼다. CSS2 테스트는 크기를 거의 `1in` 으로 쓰니 이것 하나로 normal-flow 가 44.8% → 73.6%.
2. **`font` 줄임 속성** — `ValueKind::Other` 로 한 토큰만 받아 `font: 64px/1 Ahem` 같은 선언이 통째로 버려졌다. 이제 CSS Fonts 4 §2.8 대로 `[style || variant || weight || stretch]? size [/ line-height]? family` 를 풀어 일곱 개(`font-style`·`font-variant`·`font-weight`·`font-stretch`·`font-size`·`line-height`·`font-family`)를 쓴다 — 빠진 것은 `normal`. 각 조각은 그 속성 자기 파서로 읽고, 그 속성이 안 받는 값이면 선언 전체를 버린다. `var()` 이 든 값은 일곱 개로 펼쳐 두었다가 바꿔 넣은 뒤 다시 읽는다. 시스템 글꼴 키워드(`caption`·`menu`…)는 모델링하지 않아 예전처럼 버린다.
3. **음수 값** — `width`·`height`·`min-*`·`max-*`·`padding-*`(줄임 포함)·`font-size`·`line-height`·`flex-basis` 의 음수 길이·숫자를 받아들였다. 이제 선언을 버려 앞 선언이 남는다(Chrome 과 같음). `calc()` 은 버리지 않고 0 으로 자른다(상수로 접힌 것은 지금, `%` 가 남은 것은 레이아웃에서). `gap` 은 원래 버렸다.

| 폴더 | 테스트 | PASS | FAIL | BLANK | TIMEOUT | 통과율 | `wpt-data-srcset` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 523 | 484 | 16 | 5 | 50.9% | 50.6% |
| `css/CSS2/box-display` | 120 | 91 | 29 | 0 | 0 | 75.8% | 70.0% |
| `css/CSS2/floats` | 132 | 31 | 101 | 0 | 0 | 23.5% | 23.5% |
| `css/CSS2/normal-flow` | 753 | 554 | 199 | 0 | 0 | 73.6% | 44.8% |
| 합계 | 2,033 | **1,199** | 813 | 16 | 5 | **59.0%** | 47.8% |

새로 통과 233(소스로 나누면 절대 단위를 쓰는 것 218·`font` 줄임 13·그 밖 2), 새로 깨짐 6. 두 번 돌려 같았다. 맥(r9-16)에선 1,198 — `flexbox-baseline-single-item-001a`(본문 `font: 14px serif`)가 클라우드에선 새로 통과하고 맥에선 전처럼 실패한다(serif 글꼴이 달라 기준선이 어긋나는 것으로 봄, 확인 안 함). 기대 결과엔 이 줄을 FAIL 로 두었다 — 맥 실행은 차이 0, 클라우드 실행은 "새로 통과 1"(종료 코드 0). 새로 깨진 6개는 모두 "빨간 게 없으면 통과" 테스트로, 빨간 상자의 크기(`1in`)나 글꼴(`font:`)을 못 읽어 빨간 게 안 그려져서 우연히 맞던 것 — 이제 진짜 원인이 보인다(안 고침):

- `height-applies-to-008`·`width-applies-to-008`: 빈 `display: inline` 요소에 `width`/`height` 가 적용돼 96px 빨간 칸이 그려짐(인라인엔 안 걸려야 함).
- `block-non-replaced-height-011`: 새 서식 맥락이 아닌 블록의 `height: auto` 가 float 자식 높이를 품음.
- `max-width-percentage-002`·`min-width-percentage-002`: 폭이 음수가 되는 absolute 포함 블록에서 `%` 최소·최대 폭을 0 이 아닌 값으로 풂.
- `max-width-106`: `max-width` 가 걸린 `overflow: scroll` float 가 absolute 형제 아래로 내려가 그려짐.

**실사이트 영향**: 절대 단위는 인쇄용 CSS 말고는 드물다. `font` 줄임은 실사이트가 쓴다(4차 조사 6곳 12선언 — google·docsrs 등) — 그 선언이 이제 적용돼 글자 크기·줄높이·글꼴이 바뀐다(Chrome 쪽으로). 음수 크기·안쪽 여백은 예전엔 레이아웃까지 갔다 — 이제 앞 선언이 남는다. 코퍼스 회귀 확인(MacBook)에서 차이가 날 수 있다.

## `<br>` 줄바꿈 — `wpt-br` (2026-12-22, 클라우드 리눅스)

float 실패를 원인별로 묶다가 나왔다: **`<br>` 이 줄을 바꾸지 않았다.** 폭 0·높이 0 인 인라인 조각으로 지나가 `one<br>two` 가 `onetwo` 로 그려졌다. 이제:

- `line_flow` 의 줄 담기에서 `<br>` 은 자기 줄을 끝낸다. 줄높이만큼 키가 있어 `<br><br>` 의 빈 줄도 자리를 차지한다. 다음 줄은 다음 내용이 올 때 열린다 — 마지막 `<br>` 뒤, `<b>a<br></b>` 의 닫힘 뒤, 접혀 사라지는 공백 뒤엔 빈 줄이 안 생긴다.
- 크기 측정(shrink-to-fit·max-content 탐색·원자 인라인)은 `<br>` 으로 나뉜 줄 중 가장 넓은 것을 폭으로, 줄 높이의 합을 높이로 쓴다.
- `display: none`·`display: block`·float·absolute 인 `<br>` 은 줄을 바꾸는 `<br>` 이 아니다.

| 폴더 | 테스트 | PASS | 통과율 | `wpt-value-parser` |
|---|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 523 | 50.9% | 50.9% |
| `css/CSS2/box-display` | 120 | 91 | 75.8% | 75.8% |
| `css/CSS2/floats` | 132 | 30 | 22.7% | 23.5% |
| `css/CSS2/normal-flow` | 753 | 561 | 74.5% | 73.6% |
| 합계 | 2,033 | **1,205** | 59.3% | 59.0% |

새로 통과 7(`inline-replaced-width-001`·`006`·`width-percentage-001` 등), 새로 깨짐 1: `float-no-content-beside-001` — float 옆에 자리가 없는 글이 아래로 내려가야 하는데 테스트와 정답이 같은 잘못된 그림이라 맞던 것(정답의 `<br>` 이 이제 줄을 바꾼다). 아래 `wpt-floats` 에서 풀었다.

**실사이트 영향**: 크다. `<br>` 이 있는 곳마다 줄이 나뉘고 상자가 그만큼 높아진다(Chrome 쪽으로) — 코퍼스 비교에서 페이지 높이·요소 자리가 많이 움직일 것이다.

## float 를 서식 맥락 전체가 본다 — `wpt-floats` (2026-12-22, 클라우드 리눅스)

`css/CSS2/floats` 가 23% 에 머문 원인은 하나였다: **float 를 자기 부모 블록만 알았다.** 부모가 float 를 품을 만큼 커지고, 옆의 줄과 상자는 폭이 그대로라 float 위나 아래로 겹쳤다. 이제 float 는 블록 서식 맥락(BFC — 루트·float·absolute·`overflow` 가 `visible`/`clip` 아님·`flow-root`·표 칸·플렉스/그리드 항목)의 것이고 그 안의 모든 배치가 본다(`layout/floats.rs`):

1. **줄이 float 를 비켜 간다** — 줄마다 그 높이에서 float 사이에 남은 자리만큼만 담는다. 첫 단어도 안 들어가면 float 아래로 내려간다. 줄 가운데의 float 는 그 줄에 자리가 있으면 옆에, 없으면 줄 아래에 놓인다(인라인 요소 안의 float 도).
2. **자기 맥락을 만드는 상자·대체 요소도 비켜 간다** — `auto` 폭은 남은 자리를 채우고, 안 들어가거나 남은 자리가 아예 없으면(폭 100% float) 아래로(`block::layout_beside_floats`). 바깥 여백은 float 밑으로 들어갈 수 있다.
3. **float 가 부모를 벗어난다** — 맥락을 안 만드는 블록은 float 를 품지 않는다(CSS 2.1 §10.6.7). 그 float 는 다음 블록의 줄과 `clear` 에 닿는다. taffy 엔 float 가 없으니 float 가 새는 자식을 둔 블록도 옛 블록 경로로 간다(`floats::escape`).
4. **`clear`** 는 맥락의 모든 앞 float 를 보고, 위 테두리를 float 바닥에 맞춘다(자기 위 여백을 삼킴). float 자신의 `clear`, `<br clear>` 도.
5. **빈 상자를 통과하는 여백 겹침**(§8.3.1) — float 만 든 블록이 이제 높이 0 이라 위·아래 여백이 하나로 겹쳐야 한다(`block::through_margin`).
6. **그리는 순서** — float 가 있는 맥락은 CSS 2.1 부록 E 의 세 단계(블록 배경 → float → 인라인)로 그린다. 뒤 블록의 배경이 float 를 덮지 않는다. float 가 없는 맥락은 예전 트리 순서 그대로다. 히트 테스트도 같은 순서를 쓴다.

| 폴더 | 테스트 | PASS | FAIL | BLANK | TIMEOUT | 통과율 | `wpt-br` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 527 | 480 | 16 | 5 | 51.3% | 50.9% |
| `css/CSS2/box-display` | 120 | 91 | 29 | 0 | 0 | 75.8% | 75.8% |
| `css/CSS2/floats` | 132 | 87 | 45 | 0 | 0 | 65.9% | 22.7% |
| `css/CSS2/normal-flow` | 753 | 569 | 184 | 0 | 0 | 75.6% | 74.5% |
| 합계 | 2,033 | **1,274** | 738 | 16 | 5 | **62.7%** | 59.3% |

캔버스(#69·#72)가 들어간 main 과 합치고 `nowrap` 상자를 고치면(아래) **1,290**(63.5%, flexbox 542). 새로 통과 69, 새로 깨짐 0. 남은 float 45 중 16개는 표 칸(`<td>`)이 자식을 블록 흐름이 아니라 한 줄씩 쌓는 것이 원인이다(`floats-wrap-bfc-00*` — 테스트가 표 안에 있다). 아래 `wpt-table-cells`.

**레이아웃 캐시**: 흐름 자식의 기록(`reuse::Record`)에 그 자식이 물어본 가장 높은 자리와 남긴 float 가 붙는다. 앞의 float 가 닿지 않을 때만 지난 상자를 가져오고, 남긴 float 를 맥락에 되돌려 놓는다. float 가 구역을 넘나드는 페이지의 무작위 80 프레임이 전체 배치와 같은지 테스트로 지킨다.

**맥북에서 다시 잰 뒤**(clien·kowiki): 줄어드는 상자의 폭을 셀 때 float 는 `display` 와 상관없이 블록으로 잰다 — `<span>` float 의 `min-width` 를 안 세서, 그만큼 좁아진 상자 안에서 `nowrap` 글이 둘째 줄로 밀렸다. 접혀 사라지는 공백만 든 블록(`<div>\n</div>`)은 줄을 안 만든다(높이 0, main 은 한 줄 높이). 줄을 안 바꾸는 상자(`white-space: nowrap`·`pre` 를 **상자 자신이** 가짐)는 조각이 넘쳐도 줄을 안 나누고 float 아래로도 안 내려간다 — clien 긴 제목이 말머리 float 아래로, 뒤 공백이 또 한 줄로 밀렸다. Chrome 도 줄을 바꾸는 상자에서만 아래쪽 넓은 자리를 찾는다. flexbox `*-shrink` 10개가 새로 통과.

**absolute 상자의 폭**: float 안에 absolute 상자만 있으면 그 float 의 폭은 0 이다. 1패스는 absolute 상자를 부모 폭에 맞춰서 글이 글자마다 쪼개졌다 — 2패스가 포함 블록의 폭으로 다시 배치한다(`absolute::widen_squeezed`).

**안 하는 것**: 옆에 안 들어가 내려간 상자가 float 와의 여백 겹침을 끊는 것(`new-fc-separates-from-float-2`·`-3`), 높이가 다른 자리를 찾는 다시 배치는 두 겹까지만(`MAX_NESTED_RETRIES`), `shape-outside`, 세로 쓰기·rtl.

**기본 폴더 밖**(2026-12-22, 레이아웃에 닿는 폴더 14,133개를 main 과 비교): 새로 통과 112(글 안의 줄바꿈이 줄을 끝내게 한 뒤 `css-text` 등에서 7), 새로 깨짐 11. 처음에는 더 깨졌고 그것으로 찾은 것 — `contain: layout`/`paint`·`container-type`·다단(`columns`)도 서식 맥락을 만든다, `clear` 로 내려간 빈 상자와 겹친 여백은 부모 안에 남는다, `line-height: 0` 인 줄도 위아래 여백을 가른다. 남은 11개는 우리가 안 하는 기능이라 main 에서 우연히 맞던 것 8개(다단 나누기 `multicol-fill-balance-036`·`widows-orphans-021`, `margin-trim` `multicol-spanner-003`, 가로 `sticky` `position-sticky-margins-003`·`left-002`·`-003`·`right-002`·`-003`), 둘 다 흰 그림이라 BLANK 가 된 것 1개(`max-content-with-float-scrollable-descendant` — 높이 0 이 맞다), 혼자 돌리면 통과하는 오락가락 2개(`fieldset-element-001`·`text-overflow-ellipsis-textarea-with-caret`)다.

**실사이트 영향**: 이번 묶음 중 가장 크다. 정보 상자·그림을 float 로 둔 본문(위키류), 옛 2단 배치(본문 `overflow: hidden` + float 사이드바), clearfix 없이 float 만 든 목록에서 줄바꿈·상자 폭·페이지 높이가 달라진다(Chrome 쪽으로). clearfix 없이 float 가 새는 페이지는 부모 높이가 줄어 뒤 내용이 올라온다 — Chrome 도 그렇다.

## 표 칸도 블록 흐름 — `wpt-table-cells` (2026-12-22, 클라우드 리눅스)

`floats-wrap-bfc-00*` 를 보다 찾았다: **표 칸이 자식을 하나씩 따로 쌓았다.** `<td>글 <b>굵게</b> 글</td>` 이 세 줄이었고 칸 안의 float 는 세로로 쌓였다. 칸은 자기 서식 맥락이 있는 블록 상자(CSS 2.1 §17.5.3)라, 이제 열이 정한 폭에서 inline-block 과 같은 내용 배치(인라인 줄·블록 흐름·플렉스·float)를 쓴다(`table::layout_table_cell` → `inline::layout_flex_item_at_width`). `position: relative` 인 칸도 이제 옮겨진다.

칸 안의 글이 이제 `text-align` 을 따르므로 `<th>` 의 기본 가운데 정렬도 브라우저처럼 고쳤다: 표에서 물려받은 정렬이 있으면 그것을 쓴다(`table { text-align: left }` 인 위키 정보 상자). 기본 폴더 밖 14,133개는 main 보다 새로 통과 138, 새로 깨짐 9(위 `wpt-floats` 절에서 오락가락을 뺀 것).

같이 고친 것: **꽉 찬 줄 뒤의 공백 하나가 빈 줄을 만들었다**(`<b 폭 100%></b> </div>`). 줄 끝의 접히는 공백은 매달린다(CSS Text 3 §4.1.2) — 새 줄을 열지 않는다.

| 폴더 | 테스트 | PASS | FAIL | BLANK | TIMEOUT | 통과율 | `wpt-floats` |
|---|---:|---:|---:|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 528 | 479 | 16 | 5 | 51.4% | 51.3% |
| `css/CSS2/box-display` | 120 | 95 | 25 | 0 | 0 | 79.2% | 75.8% |
| `css/CSS2/floats` | 132 | 97 | 35 | 0 | 0 | 73.5% | 65.9% |
| `css/CSS2/normal-flow` | 753 | 569 | 184 | 0 | 0 | 75.6% | 75.6% |
| 합계 | 2,033 | **1,289** | 723 | 16 | 5 | **63.4%** | 62.7% |

캔버스가 들어간 main 과 합치고 `nowrap` 상자를 고치면 **1,305**(64.2%). 새로 통과 15, 새로 깨짐 0. 표 자체(칸 병합의 세로 쪽·`<caption>`·`auto` 폭 표의 줄여 맞춤·칸의 `vertical-align`)는 그대로다.

**실사이트 영향**: 글과 링크가 섞인 칸이 있는 표(위키 정보 상자·navbox, 옛 표 배치 페이지)가 줄 수만큼 낮아진다(Chrome 쪽으로).

## testharness 테스트 — `canvas-shapes` (2026-12-22, 클라우드 리눅스)

캔버스 테스트(`html/canvas/element`)는 대부분 reftest 가 아니라 스크립트가 픽셀을 읽어 스스로 판정하는 testharness 테스트다. 러너를 하나 더 둔다: `crates/mb-agent/examples/wpt_testharness.rs`(서버는 reftest 러너와 같은 것 — `wpt_support/server.rs`).

```sh
scripts/wpt-canvas.sh fetch              # 같은 체크아웃에 캔버스 폴더를 더함
scripts/wpt-canvas.sh run <라벨> [폴더…]
scripts/wpt-canvas.sh update <라벨>      # → scripts/wpt-canvas-expectations.tsv
```

- `testharnessreport.js` 자리에 결과를 콘솔로 찍는 것을 넣고 그 줄을 읽는다. 파일 하나는 그 안의 테스트가 **전부** 맞아야 통과.
- 1,142개, 클라우드에서 약 2분. `run` 의 종료 코드·`+`/`-` 표시는 reftest 러너와 같다.

| 폴더 | 테스트 | 통과 | main `bf24551` |
|---|---:|---:|---:|
| `(맨 위)` | 5 | 3 | 3 |
| `canvas-context` | 11 | 11 | 7 |
| `canvas-host` | 52 | 50 | 33 |
| `color-type` | 27 | 0 | 0 |
| `compositing` | 98 | 56 | 26 |
| `conformance-requirements` | 4 | 3 | 3 |
| `drawing-images-to-the-canvas` | 38 | 6 | 0 |
| `drawing-rectangles-to-the-canvas` | 32 | 30 | 10 |
| `fill-and-stroke-styles` | 268 | 198 | 9 |
| `filters` | 12 | 1 | 1 |
| `global-linear-hdr-headroom` | 5 | 0 | 0 |
| `layers` | 20 | 4 | 4 |
| `line-styles` | 33 | 33 | 9 |
| `path-objects` | 213 | 210 | 3 |
| `pixel-manipulation` | 72 | 39 | 26 |
| `reset` | 29 | 29 | 28 |
| `shadows` | 59 | 25 | 7 |
| `text` | 110 | 25 | 18 |
| `the-canvas-state` | 23 | 23 | 18 |
| `transformations` | 22 | 22 | 0 |
| `video` | 1 | 1 | 1 |
| `wide-gamut-canvas` | 8 | 0 | 0 |
| 합계 | 1,142 | **769** (67.3%) | 206 (18.0%) |

캔버스가 도형·경로를 그리면서 reftest 도 6개가 새로 통과했다(`canvas-contain-size`·`percentage-heights-014`·`020`·`024`·`relayout-intrinsic-block-size`·`canvas-paint-order`), 새로 깨짐 0 — 1,205 → **1,211**.

그림·픽셀 다음(`canvas-images`): **843**(73.8%), 새로 깨짐 0. `drawing-images-to-the-canvas` 38개 중 많은 수가 `fetch().blob()` + `createImageBitmap` 으로 그림을 받는데 둘 다 엔진에 없어 그리기까지 못 간다 — 둘을 `<img>` 로 바꿔 끼운 시험 실행에선 `compositing` 98/98, `drawing-images` 31/38 이었다(남은 것은 `OffscreenCanvas`·`DOMException`).

글자·그림자 다음(`canvas-text`): **907**(79.4%). `shadows` 59/59. `text` 는 51/110 — 남은 것은 시험 글꼴(`CanvasTest`·Ahem)을 이름으로 골라야 하는 것(그때 엔진은 DOM 에서도 글꼴 이름을 안 봤다)과 `shapeText` 시안. reftest 는 새로 깨짐 0. 캔버스에서 새로 깨짐 1: `2d.text.measure.fontBoundingBox.ahem` — 폭·높이를 0.8em 으로 지어내던 때 Ahem 의 0.8em 과 우연히 맞던 것.

남은 실패가 몰린 곳: 이름 있는 글꼴, `layers`·`filters`·넓은 색역(안 함), 엔진에 `DOMException` 이 없어 못 맞추는 `assert_throws_dom`, `color-mix()`·상대 색(CSS 색 파서).

## iframe 의 크기 — `wpt-iframe` (2026-12-22, 클라우드 리눅스)

크기 없는 `<iframe>` 이 0×0 이었다. 이제 300×150, 비율 없는 대체 요소로 잰다(인라인·블록·플렉스·absolute 모두 `<img>` 와 같은 길). 문서를 불러오는 일은 [iframe.md](iframe.md).

| 폴더 | 테스트 | PASS | 통과율 | `wpt-br` |
|---|---:|---:|---:|---:|
| `css/css-flexbox` | 1,028 | 525 | 51.1% | 50.9% |
| `css/CSS2/box-display` | 120 | 91 | 75.8% | 75.8% |
| `css/CSS2/floats` | 132 | 30 | 22.7% | 22.7% |
| `css/CSS2/normal-flow` | 753 | 570 | 75.7% | 74.5% |
| 합계 | 2,033 | **1,216** | 59.8% | 59.3% |

새로 통과 11(`flexbox-basic-iframe-*` 2, `*-replaced-height-004`·`005`·`007` 9), 새로 깨짐 0.

캔버스가 들어온 main(1,211)에 합친 뒤(`iframe-9`): **1,222**, 새로 깨짐 0. float·표 칸이 들어온 main(1,305)에 합친 뒤(`iframe-10`): **1,316**, 새로 깨짐 0.

## 글자 0.1em — `font-baseline` (2026-12-23, 클라우드 리눅스)

모든 글자가 0.1em(줄 높이가 1보다 작으면 더) 낮던 것을 고쳤다([font-family.md](font-family.md) 2단계). 시험과 정답의 글자가 같이 올라가서 이것만으로는 숫자가 거의 안 오른다. 글꼴 이름을 켜는 4단계에서 드러난다(−19 가 +28 이 되는 데 드는 두 고침 중 하나).

**1,325**, 새로 통과 9: `anonymous-block`, `anonymous-flex-item-001`–`006`, `flexbox-baseline-single-item-001b`, `flexbox_quirks_body`. 새로 깨짐 0. 모두 flex 상자에 태그 없이 바로 든 글자를 보통 글자와 견주는 것이다. 바로 든 글자의 상자가 글자 크기 하나에서 글자 줄 높이가 되어 둘이 같은 자리에 온다.

남은 것: 바로 든 글자의 상자는 줄 높이 전체가 아니라 글자 줄(글자 크기의 1.2배) 높이다. 줄 높이로 잡으면 한두 개 더 통과하지만 #86 리뷰에서 배치가 어긋나는 경우가 이어져 따로 한다([gotchas/layout.md](gotchas/layout.md)).

## 글꼴 이름 — `font-names` (2026-12-23, 클라우드 리눅스)

`font-family` 의 이름대로 글꼴을 고른다([font-family.md](font-family.md) 4단계). 전에는 이름을 버려서 Ahem 을 부르는 시험이 기본 글꼴로 그려졌다.

**1,354**(66.6%), 새로 통과 30: `CSS2/normal-flow` 24, `css-flexbox` 4, `CSS2/box-display` 2. 새로 깨짐 1: `max-width-105` — 네모와 클립의 반올림이 달라 빨간 줄이 1px 남는다. 글꼴과 상관없는 것이 이제 드러난 것이다([font-family.md](font-family.md) "남은 하나").

캔버스 시험(`wpt-canvas.sh`)은 그대로다: `text` 51/110. 시험 글꼴이 `<style>` 안의 `@font-face` 라 아직 안 받는다(5단계). 기대 결과보다 2개 적은 것(`2d.pattern.image.zeroheight`·`zerowidth`)은 이 고침 전의 main(`4fec2f7`)에서도 같다.

## 글꼴 파일 — `font-fetch` (2026-12-23, 클라우드 리눅스)

`<style>` 안의 `@font-face` 도 받는다([font-family.md](font-family.md) 5단계). reftest 는 1,354 그대로다(시험 글꼴이 거의 다 링크된 시트에 있다).

캔버스는 907 → **933**(81.7%), 모두 `text`(51 → 77/110)이고 새로 깨짐 0. 위의 2개(`2d.pattern.image.zeroheight`·`zerowidth`)는 이 기계에서 전처럼 실패해서 931 로 나온다. 기대 결과에는 PASS 로 둔다.

## 줄 앞뒤 공백을 뺀 폭 — `wpt-shrink` (2026-12-22, 클라우드 리눅스)

내용에 맞춰 줄어드는 상자(float·absolute·inline-block·`fit-content`·플렉스와 그리드 아이템·표 칸)가 **그리면 사라질 공백까지 폭에 셌다**. `<div style="position:absolute"> <img> </div>` 는 그림보다 한 칸(16px 글꼴에서 약 10px) 넓었고, `foo <b> bar</b>` 의 겹친 공백도 두 번 셌다. 줄을 놓는 쪽(`line_flow::Packer`)은 이미 지우고 있었으니, 재는 쪽(`inline::MeasuredLines`)이 같은 규칙을 따르게 했다. taffy 의 max-content 탐색도 놓인 상자들의 폭 대신 이것을 쓴다. 플렉스·그리드 바로 안의 글(`<a style="display:flex"> 글 </a>`)은 앞 공백만큼 밀려 그려지기도 했다.

상자가 딱 맞게 줄어서 생기는 일 둘을 같이 고쳤다: `nowrap` 글은 끝의 공백까지 들어갈 자리가 없으면 줄을 바꿨고(공백은 매달린다, CSS Text 3 §4.1.2), 그런 상자를 품은 인라인의 높이는 글을 공백째로 재서 두 줄로 봤다.

1,354 → **1,427**(70.2%). 새로 통과 76(가장 긴 낱말을 아이템의 최소 폭으로 두어 통과한 `flexbox_flex-0-*` 9개와 `flex-minimum-width-flex-items-*` 12개 포함). 새로 깨짐 3: `flexbox-safe-overflow-position-006` 은 `translate` 속성이 없어서 깨진다(넘치는 아이템을 끝에 맞추지 않던 버그 덕에 통과했었다). `anonymous-flex-item-001`·`-003` 은 `spanRemove.remove()` 처럼 `id` 를 전역 이름으로 부르는데 그 기능이 없어 스크립트가 멈추고, 남은 빈 `<span>` 이 두 글을 가른다. 그때 공백은 안 그려지는 것이 맞고, 전에는 공백을 세는 버그 덕에 우연히 통과했다. `getElementById` 로 바꾸면 통과한다. 기본 폴더 밖 `css/css-sizing` 618개는 241 → 286, 새로 통과 45(`canvas-intrinsic-dynamic`·`whitespace-and-break`·`intrinsic-percent-replaced-*` 등), 새로 깨짐 0.

줄보다 넓은 낱말을 쪼개던 것도 멈췄다(`overflow-wrap: normal` — `overflow-wrap`·`word-break` 로 허락한 데와 `<textarea>`·`contenteditable` 만 쪼갠다). 상자가 딱 맞아지자 "이 상자 안에서는 안 쪼갠다"를 상자 종류마다 가려야 했고, 리뷰마다 빠진 종류가 하나씩 나왔다. 대신 표의 열과 `1fr` 열이 가장 긴 낱말을 담고, 그럴 자리가 없는 표는 넓어진다. 이것으로 새로 통과한 것이 `max-width-106`·`replaced-intrinsic-002`·`table-flex-item-min-width-001`·`float-table-align-left-quirk`.

**실사이트 영향**: 소스에 줄바꿈이 있는 버튼·메뉴·탭·표 칸이 한두 칸씩 좁아진다(Chrome 쪽으로). 폭이 모자라 다음 줄로 넘어가던 메뉴가 한 줄에 들어가기도 한다. 좁은 칸의 긴 영어 낱말·URL 은 쪼개지는 대신 칸 밖으로 나가고, 좁은 화면의 표는 옆으로 넘친다(둘 다 Chrome 과 같음).

남은 것: 줄어든 상자 안의 그리드·표가 안쪽 공백을 아직 세는 것(main 과 같음), 음수 `text-indent` 와 음수 여백으로 끝나는 줄(Chrome 상자는 그만큼 더 좁다 — 일부러 넓게 둔다, [gotchas/layout.md](gotchas/layout.md)).

## 옛 배치의 맞춤 말 (2026-12-26, 클라우드 리눅스)

taffy 가 못 맡는 서브트리를 배치하는 `flex.rs` 가 `justify-content` 의 `end`·`right`·`space-around`·`space-evenly`, `align-items`·`align-self` 의 `start`·`end`·`self-*`·`baseline` 을 읽지 않았고, `*-reverse` 를 앞에서부터 놓았다. clien 의 오른쪽 위 설정 버튼이 `justify-content: end` 인 36px 칸에서 오른쪽으로 넘쳐 화면 밖에 있던 것이 이것이다. 주축의 `auto` 여백도 옛 배치에서는 자리를 받지 못했다. taffy 쪽에서는 세로 상자의 늘어나지 않는 잎이 상자 폭을 다 차지해서 가운데 맞춘 글이 왼쪽에 놓였다. taffy 쪽도 `right`·`self-*` 를 읽지 않았고, 거꾸로 가는 상자에서 `start`·`end` 를 `flex-start`·`flex-end` 로 다뤘다.

1,427 → **1,473**(72.5%). 새로 통과 48. 그중 15개(`flex-minimum-height-flex-items-*`·`flexbox-min-height-auto-*`)는 옛 배치의 세로 아이템이 내용보다 낮게 줄지 않아서다. 새로 깨짐 2: `flexbox-safe-overflow-position-003`·`-004` 는 `safe` 를 읽지 않아서 깨진다(거꾸로 가는 상자를 앞에서부터 놓던 버그 덕에 통과했다).

남은 것: `safe`·`unsafe`, 옛 배치의 `baseline`(앞에 맞춤).

## 표의 줄이 제 상자를 가짐 (2027-01-02, 클라우드 리눅스)

`tr`·`thead`·`tbody`·`tfoot` 에 상자가 없어서 준 배경이 안 그려졌다(맥 측정에서 줄무늬 표가 하얗게 나와 찾음). 줄과 묶음을 칸을 품은 상자로 만들었다([gotchas/layout.md](gotchas/layout.md)).

1,473 → **1,483**(72.9%). 새로 통과 10: `box-display/display-008`·`-009`, `normal-flow/width-applies-to-001`–`004`, `max-width-applies-to-001`–`004`. 새로 깨짐 0.

## 못 한 것·알아 둘 것

- **기기마다 숫자가 다를 수 있다.** 출발선은 클라우드 리눅스(시스템 글꼴이 MacBook 과 다름)에서 잰 것이다. 테스트와 정답을 같은 기계에서 그리니 판정 영향은 작겠지만, MacBook 에서 처음 돌리면 `~`/`+`/`-` 가 조금 나올 수 있다 — 그러면 MacBook 에서 `update` 로 다시 잡는다.
- WPT 하네스가 쏘는 `TestRendered` 이벤트를 안 쏜다. 그걸 기다리는 테스트는 TIMEOUT 이 된다(출발선에선 0개 확인 — 시간초과 43개 중 이 이벤트를 쓰는 파일 없음).
- `reftest-wait` 뒤 "대기 중인 페인트" 기다림은 settle 로 근사했다.
- 코퍼스 회귀 확인(`scripts/verify.sh … --corpus`)은 캐시가 MacBook 에만 있어 못 돌렸다. 파서 변경이 실사이트에 닿는 곳은 doctype 이 있는데 `<html>` 이 없는 페이지(드묾)와 XHTML 응답뿐이다.
- 클라우드에선 `inline_lines` 테스트 4개(`mb-page` 1·`mb-render` 3)가 이 변경 없이도 실패한다(글꼴 환경). 나머지 1,810개는 통과.

## 다음

**결정(2026-12-26, 사용자)** — 통과율 목표: 지금 묶음(기본 폴더 넷, 2,033개)에서 1차 **80%**(1,627개), 2차 **90%**(1,830개). 정할 때 main 은 1,354개(66.6%)였다.

차수 문서(`docs/compat-roundN.md`)에 폴더별 통과율을 한 줄씩 남긴다 — "flexbox 33% → 40%" 같은 숫자가 코퍼스 지표 옆에 선다. 실사이트 화면을 Chromium 과 상자 좌표로 비교하는 쪽(조사의 C안)은 이 숫자가 올라온 뒤.
