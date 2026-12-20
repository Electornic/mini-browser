# 10차 조사 — 커뮤니티·동영상·지도 사이트는 어디서 막히나

> 상태: **측정 준비 (2026-12-21)** — 도구(이 문서와 같은 PR)만 들어갔다. 맥북 측정 결과·원인별 묶음·고칠 순서는 측정 뒤 이 문서에 채운다. 이번 일은 조사만 한다 — 고치는 작업은 사용자가 순서를 정한 뒤.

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
| 2D 캔버스 | 껍데기 | 상태만 들고 아무것도 안 그림(5차 D10) |
| `OffscreenCanvas`, `createImageBitmap` | 없음 | |
| `Worker`/`SharedWorker`, `serviceWorker` | 없음 | |
| `WebAssembly` | 없음 | QuickJS 에 없음 |
| `indexedDB` | 없음 | 6차 D10 에서 따로 셈 |
| `WebSocket` | 껍데기 | 만들 수는 있고 열리지 않음 |
| `EventSource`, `MessageChannel`, `BroadcastChannel` | 없음 | |
| `crypto.subtle`, `navigator.userAgentData`, `requestIdleCallback` | 없음 | |
| iframe 문서 (`contentWindow`·`contentDocument`) | 없음 | iframe 은 빈 대체 상자 |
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

## 결과

(측정 뒤)

## 원인별 묶음 · 고칠 순서

(측정 뒤)
