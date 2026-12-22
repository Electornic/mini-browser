# iframe 문서 — 프레임 안을 불러오고, 그리고, 읽는다

> 상태: **1단계 (2026-12-22)** — 사용자 요청("그거도 하는게 낫지않나 싶어서"). 네이버 블로그처럼 본문이 `<iframe>` 안에 있는 페이지를 읽는 것이 목적이다([compat-survey10.md](compat-survey10.md) 원인 B).

## 단계

| 단계 | 되는 것 | 안 되는 것 |
|---|---|---|
| **1 읽기** | 같은 출처 프레임과 `srcdoc` 을 불러와 그린다. 에이전트 관찰에 프레임의 글과 링크 URL 이 나온다. 휠과 `scroll(eN)` 으로 프레임을 굴린다 | 프레임 안 스크립트, 클릭·입력·hover, 다른 출처 프레임 |
| **2 쓰기** | 프레임 안 요소에 id 를 주고 클릭·입력·hover·Tab. 링크는 프레임 안에서 이동(`target=_top`/`_parent` 는 페이지) — 정책 게이트 그대로 | 스크립트 |
| **3 스크립트** | 프레임마다 따로 도는 JS. 같은 출처면 `contentWindow`·`contentDocument`·`parent`, 아니면 `postMessage` 만. `sandbox`, `<iframe>` 의 `load` | |
| 따로 결정 | **다른 출처 프레임을 불러올지**(광고·임베드) — 요청 수·히트 테스트·개인정보가 달라진다. 사용자가 정한다 | |

## 모양

프레임은 **또 하나의 페이지**다. `BrowserState` 를 하나 더 만들어 페이지의 `<iframe>` NodeId 아래에 둔다(`state/frames.rs`). `Document`·시트·그림·레이아웃·스크롤을 따로 가진다.

페이지의 DOM 트리에 붙이지 않은 이유(shadow root 처럼 접붙이면 히트 테스트·관찰이 공짜로 된다): 페이지의 선택자·스크립트·`elementFromPoint` 가 프레임 안에 닿는다. 다른 출처 프레임까지 갈 길이면 모든 다리 함수가 "이 노드는 줘도 되나"를 물어야 하고, 하나만 빠져도 샌다. 문서가 따로면 줄 수 있는 것이 애초에 없다. `:root`·`vw`·`@media`·`position: fixed` 도 저절로 프레임 기준이 된다.

그리기:

1. 레이아웃이 `<iframe>` 상자의 크기를 정한다(크기가 없으면 300×150, 비율 없음 — `<img>` 처럼 대체 요소로 잰다, `layout/mod.rs` `FRAME_SIZE`). 300×150 은 내용의 크기일 뿐이다: 높이 없는 부모 안의 `height: 100%` 는 150px 이 되고, 크기를 안 적은 flex 아이템은 줄에 맞춰 늘어난다(`BoundaryContent::Natural`). 태그 사이의 글은 그리지 않는다.
2. 페인트가 그 자리에 `DisplayCommand::Frame(FrameSlot)` 을 낸다. 페이지의 뷰 캐시에는 이 자리표만 있다.
3. 프레임을 조립할 때 `render::expand_frames` 가 자리표를 `ClipGroup(상자) › 프레임의 명령` 으로 바꾼다. 프레임이 늦게 오거나 굴러도 페이지는 다시 스타일·레이아웃·페인트하지 않는다.

프레임은 **상자 밖에 절대 그리지 않는다**. 회전한 상자는 가위(scissor)로 자를 수 없어 아무것도 그리지 않는다.

## 불러오는 규칙 (보안)

모두 요청을 보내기 **전에** 본다. 리다이렉트는 hop 마다 다시 본다.

| 규칙 | 이유 |
|---|---|
| **같은 출처(scheme·host·port)와 `srcdoc` 만** | 새 제3자 요청이 생기지 않는다. 다른 출처로 튀는 리다이렉트도 요청 전에 멈춘다 |
| 보이는 상자만 — 변환과 둘러싼 클립을 지나고도 가로세로 2px 보다 크게 보일 수 있고, `display: none`·`visibility: hidden`·`opacity: 0`·페이지 왼쪽·위 바깥이 아님(스크롤 상자 안은 굴리면 보이므로 포트 크기로 봄 — `render::frame_slots`) | 추적 픽셀·클릭재킹 덮개는 요청조차 없다 |
| `X-Frame-Options`, CSP `frame-ancestors`(있으면 앞의 것을 대신함) — 둘러싼 **모든** 문서가 허용돼야 함 | 사이트가 싫다고 한 것은 안 그린다. 본문을 읽기 전, 하위 리소스를 받기 전에 본다 |
| 깊이 3, 한 페이지에 동시에 20개, 페이지 평생 64번, 자기 자신은 한 번까지(Chrome 과 같음) | 끝없는 중첩과 `src` 를 계속 바꾸는 스크립트 |
| `about:blank`·`javascript:`·`data:`·`blob:` 는 안 불러옴 | 1단계 범위 밖 |
| 스크립트는 받지도 돌리지도 않음. `sandbox` 는 그래서 아직 볼 것이 없음 | 3단계 |

