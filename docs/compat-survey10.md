# 10차 조사 — 커뮤니티·동영상·지도 사이트는 어디서 막히나

> 상태: **측정 끝 (`s10-0`, 2026-12-21, 맥북, main ddeef0b)** — 결과·원인별 묶음·고칠 순서 제안은 아래. 도구는 PR #53. 이번 일은 조사만 했다 — 고치는 작업은 사용자가 순서를 정한 뒤.

사용자가 직접 열어 보니 네이버 블로그·유튜브 같은 곳은 "아예 안 된다"(2026-12-21). 3차 코퍼스 25곳은 포털·뉴스·문서 위주라 커뮤니티·동영상·지도가 없다. 이 사이트들은 콘솔 에러 없이 막히는 경우가 많다 — 플레이어가 `MediaSource`·`canPlayType` 을 물어보고 "지원하지 않는 브라우저" 를 띄우거나, 지도가 WebGL 컨텍스트를 못 얻어 아무것도 안 그리거나, 블로그가 글을 `<iframe>` 안에 넣는다. 그래서 콘솔 분류(`compat-js-apis.tsv`)에 더해 **페이지 스크립트가 어떤 API 를 부르는지**와 **최종 문서에 어떤 요소가 있는지**를 같이 모은다.

## 사이트 (19곳, [`scripts/compat-sites-survey10.tsv`](../scripts/compat-sites-survey10.tsv))

| 묶음 | 이름 | 첫 화면 |
|---|---|---|
| 커뮤니티 | naverblog-home · naverblog | 블로그 홈, 공개 블로그 하나 |
| | instagram · threads · x | 공개 프로필(로그인 없이 보이는 만큼) |
| | dcinside | 갤러리 글 목록 |
| | reddit | 서브레딧(새 reddit — 웹 컴포넌트) |
| | fmkorea · theqoo · ruliweb · clien | 첫 화면 / 인기글 |
| 동영상 | youtube · youtube-watch | 홈, 동영상 한 편 |
| | chzzk · twitch · soop | 홈 |
| 지도 | navermap · kakaomap · googlemaps | 첫 화면 |

로그인이 필요한 화면은 범위 밖. 로그인 벽이 뜨면 그것 자체가 결과다("로그인 벽").

## 모으는 것

사이트마다 아래를 본다. 앞의 셋은 기존 `compat_probe` 열이고, 넷째·다섯째가 이번에 더한 것이다.

1. **불러오기** — `recorded.tsv` 의 robots 판정·HTTP 코드, `result`(`ok`/`ok*`/`blocked`/`nav-fail`/`settle-timeout`/`timeout`/`panic`), `final_url`(로그인·동의 화면으로 보냈나), `offline_miss`·`miss_kinds`, `non_get_refused`(조사 캐시는 GET 만 보낸다 — POST 로 데이터를 받는 사이트는 그 때문에 덜 그려질 수 있다. 이 수가 크면 판정에 적는다).
2. **JS** — `js_classic`·`js_module`·`js_dynamic`(돈 것/끝난 것), `js_first_err6`·`js_first_err6_src`·`js_api_any6`, `uncaught.tsv` 앞 몇 줄.
3. **화면·관찰** — `elements`·`viewport_elements`·`text_blocks`·`document_height`·`dom_nodes6`·`undef_ce`, `mb-mcp --preview` 스크린샷 한 장(로컬에만), 한 줄 판정: **빈 화면 / 껍데기만 / 일부 / 대체로 됨 / 로그인 벽 / 차단**.
4. **스크립트가 부르는 API** (`apis10.txt`, 열 `api_refs10`·`scripts_scanned10`) — 캐시가 그 페이지에 내준 스크립트(외부·모듈·동적)와 문서(인라인 스크립트)에서 API 이름을 문자열로 센다. "코드에 이름이 있다" 이지 "실행됐다" 가 아니다(번들에는 안 쓰는 길도 있다). `api_refs10` 은 그중 엔진에 없거나 껍데기뿐인 것.
5. **요소** (`tags10.txt`, 열 `tag_video10`·`tag_audio10`·`tag_canvas10`·`tag_iframe10`·`tag_embed10`·`iframe_hosts10`·`shadow_hosts10`) — 최종 문서(섀도 트리 포함, `<template>` 내용 제외)의 미디어·캔버스·프레임 수와 iframe 이 가리키는 호스트.

### 엔진이 가진 것 (2a31ced 기준 — `platform_refs.rs` 의 표와 같이 고친다)

| API | 엔진 | 메모 |
|---|---|---|
| `MediaSource` | 없음 | 유튜브·치지직·트위치 플레이어의 바탕 |
| `canPlayType` | 껍데기 | 늘 `""` — "이 형식 못 틂" |
| `requestVideoFrameCallback`, `RTCPeerConnection` | 없음 | |
| WebGL (`getContext("webgl")` 등) | 없음 | `getContext` 가 `null` |
| 2D 캔버스 | 일부 | 도형·경로·그라데이션·클립·그림·패턴·픽셀 읽기와 쓰기·글자·그림자(2026-12-22). `filter`·`OffscreenCanvas`·`createImageBitmap` 은 없음 |
| `OffscreenCanvas`, `createImageBitmap` | 없음 | |
| `Worker`/`SharedWorker`, `serviceWorker` | 없음 | |
| `WebAssembly` | 없음 | QuickJS 에 없음 |
| `indexedDB` | 없음 | 6차 D10 에서 따로 셈 |
| `WebSocket` | 껍데기 | 만들 수는 있고 열리지 않음 |
| `EventSource`, `MessageChannel`, `BroadcastChannel` | 없음 | |
| `crypto.subtle`, `navigator.userAgentData`, `requestIdleCallback` | 없음 | |
| iframe 문서 (`contentWindow`·`contentDocument`) | 없음 | iframe 은 빈 대체 상자 → 2026-12-22 같은 출처는 불러와 그린다([iframe.md](iframe.md)) |
| `customElements`, `attachShadow` | 있음 | 4차 2c·6차 |
| `IntersectionObserver`, `ResizeObserver` | 있음 | 최소 |
| 스트림 `getReader` | 일부 | |
| `Intl` | 일부 | en-US 만(7차 4h) |

