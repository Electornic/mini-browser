# 호환성 7차 설계 — 써 보니 깨지는 것 (체감 품질)

> 상태: **결정 반영 (2026-12-06)** — D1–D7 은 사용자 "권고대로 반영해줘"로 정함(아래 각 항목). 초안은 사용자 "일단 문서로 정리하자 이걸 7차로 잡으면 될듯"(`3b3a1cf`). 근거는 [라이브 QA 진단](live-qa-2026-12-06.md)(작업 세션 r7-diag, 완료 — `fdd02f1`·`8c0e5b5`·`0a69d32`·`0ad3bc4`)과 메인 세션의 Chrome 비교. 진단 최종 순위로 단계를 다시 짰다(2026-12-06) — D8(범위)은 사용자 "가 (권고, 26–30일)"로 정함. **0단계 완료(2026-12-06, 작업 세션 — [결과](#결과--0단계-2026-12-06), 기준 라벨 `r7-base`).** D2 숫자 목표도 사용자 "권고대로"로 정함. **1단계 완료(2026-12-06, 작업 세션 — [결과](#결과--1단계-2026-12-06), 라벨 `r7-s1`, 1699).** **2단계 완료(2026-12-06, 작업 세션 — [결과](#결과--2단계-2026-12-06), 라벨 `r7-s2`, 1712). 스모크 4에서 찾은 2f `document.styleSheets` 완료(라벨 `r7-s2f`, 1718 — [2f](#2f-documentstylesheets)).** **3-1단계(글·배치) 완료(2026-12-06, 작업 세션 — [결과](#결과--3-1단계-2026-12-06), 라벨 `r7-s31`, 1735).** **3g(인라인 이어 쓰기) 완료(2026-12-06, 작업 세션 — [결과](#결과--3g단계-2026-12-06), 라벨 `r7-s3g`, 1742).** 3g단계 끝 스모크 통과(사용자). **3-2단계(그림 — 3e 인라인 SVG·3f `mask-image`) 완료(2026-12-06, 작업 세션 — [결과](#결과--3-2단계-2026-12-06), 라벨 `r7-s32`, 1762) — **3단계 끝 스모크 1–8 모두 통과(2026-12-08, 사용자)** — 사용자 "3h 넣기"로 작은 JS API 묶음을 4단계 앞에 넣음. **3h(작은 JS API 묶음 — `DOMMatrix`·`offsetLeft/Top/Parent`·`reportError` 등) 완료(2026-12-09, 작업 세션 — [결과](#결과--3h단계-2026-12-09), 라벨 `r7-s3h`, 1772) — apple 겹친 글 633 → 6(D2 맞춤). 3h단계 끝 스모크(2026-12-09): A·B·C·D 통과(A 갤러리 펼쳐짐, 넘김은 안 눌러 봄; apple 히어로 띠는 3h 이전부터, 회귀 아님).** **4단계(성능 — 4a 스크롤 블릿·4b 첫 그림을 하위 리소스 뒤로 미루지 않기·4c 비동기 `fetch`/XHR·4e daum 타이핑 빠른 길) 완료(2026-12-09, 작업 세션 — [결과](#결과--4단계-2026-12-09), 라벨 `r7-s4`, 1786) — D2 성능 목표 7 중 6 맞춤(enwiki 사이 프레임 p95 만 못 맞춤 — 목차 `class` 토글마다 전체 다시 스타일, 4d·8차). 4단계 끝 스모크(2026-12-09): A·B·C 통과, D 부분(파일 목록은 나오나 커밋 칸 회색 — 스크립트 에러 쪽으로 보임).** 사용자 "빈 곳 묶음 먼저"로 스모크에서 본 작은 빈 곳을 5단계 앞에 넣음(4h). **4h(빈 곳 묶음 — github 콘솔 셋 `new CSSStyleSheet()`·`document.domain`·`Range`, daum 검색 `q` 두 번 = 폼 이름 접근, `outerHTML`·미디어 자리표시·`javaEnabled`·`hreflang`) 완료(2026-12-09, 작업 세션 — [결과](#결과--4h단계-2026-12-09), 라벨 `r7-s4h`, 1795) — 라이브 스모크(2026-12-11, 창 없이 probe·`mb-mcp` 로 라이브 확인): B·C·D 통과, E 재현 안 됨, **A 실패 → 4h-4 로 고침**(`Intl`·`Request`/`Response`·`replaceChildren` 등 — [4h-4](#4h-4--라이브-스모크의-github-커밋-칸-2026-12-11), 라벨 `r7-s4h4`, 1800).** **5단계(시작 화면) 구현(2026-12-11 — [결과](#결과--5단계-2026-12-11), 라벨 `r7-s5`, 1809) — 끝 스모크 A(창)·B–D(헤드리스 테스트) 통과. **7차 완료(2026-12-11, `r7-final` — [판정](#판정--r7-final-2026-12-11--7차-완료-사용자-확인-이대로-닫기), 사용자 확인 "이대로 닫기").** mb-mcp 쪽 복사 단추는 넣지 않음(사용자 확인 2026-12-11).** 정책 게이트가 페이지 요청(fetch·XHR·비콘)을 보지 않는 점은 D10 으로 따로 설계([`page-request-policy.md`](page-request-policy.md) — P1–P6 결정 대기).

## 왜 7차를 이렇게 잡나

6차는 코퍼스 지표 15 행 중 9 를 맞추고 닫았다([6차 판정](compat-round6.md#판정--r6-final-2026-12-06--6차-완료-사용자-확인-이대로-닫기)). 그런데 같은 날 사용자가 `mb-shell` 로 naver·google 을 직접 써 보니 지표에 안 잡히는 것이 줄줄이 나왔다:

- naver 첫 화면이 검색칸 틀만 — 본문이 통째로 없음.
- 한글을 치면 캐럿·조합 밑줄이 글자와 떨어져 있음.
- google 에서 Enter 를 쳐도 검색이 안 됨. 검색창 아래 단추 두 개가 비어 있음. "Google 정보"가 두 줄로 꺾임.
- naver 검색 결과에서 글끼리 겹침.
- 검색·타이핑·스크롤이 느림.

코퍼스 지표는 "기대 컨트롤이 있나·누를 수 있나"만 잰다. **보이는 모양, 입력, 폼 제출, 속도**는 재지 않는다. 그래서 7차는 숫자를 하나 더 맞추는 차수가 아니라 **사람이 써 봤을 때 깨지는 것**을 고치는 차수로 잡는다. 코퍼스 지표는 버리지 않고 **회귀 금지 선**으로 둔다(D2).

## 출발점

- 엔진: 6차 끝 `7ef3c6e`(테스트 1678). 코퍼스 `r6-final`.
- 진단: [`docs/live-qa-2026-12-06.md`](live-qa-2026-12-06.md) — 문제마다 원인(파일:줄)·고칠 크기·잴 방법.
- Chrome 비교(2026-12-06, 메인 세션): google 은 사용자 Chrome(확장), daum·enwiki·github·apple 은 앱 내장 Chromium(1280×800, 라이브) 대 우리 `mb-mcp` 스크린샷(같은 크기, **오프라인 캐시** — 날짜가 달라 내용은 다르고 구조만 비교). naver 는 Chrome 확장이 막아 비교 못 함. 스크린샷은 실사이트 화면이라 저장소에 넣지 않음.

### 확인된 원인 (진단 문서 요약)

| # | 증상 | 원인 | 크기 |
|---|---|---|---|
| 0 | `mb-shell URL` 로 연 **첫 페이지에 외부 CSS 가 전혀 없음** | 5차 3c 회귀 — `load_initial_state` 가 `link_sheets` 를 버림(`mb-page/src/state/boot.rs` 81–98). 창 안 이동은 정상. 사용자는 늘 이 경로로 시작했다(확인). `frame_replay` 도 이 경로라 5.5차 타이핑·스크롤 숫자가 CSS 없는 페이지 기준이었음 | XS |
| 1 | naver 본문 없음 | 본문 모듈이 정적 import 하는 `nlog2.js` 가 평가 중 `FormData is not defined` → 모듈 그래프 전체 실패. 우리에게 `FormData`·`Blob`·`navigator.sendBeacon`·전역 `Headers` 없음. 6차 D10 이 `FormData`/`Blob` 을 "로그 전송"이라 뺀 것이 naver 전체를 죽이고 있었다. 6차 D2 의 "본문 모듈이 robots 로 막힘"도 부정확 — 막힌 것은 의존성 `nlog2` | M |
| 2 | 캐럿·조합 밑줄 위치 | ① 캐럿·밑줄·IME 사각형이 **transform 전** 좌표 ② 세로 가운데 맞춤이 글자만 ③ `box-sizing:border-box` 높이를 무시(58→92px) | M |
| 3 | 글 겹침 | `.blind`(`clip`) 가설은 기각 — 잘 숨김. 같은 증상을 내는 엔진 원인 둘: 인라인 흐름 속 float 이 한 점에 쌓임, `text-indent` 미구현. search.naver.com 은 받을 수 없어 그 페이지의 원인은 미확정 | float M · indent S |
| 4 | 느림 | CSS 있는 페이지로 다시 잼(0번 고친 경로): 스크롤 = `scroll` 처리기 페이지는 매 프레임 스타일+레이아웃 전체(yna 211·hani 89 ms/프레임), 그 밖은 전체 래스터(enwiki 45 중 42 ms). 타이핑 = 한 타마다 전체 다시(daum 96 ms). 로드 = 레이아웃(enwiki)·스타일(yna)·스크립트(daum). 라이브만: 첫 그림 전에 이미지까지 다 받음(`navigation.rs` 213–233), `fetch`/XHR 이 메인 스레드 동기 | L |
| 5a | google Enter 무반응 | google 은 `textarea` + keydown 처리기가 `form.submit()` 을 부름(Chrome 에서 확인 — submit 이벤트 없이 이동). 우리 `<form>` 에 `submit`·`requestSubmit`·`element.form`·`form.elements`·`document.forms` 없음 | S |
| 5b | "Google 정보" 두 줄 | 폭 100% 자손이 shrink-to-fit 폭을 줄 폭으로 → flex-shrink(Chrome: 한 줄, 83 px) | S–M |
| 5c | 로그인 알약이 큼 | border-box `min-height` | S |
| 5d | 빈 단추 | `input type=submit` 의 `value` 라벨을 안 그림 | S |

### Chrome 비교 패턴 A–I — 진단 판정 (live-qa 6절)

| 패턴 | 판정 | 원인 → 7차 항목 |
|---|---|---|
| A. 아이콘이 네모 | 확인 | `mask`/`mask-image` 파싱만(배경색 + 마스크 아이콘 꼴) → 3f |
| B. `clip`/`clip-path` 미적용 | **기각** | 잘 그린다. 다만 `RENDERED` 목록에서 빠진 장부 오류로 `@supports (clip-path: …)` 가 거짓 → 0g |
| C. 여유 폭에서 꺾임 | 원인 둘 | google = 순환 퍼센트(5b) → 3d. github "Branche/s" = `white-space:nowrap` 무시 + `inline-flex` 를 블록으로 → 3a·3c |
| D. daum 겹침 | 새 원인 넷 | 여러 줄 글 세로 위치(N1) · float 새 줄을 잊음(N2) · BFC 가 float 를 안 피함 · nowrap 무시 → 3a·3b(BFC 는 8차 — D8) |
| E. apple | 확인(일부 추정) | 글로벌 내비 = 인라인 SVG → 3e · 히어로 가림 = 이미지 실제 크기 모름 → 8차(D8) · 겹침 169 = JS transform 갤러리(추정) |
| F. github | 새 원인 셋 | `inline-flex` 판정 · 인라인 SVG(로고·옥티콘) · 글자 크기 0 을 그림 → 3a·3c·3e |
| G. enwiki | 새 원인 셋 + A | 레거시 경로 공백 글·shrink-to-fit 합·box-shadow 안쪽 잘라내기 → 3c, 아이콘 → 3f |
| H. google 빈 단추·큰 알약 | 확인 | 5d·5c → 1b·1c |
| I. 회색 썸네일·google 로고 | **엔진**(캐시 공백 아님) | 스크립트가 넣은 `<img>` 를 받지 않음 → 8차(D8) · google 로고는 인라인 SVG → 3e |

**뿌리 하나**: 바깥 흐름 자식(absolute/float 등)이 하나라도 있으면 그 서브트리 전체가 레거시 레이아웃 경로로 간다 → 레거시 경로의 빈틈이 페이지 전체로 번진다(3c). 근본(네이티브 경로가 바깥 흐름 자식을 품기)은 L — 8차.

**덤 — 6차 enwiki 의심 확인**: 내장 Chromium 1280×800 첫 화면에서 enwiki 의 Main menu 는 햄버거 안에 접혀 있고 "Main page" 링크는 보이지 않는다(왼쪽은 목차). 6차 판정의 "Chrome 도 숨길 것" 의심이 맞다 → D6.

## 범위와 순서

단계마다 작업 세션 하나, 하위 부분마다 라벨·로컬 커밋(6차와 같은 방식). 각 단계 끝에 **라이브 스모크**(D5)를 사용자가 한 번 돌린다.

### 0단계 — 측정 정비 + 시작 경로 회귀 (약 2일) — 진단 순위 1
- **0a 시작 URL CSS 회귀 고치기**(#0): 시작 URL 도 창 안 이동과 같은 설치 경로(`install_document_with_links`)로. 두 경로가 다시 갈라지지 않게 하나로 합침. 테스트: 로컬 서버의 `<link>` 페이지를 시작 경로로 열어 계산값 확인. 이것을 먼저 고쳐야 다른 고침의 라이브 확인이 흐려지지 않는다.
- **0b `frame_replay` 정식화**: 진단 세션이 예제에 넣은 창 안 설치 경로를 정식으로(6차 이전 숫자와 비교할 땐 `MB_REPLAY_SHELL_LOAD=1`) + 7차 기준 숫자 다시 재기(타이핑·스크롤·로드).
- **0c probe "겹친 글 쌍" 열**: 글 상자끼리 겹치는 쌍(4px 미만 글도 센다 — 글자 크기 0 몫). 지금 daum 143·apple 169·enwiki 45. 3단계 지표.
- **0d 캐시 재생 지연 주입**(`MB_NET_CACHE_DELAY_MS` 같은 것): 라이브에서만 생기는 "첫 그림 대기·동기 fetch" 를 오프라인에서 재현. 4단계 지표.
- **0e 라이브 스모크 목록**(D5) 확정 — 진단 제안을 합쳐: 셸 시작 URL naver 의 CSS · naver 본문 · naver 검색칸 한글 · google·daum Enter · daum 카드 판 · enwiki 머리글 · daum·github 아이콘 · 스크롤 체감. → [`docs/live-smoke.md`](live-smoke.md)(0e).
- **0f 6차 측정 고치기**(D6): enwiki 기대 컨트롤, ⑥ 동결 목록.
- **0g `RENDERED` 장부**(패턴 B): `clip`·`clip-path` 를 목록에 넣어 `@supports` 가 참이 되게 + 테스트. XS.
- **완료(2026-12-06)** — [결과 — 0단계](#결과--0단계-2026-12-06).

### 1단계 — 폼·입력 (약 4–5일) — 진단 순위 2·5·10·13 일부
- **1a 폼 스크립트 API**(#5a, 순위 2): `form.submit()`(이벤트 없이 제출 — 명세), `requestSubmit(submitter)`(검증 + submit 이벤트), `element.form`, `form.elements`, `document.forms`. GET 쿼리 인코딩은 기존 암묵 제출 경로를 재사용. google 과 **daum** 검색 Enter 가 같은 길.
- **1b 버튼형 `<input>` 라벨**(#5d, 순위 13 일부): `type=submit|button|reset` 의 `value`(없으면 기본 라벨) 그리기, `white-space:pre`, 세로 가운데.
- **1c `box-sizing:border-box` 높이·`min-height`·`max-height`**(#2③·#5c, 순위 5): naver 칸 92→58 · google 알약 60→40 · enwiki 검색 42→32 · apple 히어로 684→580. 파급이 넓다 — 코퍼스 사각형 diff 를 다시 기준으로.
- **1d 상자 transform 표**(#2①②, 순위 10): 캐럿·조합 밑줄·IME 후보 창·`getBoundingClientRect` + 값 글자 원점이 같이 쓴다(에이전트 클릭은 이미 반영).
- 완료: google·daum 에서 "입력 + Enter → 검색 요청"(오프라인은 캐시 미스가 성공 신호), naver 검색칸 한글 조합이 글자 자리에, 빈 단추 0.

### 2단계 — 웹 데이터 객체 (약 2–2.5일) — 진단 순위 7
- **`FormData`·`Blob`·`navigator.sendBeacon`·전역 `Headers`** + `fetch`/XHR 본문이 이것들을 받음(#1, 6차 velog 첫 후보). 0a 를 고쳐도 naver 본문은 이것 없이는 빈다.
- 완료: naver 메인 본문이 라이브에서 그려짐(사용자 스모크 — 코퍼스는 `nlog2` 캐시 공백이라 못 잼), velog 콘솔 `Headers` 에러 0.
- **완료(2026-12-06)** — [결과 — 2단계](#결과--2단계-2026-12-06). `document.activeElement`(1단계에서 찾은 것)도 여기서 2e 로.

### 3단계 — 글·배치·그림 (약 10–12일, 작업 세션 둘) — 진단 순위 3·4·6·8·9·13 일부
**3-1 글·배치**(약 5–6일)
- **3a 글 그리기 셋**(순위 3): 여러 줄 글의 세로 위치·줄 간격(N1), 글자 크기 0 은 그리지 않기, `white-space:nowrap` 지키기(줄바꿈 계산과 래스터 둘 다 — 지금 cosmic-text 기본 줄바꿈이 낱말 안에서도 끊음).
- **3b float 둘 + `text-indent`**(순위 4, #3): float 뒤 새 줄을 기억(N2), 공백 사이 float 이 한 점에 쌓임, `text-indent` 구현.
- **3c 레거시 경로의 빈틈 넷**(순위 6): 블록 자식 루프의 공백 글(G1a) · shrink-to-fit 블록 합(G1b) · `inline-flex`/`inline-grid` 판정(F1) · box-shadow 안쪽 잘라내기(G3). 바깥 흐름 자식 하나로 페이지 전체가 레거시로 가므로 파급이 크다.
- **3d 순환 퍼센트**(#5b, 순위 13 일부): google "Google 정보" 두 줄.
- 완료: 0c "겹친 글 쌍" 감소(daum·apple·enwiki), 코퍼스 사각형 diff 를 다시 기준으로.

**3g 인라인 이어 쓰기**(약 2–3일 — 3-1 끝 스모크에서 찾음, 사용자 "3g 먼저 넣기"로 3-2 앞에)
- 감긴 글 노드 하나 = 사각형 상자 하나라서, 링크 뒤 글이 남은 폭에 안 들어가면 통째로 다음 줄로 내려가고, 그 뒤 인라인은 새 줄 x=0 에서 시작했다. 다음 줄은 공백으로 시작했다. 링크·굵은 글이 섞인 모든 문단에 닿는다(enwiki 첫 문단).
- 고칠 것: 글이 지금 줄의 남은 폭을 먼저 채우고 그다음 줄로 감김, 다음 인라인은 마지막 줄 끝에서 이어짐, 감긴 줄 앞 공백 없앰. 링크가 두 줄에 걸치면 줄마다 사각형·히트.
- 방식: 인라인 흐름을 평범한 인라인 요소(`<a>`·`<b>`·`<span>` — 제 크기 없음) 속까지 펴서 글·원자·요소 시작/끝 조각으로 줄에 담고, 안 들어가는 글은 cosmic-text 가 끊는 자리에서 자른다. 레이아웃 트리 모양은 그대로 두고 **줄에 걸친 노드는 줄마다 상자 하나**(스타일 노드 사본 — 글 조각은 그 줄의 글만). 그리기·히트·링크 사각형은 손대지 않아도 되고, `getBoundingClientRect` 는 합집합·`getClientRects` 는 줄마다, 에이전트는 첫 줄 조각을 누른다.
- 밖: 크기 재기(min-/max-content — 3d 그대로), 글꼴 없는 단위 테스트(줄을 끊지 않음 — 예전 그대로), `white-space` 가 `normal` 이 아닌 글, 줄 안 세로 정렬(위 맞춤 그대로).
- 완료: 합성 재현(링크 뒤 글이 첫 줄을 채우고 `#l2` 가 둘째 줄 "fifteen" 뒤) + 두 줄 링크 사각형·히트 + `text-indent` + `nowrap` 조각 + `<b>`/`<a>` 섞인 문단 테스트, 코퍼스 ①–⑦ `r6-final` 대비 회귀 없음.
- **완료(2026-12-06)** — [결과 — 3g단계](#결과--3g단계-2026-12-06).

**3-2 그림**(약 5–6일)
- **3e 인라인 SVG 그리기**(순위 8): github 로고·옥티콘, apple 글로벌 내비 글, google 로고. 최소 범위 — `path`·`rect`·`circle`·`line`·`polygon`, `fill`/`stroke`/`currentColor`, `viewBox`. 그라디언트·필터·`<text>` 는 밖.
- **3f `mask-image`**(순위 9): 배경색 + 마스크 아이콘 꼴. `url()` 이미지 하나 + `mask-size`/`-position`/`-repeat` 기본, 알파 마스크.
- 완료: 다섯 사이트 Chrome 비교를 다시 찍어 패턴 A–I 표의 줄마다 고쳐짐/남음 기록.

### 4단계 — 성능 (D4 가) — 진단 순위 11 + 라이브 몫
- **4a 스크롤 블릿 + 스크롤 뒤 hover 묶기**(순위 11): 이미 그린 화면을 옮기고 새로 드러난 띠만 래스터. enwiki 스크롤 프레임 래스터 몫 42 ms → 목표 ≤16 ms, 사이 스파이크 p95 232 → 11.
- **4b 첫 그림을 하위 리소스 뒤로 미루지 않기**: 시트·글꼴·동기 스크립트 뒤 첫 그림, 이미지는 오는 대로(0d 로 잼).
- **4c 비동기 `fetch`/XHR**: 메인 스레드를 막지 않게.
- **4e daum 타이핑**(D9 가): 한 타에서 전체 다시 하기를 부르는 것을 잰다(우리 값 변경 무효화 대 페이지 스크립트의 DOM·스타일 변경). 우리 탓이면 "입력칸 값만 바뀐 프레임은 스타일·레이아웃을 건너뛰고 그 칸만 다시 그림" 빠른 길(스크립트가 DOM 을 건드리면 지금 길로). 원인 확인 0.5일 + 빠른 길 1–2일(해당할 때만).
- 8차로(D4): 부분 다시 스타일·레이아웃(순위 14) — `scroll` 처리기 페이지 스크롤(yna 211·hani 89 ms/프레임)과 타이핑 한 타(daum 96 ms)의 가장 큰 몫이지만 설계가 필요.

### 5단계 — 빈 시작 화면 (D3)
- URL 없이 `mb-shell` 을 띄우면 지금은 옛 "Chrome 새 탭 흉내"(`mb-page/src/state/boot.rs` `sample_html` — "mini browser" 글자·회색 검색 알약·타일 넷)가 나온다. 아이덴티티 시안(아티팩트 "Agent Browser design")의 이름·마크·색·글꼴과 맞지 않는다.
- **시안에는 시작 화면 전용 보드가 없다.** 가까운 것은 보드 6 "No agent attached"(에이전트 없는 평범한 브라우저 — 회색 "No agent" 알약, 오른쪽 "Plain browser for now / Let an agent attach…" 카드)와 보드 4 의 "Attach over HTTP" 카드, 보드 1 의 마크·색·글꼴.
- 그래서 먼저 시안에 **"11 · Start page" 보드**를 그려 사용자 확인을 받고(D3), 그다음 `sample_html`/`sample_css` 를 그 시안대로 바꾼다. 시안 원칙 "우리 엔진이 그릴 수 있는 것만 — 사각형·둥근 모서리·1–2px 선·글자, 그림자·흐림 없음"을 지킨다.
- 들어갈 후보: 마크 + "Agent Browser", 주소 입력 안내, 최근/바로가기(선택), "에이전트 붙이기" 카드(엔드포인트·설정 명령 복사 — `mb-shell` 에도 붙일지 D3).
- **시안 완료(2026-12-06)**: 아티팩트 보드 "11 · Start page"(`Start.dc.html`). 창 틀은 보드 6 과 같고(탭 "New tab", 빈 주소창에 파란 포커스 테두리, "No agent" 알약), 본문은 왼쪽 마크 + "Agent Browser" + 한 줄 안내 · 그 아래 "Recent" 목록(이름 + 고정폭 URL 3줄, 첫 실행엔 목록 없이 안내 한 줄만) · 오른쪽 "Let an agent drive" 카드(엔드포인트 · "Copy setup command" · "이 기기만 연결, 토큰은 클립보드로만").
- **결정(2026-12-06, 사용자 "최근 방문 목록 있으면 좋을듯 / 에이전트 붙이기 카드도 필요할거고")**: 최근 방문 목록과 에이전트 붙이기 카드 **둘 다 넣는다**.
- 이 결정으로 5단계에 새로 생기는 일(지금 코드 기준, 2026-12-06 확인):
  - **방문 기록 저장이 없다.** `mb-shell` 에 history/recent 코드가 없다. 최근 N 개(제목 + URL)를 사용자 데이터 폴더의 작은 파일에 남기고 시작 화면이 읽는다. 에이전트가 연 페이지는 파란 점(시안 문구). 비공개 창·지우기 같은 건 7차 밖.
  - **HTTP 붙이기는 `mb-mcp` 에만 있다** — `mb-mcp --window --http`(기본 포트 7333, `/mcp`, 실행마다 무작위 토큰 · `MB_MCP_TOKEN`). `mb-shell` 에는 MCP 서버가 없다. 카드 동작 — **결정(2026-12-06, 사용자 "권고대로 진행해줘")**: `mb-mcp --window --http` 창의 시작 화면은 진짜 엔드포인트 + 설정 명령 복사, `mb-shell` 의 시작 화면은 같은 카드 모양으로 "`mb-mcp --window --http` 로 띄우면 붙일 수 있다"는 안내 + 그 실행 명령 복사(셸에 MCP 서버를 넣는 일은 7차 밖). 남은 확인 하나: 클립보드 복사가 셸에 있는지(5단계 시작 때 — 없으면 명령을 선택 가능한 고정폭 글로 보여 주고 복사는 그다음).
  - 노력: 5단계 구현 1일 → **약 2–3일**(기록 저장 + 카드 동작).

## 결과 — 0단계 (2026-12-06)

작업 세션 하나. 하위 부분마다 로컬 커밋과 코퍼스 라벨을 남겼다. 모두 오프라인(`MB_NET_CACHE_OFFLINE=1`)으로 돌렸고 실사이트에는 가지 않았다. 테스트 1678 → **1682**(+4), clippy·fmt 깨끗. 7차 기준 라벨은 **`r7-base`**.

| 부분 | 커밋 | 라벨 | 테스트 | 무엇 |
|---|---|---|---|---|
| 0a | `015417f` | `r7-s0a` | 1680 | 시작 URL 도 창 안 이동과 같은 설치 길(`land_load`) |
| 0g | `e4ea96f` | `r7-s0g` | 1681 | `clip`·`clip-path` 를 `RENDERED` 에 |
| 0c | `1ae7adf` | `r7-s0c` | 1681 | probe "겹친 글 쌍" 열 |
| 0f | `eef654b` | `r7-s0f` | 1681 | D6 — enwiki 기대 컨트롤, ⑥ 7차 목록·반응 정의 |
| 0d | `e969ad7` | `r7-s0d` | 1682 | `MB_NET_CACHE_DELAY_MS` |
| 0b | `49be20e` | — (예제만) | 1682 | `frame_replay` 기본 = 셸 시작 URL 과 같은 설치 |
| 0e·문서 | 이 절의 커밋 | `r7-base` | 1682 | [`live-smoke.md`](live-smoke.md), 이 절 |

테스트 수에 대해: 0a 의 verify 에서 "새 이름 12"로 나온 것은 새 테스트 2 + `live_qa` 의 `#[ignore]` 10(진단 세션이 넣은 실사이트 측정 — 총수에 넣지 않음)이다.

### 0a 시작 URL — 한 길로 합침

- 원인(진단 #0): 셸 시작 URL 은 `load_initial_state` 가 `BrowserState::new(…)` 로 문서와 `<style>` 시트만 넣었다. 5차 3c 부터 `<link>` 시트는 `link_sheets` 로만 들어가는데, 이 길은 그것을 버렸다. 창 안 이동(`commit_navigate`)은 `install_document_with_links` 를 탔다.
- 고침: `land_load(result, error_title, Landing::Push | Replace)` 하나로. 주소창 이동(Push), 새로고침(Replace), 시작 URL(Replace)이 모두 이 길을 탄다. 시작 쪽은 `initial_state(Option<String>)` 로 나눠 테스트가 그대로 부를 수 있게 했다(`load_initial_state` 는 `initial_state(env::args().nth(1))`).
- 테스트 둘(`script_loading.rs`): 로컬 서버의 `<link>` 페이지를 시작 경로로 열면 계산값(`color`·`margin-top`)이 시트 값이고 화면에도 그 색이 그려진다 · 시작 URL 이 실패하면 창 안 이동과 같은 오류 페이지.
- 같이 바뀐 것: 새로고침도 `land_load` 를 타서, 주소창이 리디렉트 뒤 최종 URL 을 보인다(창 안 이동과 같음).
- **코퍼스 변화 0.** probe·에이전트는 처음부터 `navigate` 를 썼다. 그래서 6차까지 코퍼스는 이 회귀를 못 봤다. 라이브 확인은 [스모크](live-smoke.md) 1번(사용자).

### 0g `clip`·`clip-path`

- `RENDERED` 에 둘을 넣었다. 다만 `@supports` 는 값이 우리가 그리는 꼴일 때만 참이다 — `inset()`·`rect()`·`auto`/`none` 등. `circle()`·`polygon()`·`url()` 은 그리지 않으니 거짓 그대로. 테스트 1.
- 코퍼스(`r7-s0g` 대 `r7-s0a`): `parse_only` 열만 17곳에서 줄었다 — 이 두 선언이 이제 "그리는 속성"으로 세어진다(apple 1666→1639 · github 2903→2863 · yna 1798→1777 · enwiki 594→588 · rustlang 177→168 …). 요소 diff 0, ①–⑥ 그대로.

### 0c 겹친 글 쌍 (3단계 지표)

- 열 `texts7` · `text_overlap7` · `text_overlap7_kinds`(size0/dup/stack/other), 쌍 목록은 사이트마다 `overlap.txt`. 1280px, 페이지 전체 표시 목록 기준.
- 글 상자 = 명령의 원점 + 폭(`measure_text_width`, 줄바꿈 폭으로 자름) + 래스터가 실제로 그리는 크기 한 줄(`painted_font_size` — 지금은 글자 크기 0 도 8px 로 그린다, 그래서 센다. 3a 가 0 을 안 그리게 하면 숫자도 따라 준다). 빼는 것: 빈 글, 투명 색, 2×2 보다 작은 clip 안 글(sr-only), clip 밖 몫. 작은 쪽 상자의 30% 이상 겹치면 한 쌍.
- 종류: `size0` 한쪽의 계산 크기 4px 미만 · `dup` 같은 글이 같은 원점(1px 안) · `stack` 다른 글이 같은 원점 · `other` 나머지.

| 사이트 | 글 | 겹친 쌍 | size0 | dup | stack | other |
|---|---:|---:|---:|---:|---:|---:|
| apple | 228 | **169** | 0 | 41 | 39 | 89 |
| daum | 318 | **102** | 1 | 1 | 77 | 23 |
| enwiki | 2338 | **45** | 0 | 0 | 45 | 0 |
| korea-kr | 205 | 6 | 0 | 0 | 0 | 6 |
| kakaocorp | 95 | 5 | 0 | 0 | 1 | 4 |
| kowiki | 2090 | 3 | 0 | 0 | 0 | 3 |
| 나머지 14곳 | | 0 | | | | |

분류(쌍 목록을 읽고):
- **enwiki 45** = 꼬리말 링크 10개가 한 점 (44, 13736) 에 쌓임 → C(10,2) = 45. 진단의 float 쌓임(N2, 3b).
- **daum 102**:
  - stack 77 — 공지 롤링 목록 두 점에 36 · 위쪽 서비스 링크가 (104,170) 한 점에 15(+ 옆 "지도" 와 other 6) · 건너뛰기 링크가 화면 위(y −956 근처)에 14 · 기타.
  - other 23 — N1 여러 줄 제목이 탭·숫자와 겹침, 판 제목과 첫 탭("스포츠"×"오늘의 소식"), 날씨 미세/초미세, LIVE 짝.
  - size0 1("다음페이지 보기" 0px) · dup 1(LIVE).
  - 건너뛰기 링크 14 쌍은 화면 밖(y<0)이라 사람 눈에는 안 보인다. 3단계에서 목표를 걸 땐 이 몫을 따로 본다.
- **apple 169** — 미디어 갤러리 캡션이 두 점((466,5462)·(680,5561))에 쌓임(stack 39 + dup 18), other 89 는 캡션이 이웃과 겹치거나 큰 머리글(y 5011·5056).
- korea-kr 6(같은 글이 5px 어긋나 두 번 — 장식용 그림자 글로 보임 · 화면 위 건너뛰기 링크) · kakaocorp 5(꼬리말 y 10670) · kowiki 3(인라인 줄 5054/5063).
- 진단 문서의 숫자(daum 143 · github 2 · hani 1)는 `live_qa overlap` 이 다른 창 폭·규칙(4px 미만 제외)으로 잰 것이라 이 열과 바로 비교하지 않는다. 3단계는 이 열로 본다.

### 0f 6차 측정 고치기 (D6 — 7차 기준부터)

- `scripts/compat-sites.tsv`: enwiki `link:main page` → `button:main menu`. probe 에서 enwiki 기대 컨트롤 2/3 → 3/3.
- ① 못 맞춤: `r6-final` 4/20(naver·hani·velog·enwiki) → **7차 기준 3/20**(naver·hani·velog). `r6-final` 의 `elements.txt` 를 새 목록으로 다시 판정해도 3/20 — 엔진이 아니라 정의가 바뀐 몫이다. 6차 판정 문서는 그대로 둔다.
- ⑥: 새 목록 `scripts/compat-shadow-mdn-r7.tsv`(6개 — mdn CSS 가 1280px 에서 숨기는 셋을 뺌), 입력칸은 클릭 뒤 포커스를 가지면 반응으로 셈. 새 열 `shadow7_found/_reached/_reacts` = **6/6 · 6/6 · 6/6**(Filter sidebar 는 포커스로). 옛 `shadow_*` 열은 6차 정의 그대로 남겨 `r6-final` 과 같다.

### 0d 캐시 재생 지연 (4단계 지표)

- `MB_NET_CACHE_DELAY_MS=N`: 캐시 재생의 답 하나마다(맞음·오프라인 미스 둘 다) N ms 쉬고 돌려준다. 쉰 횟수는 `SurveyCacheStats.delayed`, `frame_replay` 가 "K cache answers held" 로 찍는다. 테스트 1.
- 첫 그림 = `frame_replay` 의 로드(셸 시작 URL 과 같은 `initial_state`) + 첫 프레임. 800×600@2x, 3회 중앙값, ms:

| 사이트 | 지연 0 | 지연 50 | 지연 100 | 쉰 답 수 | 로드 몫 0 → 100 | 첫 프레임 0 → 100 |
|---|---:|---:|---:|---:|---:|---:|
| enwiki | 463 | 1196 | 1835 | 32 | 116 → 1255 | 346 → 580 |
| daum | 835 | 1819 | 2432 | 136 | 705 → 2304 | 131 → 128 |
| naver | 147 | 1066 | 1843 | 30 | 133 → 1826 | 14 → 16 |
| github | 415 | 1328 | 2112 | 74 | 201 → 1897 | 213 → 213 |

- 읽기: 로드 몫이 지연 1ms 마다 11–18ms 늘어난다 — 첫 그림 전에 **차례로** 기다리는 답이 11–18 개라는 뜻(나머지는 겹쳐서 받음). 라이브 왕복이 50–100ms 면 첫 그림이 1–2.5 초 — 사용자가 본 "첫 그림 대기"와 맞는 크기. 4b 의 목표는 이 기울기를 줄이는 것.
- enwiki 는 첫 프레임 몫도 지연 따라 는다(346 → 580). 첫 프레임 안에서도 무언가를 받아 기다린다는 뜻 — 4b 에서 볼 것.

### 0b 7차 기준 — 타이핑·스크롤·로드

- `frame_replay` 기본 = `initial_state(Some(url))`(0a 뒤 셸 시작 URL 과 같은 설치). `MB_REPLAY_SHELL_LOAD=1` 은 0a 전 셸 길(`link_sheets` 없음, 6차 이전 숫자와 비교할 때만). 새 출력: 로드 ms · 첫 그림 · `MB_REPLAY_OPEN_ONLY=1`(첫 그림까지만).
- 모두 release, 오프라인, 다른 빌드 없을 때, 3회 중앙값.

스크롤 (`frame_replay URL - -`, 800×600@2x, ms/프레임):

| 사이트 | 스크롤 입력 중앙값 | p95 | 사이 프레임 p95 | 목록 몫 | 래스터 몫 |
|---|---:|---:|---:|---:|---:|
| enwiki | 43.8 | 260.3 | 224.1 | 3.2 | 40.6 |
| yna | 211.9 | 216.6 | 208.1 | 202.7 | 9.2 |
| hani | 87.9 | 92.6 | 64.8 | 81.6 | 6.1 |
| daum | 15.2 | 19.1 | 1.7 | 2.7 | 12.5 |

- enwiki 입력 p95 는 셋 중 하나가 45.9 로 갈렸다(260.3·264.4·45.9) — 스파이크가 입력 프레임에 걸리느냐에 따라. 4a 의 지표는 래스터 몫(40.6)과 사이 프레임 p95(224.1)로 본다.
- yna·hani 는 목록 몫(스크롤 처리기 → 다시 스타일·레이아웃)이 거의 전부 — D4 로 8차.

타이핑 ("안녕하세요" 다섯 타, ms/타):

| 사이트 · 칸 | 중앙값 | p95 | 목록 몫 | 래스터 몫 |
|---|---:|---:|---:|---:|
| daum `#q` | 100.0 | 101.4 | 93.7 | 6.3 |
| google `textarea[name=q]` | 23.8 | 25.1 | 21.9 | 1.9 |

- naver `#query` 와 enwiki 검색칸은 `frame_replay` 의 800px 창에서 못 잰다: naver 칸 가운데가 x 978(창 밖 — 페이지 최소 폭이 더 넓음), enwiki 칸은 좁은 폭에서 접혀 상자가 0. 이 둘은 창 폭을 넓히는 옵션이 생길 때까지 기준에서 뺀다.

로드 (`profile_load`, ms — 이동 · 스크립트 합 · 첫 뷰(스타일 / 레이아웃 / 표시 목록) · 둘째 뷰):

| 사이트 | 이동 | 스크립트 | 첫 뷰 | 스타일 | 레이아웃 | 목록 | 둘째 뷰 |
|---|---:|---:|---:|---:|---:|---:|---:|
| enwiki | 24.7 | 48.1 | 270.3 | 28.1 | 236.6 | 2.8 | 207.7 |
| yna | 51.3 | 195.7 | 220.5 | 122.9 | 88.3 | 2.4 | 189.0 |
| github | 39.5 | 97.9 | 183.3 | 56.8 | 123.8 | 1.3 | —(캐시 맞음) |
| daum | 15.5 | 638.9 | 103.2 | 17.4 | 81.3 | 3.0 | 76.8 |
| naver | 22.1 | 60.3 | 5.0 | 2.1 | 2.7 | 0.1 | — |

- 진단 때 숫자(enwiki 래스터 42 · 사이 p95 232 · yna 211 · hani 89 · daum 타이핑 96)와 같은 크기 — 진단 세션도 창 안 설치 길로 쟀다.
- naver 는 본문 모듈이 `nlog2` 캐시 공백으로 실패해 첫 뷰가 5ms 다. 2단계 뒤에도 캐시에 `nlog2` 가 없으니 오프라인 숫자는 그대로일 것이다.

### 코퍼스 — `r6-final` 대비

`r7-s0d`(엔진 변경이 모두 들어간 마지막 라벨)를 `r6-final` 과 지표 열로 비교했다(`compat-compare.py --base-columns`, 시간 열 제외).

- ① 못 맞춤 4/20 → 3/20 — 0f 의 정의 변경 몫(enwiki). 엔진 몫 0.
- ②′(숨김·화면 밖 x·`intercepted6`) · ②s · ③ · ④ · 옛 ⑥ · `dom_nodes6`: 그대로.
- `parse_only`: 17곳 감소 — 0g 몫(위).
- 새 열: `texts7`·`text_overlap7`·`text_overlap7_kinds`(0c) · `shadow7_*`(0f).
- 늘 있는 잡음 둘: mdn 의 Glean 핑 UUID(`observation.txt`·`console.txt`, 매번 다름 — compare 가 1 로 끝나는 이유), yna `offline_miss` 30/31(타이머에 걸린 광고 요청 하나 — `r6-wake-2a/2b` 도 31).
- ⑦(같은 세션 교대 — r6-final 엔진 probe 를 따로 빌드해 A×5 B×5 A×5 B×5, 각 값은 probe 의 5회 최소, 표는 10회 최소, ms):

| 사이트 | `r6-final` | `r7-s0d` | 비 |
|---|---:|---:|---:|
| enwiki | 209.3 | 209.5 | 1.001 |
| github | 149.8 | 149.1 | 0.995 |
| yna | 183.7 | 184.0 | 1.002 |
| apple | 69.5 | 69.6 | 1.001 |

  요소 수도 넷 다 같다. 0단계는 레이아웃 시간에 영향 없음(예상대로 — 엔진 쪽 변경은 셸 설치 길과 `@supports` 판정뿐).

회귀 없음. 문서 커밋 뒤 `scripts/verify.sh r7-base --base r7-s0d --corpus-base r7-s0d --added-tests --base-columns --corpus` — 1682 통과, clippy·fmt 깨끗, 코퍼스 차이는 mdn 잡음 둘뿐. `r6-final` 대 `r7-base` 직접 비교: 차이 21 = `parse_only` 17(0g) + enwiki 기대 컨트롤 2(0f) + mdn 잡음 2.

### 0e 라이브 스모크

[`docs/live-smoke.md`](live-smoke.md) — 9개 항목(D5 + 진단 제안 (d)), 단계마다 통과해야 할 줄. 0단계 끝에는 1번(시작 URL CSS)만 통과하면 된다.

**0단계 끝 스모크(2026-12-06, 사용자 — 셸 시작 URL `https://www.naver.com/`, 스크린샷은 저장소에 넣지 않음)**:

| # | 결과 | 메모 |
|---|---|---|
| 1 | **통과** | 페이지 CSS 가 들어옴 — 가운데 둥근 초록 테두리 검색 상자(폭 약 450px), 가장자리 여백 0, 그 아래 구분선. 0a 전의 "작은 기본 입력칸 + UA 여백" 이 아님. 주소창 재이동 같은 모양 확인은 아직(창 안 이동은 원래 정상 길) |
| 2–9 | 아직 | 0단계 범위 밖 |

같은 화면에서 본 다음 단계 몫(예상대로): 본문 없음(2단계 — `nlog2`/`FormData`) · 검색 상자가 높음(약 82px, Chrome 58 — 1c border-box) · 로고·검색 단추 아이콘 없음(3단계 그림 쪽 후보 — 1단계 뒤 다시 봄).

### 정할 것 (사용자)

- **D2 숫자 목표.** 기준값이 나왔으니 정할 수 있다. 제안(권고):
  - 겹친 글 쌍(3단계): enwiki 45 → 0, daum 102 → 화면 안 몫(88) 의 절반 이하, apple 169 → 절반 이하.
  - 스크롤(4a): enwiki 래스터 몫 40.6 → ≤16, 사이 프레임 p95 224 → ≤16(설계의 "232 → 11" 을 이 기준으로).
  - 첫 그림(4b): 지연 100ms 에서 enwiki 1835 · daum 2432 · naver 1843 · github 2112 → 각각 절반 이하.
  - 타이핑: 목표 없음(8차 — D4). 회귀 금지만.
  - 라이브 스모크: 단계별 표 그대로.

**결정(2026-12-06, 사용자 "권고대로")**: 위 숫자 목표 그대로 — 7차 판정은 이 표와 코퍼스 ①–⑦ 회귀 금지(`r6-final`)로 한다.

## 결과 — 1단계 (2026-12-06)

작업 세션 하나. 하위 부분마다 로컬 커밋과 코퍼스 라벨을 남겼다. 모두 오프라인(`MB_NET_CACHE_OFFLINE=1`)으로 돌렸고 실사이트에는 가지 않았다. 테스트 1682 → **1699**(+17 = 새 테스트 11 + `live_qa` 의 `#[ignore]` 를 뗀 6), clippy·fmt 깨끗. 1단계 끝 라벨은 **`r7-s1`**.

| 부분 | 커밋 | 라벨 | 테스트 | 무엇 |
|---|---|---|---|---|
| 1a | `0932381` | `r7-s1a` | 1688 | `form.submit()`·`requestSubmit()`·`element.form`·`form.elements`·`document.forms` + 키보드 이벤트 `keyCode` 등 |
| 1b | `daedd35` | `r7-s1b` | 1690 | 버튼형 `<input>` 라벨 그리기 |
| 1c | `8a55648` | `r7-s1c` | 1693 | `box-sizing:border-box` 의 `height`·`min-height`·`max-height` |
| 1d | `1c78168` | `r7-s1d` | 1699 | 상자 transform 표(캐럿·조합 밑줄·IME 자리·`getBoundingClientRect`·값 글자 원점) |
| 문서 | 이 절의 커밋 | `r7-s1` | 1699 | 이 절, `AGENTS.md`·`history.md` 테스트 수 |

`live_qa.rs` 의 진단 `#[ignore]` 10 개 중 6 개를 뗐다(1a `script_submit_from_enter_handler_navigates` · 1b `submit_input_paints_its_label` · 1c `border_box_height_includes_padding_and_border` · 1d `caret_follows_a_transformed_field`·`caret_row_matches_the_value_row`·`bounding_rect_includes_translate`). 남은 4 개는 뒤 단계 몫이다(2단계 `logger_globals_exist` · 3단계 `floats_between_whitespace_sit_side_by_side`·`percent_width_descendant_does_not_squeeze_flex_siblings`·`text_indent_moves_the_first_line`).

### 1a 폼 스크립트 API

- `HTMLFormElement.prototype.submit` = 이벤트·검증 없이 제출(명세). 활성화 큐에 새 종류 `SUBMIT_SILENT` 를 넣고, 호스트 쪽은 `ActivationAction::Submit { form, submitter, event }` 하나로 받는다 — 암묵 제출(Enter)·단추 클릭과 같은 `try_submit_form` 길(정책 게이트·GET 쿼리 인코딩 그대로).
- `requestSubmit(submitter?)`: submitter 가 제출 단추가 아니면 `TypeError`, 다른 폼 것이면 `NotFoundError`. 그다음 검증(`invalid` 이벤트) → 취소 가능한 신뢰 `submit` 이벤트(`event.submitter`) → 막히지 않으면 제출. 검증은 `required` 만 본다(글칸·textarea·체크박스·라디오 묶음·select; `novalidate`·`formnovalidate`, `disabled`·`readonly` 는 뺌). `checkValidity`·`reportValidity` 도 같은 판정.
- `element.form`(input·button·select·textarea·fieldset·output·object), `form.elements`(라이브 — 폼 주인이 이 폼인 listed 요소, `input type=image` 제외)·`form.length`, `document.forms`. 태그별 프로토타입 표에 위 여덟 태그를 더했다.
- **바뀐 동작 둘**(테스트로 고정):
  - 단추를 눌러 제출하면 그 단추의 `name=value` 가 쿼리에 들어간다(명세 — 전엔 빠졌다). `formaction`·`formmethod` 도 그 단추 것이 이긴다.
  - 키보드 이벤트에 `keyCode`·`which`·`charCode`·`code`·`location`·`repeat`·`isComposing`·수정 키 false 가 생겼다. google 의 Enter 처리기는 `e.keyCode === 13` 을 본다 — 이것이 없어 처리기가 아무 일도 안 하고 우리 암묵 제출이 대신 돌았다(첫 테스트가 그걸 잡았다).
- 에이전트 시나리오(새 예제 `mb-agent` `agent_search URL SELECTOR TEXT` — MCP `type` + `submit` 과 같은 `AgentBrowser::type_text`, 오프라인 강제):
  - google `textarea[name=q]` "안녕 abc" → 주소창 `https://www.google.com/search?q=%EC%95%88%EB%85%95+abc&sca_esv=…` — **검색 요청 나감**(캐시 미스가 성공 신호).
  - daum `#q` → `https://search.daum.net/search?w=tot&DA=YZR&t__nil_searchbox=btn&q=…&q=…` — **나감**. `q` 가 두 번인 것은 daum 처리기가 `submit()` 전에 숨은 `q` 를 하나 더 붙이기 때문(페이지 자신의 DOM — 우리 몫 아님).
  - 기본 승인 정책(`deny`)에선 daum 이 다른 출처(`search.daum.net`)라 거절된다 — 정책대로. 예제는 "페이지가 요청했는가" 를 보려고 `auto` 로 돈다.
- 코퍼스(`r7-s1a` 대 `r7-base`): 차이 0(mdn 잡음만).

### 1b 버튼형 `<input>` 라벨

- `type=submit|reset|button` 은 `value`(없으면 "Submit"/"Reset"/"") 를 상자 가운데에 그린다 — 줄바꿈 없음(`white-space:pre` 처럼), 세로는 반 행간으로 가운데, 라벨이 상자보다 넓으면 왼쪽 맞춤. 고유 폭은 라벨 폭(`measure_text_width`) + padding.
- UA 기본: 이 셋은 글칸의 폭 200 을 쓰지 않고 회색(239) 배경 + `padding: 1px 6px`.
- google 오프라인: "Google 검색" 104×38 · "I'm Feeling Lucky" 134×38(Chrome 107×36 · 143×36). **빈 단추 0.**
- 코퍼스(`r7-s1b` 대 `r7-s1a`): `texts7` google 13→15(그 두 라벨) · d2 166→167("구독신청" 단추). 나머지 0.

### 1c `box-sizing:border-box` 높이

- `height_value`(`layout/properties.rs`)가 border-box 면 선언값에서 세로 padding + border 를 뺀다(0 아래로는 안 감). `min-height`·`max-height`·aspect-ratio 의 폭 계산이 모두 이 함수를 지나 같이 맞는다(aspect-ratio 가 padding 을 두 번 세던 것도 같이 고쳐짐). taffy 경로(flex·grid)는 원래 맞았다.
- 한계: 퍼센트 padding 은 여기서 0 으로 친다(높이를 정하는 시점에 폭 기준을 안 넘김). 코퍼스에서 걸린 곳은 못 봤다.
- 오프라인 측정(목표와 같음): naver `#query` **58**(92) · google `a.gb_A` 알약 **40**(60) · enwiki `#searchInput` **32**(42) · apple `.tile-wrapper`(min-height 580) **580**(684).
- 코퍼스(`r7-s1c` 대 `r7-s1b`, 차이 28 — 요소 목록 diff 는 전부 0, 관찰 diff 는 좌표뿐):

| 사이트 | 바뀐 것 | 왜 |
|---|---|---|
| apple | 문서 높이 6879→6183 | 히어로 타일들 684→580 등 border-box `min-height` |
| kakaocorp | 문서 높이 10810→8310 | `div.cont_home` 안 판들이 줄어 본문 9576→7076. `elements.txt` 같음. 어느 판이 얼마인지 하나하나 대조하진 않았다 |
| daum | 문서 높이 4810→4574 · `text_overlap7` 102→**97**(other 23→18) · `viewport_elements` 49→53 · `unreachable.txt` 한 줄 교체 | 판 높이가 줄어 위쪽 판끼리 덜 겹침 · 첫 화면에 요소 넷 더 들어옴 · 뉴스 목록 한 링크가 덮이고 다른 한 링크가 풀림(개수 같음) |
| github | 문서 높이 6742→6720 · `text_cut` 16→23 · `text_hidden` 24→27(other 2→5) · `texts7` 453→450 | UnderlineNav 탭 라벨: 글 상자 21px 이 18px span 클립 안에 — 3px 잘림이 새로 셈에 듦(옛 "299" 같은 숫자 잘림은 사라짐). 화면에선 글자 아래 3px |
| yna | 문서 높이 12916→12743 · `text_cut` 29→25 | 칸 높이가 맞아 잘림 넷 풀림 |
| enwiki · korea-kr · mdn · rustlang | 문서 높이 −10 · −33 · −27 · −60 | 검색칸·단추 높이 |

- github `text_cut` +7 은 숫자로는 나빠졌지만 원인은 span 이 border-box 선언대로 18 로 줄어든 것 — 그 안에 줄 높이 21 의 글 상자를 어떻게 넣느냐가 3단계(글) 몫이다. Chrome 화면과 나란히 대 보진 않았다. 회귀로 보지 않았다.

### 1d 상자 transform 표

- `view::TransformTable`(`view/transforms.rs`): 레이아웃 트리를 한 번 걸어 상자마다 루트부터 쌓인 그리기 행렬(`render::transform_for` 를 표시 목록과 같은 순서로 합성)을 담는다. 단위 행렬이 아닌 것만, 요소의 첫 상자가 대표. `DocumentView.transforms` 로 프레임마다 만든다(daum 0.10ms/프레임 중앙값 — `MB_PROFILE` `view::transforms`).
- 이 표를 읽는 곳: 캐럿 · 조합 밑줄 · IME 후보 창 자리(`field_caret_rect`) · 스크립트에 넘기는 사각형(`getBoundingClientRect` — `ElementRect.painted`). 값 글자 원점은 `render::field_text_origin` 하나를 값 그리기와 캐럿이 같이 쓴다. 축 정렬 행렬이면 캐럿 막대를 변환된 좌표의 사각형으로, 회전이면 `TransformGroup` 으로 그린다.
- `offsetWidth/Height` 는 레이아웃 크기 그대로(명세 — transform 무시), `getBoundingClientRect` 만 그린 자리. 에이전트 클릭 대상(`mb-agent` `index.rs`)은 원래 자기 걷기로 transform 을 반영했고, 사각형 변환만 같은 `transformed_bounds` 를 쓰게 했다.
- naver 오프라인(`live_qa caret`): "안" 글자 x 384 · y 203.2, 밑줄 x **384** · y 225.2 · 폭 18.2, 캐럿 **402.2** / 202.2, IME 자리 402.2 / 202.2. 전: 밑줄 738 · 캐럿 756.2(353px 오른쪽). **조합 글자·밑줄·캐럿이 한 자리.**
- 코퍼스(`r7-s1d` 대 `r7-s1c`): 차이 0(mdn 잡음만).

### 측정 — `r7-base` 대비

- **코퍼스 ①–⑥**: `compat-compare.py --base-columns r7-base r7-s1d` 차이 30 = 위 1b 의 `texts7` 2 + 1c 의 28(mdn 잡음 2 포함). ① 못 맞춤 3/20 · ②′ · ②s · ③ · ④ · ⑤ · ⑥(`shadow7_*` 6/6) 그대로.
- **0c 겹친 글 쌍**: daum 102 → **97**(1c — other 23→18), apple 169 · enwiki 45 · korea-kr 6 · kakaocorp 5 · kowiki 3 그대로. 3단계 목표 숫자는 이 열로 다시 본다.
- **⑦**(같은 세션 교대 — `r7-base`(=`5c35545`) 엔진 probe 를 임시 worktree 에서 빌드, A×5 B×5 A×5 B×5, 각 값은 probe 의 5회 최소, 표는 10회 최소, ms):

| 사이트 | `r7-base` | `r7-s1d` | 비 |
|---|---:|---:|---:|
| enwiki | 213.7 | 210.7 | 0.986 |
| github | 149.6 | 149.2 | 0.997 |
| yna | 184.4 | 183.7 | 0.996 |
| apple | 69.1 | 69.4 | 1.004 |

  요소 수·DOM 노드 수도 넷 다 같다. `style_layout_ms` 는 transform 표를 안 잰다 — 그 몫은 위 0.10ms.
- **0b 타이핑**("안녕하세요", `frame_replay`, release, 오프라인, 다른 빌드 없을 때). 처음 한 번 따로 잰 daum 이 100.0 → 104.0 으로 보여, `r7-base` `frame_replay` 를 따로 빌드해 같은 세션에서 base/head 를 셋씩 번갈아 다시 쟀다(중앙값의 중앙값, ms/타):

| 사이트 · 칸 | `r7-base` 중앙값 | `r7-s1d` 중앙값 | `r7-base` p95 | `r7-s1d` p95 | 래스터 몫 |
|---|---:|---:|---:|---:|---:|
| daum `#q` | 102.4 | 101.5 | 103.6 | 102.9 | 6.4 → 6.3 |
| google `textarea[name=q]` | 20.7 | 20.6 | 23.6 | 22.6 | 1.5 → 1.7 |

  회귀 없음. 0단계 표의 숫자(100.0 · 23.8)와의 차이는 세션 사이 흔들림이다.

문서 커밋(`4b17a9e`) 뒤 `scripts/verify.sh r7-s1 --base r7-s1d --corpus-base r7-s1d --added-tests --base-columns --corpus` — 1699 통과, clippy·fmt 깨끗, 코퍼스 차이 7 = mdn 잡음 2 + yna 타이머 광고 요청 하나(0단계에 적은 `offline_miss` 30/31 잡음 — 이번엔 그 스크립트가 돌아 `dom_nodes6` +1·`js_dynamic` 16/18·관찰 ID 한 칸 밀림까지 같이). 문서만 바꾼 커밋이라 엔진 몫 0.

### 찾은 것 (1단계 범위 밖)

- **`document.activeElement` 가 없다**(Document 에 — shadow root 쪽 흉내만 있음). 포커스 자체는 맞게 옮겨지지만 `frame_replay`·`live_qa` 의 "focus=false" 는 이것 때문. 스크립트가 이것으로 포커스를 확인하는 사이트가 있으면 깨진다. 2단계(웹 데이터 객체)와 같이 볼 만한 작은 일.
- github 탭 라벨 3px 잘림(위 1c) — 3단계 글 상자 높이와 같이.
- border-box 높이의 퍼센트 padding(위 1c 한계).

### 1단계 끝 스모크 (사용자 — [`live-smoke.md`](live-smoke.md) 1·3·4·5)

스크린샷은 실사이트 화면이라 저장소에 넣지 않는다. 사용자 2026-12-06.

| # | 결과 | 메모 |
|---|---|---|
| 1 | **통과** | naver 검색 상자가 페이지 CSS 대로(높이도 1c 로 약 58px). 주소창이 `www.naver.com/` 로 보여 재이동한 화면으로 보임 |
| 3 | **통과** | "안녕하세요" 글자·캐럿이 상자 안 글자 자리에 같이 있음(1d). 새로 본 것: 둥근 상자 뒤로 연회색 네모 모서리가 비침(바깥 상자 배경 또는 둥근 모서리 잘라내기 — 3단계 그림 쪽에서 봄) |
| 4 | **통과(이동)** · 결과 본문은 실패 | Enter → `/search?q=…` 로 이동(1a). 그러나 결과 페이지에 "Google 검색에 액세스하는 데 문제가 있으면 …" 한 줄만 그려짐 — 결과 본문이 없음. 원인 미확인(우리 스크립트 오류인지, 사이트의 스크립트 확인 단계인지). **봇 확인을 우회하는 일은 하지 않는다** — 터미널 로그로 우리 쪽 오류인지만 본다 |
| 5 | **통과** | Enter → `search.daum.net/search?…` 결과 페이지가 대체로 그려짐(광고·실시간 트렌드·검색 결과). 깨진 것: "관련" 낱말 칩 글이 아주 작음, 아이콘·스프라이트 조각, 회색 판 — 3단계 몫 |

사용자 체감(같은 때): **daum 검색칸 타이핑이 가장 느림**("프레임이 가장 떨어짐"). 0b 기준값 daum 한 타 약 100ms(목록 몫 94 — 한 타마다 스타일·레이아웃 전체)와 맞는다. 1단계 회귀는 아니다(102.4 → 101.5). D4 로 부분 다시 스타일·레이아웃은 8차 — 아래 D9 에서 다시 본다.

## 결과 — 2단계 (2026-12-06)

작업 세션 하나. 하위 부분마다 로컬 커밋과 코퍼스 라벨을 남겼다. 모두 오프라인(`MB_NET_CACHE_OFFLINE=1`)으로 돌렸고 실사이트에는 가지 않았다(naver `nlog2` 도 받지 않음). 테스트 1699 → **1712**(+13 = 새 12 + `live_qa` 의 `#[ignore]` 를 뗀 1), clippy·fmt 깨끗. 2단계 끝 라벨은 **`r7-s2`**.

| 부분 | 커밋 | 라벨 | 테스트 | 무엇 |
|---|---|---|---|---|
| 2a | `cb6aee9` | `r7-s2a` | 1702 | `Blob`·`File` |
| 2b | `a797a55` | `r7-s2b` | 1704 | `FormData` |
| 2c | `4d6ef28` | `r7-s2c` | 1706 | 전역 `Headers` + fetch·XHR 본문(`Blob`·`FormData`·`URLSearchParams`·버퍼·문자열) |
| 2d | `8f91953` | `r7-s2d` | 1708 | `navigator.sendBeacon` |
| 2e | `dc2ee46` | `r7-s2e` | 1710 | `document.activeElement`(1단계에서 찾은 것) |
| 완료 테스트 | `13ab432` | — | 1712 | naver 모양 모듈 그래프 테스트 + `logger_globals_exist` `#[ignore]` 뗌 |
| 문서 | 이 절의 커밋 | `r7-s2` | 1712 | 이 절, `AGENTS.md`·`history.md`·`gotchas/js.md` |
| 2f | `cb25504`·`952cd08`·`57fdba8` | `r7-s2f` | 1718 | `document.styleSheets`·`style.sheet`·`<style>` 시트 CSSOM 편집(2단계 끝 스모크 4에서 — [아래](#2f-documentstylesheets)) |

남은 진단 `#[ignore]` 는 3 개(3단계 몫 — `floats_between_whitespace_sit_side_by_side`·`percent_width_descendant_does_not_squeeze_flex_siblings`·`text_indent_moves_the_first_line`).

### 2a `Blob`·`File`

- 새 모듈 `js/web_data.rs` + `boot/web_data_boot.js`. `platform` 뒤에 등록한다(부트스트랩의 `TextEncoder`·`TextDecoder` 를 씀).
- `new Blob(parts, {type, endings})`: 문자열(UTF-8)·`ArrayBuffer`·타입 배열/`DataView`·`Blob` 조각. `type` 은 U+0020–U+007E 밖 글자가 있으면 `""`, 아니면 소문자. `endings: 'native'` 는 줄 끝을 `\n` 으로. 시퀀스가 아니면(`new Blob('abc')`) `TypeError`.
- `size`·`type`·`slice(start, end, contentType)`(음수 인덱스)·`text()`·`arrayBuffer()`·`bytes()`. 바이트는 객체 밖 `WeakMap` 에 둔다(페이지가 못 바꿈). `stream()` 은 없다.
- `File` 은 얇은 하위 클래스(`name`·`lastModified`·`webkitRelativePath`). `lastModified` 기본값은 엔진 시계의 `Date.now()`.
- 테스트 3. 코퍼스(`r7-s2a` 대 `r7-s1`): 차이 7 = mdn 잡음 2 + yna 타이머 광고 잡음(`r7-s1` 쪽이 그 스크립트가 돈 실행 — 0단계에 적은 것). 엔진 몫 0.

### 2b `FormData`

- 항목 목록 `[이름, 문자열 | File]`. `append`·`set`·`get`·`getAll`·`has`·`delete`·`entries`·`keys`·`values`·`forEach`·반복. `Blob` 값은 `File`("blob" 또는 준 파일 이름)이 된다. 반복자는 살아 있는 목록을 인덱스로 걷는다.
- `new FormData(form, submitter?)` 는 **1a 제출 경로와 같은 Rust 걷기**(`state::collect_form_data`)로 시작한다 — 스크립트가 보는 것과 제출이 보내는 것이 같다. Rust 훅 하나가 HTML 검사도 한다: 폼이 아니면 `TypeError`, submitter 가 제출 단추가 아니면 `TypeError`, 다른 폼 것이면 `NotFoundError`. submitter 의 `name=value` 는 그 자리에 들어간다(1a 와 같음).
- `formdata` 이벤트는 쏘지 않는다.
- 테스트 2. 코퍼스(`r7-s2b` 대 `r7-s2a`): 차이 2(mdn 잡음만).

### 2c 전역 `Headers` + 요청 본문

- **`Headers`**: 6차 2d 의 응답 `headers` 객체를 전역 생성자로 키웠다(`fetch_boot.js`). `HeadersInit` = `Headers`·쌍 배열·객체(자기 키). 이름은 토큰 문자만(아니면 `TypeError`), 값은 앞뒤 공백을 자르고 `\0`·`\r`·`\n` 이 있으면 `TypeError`. `append`·`set`·`delete`·`get`(같은 이름은 `", "` 로 합침)·`has`·`getSetCookie`·반복(이름 순, 합쳐서 — `set-cookie` 만 따로). 응답의 `headers` 는 변경 불가. 요청 쪽 금지 이름 거르기는 하지 않는다.
- `fetch` 의 `init.headers` 도 이 길을 지난다. 전엔 객체의 자기 키만 읽어서 `Headers` 인스턴스를 주면 **헤더가 하나도 안 나갔다**.
- **본문**: fetch·XHR(·2d 비콘)이 추출기 하나를 같이 쓴다(`__mb_body_slot` — `fetch_boot.js` 가 만들고 `web_data_boot.js` 가 채운 뒤 지움). 문자열 → `text/plain;charset=UTF-8`, `Blob` → 그 바이트·`type`, `FormData` → `multipart/form-data`, `URLSearchParams` → urlencoded, `ArrayBuffer`·뷰 → 바이트. `Content-Type` 은 페이지가 안 줬을 때만. 바이트는 "한 글자 = 한 바이트" 문자열 + `binary` 표시로 Rust 훅에 넘긴다(`js::util::body_bytes` — `unsafe` 없이). multipart 경계는 무작위가 아니라 카운터(결정성 · 캐시 키가 본문을 해시함).
- **바뀐 동작 둘**(명세대로): `Content-Type` 없이 보낸 문자열 본문에 `text/plain;charset=UTF-8` 이 붙는다. 요청 헤더 이름이 소문자로 나간다.
- 테스트 2(로컬 기록 서버 — 실제로 나간 바이트를 봄: multipart 본문 바이트 그대로, Blob 의 0xFF, urlencoded, XHR 버퍼, 페이지가 준 `Content-Type` 유지).
- 코퍼스(`r7-s2c` 대 `r7-s2b`, 차이 5):

| 사이트 | 바뀐 것 | 왜 |
|---|---|---|
| velog | `non_get_refused` 0→1 | 그래프QL 호출부가 `new Headers(...)` 를 넘어 `POST https://v3.velog.io/graphql` 을 보낸다(임시 로그로 URL 확인 — 되돌림). 오프라인 캐시는 GET 만 받아 거절 — 6차 2단계 양파 2겹의 "측정 벽" 그대로. ① `button:로그인` 은 여전히 못 맞춤 |
| hani | `offline_miss` 7→8(fetch `securepubads.g.doubleclick.net/pagead/purl_config`) | 광고 스크립트(GPT)가 한 걸음 더 간다. 다만 이 요청은 `r7-s2c`·`r7-s2e` 에만 있고 `r7-s2d`·`r7-s2` 엔 없다 — settle 경계에 걸린 타이머 요청으로 보고 잡음으로 둔다 |
| mdn | 2 | 잡음 |

- **velog 콘솔 `Headers` 에러**: 코퍼스 콘솔에는 원래 찍히지 않았다(`r6-final`·`r7-s1` 의 velog `console.txt`·`uncaught.tsv`·stderr 모두 0 — React Query 가 삼킴. 6차는 번들을 읽어 찾았다). 그래서 "에러 0" 은 원래 0 이고, 고쳐진 신호는 위의 POST 가 나가는 것이다.

### 2d `navigator.sendBeacon`

- 호출 때 URL·본문을 읽는다: 잘못된 URL·HTTP(S) 아닌 scheme 은 `TypeError`, 64 KiB 넘으면 `false`(Beacon 명세). POST 는 0 ms **엔진 타이머**로 미뤄 `fetch` 로 나간다 — 같은 네트워크 길·캐시, 호출하는 스크립트는 기다리지 않는다(테스트: 비콘 뒤 같은 스크립트의 동기 XHR 이 서버에 먼저 닿음). 실패(서버 없음·오프라인 미스)는 조용히 버린다. 큐에 넣으면 `true`.
- **정책(설계 문서·과제 설명과 다른 점)**: 에이전트 정책 게이트는 **이동만** 본다(`state/policy.rs` `gate` — `navigate`·`navigate_to_href`·`try_submit_form`). 페이지 스크립트의 fetch·XHR 은 원래 게이트를 지나지 않는다. 그래서 "fetch 와 같은 길" 인 비콘도 게이트를 지나지 않고, 정책 때문에 `false` 를 돌려주거나 던지는 일은 없다. 비콘만 게이트에 넣는 것은 범위를 넓히는 일이라 하지 않았다 — 필요하면 결정할 것(아래 "찾은 것").
- 페이지가 떠나며 넣은 비콘은 페이지 타이머와 함께 사라진다(Chrome 은 보냄).
- 테스트 2. 코퍼스(`r7-s2d` 대 `r7-s2c`, 차이 19 — 요소 diff 0):

| 사이트 | 바뀐 것 | 왜 |
|---|---|---|
| enwiki · google · hani · kakaocorp · yna | `non_get_refused` 0→1·0→4·0→1·0→1·0→1 | 로거가 이제 비콘을 보낸다(POST — 오프라인 캐시가 거절) |
| hani · kakaocorp · yna | `dom_nodes6` −2·−2·−1, 관찰 ID 밀림 | 비콘이 없을 때 대체 경로가 만들던 노드가 안 생김(위 POST 가 생긴 바로 그 세 사이트 — 어느 요소인지 하나하나 보진 않음). hani 의 `unreachable.txt`·`element_keys.txt` 차이는 swiper 의 무작위 id(시드 난수 — 앞의 호출 수가 바뀜)뿐이고 내용은 같다 |
| mdn | `console_errors` 5→1 · `non_get_refused` 9→4 | Glean 원격 측정이 "`sendBeacon` is not available → fetch 업로더" 경고·네트워크 에러·재시도를 하던 것이 비콘 업로더로 바뀜 |
| yna | `ars.yna.co.kr` 요청의 `v=` 값 +2 | 시계 기반 캐시 버스터 — 타이머가 하나 늘어 값만 밀림 |
| hani | `offline_miss` 8→7 | 위 2c 의 doubleclick 잡음 |

### 2e `document.activeElement`

- `BrowserState` 가 페이지 포커스를 런타임에 넣는다(`JsRuntime::set_focused_element`): `set_focus` 안에서 — `blur` 가 도는 동안은 없음(=body), `focus` 가 도는 동안은 새 요소(Chrome 과 같음) — 그리고 프레임마다 한 번(다른 길로 정한 포커스·문서에서 빠진 포커스까지).
- 훅 하나가 두 범위를 답한다. 포커스 요소를 shadow 트리 밖으로 다시 겨눔: `document.activeElement` = 가장 바깥 호스트(포커스가 없으면 body, body 도 없으면 문서 요소), `shadowRoot.activeElement` = 그 루트 안으로 겨눈 요소, 밖이면 `null`(6차 1d 의 상수 `null` 을 대신함).
- `document.hasFocus()` 는 넣지 않았다(범위 밖).
- 테스트 2. 코퍼스(`r7-s2e` 대 `r7-s2d`): 차이 3 = hani doubleclick 잡음 + mdn 잡음. 엔진 몫 0.

### 2f `document.styleSheets`

2단계 끝 스모크 4에서 찾은 것(google 결과 본문이 안 그려짐). 사용자 "2f로 지금 넣기". 작업 세션 하나, 오프라인만.

- **왜**: google 의 `xjs` 기본 스크립트(`_F_installCss`)가 `<style>` 을 넣기 전후로 `document.styleSheets.length` 를 읽다가 죽었다. 결과 페이지는 캐시에 없다(받지 않았다). 같은 기본 스크립트가 홈에도 있어서 홈 코퍼스로 봤다(`r7-s2` 콘솔에 같은 에러 ×2).
- **`document.styleSheets`**: 살아 있는 `StyleSheetList`(`length`·`item`·`[i]`·순회). 문서 트리의 `<style>` 과 `link.sheet` 가 있는 스타일시트 `<link>` 를 트리 순서로 담는다(`insertion.rs` `style_sheet_owners` — `sheet_list` 와 같은 순회). 엔진의 시트 목록과 다른 점은 둘이다. 빈 `<style>` 도 넣는다(Chrome 처럼 규칙 0인 시트). `disabled` 링크도 시트를 유지한다(`link.sheet` 와 맞추려고 — `sheet.disabled` 가 true). shadow 트리의 `<style>` 은 목록 밖이다(Chrome 과 같음). 그 요소의 `style.sheet` 는 있다.
- **`style.sheet`**: `<style>` 의 래퍼가 `HTMLStyleElement` 가 됐다. 연결된 동안 요소마다 한 객체, 아니면 null.
- **`CSSStyleSheet`**: 링크·`<style>` 공통으로 `href`(`<style>` 은 null)·`ownerNode`·`type`·`title`·`media`·`disabled`·`ownerRule`. `<style>` 시트의 `disabled` 는 자기 플래그일 뿐이고 캐스케이드는 따르지 않는다.
- **`cssRules`**: `<style>` 시트는 살아 있는 `CSSRuleList`. 규칙은 `CSSRule`/`CSSStyleRule` 이고 `cssText` 는 원문 조각이다(다시 직렬화하지 않음). `selectorText`·`type` 도 있다. google 의 늦은 CSS 확인(마지막 규칙이 `instanceof CSSStyleRule` 이고 `selectorText === "sentinel"`)이 이것을 읽는다. `<link>` 시트는 그대로 둔다(같은 출처는 빈 목록, 다른 출처는 SecurityError).
- **`insertRule`/`deleteRule`**: `<style>` 시트에서는 진짜로 동작한다(`cssom.rs`). 넣는 글은 규칙 하나여야 하고(아니면 SyntaxError), 자리는 길이 이하여야 하며(아니면 IndexSizeError), 시트당 100,000 개까지. 편집한 규칙 목록이 그대로 캐스케이드의 시트다. 두 스타일 패스가 이미 읽는 `LinkSheets` 에 두고, 편집할 때마다 문서를 touch 해 다시 스타일한다. 요소 글이 바뀌면 그 글이 다시 시트가 되고 편집은 사라진다(Chrome 도 새 시트를 만든다). `cssRules` 를 읽기만 해서는 글이 그대로 시트다. `<link>` 시트는 읽기 전용이다(같은 출처는 받고 버림, 다른 출처는 SecurityError).
- **probe**: 편집이 걸린 `<style>` 은 그 규칙 목록을 인라인 CSS 로 센다(`JsRuntime::style_sheet_cssom_text`).
- **고친 순서**: 첫 판 `cb25504` 은 `insertRule` 을 받고 버렸다. 그랬더니 bbc 가 CSS 를 잃었다(아래). 메인 세션이 "진짜로 넣기"(A, 약 0.5일)로 정했고 `952cd08` 이 그 일이다. `57fdba8` 은 읽기만 한 시트도 규칙 목록이 글을 대신하던 것을 고쳤다(google `css_bytes` 가 95 바이트 달랐다).
- **테스트 6**: `script_loading.rs` 4 — 목록 자체, google 모양, styled-components 리하이드레이션 모양(SSR `<style data-styled>` 를 지우고 `insertRule` 로 다시 넣어도 계산된 색 그대로, 뷰의 스타일 패스도 같은 목록을 봄), 글을 바꾸면 편집이 사라짐. `cssom.rs` 단위 2.

**코퍼스 `r7-s2` → `r7-s2f`** — 차이 63 = google 26 + bbc 36 + mdn 잡음 1. ①–⑥ 기준 열(`controls_*`·offx·intercepted·shadow·`js_module`)은 그대로이고, `r6-final` 대비 차이 58 → 117 이 늘어난 몫은 이 둘뿐이다.

| | `r7-s2` | 첫 판 `cb25504` | `r7-s2f` |
|---|---:|---:|---:|
| google 콘솔 에러 | 3 | 1 | 1 |
| google `js_dynamic` | 0/3 | 2/3 | 2/3 |
| google 규칙 · CSS 바이트 | 1155 · 91,814 | 1395 · 115,188 | 1395 · 115,188 |
| bbc 규칙 · 인라인 CSS 바이트 | 713 · 77,049 | 99 · 17,298 | 619 · 63,271 |
| bbc 문서 높이 · `text_blocks` | 7336 · 208 | — | 3210 · 89 |

- **google(홈)**: `styleSheets` 에러 2개가 사라졌다. 남은 콘솔 에러 1은 원래 있던 og `_._DumpException` 이다. `dom_nodes6` 536→623, 규칙·CSS 가 는 것은 `_F_installCss` 가 넣는 늦은 CSS 다.
- **bbc**: 전에는 styled-components(6.1.19) 생성자가 `document.styleSheets.length` TypeError 로 죽어서 Next.js 하이드레이션 전체가 멈췄고, 서버 HTML 이 그대로 남아 있었다. 이제는 하이드레이션까지 간다.
  - **규칙 713 → 619**: SC 가 SSR `<style data-styled>`(59,750 바이트, 606 조각)를 지우고 규칙을 자기 `<style>` 에 `insertRule` 로 다시 넣는다. 그중 그룹 표식 120개(`data-styled.gN[id=…]{content:…}`)는 SC 가 이름 등록에만 쓰고 다시 넣지 않는다(Chrome 에서도 같다). 713 − 120 = 593 에 클라이언트 렌더가 새로 넣은 규칙 ~26 을 더하면 619. 바이트도 맞는다: 77,049 − 59,750 + 표식을 뺀 규칙 43,776 = 61,075 ≈ 63,271. `parse_only` 288→176 도 대부분 표식의 `content` 선언 몫이다.
  - **본문이 줄어듦(문서 높이 7336→3210)**: React #418 ×25 + #423 — 서버 HTML 과 첫 클라이언트 렌더가 달라서 클라이언트 렌더로 바뀐다. 그 렌더가 기록 때 받지 않은 Next.js 청크 7개와 분석 스크립트 3개를 부르는데 오프라인이라 없다(`offline_miss` 1→12, `js_dynamic` 5/5→2/12). 오프라인 재생의 공백이고 라이브에서는 받는다. #418 의 원인은 보지 않았다(재생 시계가 기록 시각과 달라 "몇 시간 전" 같은 글이 달라질 수 있다 — 추정). **bbc 는 라이브 스모크로 볼 것.**
- **naver·나머지**: 그대로. yna 타이머 잡음은 이번 실행에 없었다.

**verify**: `scripts/verify.sh r7-s2f --base r7-s2 --corpus-base r7-s2 --added-tests --base-columns --corpus` — 1718 통과(기준 1712 의 이름 모두 있음 + 새 6), clippy·fmt 깨끗, 추적된 `compat-cache` 0. `57fdba8` 에서 돌렸다.

**⑦**(같은 세션 교대 — `r7-s2` 코드(`b9756a9`, 문서만 바뀐 커밋) probe 를 임시 worktree 에서 빌드, A×5 B×5 A×5 B×5, 각 값은 probe 의 5회 최소, 표는 10회 최소, 다른 빌드 없을 때, ms):

| 사이트 | `r7-s2` | `r7-s2f` | 비 | 요소 |
|---|---:|---:|---:|---|
| enwiki | 213.8 | 214.5 | 1.003 | 1013 그대로 |
| github | 149.5 | 148.7 | 0.995 | 133 그대로 |
| yna | 182.6 | 182.9 | 1.002 | 391 그대로 |
| apple | 69.1 | 68.7 | 0.994 | 158 그대로 |
| bbc | 38.0 | 20.2 | (0.53) | 116 → 95 |

  넷은 흔들림 안이다. bbc 는 비교 대상이 아니다 — 위의 오프라인 공백으로 본문이 줄어 다른 페이지가 됐다(요소 116→95, 문서 높이 7336→3210). 편집한 규칙 목록 길이(SC 시트 ~490 규칙)로 느려진 흔적은 없다.

### 완료 테스트

- `script_loading.rs` `body_modules_with_a_logger_dependency_render`: 루트 모듈 둘(`main`·`search`)이 정적 import 하는 로거가 **평가 중** `FormData`·`Blob`·`Headers`·`sendBeacon` 을 쓴다(naver `nlog2` 모양). 두 루트가 다 돌고, 본문 글("뉴스판")이 그려지고, 콘솔 에러 0, 비콘 둘이 모듈 코드 뒤에 서버에 닿는다. 2단계 전에는 로거 평가 에러로 그래프 전체가 실패하는 모양이다.
- `live_qa.rs` `logger_globals_exist`: 진단이 쓴 단언 그대로 통과 — `#[ignore]` 를 뗐다.

### 측정 — `r7-s1`·`r6-final` 대비

- **verify**: `scripts/verify.sh r7-s2 --base r7-s1 --corpus-base r7-s1 --added-tests --base-columns --corpus` — 1712 통과(기준 1699 의 이름 모두 있음 + 새 12), clippy·fmt 깨끗, 추적된 `compat-cache` 0. 코드 마지막 커밋 `13ab432` 에서 돌렸다(문서 커밋은 엔진 변경 0). 코퍼스 차이 21 = 위 2c·2d 표의 것(velog·enwiki·google·hani·kakaocorp·yna POST 거절, hani·kakaocorp·yna 노드, mdn Glean) + yna 타이머 광고 잡음(`r7-s1` 쪽 31 → 30, `js_dynamic` 16/18 → 16/17 — 0단계에 적은 것) + mdn 잡음.
- **코퍼스 ①–⑥ 대 `r6-final`**(`compat-compare.py --base-columns r6-final r7-s2`, 차이 58): 0단계 몫(`parse_only` 17 · enwiki 기대 컨트롤 2) + 1단계 몫(문서 높이 · github `text_cut`·`text_hidden` · yna `text_cut` · daum `viewport_elements`) + 위 2단계 몫. **① 못 맞춤 3/20**(naver·hani·velog — 그대로) · ②′ · ②s · ③(`js_module` 등 모든 사이트 그대로) · ④ · ⑥(`shadow7_*` 6/6) **그대로 — 회귀 없음.**
- **naver 오프라인**: 그대로(① 1/5 · `js_module` 0/2 · `dom_nodes6` 272). 캐시에 `nlog2` 가 없어 모듈 그래프가 가져오기 단계에서 먼저 실패한다(진단 §1). 쫓지 않았고 받지도 않았다 — naver 본문은 라이브 스모크 2번으로 본다.
- **0c 겹친 글 쌍**: 그대로 — daum 97 · apple 169 · enwiki 45 · korea-kr 6 · kakaocorp 5 · kowiki 3(종류 열도 같음).
- **⑦**(같은 세션 교대 — `r7-s1` 코드(`344e9ea`, 1단계 뒤 문서만 바뀐 커밋) 엔진 probe 를 임시 worktree 에서 빌드, A×5 B×5 A×5 B×5, 각 값은 probe 의 5회 최소, 표는 10회 최소, 다른 빌드 없을 때, ms):

| 사이트 | `r7-s1` | `r7-s2` | 비 |
|---|---:|---:|---:|
| enwiki | 217.5 | 216.5 | 0.995 |
| github | 153.2 | 151.2 | 0.987 |
| yna | 187.3 | 184.7 | 0.986 |
| apple | 70.8 | 70.3 | 0.993 |

  요소 수도 넷 다 같다(1013 · 133 · 391 · 158). 2단계는 스타일·레이아웃을 건드리지 않는다(예상대로). 절대값이 1단계 표보다 3–4 ms 큰 것은 세션 사이 흔들림이다(같은 세션 비로 본다).

### 찾은 것 (2단계 범위 밖)

- **정책 게이트는 페이지 요청을 보지 않는다.** 과제 설명은 "approve 정책에서 다른 출처 비콘은 다른 출처 POST 처럼 거절" 을 기대했지만, 게이트는 이동(주소창·링크·폼 제출·리다이렉트 hop)만 판정하고 페이지 스크립트의 fetch·XHR(이제 비콘도)은 늘 그대로 나간다. 에이전트가 누른 단추의 클릭 처리기가 다른 출처로 fetch POST 를 보내도 게이트는 모른다. 바꿀지(페이지 요청에도 게이트를 걸지, 건다면 Ask 모드에서 무엇을 묻는지)는 설계 결정 몫이다.
- 넣지 않은 것: `Blob.stream()`·`FileReader`·`formdata` 이벤트·전역 `Request`/`Response`·`document.hasFocus()`·요청 금지 헤더 거르기·떠나는 페이지의 비콘 보내기. 코퍼스·진단에 걸린 곳은 못 봤다.

### 2단계 끝 스모크 (사용자 — [`live-smoke.md`](live-smoke.md) 1–5)

스크린샷은 실사이트 화면이라 저장소에 넣지 않는다. 2026-12-11 결과는 창 없이 라이브로 확인한 것(사용자의 눈 확인은 아님).

사용자 2026-12-06(셸, 라이브).

| # | 결과 | 메모 |
|---|---|---|
| 1 | **통과** | |
| 2 | **통과** | **naver 본문이 라이브에서 처음으로 그려짐** — 위 웨일 설치 띠, 뉴스스탠드 탭(언론사편집·엔터·스포츠·게임)·언론사 줄, 오른쪽 로그인 판, 오른쪽 아래 "안전한 브라우저 설정하기" 알림. 새로 본 것(3단계 이후 몫): 뉴스스탠드 격자 칸이 비어 있음(언론사 로고 — 이미지·스프라이트), 자동완성 판 아래 "자동완성 끄기"·"도움말" 글이 겹침, 알림 판의 "웨일 다운로드" 가 파란 띠 위 작은 글 |
| 3 | **통과** | "안녕하세요" 조합 글·밑줄이 칸 안 글자 자리. 입력하면 naver 자동완성 판(유튜브·인스타…)이 열린다 — 페이지 스크립트가 2단계로 살아난 신호 |
| 4 | **통과(이동)** · 결과 본문은 실패 — **원인 찾음** | 터미널: `cannot read property 'length' of undefined (near "document.styleSheets.length")` ×2 — google 결과 페이지의 기본 스크립트(`xjs`)가 **`document.styleSheets`** 를 읽다 죽는다. 우리 엔진에 `document.styleSheets` 가 없다(저장소 검색 — 엔진 코드에 0). 뒤따르는 `_.Fv`·`_._DumpException` "not a function" 은 그 모듈이 못 뜬 데서 이어진 것으로 보임. **봇 확인이 아니라 우리 API 공백** — 고칠 몫 |
| 5 | **통과** | daum 결과 페이지 그대로(1단계와 같음) |

## 결과 — 3-1단계 (2026-12-06)

작업 세션 하나. 부분마다 로컬 커밋과 코퍼스 라벨을 남겼다. 모두 오프라인(`MB_NET_CACHE_OFFLINE=1`)으로 돌렸고 실사이트에는 가지 않았다. 테스트 1718 → **1735**(+17 = 새 14 + `live_qa` 의 `#[ignore]` 를 뗀 3), clippy·fmt 깨끗. 3-1단계 끝 라벨은 **`r7-s31`**. 3-2(그림)는 손대지 않았다.

| 부분 | 커밋 | 라벨 | 테스트 | 무엇 |
|---|---|---|---|---|
| 3a | `36d7081`·`e207bfe` | `r7-s3a` | 1723 | 여러 줄 글의 세로 위치·줄 간격(N1), 글자 크기 0 은 안 그림·안 잼, `white-space:nowrap`(줄 수·래스터 둘 다) + 표 열의 min-content 바닥 |
| 3b | `8e10f1f` | `r7-s3b` | 1728 | float 새 줄 기억(N2), 공백 사이 float, `text-indent` |
| 3c | `53c8f69` | `r7-s3c` | 1733 | G1a·G1b·F1·G3 + 한 열 그리드의 shrink-to-fit |
| 3d | `6f642e4` | `r7-s3d` | 1735 | shrink-to-fit 자연 폭 안의 퍼센트 폭 = auto |
| 문서 | 이 절의 커밋 | `r7-s31` | 1735 | 이 절, `AGENTS.md`·`history.md` |

진단 `#[ignore]` 는 이제 0 개 — 셋(`floats_between_whitespace_sit_side_by_side`·`text_indent_moves_the_first_line`·`percent_width_descendant_does_not_squeeze_flex_siblings`) 다 단언 그대로 뗐다.

### 3a 글 그리기 셋

- **N1 줄 간격**: `TextCommand` 에 `line_height` 를 더했다(줄바꿈된 줄 사이 — `None` 이면 예전처럼 글자 크기 × 1.2). 여러 줄 글 상자의 첫 줄은 상자 전체가 아니라 **한 줄 상자의** half-leading 에 놓이고, 줄은 `line-height` 간격으로 내려간다(`raster/text.rs` 가 cosmic-text 의 줄마다 `line_height − 1.2 × 크기` 만큼 더 내림). 한 줄 글은 예전 그대로 자기 상자 높이의 half-leading.
- **글자 크기 0**: 칠하는 크기가 0.5px 미만이면 그리지도 재지도 않는다(전에는 8px 바닥으로 칠했다). inline-block 사이 공백을 없애려 쓰는 `font-size:0` 이 이제 0px.
- **`nowrap`**: `nowrap`·`pre` 글은 줄 수 1, 래스터도 줄바꿈 폭 없이(`wrap_width: None`) — 전에는 cosmic-text 기본 줄바꿈이 낱말 안에서도 끊었다.
- **표 열 min-content 바닥(`e207bfe`)**: `nowrap` 을 지키자 enwiki·kowiki navbox 의 `nowrap` 머리 칸이 28px 로 줄어든 채 글이 옆 칸을 덮어 겹친 글 쌍이 늘었다(enwiki 45→120). 표가 열들의 max-content 보다 좁을 때 모든 열을 같은 비율로 줄이던 것을, CSS 2.1 자동 표처럼 각 열의 min-content(풀 수 없는 것 — `nowrap` 글 한 줄, 고정 폭, 교체 요소)를 지키고 남는 몫을 (max − min) 비율로 나누게 했다. 줄바꿈되는 글의 min 은 0 으로 셌다(Chrome 은 가장 긴 낱말 — 이쪽이 낮다).
- 테스트 5: `mb-render/tests/shaped_text.rs` 4(실제 글꼴 — 공유 FontSystem 이라 별도 테스트 바이너리) + `layout/tests/round7.rs` 1.

### 3b float 둘 + `text-indent`

- **N2**: float 배치를 `Floats`(블록 흐름·인라인 흐름 공용)로 모았다. 새 줄로 내려간 float 뒤의 float 은 그 줄에 남는다(§9.5.1 규칙 5 — daum 2×2 카드 판의 넷째 카드가 둘째 위로 올라가던 것).
- **공백 사이 float**: float 과 공백 글만 있는 상자는 인라인 흐름으로 가지 않고 블록 흐름으로 — float 이 한 점에 쌓이던 것(enwiki 꼬리말).
- **`text-indent`**: 상속 속성으로 넣고, 첫 줄(레거시 인라인 흐름·inline-block·taffy 인라인 런의 첫 런)을 그만큼 민다. 음수(이미지 바꿔치기 `-9999px`)도.
- 테스트 3 + `live_qa` `#[ignore]` 2 뗌.

### 3c 레거시 경로의 빈틈 넷

- **G1a**: 블록 자식을 품은 inline-block 이 블록 흐름 루프(`layout_block_flow_children` — 블록 상자와 같은 것)를 쓴다. 자식 사이 공백 글이 한 줄씩 쌓이지 않는다.
- **G1b**: shrink-to-fit 자연 폭 = 가장 넓은 줄. 인라인 런과 그 줄의 float 은 더하고, 블록 자식은 저마다 한 줄. 세로 플렉스와 열 트랙 없는 그리드(암시 한 열)는 가장 넓은 항목. 가로 플렉스·트랙 있는 그리드·인라인 내용은 예전처럼 합.
- **F1**: 레거시 경로가 `inline-flex`·`inline-grid` 를 플렉스·그리드 컨테이너이자 원자 인라인으로 본다(전에는 `flex`·`grid` 만).
- **G3**: 바깥 상자 그림자를 테두리 상자 밖에만 칠한다(`ShadowCommand.hole` — 둥근 모서리까지). 배경이 투명한 enwiki 도구 줄(`box-shadow:0 1px`)이 회색 판이 아니라 1px 선.
- 테스트 5. 다섯 다 3b 코드에서 실패하는 것을 임시 worktree 로 확인했다.
- 골든 하나 갱신: mb-agent `signup_form` page_height 265→250 — `<select>` 폭이 옵션 합(120)에서 가장 넓은 옵션(60)이 되어 폼 줄이 한 줄 덜 접힘(G1b — Chrome 방향).

### 3d 순환 퍼센트

- shrink-to-fit 자연 폭을 intrinsic probe 안에서 잰다 — 그 아래 `%` 폭은 순환이라 `auto`(CSS Sizing 3 §5.2.1). 전에는 줄 폭으로 풀려 `flex-grow` inline-block 의 기준 크기가 줄 전체가 되고 flex-shrink 가 형제를 눌렀다. 크기가 정해진 뒤의 실제 배치에서는 `%` 가 그대로 상자를 채운다.
- google "Google 정보"(오프라인 `live_qa`): 68.7×43.6(두 줄) → **79.6×26.8(한 줄)**. Chrome 83px.
- 테스트 1 + `live_qa` `#[ignore]` 1 뗌(단언 그대로).

### 덤으로 풀린 것 · 못 본 것

- **github 탭 라벨 3px 잘림**: 3c 에서 풀렸다. UnderlineNav 탭 링크가 `inline-flex` 라 F1 전에는 라벨 span 이 블록 쌓기로 21px 글이 18px 클립 안에 있었다. `text_cut` 23→13 — 남은 13 은 모두 sr-only.
- **naver 자동완성 "자동완성 끄기"·"도움말" 겹침**: 못 봤다. naver 본문이 오프라인에서 안 그려지고(`nlog2` 캐시 공백 — 2단계와 같음), 자동완성 판은 입력해야 스크립트가 만든다. 라이브 스모크에서 다시 보고, 그대로면 그 판의 꼬리 줄 배치(float·절대 위치 단추)를 `live_qa` 로 잡아야 한다.

### 측정 — `r7-s2f`·`r6-final` 대비

- **verify**: `scripts/verify.sh r7-s31 --base r7-s2f --corpus-base r7-s2f --added-tests --base-columns --corpus` — 1735 통과(기준 1718 의 이름 모두 있음 + 새 14), clippy·fmt 깨끗, 추적된 `compat-cache` 0. 코퍼스 차이 174(레이아웃 단계라 예상대로). 첫 실행에서 `js_api` `console_debug_logs` 가 한 번 떨어졌다 — `console.time` 이 부하로 1ms 를 읽은 시계 흔들림, 단독·재실행 통과.
- **코퍼스 ①–⑥ 대 `r6-final`**: ① 못 맞춤 3/20 그대로(enwiki `controls_found` 3/3 은 0f 몫) · ②′ offx 그대로 · ③ `js_module` 그대로 · ⑥ `shadow7_*` 그대로. 닿지 못함·가려짐은 줄기만 했다 — daum `obs_unreachable` 87→53(intercepted 56→22) · enwiki 16→6 · kakaocorp 35→32 · korea-kr 10→9 · mdn 3→2 · d2 5→4. **회귀 없음.** hani `unreachable.txt` 차이는 swiper 의 무작위 id(`r7-s2f` 에서 이미 바뀜 — 이 단계 몫 아님).
- 문서 높이(`r7-s2f` → `r7-s31`): enwiki 13899→12382 · yna 12743→10938 · rustlang 4486→3621("Why Rust" 세 칸이 나란히 — 관찰에 첫 화면 글로 들어옴) · korea-kr 5289→4523 · mdn 6008→5578 · kakaocorp 8310→6217 · apple 6183→6063 · daum 4574→4506 · github 6720→6666 · hani 8120→8059 · bbc 3210→3178 · kowiki 11100→11300. 줄어든 것은 대부분 G1a(공백 줄)와 G1b(블록 합)다. kowiki 가 는 것은 3a(navbox 머리 칸이 줄바꿈 없이 넓어짐).
- **kakaocorp 캐러셀(3d)**: slick 슬라이드마다 `width:100%` inline-block 이 들어 있어, 슬라이드가 트랙 폭(7616px)으로 커지고 세로로 쌓였다(높이 2392). 이제 299px 한 줄로 나란히 — Chrome 모양. 그래서 `overflow:hidden` 밖으로 나간 슬라이드 글 18 이 `text_hidden_offpage` 로, 닿지 못함 사유가 intercepted 에서 clipped 로 바뀌었다(개수는 줄어듦). `wide_boxes` 51→3.
- **0c 겹친 글 쌍**(괄호 = 두 글 다 y ≥ 0 인 화면 안 몫):

| 사이트 | `r7-s2f` | 3a | 3b | 3c | `r7-s31` | D2 목표 |
|---|---:|---:|---:|---:|---:|---|
| enwiki | 45 | 45 | 0 | 0 | **0** | 0 — **맞춤** |
| daum | 97 (83) | 134 (79) | 59 (4) | 59 (4) | **59 (4)** | 화면 안 ≤44 — **맞춤** |
| apple | 169 | 157 | 157 | 580 | **580** | ≤84 — **못 맞춤** |
| korea-kr | 6 | 6 | 6 | 6 | 6 | — |
| kakaocorp | 5 | 5 | 1 | 1 | 1 | — |
| kowiki | 3 | 3 | 3 | 3 | 3 | — |

  - daum 3a 의 134: 화면 밖(y ≈ −992) 건너뛰기 링크가 `nowrap` 으로 펴져 서로 겹친 몫(화면 안은 83→79). 남은 화면 안 4 는 float 옆 BFC(D2 — 8차).
  - **apple 은 못 맞춤.** 3c 에서 157→580. 홈의 Apple TV 갤러리 `li.media-gallery-item` 9 개가 `position:absolute`(인셋 없음)라 모두 같은 정적 위치에 놓이는데, 전에는 사이 공백 글이 한 줄씩(17px) 밀어 서로 조금씩 어긋나 있었다. G1a 로 공백 줄이 사라져 9 개가 정확히 한 자리에 겹쳤다 — Chrome 도 JS 가 항목마다 transform 을 주기 전엔 같은 자리다. 우리 쪽엔 그 transform 이 없다(`tr=none` — 갤러리 스크립트 몫). 과제대로 쫓지 않았다.
- **⑦**(같은 세션 교대 — `r7-s2f` 코드(`13148cb`) probe 를 임시 worktree 에서 빌드, A×5 B×5 A×5 B×5, 각 값은 probe 의 5회 최소, 표는 10회 최소, 다른 빌드 없을 때, ms):

| 사이트 | `r7-s2f` | `r7-s31` | 비 | 요소 |
|---|---:|---:|---:|---|
| enwiki | 209.0 | 218.6 | **1.046** | 1013 → 1024 |
| github | 150.0 | 152.9 | 1.019 | 133 그대로 |
| yna | 176.1 | 176.4 | 1.002 | 391 그대로 |
| apple | 72.3 | 70.6 | 0.976 | 158 그대로 |

  - **enwiki +4.6% 는 흔들림이 아니다**(두 바퀴 모두 같은 쪽: 209.4/209.0 대 218.6/221.8). 커밋별 probe 를 더 빌드해 enwiki 만 다시 쟀다(A×5 … ×2 바퀴, 10회 최소): `r7-s2f` 215.8 · `36d7081`(3a 앞쪽) 214.1 · `e207bfe`(표 min-content 바닥) **224.3** · 3b 220.6 · `r7-s31` 222.4. 늘어난 몫은 `e207bfe` 하나다 — navbox 표 칸마다 min-content 를 재는 일(풀 수 없는 글은 셰이핑) + 그로 바뀐 열 폭·새로 보이는 머리 칸 11 개(요소 1013→1024). 6차식 상한(×1.10) 안이지만 0 은 아니다 — 판정은 메인 세션 몫. 줄일 길: 표 열 min 을 칸마다 한 번만 재고 기억(중첩 표가 바깥 표 측정 때 여러 번 다시 잼).
- **0b 다시 재기**(`frame_replay`, release, 오프라인, 다른 빌드 없을 때. `r7-s2f`(A)·`r7-s31`(B) 를 같은 세션에서 A B A B A B, 3회 중앙값, ms):

| | `r7-s2f` | `r7-s31` |
|---|---:|---|
| daum `#q` 타이핑 중앙값 · p95 | 101.2 · 102.0 | 103.1 · 104.7 |
| ↳ 목록 몫 · 래스터 몫 | 94.8 · 6.3 | 97.4 · 5.8 |
| daum 스크롤 입력 중앙값 · p95 · 사이 p95 | 15.2 · 18.6 · 1.8 | **11.8 · 14.6 · 1.3** |
| ↳ 목록 몫 · 래스터 몫 | 2.7 · 12.6 | 2.6 · **9.2** |
| enwiki 스크롤 입력 중앙값 · p95 · 사이 p95 | 44.9 · 45.9 · 226.0 | 43.9 · 45.4 · **238.3** |
| ↳ 목록 몫 · 래스터 몫 | 3.2 · 41.8 | 3.2 · 40.8 |

  - daum 타이핑 +1.9ms(+1.9%): 한 타마다 하는 전체 스타일·레이아웃(목록 몫)이 조금 늘었다 — ⑦ 과 같은 방향. A 첫 바퀴(96.8)만 낮았고 나머지는 101–103 이라 흔들림과 경계에 있다. "타이핑 회귀 금지"에 걸리는지는 메인 세션 판정 몫.
  - daum 스크롤은 래스터 몫이 12.6→9.2 로 줄었다(겹친 글·0px 글을 덜 칠함으로 보임).
  - enwiki 사이 프레임 p95 226→238 은 그 사이에 끼는 다시 레이아웃 몫 — ⑦ 의 +4.6% 와 같은 것.
  - enwiki 검색칸 타이핑은 여전히 못 잰다(800px 창에서 칸 가운데 (0, 96), 상자 0 — 0b 와 같음).

### 찾은 것 (3-1 범위 밖)

- **표 min-content 재기의 비용**(위 ⑦) — 칸마다 기억하면 줄 것.
- **apple 갤러리 transform**: 항목 위치를 정하는 갤러리 스크립트가 transform 을 남기지 않는다(`translate3d(NaNpx…)` 인 kakaocorp slick 트랙도 같은 무리 — 계산에 쓰는 측정값이 NaN). 레이아웃이 아니라 스크립트·측정 API 쪽.
- **float 옆 BFC**(daum 화면 안 4 — D2): 8차.

### 3-1단계 끝 스모크 (사용자 — [`live-smoke.md`](live-smoke.md) 1–7)

스크린샷은 실사이트 화면이라 저장소에 넣지 않는다.

| # | 결과 | 메모 |
|---|---|---|
| 1 | 통과 | 자동완성 판이 검색칸을 덮은 화면이라 칸 폭은 못 봄 — 판·페이지 CSS 는 그대로. 주소창 다시 이동은 아직 |
| 2 | 통과 | 뉴스스탠드 탭·언론사 줄 보임. 뉴스스탠드 그리드는 빈 칸(2단계와 같음) |
| 3 | 통과 | "안녕하세요" 가 칸 안 제자리, 밑줄 함께 |
| 4 | 통과 | 결과 URL 로 이동(기준대로). 결과 본문은 "Google 검색에 액세스하는 데 문제가 있으면…" 한 줄 — 아래 메모 |
| 5 | 통과 | `search.daum.net` 결과로 이동. 결과 페이지 광고 칸 썸네일이 회색 상자·글과 겹침(목록 밖) |
| 6 | 통과 | 카드 제목끼리 겹침 없음. 남은 것: 판 머리 "뉴스 ›"·"연예 ›" 의 › 가 첫 탭 글자 위(D2 float 옆 BFC — 8차, 화면 안 4 쌍 그 몫), 썸네일 회색 빈 칸(패턴 I — 스크립트가 넣는 이미지) |
| 7 | 통과 | 로고·검색칸·Donate/Create account/Log in 한 줄, 검색칸 테두리 한 겹. 검은 네모는 아이콘(3-2 몫) |

메모(2026-12-06 사용자 스모크 — 스크린샷·터미널 로그):

- **naver 자동완성 꼬리 줄 겹침이 풀렸다** — "자동완성 끄기 · 도움말 · 신고 … 닫기" 가 떨어져 놓임(2단계 스모크에서 겹침). 구분 점만 줄 위로 약 27px 떠 있음.
- **google 결과 본문**: 2단계의 `document.styleSheets` 에러는 사라졌고, 이제 Google 이 JS 로 브라우저를 확인하는 동안 보여 주는 대체 문구 한 줄에서 멈춘다. 봇 확인 성격이라 이 확인을 통과시키려고 엔진을 맞추지는 않는다(규칙 — 봇 차단 우회 금지). 일반 웹 API 를 채우다 저절로 풀리면 그때 적는다.
- **daum 첫 화면 콘솔**(라이브): `cannot read property 'ready' of undefined`(Unhandled rejection — `document.fonts` 가 없음으로 보임 · 엔진에 `FontFaceSet` 없음), `cannot read property 'endsWith' of undefined` ×4, `cannot read property 'location' of undefined`, timer 콜백 `Promise object expected`. 3-1 범위 밖 — 다음 단계 전에 오프라인으로 원인만 볼 후보.
- google 첫 화면 콘솔: `_._DumpException` not a function(og 바 스크립트) — 본문에는 영향 안 보임.
- 사용자: "스크롤 속도 빨라졌다"(daum·enwiki) — 0b 의 daum 래스터 몫 12.6→9.2 와 같은 방향.
- enwiki 콘솔: `PerformanceObserver is not defined`(jQuery.Deferred), mouseout 처리기 `cannot read property 'cloneNode' of undefined`.
- **새로 찾은 것 — 인라인 글이 앞 줄 끝에 이어지지 않는다**(enwiki 첫 문단: "…requests a web page ⏎ from a particular website…files from a web server ⏎ and then displays…" — 줄이 반쯤에서 끊기고 다음 줄이 공백으로 시작). 3-1 회귀가 아니다: 같은 오프라인 페이지를 `r7-s2f`(`13148cb`) 와 `r7-s31` 로 재면 링크 위치가 둘 다 같다(`web page`@1203, `files`@791 둘째 줄, `web server`@866). 합성으로도 난다 — 400px `<p>` 에서 링크 뒤 글 노드가 남은 폭에 다 안 들어가면 **통째로 다음 줄**로 내려가 그 폭으로 감기고, 그 뒤 인라인은 그 글 상자의 마지막 줄 끝이 아니라 **새 줄 x=0** 에서 시작한다(Chrome: 첫 줄을 채우고 이어 씀). 감긴 글 노드 하나 = 사각형 상자 하나(N1 과 같은 모델)라서다. 링크·굵은 글이 섞인 **모든 문단**에 닿는다 — 7차 계획에 없던 것.

## 결과 — 3g단계 (2026-12-06)

작업 세션 하나. 모두 오프라인(`MB_NET_CACHE_OFFLINE=1`)으로 돌렸고 실사이트에는 가지 않았다. 테스트 1735 → **1742**(+7), clippy·fmt 깨끗. 라벨 **`r7-s3g`**. 3-2(그림)는 손대지 않았다.

| 커밋 | 무엇 |
|---|---|
| `4abdce4` | 인라인 이어 쓰기 — 줄 흐름(`layout/line_flow.rs`), 줄마다 조각 상자, 스크립트 기하·에이전트 소비자 |
| `c8433a7` | `pre-line` 글은 감긴 줄 앞 공백을 지우지 않음(자체 점검에서 찾음) |
| `36418aa` | 성능 — `edge_sizes` 의 `format!` 없앰, 줄 흐름이 요소의 여백·테두리·안쪽 여백을 한 번만 읽음(아래 ⑦) |
| 문서 | 이 절, `AGENTS.md`·`history.md` |

### 무엇을 바꿨나

- **줄 흐름**: `layout_inline_children` 가 크기 재기(intrinsic probe) 밖에서는 새 `line_flow::layout_lines` 를 쓴다. 인라인 흐름을 **평범한 인라인 요소**(`display:inline`, 자식 있음, 폭·높이·`vertical-align` 이동·transform 없음, 자식이 모두 인라인이고 바깥 흐름·float 아님) 속까지 펴서 "요소 시작 · 글 · 원자 · 요소 끝" 조각으로 줄에 담는다. 그 밖의 것(inline-block·이미지·제 크기 있는 inline)은 원자 — 예전과 같은 상자 하나.
- **글 끊기**: 남은 폭에 안 들어가는 `white-space:normal` 글은 cosmic-text 가 그 폭에서 끊는 자리(`render::wrap_line_starts` — 줄 시작 바이트 위치, 캐시)에서 잘라 앞은 지금 줄, 나머지는 다음 줄부터 줄 폭으로 감는다. 첫 낱말도 안 들어가면 다음 줄로. 감긴 줄 앞 공백은 지운다(`normal`·`nowrap` 글만).
- **줄마다 상자**: 레이아웃 트리 모양은 그대로, 줄에 걸친 노드는 줄마다 `LayoutBox` 하나(스타일 노드 사본 — 글 조각은 그 줄의 글만, 한 줄 높이). 인라인 시작 쪽 여백·테두리·안쪽 여백은 첫 조각에만, 끝 쪽은 마지막 조각에만. 줄 높이는 그 줄 조각들의 높이로 정해지고, `vertical-align` 이동은 예전처럼 줄 높이가 정해진 뒤.
- **소비자**: 그리기·히트·링크 사각형은 상자 목록을 그대로 걷기 때문에 고칠 것이 없었다(두 줄 링크 = 사각형·히트 둘). 스크립트 쪽은 같은 노드의 상자들을 합쳐 `getBoundingClientRect` 는 합집합, `getClientRects` 는 줄마다(`ElementRect.fragments`, `__mb_elem_client_rects`). 에이전트(`find_visible_rect`)는 여러 줄 요소에서 보이는 첫 줄 조각을 누른다.
- **밖(예전 그대로)**: 크기 재기(min-/max-content — 옛 포장), 글꼴 없는 단위 테스트(글을 끊지 않음), `nowrap`·`pre*` 글(끊지 않는 상자 하나 — 감긴 줄 앞 공백만 지움, `pre*` 는 그것도 안 함), 줄 안 세로 정렬(위 맞춤).

### 테스트 (+7)

- `mb-render/tests/inline_lines.rs`(실제 글꼴 — 별도 바이너리) 5: 합성 재현(`text_after_a_link_fills_the_line_and_the_next_link_continues` — `#l2` 가 둘째 줄 "fifteen" 뒤), 두 줄 링크의 상자·링크 사각형·히트(`link_across_two_lines_has_a_box_and_a_hit_per_line`), `text-indent` + 이어 쓰기, 줄 가운데 `nowrap` 조각(통째로 다음 줄 — **예전 코드에서도 통과하는 지킴 테스트**), `<b>`/`<a>` 섞인 문단(줄마다 다음 줄 첫 낱말이 안 들어갔음을 확인). 나머지 넷은 새 경로를 끄면 실패하는 것을 확인했다.
- `mb-page/tests/inline_lines.rs` 1: 두 줄 링크 `getClientRects` 2개 · `getBoundingClientRect` = 합집합 · 한 줄 `<p>` 는 1개.
- `mb-agent` `reach` 1: 여러 줄 링크는 첫 줄 조각을 누름(고치기 전 코드에서 실패 확인).
- 기존 둘을 새 모양에 맞춤: `inline_wider_than_its_line_wraps_inside_it`(참조 span 이 줄마다 조각), `shaped_text` `wrapped_text_rows_follow_line_height`(줄마다 그리기 명령 하나).

### 확인

- 합성 재현(`live_qa boxes`): `#l1` x 175.1 y 12.0 · **`#l2` x 206.1 y 31.2**(전 x 0 y 50.4 — 셋째 줄 처음).
- enwiki 첫 문단(오프라인, `MB_QA_WINDOW=1860x1045`, js): `web page`@1203,336 그대로 · **`files`@676,362**(전 791) · **`web server`@751,362**(전 866). 첫 줄이 " from a…" 로 이어져 끝까지 차고, 둘째 줄이 공백으로 시작하지 않는다. 1280 오프라인 화면에서도 문단이 줄 끝까지 찬다.
- daum·github 오프라인 화면: 카드 제목(…로 잘림)·About 글 감김 정상, 새로 겹친 글 없음. naver 는 오프라인에서 본문이 안 그려져(`nlog2` 캐시 공백 — 2단계와 같음) 문단을 볼 수 없었다.

### 측정 — `r7-s31` 대비

- **verify**: `scripts/verify.sh r7-s3g --base r7-s31 --corpus-base r7-s31 --added-tests --base-columns --corpus` — 1742 통과(기준 1735 의 이름 모두 있음 + 새 7), clippy·fmt 깨끗, 추적된 `compat-cache` 0. 코퍼스 차이 139(예상대로 — 아래). `pre-line`·성능 커밋 전후 두 번 돌려 139 줄이 같다(두 커밋은 출력에 닿지 않음).
- **①–⑥ 대 `r6-final`**: `controls_found`·`controls_missing`·`obs_*`(닿지 못함·가려짐)·`js_*`·`shadow7_*` 열이 `r7-s31` 과 한 글자도 다르지 않다 — 3-1 에서 정리한 `r6-final` 대비 상태(① 못 맞춤 3/20, ②′·③·⑥ 그대로, 닿지 못함은 줄기만) 그대로. **회귀 없음.**
- **차이 139 의 내역**(모두 "한 글 노드 = 한 상자"가 "줄마다 조각"이 된 몫):
  - `texts7`(16 사이트, 늘어남): 여러 줄 글이 줄마다 그리기 명령 하나. 예: enwiki 2338→2439, hani 221→308, korea-kr 205→256.
  - `slivers*` 줄고 `text_hidden_sr` 늘어남: sr-only(1px 클립) 글이 낱말마다 조각이 되어, 조각 대부분이 클립 밖 "숨은 글"로 세어진다(예전엔 1px 안에 걸친 한 상자 = sliver). microsoft 1→25, rustlang 2→16.
  - `text_hidden_other` 늘어남(7 사이트): 높이가 고정된 `overflow:hidden` 줄임 상자(2–3줄 말줄임) 아래 줄이 이제 따로 된 조각이라 통째로 클립 밖 — 예전엔 한 상자가 클립에 걸쳐 "잘린 글"이었다. d2 0→41(`div.post_txt` 590×40), korea-kr 2→35(`strong.tit`), enwiki 34→100(`vector-dropdown-content`), daum 23→51(`strong.tit_item` 48px), hani 7→33, yna 0→14(`p.lead` 45px), github 2→8. 그래서 d2 `text_cut` 24→4.
  - `document_height`(8 사이트, 모두 줄어듦): 이어 쓰기로 문단 줄 수가 준 몫. enwiki 12382→10677 · docsrs 7039→6744 · kowiki 11300→11051 · mdn 5578→5342 · rustlang 3621→3540 · apple 6063→6015 · github 6666→6642 · hani 8059→8044.
  - `viewport_elements`: enwiki 84→88 · mdn 80→82(문단이 짧아져 첫 화면에 더 들어옴). 관찰(`observation.txt`) 차이도 이 몫과 줄 바뀐 글 위치.
  - 콘솔 차이(bbc·mdn)는 시각·무작위 ping id(잡음).
- **0c 겹친 글 쌍**(괄호 = 화면 안):

| 사이트 | `r7-s31` | `r7-s3g` |
|---|---:|---:|
| enwiki | 0 | 0 |
| daum | 59 (4) | 59 (4) |
| apple | 580 | **633** |
| korea-kr | 6 | 6 |
| kakaocorp | 1 | 1 |
| kowiki | 3 | 3 |

  - apple +53 은 모두 y 4173–4198, 3-1 에서 본 Apple TV 갤러리(`position:absolute` `li` 9 개가 한 자리에 겹침 — 스크립트 transform 몫)다. 그 안의 캡션이 이제 줄마다 조각(가운데 정렬도 줄마다)이라 같은 겹침이 쌍으로 더 세어진다. 새로 겹친 곳은 없다.
- **⑦**(같은 세션 교대 — `r7-s31` 코드(`8ad1a87`) probe 를 임시 worktree 에서 빌드, A×5 B×5 A×5 B×5, 다른 빌드 없을 때, 10회 최소, ms). 교대를 세 번 돌렸다 — ㉠ `r7-s31` 대 3g 첫 두 커밋, ㉡ `r7-s31` 대 `r7-s3g`, ㉢ `r7-s31`+`edge_sizes` 수정만 대 `r7-s3g`:

| 사이트 | ㉠ `r7-s31` → `c8433a7` | 비 | ㉡ `r7-s31` → `r7-s3g` | 비 | ㉢ `r7-s31`+수정 → `r7-s3g` | 비 | 요소 |
|---|---|---:|---|---:|---|---:|---|
| enwiki | 221.4 → 244.0 | 1.102 | 223.6 → **191.8** | **0.858** | 201.6 → 195.9 | 0.972 | 1024 그대로 |
| github | 151.2 → 152.5 | 1.009 | 153.5 → 147.5 | 0.961 | 147.9 → 148.2 | 1.002 | 133 그대로 |
| yna | 182.3 → 182.4 | 1.001 | 187.9 → 182.0 | 0.969 | 183.6 → 183.0 | 0.997 | 391 그대로 |
| apple | 68.9 → 71.9 | 1.044 | 72.3 → 73.8 | 1.021 | 68.0 → 72.3 | **1.063** | 158 그대로 |

  - **첫 커밋의 enwiki +10.2%(㉠)** 는 줄 흐름이 요소마다 여백·테두리·안쪽 여백을 네 번(포장 왼·오, 배치 열기·닫기) 읽은 몫이었다. `sample` 프로파일로 보니 그 읽기(`edge_sizes`)가 변마다 `format!("{prefix}-{side}")` 로 속성 이름을 만들고 있었고, 이것이 enwiki 스타일+레이아웃에서 가장 큰 단일 비용이었다(옛 경로들도 같은 함수를 쓴다). 고친 것(`36418aa`): 쓰이는 세 접두(`margin`·`padding`·`border`)는 고정 이름, 줄 흐름은 요소마다 한 번 읽어 항목에 싣는다. 그래서 ㉡ 는 enwiki −14%.
  - **3g 자체 비용(㉢)**: `edge_sizes` 몫을 빼도 enwiki·github·yna 는 3g 가 비용이 없거나 조금 빠르고(enwiki −2.8% — 왜 빠른지는 따로 보지 않았다), **apple 만 약 +4ms(+6%)** — 갤러리 캡션 같은 여러 줄 가운데 정렬 글이 줄마다 상자(스타일 노드 사본 + 줄마다 글 재기)가 된 몫으로 본다. 6차식 상한(×1.10) 안이고 `r7-s31` 대비(㉡)로는 +2%.
  - 남은 3g 비용의 자리: 줄에 걸친 요소마다 스타일 노드 깊은 사본 하나 더(닫기 — 옛 경로도 요소마다 하나는 했다), 줄마다 글 조각 재기(셰이핑 캐시 키가 새 문자열).
- **0b**(`frame_replay`, release, 오프라인, 다른 빌드 없을 때, `r7-s31`(A)·`r7-s3g`(B) 를 같은 세션에서 A B A B A B, 3회 중앙값, ms):

| | `r7-s31` | `r7-s3g` |
|---|---:|---:|
| daum `#q` 타이핑 중앙값 · p95 | 105.5 · 109.0 | **101.6 · 104.9** |
| ↳ 목록 몫 · 래스터 몫 | 99.6 · 5.9 | 95.9 · 5.8 |
| daum 스크롤 입력 중앙값 · p95 · 사이 p95 | 12.1 · 15.0 · 1.1 | 12.2 · 14.3 · 0.9 |
| ↳ 목록 몫 · 래스터 몫 | 2.7 · 9.3 | 2.6 · 9.5 |
| enwiki 스크롤 입력 중앙값 · p95 · 사이 p95 | 44.8 · 277.5 · 243.3 | 45.5 · 248.4 · **214.1** |
| ↳ 목록 몫 · 래스터 몫 | 3.1 · 41.6 | 3.4 · 42.3 |

  - daum 타이핑 −3.9ms: 한 타마다의 전체 스타일·레이아웃(목록 몫)이 `edge_sizes` 수정으로 줄었다. 3-1 의 +1.9ms 를 되돌림.
  - enwiki 사이 프레임 p95 243→214: 사이에 끼는 다시 레이아웃이 ⑦ 처럼 빨라진 몫.
  - enwiki 스크롤 래스터 +0.7ms: 여러 줄 글이 줄마다 그리기 명령(줄마다 셰이핑)이 된 몫으로 보인다 — 흔들림 경계.
  - enwiki 검색칸 타이핑은 여전히 못 잰다(0b 와 같음).

### 찾은 것 (3g 범위 밖)

- **sr-only 글의 조각 세기**: 1px 클립 안 글이 낱말마다 조각이 되어 `text_hidden_sr` 가 늘었다. 화면·관찰에는 영향 없음(전처럼 안 보이고 이름에는 들어감). 지표 해석만 바뀜.
- **apple 갤러리 겹침**은 3-1 그대로(스크립트 transform 몫).
- 크기 재기(min-/max-content)는 여전히 옛 포장 — shrink-to-fit 상자 안 문단이 이어 쓰기 폭과 다르게 재질 수 있다. 눈에 띄는 사례는 아직 없음.

### 3g단계 끝 스모크 (사용자 — [`live-smoke.md`](live-smoke.md))

스크린샷은 실사이트 화면이라 저장소에 넣지 않는다.

| # | 결과 | 메모 |
|---|---|---|
| 6 | 통과 | 카드 판·뉴스 목록 그대로. 판 머리 "뉴스 ›" × 첫 탭은 3-1 과 같음(D2 — 8차) |
| 7 | 통과 | 머리글 3-1 그대로 |
| enwiki 첫 문단이 줄 끝까지 채움 | 통과 | 첫 문단·Function 문단 모두 줄 끝까지 차고 줄 앞 공백 없음 |

메모(2026-12-06 사용자 스모크):

- **enwiki 각주 위첨자 `[1]`·`[2][3]`·`[5]` 가 Chrome 보다 높이(글줄 위 약 16px) 떠 있고 뒤 글과 틈이 있다** — 3-1 스크린샷에도 같았다(3g 회귀 아님). `vertical-align: super` 의 올림 폭·줄 안 세로 정렬(3g 의 위 맞춤 한계)과 함께 볼 것.
- enwiki 본문 위 가는 가로선 둘(첫 문단 위 y≈637, "[5]" 줄 위) — 3-1 때부터 있음, 원인 미확인.
- daum 콘솔 새 줄: `window.getSelection` not a function(drag-search 스크립트), `[shared-comment] SDK 초기화 실패`.

## 결과 — 3-2단계 (2026-12-06)

작업 세션 하나. 부분마다 로컬 커밋과 코퍼스 라벨을 남겼다. 모두 오프라인(`MB_NET_CACHE_OFFLINE=1`)으로 돌렸고 실사이트에는 가지 않았다. 테스트 1742 → **1762**(+20), clippy·fmt 깨끗. 라벨 `r7-s3e`(3e) · `r7-s3f`(3f) · 끝 **`r7-s32`**(코드 `787a585`). 4단계는 손대지 않았다.

| 커밋 | 라벨 | 무엇 |
|---|---|---|
| `4fb0df5` | `r7-s3e` | 3e 인라인 `<svg>` 그리기 — 스타일 패스가 SVG 문서로 직렬화, resvg 로 장치 픽셀 크기에 래스터, 캐시 |
| `7de0024` | `r7-s3f` | 3f `mask-image` 알파 마스크 + 이미지 알파(투명 PNG·SVG 가 밑을 보임) + `data:` 이미지 |
| `787a585` | `r7-s32` | 성능 — 상속 고리가 부모를 먼저 찾음(3e 가 상속 목록에 SVG 칠 속성 11개를 더한 몫, 아래 ⑦) |
| 문서 | `r7-s32` | 이 절, `AGENTS.md`·`history.md` |

### 3e 인라인 SVG

- **길**: 스타일 패스가 `<svg>` 의 자손까지 스타일을 매기고(페이지 CSS 가 `path`·`g`·`use` 에 닿음), 그 하위 트리를 SVG 문서 하나로 직렬화해 `<svg>` 의 `StyledNode.svg` 에 싣는다(`style/svg.rs`). 그리기는 내용 상자에 `DisplayCommand::Svg` 하나 — 그리기 순서·transform·불투명도·클립은 다른 상자 그리기와 같다. 래스터 단계가 `<img src=*.svg>` 와 **같은 resvg 길**(`mb_dom::resource::rasterize_svg_markup` — `decode_svg` 에서 떼어낸 것)로 그린다.
- **왜 직렬화해 resvg 를 다시 쓰나**: path 문법 전부(호 포함)·도형·`use`→`symbol`·`viewBox`/`preserveAspectRatio`·`fill-rule`·그룹 불투명도·transform 을 이미 맞게 그리고, 깊이·캔버스 범위·격리 층 예산·패닉 잡기 같은 지킴이 `<img>` 용으로 이미 있다. 우리가 할 일은 "캐스케이드가 정한 것"을 문서에 옮기는 것뿐: 각 요소 `style` 에 부모와 다른 칠 속성만(`currentColor` 는 그 요소의 `color` 로 풀어서), 표현 속성은 그대로 두어 resvg 가 보통 우선순위(CSS > 속성)를 적용. 새 의존성 없음.
- **문서 밖 참조**: `<use href="#id">`·`url(#id)` 가 다른 `<svg>`(스프라이트 시트)의 요소를 가리키면 그 요소를 뒤쪽 `<defs>` 에 그대로 복사(문서당 64개까지).
- **상속**: `fill`·`stroke`·`stroke-width` 등 SVG 칠 속성을 상속 목록에 넣었다. HTML 부모에서 물려받은 `fill` 은 `<svg>` 의 자기 `fill` 속성을 이기지 않는다(CSS 규칙은 이김).
- **크기**: CSS·속성의 폭/높이, 없으면 300×150. **`viewBox` 만 있는 `<svg>`** 는 이제 Chrome 처럼 담는 블록 폭 × 비율 높이(인라인 흐름·레거시 블록·taffy 블록 자식) — google 앱 아이콘이 24px 칸에서 300×150 이었다(그려지기 전엔 안 보였고, 그리니 큰 원). flex/grid 항목일 때는 그대로 300×150(아래 남은 것).
- **캐시**: 스레드 캐시 `(문서 해시, CSS 크기, 장치 픽셀 크기)` → 래스터, 64 MB 넘으면 오래된 것부터, 실패도 기억. 다시 그리기·스크롤은 다시 파싱하지 않는다(테스트 `inline_svg_raster_is_cached_across_frames`). 장치 배율 2 에서는 2배 크기로 래스터(늘이지 않음 — 선명).
- **히트·관찰·손상**: `<svg>` 는 예전처럼 대체 요소 상자 하나 — 히트·관찰은 상자로, 손상·블릿은 새 명령의 경계(`command_bounds`)로. 자손은 레이아웃 트리에 없다(예전과 같음).
- **남은 것(손대지 않음)**: 그라디언트·필터·`<text>`·SVG 안 `clipPath`/`mask` 는 resvg 가 하는 대로 두었고 테스트하지 않았다(목표 아이콘에 없음). SVG 안 `:hover` 같은 상태 규칙은 스타일 패스의 상태 그대로(직렬화가 상태마다 다시 됨 — 해시가 다르면 새 래스터). `viewBox` 만 있는 `<svg>` 가 flex/grid 항목일 때 300×150.
- **확인(오프라인 화면, 1280)**: github 로고·옥티콘·파란 폴더 아이콘, apple 글로벌 내비 글리프, google 로고·검색 아이콘이 그려진다.

### 3f `mask-image`

- **파싱**: `mask` 단축 속성은 "이미 있다"고 했지만 실제로는 펴지지 않고 통째로 저장(`ValueKind::Other`)되고 있었다. 이제 `background` 층 문법(색 없음 + `alpha`/`luminance`·합성·SVG 상자 낱말)으로 `mask-image`·`mask-position-x/-y`·`mask-size`·`mask-repeat` 로 편다(빠진 것은 초기값으로). 롱핸드 넷과 `-webkit-` 별칭도. `@supports (mask-image: none)` 이 이제 참(그리지 않는 `mask-clip`·`-composite`·`-mode`·`-origin`·`-type`·`mask-border*` 와 그라디언트 마스크는 거짓 그대로) — enwiki 가 마스크 쪽 규칙을 탄다.
- **그리기**: `url()` 마스크가 있는 상자는 배경색을 **그 이미지의 알파를 통해** 칠한다(`render/mask.rs` — 색을 입힌 `ImageCommand`). 위치 영역·칠 영역은 테두리 상자(`mask-origin`/`-clip` 초기값). `mask-size`(cover·contain·길이·%), `mask-position`(%·calc), `mask-repeat`(`no-repeat`·`repeat-x/-y`·`repeat`; `space`/`round` 는 `repeat` 로). 확대·축소는 쌍선형.
  - 마스크 이미지가 **안 받아졌거나 깨졌으면 아무것도 칠하지 않는다**(Chrome: 실패한 마스크 층은 투명). enwiki 검은 네모의 정체가 마스크 없이 칠한 배경색이었다.
  - **그라디언트 마스크는 그리지 않는다** — 상자는 예전처럼 마스크 없이(그래서 `@supports` 도 거짓).
  - **가려지는 것은 배경색만**: 테두리·배경 이미지·글·자손은 마스크 없이 그대로(아이콘 상자엔 없는 것들 — 근사, 남은 것).
- **`data:` 이미지**: daum(`--mask-image: url(data:image/svg+xml;base64,…)` 를 `var()` 로)·naver·kakaocorp 마스크가 `data:` SVG 다. 받는 쪽은 http(s) 만이라, 그릴 때 `data:` 를 풀어 디코드하고 스레드 캐시(64 MB)에 둔다. 새 의존성 `data-url` 0.3(mb-dom) — **usvg 가 이미 쓰는 크레이트**라 Cargo.lock 에 이미 있고 새로 빌드되는 것 없음(WHATWG data: URL 처리, base64·퍼센트 인코딩).
- **받기**: `mask-image` URL 은 **문서의 요소에 맞는 규칙의 것만** 받는다(`querySelector` 와 같은 매칭). enwiki 는 아이콘마다 마스크를 선언해 ~150개인데 쓰는 것은 몇 개다. 배경 이미지처럼 `var()` 뒤의 http URL 은 받지 않는다(그대로).
- **이미지 알파(같은 배관)**: `LoadedImage::pixels` 가 `0xTTRRGGBB` — 흰 바탕에 평탄화한 색 + 위 바이트 TT = 255 − 알파. 불투명 픽셀은 모든 소비자가 쓰던 `0xRRGGBB` 그대로이고, 위 바이트를 안 보는 소비자는 예전처럼 흰 바탕 그림을 본다. `draw_image` 는 `RGB − TT` 로 미리 곱한 색을 되찾아 합성한다. 전에는 래스터 디코드가 알파를 버리고 저장된 RGB 를 그대로 칠해 투명 PNG 의 투명 픽셀이 (흔히) 검게 나왔다 — **daum 아이콘의 검은 테두리**(사용자 라이브 화면의 "뉴스" 아이콘 테두리), 카카오 로그인 단추 아이콘 테두리. 이제 `<img>`·배경 이미지가 밑을 보인다. 마스크가 알파를 읽으려면 어차피 필요한 배관이라 같은 커밋에 넣었다.
- **확인(오프라인 화면, 1280)**: enwiki 검은 네모가 사라졌다 — 오프라인에선 아이콘 URL(`load.php?…image=…`)이 캐시에 없어 **비어 보인다**(라이브에선 아이콘 모양이어야 함 — 스모크 8). 자물쇠 아이콘은 알파로 깨끗. daum "오늘의 소식" 아이콘·카카오 로그인 아이콘의 검은 테두리 없음. daum 의 `data:` 마스크(`.thumb_cp:after` 썸네일 자리)는 오프라인 첫 화면에 안 나와 화면으로는 못 봤고 합성 테스트로 확인. naver 는 오프라인에서 본문이 안 그려져(`nlog2` 캐시 공백) 볼 수 없었다.

### 진단만 — apple 갤러리 · kakaocorp slick NaN (오프라인 `live_qa js`)

- **apple Apple TV 갤러리**(`li.media-gallery-item` 에 transform 없음): 갤러리 스크립트(`endless-entertainment-gallery.built.js`)가 초기화 중 죽는다 — 키프레임 컨트롤러가 `new DOMMatrix(getComputedStyle(el).getPropertyValue("transform"))` 를 부르는데 **`DOMMatrix` 가 없다**(`typeof DOMMatrix` = `"undefined"`; QuickJS 는 `new undefined` 를 "not a function (near e.getPropertyValue)" 로 보고해 코퍼스는 `page-bug` 로 분류). 항목 18개 모두 `style` 없이 x=169 한 자리. **고칠 크기**: `DOMMatrix`(·`DOMMatrixReadOnly`) 흉내 — `none`·`matrix()`·`matrix3d()` 생성자, `a`–`f`·`m11`–`m44`·`is2D`·`isIdentity`, `multiply`·`translate`·`scale`·`inverse` 정도, JS 약 100줄 + 테스트. 한 줄이 아니라 손대지 않았다.
- **kakaocorp slick `translate3d(NaNpx…)`**: vue-slick-carousel 의 트랙 위치가 `-1 * slide.offsetLeft`(와 스와이프 쪽 `r.offsetLeft − …`)인데 **`offsetLeft`·`offsetTop`(·`offsetParent`)이 없다**(`undefined` → NaN). 오프라인에선 트랙 자식 찾기가 빗나가 0px 로 남아 NaN 은 재현되지 않았지만 같은 길이다. **고칠 크기**: `offsetParent`·`offsetLeft`·`offsetTop`(상자 − offsetParent 안쪽 여백 가장자리) 약 40줄 + 테스트.
  - **함께 찾은 것 — 첫 레이아웃 전 측정 0**: `offsetWidth`·`getBoundingClientRect`·`clientWidth` 가 첫 프레임 레이아웃 전에는 모두 0, `getComputedStyle().width` 는 `auto` 다 — 파싱 중 스크립트·`DOMContentLoaded`·`load`·`requestAnimationFrame`·`setTimeout 0` 모두(합성 페이지: 600px div 가 약 300ms 뒤 첫 프레임 다음에야 600). 설계된 "한 프레임 늦음"(`ElementRect` 주석)이다. kakaocorp 는 이것에 걸린다: GSAP ScrollTrigger 가 `load` 에서 고정(pin)할 요소(`.cont_main.area_banner`)를 0 으로 재고 `.pin-spacer` 에 `width: 0px`, 요소에 `width/max-width: 0px` 를 박아 둔다 → slick 목록이 영영 0 폭. **고칠 크기**: 측정을 읽을 때 DOM 이 바뀌었으면 동기 레이아웃(JS 안에서 스타일+레이아웃을 다시 부름 — 재진입) — 크다, 8차 후보.
  - 덤: Vue 의 접두어 정규화가 `msTransform` 에서 실패해 `el.style[undefined] = "translateX(0px)"` 를 하는데, 우리 `CSSStyleDeclaration` 은 이것을 이름이 `undefined` 인 선언으로 저장한다(Chrome 은 expando — `cssText` 에 안 나옴). 무해하지만 다름.

### 테스트 (+20)

- 3e(+11): `mb-render/tests/inline_svg.rs` 10(`path_fills_with_current_color_and_leaves_the_rest_transparent`·`page_css_reaches_the_svg_children`·`view_box_scales_into_the_css_box_centered`·`shapes_arcs_and_even_odd_fill`·`use_draws_a_symbol_from_a_sprite_sheet_elsewhere_in_the_page`·`group_transform_and_opacity_and_the_box_opacity`·`drawn_at_the_device_scale_not_stretched`·`a_broken_document_paints_nothing_and_keeps_its_box`·`svg_with_only_a_view_box_is_as_wide_as_its_container`·`an_inherited_fill_loses_to_the_svg_attribute_and_a_mirror_flips_it`) + `render::tests::raster::inline_svg_raster_is_cached_across_frames`. `percent_heights::inline_svg_takes_its_attribute_size` 는 `viewBox` 만 있는 svg 가 flex 밖에서 담는 폭이 되도록 기대를 바꿈.
- 3f(+9): `mb-render/tests/mask_image.rs` 6(`a_data_svg_mask_cuts_the_background_colour_to_its_shape`·`mask_size_position_and_no_repeat_place_one_icon`·`a_repeating_mask_tiles_across_the_box`·`a_mask_that_did_not_load_hides_the_background_and_a_gradient_mask_is_ignored`·`supports_mask_image_takes_the_masked_branch`·`a_transparent_image_shows_the_page_under_it`) + `mb-style` `mask_shorthand_and_longhands_feed_the_painted_mask` + `mb-dom` `pixels_keep_alpha_and_data_urls_decode` + `mb-page` `mask_images_are_fetched_only_for_rules_that_match`. 기존 넷을 새 모양에 맞춤: `supports_unrendered_value_false`(마스크 조건이 참 쪽으로), `flattens_transparent_svg_against_white`·`raster_decode_matches_the_reference_conversion_for_every_format`(위 바이트 = 투명도), `background_size_tile_rasterises_at_the_given_scale`(픽스처가 ARGB 꼴 `0xFF……` 이었음 — 이제 위 바이트 0xFF 는 완전 투명).

### 측정 — `r7-s3g` 대비

- **verify**: `scripts/verify.sh r7-s32 --base r7-s3g --corpus-base r7-s3g --added-tests --base-columns --corpus`(최종 코드 787a585) — 1762 통과(기준 1742 의 이름 모두 있음 + 새 20), clippy·fmt 깨끗, 추적된 `compat-cache` 0. 코퍼스 차이 75(아래 — 모두 설명됨). 787a585 전(7de0024)에 돌린 것과 75 줄이 같다(성능 커밋은 출력에 닿지 않음). 부분 라벨 `r7-s3e`(4fb0df5)·`r7-s3f`(7de0024)도 각각 verify 통과.
- **①–⑥ 대 `r6-final`**: `controls_found`·`controls_missing`·`obs_*`(닿지 못함·가려짐)·`js_*`·`shadow7_*`·`text_overlap7` 열이 `r7-s3g` 와 한 글자도 다르지 않다 — 3g 에서 정리한 `r6-final` 대비 상태 그대로. **회귀 없음.**
- **차이의 내역**(부분별 verify 로 나눠 봄 — 3e 는 `r7-s3e` 대 `r7-s3g` 7 줄, 3f 는 `r7-s3f` 대 `r7-s3e` 72 줄):
  - 3e: apple `clip_groups` 68→69(클립 묶음 안 새 Svg 명령). kakaocorp `iacvt` 202→203 · `decl_drop_total` 436→437 — svg 자식이 이제 스타일을 받아 `fill: var(--26LogoColor)`(선언 안 된 변수) 둘이 새로 세어지고 `fill: var(--colorFg11)` 하나가 빠짐(Chrome 도 같은 IACVT). bbc·mdn 콘솔은 시각·id(잡음).
  - 3f — `mask` 단축 속성을 읽게 됨: 선언 버림이 준다 — cratesio 107→3(여러 낱말 값), daum 53→25, kakaocorp 67→55(`viewport-unit` 4 의 5단계 버림이 사라짐), github 126→118, docsrs·kowiki. `parse_only` 가 모든 사이트에서 준다(마스크 낱 속성이 이제 형이 있는 값).
  - 3f — `@supports (mask-image: none)` 참: enwiki `supports_true` 32→66 · `supports_applied` 34→66 · `rule_kept` +32 · `iacvt` 26→10(마스크 쪽 규칙의 변수가 이제 정의됨), kowiki `supports_true` 8→25.
  - 3f — 문서에 맞는 규칙의 마스크 이미지를 받음: enwiki `offline_miss` 4→16(아이콘 12 개, `load.php` 가 캐시에 없음), mdn `img:2`. enwiki `clip_groups` 15→12(오프라인이라 아이콘이 안 그려짐).
  - `load_ms` 는 시간 재기 실행이 아니다(enwiki 1060→1040, daum 1557→1489 등 — 회귀 아님). hani 날짜·bbc/mdn 콘솔은 잡음.
- **0c 겹친 글 쌍**(괄호 = 화면 안): `r7-s3g` 와 같다 — enwiki 0 · daum 59 (4) · apple 633 · korea-kr 6 · kakaocorp 1 · kowiki 3 · github 0 · google 0.
- **⑦**(같은 세션 교대 — `r7-s3g` 코드 probe 를 임시 worktree 에서 빌드, A×5 B×5 A×5 B×5, 다른 빌드 없을 때, 10회 최소, ms). 두 번 돌렸다 — ㉠ 7de0024(3e+3f) 대, ㉡ 최종 787a585 대. 둘 사이에 3e·3f 나누어 재기(`r7-s3g`·`r7-s3e`·`r7-s3f` 셋 교대) 한 번:

| 사이트 | ㉠ `r7-s3g` → 7de0024 | 비 | ㉡ `r7-s3g` → `r7-s32`(787a585) | 비 | 요소 |
|---|---|---:|---|---:|---|
| enwiki | 191.0 → 195.7 | 1.025 | 191.1 → 189.6 | 0.992 | 1024 그대로 |
| github | 148.2 → 154.1 | 1.040 | 132.5 → 139.9 | **1.056** | 133 그대로 |
| yna | 182.2 → 188.7 | 1.036 | 166.3 → 168.0 | 1.010 | 391 그대로 |
| apple | 70.6 → 73.2 | 1.037 | 62.7 → 64.5 | 1.029 | 158 그대로 |

  - ㉠ 의 +2.5–4% 를 나누어 보니(셋 교대, 최소): github 147.3 / 3e 153.4 / 3f 153.6 — 모두 3e. yna 181.9 / 186.2 / 190.9 — 3e·3f 반씩. yna·enwiki 에는 `<svg>` 가 없으니 요소마다의 비용이다. 의심 = 3-2 가 상속 목록에 더한 속성 11 개(`fill`·`fill-opacity`·`fill-rule`·`stroke` 와 `stroke-*` 일곱): 상속 고리가 속성마다 "이 요소에 지정됐나"를 먼저 보고 부모 값을 찾았다. 고친 것(787a585): 부모 값을 먼저 찾고(대부분 없음 — 바로 넘어감) 지정 여부는 그다음. 출력은 같다.
  - ㉡: enwiki·yna 는 흔들림 안. **github +5.6%** 는 남는다 — github 첫 화면의 `<svg>` 자손 164 개(아이콘 path)가 이제 스타일을 받고 마크업으로 직렬화되는 몫(3e 기능 비용 — 레이아웃은 `<svg>` 상자 하나)으로 본다. apple +2.9% 도 svg(로고·아이콘) 몫. 6차식 상한(×1.10) 안.
  - 이 교대는 시스템 부하(load average 약 7 — 우리 것이 아닌 색인·전원 서비스)가 있을 때 돌았다. 교대라 두 쪽이 같은 부하를 받지만 ㉠·㉡ 의 절대값(github 148 대 132)이 다른 것은 그 몫이다. 비만 본다.
- **0b**(`frame_replay`, release, 오프라인, 다른 빌드 없을 때, `r7-s3g`(A)·`r7-s32`(B) 를 같은 세션에서 A B A B A B, 3회 중앙값, ms):

| | `r7-s3g` | `r7-s32` |
|---|---:|---:|
| daum 스크롤 입력 중앙값 · p95 · 사이 p95 | 11.7 · 15.7 · 1.6 | 12.0 · 14.8 · 1.9 |
| ↳ 목록 몫 · 래스터 몫 | 2.4 · 9.0 | 2.2 · 9.8 |
| enwiki 스크롤 입력 중앙값 · p95 · 사이 p95 | 44.3 · 487.0 · 432.2 | 44.1 · 244.8 · 279.6 |
| ↳ 목록 몫 · 래스터 몫 | 3.2 · 41.3 | 3.3 · 40.4 |

  - **캐시로 평평한가 — 그렇다.** 스크롤 입력 중앙값이 두 사이트 모두 흔들림 안(daum +0.3, enwiki −0.2). 인라인 SVG 래스터는 프레임 사이에 캐시되고(`inline_svg_raster_is_cached_across_frames`), `data:` 마스크는 한 번 풀어 스레드 캐시에 둔다(1600만 픽셀 한도) — 스크롤 프레임마다 다시 래스터·디코드하지 않는다.
  - daum 래스터 +0.8ms(9.0→9.8): 투명도 있는 아이콘·마스크가 이제 알파 합성(마스크는 쌍선형 + 색 입힘)으로 그려지는 몫. 흔들림 경계.
  - enwiki 는 오프라인에서 마스크 아이콘(`load.php`)이 캐시에 없어 마스크가 그려지지 않는다 — enwiki 숫자는 마스크 비용을 재지 않는다. p95·사이 p95 는 이번 부하에서 크게 흔들렸다(A 쪽 487 은 3g 때 248) — 비교하지 않는다.
  - 두 번째 회차는 A·B 모두 2배(daum 23.8 · 23.3) — 부하 순간. 중앙값이라 빠짐.

### 남은 것 (3-2 범위 밖)

- `DOMMatrix`(apple 갤러리) · `offsetLeft`/`offsetTop`/`offsetParent`(kakaocorp slick) · 첫 레이아웃 전 측정 0(동기 레이아웃) — 위 진단.
- 마스크: 배경색만 가림(테두리·배경 이미지·글·자손은 그대로), 그라디언트 마스크 안 그림, 층 하나, `mask-size` 의 `calc()` 는 못 읽음(enwiki `calc(max(1rem,10px))` → `auto` = 이미지 제 크기 — 20px 아이콘이 16px 대신 20px), SVG 마스크는 제 크기로 래스터해 늘임(쌍선형 — 2배 화면에서 조금 무름).
- 인라인 SVG: 그라디언트·필터·`<text>`·안쪽 `clipPath`/`mask` 테스트 안 함, flex/grid 항목의 `viewBox` 만 있는 svg 300×150.
- `data:` URL 은 마스크만 — `<img src="data:…">`·`background-image: url(data:…)` 는 여전히 안 받음(받는 쪽이 http(s) 만).
- `CSSStyleDeclaration` 이 `style[undefined]` 를 선언으로 저장.

### 3-2단계 끝 스모크 (사용자 — [`live-smoke.md`](live-smoke.md) 1–8)

스크린샷은 실사이트 화면이라 저장소에 넣지 않는다.

| # | 결과 | 메모 |
|---|---|---|
| 1 | 통과 | 검색칸이 넓은 초록 둥근 테두리 칸, N 로고(SVG) 보임 |
| 2 | 통과 | 뉴스스탠드 탭·언론사 줄·로그인 판. 그리드는 빈 칸(2단계와 같음) |
| 3 | 통과 | "안녕하세요" 칸 안 제자리, 자동완성 판 정상 |
| 4 | 통과 | 결과 URL 로 이동(기준대로). 결과 본문은 여전히 Google JS 확인 대체 문구(3-1 메모 — 맞추지 않음) |
| 5 | 통과 | 자동완성 판(D 로고·돋보기 아이콘) 정상 |
| 6 | 통과 | 카드 판·뉴스 목록 그대로, 판 머리 "뉴스 ›" × 첫 탭은 그대로(D2 — 8차) |
| 7 | 통과 | 머리글 한 줄 + 아이콘(햄버거·돋보기·언어·북마크·⋮·목차 접기) |
| 8 | 통과 | daum "뉴스" 아이콘 검은 테두리 없음·캐러셀 화살표 흰 원, github 로고·옥티콘·폴더 아이콘 |

메모(2026-12-08 사용자 스모크 — 3단계 끝 **1–8 모두 통과**):

- **google 홈 두들 그림이 검색칸 위를 덮는다**(그림 약 900×360 — Chrome 은 검색칸 위 영역 안). 두들은 날마다 바뀌어 캐시로 재현할 수 없을 수 있음 — 원인 미확인(그림 크기 지정·`max-height` 후보).
- google 검색칸 keydown 처리기: `d.getAttributeNode` not a function — `getAttributeNode` 없음(이동은 됨).
- github 콘솔: `reportError is not defined` ×5(전역 `reportError` 없음). 파일 목록의 커밋 메시지 칸이 회색 자리표시(지연 데이터 — 4c 비동기 fetch 후보), 경로 "tokio-rs / tokio" 의 `/` 가 `|` 처럼 위로, `master` 단추 글이 오른쪽에 붙음.
- enwiki 북마크 아이콘 아래 파란 작은 네모 하나 남음(그리지 못한 아이콘 하나 — 미확인).
- daum 콘솔은 3-1 때와 같음(`location`·`endsWith`·`Promise object expected`).

## 결과 — 3h단계 (2026-12-09)

작업 세션 하나. 3-2 진단과 스모크 콘솔에서 나온 작은 JS API 를 4단계 앞에 묶었다(사용자 "3h 넣기"). 모두 오프라인(`MB_NET_CACHE_OFFLINE=1`)으로 돌렸고 실사이트에는 가지 않았다. 테스트 1762 → **1772**(+10), clippy·fmt 깨끗. 라벨 **`r7-s3h`**(코드 `65f499e`). 4단계는 손대지 않았다.

| 커밋 | 라벨 | 무엇 |
|---|---|---|
| `65f499e` | `r7-s3h` | `DOMMatrix`·계산된 `transform`·`offsetParent/Left/Top`·작은 API 다섯·`top`/`parent`·`document.URL` |
| 문서 | `r7-s3h` | 이 절, `AGENTS.md`·`history.md` |

### 무엇을 넣었나

- **`DOMMatrix`·`DOMMatrixReadOnly`·`DOMPoint`(·`DOMPointReadOnly`, `WebKitCSSMatrix` 별칭)** — 순수 JS(`boot/geometry_boot.js`, `css_api.rs` 가 부름). 4×4 를 `m11…m44` 순서 16 수 + 2D 표시로 둔다. 생성자: 없음·`none`·`""` → 단위 행렬, `matrix()`·`matrix3d()`, px·각도만 쓰는 `translate*`·`scale*`·`rotate*`·`skew*`, 6·16 개 수열. 그 밖(`translate(1em)` 등)은 `SyntaxError`(Chrome 과 같음). `a`–`f`·`m11`–`m44`·`is2D`·`isIdentity`·`toString()`(2D 면 `matrix(…)`, 아니면 `matrix3d(…)`)·`multiply`·`preMultiplySelf`·`translate`·`scale`·`scale3d`·`rotate`·`skewX/Y`·`flipX/Y`·`inverse`(+ `…Self`, `invertSelf`)·`transformPoint`·`toFloat32/64Array`·`toJSON`·`fromMatrix`. 역행렬이 없으면 모두 NaN·`is2D` 거짓(명세).
- **계산된 `transform`**: 전에는 transform 이 있으면 `""` 였다(직렬화 없음). 이제 Chrome 처럼 `none` 또는 합성한 `matrix(a, b, c, d, e, f)` — 퍼센트는 마지막 레이아웃의 테두리 상자 크기로(상자가 없으면 0), 숫자는 유효숫자 6 자리. 원점(`transform-origin`)은 계산값에 안 들어간다(Chrome 과 같음). 엔진이 2D 라 z 몫(`translate3d(…, z)`)은 버려지고 `matrix3d` 는 내지 않는다.
- **`offsetParent`·`offsetLeft`·`offsetTop`** — `getBoundingClientRect` 와 같은 레이아웃 사각형(`ElementRect`)에서. `ElementRect` 에 왼·위 테두리 두께와 `position` 갈래(정적·위치 지정·`fixed`)를 더했다. CSSOM View 대로: 가장 가까운 위치 지정 조상, 정적 요소면 `td`/`th`/`table`, 아니면 `body`. 상자가 없거나 `fixed`·`body`·`html` 이면 `null`. 오프셋 = 테두리 가장자리 − 부모의 안쪽 여백 가장자리(부모 테두리를 건너뜀), transform 무시, 스크롤 무시. Chrome 처럼 **정적 `body` 가 부모면 문서 원점에서** 잰다(본문 여백 8px 이 들어감). `offsetWidth/Height` 는 이미 있었고 같은 사각형이라 맞는다. "한 프레임 늦음"은 그대로(첫 레이아웃 전엔 `null`·0).
- **작은 것**:
  - 전역 **`reportError(e)`**: `window` 에 `ErrorEvent('error', {error, message, cancelable})` 를 쏘고, 아무도 취소하지 않으면 잡히지 않은 에러와 같은 콘솔 줄(`Uncaught in reportError: …`).
  - **`getAttributeNode`·`setAttributeNode`**: `attributes` 가 만드는 것과 같은 `Attr` 객체(값이 살아 있음). `setAttributeNode` 는 이름·값을 읽어 쓰고 바뀐 것은 떨어진 `Attr` 로 돌려준다.
  - **`document.fonts`**(`FontFaceSet`): 엔진은 웹 폰트를 받지 않으니 기다릴 것이 없다 — `ready` 는 이미 풀린 약속(값 = 집합), `status` `loaded`, `check()` 참, `load()` → `[]`, `add`/`delete`/`has`/`clear`/`size`/`forEach`/반복, 이벤트는 받기만 하고 쏘지 않음. `FontFace` 생성자는 넣지 않았다.
  - **`PerformanceObserver`**: `observe`·`disconnect`·`takeRecords`(→ `[]`), `supportedEntryTypes` = `[]`. 항목을 만들어 내지 않는다(`mark`·`measure` 도 관찰자에게 안 감).
  - **`window.getSelection`·`document.getSelection`**(`Selection`): 엔진에 문서 글 선택이 없어(글칸은 따로 가짐) 빈 선택 — `rangeCount` 0, `type` `None`, `toString()` `''`. `addRange` 는 받은 범위 하나를 들고 있고(`getRangeAt(0)`·`toString`), `removeAllRanges`·`collapse` 등은 비운다.
- **콘솔에서 찾아 같이 넣은 한 줄 둘**(daum, 아래 5):
  - **`window.top`·`parent`·`frames` = `window`, `opener`·`frameElement` = `null`**(별칭 줄에 한 줄). 지금까지 `top`·`parent` 가 `undefined` 였다 — daum 의 `cannot read property 'location' of undefined` 가 `top.location`.
  - **`document.URL`·`documentURI`** = `location.href`. `top` 이 생기자 daum 광고 스크립트(GPT)가 `document.URL` 을 읽는 갈래로 가서 `'search' of undefined` 가 났다.

### 테스트 (+10)

- `mb-page` `tests/js_api.rs` 9: `dom_matrix_reads_a_computed_transform_as_chrome_prints_it`·`dom_matrix_constructors_and_methods`·`offset_parent_left_and_top_measure_from_the_padding_edge`·`report_error_fires_an_error_event_and_logs_unless_cancelled`·`get_attribute_node_and_set_attribute_node`·`document_fonts_is_a_settled_font_face_set`·`performance_observer_observes_nothing`·`get_selection_is_an_empty_selection`·`the_page_is_the_top_level_window_and_document_url_is_its_address`.
- `mb-page` `computed_style::tests::transform_resolves_to_a_matrix_like_chrome`.
- 기존 `prototypes_geometry.rs` 두 곳은 `ElementRect` 새 필드만 채움.

### 오프라인 확인 (`live_qa js`, 1280)

- **apple Apple TV 갤러리**: 갤러리 스크립트가 끝까지 돈다. `li.media-gallery-item` 18 개가 `style` 을 받는다 — `--progress: i; … transform: translate(943i px, 0px)`, 상자 x 169 · 1112 · 2055 · …(943px 간격으로 펼쳐짐). 0c 겹친 글 쌍 **633 → 6**(D2 목표 ≤84 맞춤). 남은 6 은 모두 `dup`(같은 글·같은 자리 — "YOASOBI"·"Animation" 등, 끝없는 갤러리가 복제한 항목이 원본과 같은 자리에 놓인 것으로 보임 — 미확인).
  - 덤: 항목 `style` 에 `z-index: NaN` 이 들어간다. 스크립트가 `parseInt(getComputedStyle(el).zIndex)`(`auto` → NaN)를 `el.style.zIndex` 에 넣는데, Chrome 은 잘못된 값이라 버리고 우리 `CSSStyleDeclaration` 은 글자 그대로 저장한다(3-2 의 `style[undefined]` 와 같은 갈래 — 선언 검증 없음). 캐스케이드가 `NaN` 을 받지 않는 낱말로 두어 그리기에는 영향 없음.
- **kakaocorp slick**: 위치에 NaN 이 없다(`style` 에 NaN 0 개). 트랙 셋 중 셋째(슬라이드 8)는 `offsetLeft` 0 · 659 · 1205 · 1919 로 제대로 재고 `width: 7616px`. **앞 둘은 여전히 0 폭** — GSAP 가 첫 레이아웃 전에 잰 0 으로 `.pin-spacer`·`.cont_main.area_banner` 에 `width: 0px`·`max-width: 0px` 를 박아 둔다(3-2 진단의 "첫 레이아웃 전 측정 0"). 동기 레이아웃(8차 후보)은 하지 않았다.
- **daum 콘솔**(오프라인 첫 화면): `'location' of undefined` 사라짐(`top`). `document.fonts`·`getSelection` 있음. 새로 보이는 것은 광고 스크립트(GPT `pubads_impl`·AdSense `show_ads_impl`)의 `TypeError: not a function` 둘 — **`document.elementFromPoint` 가 없다**(광고 가시성 검사). 한 줄이 아니라(히트 테스트를 JS 로 잇는 다리) 넣지 않았다 — 아래 남은 것. `'endsWith' of undefined` ×4 와 timer 의 `Promise object expected` 는 **오프라인에서 재현되지 않는다**(5초 기다려도 없음) — 라이브에서만 받는 스크립트로 보이며 원인·크기는 미확인.

### 측정 — `r7-s32` 대비

- **verify**: `scripts/verify.sh r7-s3h --base r7-s32 --corpus-base r7-s32 --added-tests --base-columns --corpus` — 1772 통과(기준 1762 의 이름 모두 있음 + 새 10), clippy·fmt 깨끗, 추적된 `compat-cache` 0. 코퍼스 차이 107(아래 — 모두 설명됨, 4 단계는 차이가 있어 0 이 아닌 코드로 끝남 — 이전 단계와 같음).
- **①–⑥ 대 `r6-final`**: ① `controls_missing` 모든 사이트 한 글자도 같음. ②′ hidden 0 · offscreen_x 5 그대로, `intercepted6` 합 50 → **47**(apple 8 → 5 — 갤러리 항목이 더는 한 자리에 쌓여 서로 가리지 않음). ③ 클래식 260/270 → **261/270**(google og 바), 모듈 8/19 → **9/19**(apple), 동적 72/102 그대로. ④ missing-api 0 그대로. ⑥ `shadow7` 6/6 그대로. **회귀 없음.**
- **차이 107 의 내역**(옛 엔진 `r7-s32` probe 를 같은 날 다시 돌려 날짜 잡음이 아님을 확인 — bbc·hani·daum·google 모두 옛 엔진은 `r7-s32` 코퍼스와 같은 값):
  - **apple(갤러리가 돎)**: `text_overlap7` 633 → 6 · `texts7` 247 → 180(한 자리에 겹쳐 그려지던 캡션이 화면 밖으로 펼쳐져 클립 밖), `clip_groups` 69 → 53, `elements_clipped_out`·`obs_u_clipped` 0 → 14 · `text_hidden_offpage` 0 → 34(943px 간격으로 펼친 항목이 갤러리의 `overflow` 클립 밖 — Chrome 도 같다, 갤러리 단추로 넘김), 닿지 못함 `obs_unreachable_ours` 29 → 35 · `intercepted` 53 → 37(가리던 쌓임이 풀린 대신 클립 밖 항목이 "clipped"로). `newly unreachable 1`: `#endless-entertainment-gallery-item-9-trigger` 항목 9 — 두 라벨에 다 있는 요소, 이제 클립 밖. 콘솔 에러 3 → 2·`js_module` 1/5 → 2/5(`DOMMatrix` 에러 사라짐). `decl_drop`·`iacvt` +2(갤러리가 돈 뒤 새로 매겨지는 `calc()` 선언 둘이 IACVT — 어느 선언인지는 안 봄).
  - **bbc**: `script_errors` 1 → 27 · `uncaught_dedup` 1 → 4. 동작은 같다 — React 가 복구 가능한 에러(#418·#423 수화 불일치)를 `typeof reportError === 'function' ? reportError : console.error` 로 알리는데, 이제 `reportError` 가 있어 Chrome 처럼 "Uncaught" 줄이 되어 스크립트 에러로 세어진다. 줄 수(26)·내용은 전과 같다.
  - **hani**: 같은 몫 — React #418 ×9·#423·#425 가 `reportError` 로(`script_errors` 0 → 11, `js_first_error` 가 React #425 가 됨 — 전에는 `console.error` 라 안 세어짐). 그리고 `top` 이 생겨 GPT 광고가 더 돈 몫: GPT 경고 2 줄, openx 요청 오프라인 미스 1(`offline_miss` 7 → 8), `elementFromPoint` 의 `not a function` 1, `dom_nodes6` +2.
  - **daum**: 요소 244 → 242 — 링크 둘(영상 카드 하나·연예 기사 하나, 둘 다 요소 id 가 늦게 붙은 것)이 빠짐, `dom_nodes6` −23. 카카오 AdFit 네이티브 광고 자리다: `na.min.js` 가 `try { parent.location } catch { return true }` 로 틀(frame) 안인지 보는데, `parent` 가 없을 때는 예외로 광고를 포기하고 그 자리에 대체 카드가 들어갔다. 이제는 맨 위 창으로 보고 광고를 요청한다 → `GET https://display.ad.daum.net/sdk/native` 오프라인 미스(`offline_miss` 2 → 3, `non_get_refused` 19 → 18) → 자리가 빈다. 라이브에서는 광고가 들어갈 자리. 콘솔: `'location' of undefined` → `not a function`(`elementFromPoint`). 나머지(`text_blocks`·`slivers`·`clip_*`)는 이 두 카드 몫.
  - **google**: og 바 스크립트의 `_._DumpException` not a function 이 사라짐(`js_classic` 12/13 → 13/13, 콘솔 에러 1 → 0). og 바가 끝까지 돌아 요소 하나(이름 없는 `clickable`)가 늘고(20 → 21, 화면 안), GET 아닌 요청 거절(`non_get_refused`) 4 → 7(og 바 핑).
  - enwiki·kowiki·yna·mdn 은 `observation.txt`·`console.txt` 만(시각·무작위 id 잡음, hani 날짜 줄 2026.12.07 → .09).
- **0c 겹친 글 쌍**(괄호 = 화면 안): enwiki 0 · daum 59 (4) · **apple 633 → 6** · korea-kr 6 · kakaocorp 1 · kowiki 3 · github 0 · google 0. D2 목표(enwiki 0 · daum 화면 안 ≤44 · apple ≤84) 셋 다 맞춤.
- **⑦**(같은 세션 교대 — `r7-s32` 코드(`bbf3423`, 문서만 바뀐 커밋) probe 를 임시 worktree 에서 빌드, A×5 B×5 A×5 B×5, 다른 빌드 없을 때, 10회 최소, ms):

| 사이트 | `r7-s32` | `r7-s3h` | 비 | 요소 |
|---|---:|---:|---:|---|
| enwiki | 192.0 | 192.7 | 1.004 | 1024 그대로 |
| github | 152.3 | 151.2 | 0.993 | 133 그대로 |
| yna | 186.4 | 187.6 | 1.006 | 391 그대로 |
| apple | 72.2 | 71.6 | 0.992 | 158 그대로 |

  - 넷 다 흔들림 안. 3h 는 JS 표면과 레이아웃 사각형에 필드 셋을 더한 것뿐이라 스타일·레이아웃 비용이 늘 자리가 없다. apple 은 갤러리가 돌아 항목이 펼쳐졌지만 요소 수·레이아웃 비용은 그대로다(같은 18 항목의 transform 만 다름 — 그리기는 이 열에 안 들어감).

### 남은 것 (3h 범위 밖)

- **`document.elementFromPoint`** 없음 — daum·hani 광고 스크립트(GPT·AdSense 가시성 검사). 히트 테스트를 JS 로 잇는 다리가 필요(작지 않음).
- **첫 레이아웃 전 측정 0**(동기 레이아웃) — kakaocorp 캐러셀 앞 둘이 0 폭. 8차 후보 그대로.
- `CSSStyleDeclaration` 이 잘못된 값(`z-index: NaN`)과 `style[undefined]` 를 그대로 저장(Chrome 은 버림·expando).
- daum 라이브 콘솔의 `'endsWith' of undefined` ×4 · `Promise object expected` — 오프라인 재현 안 됨, 미확인.
- 계산된 `transform` 은 2D 만(`matrix3d` 안 냄). `FontFace` 생성자 없음. 문서 글 선택 없음(`Selection` 은 빈 것). `window.onerror` 는 여전히 이벤트 하나를 받는다(Chrome 은 인자 다섯). `window.length` 없음.
- apple 남은 겹친 글 6(`dup` — 갤러리 복제 항목으로 보임, 미확인).

### 3h단계 끝 스모크 (사용자 — 라이브)

스크린샷은 실사이트 화면이라 저장소에 넣지 않는다.

| # | 확인 | 결과 | 메모 |
|---|---|---|---|
| A | apple 첫 화면 Apple TV 갤러리 — 항목이 한 자리에 겹치지 않고 가로로 펼쳐짐(갤러리 단추로 넘어감) | 통과 | 위 갤러리: 큰 포스터 한 장이 가운데, 점 8개 — 겹치지 않음(단추로 넘기는 것은 이번에 안 눌러 봄). 아래 서비스 띠(Arcade·Fitness·Music…)도 가로로 펼쳐짐 — 다만 칸 안에서 로고와 `Watch now`/`Play now` 단추가 겹침. 히어로·제품 타일 띠(x≈930–1130)는 3h 전부터 있던 것 — `r7-s32`(`8639738`)와 `r7-s3h` 오프라인 `live_qa shot`(1860×1045)이 픽셀 단위로 같음. 원인 요소 = 히어로 `IMG`(absolute, 200×692, `translateX(-100px)`) — 폭 200 은 auto 폭을 높이·비율로 못 구한 것으로 보임(미확인), iPad·AirPods·MacBook 타일도 같은 모양 |
| B | kakaocorp 첫 화면 캐러셀 — 위치가 NaN 이 아님(앞 두 캐러셀이 0 폭인 것은 알려진 한계 — 동기 레이아웃) | 통과 | NaN 점프 없음. 메인 비주얼 빈 칸은 알려진 한계 그대로. 새로 본 것: 내비 드롭다운 열 때 회색 딤이 깔림, 내비 메뉴가 로고와 줄이 안 맞음 |
| C | github `tokio-rs/tokio` 콘솔에 `reportError is not defined` 가 없음 | 통과 | `reportError` 가 생겨 감춰졌던 원인이 보임: `Uncaught in reportError: TypeError: Illegal constructor`(eval_script:229 — 커스텀 엘리먼트 생성 쪽으로 보임, 미확인), `Unable to get document domain` ×5(`document.domain` 없음), `e.ownerDocument.createRange is not a function`(ResizeObserver 콜백). 좁은 창에서 헤더 위 흰 띠 |
| D | daum 콘솔에 `'location' of undefined`·`'ready' of undefined`·`getSelection` 에러가 없음(광고의 `not a function` 은 `elementFromPoint` — 남은 것) | 통과 | 셋 다 사라짐. 남은 것: `not a function` ×2(`elementFromPoint`), `endsWith` ×4, `Promise object expected`, GPT 숨은 슬롯 경고. 좁은 창에서 검색창이 오른쪽으로 넘침 |

스모크에서 새로 본 빈 곳(어느 단계에 넣을지 미정 — 4단계는 성능이라 넣지 않음):

- JS API: `document.domain`, `document.createRange`, `Element.outerHTML`(메인 세션 진단 중 확인), HTMLMediaElement `load`/`pause`, `navigator.javaEnabled`, `HTMLLinkElement.hreflang`(apple localeswitcher), `Illegal constructor`(github).
- 레이아웃: apple 히어로·타일 absolute `IMG` 폭(위 A), apple 고정 내비 위로 본문(타일 사진·`Endless entertainment.` 제목)이 그려짐 — 쌓임 순서, apple 서비스 띠 칸 안 로고·단추 겹침, daum 좁은 창 검색창 넘침, kakaocorp 내비 줄 어긋남·드롭다운 딤, github 좁은 창 헤더 위 흰 띠.

## 결과 — 4단계 (2026-12-09)

작업 세션 하나. 4a·4b·4c·4e 를 차례로 넣고 부분마다 로컬 커밋과 코퍼스 라벨을 남겼다(4d 는 D4 대로 8차). 모두 오프라인(`MB_NET_CACHE_OFFLINE=1`, 지연은 `MB_NET_CACHE_DELAY_MS`)으로 돌렸고 실사이트에는 가지 않았다. 테스트 1772 → **1786**(+14), clippy·fmt 깨끗. 마지막 라벨 **`r7-s4`**. 5단계와 3h 스모크에서 새로 본 빈 곳은 손대지 않았다.

| 커밋 | 라벨 | 무엇 |
|---|---|---|
| `1f67407` | `r7-s4a` | 4a — 스크롤 블릿(그린 화면을 옮기고 드러난 띠만 래스터), 글 모양(셰이핑) 캐시, 휠 hover 붙잡기를 프레임이 끝난 때부터 셈 |
| `afc0daf` | `r7-s4b` | 4b — 하위 리소스 두 바퀴 병렬, 창에서는 이미지·favicon 을 첫 그림 뒤로, 페이지가 넣은 스크립트를 워커에서 받고 셸 프레임은 기다리지 않음, 모듈 정적 import 미리 받기, `MB_NET_CACHE_TRACE` |
| `1e4da73` | `r7-s4c` | 4c — `fetch`·비동기 XHR 을 워커로, 응답은 이벤트 루프에서(동기 XHR 은 그대로) |
| `c26685d` | `r7-s4e` | 4e — 키 하나에 입력칸만 다시 그림(스타일·레이아웃 건너뜀, 창만) |
| `0bdadfc` | — | 문서 — 이 절 |
| `f32e204` | `r7-s4` | 테스트 셋의 경쟁 고침 — 마지막 verify 에서 드러남: `send_beacon_queues_a_post_after_the_script`(두 비콘이 이제 워커에서 함께 나가 서버 도착 순서가 정해지지 않음 — 동기 XHR 이 먼저인 것만 단언), `a_window_frame_does_not_wait_for_a_fetch`(끊을 요청이 붙잡히지 않아 `abort()` 전에 답이 올 수 있었음 — 그 요청을 붙잡음), `a_window_paints_while_inserted_scripts_download_and_load_waits_for_them`(`/slow.js` 요청이 서버에 닿기 전에 셈 — 둘 다 닿을 때까지 기다림). 엔진 코드는 그대로 |

### 기준 다시 재기 (`r7-s3h` = `65f499e`, 0b·0d 와 나란히)

`frame_replay`(800×600@2x, 오프라인) 3회의 가운데 값. 0b·0d 는 0단계에서 잰 값이다. 판정은 D2 목표 그대로 하되, 새 기준이 더 낮은 곳은 새 기준의 절반으로 본다(naver·github). 기준에서 이미 맞은 목표는 없었다.

| 지표 | 0b·0d | `r7-s3h` | D2 목표 |
|---|---:|---:|---|
| enwiki 스크롤 래스터 몫(스크롤 입력 프레임 래스터 가운데 값, ms) | 40.6 | 41.9 | ≤16 |
| enwiki 사이 프레임 p95(스크롤 중 입력 없는 프레임, ms) | 224.1 | 210.8 | ≤16 |
| 첫 그림, 지연 100ms — enwiki | 1835 | 1851 | ≤918 (0d 의 절반) |
| 〃 daum | 2432 | 2744 | ≤1216 (0d 의 절반) |
| 〃 naver | 1843 | 1840 | ≤920 (새 기준의 절반) |
| 〃 github | 2112 | 2092 | ≤1046 (새 기준의 절반) |
| daum 한 타(타 프레임 가운데 값, ms) | 100.0 | 107.5 | ≤33 (D9 — 우리 탓일 때) |

- 첫 그림 0·50·100 전부(ms, load + 첫 프레임): enwiki 515·1255·1851 (0d 463·1196·1835), daum 882·1798·2744 (835·1819·2432), naver 169·1041·1840 (147·1066·1843), github 445·1334·2092 (415·1328·2112). 지연 100 에서 잡힌 응답 수: enwiki 44 · daum 137 · naver 30 · github 74.
- 그 밖의 기준: enwiki 스크롤 입력 프레임 가운데 값 45.5 · p95 247.3, daum 스크롤 13.5 · 16.4(래스터 10.8), daum 한 타 p95 117.1(목록 몫 101.4 · 래스터 6.1).
- daum 첫 그림이 0d 보다 늦은 것(2432 → 2744)은 3단계 사이에 늘어난 스크립트 몫이다(광고 스크립트가 `top` 을 보고 더 돎 — 3h). 그래서 daum 은 0d 기준으로 판정했다.

### 4a 스크롤 블릿

- **화면 = 페이지 + 덧그림**(`mb-render` `FrameScene`): 프레임이 페이지 명령(페이지 좌표)·세로 이동량·덧그림(크롬·캐럿 밖 것)으로 나뉘어 나온다. 셸의 `Canvas` 가 지난 장면과 비교해 세 갈래로 고른다 — 그대로 · 전부 래스터 · **옮기고 일부만**.
- **옮기고 일부만**: 페이지 영역(크롬 아래)의 픽셀 줄을 이동량만큼 `copy_within` 하고, 새로 드러난 띠 + 페이지 명령이 달라진 곳 + 덧그림이 달라진 곳 + 크롬이 아닌 덧그림이 있던 곳·있는 곳만 래스터한다. 고정(`fixed`·`sticky`) 상자는 페이지 명령이 "같은 화면 자리, 다른 페이지 좌표"로 바뀌므로 diff 에 잡혀 옛 자리·새 자리가 다시 그려진다.
- **안전하지 않으면 전부 래스터**: 이동이 장치 픽셀 정수가 아님 · 크롬 높이가 바뀜 · 크롬 위쪽이 불투명한 전폭 사각형으로 덮여 있지 않음(반투명 크롬) · 이동이 페이지 높이 이상 · 다시 그릴 넓이가 화면 절반 넘음. 테스트 넷(띠만 래스터 · 고정 상자 옛·새 자리 · 덧그림과 바뀐 안쪽 스크롤러가 번지지 않음 · 안전하지 않은 넷이 전부 래스터)이 매 프레임 결과를 전부 래스터와 픽셀 단위로 비교한다.
- **글 모양 캐시**: 띠를 래스터할 때 남은 비용이 글 셰이핑(띠당 8.5ms)이었다. 같은 글·크기·폭·글꼴이면 셰이핑 결과(줄·글리프)를 다시 쓰고 자리만 옮긴다(최대 8192, 차면 비움) → 띠당 1.8ms.
- **hover 붙잡기**: 5.5차 Q3 의 휠 뒤 100ms 붙잡기가 휠 이벤트 시각부터 세어, 그리기가 100ms 넘게 걸린 프레임 뒤에는 바로 hover 를 다시 계산(전체 다시 스타일)했다. 이제 셸이 프레임이 끝난 시각을 알려 주고(`set_frame_built_clock`) 그때부터 센다. enwiki 스크롤 중 hover 만으로 생긴 뷰 다시 짓기 → 1 회.
- **`background-attachment: fixed`**: 엔진이 아직 그리지 않는다(scroll 로 그림). 그래서 블릿 결과가 전부 래스터와 같다 — 따로 막을 일이 없고, 넣는 날 이 갈래를 "전부 래스터"에 더해야 한다(코드 주석).

| | `r7-s3h` | `r7-s4a` | `r7-s4` |
|---|---:|---:|---:|
| enwiki 스크롤 래스터 몫 | 41.9 | **3.0** | 3.1 |
| enwiki 스크롤 입력 프레임 가운데 값 · p95 | 45.5 · 247.3 | 6.6 · 8.9 | 6.6 · 9.0 |
| enwiki 사이 프레임 p95 | 210.8 | 202.4 | 210.0 |
| daum 스크롤 가운데 값 · 래스터 | 13.5 · 10.8 | 6.6 · 4.0 | 6.8 · 4.0 |

- **사이 프레임 p95 는 못 맞춤**. 원인을 쟀다(`MB_VIEW_MISS`·`MB_REPLAY_MUTATIONS`): 스크롤하는 동안 enwiki 목차 스크립트가 `li#toc-*.vector-toc-list-item` 의 `class`(지금 읽는 절 표시)와 `body.mediawiki`·제목 줄 목차 라벨을 **실제로 바꾼다**. 바뀔 때마다 문서 전체 다시 스타일·레이아웃(약 210ms)이다. 블릿과 상관없는 몫이고, 줄이려면 부분 다시 스타일·레이아웃(4d — 8차)이 필요하다.

### 4b 첫 그림을 하위 리소스 뒤로 미루지 않기

- **불러오기 두 바퀴**: 전에는 시트 → 글꼴 → 이미지 → 스크립트 → favicon 다섯 묶음을 차례로 받았다(묶음 안만 병렬). 이제 ① 스크립트 ∥ favicon ∥ 시트, ② 글꼴 ∥ 이미지(시트가 있어야 URL 을 앎) 두 바퀴.
- **창에서는 이미지를 뒤로**(`set_progressive_load` — 셸만): 시트·글꼴·동기 스크립트가 오면 바로 착지하고, 이미지·favicon 은 착지 뒤 워커가 받아 다음 프레임들에서 끼워 넣는다(그때 한 번 다시 레이아웃 — 크기 속성 없는 이미지는 그때 크기를 가짐). 받는 동안 다른 곳으로 가면 버린다(문서 세대).
- **페이지가 넣은 스크립트**(`createElement('script')`): 전에는 넣는 순간 그 자리에서 하나씩 받았다(차례로 왕복). 이제 넣는 순간 워커가 받기 시작하고, 실행은 그대로 넣은 순서대로 이벤트 루프에서. 셸의 드레인은 아직 안 온 것 앞에서 멈추고 다음 프레임으로 넘긴다. 창의 `load` 는 HTML 처럼 그 스크립트들이 끝날 때까지 기다린다(그동안 화면은 그려짐 — `readyState` 는 `interactive`).
- **모듈 정적 import 미리 받기**: QuickJS 는 그래프를 깊이 우선으로 하나씩 묻는다 — 단계마다 왕복. 이제 모듈 본문을 받으면 `import … from "x"`·`import "x"`·`export … from "x"` 를 가볍게 훑어(파서 아님) 해석되는 http(s) URL 을 한꺼번에 받기 시작한다. 해석은 부작용 없이(가져오기 맵 규칙을 고정하지 않음). 문자열 속 `import` 처럼 잘못 짚으면 안 쓰는 다운로드 하나.
- **probe·에이전트·테스트는 그대로 다 기다린다**(같은 결과). 다운로드가 병렬이 된 것만 같다.
- 도구: `MB_NET_CACHE_TRACE=1` 이 캐시 응답마다 시각·스레드·종류·URL 을 찍는다. `frame_replay` 가 뒤로 미룬 이미지가 들어온 때를 찍는다.

**enwiki 첫 프레임 몫이 지연과 함께 커진 이유(346 → 580)**: 트레이스로 봤다. 첫 프레임의 드레인에서 mw.loader 가 넣은 스크립트(`load.php` 둘 · `Special:CentralAutoLogin/start`)를 **프레임 안에서 차례로** 받았다 — 지연 100 이면 왕복 둘(약 200ms + α). 착지 전에도 같은 식으로 `load.php` 다섯 번이 차례로 받혔다(284 · 389 · 496 · 666 · 772ms). 4b 뒤로는 병렬로 받고 셸 프레임은 기다리지 않아, 지연 100 의 첫 프레임이 221–233ms(지연 0 과 비슷)다.

### 4c 비동기 `fetch`·XHR

- `__mb_net_start` 가 URL 을 확인하고(잘못된 URL 은 전처럼 호출 안에서 던짐) 워커에서 요청을 시작해 id 를 돌려준다. JS 쪽은 그 id 로 `fetch` 의 약속·XHR 객체를 들고 있고, 이벤트 루프(`drain_pending_jobs` 의 한 단계, 타이머 **앞**)가 끝난 요청을 `__mb_net_settle` 로 돌려준다.
  - probe·에이전트·테스트: 그 단계에서 나가 있는 요청을 모두 기다려 **요청한 순서대로** 전한다 — 같은 결과, 그리고 불러오기가 돌아올 때는 그 불러오기가 요청한 응답이 다 들어와 있다. 응답과 그 약속 사슬이 타이머보다 먼저인 것도 전과 같다.
  - 셸: 들어온 것만, 끝난 순서대로 전하고, 나가 있는 동안 프레임을 계속 그린다.
- **XHR**: 기본이 비동기가 됐다 — `send()` 는 바로 돌아오고 `readyState` 2·3·4 와 `load`/`error` 가 나중에. `open(m, u, false)` 는 전처럼 `send()` 안에서 끝난다(페이지가 막기를 청함). `abort()` 가 생겼다(답을 버리고 `readystatechange`(4) · `abort` 를 쏘고 UNSENT). `send()` 뒤에 단 `onload` 도 이제 불린다.
- **`fetch`**: 나가 있는 동안 `AbortSignal` 이 끊기면 그 이유로 거절(전에는 이미 끊긴 신호만).
- **요청 정책**: 페이지 요청은 모두 `__mb_net_start`(와 동기 XHR 훅) 한 곳을 지난다 — [`page-request-policy.md`](page-request-policy.md) 의 게이트가 들어갈 자리. P1–P6 은 넣지 않았다.
- 기존 테스트 둘을 고쳤다: 멀티파트 테스트는 다섯 요청이 함께 나가므로 순서 대신 `Content-Type` 으로 가린다. `sendBeacon` 테스트의 "동기 XHR" 은 `open(…, false)` 로 그 뜻을 지킨다.

**첫 그림(ms, 3회 가운데 값, load + 첫 프레임)**:

| 사이트 | 지연 | `r7-s3h` | `r7-s4b` | `r7-s4c` (= `r7-s4`) | 목표 |
|---|---:|---:|---:|---:|---|
| enwiki | 0 · 50 · 100 | 515 · 1255 · 1851 | 455 · 441 · 565 | 486 · 456 · **565** | ≤918 맞춤 |
| daum | 0 · 50 · 100 | 882 · 1798 · 2744 | 813 · 1197 · 1786 | 860 · 960 · **1083** | ≤1216 맞춤 |
| naver | 0 · 50 · 100 | 169 · 1041 · 1840 | 144 · 586 · 994 | 153 · 513 · **852** | ≤920 맞춤 |
| github | 0 · 50 · 100 | 445 · 1334 · 2092 | 413 · 720 · 1022 | 425 · 709 · **1013** | ≤1046 맞춤 |

- 4b 만으로는 daum(1786)·naver(994)가 모자랐다. 남은 대기를 트레이스로 보니 메인 스레드의 동기 `fetch`/XHR 이었다(daum: `ppub_config`·`regionWithWeather`·`pc_top_*.json`·`nac/2`·`sdk/native`, naver: `nac/1`) — 4c 몫.
- 남은 몫: daum 지연 0 에서도 착지가 약 700ms — 스크립트 실행(CPU) 몫이다. naver 의 메인 스레드 요청 둘(`gfp-display-glog-logger.js`·`nlog2`)은 동적 `import()` 의 오프라인 미스.
- enwiki 지연 0 첫 프레임이 324 → 382ms 로 늘었다(합 455 → 486): 착지 때 받던 응답이 첫 프레임 드레인에서 전해지며 그 일이 첫 프레임으로 옮겨진 몫. 지연이 있으면(실제 망) 그만큼 먼저 그린다.

### 4e daum 타이핑

**원인 재기**(D9 — 먼저 잼):
- 한 타 프레임 약 96ms 중 뷰 다시 짓기가 69ms(스타일 19.3 · 레이아웃 45.5 · 디스플레이 목록 2.9 · 클립 1.1, `MB_PROFILE`).
- 우리 타이핑 길(`push_char_to_input_value`·`pop_char`·IME `replace_composition`)이 `value` 를 쓰고 `document.touch()` 로 문서 리비전을 올린다 → 다음 프레임이 뷰 전체를 다시 짓는다. **임시 스위치로 이 `touch` 만 빼자 한 타 프레임이 96 → 7.4ms** — 한 타 프레임의 전체 다시 하기는 **우리 무효화 탓**이다.
- 페이지 스크립트가 타이핑 중 바꾸는 것(`MB_REPLAY_MUTATIONS=2`, 12 타): 검색 묶음 `div.group_search` 의 class `add` ↔ `add on` 왕복 12+12 번, 같은 값 다시 쓰기(`button#btnResetHeader` style 47 · `input#q` value 24 · `div.box_suggest` style 13 · `div.suggest-layer-holder` class 13). 이것들은 한 타 프레임이 아니라 **그 뒤 프레임**에 온다(타마다 약 95ms 짜리 프레임 하나 — "type other" 의 16ms 넘는 프레임 14–16 개). 이 몫은 페이지 몫이고 8차(4d)로 남긴다.

**빠른 길**(우리 탓이므로 넣음): 타이핑 길이 편집을 적어 두고(`note_value_edit`), 다음 프레임에서 캐시된 뷰가 꼭 그 편집만큼 뒤져 있으면 — 같은 입력칸, 그 사이 문서를 건드린 다른 것이 없음(`input` 처리기가 DOM 을 바꾸면 리비전이 편집을 지나가 지금 길로), 같은 뷰포트·hover·focus·active·`@media`, 그리고 어떤 규칙의 선택자도 입력값을 읽지 않음(`[value]`·`:placeholder-shown`·`:invalid`·`:dir()` — `Selector::reads_control_value`), `dir=auto` 아님 — 그 칸 상자의 `value` 만 고치고 디스플레이 목록만 다시 만든다(`view::repaint_field_value`, daum 약 3ms). 입력칸의 값은 칠해지는 글일 뿐 레이아웃이 읽지 않는다(칸 크기는 스타일에서). **창에서만** — 에이전트·probe·테스트는 늘 뷰 전체를 짓는다.

| | `r7-s3h` | `r7-s4a` | `r7-s4c` | `r7-s4` |
|---|---:|---:|---:|---:|
| daum 한 타 가운데 값 | 107.5 | 97.8 | 100.9 | **11.3** (3회 11.3 · 11.1 · 11.4) |
| daum 한 타 p95 | 117.1 | 99.1 | 102.2 | 98.7 |

- 목표 ≤33ms 맞춤. p95 가 높은 것은 12 타 중 1–2 타가 여전히 지금 길을 타서다 — 바로 앞 프레임들 사이에 페이지가 DOM 을 바꿔 캐시된 뷰가 편집보다 더 뒤져 있을 때.
- 4a–4c 사이의 97.8 → 100.9 는 4c 뒤 daum 의 비동기 응답(지역 날씨 등)이 들어와 페이지가 조금 커진 몫으로 보인다(미확인). 기준 107.5 보다는 늘 낮았다.
- 테스트 둘: 세 타 + 백스페이스의 디스플레이 목록이 빠른 길과 뷰 전체 짓기에서 똑같음(빠른 길 4 번 탐), `:placeholder-shown` 규칙이 있거나 `input` 처리기가 페이지를 바꾸면 빠른 길을 안 탐(결과는 같음).

### 측정 — D2 목표 판정

| 지표 | 0b·0d | `r7-s3h` | `r7-s4` | 목표 | 판정 |
|---|---:|---:|---:|---|---|
| enwiki 스크롤 래스터 몫 | 40.6 | 41.9 | 3.1 | ≤16 | **맞춤** |
| enwiki 사이 프레임 p95 | 224.1 | 210.8 | 210.0 | ≤16 | **못 맞춤** — 목차 `class` 토글마다 전체 다시 스타일(4d, 8차) |
| 첫 그림 지연 100 enwiki | 1835 | 1851 | 565 | ≤918 | **맞춤** |
| 〃 daum | 2432 | 2744 | 1083 | ≤1216 | **맞춤** |
| 〃 naver | 1843 | 1840 | 852 | ≤920 | **맞춤** |
| 〃 github | 2112 | 2092 | 1013 | ≤1046 | **맞춤** |
| daum 한 타 | 100.0 | 107.5 | 11.3 | ≤33 | **맞춤** |

- **verify**(부분마다): `r7-s4a` 1777 · `r7-s4b` 1782 · `r7-s4c` 1784 · `r7-s4e` 1786 · `r7-s4` 1786 통과(앞 라벨의 이름 모두 있음), clippy·fmt 깨끗, 추적된 `compat-cache` 0. 위 경쟁 셋은 고친 뒤 `script_loading` 40 회·`js_api` 16 회 연속 통과. 따로 본 것 하나: 전체 테스트를 여러 번 돌리면 `console_debug_logs`(`console.time` 의 `t: 0 ms` 단언)가 가끔 실패한다 — 4단계와 무관한 옛 테스트, 부하에서 밀리초 경계를 넘는 것으로 보임(미확인), 손대지 않음.
- **코퍼스 차이**(앞 라벨 대비):
  - 4a(6): bbc Optimizely 시각, mdn 콘솔 잡음, yna `v=` 시각 파라미터와 새 `TypeError: not a function` 하나(콘솔 에러 4 → 5). 옛 `r7-s3h` probe 를 오늘 다시 돌려도 같은 줄이 3/3 나온다 — 날짜에 따른 광고 스크립트 갈래(GPT 의 `elementFromPoint`)이지 4a 가 아니다.
  - 4b(9): bbc·mdn 잡음 + **`offline_miss` 늘어남** — github 10 → 44(js 5 → 39) · naver 6 → 8 · apple 3 → 4. 모두 모듈 미리 받기가 요청한 **진짜 import 청크 URL**(`assets/11231-….js` 등)이다. 같은 그래프의 다른 모듈이 오프라인 미스로 실패하자 옛 엔진은 거기서 요청을 멈춰서 녹화에 없던 것들 — Chrome 도 정적 그래프를 한꺼번에 받는다. 그 밖의 열(요소·콘솔·레이아웃)은 같다.
  - 4c(4) · 4e(3): bbc·mdn 잡음뿐(mdn Glean 핑 순서·노드 번호 +10 — 요약은 같음).
- **①–⑥ 대 `r6-final`**: `controls_*`·`obs_*`(닿지 못함·가려짐·`intercepted6`)·`js_*`(클래식·모듈·동적·missing-api)·`shadow7_*`·`text_overlap7` 51 열이 `r7-s3h` 와 한 글자도 다르지 않다(`r7-s4e` 코퍼스) — 3h 에서 정리한 `r6-final` 대비 상태 그대로. **회귀 없음.** (`offline_miss` 가 는 것은 위 4b 몫 — 녹화에 없던 import 청크를 요청한 것이고, 그 청크가 없어도 실패하는 모듈은 전과 같다.)
- **⑦**(같은 세션 교대 — `r7-s3h` 코드(`65f499e`) probe 를 임시 worktree 에서 빌드, A=`r7-s3h` · B=`r7-s4e`(4단계 엔진 변경 전부), A×5 B×5 A×5 B×5, 다른 빌드 없을 때, 10회 최소, `style_layout_ms`):

| 사이트 | `r7-s3h` | `r7-s4` | 비 | 상한 | 요소 |
|---|---:|---:|---:|---:|---|
| enwiki | 188.5 | 191.7 | 1.017 | 1.05 | 1024 그대로 |
| github | 152.7 | 152.9 | 1.001 | 1.10 | 133 그대로 |
| yna | 187.6 | 187.2 | 0.998 | 1.10 | 391 그대로 |
| apple | 71.3 | 71.3 | 1.000 | 1.10 | 158 그대로 |

  - 넷 다 상한 안. enwiki 의 +1.7% 는 A 첫 회(188.5)가 홀로 낮은 몫이다 — 나머지 A 아홉 회는 191.7–199.6, B 열 회는 191.7–201.4 로 겹친다(가운데 값 A 193.8 · B 194.5). 4단계는 스타일·레이아웃 길을 바꾸지 않았다(4e 빠른 길은 창에서만, probe 는 늘 뷰 전체).
  - 타이핑은 위 4e 표대로 107.5 → 11.3 — 회귀 아님.

### 못 맞춘 것

- **enwiki 사이 프레임 p95**(210 대 목표 16): 블릿으로 줄일 수 있는 몫이 아니다. 목차 스크립트가 스크롤 중 `class` 를 실제로 바꾸고, 바뀔 때마다 문서 전체 다시 스타일·레이아웃이다 → 부분 다시 스타일·레이아웃(4d, 8차).
- **daum 타이핑의 페이지 몫**: 한 타 프레임은 11ms 가 됐지만 타마다 그 뒤 프레임 하나가 약 95ms 다(페이지가 검색 묶음 `class` 를 바꾸고 같은 값을 다시 씀). 같은 값 쓰기는 리비전을 올리지 않게 하면 일부 줄 수 있으나(아래), 실제 `class` 왕복은 4d 몫.

### 알려진 한계

- 블릿은 `mb-shell` 창만. `mb-mcp --window` 창은 여전히 매 프레임 전부 래스터(`frame.present`).
- `background-attachment: fixed` 미구현(scroll 로 그림) — 넣는 날 블릿의 "전부 래스터" 조건에 더해야 함.
- 뒤로 미룬 이미지가 오기 전에 다른 곳으로 가면, 그 페이지의 기록 항목(뒤로/앞으로)은 그 이미지 없이 남고 돌아와도 다시 받지 않는다.
- 페이지가 넣은 `<link rel=stylesheet>` 는 여전히 넣는 순간 동기로 받는다(3c 길). 동기 XHR 은 뜻대로 동기.
- 셸은 이미지 외의 다운로드(스크립트·`fetch`·XHR)가 나가 있는 동안 프레임을 계속 그려(16ms 간격) 도착을 본다 — 깨우기 훅이 아니라 폴링.
- 창의 `load` 는 페이지가 넣은 스크립트를 기다리느라 늦게 온다(HTML 과 같음). 광고처럼 스크립트가 끝없이 스크립트를 넣으면 `load` 가 오지 않을 수 있다(브라우저도 같음).
- 모듈 미리 받기는 가벼운 훑기 — 동적 `import()` 는 미리 받지 않고, 문자열 속 `import` 를 잘못 짚으면 안 쓰는 다운로드 하나.
- 타이핑 빠른 길: 창만, 값을 읽는 선택자가 하나라도 있으면 안 탐. 조상 상자들이 들고 있는 그 칸의 스타일 노드 사본은 옛 값으로 남는다(그리기는 칸 자기 상자만 읽음, 다음 전체 짓기에서 맞춰짐).
- 같은 값으로 속성을 다시 써도(`setAttribute('style', 같은 값)`) 리비전이 올라 전체 다시 짓기다(daum 타이핑 뒤 프레임 몫의 일부) — 손대지 않음.

### 4단계 끝 스모크 (사용자 — 라이브)

스크린샷은 실사이트 화면이라 저장소에 넣지 않는다.

| # | 확인 | 결과 | 메모 |
|---|---|---|---|
| A | enwiki 를 빠르게 스크롤 — 글·상자가 번지거나 끌리지 않고, 고정(sticky) 머리가 제자리에 있음 | 통과 | 사용자 "스크롤 관련해서는 진짜 확실히 부드러워짐", 번짐 없음. "위키피디아가 살짝 렉" — 목차 `class` 토글마다 전체 다시 스타일(못 맞춘 사이 프레임 p95, 4d 8차)과 맞는 크기. 새 콘솔: `Uncaught in mouseout listener: cannot read property 'cloneNode' of undefined`(load.php — 원인 미확인) |
| B | daum 첫 화면이 빨리 나옴(이미지는 뒤따라 채워짐) | 통과 | 사용자 "첫 화면 속도랑 타이핑도 좋아진거 같은데" |
| C | daum 검색칸 타이핑이 가벼워짐 | 통과 | 같은 말. 검색 Enter 로 결과 페이지 이동도 그대로(스모크 5) |
| D | github 파일 목록이 멈춤 없이 채워짐 | 부분 | 파일 이름 목록은 바로 그려지고 멈춤 없음. 그러나 맨 위 최근 커밋 줄과 파일마다 커밋 메시지·시각 칸이 여전히 회색 자리표시 — 4c 뒤에도 그대로라 막히는 요청 탓은 아님. 콘솔은 3h 와 같음(`Illegal constructor`·`document.domain`·`createRange`) — 그 데이터 칸을 그리는 스크립트가 이 에러로 멈춘 것으로 보임(미확인) |

같이 본 것(사용자 스크린샷 — 2026-12-09):

- 스모크 목록 회귀: 5(daum 검색 Enter → `search.daum.net` 결과로 이동) · 7(enwiki 머리글 한 줄) · 8(github 로고·옥티콘) 그대로 통과.
- daum 검색 결과 주소에 `q=` 가 **두 번**(`…&q=안녕하세요&q=안녕하세요`) — 폼 직렬화가 같은 칸을 두 번 넣거나 숨은 `q` 칸이 있는 것(미확인, Chrome 은 한 번).
- daum 검색 결과 페이지(처음 봄): 영화 정보 칸의 항목 이름(개봉·장르·출연·평점…)이 서로 겹치고, `관련` 칸이 납작함, 탭 옆 작은 아이콘이 깨진 글자처럼 보임.
- enwiki: `Read` 탭 밑 북마크 아이콘 아래에 작은 파란 네모, `From Wikipedia…` 위 구분선이 본문 가운데부터 시작.

## 결과 — 4h단계 (2026-12-09)

작업 세션 하나. 4단계 끝 스모크와 3h 스모크에서 본 작은 빈 곳을 5단계 앞에 묶었다(사용자 "빈 곳 묶음 먼저" — 3h 와 같은 모양). 부분마다 로컬 커밋과 코퍼스 라벨을 남겼다. 모두 오프라인(`MB_NET_CACHE_OFFLINE=1`)으로 돌렸고 실사이트에는 가지 않았다. 테스트 1786 → **1795**(+9), clippy·fmt 깨끗. 마지막 라벨 **`r7-s4h`**(코드 = `d0b835b`). 5단계·레이아웃 빈 곳·`elementFromPoint`·P1–P6 은 손대지 않았다.

| 커밋 | 라벨 | 무엇 |
|---|---|---|
| `bebf8b3` | `r7-s4h1` | 4h-1 — `new CSSStyleSheet()`(떨어진 규칙 목록)·`document.domain`·`Range`/`document.createRange()` |
| `7a4d072` | `r7-s4h2` | 4h-2 — 폼의 이름·번호 접근(`form.q`·`form[0]`) — daum 검색 주소의 `q` 두 번 |
| `d0b835b` | `r7-s4h3` = `r7-s4h` | 4h-3 — `outerHTML`·`HTMLMediaElement` 자리표시(`<audio>`·`<video>`)·`navigator.javaEnabled()`·`<link>`/`<a>` 반영 속성(`hreflang` 등) |
| 문서 | `r7-s4h` | 이 절, `AGENTS.md`·`history.md` |

### 1. github 커밋 칸 — 콘솔 에러 셋

**진단**(캐시된 `core-*.js` 를 읽고):

- **`Illegal constructor`(`eval_script:229:42`) = `new CSSStyleSheet()`.** 229 행 42 열은 우리 `insertion_boot.js` 의 `CSSStyleSheet` 생성자(던지기만 함)다. 던지는 쪽은 github `core-*.js` 의 커스텀 엘리먼트 지연 정의기: 기다리는 선택자마다 `new CSSStyleSheet()` 에 `insertRule(선택자 + '{}')`·`deleteRule(0)` 으로 "올바른 선택자인가"를 보고, 던지면 `reportError` 후 그 선택자를 **버린다** — 그 선택자로 깨어나야 할 요소는 끝내 정의되지 않는다. 3h 에서 `reportError` 가 생겨 이 에러가 처음 보였다.
- **`Unable to get document domain` ×5** = 같은 `core-*.js` 의 쿠키 도우미가 `document.domain` 을 읽고 `null`/`undefined` 면 던진다.
- **`e.ownerDocument.createRange is not a function`**(ResizeObserver 콜백) = React DOM 이 글 노드의 상자를 `createRange()` + `selectNodeContents` + `getClientRects` 로 잰다. 코드 보기·복사 단추도 `setStart`/`setEnd`/`selectNode` 로 범위를 만들어 `getSelection().addRange` 에 준다.

**넣은 것**:

- **`new CSSStyleSheet()`**: 어느 노드에도 붙지 않은 규칙 목록 — `insertRule`(규칙 하나인지는 `<style>` 과 같은 `split_rules` 검사, `__mb_cssom_one_rule`)·`deleteRule`·`cssRules`·`media`(옵션)·`disabled`. 어디에도 적용되지 않는다. **`replace`·`replaceSync`·`adoptedStyleSheets` 는 여전히 없다** — 적용할 길이 없고, Lit(mdn)는 `'replace' in CSSStyleSheet.prototype` 과 `adoptedStyleSheets` 로 `<style>` 대체 길을 고르므로 그 길을 지킨다. 옛 테스트 `css_style_sheet_is_a_global_without_constructable_parts` 의 "`new` 는 던짐" 기대만 바꿨다.
- **`document.domain`**: 호스트 이름(`file:`·`about:blank` 는 `''`). 옛 setter 는 같은 호스트나 점으로 끝나는 상위 도메인(점이 하나 이상 있는 것)만 받아 읽기 값만 바꾼다 — 출처 하나·틀 없음이라 그 밖에 바뀌는 것은 없다. 나머지는 `SecurityError`.
- **`Range`·`document.createRange()`**(`boot/range_boot.js`): 경계점(조상마다의 자식 번호 + 오프셋을 사전순 비교), `setStart`/`setEnd`/`setStart·EndBefore·After`/`selectNode`/`selectNodeContents`/`collapse`/`cloneRange`/`detach`, `collapsed`·`commonAncestorContainer`, `compareBoundaryPoints`·`comparePoint`·`isPointInRange`·`intersectsNode`, `toString`, `createContextualFragment`(`<template>` 로 파싱 — 스크립트는 안 돎). **기하**는 레이아웃 사각형(`__mb_elem_box_metrics`/`__mb_elem_client_rects`, 한 프레임 늦음)에서: 범위 안 요소는 그 상자, 글 노드는 그 줄 상자들. 일부만 걸친 글 노드도 **노드 전체 상자**(글자 단위 기하 없음). 접힌 범위는 글 안이면 폭 0 사각형 하나, 요소 사이면 빈 목록.

**오프라인 확인 — 여기서 멈춤.** 오프라인으로는 github 커밋 칸을 볼 수 없다:

- github 의 모듈 그래프가 오프라인에서 아예 돌지 않는다 — `core-*.js` 는 캐시에 있지만 정적 import 인 `react-core-*`·`react-compiler-runtime-*`·`scheduler-*` 등이 `compat-cache/net` 에 없어(4b 의 미리 받기 뒤 `offline_miss` 44 — 4단계 절) 그래프 전체가 실패한다. 코퍼스 github 콘솔이 4h 앞뒤 모두 0 줄인 것도 그래서다(라이브에서만 보이는 에러).
- 커밋 칸 데이터 응답(`latest-commit`·`tree-commit-info` 류)도 캐시에 없다(`MB_NET_CACHE_TRACE=1` — 요청 자체가 나가지 않음). 받지 않았다.
- 그래서 고친 것은 합성 테스트로만 확인했다: github 번들이 쓰는 그 선택자 검사 모양(`(frag ||= createDocumentFragment()).querySelector(e); (sheet ||= new CSSStyleSheet).insertRule(`${e}{}`); deleteRule(0)`)이 올바른 선택자에 참, 깨진 것에 `SyntaxError`. **칸이 채워지는지는 라이브 스모크 몫**이다. 지연 정의가 막혔던 것이 회색 칸의 원인이라는 것은 아직 가설이다(그 요소들이 커밋 칸을 그리는지 오프라인에서 볼 수 없음).

| 콘솔 줄 (라이브 스모크에서 본 것) | 4h 뒤 (기대) |
|---|---|
| `Uncaught in reportError: TypeError: Illegal constructor at eval_script:229:42` | 없음(`new CSSStyleSheet()` 가 됨) |
| `script error: Unable to get document domain` ×5 | 없음 |
| `Uncaught in ResizeObserver callback: TypeError: not a function (near "e.ownerDocument.createRange")` | 없음 |

### 2. daum 검색 주소의 `q=` 두 번 — 우리 탓

- **재현**(오프라인, `live_qa enter https://www.daum.net/ '#q' abc`): 주소창 `https://search.daum.net/search?w=tot&DA=YZR&t__nil_searchbox=btn&q=abc&q=abc`.
- **페이지에 `q` 칸이 둘인가 — 아니다.** 캐시된 daum HTML 에는 폼이 없고(스크립트가 그림), 스크립트가 돈 뒤 폼 `#daumSearch` 의 칸은 숨은 `w`·`DA`·`t__nil_searchbox`·`sug`·`sugo`·`sq`·`o` + 글칸 `q` 하나다(`getElementsByName('q').length` 1).
- **원인**: daum 검색창 스크립트(amado `main.js`)가 제출 처리기에서 칸마다 `formEl[이름]` 으로 찾아 값을 넣고, **없으면** 숨은 `<input name=이름>` 을 `fieldset` 에 덧붙인다. 우리 폼에 이름 접근(`form.q`)이 없어 `q` 를 못 찾고 하나를 더 넣었다 → 제출 목록에 `q` 둘. (빈 숨은 칸은 그 처리기가 지워서 `sug`·`sugo`·`sq`·`o` 는 주소에 안 나온다 — Chrome 과 같음.)
- **고침**: `<form>` 래퍼를 Proxy 로 감싸 없는 이름을 `elements`(id·name, 그다음 번호)로 넘긴다(`dom_bootstrap.js` 의 래퍼 훅 + `dom_api_boot.js`). Chrome 의 `[LegacyOverrideBuiltIns]` 와 달리 **칸이 멤버·expando 를 가리지 않는다** — `<input name=submit>` 이 있어도 `form.submit` 은 함수(엔진 코드도 이 래퍼로 폼을 읽기 때문). `form.elements.q` 처럼 이름이 겹치면 첫 것(RadioNodeList 없음).
- **뒤**: 같은 재현이 `…&t__nil_searchbox=btn&q=abc` — `q` 하나. 합성 테스트는 daum 모양(제출 처리기가 `form[name]` 으로 찾고 없으면 숨은 칸 추가)을 그대로 쓴다(`forms.rs`).

### 3. 작은 JS API

- **`Element.outerHTML`**: getter 는 `innerHTML` 과 같은 직렬화기(`__mb_elem_outer_html`). setter 는 부모 문맥으로 파싱해 그 자리에 넣고 자신을 뺀다(`insertAdjacentHTML('beforebegin')` + `remove()`), 부모 없으면 아무 일 없음. 속성은 **이름순**으로 나온다(`innerHTML` 과 같은 기존 직렬화기 — Chrome 은 원래 순서).
- **`HTMLMediaElement`** — `<audio>`·`<video>` 가 같이 받는다(전에는 `<audio>` 만 `play` 등이 있었고 `<video>` 는 아무것도 없었다). 데이터를 받지 못한 미디어로 보인다: `paused` 참, `ended`·`seeking` 거짓, `readyState`·`networkState` 0, `duration` NaN, `buffered`·`played`·`seekable` 빈 TimeRanges, `error` null, `currentSrc` `''`, `canPlayType` `''`, `load`·`pause`·`fastSeek` 아무 일 없음, 이벤트 없음. `currentTime` 은 넣은 값을 돌려준다(데이터 전 "기본 재생 시작 위치" — Chrome 과 같음), `muted`(처음 값 = `muted` 속성)·`volume`(0–1 밖은 `IndexSizeError`)·`playbackRate` 는 요소마다 상태. 반영 속성 `autoplay`·`loop`·`controls`·`defaultMuted`·`preload`·`crossOrigin`(없으면 null), `<video>` 의 `poster`·`playsInline`·`videoWidth/Height` 0. 상수 `NETWORK_*`·`HAVE_*`.
  - **`play()` 는 거절된 약속**(`NotAllowedError`) — `<audio>` 가 5차부터 하던 그대로. 고른 까닭: 이것이 Chrome 의 자동 재생 차단 답이라 페이지가 이미 다루는 길이다(`play().catch(…)` → 포스터·재생 단추). 풀린 약속이면 페이지는 재생 중이라 믿고 오지 않을 프레임·`timeupdate` 를 기다린다(로딩 표시가 남는 등).
- **`navigator.javaEnabled()`** → `false`(현재 Chrome 과 같음).
- **반영 속성**: `<link>` `hreflang`·`integrity`·`referrerPolicy`·`charset`·`rev`·`imageSrcset`·`imageSizes`·`crossOrigin`(없으면 null), `<a>` `hreflang`·`type`·`download`·`ping`·`referrerPolicy`(`<area>` 는 `download`·`ping`·`referrerPolicy`). 모든 요소가 아니라 그 인터페이스에만.

**오프라인 확인**(코퍼스 apple 콘솔):

| 전 (`r7-s4h2`) | 뒤 (`r7-s4h3`) |
|---|---|
| `Uncaught in timer callback: TypeError: not a function (near "navigator.javaEnabled")`(ac-analytics) | 없음 |
| `Uncaught in script: cannot read property 'split' of undefined (near "n.hreflang.split")`(localeswitcher) | 없음 |

apple 콘솔 에러 2 → **0**, 클래식 스크립트 8/9 → **9/9**.

### 4. enwiki `mouseout` 의 `cloneNode` — 진단만, 오프라인 재현 안 됨

- 콘솔 이름 "mouseout listener" 는 jQuery 의 `mouseleave` 흉내(jQuery 는 `mouseleave` 를 `mouseout` 으로 붙임)이거나 `mouseout` 을 직접 받는 처리기다. 캐시에서 `en.wikipedia.org` `load.php` 중 `mouseout`/`mouseleave` 를 붙이는 것은 jQuery 묶음과 ReferenceTooltips 가젯(`ext.gadget.ReferenceTooltips`) 둘뿐이다. 가젯의 `mouseleave` 처리기(`hideRef`·툴팁 `hide`)에는 `clone` 이 없다 — `.clone(true)`(jQuery → `cloneNode`)는 툴팁을 만드는 `reallyShow`(타이머) 안에만 있다.
- 남은 후보 Page Previews/참조 미리보기(`ext.popups`)는 캐시에 **모듈 본문이 없다**(startup 목록에 이름만) — 오프라인에서 돌지 않으니 확인 불가. 받지 않았다.
- 덤으로 본 것: `undefined.cloneNode` 가 우리 쪽에서 날 만한 곳 — `<template>.content`(만든 것·파싱한 것·`innerHTML` 로 넣은 것 셋 다 객체)·`childNodes` 의 빈 자리(우리 `makeNode` 는 `undefined` 가 아니라 `null` 을 냄) — 둘 다 아님.
- **4단계 탓인가**: 4a 의 hover 변경은 휠 뒤 hover 다시 계산을 **언제** 하느냐(프레임 끝 기준 100ms 붙잡기)만 바꿨다 — 새 종류의 이벤트나 순서를 만들지 않는다. 4c(비동기 `fetch`/XHR)는 Popups 의 요약 요청 응답이 `mouseout` 뒤에 올 수 있게 바꿨다(Chrome 과 같은 순서) — 그 경쟁을 페이지가 다루지 못하는 것이라면 4c 가 드러낸 것일 수는 있다. **미확인** — 고치지 않았다. 다음에 라이브 콘솔에 스택(파일·열)이 나오면 바로 짚을 수 있다.

### 테스트 (+9)

- 4h-1 `mb-page` `tests/js_api.rs` 4: `a_constructed_style_sheet_takes_rules_and_applies_nowhere`(github 검사 모양 포함)·`document_domain_is_the_host_name`·`ranges_select_compare_and_stringify`·`range_rects_come_from_the_layout`. 기존 `tests/script_loading.rs` `css_style_sheet_is_a_global_without_constructable_parts` 기대 한 칸 바꿈.
- 4h-2 `main_tests/forms.rs` 2: `a_submit_handler_reaches_controls_by_name_on_the_form`(daum 모양)·`form_named_and_indexed_access`.
- 4h-3 `tests/js_api.rs` 3: `outer_html_reads_and_replaces_the_element`·`media_elements_are_paused_stubs`·`navigator_java_is_off_and_link_attributes_reflect`.

### 측정

- **verify**(부분마다 앞 라벨 대비, 마지막은 4단계 대비): `r7-s4h1`(대 `r7-s4`) 1790 · `r7-s4h2`(대 `r7-s4h1`) 1792 · `r7-s4h3`(대 `r7-s4h2`) 1795 · `r7-s4h`(대 `r7-s4`) 1795 — 모두 기준 이름 다 있음 + 새 이름, clippy·fmt 깨끗, 추적된 `compat-cache` 0. 코퍼스 차이가 있어 4 단계는 0 이 아닌 코드로 끝남(이전 단계와 같음).
- **코퍼스 차이**:
  - `r7-s4h1`·`r7-s4h2`: 차이 3 — bbc Optimizely 시각·mdn Glean 핑 id(잡음, `r7-s4` 때와 같은 셋). 열은 한 글자도 같다. github 은 그래프가 오프라인에서 안 돌아 4h-1 이 코퍼스에 안 보이고, daum 코퍼스는 검색을 제출하지 않아 4h-2 가 안 보인다.
  - `r7-s4h3`(= `r7-s4h` 대 `r7-s4` 의 53 전부): **apple** 14 — 위 콘솔 두 줄이 사라진 몫(`console_errors`·`script_errors`·`uncaught_dedup` 2 → 0, `js_classic`·`js_scripts` 8/9 → 9/9, `js_first_*` 없음, `dom_nodes6` +1). **daum** 34 — `<video>` 11 개를 쓰는 카카오 KAMP 플레이어 SDK(`kamp.min.js`)가 이제 미디어 멤버를 만나 끝까지 돈다: **스포츠 카드**가 "다시시도" 링크 하나 대신 실제 내용(당구 생중계·경기 결과·스포츠 기사 등 15)으로, **"오늘의 루프"**(짧은 영상 띠, 14)가 새로 그려진다 → 요소 242 → 271, `texts7` 315 → 339, 글·클립·조각 열이 그만큼. KAMP 가 시간 서버(`live-orisa-edge.play.kakao.com/time`)를 11 번 물어 `offline_miss` 3 → 14(라이브에서는 받는 요청), `non_get_refused` 18 → 16, Swiper 경고 한 줄. 닿지 못함 `obs_unreachable_ours` 42 → 55 · `obs_u_clipped` 31 → 44 는 모두 **클립 밖** — 새로 그린 캐러셀 항목이 캐러셀 `overflow` 밖에 있는 것(3h apple 갤러리와 같은 갈래, 넘김 단추로 봄). `iacvt`·`decl_drop` +1 은 새 내용의 선언 하나. **yna** 2 — `dom_nodes6` +1(요소 id 가 하나씩 밀림 — 광고 링크 번호). bbc·mdn 은 잡음.
- **①–⑥ 대 `r6-final`**: ① `controls_missing` 모든 사이트 그대로. ②′ hidden 0 · offscreen_x 5 · `intercepted6` 합 47 그대로(`r6-final` 99). 닿지 못함 합 `obs_unreachable_ours` 199 → 212 는 daum 의 클립 밖 13(새 내용) — `r6-final` 243 보다 아래. ③ 클래식 apple +1, 모듈·동적 그대로. ④ missing-api 0 그대로. ⑥ `shadow7` 그대로(mdn 은 콘솔 잡음만). **회귀 없음.**
- **⑦**(같은 세션 교대 — `r7-s4` 코드(`1afc4a8`) probe 를 임시 worktree 에서 따로 `CARGO_TARGET_DIR` 로 빌드, A=`r7-s4` · B=`r7-s4h`, A×5 B×5 A×5 B×5, 다른 빌드 없을 때, 10회 최소, `style_layout_ms`):

| 사이트 | `r7-s4` | `r7-s4h` | 비 | 상한 | 요소 |
|---|---:|---:|---:|---:|---|
| enwiki | 193.0 | 194.6 | 1.008 | 1.05 | 1024 그대로 |
| github | 155.1 | 153.5 | 0.990 | 1.10 | 133 그대로 |
| yna | 188.1 | 190.8 | 1.014 | 1.10 | 391 그대로 |
| apple | 76.0 | 73.2 | 0.963 | 1.10 | 158 그대로 |

  - 넷 다 상한 안. 4h 는 JS 표면만 더했고 스타일·레이아웃 경로는 그대로라 늘 자리가 없다. 교대 시작 때 시스템 부하가 높았다(빌드 직후 load average 약 10) — 교대라 두 쪽이 같은 부하를 받는다, 비만 본다.

### 남은 것 (4h 범위 밖)

- **github 커밋 칸이 채워지는지** — 오프라인에서 볼 수 없음(위 1). 라이브 스모크 몫. 채워지지 않으면 다음 원인 후보: github 코드 보기의 Taillight 는 `adoptedStyleSheets` 가 없으면 "constructed and adopted stylesheets" 에러를 던진다(4h 전후 같음 — `adoptedStyleSheets` 는 Lit 길 때문에 일부러 안 넣음).
- **`CSSStyleSheet` `replace`·`replaceSync`·`adoptedStyleSheets`** — 적용하려면 캐스케이드에 채택 시트 줄을 더해야 함(Lit·github 모두 그 뒤 길로 감). 따로 결정할 것.
- `Range` 는 트리 변경을 따라가지 않음(읽을 때 오프셋만 잘라 맞춤), `cloneContents`·`extractContents`·`deleteContents`·`insertNode`·`surroundContents` 없음, 글자 단위 기하 없음.
- 폼 이름 접근은 멤버·expando 를 가리지 않음(Chrome 과 다름 — 일부러), 이름이 겹치면 첫 것(RadioNodeList 없음). `form.action` 이 절대 주소로 풀리지 않음(daum `//search.daum.net/search` 그대로 — 제출은 맞게 감).
- `innerHTML`/`outerHTML` 속성 순서가 이름순(Chrome 은 원래 순서). `outerHTML` setter 는 문맥이 부모 요소가 아니라 `insertAdjacentHTML` 의 문맥(같은 것), 부모가 문서면 Chrome 은 던지나 우리는 아무 일 없음(루트의 부모를 JS 로 안 보임).
- 미디어는 이벤트를 쏘지 않음(`loadstart`·`emptied` 등) — 기다리는 페이지는 계속 기다림.
- enwiki `mouseout` 의 `cloneNode` — 위 4, 미확인.
- 그대로 남은 것(이번 범위 밖, 배정 안 됨): apple 히어로·타일 absolute `IMG` 폭 · apple 고정 내비 위로 본문이 그려짐 · daum 좁은 창 검색창 넘침 · kakaocorp 내비 · github 좁은 창 흰 띠 · daum 검색 결과 영화 칸 겹침 · `document.elementFromPoint` · 페이지 요청 정책 P1–P6 · 5단계.

### 4h-4 — 라이브 스모크의 github 커밋 칸 (2026-12-11)

4h 끝 스모크를 창 없이 라이브로 돌렸다(`compat_probe` 를 빈 `MB_NET_CACHE` 로 — 받으며 기록, daum 검색은 `mb-mcp` 를 stdio 로 몰아 `type submit`). A 만 실패해서 원인을 셋 차례로 찾았다 — 하나를 고칠 때마다 다음 벽이 드러났다.

1. **`Intl is not defined`**(`code-view-*.js:2:243599`): 코드 보기 모듈 최상위의 `new Intl.DateTimeFormat("en-US", {dateStyle: "long", timeZone: "UTC"})`. QuickJS 에는 `Intl` 이 없어 모듈 평가가 통째로 죽었다(4h 의 콘솔 셋을 없애자 드러난 것). → **`boot/intl_boot.js`**: en-US 하나만 말하는 `Intl` — `DateTimeFormat`(스타일·구성 요소, `format`·`formatToParts`·`formatRange`·`resolvedOptions`)·`RelativeTimeFormat`·`NumberFormat`(소수·퍼센트·통화·단위·compact·유효 숫자·부호)·`PluralRules`·`ListFormat`·`Locale`·`Collator`·`getCanonicalLocales`. 시간대는 `UTC`·고정 오프셋만 정확, 생략은 `Date` 의 지역 시간과 같게, 그 밖의 IANA 이름은 UTC 로 계산(근사 — [gotchas/js.md](gotchas/js.md#작은-js-표면-호환성-5차-2단계)). 없음: `Segmenter`·`DisplayNames`·`DurationFormat`.
2. **`Request is not defined`**(콘솔에 안 나옴 — 비동기 로더 안이라 거절이 삼켜짐): React Router 가 라우트 로더마다 `new Request(url, {signal})` 을 만든다. 없으면 로더가 던지고 커밋 질의(`latest-commit`·`tree-commit-info`)가 아예 나가지 않는다. → **`Request`·`Response` 생성자**(`fetch_boot.js`): `fetch` 응답이 `Response` 의 인스턴스, `fetch(request, init)`, `clone`, `Response.json`·`error`·`redirect`. 본문은 글(근사 — 위 함정 문서).
3. **`<relative-time>` 이 `not a function`**: 시각 칸 요소가 shadow root 에 `firstElementChild` 를 읽고 `replaceChildren` 을 부른다 — 둘 다 없어 칸이 서버가 넣은 날짜(`12/11/2026`)로 남았다. → **`firstElementChild`·`lastElementChild`·`childElementCount`·`replaceChildren`** 을 요소·조각·shadow root 에(`dom_api_boot.js`; `replaceChildren` 은 커스텀 요소 반응·스크립트 삽입 감싸기 목록에도). 문서에는 아직 없음.
4. 코퍼스에서 나온 회귀 하나를 같이 고침: `firstElementChild` 가 생기자 daum 고정 머리글 코드가 `el.firstElementChild.style = "top:…"` 까지 가서 `TypeError: no setter for property`. → **`el.style = 문자열`** 이 `cssText` 에 씀(CSSOM PutForwards).

**라이브 확인**(새 빌드, `ClockMode::System`): github 커밋 질의 4개가 200, 커밋 링크 0 → 110, 시각 칸 27개가 `28 minutes ago`·`3 weeks ago`·`last year`·`7 years ago` 꼴(Chrome 과 같은 relative-time 꼴). 콘솔 에러 0(경고는 React `HydrateFallback` 한 줄과 Primer `Heading component should be an instanceof of h1-h6` — 우리 `<h1>`–`<h6>` 래퍼가 `HTMLHeadingElement` 가 아님, 보이는 영향 없음). probe 기본 가상 시계에서는 엔진 시계가 실제 날짜와 달라 시각 칸이 날짜 꼴로 나온다(정상).

**C 를 처음 실패로 본 것은 내 잘못**: 첫 `mb-mcp` 실행이 12-06 에 만든 낡은 바이너리였다(`cargo build -p mb-agent --example compat_probe -p mb-mcp` 은 `--example` 이 고른 꾸러미 모두에 걸려 `mb-mcp` 본체를 다시 만들지 않음). HEAD 로 다시 만들어 8번 모두 `q=` 하나.

**테스트 (+5, 1795 → 1800)**: `mb-page` `tests/js_api.rs` — `intl_date_time_format_speaks_en_us`·`intl_numbers_lists_plurals_and_relative_time_speak_en_us`·`request_and_response_construct_like_fetch`·`parent_node_element_children_and_replace_children`·`assigning_style_writes_css_text`. 기대 문자열은 Chrome en-US 출력.

**verify `r7-s4h4`(대 `r7-s4h`)**: 기준 이름 다 있음 + 새 5, clippy·fmt 깨끗, 추적된 `compat-cache` 0. 코퍼스 차이 35:
- **docsrs** — `menu.js` 에러(`cannot read property 'setAttribute' of undefined`)가 없어짐: 클래식 6/7 → 7/7, `script_errors` 1 → 0. 그 스크립트가 이제 부분 페이지 셋(`/-/partial/…`)을 받으러 가서 `offline_miss` 0 → 3·`console_errors` 1 → 3(셋 다 "not in MB_NET_CACHE" — 라이브에서는 받음).
- **google** — "음성 검색" 단추가 사라짐(요소 21 → 20). 회귀 아님으로 판단: 이제 스크립트가 더 멀리 돌아(지연 청크 하나 더 요청 — 오프라인 미스 +1) `window.webkitSpeechRecognition` 이 없음을 보고 단추를 `display:none` 으로 숨긴다(라이브도 같음). 눌러도 안 되는 단추가 없어진 것 — 엔진 능력과 맞음.
- **daum** — `dom_nodes6` +2(요소 id 가 밀림), `non_get_refused` 16 → 14. 4 의 에러는 고친 뒤 없음.
- **korea-kr** — `adsbygoogle.js` 를 `fetch` 로 받으려 함(오프라인 미스 +1). **velog** — `dom_nodes6` +2(id 밀림). bbc·mdn 은 잡음.
- ①–⑥: ① `controls_missing` 그대로, ③ docsrs 클래식 +1, ④ missing-api 0 그대로. 회귀 없음. ⑦ 은 재지 않음(스타일·레이아웃 경로를 안 바꿈 — JS 표면만).

### 4h단계 끝 스모크 (사용자 — 라이브)

스크린샷은 실사이트 화면이라 저장소에 넣지 않는다.

| # | 확인 | 결과 | 메모 |
|---|---|---|---|
| A | github `tokio-rs/tokio` 최근 커밋 줄과 파일마다 커밋 메시지·시각 칸이 채워짐(오프라인에서는 확인 못 함 — 모듈 그래프·데이터 응답이 캐시에 없음) | 4h 실패 → 4h-4 통과 | 2026-12-11 창 없이 라이브(probe). 4h 빌드: `Intl is not defined` 로 코드 보기 모듈이 죽음. 4h-4 빌드: 커밋 링크 110, 시각 칸 `… ago` — 위 4h-4. 눈으로 보는 확인은 아직 |
| B | github 콘솔에 `Illegal constructor`·`Unable to get document domain`·`createRange` 에러가 없음 | 통과 | 셋 다 없음(대신 `Intl` 한 줄 — A) |
| C | daum 검색창에서 검색 Enter → `search.daum.net` 주소에 `q=` 가 한 번 | 통과 | `mb-mcp` `type submit` 8번 모두 `q=` 하나(처음 실패는 낡은 바이너리 — 위) |
| D | apple 콘솔에 `javaEnabled`·`hreflang` 에러가 없음 | 통과 | 콘솔 0 줄 |
| E | enwiki 콘솔의 `mouseout` `cloneNode` 에러 — 고치지 않음(진단만). 다시 나오면 스택(파일·열)을 적어 주면 다음에 짚음 | 재현 안 됨 | 대문을 연 직후 콘솔 0 줄 — 마우스를 움직여야 나는 것이면 창 없이는 못 봄 |

## 결과 — 5단계 (2026-12-11)

작업 세션 하나(4h-4 를 한 세션에서 이어서 — 사용자가 다른 세션을 거쳐 "5단계 시작" 을 보냄). 시안 보드 "11 · Start page"(`Start.dc.html`)대로.

### 무엇을 넣었나

- **시작 화면**(`state/boot.rs` `start_page` — 옛 "Chrome 새 탭 흉내" `sample_html`/`sample_css` 를 갈음): 연한 회색 바탕(#F4F5F7), 왼쪽에 마크(인라인 SVG — 3e) + "Agent Browser" + 한 줄 안내 + "Recent" 목록(흰 카드, 줄마다 제목 + 고정폭 주소, 최대 5줄), 오른쪽 "Let an agent drive" 카드. 첫 실행(기록 없음)엔 목록 칸 자체가 없다(시안 문구 "First run: no list"). 좁은 창(800px)에서는 카드가 목록 아래로 내려간다(`flex-wrap`). 시안 원칙대로 사각형·둥근 모서리·1px 선·글자만.
  - 주소 표시: 스킴을 빼고, 경로가 `/` 뿐이면 그것도 뺌(`https://example.com/` → `example.com`), `%XX` 는 UTF-8 글이면 풀어 보여 줌(`…/wiki/위키`, 제어 문자가 나오면 원문). 제목 없으면 호스트. 엔진에 `text-overflow` 가 없어 제목 28자·주소 56자에서 Rust 가 `…` 로 자른다.
- **최근 방문 기록**(새 모듈 `mb-page` `recent`): 사용자 데이터 폴더의 `recent.tsv`(macOS `~/Library/Application Support/mini-browser/`, 그 밖의 Unix `$XDG_DATA_HOME` 또는 `~/.local/share/mini-browser/`, Windows `%APPDATA%\mini-browser\`, `MB_DATA_DIR` 이 있으면 그곳). 한 줄에 `URL<TAB>제목`, 최신이 위, URL 마다 한 줄, 20개까지. `http(s)` 만, URL 2KiB 이하. 제목은 한 줄로 접고 120자. 쓰기는 옆 파일에 쓰고 이름 바꾸기. 읽기·쓰기 실패나 256KiB 넘는 파일은 "기록 없음"(stderr 한 줄).
  - 언제 남나: `BrowserState::land_load` 가 **성공한** 문서 착지마다(시작 URL·주소창·링크·폼 이동·새로고침 — 뒤로/앞으로와 실패 페이지는 아님). 제목은 착지 때의 `<head>` 첫 `<title>`(스크립트가 나중에 바꾼 제목은 못 봄).
  - **누가 남기나**: `BrowserState::set_recent_store` 를 부른 쪽만. `mb-shell` 의 `load_initial_state` 만 켠다(`state::start_state`). `mb-mcp`(에이전트 브라우저)·테스트·예제는 켜지 않는다 — 에이전트 실행은 기록을 남기지 않고, 관찰이 디스크 파일에 따라 달라지지 않는다(결정성 규칙).
- **크롬 문구**: 탭 이름 "New Tab" → "New tab", 빈 주소창 안내 "http://example.com" → "Type an address"(시안 보드 11). 시안의 파란 2px 포커스 테두리는 넣지 않았다 — 크롬 코드의 보드 2 규칙("파랑은 에이전트 색, 포커스 색이 아님")과 어긋나서, 기존 포커스 모양(진한 회색 테두리·흰 칸)을 그대로 씀.

### 결정에서 바꾼 것 — 사용자 확인함 (2026-12-11, "복사 단추 빼는 걸로 가")

5단계 결정(2026-12-06)은 "`mb-mcp --window --http` 창의 시작 화면은 진짜 엔드포인트 + 설정 명령 복사" 였다. 넣지 않았다:

- `mb-mcp --window --http` 창은 이미 **오른쪽 패널**에 같은 카드("Let an agent drive this window" — 엔드포인트·가린 토큰·"Copy setup command")를 그린다(에이전트가 붙기 전). 시작 화면에 또 두면 같은 카드가 둘이다.
- 더 큰 까닭: 시작 화면은 **페이지**라 에이전트도 보고 누를 수 있다. 페이지 안의 "Copy setup command" 단추를 창 동작(토큰을 클립보드로)에 이으면 에이전트가 사람의 조종 동작을 부를 길이 생긴다 — 규칙 "사람의 조종은 MCP 로 열지 않는다"에 걸린다. 패널은 창 입력 전용이라 그 문제가 없다.
- 같은 까닭으로 `mb-mcp` 창의 첫 페이지는 지금처럼 `about:blank`(시작 화면을 쓰면 최근 방문 목록이 에이전트 관찰에 새어 나감).
- 그래서 시작 화면 카드는 `mb-shell` 판 하나: "이 창엔 에이전트 연결이 없음 — MCP 서버로 띄우면 붙일 수 있음" + 실행 명령 `mb-mcp --window --http` + 엔드포인트 `127.0.0.1:7333/mcp`(그렇게 띄웠을 때) + "그렇게 띄우면 브라우저의 패널이 설정 명령을 복사 — 토큰은 클립보드로만"(처음엔 "Its window copies…" 였으나 이 창으로 읽혀 바꿈 — 사용자 창 확인 2026-12-11). `mb-shell` 에 클립보드가 없어(5단계 시작 때 확인 — `arboard` 는 `mb-mcp` 에만) 결정의 "없으면" 길대로 명령을 고정폭 글로만 보인다(복사 단추 없음 — 우리 엔진은 글 선택도 없다).
- 파란 점(에이전트가 연 페이지): `mb-mcp` 가 기록을 남기지 않으므로 쓸 일이 없어 넣지 않았다.

### 테스트 (+9, 1800 → 1809)

- `mb-page` `recent` 단위 4: `a_visit_goes_first_once_and_the_list_is_capped`·`only_web_urls_and_clean_one_line_titles_are_kept`·`the_file_round_trips_and_skips_bad_lines`·`the_store_writes_and_reads_its_file`(임시 폴더).
- `state/boot.rs` 단위 3: `a_first_run_has_no_recent_list`·`recent_rows_are_escaped_cut_and_capped`·`display_urls_keep_escapes_that_are_not_text`.
- `tests/script_loading.rs` 2: `a_window_records_visits_for_its_start_page`(로컬 서버 — 성공 착지는 남고 실패는 안 남음, 다음 시작 화면에 그 줄) · `the_start_page_opens_a_recent_visit_and_wraps_when_narrow`(끝 스모크 B–D 를 헤드리스로 — 사용자 "테스트시킬순 없나").

### 확인

- verify `r7-s5`(대 `r7-s4h4`): 기준 이름 다 있음 + 새 8, clippy·fmt 깨끗, 추적된 `compat-cache` 0. **코퍼스는 돌리지 않았다** — `compat_probe` 는 시작 화면을 열지 않고 기록 저장소도 켜지 않는다(바뀐 것은 시작 화면·크롬 안내 문구·`land_load` 의 기록 호출뿐, 저장소가 없으면 아무 일 없음).
- 그림 확인(임시 예제로 PNG — 커밋 안 함): 1280 폭 첫 실행·기록 5줄, 800 폭 기록 5줄. 시안과 같은 자리·색. 시안과 다른 점: 글꼴이 Inter 가 아니라 시스템 글꼴, 제목 칸 폭 200px(시안 160 — 긴 제목 때문에).

### 5단계 끝 스모크 (사용자 — 창)

| # | 확인 | 결과 | 메모 |
|---|---|---|---|
| A | `cargo run --release --bin mb-shell` (URL 없이) — 시작 화면이 시안 보드 11 모양, 첫 실행이면 Recent 없음 | 통과(사용자 창) | 2026-12-11. 카드 마지막 문장은 이 창으로 읽혀 바꿈(`9340a5c`) |
| B | 주소창에 `example.com` → 다시 URL 없이 띄우면 Recent 에 "Example Domain · example.com" | 통과(헤드리스) | 테스트 `the_start_page_opens_a_recent_visit_and_wraps_when_narrow` — 로컬 서버 페이지에 간 뒤 다음 시작 화면에 그 줄 |
| C | Recent 줄을 누르면 그 페이지로 감 | 통과(헤드리스) | 같은 테스트 — 줄 한가운데 합성 클릭(사람 입력) → 주소·문서가 그 페이지 |
| D | 창 폭을 좁히면 카드가 아래로 내려가고 겹치지 않음 | 통과(헤드리스) | 같은 테스트 — 1280 은 카드가 목록 오른쪽, 800 은 목록 아래·둘 다 창 폭 안. PNG(800×1000)로도 봄 |

## 판정 — `r7-final` (2026-12-11 — 7차 완료, 사용자 확인 "이대로 닫기")

*측정·기록은 작업 세션(사용자 "판정 돌려야지" — 다른 세션을 거쳐 옴). **7차 완료 — 사용자 확인(2026-12-11, 권고대로 "ㅇㅋ ㄱㄱ"), 판정 값 그대로.** 아래 "못 맞춤·경계" 셋은 [판정 때의 사용자 결정](#판정-때의-사용자-결정-2026-12-11--권고대로)대로 기록한다.*

**측정**: `HEAD` `aafd7f5`(5단계 끝 + 끝 스모크 테스트), 테스트 1809, release, 오프라인(실사이트 방문 0). `scripts/verify.sh r7-final --base r7-s5 --corpus-base r7-s4h4 --corpus --added-tests` — 1809(앞 이름 모두 + 새 1)·clippy·fmt·추적 캐시 0 통과, 코퍼스 차이 3(bbc·mdn 잡음 — 5단계는 코퍼스에 안 보임). 기준은 D2 결정 그대로: **코퍼스 ①–⑦ 은 `r6-final` 회귀 금지, 숫자 목표 표는 0단계에서 정한 값**. 목표·정의를 판정 때 바꾸지 않는다(6차와 같은 원칙). 합계에서 crates.io 뺌(분모 20).

### 코퍼스 ①–⑦ 대 `r6-final` (회귀 금지)

| 지표 | `r6-final` | `r7-final` | 판정 |
|---|---|---|---|
| 견고성 | panic/timeout/nav-fail 0/0/0 · `[mb-budget]` 0 · 퍼저 3만 0 | **0/0/0**(ok* 17 · ok 4 · blocked 2 · skipped 2) · **0** · 퍼저 3만(`aafd7f5`) 레이아웃 30000(최대 트리 769, 가장 느림 327 ms)·CSS 30000·이미지 30000 **실패 0** | ✅ |
| ① 기대 컨트롤 누락 | 4/20(옛 목록) · **3/20**(7차 D6 목록으로 다시 판정 — 0f) | **3/20**(naver·hani·velog) | ✅ 그대로 |
| ②′ hidden(ours) | 0 | 0 | ✅ |
| ②′ offscreen_x(ours) | 5 | 5 | ✅ 그대로 |
| ②′ `intercepted6` | 99 | **47** | ✅ 줄어듦 |
| (참고) 닿지 못함 ours | 243 | 212 | 줄어듦 |
| ②s 스크롤 도달 | 5/9 | **8/8** — daum 6/6 · github 2/2. d2 의 하나("다음" 링크, `clipped:scrollable`)는 3c 뒤 스크롤 없이 바로 닿아 분모에서 빠짐(닿지 못함 5 → 4) | ✅ |
| ③ 클래식(`nomodule` 뺌) | 258/268 | **261/268** | ✅ |
| ③ 모듈 완주 | 8/19 | **9/19**(apple 1 → 2) | ✅ |
| ③ 동적 완주 | 73/95 | **72/102** | ❌ **못 맞춤**(사용자 결정 — 수가 하나 줆) — bbc 5/5 → 2/12 몫. 2f(`document.styleSheets`)로 bbc 가 하이드레이션까지 가자 클라이언트 렌더가 **녹화에 없는** Next.js 청크 7·분석 스크립트 3 을 부른다(오프라인 미스 — [2f](#2f-documentstylesheets)에 기록). bbc 를 빼면 68/90 → 70/90(google 0/3 → 2/3). 라이브에서는 받는 요청이라 엔진 회귀로 보지 않지만, 정의대로 읽으면 73 → 72 |
| ④ 6차 목록 첫 · 어느 줄 | 0 · 0 | 0 · 0 | ✅ |
| ⑤ 행동 시험 `compat6` | 12/12 | 12/12(테스트 합계에 있음) | ✅ |
| ⑥ mdn shadow(6차 목록) 반응 | 5/9 | 5/9 | ✅ 그대로 |
| ⑥ 7차 목록(`shadow7`) 관찰·닿음·반응 | — | 6/6 · 6/6 · 6/6 | (7차 기준 그대로) |
| ⑦ enwiki | — | A 223.7 → B 196.6 = **×0.879**(상한 ×1.05) | ✅ |
| ⑦ 그 밖(DOM 이 같은 16곳) | — | 모두 ≤ ×1.018(가장 큰 비 kakaocorp ×1.018 · yna ×1.013 · apple ×1.006), 합 768.1 → 741.8 = **×0.966**(상한 ×1.10) | ✅ |

**⑦ 방법**: A = `r6-final` 엔진(`751e4b0`, 임시 작업 트리에서 따로 빌드), B = `aafd7f5` probe 를 복사해 고정. 사이트마다 A×5 → B×5 → A×5 → B×5, 값은 probe 의 `style_layout_ms`(5회 최소), 엔진별 10회 최소(ms). 같은 캐시·오프라인, 다른 빌드·퍼저 없을 때.

| 사이트 | A `r6-final` | B `r7-final` | B/A | 요소 A·B |
|---|---:|---:|---:|---|
| github | 157.0 | 156.3 | 0.996 | 133 · 133 |
| yna | 188.2 | 190.6 | 1.013 | 391 · 391 |
| kowiki | 89.4 | 72.7 | 0.813 | 957 · 957 |
| apple | 70.5 | 70.9 | 1.006 | 158 · 158 |
| korea-kr | 46.2 | 44.4 | 0.961 | 132 · 132 |
| docsrs | 28.7 | 27.2 | 0.948 | 125 · 125 |
| hn | 13.8 | 10.3 | 0.746 | 225 · 225 |
| microsoft | 11.4 | 10.8 | 0.947 | 73 · 73 |
| rustlang | 9.4 | 8.6 | 0.915 | 37 · 37 |
| naver | 3.0 | 3.0 | 1.000 | 9 · 9 |
| example | 0.1 | 0.1 | 1.000 | 1 · 1 |
| mdn | 25.2 | 24.8 | 0.984 | 162 · 162 |
| hani | 58.2 | 56.8 | 0.976 | 278 · 278 |
| d2 | 14.0 | 13.1 | 0.936 | 90 · 90 |
| kakaocorp | 22.4 | 22.8 | 1.018 | 100 · 100 |
| velog | 30.6 | 29.4 | 0.961 | 15 · 15 |
| **합(16곳)** | **768.1** | **741.8** | **0.966** | |

"DOM 이 같다" = `r6-final` 과 `r7-final` 의 `dom_nodes6` 가 같거나 ±2 안(apple·kakaocorp·velog — 요소 id 밀림 정도). 6차 때 DOM 이 바뀌어 뺐던 mdn·hani·d2·kakaocorp·velog 는 이번엔 6차 끝과 같은 DOM 이라 넣었다. enwiki 는 상한이 따로(×1.05)라 위 행.

**판정에서 뺀 곳 — DOM 이 바뀜(6차와 같은 규칙, 따로 적음)**:

| 사이트 | A | B | B/A | 무엇이 바뀜 |
|---|---:|---:|---:|---|
| google | 6.7 | 7.8 | **1.164** | DOM 노드 536 → 626 — 3h 에서 og 바 스크립트가 끝까지 돌고 `_F_installCss` 의 늦은 CSS 가 들어옴(2f). 1.1 ms 차이. 정의를 엄격히 읽어 넣으면 **상한 ×1.10 넘음** |
| daum | 84.4 | 97.5 | 1.155 | 요소 244 → 271 — 4h-3 미디어 스텁으로 KAMP 가 돌아 스포츠 카드·"오늘의 루프"가 새로 그려짐 |
| bbc | 40.5 | 24.7 | 0.610 | DOM 노드 1666 → 2608, 요소 116 → 95 — 2f 하이드레이션(위 ③) |

### 숫자 목표 표 (D2 — 0단계에서 정함)

`frame_replay`(800×600@2x, 오프라인, 다른 빌드 없을 때) — 스크롤·첫 그림·타이핑은 3회 가운데 값(ms).

| 지표 | 0단계 기준 | `r7-s4` | `r7-final` | 목표 | 판정 |
|---|---:|---:|---:|---|---|
| 겹친 글 쌍 enwiki | 45 | 0 | **0** | 0 | ✅ |
| 〃 daum(화면 안) | 102 (88) | 59 (4) | **59 (4)** | 화면 안 ≤44 | ✅ |
| 〃 apple | 169 | 6 | **6** | ≤84 | ✅ |
| enwiki 스크롤 래스터 몫 | 40.6 | 3.1 | **3.2** | ≤16 | ✅ |
| enwiki 사이 프레임 p95 | 224.1 | 210.0 | **4.7**(3회 가운데 값) — 아래 | ≤16 | ❌ **못 맞춤**(사용자 결정 — 규칙 값은 맞으나 원인 그대로, 8차) |
| 첫 그림 지연 100 enwiki | 1835 | 565 | **578** | ≤918 | ✅ |
| 〃 daum | 2432 | 1083 | **1165** | ≤1216 | ✅(여유 51) |
| 〃 naver | 1843 | 852 | **869** | ≤920 | ✅ |
| 〃 github | 2112 | 1013 | **1019** | ≤1046 | ✅(여유 27) |
| daum 한 타 | 100.0 | 11.3 | **12.9** | ≤33 | ✅ |
| 라이브 스모크 | — | — | 단계마다 표(0e·1·2·3-1·3g·3-2·3h·4·4h·5) | 단계별 | 각 절 |

- **enwiki 사이 프레임 p95 는 숫자 규칙으로는 맞춤, 원인은 그대로**: 같은 세션에서 9 번 돌렸다 — 4.7 · 3.3 · 214.6 · 209.6 · 3.7 · 210.5 · 12.2 · 4.5(+ 첫 회 12.8). 매번 약 240 ms 짜리 스파이크가 5–9 개 있고(목차 스크립트의 `class` 토글 → 문서 전체 다시 스타일, 4단계 "못 맞춘 것"), 입력 없는 프레임이 약 150 개라 스파이크가 8 개 이상이면 p95 가 스파이크 값, 7 개 이하면 바닥 값이 된다. 4단계 판정의 210.0 도 같은 분포의 한 점이다. 정해 둔 규칙(3회 가운데 값)대로면 4.7 로 맞춤이지만 **고친 것이 없고 동전 던지기에 가깝다** — 권고: 4단계 판정(못 맞춤, 8차 부분 다시 스타일)을 유지한다.
- daum 첫 그림 1083 → 1165 · 한 타 11.3 → 12.9 는 4h 에서 스크립트가 더 많이 돌게 된 몫(KAMP 등 — 그만큼 그릴 것도 늘었다). 둘 다 목표 안.

### 못 맞춤·경계 — 판정 때 올린 것

1. **③ 동적 완주 73 → 72**(bbc 오프라인 녹화 공백). 엔진 회귀로 보지 않지만 정의대로면 하나 줆.
2. **⑦ google ×1.164**(DOM 이 바뀌어 6차 규칙대로 판정에서 뺐음 — 넣으면 상한 ×1.10 넘음, 차이 1.1 ms). daum ×1.155 도 같은 갈래(새 내용이 그려짐).
3. **enwiki 사이 프레임 p95** — 규칙으로는 맞춤(4.7), 실제로는 경계(9 회 중 3 회 ≈210). 권고는 못 맞춤 유지.
4. 그 밖: 4단계에서 이미 못 맞춤으로 적은 daum 타이핑의 페이지 몫(타마다 뒤따르는 ≈110 ms 프레임 — 이번에도 `type other` p95 108–122)은 D2 목표 밖(8차).

### 판정 때의 사용자 결정 (2026-12-11 — 권고대로)

1. **③ 동적 완주 73 → 72 — 못 맞춤으로 기록**(사유: bbc 오프라인 녹화 공백, 엔진 회귀 아님). 정의를 판정 때 바꾸지 않는다. bbc 청크 보충은 실사이트 재방문이라 7차 밖.
2. **⑦ google ×1.164 — 판정에서 뺀 채 기록**(6차 규칙 "DOM 이 바뀐 곳은 따로 적음" 그대로, 1.1 ms).
3. **enwiki 사이 프레임 p95 — 못 맞춤 유지**(3회 가운데 값 4.7 은 스파이크 수에 따른 우연 — 고친 것이 없음). 원인(목차 `class` 토글 → 전체 다시 스타일)은 8차 부분 다시 스타일·레이아웃.

**8차 후보로 넘김**: 위 셋 + 4단계 "못 맞춘 것"(daum 타이핑의 페이지 몫) + 범위 밖으로 적어 둔 것들(스크립트가 넣은 `<img>`·이미지 실제 크기, float 옆 BFC, `adoptedStyleSheets`, 페이지 요청 정책 D10 등 — 각 단계 "남은 것").

## 결정 (2026-12-06 확정)

### D1. 7차의 성격
| 선택지 | 내용 |
|---|---|
| **가 (권고)** | 체감 품질 차수 — 위 0–5단계. 코퍼스 지표는 회귀 금지 선(D2) |
| 나 | 코퍼스 지표 차수 그대로(6차 후보 목록) + 라이브 문제는 따로 |

권고 이유: 사용자가 실제로 쓴 몇 분 동안 나온 문제가 6차 전체 지표 변화보다 체감이 크다. 원인도 대부분 S–M 이고 파급이 넓다(폼 API·border-box·mask·데이터 객체).

**결정(2026-12-06, 사용자 "권고대로 반영해줘")**: **가** — 체감 품질 차수. 코퍼스 ①–⑦ 은 회귀 금지 선.

### D2. 지표
- 코퍼스 ①–⑦: **회귀 금지**(`r6-final` 보다 나빠지면 멈춤). 목표로 다시 걸지 않는다.
- 새 지표(권고): 라이브 스모크 통과 수(D5) · 겹친 글 쌍(0c) · 타이핑·스크롤 프레임 ms(0b — enwiki) · 첫 그림 시각(0d) · Chrome 비교 표의 고쳐진 줄 수.
- 숫자 목표는 0단계 기준값을 잰 뒤 정한다(지금 정하면 CSS 없는 페이지 숫자에 걸게 된다 — #0). → **정함(2026-12-06)**: [0단계 결과의 "정할 것"](#정할-것-사용자) — 겹친 글 쌍 enwiki 45→0·daum 화면 안 88→≤44·apple 169→≤84 · enwiki 스크롤 래스터 40.6→≤16·사이 p95 224→≤16 · 지연 100ms 첫 그림 각 절반 이하 · 타이핑 회귀 금지만.

**결정(2026-12-06, 사용자 "권고대로 반영해줘")**: 권고대로 — 코퍼스 ①–⑦ 회귀 금지, 새 지표 다섯, 숫자 목표는 0단계 기준값 뒤에.

### D3. 빈 시작 화면
| 선택지 | 내용 |
|---|---|
| **가 (권고)** | 시안 아티팩트에 "11 · Start page" 보드를 먼저 그려 확인 → 그대로 구현(5단계) |
| 나 | 보드 6 "No agent attached" 를 시작 화면으로 그대로 씀 |
| 다 | 시안 없이 바로 구현 |

**결정(2026-12-06, 사용자 "권고대로 반영해줘")**: **가** — 시안에 "11 · Start page" 보드를 먼저 그리고 사용자 확인 뒤 5단계에서 구현. (사용자: "시작 화면 전용 보드도 그려야 될듯")

### D4. 성능 범위
| 선택지 | 내용 |
|---|---|
| **가 (권고)** | 4a 블릿 · 4b 첫 그림 · 4c 비동기 fetch 만. 4d(부분 다시 스타일·레이아웃)는 8차 |
| 나 | 4d 까지 — 타이핑 렉을 직접 줄이지만 가장 크고 위험(며칠 단위 + 견고성 위험) |

**결정(2026-12-06, 사용자 "권고대로 반영해줘")**: **가** — 4a·4b·4c 만. 4d 는 8차.

### D5. 라이브 확인
코퍼스로는 naver 본문(`nlog2` 공백)·라이브 첫 그림을 잴 수 없다. 단계 끝마다 **사용자가 직접 한 번** 돌리는 짧은 목록(권고): naver 메인 본문 보임 · naver 검색칸 한글 "안녕하세요" 가 제자리 · google "입력 + Enter" 로 결과 · daum·github 첫 화면 아이콘 · 스크롤 체감. 에이전트가 실사이트에 가지 않는 규칙은 그대로.

**결정(2026-12-06, 사용자 "권고대로 반영해줘")**: 권고 목록 그대로 — 단계 끝마다 사용자가 한 번 돌린다.

### D6. 6차에서 넘어온 측정 고치기
- enwiki 기대 컨트롤을 "Main menu" 여는 단추로(위 Chrome 확인 — "Main page" 는 첫 화면에 없음). 6차 판정은 바꾸지 않고 7차 기준부터.
- ⑥ 동결 목록에서 1280px 에서 페이지 CSS 가 숨기는 셋을 빼고, 입력칸 "반응" 정의를 포커스 포함으로.

**결정(2026-12-06, 사용자 "권고대로 반영해줘")**: 권고대로 — 두 고치기 모두 7차 기준부터(6차 판정은 그대로).

### D7. 블라인드 세트·졸업 기준 (이전 대화의 제안)
7차를 코퍼스식 차수의 마지막으로 하고, 처음 보는 사이트 10–15 곳 "블라인드 세트" + 에이전트 과제 성공률로 넘어갈지. 7차 안에 넣으면 0단계 +1일.

**결정(2026-12-06, 사용자 "권고대로 반영해줘")**: 권고안이 없던 항목이라 **7차에는 넣지 않고 7차 판정 때 다시 정한다**(0단계 +1일 없음).

### D8. 진단 최종 순위로 늘어난 범위
진단이 끝나며 처음 초안에 없던 것이 들어왔다: 0g · 3a 글 그리기 셋 · 3c 레거시 빈틈 넷 · 3e 인라인 SVG. 위 단계는 아래 **가** 기준으로 짰다.

| 선택지 | 들어가는 것 | 노력 |
|---|---|---|
| **가 (권고)** | 진단 순위 1–11 + 1b 버튼 라벨 + 3d 순환 퍼센트 + 5단계 시작 화면. **8차로**: 순위 12(스크립트가 넣은 `<img>` 받기 + 이미지 실제 크기로 다시 배치 — daum 썸네일·apple 히어로), 순위 13 의 BFC-float 피하기·`:has()`, 순위 14 | 약 26–30일 |
| 나 | 가 + 순위 12·13 전부 | 약 31–36일 |
| 다 | 작게 — 순위 1–6(XS·S 위주) + 2단계 + 5단계. 그림(SVG·mask)·transform·성능은 8차 | 약 15–18일 |

권고 이유: 사용자가 직접 겪은 다섯 가지(naver 본문·캐럿·google Enter·글 겹침·느림)가 모두 가 안에 있고, 아이콘(SVG·mask)은 다섯 사이트 비교에서 가장 눈에 띄는 차이다. 순위 12 는 이미지 받기 경로를 바꾸는 M+M 이라 성능(4b)과 겹쳐 8차에 같이 보는 편이 낫다.

**결정(2026-12-06, 사용자 "가 (권고, 26–30일)")**: **가** — 위 단계 그대로. 순위 12·BFC-float·`:has()`·순위 14 는 8차.

### D9. daum 타이핑 (1단계 스모크에서)
사용자가 1단계 스모크에서 "daum 검색칸 타이핑이 가장 느림"을 짚었다. 0b 기준값 한 타 약 100ms 중 94ms 가 스타일·레이아웃 전체 다시 하기다. D4 는 이 일반 해법(부분 다시 스타일·레이아웃)을 8차로 보냈다. 다만 그 94ms 가 **우리 무효화 탓인지**(값이 바뀌면 문서 전체를 더럽게 표시), **daum 스크립트가 키마다 DOM 을 바꾸기 때문인지**(자동완성 목록 등)는 아직 모른다.

| 선택지 | 내용 | 노력 |
|---|---|---|
| **가 (권고)** | 4단계에 **4e** 를 넣는다: 먼저 daum 한 타에서 무엇이 전체 다시 하기를 부르는지 잰다. 우리 무효화 탓이면 "입력칸 값만 바뀐 프레임은 스타일·레이아웃을 건너뛰고 그 칸만 다시 그림" 빠른 길을 넣는다. 스크립트가 DOM 을 바꾸는 탓이면 그 몫은 8차(D4 그대로)로 두고 숫자만 적는다 | 원인 확인 0.5일 + 빠른 길 1–2일(해당할 때만) |
| 나 | D4 그대로 — 8차까지 손대지 않음 | 0 |
| 다 | D4 를 뒤집어 부분 다시 스타일·레이아웃(4d)을 7차에 | +5–8일, 견고성 위험 |

**결정(2026-12-06, 사용자 "가 (권고)")**: **가** — 4단계에 4e(원인 확인 → 우리 무효화 탓일 때만 입력칸 빠른 길). 지표: daum 한 타 0b 기준 약 100ms — 빠른 길이 들어가면 목표 ≤33ms(30fps), 스크립트 DOM 변경 탓이면 목표 없이 숫자만.

### D10. 페이지 요청이 정책 게이트를 지나지 않음 (2단계에서 찾음)
2단계 "찾은 것": 에이전트 정책 게이트는 이동만 판정하고, 페이지 스크립트의 `fetch`·XHR·`sendBeacon` 은 늘 그대로 나간다(원래 있던 빈틈 — 2단계가 만든 것 아님). SPA 의 "제출"은 대부분 이 길이라 승인 카드가 뜨지 않는다.

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | 7차 밖에서 따로 설계 — [`page-request-policy.md`](page-request-policy.md). 도움말·concept 문구만 바로 바로잡음(R0) |
| 나 | 7차에 넣음 |

**결정(2026-12-06, 사용자 "권고대로해줭")**: **가** — 설계 초안 `b9756a9`(결정 대기 P1–P6), R0 문구(`mb-mcp --help` · `concept.md` 원칙 5·정책 게이트 절)는 D10 기록과 같은 커밋. 7차 범위·노력 변화 없음.

## 노력 (대략)

D8 가 기준: 0단계 2 · 1단계 4–5 · 2단계 2–2.5 · 3단계 10–12(3-1 5–6 · 3-2 5–6) · 4단계 4–5(+4e 0.5–2.5) · 5단계 구현 2–3(시안 완료) → **약 26–30일**. 처음 초안(19–24일)보다 늘어난 몫은 진단이 새로 찾은 3a·3c·3e·0g.

## 지킬 것 (6차와 같음)

실사이트 HTML/CSS/이미지 커밋 금지(공개 저장소) · robots 존중, 봇 차단 우회 금지 · search.naver.com 받지 않음 · 실사이트 방문은 사용자 확인 · 오프라인 실행은 `MB_NET_CACHE_OFFLINE=1` · 로컬 커밋만(푸시는 사용자 승인) · 빌드 중 시간 재지 않음 · 구현은 작업 세션.