페이지 스크립트가 보는 것은 그대로다: `contentWindow` 는 6차의 껍데기, `contentDocument` 는 없음, `<iframe>` 의 `load` 는 아직 안 난다, `iframe.scrollTop` 은 0. 프레임 안의 크기나 스크롤이 페이지로 새지 않는다.

`--allow-origin`: 같은 출처만 불러오므로 목록 밖으로 나가는 요청은 없다.

## 에이전트가 보는 것

```text
# browser (trusted)
url: https://blog.example/someone   settled: true   scroll_y: 0   page_height: 800   viewport: 1280x800
elements: 0 shown / 0 in viewport / 0 total   next_cursor: -
frame e12: https://blog.example/post?no=1   scroll_y: 0   page_height: 5400   viewport: 1280x800
frame e30: not shown (from another site, https://ads.example)

# page content (untrusted, origin=https://blog.example)
title: "Someone's blog"
# frame e12 content (untrusted, origin=https://blog.example)
title: "My post"
links (no ids — use navigate):
  "Next post" → https://blog.example/post?no=2
controls: 1 (can't be used inside a frame yet)
text:
  "Hello from the frame"
```

- 프레임의 글은 페이지의 글과 **섞지 않는다**. 블록마다 누구의 말인지(`origin=`) 적는다. trusted 줄에는 브라우저가 계산한 것만: URL(공백·제어문자 인코딩), 스크롤, 크기, 안 보여 준 까닭. 페이지가 `# frame …` 줄을 위조할 수 없는 것은 다른 줄과 같다(페이지 문자열은 늘 따옴표 한 줄).
- 프레임의 링크는 id 가 없으니 `navigate` 에 그대로 넣을 수 있게 **온 URL** 로 적는다(페이지의 링크는 경로만).
- 프레임 속 프레임은 `e12/e5`. `scroll` 에 쓸 수 있는 id 는 페이지 자신의 `<iframe>`(첫 번째)뿐이다.
- 안 보여 준 프레임은 가로세로 50px 이상만, 다섯까지 적는다.
- `text:` 예산(2,000자)은 페이지와 나눠 쓴다. 페이지가 다 써도 프레임마다 500자는 준다.
- `wait_for(text)` 와 `changes:` 의 글 비교는 프레임의 글도 본다.

## 언제 기다리나

에이전트(와 테스트·probe)는 프레임이 처음 보이는 그 프레임 안에서 문서를 기다린다 — 페이지의 그림·스크립트와 같은 규칙이다. 안 그러면 관찰이 작업 스레드의 빠르기에 달린다(결정성). 기다림은 **페이지 하나에 모두 합쳐 10초**다(프레임 여럿·속 프레임·바뀐 `src` 를 합침, `BrowserState::frame_patience`). 다 쓰면 `still loading` 으로 적고 도착하는 대로 받는다. **사람의 프레임은 절대 기다리지 않는다** — 관전 창(`mb-mcp --window`)은 창 스레드에서 그린다.

프레임의 그림은 문서와 함께 한 번 받는다. 프레임 크기가 바뀌어 `srcset` 이 다른 그림을 고르면 그것만 더 받고, 에이전트는 위의 10초 안에서 기다리며 사람은 기다리지 않는다(`update_frame_images`).

`src` 는 속성이 바뀔 때 한 번만 푼다. `pushState` 로 페이지 주소가 바뀌어도 프레임은 그대로다. 불러온 뒤 가려진 프레임(탭 전환)은 문서는 두고 관찰에서 뺀다.

## 값

`<iframe>` 이 없거나 안 불러오는 페이지: 요청 0, 메모리 0, 프레임마다 디스플레이 리스트 한 번 훑기.

프레임을 불러오는 페이지(release, 클라우드 4코어, 127.0.0.1, 문단 100개짜리 문서):

| 프레임 | `navigate` | 메모리 |
|---|---:|---:|
| 0 | 35–39 ms | 기준 |
| 1 | 90 ms | +1.4 MB |
| 10 (보이는 7개만 관찰) | 92 ms | +16 MB |

55ms 는 거의 다 요청 왕복(파이썬 서버)이라 프레임 수와 상관없다. 처음에는 프레임마다 JS 런타임을 통째로 세워 40ms·3MB 가 더 들었다 — 스크립트가 안 도는 문서에는 페이지 API 를 심지 않는다(`JsRuntime::without_page_api`). 프레임 안에 `document` 자체가 없으니 보안에도 낫다.

## 알려진 차이

- 프레임 문서의 웹 글꼴(`@font-face`)은 안 들어온다 — 글꼴 묶음이 프로세스에 하나라, 넣으면 페이지의 글꼴까지 바뀐다.
- UA 의 `border: 2px inset`(`frameborder` 없는 iframe)은 아직 안 그린다.
- 반투명 iframe 은 불투명하게 그린다. 프레임 안의 스크롤 상자는 휠로 안 굴러간다(2단계).
- `loading=lazy` 는 무시하고 바로 불러온다.
- 같은 값을 다시 쓰는 `f.src = f.src` 로는 새로고침되지 않는다.