## 어떻게 재나 (맥북)

조사 캐시·결과는 3차 코퍼스와 따로 둔다(동결된 `compat-cache/net` 은 건드리지 않는다). 모두 git-ignored `compat-cache/survey10/`.

```sh
export COMPAT_SITES=$PWD/scripts/compat-sites-survey10.tsv
export COMPAT_CORPUS_DIR=$PWD/compat-cache/survey10/corpus
export MB_NET_CACHE=$PWD/compat-cache/survey10/net
scripts/compat-corpus.sh record          # 사이트마다 한 번, robots 따름, 2초 간격
scripts/compat-corpus.sh run s10-0       # 오프라인 재생 → corpus-report.tsv + 사이트별 apis10.txt·tags10.txt
MB_NET_CACHE_OFFLINE=1 ./target/release/mb-mcp --start-url URL --preview compat-cache/survey10/png/NAME.png
```

robots.txt 가 막은 사이트는 `skipped` 로 남고 측정하지 않는다(우회하지 않음). 그런 곳을 볼지는 사용자가 정한다 — 사용자가 직접 셸로 한 번 열어 본 결과(눈으로 본 것 + 터미널 로그)만 적는다.

**저작권·예의**: 실사이트 HTML/JS/스크린샷은 `compat-cache/` 에만. 이 문서에는 측정치와 API 이름·짧은 판정만 적는다.

## TL;DR

- 19곳 중 **대체로 되는 곳은 3곳**(dcinside·fmkorea·clien). 일부 3곳(ruliweb·soop·kakaomap), 껍데기·빈 화면 9곳, 사이트가 막은 곳 4곳(robots 3·403 1).
- 동영상·지도의 첫 에러는 **영상·WebGL 자체가 아니라 작은 빠진 API** 다: `performance.timing`(youtube·youtube-watch·chzzk·twitch), `MessageChannel`(youtube 둘), `Path2D`(twitch), `XPathResult`(googlemaps), `WebGLRenderingContext` 이름(kakaomap), `document.write`(ruliweb·kakaomap), `document.scripts`(ruliweb), `classList.replace`(dcinside). 각각 하루 안쪽이고, 막혀 있던 스크립트가 어디까지 더 가는지 다음 측정에서 보인다.
- **네이버 블로그는 본문이 `<iframe>` 안**에 있다. 엔진은 iframe 문서를 불러오지도 그리지도 않는다 — 큰 일(L).
- **instagram·threads 는 에러 없이 빈 화면**이다. 스크립트 6개는 다 끝났다. 이 자료로는 원인을 모른다 → 작은 진단부터.
- 실제 재생(`MediaSource`·코덱)과 지도 그리기(WebGL·2D 캔버스 그리기)는 모든 동영상·지도 사이트가 이름을 부르지만 가장 큰 일이다. 에이전트 브라우저([concept.md](concept.md))에는 재생보다 제목·목록·버튼이 먼저라, 순서는 뒤로 둔다.

## 결과 (`s10-0`)

녹화 15곳(robots `Disallow: /` 로 naverblog-home·x·reddit 은 방문 안 함). 로그인·동의 화면으로 넘어간 곳은 없다. 수치는 오프라인 재생 기준.

| 사이트 | HTTP | result | 요소(전체/화면) | 글 | 판정 | 첫 에러 |
|---|---|---|---|---:|---|---|
| naverblog | 302 | ok | 0 / 0 | 0 | 빈 화면 | — (본문이 iframe) |
| instagram | 200 | ok | 0 / 0 | 0 | 껍데기만(로고) | — |
| threads | 200 | ok | 0 / 0 | 0 | 빈 화면 | — |
| dcinside | 200 | ok* | 239 / 70 | 457 | 대체로 됨 | `classList.replace` 없음 |
| fmkorea | 200 | settle-timeout | 209 / 83 | 138 | 대체로 됨(메뉴 글자 거의 안 보임) | 페이지 쪽 `length` of undefined |
| theqoo | 403 | blocked | — | — | 차단 | — |
| ruliweb | 200 | ok | 741 / 114 | 610 | 일부(머리글 겹침, 큰 빈칸) | `document.write` 없음, `document.scripts` 없음 |
| clien | 200 | ok* | 386 / 150 | 154 | 대체로 됨 | — |
| youtube | 200 | ok | 0 / 0 | 0 | 껍데기만(회색 자리표시) | `performance.timing` 없음 → `webcomponents-sd.js` 에서 `prototype` of undefined → `MessageChannel` 없음 |
| youtube-watch | 200 | settle-timeout | 1 / 1 | 0 | 껍데기만 | youtube 와 같음 + 플레이어 `createElement` 안 에러 |
| chzzk | 200 | ok | 2 / 2 | 4 | 껍데기만("잠시 후 다시 시도") | `performance.timing` 없음 |
| twitch | 200 | ok | 0 / 0 | 0 | 껍데기만 | `Path2D` 없음, `performance.timing` 없음 |
| soop | 301 | ok* | 42 / 41 | 31 | 일부(재생 기준) | — |
| navermap | 301 | ok* | 4 / 4 | 4 | 껍데기만("일시적인 서비스 오류") | `maps3-gl.js` not a function, 캡차 스크립트의 NUL 바이트 |
| kakaomap | 200 | ok | 35 / 35 | 31 | 일부(검색창·버튼, 지도 없음) | `sdk.js` not a function, `document.write`, `WebGLRenderingContext` 없음 |
| googlemaps | 200 | ok | 10 / 10 | 0 | 껍데기만(지도 없음, 아이콘이 한자로) | `XPathResult` 없음 |

