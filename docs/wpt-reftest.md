# WPT reftest 러너 — 화면이 맞게 그려졌나를 숫자로

> 상태: **0단계(엔진 수리)·1단계(러너)·출발선 완료(2026-12-19, 라벨 `wpt-base`)**. 기대 결과의 현재 라벨은 **`wpt-onload`**(34.6% — 아래 "`<body onload>` 고침"). 근거는 메인 세션의 조사(2026-12-19, "화면 완성도 테스트 방안")와 그 시험 러너 — 테스트는 새로 쓰지 않고 [WPT](https://github.com/web-platform-tests/wpt) reftest 를 가져다 쓰고, 우리는 돌리는 작은 러너만 만든다(Servo·Ladybird·Blitz 와 같은 길).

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

## 못 한 것·알아 둘 것

- **기기마다 숫자가 다를 수 있다.** 출발선은 클라우드 리눅스(시스템 글꼴이 MacBook 과 다름)에서 잰 것이다. 테스트와 정답을 같은 기계에서 그리니 판정 영향은 작겠지만, MacBook 에서 처음 돌리면 `~`/`+`/`-` 가 조금 나올 수 있다 — 그러면 MacBook 에서 `update` 로 다시 잡는다.
- WPT 하네스가 쏘는 `TestRendered` 이벤트를 안 쏜다. 그걸 기다리는 테스트는 TIMEOUT 이 된다(출발선에선 0개 확인 — 시간초과 43개 중 이 이벤트를 쓰는 파일 없음).
- `reftest-wait` 뒤 "대기 중인 페인트" 기다림은 settle 로 근사했다.
- 코퍼스 회귀 확인(`scripts/verify.sh … --corpus`)은 캐시가 MacBook 에만 있어 못 돌렸다. 파서 변경이 실사이트에 닿는 곳은 doctype 이 있는데 `<html>` 이 없는 페이지(드묾)와 XHTML 응답뿐이다.
- 클라우드에선 `inline_lines` 테스트 4개(`mb-page` 1·`mb-render` 3)가 이 변경 없이도 실패한다(글꼴 환경). 나머지 1,810개는 통과.

## 다음

차수 문서(`docs/compat-roundN.md`)에 폴더별 통과율을 한 줄씩 남긴다 — "flexbox 33% → 40%" 같은 숫자가 코퍼스 지표 옆에 선다. 실사이트 화면을 Chromium 과 상자 좌표로 비교하는 쪽(조사의 C안)은 이 숫자가 올라온 뒤.