요소: youtube-watch 에 `<video>` 1, googlemaps 에 `<canvas>` 4, naverblog 의 iframe 1개가 `blog.naver.com`(본문). 커뮤니티의 iframe 은 대부분 광고.

`api_refs10`(코드에 이름이 있다 — 실행됐다는 뜻은 아님): 동영상·지도 7곳 모두 `MediaSource`, 지도 셋과 youtube·chzzk 은 WebGL, 거의 모든 곳이 `MessageChannel`·`requestIdleCallback`·`crypto.subtle`·`userAgentData`·`serviceWorker`·iframe 문서.

**읽을 때 주의**
- soop 은 재생에서 요청 10개가 캐시에 없어 녹화(요소 570·글 308)보다 나쁘다.
- chzzk(2)·navermap(6)은 조사 캐시가 보내지 않은 POST 등 요청이 있다. 오류 안내가 그 때문일 수 있다.
- naverblog 는 `naver_diary` 가 `naverofficial` 로 넘어갔다(목록과 다른 블로그). 판정에는 상관없다 — 본문 iframe 구조는 같다.
- 분류기는 위 빠진 API 에러들을 `page-bug` 로 셌다(`compat-js-apis.tsv` 에 없는 이름). 이 문서의 "첫 에러" 는 엔진 코드를 보고 다시 판정한 것이다(아래 근거).

## 원인별 묶음

노력: S 하루 이내 · M 며칠 · L 한 주+ · XL 그 이상.

| # | 원인 | 막는 곳 | 엔진 지금 | 노력 |
|---|---|---|---|---|
| A1 | `performance.timing` 객체 없음 | youtube·youtube-watch·chzzk·twitch (첫 에러) | 이름표만 `measure()` 용으로 있음(`performance_boot.js` `TIMING_NAMES`), 객체 없음 | S |
| A2 | `MessageChannel` 없음 | youtube·youtube-watch (거의 모든 곳이 이름을 부름) | 없음 | S |
| A3 | `classList.replace` 없음 | dcinside | `add`·`remove`·`toggle`·`contains` 만 | S |
| A4 | `document.scripts` 없음 | ruliweb | 없음 | S |
| A5 | `Path2D`, `WebGLRenderingContext` 이름, `XPathResult` 없음 | twitch · kakaomap · googlemaps | 없음 (`getContext("webgl")` 은 `null`) | S (껍데기 정의) · `document.evaluate` 실제 XPath 는 M |
| A6 | `document.write` 없음 | ruliweb·kakaomap (광고·SDK 가 스크립트를 꽂음) | 없음 | M (로드 뒤 쓰기는 S, 파서 도중 쓰기가 어려움) |
| B | iframe 문서를 불러오지·그리지 않음 | **naverblog 본문**, 광고·임베드 | 빈 대체 상자 | L (문서·스타일·레이아웃·JS 영역·클릭이 따로) |
| C | 빈 화면인데 에러 없음 | instagram·threads | — | 진단 S → 원인에 따라 |
| D | 2D 캔버스가 아무것도 안 그림 | googlemaps(캔버스 4), soop, 플레이어 UI | 상태만 들고 그림 없음 | L |
| E | WebGL | navermap·kakaomap·googlemaps·chzzk | 없음 | XL |
| F | 영상 재생(`MediaSource`·코덱·디코드) | 동영상 전부 | 없음, `canPlayType` 늘 `""` | XL |
| G | 레이아웃 | fmkorea 메뉴 글자, ruliweb 머리글 겹침 | — | 사이트마다 따로 볼 일 |
| — | 사이트가 막음 | x·reddit·naverblog-home(robots), theqoo(403) | 엔진 밖 | 조사 대상 아님 |

A 묶음의 근거(main ddeef0b): `performance_boot.js` 에 `timing` 속성이 없고, `dom_bootstrap.js` 의 `classList` 는 네 메서드뿐, `document.write`·`document.scripts`·`MessageChannel`·`Path2D`·`XPathResult`·`WebGLRenderingContext` 는 `crates/mb-page/src/js` 어디에도 정의가 없다.

A 를 고쳐도 youtube 가 다 그려진다는 보장은 없다. 첫 에러 뒤에 무엇이 오는지는 고친 뒤 재야 보인다(youtube 는 셋이 이어서 나온다). 다만 A 는 각각 작고, youtube·chzzk·twitch 의 시작 스크립트가 지금 맨 앞에서 멈춘다는 점은 분명하다.

## 고칠 순서 제안

1. **A 묶음(A1–A5)** — PR 하나나 둘, 1–2일. *(2026-12-21 사용자 "머지하고 1번부터" → 1단계 PR: A1–A5 일곱 이름. `document.evaluate`(실제 XPath)와 A6 은 빼 둠.)* 고친 뒤 `s10-1` 로 다시 재서 youtube·chzzk·twitch·googlemaps·kakaomap 이 어디까지 가는지 본다. 사용자가 말한 "유튜브가 아예 안 됨" 에 가장 싸게 다가가는 길.
2. **C 진단** — instagram·threads 가 왜 비는지(어떤 스크립트가 무엇을 기다리다 멈추나). S.
3. **A6 `document.write`** — 로드 뒤 쓰기부터. M.
4. **B iframe 문서** — 네이버 블로그를 살리는 길. 설계 문서부터(L). 그 전에 모바일 블로그(`m.blog.naver.com`, iframe 없음)가 되는지 한 번 재 보면 범위를 줄일 수 있다. → **1단계(읽기) 2026-12-22**: [iframe.md](iframe.md).
5. **D 2D 캔버스 그리기** — 지도 타일·플레이어 UI. L.
6. **E·F** — 지금은 하지 않는 쪽을 권한다. 대신 `<video>` 자리에 "재생 안 됨" 자리표시와 제목·링크를 두는 정도가 에이전트에는 충분하다.

WPT 퍼센트(CSS 레이아웃)와는 겹치지 않는다. 이 조사가 찾은 막힘은 대부분 JS API 쪽이다.

## 진단 (2026-12-22 — 사용자 "인스타·스레드", "진단은 쭉쭉쭉해줘")

`s10-1`(4ec17dc)·`s10-2`(빠진 파일 다시 받기 8곳) 뒤 남은 셋을 차례로 진단한다. 고치는 것은 사용자가 고른 뒤.

| 사이트 | 지금 | 진단할 것 |
|---|---|---|
| instagram · threads | 요소 0, 에러 0, 빠진 파일 0, 고전 스크립트 6/6, 동적 스크립트 0 | 스크립트는 다 끝나는데 아무것도 붙이지 않는다 — 무엇을 확인하고 멈추나 |
| youtube | 빠진 파일 0, 껍데기만 | `webcomponents-sd.js` 102줄 `b.prototype` of undefined, 그 뒤 `ShadyDOM.patch` not a function ×22 |
| twitch | 머리줄·캐러셀 틀까지, 120초 제한 | 페이지 JS 가 끝나지 않는다 — 어느 스크립트의 어디서 |

코드에서 먼저 본 것: 엔진에 `document.visibilityState`·`document.hidden` 이 없다(main 4ec17dc, `crates/mb-page/src/js` 어디에도 정의 없음). 화면이 보이는지 확인하고 렌더를 미루는 앱은 에러 없이 멈춘다 — instagram·threads 의 유력한 후보지만 측정 전에는 가설이다.

### 진단 도구 (조사 때만 — `MB_NET_CACHE` 가 있을 때)

- **`MB_JS_PRELUDE=FILE`** — 엔진 전역을 다 깐 뒤, 페이지 스크립트 전에 FILE 의 JS 를 한 번 돌린다. [`scripts/survey-missing-names.js`](../scripts/survey-missing-names.js) 는 `document`·`navigator`·`performance`·`location`·`screen` 에서 페이지가 읽거나 `'x' in …` 로 확인한 이름 중 엔진에 없는 것을 stderr 에 `[mb-missing] document.visibilityState` 처럼 한 번씩 적는다(엔진이 서두 동안만 주는 stderr 전용 통로로 — 콘솔에는 안 들어가서 `console.txt`·에러 수는 서두 없을 때와 같다). 값은 전과 같다(없으면 `undefined`). 전역 객체는 보지 않는다 — QuickJS 에서는 전역 쪽에 Proxy 를 끼우면 모르는 이름이 ReferenceError 대신 `undefined` 가 되어 페이지가 달라진다. 빠진 전역은 콘솔의 `is not defined` 와 `apis10.txt` 로 본다.
- **`MB_JS_WATCHDOG_MS=N`** — JS 가 쉬지 않고(QuickJS 중단 확인 사이 20 ms 넘는 틈 없이) N ms 를 넘게 돌면 stderr 에 `[mb-watchdog] JS has run N ms without a break (script: …)` 를 한 번 적는다(그 콜백을 건 스크립트, 쿼리 뺀 URL). 끊지는 않는다 — 벽시계에 따라 페이지·관찰이 달라지면 안 되기 때문(AGENTS.md 결정성 규칙, `[mb-budget]` 과 같은 예외: stderr 만). 그래서 루프에 빠진 페이지는 여전히 프로브 시간 제한까지 돈다. 실제 브라우징의 시간 제한은 따로 정할 일. 줄 끝에 그때의 중단 확인 번호(`check N`)도 적는다.
- **`MB_JS_STOP_AT_CHECK=N`** (2026-12-22, twitch 다음 진단) — QuickJS 중단 확인의 N번째(런타임 전체에서 1부터)에서 그때 돌던 JS 를 한 번 멈춘다: 잡을 수 없는 `InternalError: interrupted` 가 콘솔의 "Uncaught" 줄로 그 위치(스크립트·줄·칸, `MB_JS_STACK=1` 이면 스택)를 알려 주고, stderr 에 `[mb-watchdog] stopping JS at check N (script: …)` 한 줄. 타이머·rAF·마이크로태스크 콜백 안에서 멈춰도 엔진의 호출 자리가 같은 줄을 낸다(Codex 1차). 그 감싸기는 쓰는 메서드(`add`·`remove`·`toggle`·`replace`)와 `value` 세터만 변화를 알리고, `forEach` 같은 읽기는 그대로 넘긴다(콜백 안의 쓰기가 스스로 알림 — Codex 2차). `forEach` 가 콜백에 주는 목록도 감싼 쪽이다(Codex 3차). 엔진이 결과를 버리는 호출 자리(이벤트·작업 정리기, 옵저버, 훅 — `fetch`/XHR 응답 정리 포함)에서 멈춘 것도 다음 작업 비우기에서 같은 줄로 낸다(s10-4: twitch 의 멈춤이 여기서 조용히 사라졌다). 다른 예외는 전처럼 그대로 둔다. 그 뒤 JS 는 그대로 돈다. 이건 페이지를 **바꾼다** — 하지만 QuickJS 는 호출·뒤로 뛰기 수로 확인하므로 N번째 확인은 같은 입력에서 늘 같은 자리다(벽시계가 정하지 않음 — 결정성 규칙 안). 조사가 워치독 줄의 번호를 보고 따로 켠다. 쓰는 법: 워치독으로 한 번 돌려 `check N` 을 얻고, `MB_JS_STOP_AT_CHECK=N MB_JS_STACK=1` 로 다시 돌린다.

### `s10-3` 결과 (2026-12-22, 맥북, main 7854477)

진단 도구는 페이지를 바꾸지 않았다(6곳 모두 요소·에러·`console.txt` 가 `s10-2` 와 같음).

- **instagram · threads** — 첫 문서의 외부 스크립트 44·38개 중 **38·32개가 `data:` URL**. 엔진이 `http(s)` 밖을 조용히 건너뛰어(5차 보안 규칙) 부트 코드(`requireLazy` 스텁·`ServerJSPayloadListener` 등)가 아예 돌지 않았다. "에러 없이 빈 화면" 의 유력한 원인(돌렸을 때 뜨는지는 아직 모름). `visibilityState` 가설은 빠진 이름 기록에 나오지 않았다(그 코드까지 가지 못함).
- **youtube** — `webcomponents-sd.js` 102줄이 `Text`·`Comment`·`CDATASection`·`ProcessingInstruction` 네 생성자의 `prototype` 을 읽는데 뒤 둘이 없다. 그 뒤의 `ShadyDOM.patch` ×22 도 이것으로 반쯤 만든 폴리필 탓으로 보인다. 재생 화면(`youtube-watch`)은 플레이어가 `setAttributeNS` 에서 멈춘다(추정). 둘 다 `document.visibilityState` 를 읽는다.
- **twitch** — `core-…js` 한 파일이 5초 넘게 쉬지 않고 돈다. 그 안의 어디인지는 워치독이 알려 주지 못한다 — 다음 진단.

### 고침 묶음 (2026-12-22 — 사용자 "고쳐줘")

한 PR(`survey10-fix-batch`):

1. **`data:` 클래식 스크립트를 돌린다** — 문서의 `<script src="data:…">`(라벨 `{문서}#data-n`, URL 자체는 메가바이트일 수 있어 안 씀)와 페이지가 넣은 것(라벨 `{문서}#dynamic-n`, `load`/`error`). 풀리지 않는 것은 받기 실패처럼 건너뛴다(동적이면 `error`). **5차 보안 규칙을 바꾸는 자리**: 5차는 "`data:`·`blob:`·`javascript:` 에서 아무것도 실행하지 않음" 이었다. `data:` 클래식 스크립트는 글이 이미 페이지 안에 있어 인라인 스크립트와 같은 신뢰다(Chrome 도 페이지 출처로 돌린다) — 새로 받아 오는 것이 없다. `blob:`·`javascript:` 는 그대로 거절, 모듈·`import()` 도 그대로 `http(s)` 만.
2. **`CDATASection`·`ProcessingInstruction` 생성자** — 사슬만(`CDATASection` → `Text`, `ProcessingInstruction` → `CharacterData`). HTML 문서에는 그런 노드가 없어 인스턴스는 없다.
3. **`setAttributeNS`·`getAttributeNS`·`hasAttributeNS`·`removeAttributeNS`** — 엔진 속성에는 이름공간이 없고 파서도 로컬 이름만 남기므로(`xlink:href` → `href`) 같은 규칙: 이름공간은 버리고 접두어는 자른다. 시작 때의 `setAttribute`/`removeAttribute`(스크립트 `src` 삽입·`attributeChangedCallback` 감싸기 포함)를 잡아 두고 쓴다.
4. **`document.visibilityState` = `'visible'`, `document.hidden` = `false`** — 엔진은 연 페이지를 늘 그린다. `visibilitychange` 는 쏘지 않는다.

맥북 측정(`s10-4`)은 머지 뒤에 instagram·threads·youtube·youtube-watch·twitch·chzzk 와 회귀용 19곳·코퍼스.

### `s10-4` 결과 (2026-12-22, 맥북, main 2f0e4be)

회귀 없음(테스트 2,061·WPT 1,198·동결 코퍼스 25곳·나머지 조사 10곳 그대로).

- **instagram · threads** — 고전 스크립트가 다 돈다(44/44·38/38). 화면에 사이트 자신의 오류 화면(instagram "프로필을 볼 수 없음", threads "페이지가 없음")이 그려진다. instagram 은 `/ajax/bulk-route-definitions/` 요청 실패(`HTTP_TRANSPORT_ERROR`)·POST 거절 9 — 앱은 떴고 데이터 요청이 막힌다(조사 캐시는 POST 를 받지 않는다).
- **youtube** — 다음 막힘: Shady DOM 폴리필이 `window` 의 `addEventListener` 를 `EventTarget.prototype`(없으면 `Window.prototype`)에서 가져오는데, 엔진의 `window` 는 그 사슬을 잇지 않는다(자기 속성으로만 가짐). 그다음 `AnimationEvent` 가 없음.
- **youtube-watch** — 플레이어 틀과 "이 브라우저에서 재생할 수 없음" 까지. `setAttributeNS` 에러는 사라짐.
- **twitch** — `MB_JS_STOP_AT_CHECK` 가 멈추긴 했는데 위치 줄이 안 나왔다 — 엔진이 결과를 버리는 호출 자리에서 멈춘 것. 위 고침으로 다음 측정에서 위치가 나온다.

### 유튜브 고침 (2026-12-22 — 사용자 "머지하고 고쳐줘")

`survey10-youtube-window`: 전역 객체가 `Window.prototype` → `EventTarget.prototype` → `Object.prototype` 를 잇는다(브라우저와 같음 — Shady DOM 폴리필이 `EventTarget.prototype` 에 둔 `addEventListener` 를 `window` 로 부른다). 전역의 자기 `addEventListener`·`removeEventListener`·`dispatchEvent` 는 그대로. 예전 주석은 "전역 프로토타입을 바꾸면 다른 전역이 깨진다" 고 했지만 근거는 남아 있지 않았고, 워크스페이스 테스트와 WPT(클라우드 1,199)가 그대로다. `AnimationEvent`·`TransitionEvent` 생성자(만들 수만 있음 — 애니메이션은 돌지 않아 쏘지 않는다).

### `s10-5a` 와 트위치 고침 (2026-12-22 — 사용자 "머지하고 고쳐줘")

`s10-5a`(맥북, main 9414d54): 트위치는 무한 루프가 아니었다. web-vitals 의 TTFB 도우미가 `readyState` 가 `complete` 가 아닐 때 `window` 에 capture `load` 리스너를 달고, 그 리스너가 불리면 자기를 다시 단다. 엔진은 요소의 `load`(스크립트·링크)를 `window` 까지 보냈고, 그래서 load 마다 리스너가 두 배(16번째에 32,769개)로 늘어 리스너 찾기(선형)가 n² 가 됐다.

`survey10-load-path`: DOM "get the parent" 대로 **`load` 이벤트는 document 에서 멈춘다**(window 의 capture 리스너도 못 받음 — Chrome 과 같음). 엔진이 쏘는 요소 `load`·페이지의 `el.dispatchEvent(new Event('load'))`·`document.dispatchEvent(new Event('load'))` 모두. window 자신의 `load` 는 그대로 window 에 쏜다. 테스트 2064 → 2066, WPT(클라우드 1,199) 그대로.

### `s10-5` 와 유튜브 프로토타입 고침 (2026-12-22 — 사용자 "유튜브 고쳐줘")

`s10-5`(맥북, main 435bcd6): 회귀 없음. 트위치는 이제 시간 안에 끝난다(`ok*`, 요소 15 — 예전 루프 때문에 녹화하지 못한 조각 83개가 캐시에 없어 사이트의 "추천을 찾을 수 없음" 화면). 유튜브는 uncaught 27 → 13 이지만 화면은 그대로. 남은 것: `Element.prototype.matches`·`Node.prototype.removeChild` 등이 `undefined` — 엔진은 DOM 멤버를 요소 래퍼 프로토타입(`HTMLElement.prototype`)에만 두었고, Shady DOM 은 원래 메서드를 `Element`·`Node.prototype` 에서 꺼내 `.call` 하고 `Node.prototype` 을 고친다(`na.call` ×10·`m.call`). 그리고 Polymer `dom-if` 의 "custom element is already constructed" ×2(원인 미확인 — 같은 폴리필 길일 수 있다).

`survey10-dom-prototypes`: 모든 모듈·감싸기(스크립트 삽입·custom element 반응·`*AttributeNS`) 뒤에 마지막으로, 트리 메서드(`appendChild`·`removeChild`·`insertBefore`·`replaceChild`·`cloneNode`)를 `Node.prototype` 으로, 속성·선택자·기하·스크롤·`id`/`className`/`classList`/`children`/`innerHTML` 등을 `Element.prototype` 으로 **옮긴다**(같은 함수·접근자를 한 칸 위로 — 요소가 찾는 멤버는 전과 같다). `webkitMatchesSelector` 는 `matches` 와 같은 것. HTML 전용(`style`·`dataset`·`offset*`·`click`/`focus`·`on*`·폼 반영)과 노드 종류마다 값이 다른 `nodeType`·`nodeName`·`nodeValue`·`textContent`·`parentElement` 는 그대로 둔다. 이제 페이지 폴리필이 `Node.prototype`·`Element.prototype` 을 고치면 요소에 실제로 닿는다 — 그래서 코퍼스에 넓게 영향을 줄 수 있어 **머지 전에 맥북으로 잰다**. 테스트 2066 → 2067, WPT(클라우드 1,199) 그대로.

### dom-if "already constructed" 고침 (2026-12-22 — 사용자 "쭉해놓고 밤에 한번에 테스트")

`survey10-ce-construct`: 엔진은 custom element 업그레이드의 "construction stack" 을 모든 정의가 하나로 썼다. 업그레이드 중인 생성자가 `super()` 뒤에 **다른 종류의** custom element 를 만들면(`document.createElement('x-b')`·`new B()`) 맨 위가 이미 "already constructed" 라 던졌다(youtube Polymer `dom-if` ×2, s10-5). HTML 처럼 정의마다 스택을 둔다(`def.construction`). 같은 정의 안에서 `super()` 를 두 번 부르는 것은 여전히 던진다. 테스트 2067 → 2068. youtube 에서 사라지는지는 밤 측정(`s10-6`)에서 본다.

### `document.write` 고침 (2026-12-22 — A6, 밤 측정 전에 해 둘 일)

ruliweb(광고 태그)·kakaomap(`sdk.js` 로더)은 `document.write` 가 없어 그 자리에서 멈췄다. 엔진은 문서를 다 파싱한 뒤 스크립트를 돌리므로 써 넣을 파서가 없다. 그래서 페이지가 실제로 기대하는 좁은 몫만 맞춘다(`crates/mb-page/src/js/document_write.rs`):

- 파서가 돌리는 클래식 스크립트(막는 것)가 맨 위에서 도는 동안 쓴 글을 모은다(한 스크립트 안의 여러 번 쓰기는 이어 붙임 — 태그를 둘로 나눠 써도 한 요소).
- 그 스크립트가 끝나면 글을 부모 요소를 문맥으로 조각 파싱해(`<tbody>` 안에서 쓴 `<tr>` 은 행으로 남음) **바로 뒤에** 넣고, 파서처럼 `MutationObserver` 에 `childList` 기록을 남기고, `on*` 속성을 리스너로 달고, 정의된 custom element 를 업그레이드·연결한 뒤(그 콜백이 넣은 스크립트는 다시 줄 세우지 않음), 그 안의 스크립트를 문서의 다음 스크립트보다 **먼저** 차례로 돌린다. 문서가 미리 받지 않은 외부 스크립트는 그 자리에서 받는다(Chrome 파서도 기다린다). 써 넣은 스크립트도 다시 쓸 수 있다. 써 넣은 `async`/`defer` 스크립트는 문서 순서로 자리를 잡는다. 써 넣은 외부 스크립트는 돌고 제가 쓴 글이 들어간 뒤 `load`(그다음 그 글의 스크립트), 본문을 못 받으면 그 자리에서 `error`(문서에 원래 있던 외부 스크립트는 아직 둘 다 없다 — 따로 바꿀 일). 라벨은 `{page}#written-{k}-{n}`.
- 그 밖의 쓰기(리스너·타이머·`async`/`defer`/삽입 스크립트·파싱 뒤)는 무시하고 콘솔 경고 한 줄. Chrome 도 `async` 스크립트의 쓰기는 무시하고, 로드 뒤 쓰기는 문서를 통째로 갈아엎는다 — 페이지를 지키는 쪽을 골랐다.
- `document.open()` 은 문서를 돌려주고 아무것도 안 바꾼다. `document.close()` 는 아무것도 안 한다.
- 한도: 한 스크립트 4 MiB, 쓰는 스크립트 1,000개(넘으면 콘솔 한 줄).
- 못 맞춤: 써 넣은 `<img>`·`<link rel=stylesheet>` 는 미리 받지 않는다. `<head>` 안에서 쓴 본문 요소도 스크립트 바로 뒤(`<head>` 안)에 놓인다. 글이 다른 곳의 열린 태그를 닫지는 못한다(조각 하나로 파싱).

전에는 `document.write` 를 부르는 스크립트가 TypeError 로 그 자리에서 멈췄으니, 이제 그 뒤까지 돈다 — 밤 측정에서 ruliweb·kakaomap 이 어디까지 가는지 본다. 테스트 +9(`tests/script_loading.rs`, Codex 1–5차 포함). 문서 맨 위 스크립트(`<html>` 없는 조각 문서)가 쓴 글은 맨 위 차례에 들어간다.

### `s10-6` 와 classList·URL 반영 고침 (2026-12-22 — 사용자 "둘 다 고쳐줘")

`s10-6`(맥북, main bf24551): 회귀 없음. 유튜브 uncaught 13 → 1, 검색칸이 새로 생김(본문은 아직 회색). 남은 하나는 `for (let e of T.classList)` — 엔진의 `classList` 는 메서드 다섯 개뿐인 보통 객체라 반복할 수 없었다. 루리웹·카카오맵은 `document.write` 에서 더 안 막힌다. 루리웹의 다음 자리는 `new URL(t.src)` — 엔진은 `script.src` 를 속성 날 값 그대로 돌려줬다(`/x.js` → `new URL` 이 TypeError). 카카오맵은 `document.write` 가 이제 부르는 `v3.js` 가 캐시에 없다(녹화 몫).

`survey10-classlist-src`:

- `classList` 에 DOMTokenList 의 읽는 쪽: `length`·`item(i)`·`value`(읽기·쓰기)·`toString`·`values`/`keys`/`entries`·`forEach`·`[Symbol.iterator]`(중복 뺀 토큰의 그때 사본). 숫자 첨자(`classList[0]`)는 아직 없다(Proxy 가 필요 — 따로). `class` 를 지켜보는 custom element 의 감싼 `classList` 도 반복자와 살아 있는 `length`·`value` 를 그대로 가지고, `value` 쓰기는 `attributeChangedCallback` 에 닿는다(Codex 1차). 그 감싸기는 쓰는 메서드(`add`·`remove`·`toggle`·`replace`)와 `value` 세터만 변화를 알리고, `forEach` 같은 읽기는 그대로 넘긴다(콜백 안의 쓰기가 스스로 알림 — Codex 2차). `forEach` 가 콜백에 주는 목록도 감싼 쪽이다(Codex 3차).
- URL 로 반영하는 속성: `src`(`script`·`img`·`iframe`·`frame`·`embed`·`audio`·`video`·`source`·`track`·`input`), `<base href>`, `<form action>`(없으면 문서 주소). 게터만 문서 URL 에 대어 푼 값으로 바꾸고(풀리지 않으면 날 값), 세터는 그대로(스크립트 삽입 감싸기가 거는 자리). `<a>`·`<area>`·`<link>` 의 `href` 는 원래 풀었다. `<base>` 는 엔진 어디서도 쓰지 않으니 기준은 문서 URL.

테스트 +3(`tests/script_loading.rs`, Codex 1–3차 포함).

### `s10-7` 결과 (2026-12-22, 맥북, main e56ea05)

회귀 없음(테스트 2,085, WPT 맥 1,204). youtube·youtube-watch·ruliweb 의 uncaught 가 모두 0. #71 로 막혀 있던 페이지 스크립트가 끝까지 돌면서 동결 코퍼스 세 곳의 화면이 달라졌다.

- **kowiki·enwiki — 우리 배치 버그.** Vector 2022 의 "Appearance"(보기) 패널 라디오 8개(글 크기·폭·색)를 이제 페이지 스크립트가 만든다. Chrome 1280px 에서는 이 패널이 본문 오른쪽 칸(`.vector-column-end`)에 붙는데, 엔진에서는 본문 위로 들어가 enwiki 본문이 약 370px, kowiki 문서가 286px 밀렸다. 엔진에 `grid-template-areas`·`grid-area` 배치는 있으니(`layout/grid.rs`) 원인은 그 칸의 트랙 크기나 영역 배치 쪽으로 보인다(맥에서 `.mw-body`·`.vector-column-end` 의 상자와 계산된 grid 값을 한 번 봐야 확정). 크기 M.
- **kakaocorp — 실제와 가까워짐.** 첫 화면이 흰 화면에서 `div.box_video`(1280×704, 배경 rgb(16,16,16))로 바뀌었다. 실제 사이트도 첫 화면이 어두운 바탕 위 동영상이다. 엔진은 동영상을 재생하지 않으니 어두운 상자로 남는다(10차 범위 밖). `poster` 가 있으면 그것을 그리는지는 아직 안 봤다.
- **youtube 의 다음 막힘 — 녹화 몫.** 동적 스크립트가 1/5 → 4/10 까지 가지만 본문은 회색 자리표시. 다음에 부르는 `ytmainappweb…base_module_set` 스크립트 2개(youtube-watch 1개)가 캐시에 없다. 코드가 아니라 `record --supplement youtube youtube-watch`(실방문)가 필요하다.
- **ruliweb 의 다음 막힘 — 엔진 몫.** `ajax failure :No Transport` 는 jQuery 가 다른 도메인 요청을 못 보낸다고 보는 메시지다. jQuery 는 `"withCredentials" in new XMLHttpRequest()` 로 CORS 를 지원하는지 보는데 엔진의 XHR 에 `withCredentials` 가 없다(`xhr_boot.js`). 크기 S. 캐시에 없는 스크립트 8개(새로 `search_hot_rank.js`)는 녹화 몫.

`survey10-xhr-credentials`(사용자 "추천대로 해줘"): XHR 에 `withCredentials` 를 넣는다. 값은 XHR 처럼 `send()` 전에만 바꿀 수 있고(그 뒤면 `InvalidStateError`), 기본은 `false`. 하지만 엔진은 어떤 요청에도 쿠키나 HTTP 인증을 싣지 않으므로(서버 쿠키를 저장하지도 않는다) 값이 바뀌어도 보내는 요청은 같다 — 로그인이 필요한 다른 도메인 요청은 여전히 로그인 안 된 답을 받는다. 엔진은 CORS 도 따지지 않으니(전부터) 응답은 그대로 페이지에 간다. 이제 jQuery 의 `$.support.cors` 가 `true` 가 되어 다른 도메인 `$.ajax` 가 실제로 나간다. 위키 패널은 float 재측정 때 맥에서 상자와 grid 값을 본 뒤 정한다(요청 `macbook/위키-패널-확인-요청.md`). 테스트 +1(`tests/js_api.rs`).

### 위키 Appearance 패널 — grid 줄 높이 고침 (2026-12-22 — 사용자 "PR 만들어줘")

맥북 확인(main 93c7dd6): enwiki 의 `.mw-body` 는 template areas grid(엔진 자체 grid 레이아웃)이고, 오른쪽 칸(`.vector-column-end`, 패널이 든 곳)이 제목·도구·본문 줄에 걸친다. 패널은 오른쪽 칸 안에 제대로 있었지만 제목 줄이 495px 로 늘어 본문이 그만큼 내려갔다. 원인: 줄 높이 계산(4단계)이 여러 줄에 걸친 아이템의 높이를 시작 줄에 다 넣었다.

`survey10-grid-row-span`:

- 한 줄짜리 아이템이 먼저 줄 높이를 정하고, 여러 줄에 걸친 아이템은 걸친 줄들이 모자란 만큼만 더한다(걸친 줄 수가 적은 것부터).
- 모자란 높이는 걸친 내용 크기 줄(`auto`·`min-content`·`minmax()` 등)에 똑같이 나눈다. `fr` 줄에 걸치면 그 `fr` 줄들에만 비중대로 준다: 높이가 정해지지 않은 grid 에서는 그만큼 커지고, 정해진 grid 에서 그냥 `fr` 줄은 바닥이 0 이라 남은 자리만 가지며 `minmax(min-content, 1fr)` 처럼 바닥이 내용 크기인 줄만 바닥이 올라간다 — 모자란 높이는 그런 줄에만 나눈다(Codex 3·4차).
- 걸친 줄 수가 같은 아이템끼리는 한 번에 계산한다: 줄마다 그 아이템들이 계획한 높이 중 큰 것을 쓰므로 순서와 상관없고, 줄은 아이템마다가 아니라 한 차례에 한 번 푼다. 상한이 있는 줄(`fit-content(20px)` 등)이 다 못 받은 높이는 다음 차례에 그 아이템의 다른 줄로 간다. 높이가 정해지지 않은 grid 의 `%` 줄은 `auto` 처럼 내용 크기 줄로 친다(Codex 1차). 모자란 높이는 빈자리를 나누기 전의 줄 크기로 재고(높이가 정해진 grid 에서는 고정 크기나 `minmax()`·`fr` 줄의 바닥 — 고정 바닥 위의 내용 높이는 마지막 계산에서 버려지므로 세지 않음, Codex 5차), 계획한 늘림만 내용 기여가 된다(정해진 높이에서 `minmax()` 줄이 빈자리로 받은 몫은 기여가 아님). 비중 합이 0 인 `fr` 줄(`0fr 0fr`)에는 똑같이 나눈다(Codex 2차).
- 열 쪽(1·2단계)은 여전히 걸친 아이템을 시작 열에만 센다 — 이번 증상과 무관해서 그대로 둠.

테스트 +14(Codex 1–6차 포함).

맥북 확인(2026-12-22, `s10-7-table3`):

- enwiki, #78(9e0e366): 제목 줄 495 → 40, 도구 줄 y 609 → 154, 본문 y 642 → 187. 오른쪽 칸과 Appearance 패널은 제자리. 첫 화면 요소 70 → 101, 문서 높이 10,945 → 10,489.
- kowiki: 엔진 버그가 아니라 녹화 빈틈. Vector 스타일이 든 첫 스타일 묶음이 캐시에 429 응답(요청 횟수 제한)으로 들어 있어 grid 규칙이 아예 없다. 다시 받으려면 실사이트 방문이 필요(사용자 결정).
- ruliweb, #76(main 9cdaa1d): "No Transport" 사라짐. jQuery 가 이제 실제로 XHR 을 보내고, 그 주소가 캐시에 없어 빈 `ajax failure :` 가 남는다(오프라인 빈틈 +1, 녹화 몫). 요소 742 그대로.

