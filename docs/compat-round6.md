# 호환성 6차 설계 — DOM 기초(주석·템플릿·조각) + 앱 깨우기 + 카운터·성능 + Shadow DOM

> 상태: **6차 완료 (2026-12-06, `r6-final` — 사용자 확인 "이대로 닫기")** — [판정](#판정--r6-final-2026-12-06--6차-완료-사용자-확인-이대로-닫기). 엔진 `751e4b0`(= 4c `97cd83c` 코드) 테스트 1678, `r6-final` = `r6-sd-4c`(요소 diff 0 — mdn Glean UUID 잡음뿐). **15 행 중 9 맞춤 · 6 못 맞춤**: 견고성 0 · ②′ hidden 0 · ③ 클래식 258/268 · 동적 73/95 · ④ 0·0 · ⑤ 12/12 · ⑦ enwiki ×0.873 · 그 밖 13곳 합 ×0.643 은 맞춤 — **못 맞춤**: ① 4/20(≤3) · ②′ offscreen_x 5(≤1) · ②′ `intercepted6` 99(≤44) · ②s 5/9(≥95%) · ③ 모듈 8/19(그대로 — 캐시 공백) · ⑥ 반응 5/9(≥8/9 — 사용자 결정). ②′·②s 의 넘친 몫은 모두 깨어난 앱의 새 요소다 — 두 라벨에 다 있는 요소만 보면 offscreen_x 1 · `intercepted6` 44(키 집합까지 기준과 같음) · ②s 3/3. 판정 때 사용자 결정 셋(2026-12-06 "권고대로 진행"): velog 전역 `Headers` 안 넣음(7차 첫 후보) · enwiki `link:main page` 그대로(Chrome 도 숨긴다는 의심은 발견으로 — 정적 확인만) · ②′ 는 44 대비 그대로 판정 + 분해 표. 7차 후보는 판정 절. 다음 = 7차 설계 — 사용자 신호 대기.
>
> 앞 상태: **4단계 끝 (2026-12-06) — 4a `2f21586`·`95d56ee`·4b `c7f1d77`·4c `97cd83c`** — [결과](#결과-4단계-2026-12-06). mdn DSD 23 root 가 그려지고 관찰되고(⑥ 관찰 0/9 → 6/9), Lit 이 수화되어 눌린다(반응 0/9 → **5/9**). **⑥ 목표 ≥8/9 못 맞춤** — 동결 목록 셋은 mdn 자신의 CSS 가 1280 px 에서 숨기고(Chrome 도 안 보임), 입력칸은 정의상 반응하지 않아 이 목록의 상한이 5/9(**사용자 결정 2026-12-06 "못 맞춤 그대로"** — 6차에선 조정 없이 못 맞춤, 목록 결함은 7차에서 고침). mdn `button:html` 그대로 · 새로 닿지 않음 0 · 표 밖 2/2(`getAttributeNames`/`hasAttributes` · 주석의 `nextElementSibling`) — 다음 겹 `input.select()` 는 한도라 안 넣음. d2·velog +1 = 라우트 안내기 포털(명세대로 — 문서 기대의 전제 오류). mdn 시간 ×0.894(맞춤 — `2f87f46` 대비 같은 세션) · 퍼저 3만 0 · 테스트 1678(`compat6` 모두 켜짐). 결정 대기(그대로): velog 전역 `Headers` · enwiki 기대 컨트롤 정의 · ②′ `intercepted6` 99 대 기준 44. 다음 = 6차 판정(`r6-final`) — 사용자 신호 대기.
>
> 앞 상태: **3단계 끝 (2026-12-06) — 3a `b4af68c`·3b `8ef9a41`·3c `1334a2f`·3d `4dfabc6`·3c′ `48da0dc`** — [결과](#결과-3단계-2026-12-06). ⑦ enwiki **맞춤**(같은 세션 B 209.4 / A `fdb3b3a` 239.9 = ×0.873 ≤ ×1.05). 3a·3b 동작 0. 3c: enwiki 되돌아가기 77 → 83 · korea-kr 순위 숫자 · 참고문헌 마커 · 내비 마커 없음 · 새로 닿지 않음 0 — yna 순위·kowiki 되돌아가기 숫자는 캐시 공백(엔진 원인 아님). ⑤ 10/12. 테스트 1653. 문서 바로잡음: 카운터 순서는 reset → increment → set. 결정 대기(그대로): velog 전역 `Headers` · enwiki 기대 컨트롤 정의 · ②′ `intercepted6` 98 대 기준 44. 다음 = 4단계(Shadow DOM) — 사용자 시작 신호 대기.
>
> 앞 상태: **2단계 끝 (2026-12-06) — 2a `2b14ede`·2b `28c2a89`·2c·429 `4ae027d`·2d 보충(메인 세션 실행, kakaocorp D1 B 포함)·양파 1겹 `r6-onion-1`(이 커밋)** — [결과](#결과-2단계-2026-12-06)·[양파 기록](#2단계-양파-기록). ① 6/20 → **4/20**(kakaocorp = 2a MO + D1 B 캐시, daum = `focus()`/`blur()`). 표 밖 2/2(`fetch` 응답 `headers`·`focus`/`blur`). 테스트 1631. 2b 슬라이드 교대 2 = **사용자 수용**(2026-12-06). kakaocorp 은 D1 B 로 **다시 기준 잡음**(새 스냅숏 — 수치 따로, [아래](#kakaocorp-다시-기준-잡기-d1-b-2026-12-06)). 결정 대기: velog 전역 `Headers` · enwiki 기대 컨트롤 정의 · ②′ `intercepted6` 98(kakaocorp 빼면 95) 대 기준 44(`r6-base-sup`). 다음 = 3단계 — 사용자 시작 신호 대기.
>
> 앞 상태: **2단계 진행 중 (2026-12-06)** — 2a·2b·2c 완료, 2d 는 방문 승인 대기였다.
>
> 앞 상태: **1단계 완료 (2026-12-06, `8666330`·`c12e72f`·`340aa2e` + 1d `77ae2f5` — [결과](#결과-1단계-2026-12-06))** — 주석·조각·`template.content`·작은 API·D11 상한, 그리고 사용자 결정("최소 attachShadow 지금")으로 4단계에서 앞당긴 그리지 않는 그림자 뿌리(1d — d2·velog 돌아옴, ① 6/20, ④ 0·1). 테스트 1611, 시간 ×1.003(멈춤 안 걸림). 다음 = 2단계(앱 깨우기) — 사용자 시작 신호 대기.
>
> 앞 상태: **0단계 완료 (2026-12-06, `f9e1179` — [결과](#결과-0단계-2026-12-06))** — `intercepted6` 46 은 사용자 확정, ⑦ enwiki 목표 = `fdb3b3a` 150.5 × 1.05 = 158.0 ms(같은 세션). ⑥ 목표 ≥11/13 → **≥8/9**(사용자 "≥8/9로 변경" — 동결 목록 9). 다음 = 1단계(DOM 기초). 아래는 설계 확정(2026-12-05) 때의 상태 — 결정 D1–D11 은 사용자가 권고안대로 정했다("권고대로" — D1 의 설명형 UA·저장소 주소 포함). 다음 = 0단계(측정 정비). 진행 중에 올 결정 지점: P3 의 `intercepted6` 이 사람 판정(56)과 다를 때, 보충 청크 404(D1 B 로 갈지), 단계마다의 멈춤 조건. 같은 날 코드 대조 검토를 반영했다 — 바로잡은 것은 [리뷰가 바로잡은 것](#리뷰가-바로잡은-것)에 모았고 본문은 이미 고쳤다. 출발점은 `main` 5.5차 끝 — 엔진 `2f87f46`(테스트 1579, 코퍼스 출력은 5차 완료 `19798dc` 와 같다 — [compat-round5.5.md](compat-round5.5.md), [compat-round5.md](compat-round5.md#판정--r5-final-2026-12-05--5차-완료-사용자-확인-이대로-완료)). 2026-12-06 5.5차 끝 코드로 다시 검토했다 — [5.5차 뒤 재검토](#55차-뒤-재검토-2026-12-06)(⑦ 그 밖 사이트의 비교 엔진을 `2f87f46` 으로 바꾼 것은 사용자 확인 — "권고대로 반영").
>
> 이 문서의 수치는 모두 5차 동결 코퍼스(보충 뒤)를 오프라인으로 재생한 `r5-final`(`fcaa09f` 엔진) 출력, 그 캐시 본문을 센 값, 그리고 2026-12-05 의 오프라인 진단 네 갈래(daum·kakaocorp·Shadow DOM 수요·카운터/Bloom/작은 공백 — 모두 읽기 전용, `MB_NET_CACHE_OFFLINE=1`, 실사이트 방문 0)에서 나왔다. 예외 하나: [naver 라이브 로그](#naver-라이브-로그-2026-12-05-사용자-실행)는 사용자가 직접 띄운 `mb-shell` 의 터미널 출력이다(코퍼스가 아님 — 판정에 쓰지 않는다). 코드 위치는 5.5차 끝(`2f87f46`) 기준이다 — 5.5차 D10 이 파일 분리(JS 다리 본문 → `js/boot/*.js`, `state/editing.rs`·`js/exec.rs`·`view/mod.rs` 등) 뒤의 경로·줄로 고쳤다. 수치는 그대로 `fcaa09f`/`19798dc` 엔진에서 나온 것이다(5.5차는 코퍼스 출력을 바꾸지 않았다 — 시간만 다름, ⑦ 참고).

이 문서만 읽고 어느 단계든 이어받을 수 있게 쓴다. 5차와 같은 틀이다: 단계마다 **목표 → 세부 항목 → 설계 결정 → 테스트 → 측정·완료 기준 → 위험 → 노력**. 용어(ours/browser-too, `ok*`, 라벨, 양파, 끼워 넣기, 표 밖 API)와 측정 프로토콜은 5차 [범위와 순서](compat-round5.md#범위와-순서)의 공통 규칙을 그대로 잇는다. 여기에는 6차에서 **달라지는 것**만 적는다.

**5차와 다른 점**: 5차는 ①(기대 컨트롤 누락)만 못 맞췄다(6/20, 목표 ≤3). 남은 여섯 중 둘(daum·kakaocorp)은 "원인 미진단"이었는데, 6차 설계 전 진단으로 **둘 다 DOM·플랫폼 기초의 빈틈**임이 확인됐다 — 작은 API 하나가 아니라 엔진의 노드 모델(요소·글자만)과 `MutationObserver` 껍데기가 원인이다. 같은 기초(주석 노드·`template.content`·진짜 `DocumentFragment`)가 Lit(mdn Shadow DOM)·Svelte 5(daum)·naver 라이브의 `createComment` 에러를 모두 막고 있다. 그래서 6차의 축은 넷이다:
1. **DOM 기초** — 주석 노드, 엔진 노드인 `DocumentFragment`·`template.content`, `importNode`·`cloneNode`, 그리고 진단이 찾은 작은 문서 API.
2. **앱 깨우기** — 진짜 `MutationObserver`(core-js Promise·폴리필의 바탕), 막힌 캐시 보충, #418 조사.
3. **카운터·성능** — 5차 enwiki 시간 퇴보의 실제 원인(레이아웃 전체 복사), Bloom 필터, CSS 카운터(enwiki 되돌아가기 6).
4. **Shadow DOM** — 두 번 미룬 것(4차·5차 D10). 1단계의 기초가 그 선행 조건의 상당 부분이다.

### 리뷰가 바로잡은 것

초안이 틀렸던 것(코드 대조 검토 — 본문은 이미 고쳤다):
1. **보충 도구의 UA 는 `MiniBrowser/0.1` 이 아니다.** 하위 리소스·보충·robots 요청은 모두 **위장한 데스크톱 Chrome UA** 를 보낸다(`net.rs` 461–475 `build_agent`, `compat-corpus.sh` 46). `MiniBrowser/0.1` 은 JS 의 `navigator.userAgent` 뿐이다(`js/window.rs` 81). 그래서 D1 의 결정은 "설명형 UA 를 쓸까"가 아니라 "자동 수집에 위장 UA 를 계속 보낼까"다.
2. **`template.content` 의 주 경로가 빠졌다.** Svelte 5·Lit 둘 다 `createElement('template'); t.innerHTML = html; t.content` 다. 지금 `innerHTML` 설정자(`js/element.rs` 168–218)는 템플릿의 **자식**으로 넣고, 늘 `<body>` 문맥으로 파싱한다(`html.rs` 120–131 — `<tr>`·`<td>`·`<option>` 이 버려짐). 직렬화(`serialize_node`, `js/element.rs` 1119–1146)에는 주석·템플릿 내용 분기가 없다. → 1b 에 넣었다.
3. **MO 고리는 1024바퀴 상한에 걸리지 않는다.** 그 상한은 바깥 작업 고리만 지킨다(`js/exec.rs` 289–326). `drain_microtasks`(274–287)는 큐가 빌 때까지 돌고 QuickJS 인터럽트 처리기도 없다 — 자기 대상을 바꾸는 MO 콜백이 마이크로태스크로 전달되면 **영원히 돈다**(Robustness 규칙 3). → 전달 상한을 따로 둔다(D11).
4. **MO 훅을 `mb-dom` 한 곳에 두면 Chrome 이 안 내는 기록이 생긴다.** 타이핑은 `value` 콘텐츠 속성을 쓰고(`state/editing.rs` 26·55, `state/ime.rs` 212), 체크 토글은 `checked` 속성을 쓴다(`js/boot/activation_boot.js` 30). 훅은 **콘텐츠 속성 API 층**(`setAttribute`·`removeAttribute`·반사 설정자)에 둔다. Rust 훅은 `dom.borrow_mut()` 를 쥔 채 돌므로 기록은 `dom` 과 따로인 `RefCell` 에 `NodeId` 로 쌓고 **전달 때** 감싼다. 그리고 `innerHTML =` 는 옛 자식을 묘비로 만들고(`js/element.rs` 194–208) `makeNode` 는 죽은 id 에 `null` 을 준다(`js/boot/dom_bootstrap.js` 478–484) — `removedNodes` 에 `null` 이 들어간다. → D11.
5. **아레나 노드 수 상한은 없다.** `MAX_DOM_DEPTH`(`dom.rs` 73)뿐이다. 초안은 있는 것처럼 썼다. → D11.
6. **`compatMode` 를 "파서의 quirks 판정 그대로" 줄 수 없다.** `RcDom.quirks_mode` 는 읽히지 않고(`html.rs` 46–96), 조각 파싱 경로(대부분의 테스트 고정물)에는 doctype 이 없고(`drop_doctype: true`), 엔진은 늘 NoQuirks 로 캐스케이드·레이아웃한다(`cascade.rs` 51·309, `layout/mod.rs` 112–116). → 상수 `"CSS1Compat"`(엔진이 실제로 하는 것).
7. **조각을 아레나 부모로 만들면 선택자가 틀린다.** `MatchingElement::parent_element`(`dom_select.rs` 112–114)는 아무 부모나 돌려준다 — 조각·`ShadowRoot` 가 부모가 되면 `>`·`:first-child`·`closest`·`frag.querySelector` 가 조각을 요소로 본다. 요소 아닌 부모면 `None`. 조각 흉내의 실제 자리도 더 많다(`js/boot/dom_bootstrap.js` `makeFragment` 563–604·`appendChild`/`insertBefore` 의 펼치기 143–173, `_isFragment` 사용처 `js/boot/custom_elements_boot.js` 149·`js/boot/insertion_boot.js` 73·`js/boot/platform_boot.js` 272·`js/boot/dom_api_boot.js` 269·683).
8. **템플릿 ↔ 내용 연결이 정해지지 않았다.** `ElementData` 에 자리가 없어 곁 표가 필요하고, `clone_node`(`dom.rs` 692)·묘비·`nodes_equal`(`dom_api.rs` 270)·직렬화가 내용을 따라가야 한다. `content` 는 `protoFor`(`js/boot/dom_bootstrap.js` 463)로 `HTMLTemplateElement.prototype` 에 둔다(AGENTS.md 태그별 규칙 — `HTMLElement.prototype` 이면 `meta.content` 와 부딪힘). `contentWindow` 도 iframe 프로토타입에.
9. **목록 마커 글을 넣으면 관찰이 넘친다.** `list-style`·`list-style-type` 은 `ValueKind::Other`(`css/properties.rs` 518–524 — `list-style: none outside` 는 통째로 버려지고 축약 펼치기 없음), `<li>` 에 UA `display: list-item` 이 없다. 그대로 마커 글을 내면 작성자가 `list-style: none` 으로 지운 내비 `<li>` 마다 "•" 가 붙는다. → D6 A 에 `list-style` 축약 파서·UA 기본값·"목록 항목" 정의를 넣고 노력을 올렸다.
10. **골든 #10 은 Chrome 이 1·1·1 을 냈을 것이다**(`ol` 에 `counter-reset` 없이 `li` 마다 따로 있는 `a` 가 각자 새 카운터를 만든다). #2 의 `before()` 는 요소 **밖**에 넣어 `:empty` 단언과 안 맞았다. → 둘 다 고침.
11. **카운터 자리가 구체적이지 않았다.** `generated_content` 는 `::before`·`::after` 를 한 번에, 자식 고리 **뒤**에, 호스트 해시가 Bloom 필터에서 빠진 **뒤** 계산한다(`style/mod.rs` 439–535) — 둘로 나눠야 한다. 순서·상태 자리는 3c 에 적었다.
12. **3a 의 두 방법 다 결함.** `StyledNode.children` 은 소유한 `Vec`(`style/mod.rs` 51)라 "경로 복사"도 경로 위 형제를 다 깊이 복사하고, 곁 목록은 소스 검사 `layout_code_iterates_children_only_through_flattened_children` 를 깬다. `build_document_view` 는 `styled` 를 소유하고 레이아웃 뒤엔 뿌리 값만 읽는다(`view/mod.rs` 120–128·181–189) → `prepare` 가 트리를 **값으로 받아 제자리에서** 고친다(복사 0).
13. **shadow 캐스케이드 순서가 틀렸다.** "명시도 앞에 shadow 문맥"이 아니라 Cascade 5 는 **문맥이 층(layer)보다 앞**이고(요소에 붙은 스타일보다도), `!important` 에서 뒤집힌다. 지금 키는 (층 순위, 명시도, 순서).
14. **4단계 11일은 낙관.** 평탄 트리로 부모를 걸어야 할 곳이 더 있다(`find_activation`·`contents_ancestor_href`·`reach::hit_reaches`·`:hover`/`:focus-within` 사슬·`inert`/`aria-hidden`/`lang` 상속·`js/boot/insertion_boot.js` 143–153·`js/boot/custom_elements_boot.js` 218–232 감싸기 목록에 `ShadowRoot` 메서드). 호버·포커스 경로를 `NodeId` 로 옮기는 것은 `dom.rs`·`style/mod.rs`·`state/{mod,events,pointer}.rs` 약 17곳. 닫힌 root 단단히 하기는 다리 전역 140개 중 39개만 지워지고 Rust 가 `__mb_dispatch_chain`·`__mb_run_timers`·`__mb_run_raf` 등을 **이름으로** 부르므로 그냥 지울 수 없다 — 코퍼스의 닫힌 root 는 0. → D5 에 "닫힘을 열림처럼(근사)" 하위 결정, 노력 14일.
15. **⑦ 의 기준이 캐시 상태와 노이즈를 섞었다.** 보충이 enwiki `load.php` 를 채우면 DOM 이 바뀌고, `r6-base` 는 daum·kakaocorp·mdn 이 깨어나기 전이라 정당하게 느려진다. 5차 실행 간 흔들림은 ×1.124–1.163 — 5% 여유보다 크다. → **같은 세션에서 옛 엔진과 번갈아 재는** 방식으로(D9).
16. **P2 의 `[src=…]` 는 콘솔 줄 꼴을 바꾼다.** 그 줄은 관찰의 `console:` 블록(관찰 계약·골든)으로 가고 `classify.rs` `message_of` 가 마지막 " at " 으로 자른다. → probe 전용 곁 통로로.
17. **D3 에 선택지 C(MO 껍데기 없애기)가 빠졌다.** 껍데기 자체가 기능 검사를 속이는 표면(AGENTS.md)이고, core-js 가 죽은 MO 길을 고른 이유다.
18. **노력 숫자가 D 표와 단계 표에서 달랐다**(D3 4 대 2a 3, D4 6 대 1a+1b 5, D6 4 대 3c 2.5). → 하나로 맞췄다.
19. ⑤ 12/12 는 D5·D6 에 따라 항목 수가 달라지고, ⑥ 은 측정 절차·동결 목록이 없었고, 3d 는 결정이 없었고, ④ 의 `content`·`referrer` 속성 행은 너무 흔한 이름이라(`x.content.y of undefined` 가 모두 missing-api 가 됨) 오분류를 부른다. → D9·D10·0단계 P4·P5 에서 고침.
20. 작은 것: `outerHTML`·`innerText` 는 다리에 **없다**(새 API 가 된다 — 6차에 안 넣음), `makeAttr` 는 `js/boot/dom_api_boot.js` 193, Chrome 에서 `'--x' in el.style` 은 거짓(사용자 지정 속성은 `has` 에서 뺌, camelCase → kebab 변환 필요), `iframe.contentWindow` 근사와 `speechSynthesis` 거절의 차이 근거, `ResizeObserver` 의 `next_frame_delay`·settle 연결, React 19 의 `while (attrs.length) removeAttributeNode(attrs[0])` — 실제로 지우지 않으면 무한 고리, DSD 후처리는 문서 파싱에서만(`innerHTML` 은 shadow root 를 만들지 않음 — rcdom `attach_declarative_shadow` 가 `false` 라 `<template shadowrootmode>` 가 host 자식으로 남으니 떼어 냄), Lit 의 `walker.currentNode = fragment`(뿌리 = 문서)·`makeNode` 가 1·3 말고는 `null`, 4단계 뒤 보충 없음(mdn 미스 1 — 위험 낮음), 엔진 하위 리소스 받기에 시간 제한 없음(D11).

### 5.5차 뒤 재검토 (2026-12-06)

5.5차 끝(`2f87f46`) 코드와 5.5차 측정으로 다시 대조했다. 사실 오류(줄 번호 — `makeNode`·조각 펼치기·`SHOW_COMMENT` 거르기·`compat-corpus.sh`·`taffy_bridge.rs`, ⑦ 을 다시 재는 이유, 옛 엔진 빌드 함정)는 `5c9d514` 에서 고쳤다. 아래는 그 뒤 사용자 "권고대로 반영"으로 넣은 것(본문은 이미 고쳤다):
1. **⑦ 그 밖 사이트의 비교 엔진 `19798dc` → `2f87f46`**(D9 결정을 바꿈 — 사용자 확인). `2f87f46` 은 6차와 같은 툴체인(1.100.1)이라 깨끗이 빌드되고 컴파일러·의존성 차이가 안 섞여 6차 변경만 잰다. `19798dc` 는 옛 엔진 빌드 우회가 필요하고 5.5차 몫(Q2 등)까지 섞인다. enwiki 목표(`fdb3b3a` × 1.05)는 그대로 — 5차 퇴보를 되돌리는 것이 목표라서.
2. **같음 판정은 5.5차 검증 도구로.** 원본 `compat-corpus.sh diff` 는 hani 날짜·타임스탬프 때문에 날이 바뀌면 늘 다르다(5.5차 0단계). 그래서 `scripts/verify.sh` + `scripts/compat-compare.py`(잡음 필터)를 쓰고, `r6-p0` 의 기준은 `r5-final` 이 아니라 **같은 엔진의 `r55-q3`**. probe 가 열을 더하면 지금의 `compare.py` 는 새 열을 차이로 센다 — 0단계에서 기준의 열만 비교하는 선택을 더한다([공통 규칙](#범위와-순서)·[0단계](#0단계--측정-정비)).
3. **1단계 시간 멈춤 조건 "×1.05" 는 잡음보다 작다** — 같은 코드가 세션 사이 ×1.09(enwiki `r5-final` 168.9 → `r55-base` 184.9). 다른 세션의 값과 비교하지 않고 ⑦ 방식(같은 세션 번갈아)으로만 판정.
4. **4a 의 호버·포커스 경로 목록이 낡았다.** 경로를 쓰는 제품 코드는 약 27곳(`state/mod.rs` 11·`state/frame.rs` 7·`style/mod.rs` 4·`state/pointer.rs` 2·`state/events.rs`·`view/{hit,mod}.rs` 각 1) + 테스트 16곳(`tests/main_tests/chrome.rs` 14 등). 5.5차 Q3(`state/pointer.rs` `hover_held_by_wheel` — 휠 동안 지난 프레임의 hover 를 붙잡음)과 뷰 캐시 키(`state/frame.rs` 157–158 `hover_path`·`focus_path`)를 같이 옮겨야 한다.
5. **naver 렉 문단**의 "엔진 퇴보의 근거는 없다"는 5.5차 6단계가 뒤집었다 — 코퍼스 `style_layout_ms` 는 한 번 그리기라 프레임마다의 렉을 못 봤다. 문단을 고치고 3단계에 프레임 재생 타이핑을 참고 측정으로 넣었다.
6. **3a·3b 의 근거에 5.5차 프로파일**(H1·H4)을 붙였다 — 과녁이 맞다는 확인.
7. **5.5차에서 넘어온 것**을 공통 규칙에 적었다(큰 파일 둘 나누기, 사용자 결정 대기 둘).
8. 작은 것: `assigned_slot` 은 우리 스텁이 아니라 `selectors::Element` 의 기본 구현(`None`) — 덮어쓴다. 캐시 변수 이름은 5.5차 0단계에서 확인 끝(`MB_NET_CACHE`·`MB_NET_CACHE_OFFLINE` 둘).

---

## 출발점 (`r5-final`)

### ① 의 남은 여섯 — 진단 결과

| 사이트 | 누락 | 원인(2026-12-05 진단) | 고치는 것 | 6차 자리 |
|---|---|---|---|---|
| daum | `textbox:검색` · `button:검색` · `link:메일` · `link:뉴스` | 서버 HTML `<body>` 에 마크업이 없다 — 메일·뉴스는 `tillerInitData` JSON, 검색 폼은 Svelte 5 번들(`t1.daumcdn.net/…/index.js`)의 문자열 템플릿(클라이언트 마운트, 수화 아님). 앱이 **마운트 전에 죽는다**. 5차가 본 "tiara `indexOf` page-bug"는 **오분류**: 스택은 `l ← _getReferrer ← … track(tiara) ← EL(index.js) ← index.js 최상위` — 죽는 것은 index.js(클래식 17/18 의 안 끝난 하나)이고 맨 위 프레임이 tiara 라 그쪽으로 잡혔다. 막힘 순서: ① `document.referrer` 없음 ② `iframe.contentWindow` 없음(`postMessage`) ③ Svelte 5 DOM 기본기 — `template.content` 없음, `innerHTML` 이 주석을 버림, `createComment` 없음, 글자 노드 `cloneNode` 없음, `importNode` 없음, 글자를 담은 조각 복제가 던짐, `Node.prototype` 의 `firstChild` 접근자를 조각에 부르면 던짐(우리 조각은 JS 껍데기 — `js/boot/dom_bootstrap.js` `makeFragment`). Svelte 는 주석 앵커(`instanceof Comment`·`.data===""`·`before()`)를 곳곳에 쓴다 | 1단계 전부 | 1단계(+ 분류기 — 0단계 P2) |
| kakaocorp | `textbox:검색어` · `link:채용` · `link:뉴스` | 셋 다 `div.container-doc[style="visibility:hidden"]` 아래. Vue 가 `windowWidth` 를 커밋하면 풀린다. **세 겹**: ① core-js 2.6.12(`_nuxt/de3c3b6.js`)가 `PromiseRejectionEvent` 가 없어 자기 Promise 로 바꾸고, 그 Promise 는 `MutationObserver`(`characterData`)로 콜백을 예약하는데 **우리 `MutationObserver` 는 아무 일도 안 하는 껍데기**(`js/boot/dom_globals_boot.js` 200–213) → `.then` 이 영원히 안 돈다 → Nuxt `createApp` 이 첫 `await` 에서 멈춤(에러 0 — 그래서 콘솔이 조용했다). 5차 추측("동적 스크립트")은 틀렸다. ② `el.style` 프록시(`js/boot/dom_bootstrap.js` 518–554 `makeStyle`)에 `has` 트랩이 없어 `'visibility' in el.style` 이 거짓 → Vue 2 가 `style="undefined: hidden"` 을 쓴다(실제 Vue 2.7.16 으로 확인) → 서버가 넣은 숨김이 안 풀린다. ③ `window.innerWidth`/`innerHeight` 없음 → 너비 분기가 모두 틀린 쪽. **그리고 캐시 공백**: ①을 모의로 풀면 `ChunkLoadError` — 라우트 `/` 가 요구하는 청크 `d8fba5e.js`·`40bfd0a.js` 가 녹화에 없다(녹화 때도 같은 자리에서 멈췄으므로) | 1c(`has`·`innerWidth`) · 2a(MO — D3) · 2d 보충(D1) | 1·2단계 |
| hani | `link:경제` | React #418 ×9·#425·#423 — 수화 실패 뒤 클라이언트 렌더. **주석 가설은 기각**: 캐시 HTML 에 `<!--` 가 0개(Suspense·글자 구분 표시 없음) | 2c 조사(시간 상한) | 2단계 |
| velog | `button:로그인` | 수화 포기 뒤 React 19 호스트 싱글턴 획득의 `removeAttributeNode` 없음(5차 "안 쓰기"). 캐시 HTML 주석 0 — 주석 가설 기각 | 1c `removeAttributeNode`(D7) · 2c 조사 | 1·2단계 |
| enwiki | `link:main page` | 동적 `load.php` 2 가 5차 보충 때 **429** — 캐시가 비어 잴 수 없음 | 2d 보충(D1) | 2단계 |
| naver | `button:검색` · `link:메일` · `link:카페` · `link:뉴스` | 본문 모듈이 `pm.naver.net`·`pm.pstatic.net` 에 있고 robots `Disallow: /` → **녹화 불가** | 측정 정책(D2) | — |

- 겹이 더 없으면 1·2단계로 daum·kakaocorp·velog·enwiki 넷이 풀려 ① 은 6 → 2(naver·hani)다. daum 은 3겹 뒤가 확인 안 됐고(주석 파싱은 페이지 JS 로 흉내 낼 수 없어 진단이 거기서 멈춤), kakaocorp 는 마운트 뒤(`$ua.browser()`·XHR·캐러셀)를 못 봤다 — 양파가 남아 있을 수 있다.

### 새로 확인된 공백 (코드 확인)

| 공백 | 지금 | 위치 |
|---|---|---|
| 노드 종류 | `NodeType` 은 `Element`·`Text` 뿐. 파서가 주석을 버린다. `<template>` 의 내용(rcdom `template_contents`)을 안 걷는다 | `mb-dom/src/dom.rs` 35, `mb-dom/src/html.rs` 256 `create_node` |
| `DocumentFragment` | JS 껍데기 — 아레나 노드가 아님. `Node.prototype` 접근자·`before`/`append` 가 조각에서 안 됨 | `js/boot/dom_bootstrap.js` `makeFragment` 563–604 · 펼치기 143–173, `_isFragment` 사용처 `js/boot/custom_elements_boot.js` 149·`js/boot/insertion_boot.js` 73·`js/boot/platform_boot.js` 272·`js/boot/dom_api_boot.js` 269·683 |
| `innerHTML` | 템플릿에도 자식으로 넣음, 늘 `<body>` 문맥 파싱, 직렬화에 주석·템플릿 내용 분기 없음. 옛 자식은 묘비(떼어 내지 않음) | `js/element.rs` 168–218·194–208·1119–1146, `html.rs` 120–131 |
| 문서 API | `createComment`·`importNode`·`template.content`·글자 노드 `cloneNode` 없음. `document.referrer`·`document.compatMode` 없음. `outerHTML`·`innerText` 도 없음(6차 범위 밖) | `js/` 전체에 정의 없음(검색 0) |
| 창 크기 | `window.innerWidth`/`innerHeight`/`outerWidth`/`outerHeight` 없음(`matchMedia` 는 뷰포트를 안다) | `js/boot/dom_globals_boot.js`(창 전역 — `matchMedia` 는 `js/boot/platform_boot.js`) |
| `iframe.contentWindow` | 없음 | `js/boot/dom_bootstrap.js`(요소 원형) |
| `MutationObserver` | 생성자·`observe`·`disconnect` 가 아무 일도 안 함(`typeof` 검사를 통과시키려는 껍데기) | `js/boot/dom_globals_boot.js` 200–213 |
| `el.style` 프록시 | `get`/`set` 만 — `has`·`ownKeys` 없음 | `js/boot/dom_bootstrap.js` 518–554 |
| 선택자 부모 | `parent_element` 가 요소 아닌 부모도 돌려줌(지금은 부모가 늘 요소라 문제없음) | `dom_select.rs` 112–114 |
| CSS 카운터 | `counter()`/`counters()` 는 이름·스타일·구분자를 버린 빈 `ContentItem::Counter`, `counter-*` 는 `ValueKind::Other`. 생성 콘텐츠는 자식 다음(후위)에 `::before`·`::after` 한꺼번에 | `css/content.rs` 137, `css/properties.rs` 396, `style/mod.rs` 439–535 |
| 목록 | `list-item` 은 블록(`taffy_bridge.rs` 124), `<li>` 에 UA `display: list-item` 없음, `::marker` 는 파싱만(`selector.rs` 205), `list-style`·`list-style-type` 은 `ValueKind::Other`(518–524 — 축약 펼치기 없음) | |
| 레이아웃 복사 | 생성 상자가 **하나라도** 있으면 스타일 트리 전체를 깊이 복사 — 5차 enwiki 시간 퇴보의 82% | `layout/box_tree.rs` 118 `needs_copy` |
| 요소 캐스케이드 Bloom | 조상 필터는 걷기에서 유지되지만 요소 캐스케이드는 `None`. 의사 요소 경로는 넘기지만 후보마다 `AncestorHashes` 를 다시 만든다 | `style/cascade.rs` 47·106·331 |
| 에러 귀속 | 잡히지 않은 에러를 **맨 위 프레임의 URL** 로 귀속(daum 오분류) | `examples/compat_support/classify.rs`, `error_location` |
| 받기 시간 제한 | 엔진·보충 모두 공유 에이전트, 시간 제한 없음 — 보충은 5차 3e 에서 11.5분 대기, 엔진은 멈춘 서버가 라이브 탐색을 얼린다(JS 안에서 막고 받음) | `mb-page/src/net.rs` 461 `build_agent`, `scripts/compat-corpus.sh` 450 |
| 노드 수 상한 | 없음(`MAX_DOM_DEPTH` 만) | `dom.rs` 73 |
| 마이크로태스크 상한 | 없음(`drain_microtasks` 는 큐가 빌 때까지, 인터럽트 처리기 없음) | `js/exec.rs` 274–287 |

### 시간 — 5차 enwiki 퇴보의 원인 (카운터/Bloom 진단)

"레이아웃" = `style_layout_ms − style_ms`, 각 열은 5회 최솟값의 라벨 평균.

| 사이트 | 스타일 몫 | 4a 전(라벨 3개) 스타일 / 레이아웃 | 4a 뒤(라벨 5개) 스타일 / 레이아웃 | 증가 중 레이아웃 몫 |
|---|---|---|---|---|
| enwiki | 53% | 87.9 / 69.8 | 90.5 (+3%) / 81.5 (+17%) | **82%** |
| github | 66% | 183.9 / 85.0 | 185.0 / 95.9 | 91% |
| yna | 77% | 234.5 / 66.2 | 253.0 / 76.2 | 35%(yna 는 스타일 +18.5 가 큼) |

- 코퍼스 합: `r5-load-sup2` → `r5-final` 에서 스타일 +43.3ms, 레이아웃 +90.6ms.
- **5차가 적은 대비책(Bloom 필터)은 과녁이 빗나갔다** — Bloom 은 스타일만 줄인다(enwiki 의 53%). 레이아웃 전체 복사를 피하는 것이 직접적인 해결이다(3a).

### naver 라이브 로그 (2026-12-05 사용자 실행)

사용자가 `cargo run --release --bin mb-shell -- https://www.naver.com` 으로 띄워 검색까지 한 터미널 출력. **코퍼스 밖**(라이브·`search.naver.com` 포함)이라 판정에 쓰지 않고 후보 근거로만 적는다. 검색 결과 쪽은 우리가 받지 않는 페이지라(robots·윤리 규칙) 재현하지 않는다.

| 줄 | 뜻 | 6차 자리 |
|---|---|---|
| `not a function (near "document.createComment")`(splugin) → `_CHARSET` of undefined | DOM 기본 API 없음 → 2차 에러 | 1a |
| KaTeX "doesn't work in quirks mode" | `document.compatMode` 없음(`undefined` ≠ `"CSS1Compat"`) | 1c |
| `FormData`·`Blob is not defined`(nlog·nlog2, 타이머로 반복) | 로그 전송 스크립트 | D10 — 뺀다 |
| `versionSearch` of undefined(nx-pc) | 브라우저 판별이 우리 UA/`navigator` 를 못 알아봄(추정) | 기록만 — 코퍼스에 없음 |
| `cannot set property 'data' of null`(검색 결과 인라인) · "Element to connect input does not exist"(button-scroller) | 찾는 요소 없음 — 위의 연쇄일 수 있음 | 기록만 |

같은 날 사용자가 셸이 "렉이 심하다"고 했다. 그 시각 조사 에이전트 넷의 `rustc` 가 CPU 약 560%(1분 load 13)를 쓰고 있었고, 오프라인 naver `style_layout_ms` 는 `r5-base` 2.8 → `r5-final` 3.1ms 로 거의 그대로였다. **그러나 그 값은 페이지를 한 번 그리는 시간이라 프레임마다의 렉을 못 본다** — 5.5차 6단계가 창 없는 프레임 재생(`crates/mb-shell/examples/frame_replay.rs`)으로 진짜 원인 셋을 찾았다([compat-round5.5.md](compat-round5.5.md#결과-2026-12-06-4)): (1) 타이핑마다 값이 바뀌어 문서 `revision` → 스타일·레이아웃 전체 + 창 전체 래스터(enwiki 한 타 226 ms), (2) 휠마다 포인터 아래 요소가 바뀌어 hover 로 전체 다시 계산(enwiki 입력 사이 프레임 171 ms), (3) 스크롤마다 창 전체 래스터(약 45 ms). 5.5차 Q3(휠 동안 hover 붙잡기)·Q4′(글자 손상 범위)가 (2)와 (1)의 래스터 몫을 없앴다(171 → 0.1 ms, 한 타 226 → 186 ms). 남은 한 타 약 185 ms = 레이아웃 약 117(`taffy::compute_layout` 94) + 스타일 약 43 — 3a·3b 가 일부 줄이고, 본체(부분 다시 스타일·레이아웃)와 (3)(스크롤 블릿)은 7차 후보. 그리고 **시간 측정은 다른 빌드가 돌 때 하지 않는다**(공통 규칙에 더함).

### 지표의 지금 값 (`r5-final`)

| 지표 | 값 |
|---|---|
| 견고성 | panic/timeout/nav-fail 0/0/0 · `[mb-budget]` 0 · 퍼저 3만 0 |
| ① 기대 컨트롤 누락 | 6/20 |
| ②′ ours(5b 열) | hidden 0 · clipped 55(참고) · offscreen_x 1 · intercepted 도구 67(apple 11 사람 판정 뒤 56) |
| ②s | 3/3 |
| ③ | 클래식 257/268 (95.9%) · 모듈 8/19 · 동적 45/75 |
| ④ 첫·어느 줄 | 0 · 1(apple `ResizeObserver`) — D10 제외분 포함 2 · 3(mdn·docsrs `attachShadow`) |
| ⑤ | `compat5` 12/12 |
| 시간 | `style_layout_ms` enwiki 168.9 · github 278.4 · yna 325.9(기준이던 `r5-load-sup2` enwiki 150.3) |

---

## 결정 (사용자 — 2026-12-05)

각 결정은 선택지 → **권고** → 이유 → **결정** 순서다. 사용자가 2026-12-05 에 D1–D11 을 모두 권고안대로 정했다("권고대로" — D1 의 설명형 UA 에 저장소 주소가 들어가는 것 포함). 선택지와 이유는 나중에 다시 볼 수 있게 남겨 둔다.

### D1. 코퍼스 캐시 — 표적 보충과 UA

막힌 캐시가 셋이다: kakaocorp 청크 2(녹화 때 엔진이 멈춰 요청한 적 없음), enwiki `load.php` 2(5차 보충 때 429), naver 모듈(robots 차단 — D2). 그리고 1·2단계가 깨울 앱(daum Svelte·kakaocorp Nuxt)은 새 요청을 낳는다.

| 선택지 | 내용 | 득 | 실 |
|---|---|---|---|
| **A (권고)** | 동결 유지 + **2단계 끝 표적 보충 한 번**(5차 D1 의 N6 규칙 그대로 — css·js·font·img 는 호스트 무관, 그 밖은 문서와 같은 호스트만, 비콘 제외). 429 면 `Retry-After`(없으면 60초) 뒤 **한 번만** 다시 | 5차 `r5-final` 과 바로 비교. 방문은 미스 목록뿐 | 다른 날의 하위 리소스가 섞임(kakaocorp 청크는 11-26 문서의 해시라 이미 없을 수 있음 — 404 면 잴 수 없음). 4단계 뒤(Lit 이 깨어난 뒤) 보충은 없음 — mdn 의 `r5-final` 미스는 1 이라 위험 낮음 |
| B | A + kakaocorp **문서까지** 다시 받기(새 해시 짝을 맞춤) | 청크 404 위험 없음 | kakaocorp 만 새 문서 — 5차 비교가 그 사이트에서 끊김 |
| C | 보충 없음 | 방문 0 | kakaocorp·enwiki 를 다시 잴 수 없음 — 1·2단계 효과가 `ok*` 에 가려짐 |

**UA(사용자 결정)**: 지금 보충·robots·하위 리소스 요청은 모두 **위장한 데스크톱 Chrome UA**(`Chrome/126`)를 보낸다(`net.rs` 461–475 — 주석은 "브라우저처럼 안 보이면 403 하는 사이트" 때문이라고 적음, `compat-corpus.sh` 46). 5차 D1 의 "식별 토큰 없는 기본 UA"는 이것이었다. 자동 수집(보충)에 위장 UA 를 계속 보낼지가 결정이다.

| UA 선택지 | 내용 | 득 | 실 |
|---|---|---|---|
| 가 | 지금 그대로(위장 Chrome UA) | 녹화 때와 같은 응답 — 비교가 깨지지 않음 | 자동 수집이 사람 브라우저인 척함. 위키미디어 UA 정책(설명형 UA 요구)에 맞지 않음 — 429 의 원인일 수도 |
| **나 (권고)** | 보충 경로만(0단계 P1 의 따로 에이전트) **설명형 UA**: `MiniBrowserCompatSurvey/6 (+https://github.com/Electornic/mini-browser)` — 저장소 주소는 이미 공개, 이메일 없음. 엔진의 하위 리소스 UA 는 그대로 | 정직한 자동 수집 표시, 위키 정책에 맞음 | **프로젝트 주소가 방문 사이트 로그에 남는다**(외부로 프로젝트 정보를 보냄 — 그래서 사용자 결정). 일부 사이트가 다르게 응답할 수 있음(403 이면 그 항목은 `failed` — 위장으로 재시도 안 함) |
| 다 | 설명형이되 주소 없이(`MiniBrowserCompatSurvey/6`) | 프로젝트 정보 안 보냄 | 위키 정책의 "연락처"를 못 맞춤 |

방문 윤리는 5차와 같다: robots.txt 새로 확인, 차단이면 `blocked` 만, GET 만, 순차, 요청 사이 2초, 200 일 때만 덮기. **보충 도구에 시간 제한을 먼저 넣는다**(0단계 P1).

**결정(2026-12-05, 사용자 — "권고대로")**: A — 동결 유지 + 2단계 끝 표적 보충 한 번(N6 규칙), 429 는 `Retry-After`(없으면 60초) 뒤 한 번만 다시. **UA 는 "나"** — 보충 경로만 설명형 UA `MiniBrowserCompatSurvey/6 (+https://github.com/Electornic/mini-browser)`(저장소 주소가 방문 사이트 로그에 남는 것에 사용자 동의, 이메일 없음), 엔진의 하위 리소스 UA 는 그대로. 403 이면 그 항목은 `failed`(위장으로 재시도 안 함).

### D2. naver ① 측정 정책

naver 의 본문 모듈은 robots 가 막아 영영 녹화할 수 없다. 엔진이 고쳐져도 캐시로는 확인 불가.

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | 분모 20 그대로, naver 는 "측정 공백"으로 계속 누락에 센다. 판정표에 "잴 수 있는 사이트 기준"(분모 19)을 **참고 열**로 나란히 |
| 나 | ① 분모에서 naver 를 빼 19로(5차 D11 같은 정의 변경) |
| 다 | 손으로 만든 대체 고정물(저장소에 실사이트 본문을 넣을 수 없으므로 합성) — 같은 코드가 아니라 근거가 약함 |

권고 이유: 목표를 바꾸지 않는다는 규칙을 지키면서도, naver 가 엔진 탓이 아님을 표에서 읽을 수 있다. ≤3 은 naver·hani 를 남겨도 맞출 수 있다.

**결정(2026-12-05, 사용자 — "권고대로")**: 가 — 분모 20 그대로, naver 는 "측정 공백"으로 누락에 셈, 분모 19 기준은 참고 열.

### D3. `MutationObserver`

| 선택지 | 내용 | 득 | 실 |
|---|---|---|---|
| **A (권고)** | 진짜 `MutationObserver`: `childList`·`attributes`(+`attributeFilter`·`attributeOldValue`)·`characterData`(+`OldValue`)·`subtree`, 기록은 마이크로태스크로 전달, `takeRecords`·`disconnect`. 훅은 **콘텐츠 속성 API 층**과 트리 변경 API(리뷰 4) | kakaocorp 1겹을 **제대로** 풂. 번들된 core-js Promise·ResizeObserver/IntersectionObserver 폴리필의 바탕(MO 폴백이 있는 번들 11 — daum·hani·d2·bbc·naver·Kakao SDK 등) | 4일. 지금까지 조용히 멈춰 있던 앱들이 깨어나 요소 diff 가 클 수 있음 |
| B | `PromiseRejectionEvent` 생성자만 정의 — core-js 가 내장 Promise 를 쓰게 | 수십 줄로 kakaocorp 1겹이 풀림(진단 확인) | `unhandledrejection` 을 안 쏘면 **가짜 기능**(AGENTS.md: 기능 검사를 속이는 표면은 넣지 않는다). MO 를 기대하는 다른 코드는 그대로 조용히 멈춤 |
| C | MO 껍데기를 **없앤다**(`typeof MutationObserver === 'undefined'`) | 껍데기 자체가 기능 검사를 속이는 표면이다 — 없으면 core-js 는 내장 `Promise.resolve` 길로 감. 0.5일 | 껍데기를 넣은 이유(무조건 `new MutationObserver` 하는 코드의 `ReferenceError`)가 돌아온다 — 그런 코드가 코퍼스에 몇인지 0단계에 셈. 폴리필이 MO 를 요구하는 기능은 계속 없음 |

- A 를 고르면 `PromiseRejectionEvent` 는 정의하지 않는다(`unhandledrejection` 모델이 생길 때 함께). 전달 상한은 D11.
- 권고 이유: C 는 정직하지만 MO 를 진짜로 쓰는 코드(폴리필·프레임워크의 DOM 감시)가 여전히 멈춘다. A 는 C 의 정직함을 유지하면서(진짜 기능이므로) 폴백 번들 11 곳의 길을 연다.

**결정(2026-12-05, 사용자 — "권고대로")**: A — 진짜 `MutationObserver`(훅은 트리 변경 API·콘텐츠 속성 API 층), `PromiseRejectionEvent` 는 정의하지 않음.

### D4. DOM 기초의 범위

| 선택지 | 내용 | 노력 |
|---|---|---|
| **A (권고)** | 주석을 아레나 노드로 + **`DocumentFragment` 를 아레나 노드로**(JS 껍데기 대체) + `template.content` 는 진짜 조각(템플릿 `innerHTML` 이 내용을 읽고 씀, 템플릿 문맥 파싱) + `importNode`·`cloneNode`(글자·주석·조각) + `createComment`·`Comment` 래퍼·`data` + TreeWalker `SHOW_COMMENT` | 6일(1a 2.5 · 1b 3.5) |
| B | 주석 노드 + `template.content` 만, 조각은 JS 껍데기 유지 | 3.5일 — 하지만 daum(Svelte 5 는 `Node.prototype` 의 `firstChild` 접근자를 조각에 부름)이 안 풀린다. `ShadowRoot` 도 조각 위에 서므로 4단계에서 다시 함 |

권고 이유: daum 의 3겹이 조각=엔진 노드를 요구하고, `ShadowRoot` 가 `DocumentFragment` 를 잇는다 — 한 번에 바르게.

**주석이 바꾸는 것**: `childNodes`·`firstChild`·`nextSibling` 에 주석이 나타난다(명세대로 — 페이지 스크립트 동작이 바뀜). 스타일·레이아웃·관찰·`textContent`(요소)·`:empty`·`:nth-*`·`children` 은 주석을 무시해야 한다.

**결정(2026-12-05, 사용자 — "권고대로")**: A — 주석·`DocumentFragment` 를 아레나 노드로, `template.content`(+ 템플릿 `innerHTML`)·`importNode`·`cloneNode`·`createComment`·`SHOW_COMMENT`.

### D5. Shadow DOM 을 6차에 넣을까 (범위)

수요(오프라인 셈): **사실상 mdn 하나** — 선언형 shadow root(DSD) 23개(모두 `open`, 일부 중첩), `<slot` 26, `:host` 27, `::part` 2, Lit 3 + `litElementHydrateSupport`. 지금 DSD 내용을 버려서 **mdn 컨트롤 약 13개가 에이전트에게 안 보인다**(버튼 10 — 검색 ×2·사이드바 토글·`mdn-button` ×4·피드백·필터 지우기, 링크 1, "Filter sidebar" 입력칸, 테마 스위치). docsrs 는 모바일 전용 상단 바 하나(`attachShadow` 에서 던짐) + `:host,:root` 규칙 3 버림. 다른 사이트 0(daum Lit 2 는 앱이 거기까지 못 감, google·github 는 가벼운 사용). `compat-sites.tsv` 의 기대 컨트롤은 shadow 안에 없다 — 다만 mdn `button:html` 이 **슬롯된** light DOM 이라 슬롯을 틀리면 ① 이 깨진다. 코퍼스의 닫힌 root 는 0.

| 선택지 | 내용 | 노력(1단계 뒤) | 한계 |
|---|---|---|---|
| 빼기(→ 7차) | 1단계 기초만 6차에 | 0 | mdn 13 그대로 안 보임. 세 번째 미룸 |
| C | DSD 만: 파싱 → open root·slot·범위 `<style>`·평탄 트리 스타일/레이아웃/관찰·`:host`/`::slotted`/`::part`. JS 없음 | 약 8일 | mdn 13 이 **보이지만 눌러도 안 됨**(Lit 이 여전히 던짐) — 에이전트를 속이는 상태 |
| **A (권고)** | C + JS: `attachShadow`/`shadowRoot`/`host`/`mode`, `ShadowRoot` 아레나 노드, `assignedNodes`/`assignedSlot`/`slotchange`, 이벤트 다시 겨누기(`composed`·`composedPath()`), `getRootNode`, `:defined` 명세대로 | 약 14일 | 생성자 시트(`adoptedStyleSheets`)는 뺌 — Lit 은 `<style>` 폴백으로 잘 돈다 |
| B | A + `adoptedStyleSheets`/생성자 `CSSStyleSheet` 교체 | +2일 | 전부 아니면 전무(AGENTS.md 함정 — 하나만 있으면 Lit 이 폴백을 버림). 코퍼스 수요 없음 |

권고 이유: 두 번 미뤘고, 1단계가 선행 조건을 깔고 나면 가장 큰 남은 "에이전트에게 안 보이는 것"이다. C 는 보이기만 하고 안 눌리는 상태를 만들어 지표상 진전처럼 보이지만 에이전트에게는 퇴보일 수 있어 권하지 않는다. 일정이 부담이면 "빼기"가 C 보다 낫다.

**하위 결정 — 닫힌 root(A·B 일 때)**:

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | 닫힘을 **열림처럼**(근사 — `mode` 는 `"closed"` 를 돌려주되 `host.shadowRoot` 도 root 를 줌). 문서·`AGENTS.md` 에 근사로 적음 |
| 나 | 진짜 닫힘 — 다리 전역 140개 중 지금 지워지는 39개 말고도 페이지가 `NodeId` 를 감쌀 수 있는 길을 막아야 함. Rust 가 이름으로 부르는 전역(`__mb_dispatch_chain`·`__mb_run_timers`·`__mb_run_raf` …)은 숨은 이름 표로 옮김 — +3–4일 |

코퍼스 수요 0 이고, 관찰은 어느 쪽이든 닫힌 root 의 그려진 내용을 보여 준다(접근성 트리처럼).

- **`:defined`**: 5차 "항상 참 유지"(N5) — A 면 명세대로(정의 전 거짓). 코퍼스에 `:not(:defined)` 숨김 규칙 0 이라 싸다(5차 N5 의 `나 → 가` 다시 셈).

**결정(2026-12-05, 사용자 — "권고대로")**: A — Shadow DOM(JS 포함, `adoptedStyleSheets` 제외)을 6차 4단계에. 닫힌 root 는 **가**(열림처럼 — 근사로 문서·`AGENTS.md` 에 적음). `:defined` 는 명세대로.

### D6. CSS 카운터·목록의 범위

수요: enwiki 되돌아가기 6(`::before{content:counter(mw-references,var(--cite-counter-style)) …}`, DOM 숫자는 `display:none`), yna·korea-kr 링크 안 순위 번호(`.tit-news:before{content:counter(number01)}` — Chrome 은 이름에 넣음), enwiki 참고문헌 번호(`ol.references` 약 144 — 마커라 지금 에이전트에게 안 보임). `counter-set`·`counters()` 는 0, `@counter-style` 은 enwiki 3·kowiki 1(가나다).

| 선택지 | 내용 | 노력 |
|---|---|---|
| **A (권고)** | 카운터 값(`counter-reset`/`-increment`/`-set`, CSS Lists 3 범위 — 부모·앞 형제에서 이음, `counters()` 결합) + 카운터 스타일(decimal·alpha·roman·greek·disc/circle/square, 모르는 이름·`@counter-style` 은 decimal) + **목록 항목**: UA `li{display:list-item}`·`ol,ul{counter-reset:list-item}`, `list-style`/`list-style-type` 축약 파싱·UA 기본값(`ul` disc·`ol` decimal), `start`·`reversed`·`li[value]`, `display:none` 은 안 셈 + **마커 글은 관찰에만**(그리지 않음, `list-style-type: none` 이면 없음) | 5일 |
| B | A + 마커 상자 그리기(`::marker`·`list-style-position`) | +2–3일. 거의 모든 목록에 의사 상자 |
| C | 카운터 값만(목록·마커 없음) | 3일 — enwiki 6·순위 번호는 풀림, 참고문헌 번호는 안 보임 |

- 마커 글은 `li` 의 관찰 글 앞에 붙는다 — `li` 안 링크의 **이름은 바뀌지 않는다**(마커는 `li` 의 것, 링크 자손이 아님). 요소 키가 흔들리지 않게 3c 테스트로 고정.
- enwiki 이름은 `content` 가 `var()` 라 선언 경로로는 못 본다 — **계산된 상자 내용**에서 이름을 얻는다(4a 의 이름 경로 확장).

권고 이유: 에이전트 지표(이름·관찰)에 닿는 것은 값과 마커 글이다. 다만 `list-style: none` 을 모르면 내비 목록마다 "•" 가 생겨 관찰이 넘치므로 축약 파서까지가 한 묶음이다. 사람이 보는 마커 그리기는 7차.

**결정(2026-12-05, 사용자 — "권고대로")**: A — 카운터 값 + 카운터 스타일 + 목록 항목(`list-style` 축약·UA 기본값) + 마커 글은 관찰에만(그리지 않음).

### D7. 작은 API — 표 밖 예산

5차 규칙: 단계당 표 밖 API 예산. 6차는 진단이 정한 것을 **표 안**(이 문서)에 미리 적는다.

| API | 근거 | 권고 |
|---|---|---|
| `document.referrer` | daum 1겹 | 넣음(1c) — `""`(이동 출처를 기억하지 않는 지금은 늘 "no referrer" 와 같음) |
| `document.compatMode` | naver 라이브 KaTeX | 넣음(1c) — **상수 `"CSS1Compat"`**: 엔진은 quirks 를 흉내 내지 않고 늘 표준 모드로 캐스케이드·레이아웃하므로 그게 사실이다 |
| `innerWidth`/`innerHeight`/`outerWidth`/`outerHeight` | kakaocorp 3겹 | 넣음(1c) — `matchMedia` 뷰포트 재사용 |
| `iframe.contentWindow` | daum 2겹 | **최소**(iframe 프로토타입): 연결된 iframe 이면 `postMessage` 가 아무 일도 안 하는 객체, 아니면 `null`. 근사로 표시. `speechSynthesis` 를 거절한 것과의 차이: Chrome 에서도 다른 출처 iframe 으로의 `postMessage` 는 보내는 쪽이 전달을 관찰할 수 없다(보내고 끝) — 관찰 가능한 동작을 속이지 않는다. `speechSynthesis.speak` 는 소리·이벤트가 기대되는 능력을 거짓으로 알린다 |
| `el.style` `has`/`ownKeys` | kakaocorp 2겹, Vue 2 전체 | 넣음(1c) — camelCase → kebab 변환 뒤 **엔진이 아는 속성 이름**(`css/properties.rs` 표)에만 참. 사용자 지정 `--*` 는 거짓(Chrome 과 같음) |
| `removeAttributeNode` | velog(5차 "안 쓰기") | **다시 묻는다** — 5차에 뺀 이유는 표 밖 예산이었다. `Attr`/`makeAttr` 가 이미 있어(`js/boot/dom_api_boot.js` 193) 작다. 실제로 지우고 `attributes` 가 살아 있는 길이여야 한다(React 19 `while (attrs.length) removeAttributeNode(attrs[0])` — 아니면 무한 고리). 권고: 넣음 |
| `ResizeObserver` | ④ apple 어느 줄, 참조 105(15 호스트) | 넣음(2b) |
| `speechSynthesis` | korea-kr 최상위 1(5차 "안 넣음") | 넣지 않음 — 위 이유 |

표 밖 예산(이 표에 없는 새 API)은 단계당 2.

**결정(2026-12-05, 사용자 — "권고대로")**: 표 그대로 — `referrer`·`compatMode`(상수)·창 크기·최소 `contentWindow`·`style` `has`/`ownKeys`·`removeAttributeNode`(다시 넣음)·`ResizeObserver` 넣음, `speechSynthesis` 안 넣음. 표 밖 예산 단계당 2.

**2단계가 쓴 표 밖 — 2/2**(양파 1겹, [기록](#2단계-양파-기록)): `fetch` 응답 `headers`(velog — 읽기 전용, 전역 `Headers` 생성자는 안 넣음) · `HTMLElement.prototype.focus`/`blur`(daum — 활성화 큐로 엔진 포커스를 옮김, 이벤트는 호출 뒤).

**4단계가 쓴 표 밖 — 2/2**(mdn 양파 1겹, [결과](#결과-4단계-2026-12-06)): `Element.getAttributeNames`/`hasAttributes`(Lit 템플릿 준비) · `CharacterData.previousElementSibling`/`nextElementSibling`(Lit 수화 — `<!--lit-node N-->` 표식 다음 요소). 다음 겹 `HTMLInputElement.select()` 는 한도라 안 넣음.

### D8. 측정 변경 넷 (0단계)

| 변경 | 내용 | 권고 |
|---|---|---|
| P1 보충 도구 시간 제한 | 보충 경로에 따로 에이전트(`timeout_global` 30초, UA 는 D1) + `refetch_list_file` 에 감시(macOS 에 `timeout` 없음 — 자식마다 시간 넘으면 죽임) | 넣음 |
| P2 에러 귀속 | 잡히지 않은 에러를 **실행 중인 스크립트**(콜백이면 등록한 스크립트)로 귀속. 콘솔 줄 꼴은 **바꾸지 않는다**(관찰 `console:` 블록·`classify.rs` `message_of` 가 쓰므로) — probe 전용 곁 통로(런타임이 귀속 목록을 들고 probe 가 읽음). 새 열 `js_first_err6`·`js_first_err6_src`, 옛 열 동결 | 넣음 — daum 오분류가 다시 안 생기게 |
| P3 `pointer-events:none` 빈틈 | `ReachContext::classify`(`reach.rs` 564)가 히트 상자만 본다 — 대상 **자신의 계산값**이 `pointer-events:none` 이면 browser-too. 계산값은 상속되므로 "조상이 `none`, 대상이 `auto` 로 되돌림"은 ours 그대로(테스트로 고정). 새 열 `obs_u_intercepted6` | 넣음 — 5차 apple 11 사람 판정이 도구 값이 됨 |
| P5 ⑥ 측정 | mdn shadow 컨트롤 13 을 **동결 목록**(`scripts/compat-shadow-mdn.tsv` — 역할 + 이름, ① 의 tsv 와 같은 꼴)으로. probe 가 각 항목에 대해 (i) 관찰에 있는가 (ii) 클릭 경로로 닿는가(②′ 와 같은 `reach`) (iii) 반응하는가 — 클릭 뒤 settle 에서 **DOM 변경 기록이 1 이상이거나 이동 요청이 생김**(Lit 이 렌더하면 속성·자식이 바뀜). 새 열 `shadow_ctl_found`·`_reached`·`_reacts` | D5 가 A·C 일 때만 |

**결정(2026-12-05, 사용자 — "권고대로")**: P1·P2(곁 통로 — 콘솔 줄 꼴 불변)·P3·P5 모두 넣음.

### D9. 목표 수준

5차 D9 의 틀을 잇는다: ①②s⑤⑥ 의 기준 라벨은 0단계 끝 `r6-base`(0단계 probe 커밋으로 5.5차 끝 `2f87f46` 엔진), ③④·②′ 구성 요소는 보충 뒤 옛 엔진 `r6-base-sup`. 판정은 `r6-final`. 못 맞추면 조정 없이 "못 맞춤". crates.io 는 ①②③④ 합계에서 뺀다.

| 지표 | 정의 | `r5-final` | 권고 목표 |
|---|---|---|---|
| 견고성 | panic/timeout/nav-fail · `[mb-budget]` · 퍼저 3만 · **새 상한(D11) 걸림 0** | 0 · 0 · 0 | 그대로 0 |
| ① 기대 컨트롤 누락 | 분모 20(D2 가 면 참고 열 19) | 6/20 | **≤3** |
| ②′ ours(6 열 — D8 P3) | hidden · offscreen_x · intercepted | 0 · 1 · 67(5b 도구 열) → `r6-p0` 6 열 **46**(사용자 확정) | hidden 0 유지 · offscreen_x ≤1 · intercepted ≤ `r6-base-sup` |
| ②s 스크롤 도달 | 5차 정의 | 3/3 | ≥95% |
| ③ 스크립트 완주 | 5차 네 열 | 257/268 · 8/19 · 45/75 | 클래식 비율 떨어지지 않음 · 모듈·동적 완주 수 상승 |
| ④ missing-api | 새 목록(0단계 P4). D10 이 뺀 것은 따로 | 0 · 1 | 첫 **≤1** · 어느 줄 **≤3** |
| ⑤ 행동 시험 | 골든 `compat6`(0단계 G) — **D5·D6 결정으로 범위 밖이 된 항목은 분모에서 뺀다**(#11·#12 는 D5 A·B, #10 의 마커 단언은 D6 A·B) | — | **전부 통과**(권고 결정이면 12/12) |
| ⑥ mdn shadow 컨트롤(새 — D8 P5) | 동결 목록 ~~13~~ **9** 중 관찰·닿음·반응 | 0/9(`r6-base`) | D5 A: 반응 ~~≥11/13~~ **≥8/9** · C: 관찰·닿음만 참고 · 빼기: 없음 |
| ⑦ 시간(새) | `style_layout_ms` 5회 최솟값. **같은 세션에서 옛 엔진과 번갈아** 잰다(엔진 A 5회 → B 5회 → A 5회 → B 5회, 각 엔진 10회 최솟값), 다른 빌드·probe 가 안 돌 때. 같은 캐시(보충 뒤) | enwiki 168.9(기준 150.3) | **enwiki: 3단계 끝 엔진 ≤ 3단계(5차) 끝 엔진(`fdb3b3a` — 4a 전) × 1.05**(같은 세션 — 5차 퇴보 되돌림, 참고 절대값 약 158ms) · 그 밖 사이트: `r6-final` ≤ 5.5차 끝 `2f87f46` × 1.10(같은 세션, 같은 캐시 — 깨어난 앱으로 DOM 이 커진 사이트는 판정에서 빼고 따로 적음) |

- **④ 의 새 목록**(0단계 P4): 이름 행 `createComment`·`importNode`·`removeAttributeNode`·`ResizeObserver`·`attachShadow`(D5 A·B 면 D10 제외 해제). 속성 행(`kind=prop`)은 **흔한 이름이 아닌 것만** — `compatMode`·`innerWidth`·`innerHeight`·`contentWindow`. `content`·`referrer` 는 `x.content.y` 같은 페이지 자료 오류를 missing-api 로 잘못 세므로 속성 행에 넣지 않고, `near` 가 `document.referrer.`·`.content.firstChild` 처럼 수신자가 분명한 줄만 **사람이 판정**.

권고 이유: ① 은 1·2단계로 6 → 2 가 진단상 가능하나 양파가 남아 ≤3 을 넘게 잡지 않는다. ⑥ 은 A 가 "보이고 눌린다"를 약속하는 범위라 그것을 잰다. ⑦ 은 5차 못 맞춤을 이번엔 목표로 걸되, 5차가 겪은 실행 간 흔들림(×1.124–1.163)을 같은 세션 번갈아 재기로 줄인다.

**결정(2026-12-05, 사용자 — "권고대로")**: 위 표의 권고 목표 — 견고성 0(D11 상한 걸림 포함) · ① ≤3 · ②′ hidden 0·offscreen_x ≤1·intercepted ≤ `r6-base-sup` · ②s ≥95% · ③ 클래식 비율 유지 + 모듈·동적 완주 수 상승 · ④ ≤1·≤3 · ⑤ 전부(12/12) · ⑥ 반응 ≥11/13(→ **≥8/9**, 2026-12-06 사용자) · ⑦ enwiki 같은 세션 ×1.05(4a 전 엔진 `fdb3b3a` 대비)·그 밖 ×1.10. 못 맞추면 조정 없이 "못 맞춤". **바뀜(2026-12-06, 사용자 — "권고대로 반영")**: ⑦ 그 밖 사이트의 비교 엔진을 5차 끝 `19798dc` 에서 5.5차 끝 `2f87f46` 으로 — 같은 툴체인(1.100.1)이라 깨끗이 빌드되고 컴파일러·의존성 차이가 안 섞인다([5.5차 뒤 재검토](#55차-뒤-재검토-2026-12-06) 1).

### D10. 6차에서 일부러 뺄 것 (+ 3d 범위)

| 항목 | 권고 | 이유 |
|---|---|---|
| `-webkit-sticky` 키워드 별칭 | **넣는다**(3d) | kakaocorp 9 — 모두 뒤에 `position:sticky` 가 있어 보이는 차이 없음, 버린 선언 수만. 몇 줄 |
| taffy 경계 잎 `width` + `flex-grow` | **넣는다**(3d) | 5차 4c 발견, github 1·korea-kr 1(하한). 상자 폭이 틀림 — 히트·관찰 좌표에 닿음 |
| `transform-origin` | **뺀다** → 7차 | 선언 80(kakaocorp 26·github 17). 적용은 `transform_for`(`display_list.rs` 588) 한 곳이지만 그리기·히트·클립을 같이 움직이고(5차 D10 의 이유 그대로) 에이전트 지표 근거가 없다 |
| IndexedDB | 뺀다 | 참조 33·잡히지 않은 에러 0. 껍데기는 사용을 부르고 진짜 API 는 큼 |
| `FormData`·`Blob`(naver 라이브) | 뺀다 | 로그 전송 스크립트뿐 — 코퍼스 ①·③ 영향 없음 |
| `PromiseRejectionEvent` | 뺀다(D3 A·C) | `unhandledrejection` 모델과 함께 |
| `adoptedStyleSheets` | 뺀다(D5 B 아님) | 전부 아니면 전무, 수요 없음 |
| 마커 상자 그리기 | 뺀다(D6 B 아님) → 7차 | 사람 화면 몫 |
| 의사 요소 `background-image` 미리 받기 | 뺀다 | 규칙 580(naver 412)·URL 100 중 캐시 7 — 넣으면 오프라인 미스만 늘고 에이전트 지표는 안 바뀜 |
| 진짜 `iframe` 창 프록시 | 뺀다 | 최소 `contentWindow` 만(D7) |
| `@counter-style` | 뺀다 — decimal 로 | kowiki 가나다는 숫자로 보임(기록) |
| `outerHTML`·`innerText` | 뺀다 | 다리에 없음(검색 0) — 수요 확인 안 됨, 표 밖 예산으로 |
| 4차·5차 범위 밖 나머지 | 뺀다 | 5차 [범위 밖](compat-round5.md#범위와-순서) 그대로(`subgrid`·여러 배경 층·`scroll-snap`·HTTP 쿠키 …) |

**결정(2026-12-05, 사용자 — "권고대로")**: 표 그대로 — `-webkit-sticky`·taffy 경계 잎 폭은 넣고(3d), 나머지 "뺀다" 행은 7차 이후.

### D11. 견고성 상한 넷 (Robustness 규칙 2·3)

리뷰가 찾은 "없는 상한"들이다. 새 노드 종류·MO 가 무한 고리·메모리 폭주의 새 길을 연다.

| 상한 | 지금 | 권고 |
|---|---|---|
| MO 전달 | 없음 — 자기 대상을 바꾸는 콜백이 마이크로태스크로 전달되면 `drain_microtasks` 가 끝나지 않음 | **체크포인트(마이크로태스크 비우기 한 번)당 MO 전달 100회** — 넘으면 남은 기록 버리고 콘솔 한 줄. 관찰자당 쌓인 기록 10,000(넘으면 오래된 것부터). 그리고 `drain_microtasks` 자체에 **작업 100,000개** 상한(넘으면 큐를 남기고 다음 프레임 — 콘솔 한 줄) |
| 아레나 노드 수 | 없음 | **문서당 노드 200만**(떨어진 조각·템플릿 내용 포함) — 넘으면 새 노드 만들기가 `null`/예외(`QuotaExceededError` 모양) + 콘솔 한 줄. mdn(lit-part 주석 270 + 템플릿 복제)·코퍼스 최대 노드 수를 0단계에 재서 여유 10배 이상인지 확인 |
| `innerHTML =` 옛 자식 | 묘비(죽은 id → `makeNode` 가 `null`) | **떼어 내기**로(`removeChild` 와 같음 — 옛 자식은 살아 있는 떨어진 노드). MO `removedNodes` 가 진짜 노드를 담고, Svelte·Lit 이 잡아 둔 옛 노드 참조도 안전. 메모리는 노드 상한과 문서 회수가 지킴 |
| 엔진 하위 리소스 받기 시간 | 없음 — 동적 스크립트·CSS·모듈은 JS 안에서 막고 받으므로 멈춘 서버가 라이브 탐색을 얼림 | **연결 10초·전체 30초**(엔진 에이전트). 넘으면 그 리소스 실패(`error` 이벤트) + 콘솔 한 줄. 코퍼스는 오프라인이라 영향 없음 — 라이브 안전 |

**결정(2026-12-05, 사용자 — "권고대로")**: 표 그대로 — MO 전달 체크포인트당 100회·관찰자당 기록 10,000·마이크로태스크 작업 100,000 · 노드 200만 · `innerHTML =` 는 떼어 내기 · 엔진 하위 리소스 받기 연결 10초·전체 30초.

---

## 범위와 순서

| 단계 | 내용 | 왜 이 순서 | 노력 |
|---|---|---|---|
| **0** | 측정 정비: P1 보충 시간 제한·UA · P2 에러 귀속(곁 통로) · P3 `pointer-events:none` 열 · P4 ④ 목록 갱신·재분류 · P5 ⑥ 목록·열 · G 골든 `compat6`(단언 글 동결, `#[ignore]`) · 기준선 `r6-base` | 지표 정의를 먼저 바꾸고 옛 엔진으로 "전"을 잰다 | S (2.5일) |
| **1** | DOM 기초: 1a 주석 노드 · 1b 조각=아레나 노드·`template.content`(+ 템플릿 `innerHTML`)·`importNode`·`cloneNode` · 1c 작은 문서 API(D7) + D11 의 노드 상한·`innerHTML` 떼어 내기·받기 시간 제한 | daum·velog·naver splugin·kakaocorp 2·3겹. 2단계의 MO 훅과 4단계의 `ShadowRoot` 가 이 노드 모델 위에 선다 | L (7일) |
| **2** | 앱 깨우기: 2a `MutationObserver`(D3) + 전달 상한 · 2b `ResizeObserver` · 2c #418 조사(시간 상한 1일) · 2d 표적 보충(D1) + 사이트별 양파 3겹 | 앱이 깨어난 뒤의 겹은 보충 캐시가 있어야 보인다 — 보충은 MO 뒤(깨어난 앱이 요청을 내야 미스 목록에 잡힘) | M (6일) |
| **3** | 카운터·성능: 3a 레이아웃 복사 없애기 · 3b 요소 캐스케이드 Bloom · 3c 카운터·목록(D6) · 3d `-webkit-sticky`·taffy 경계 잎 폭 | 3a·3b 는 동작 변화 0 이라 먼저 따로 잰다(⑦). 3c 가 스타일 걷기 순서를 바꾸고, 4단계가 걷기를 평탄 트리로 바꾸기 전에 끝낸다 | M (7.5일) |
| **4** | Shadow DOM(D5): 4a DSD → `ShadowRoot`·슬롯·범위 시트·평탄 트리(스타일·레이아웃·관찰·부모 걷기) · 4b JS 표면·이벤트 다시 겨누기·`:defined` · 4c mdn Lit 확인(⑥) | 걷기·캐스케이드·이벤트 경로를 다 바꾼다 — 마지막 | L (14일) |

**실행 순서 = 번호 순서**: 0 → 1 → 2 → 3 → 4. 1 은 2·4 의 바탕. 2 의 보충은 1·2a 가 앱을 깨운 뒤여야 새 요청이 잡힌다.

**노력**: 합계 약 **37일** 상당(D5 "빼기"면 23일, C 면 약 31일, B 면 39일, 닫힌 root "나"면 +3–4일). 5차(25.5일)보다 크다 — Shadow DOM 이 절반 가까이다. 끝은 **개수 규칙**이 정한다 — 단계당 끼워 넣기 2개, 표 밖 API 2개, 사이트별 양파 3겹.

**공통 규칙**(5차를 잇고, 달라지는 것만):
- **측정 프로토콜**: 단계마다 probe 커밋 → 옛 엔진 "전", 엔진 커밋 → "후". 캐시는 D1 대로 **한 번만** 바뀐다(2단계 끝). 3단계의 "전"은 보충 뒤 `r6-wake-sup`. 라벨은 `r6-*`([부록 D](#부록-d--라벨)).
- **같음 판정**(5.5차 도구): `MB_NET_CACHE_OFFLINE=1 scripts/verify.sh <라벨> --base <라벨> --corpus-base <라벨> --corpus` — 테스트 이름 목록(빠진 테스트 잡기)·clippy·fmt·추적 안 되는 캐시·오프라인 코퍼스를 차례로. 코퍼스의 판정은 `scripts/compat-compare.py`(시간 열 빼고, 알려진 잡음 — 8자리 이상 숫자·`HH:MM:SS.mmm`·hani 날짜 — 거른 뒤). `compat-corpus.sh diff` 는 참고만(날이 바뀌면 hani 가 다르다). "같아야 하는" 비교(0단계 `r6-p0` 의 옛 열, 3a·3b 의 동작 변화 0)는 모두 이것으로.
- **시간 측정**: 다른 `cargo`·퍼저·probe 가 돌 때 재지 않는다(2026-12-05 사용자 셸 렉 — 조사 에이전트 넷이 CPU 560%). 서브에이전트를 병렬로 띄운 동안의 라벨은 시간 열을 "참고 안 함"으로 표시. ⑦ 판정은 D9 의 같은 세션 번갈아 재기. 단계 안의 시간 멈춤 조건도 같은 방식으로만 판정한다 — 같은 코드가 세션 사이 ×1.09 흔들린다(enwiki `r5-final` 168.9 → `r55-base` 184.9).
- **에이전트 영향 기준**(5차 그대로): 기대 컨트롤 전부 발견 · 두 라벨에 다 있는 요소 중 새로 닿지 않게 된 것 0 · 요소 diff 마다 정상/버그 판정. 1a 는 관찰 줄을 바꾸지 않아야 한다(주석은 관찰에 안 나옴).
- **계약 변경은 사용자 확인 뒤**: 6차는 MCP 도구를 바꾸지 않는다. 관찰에 마커 글(3c)·shadow 내용(4a)이 새로 나오는 것은 D6·D5 가 정한 그대로만. 콘솔 줄 꼴은 바꾸지 않는다(P2).
- **결정성**: MO 기록·슬롯 배정·shadow root 표·관찰 순서는 트리/평탄 트리 순서(`BTreeMap`, `HashMap` 금지). 카운터는 문서 순서.
- **보안**: shadow 안의 글은 관찰의 **신뢰 안 함 블록** 안에 둔다(4차 규칙). 가로챔 보고는 역할 + `eN` 만. `iframe.contentWindow.postMessage` 는 아무 데도 보내지 않는다. 보충 UA 는 D1.
- **5.5차에서 넘어온 것**: `mb-render/src/render/display_list.rs`(1,612 줄)·`mb-agent/src/browser.rs`(1,584 줄)는 만질 때 나눈다(옮김만, 따로 커밋 — 5.5차 4단계 방식). **사용자 결정 대기 둘**([compat-round5.5.md](compat-round5.5.md) 점검 결과 1·4): `pub` → `pub(crate)` 좁히기를 파일 만질 때 조금씩 할지 한 번에 할지, 켤 clippy pedantic 규칙(후보 `elidable_lifetime_names`·`redundant_closure_for_method_calls`·`semicolon_if_nothing_returned`·`manual_let_else`·`unnested_or_patterns`). 정해지기 전에는 하지 않는다.
- **견고성**: D11 의 상한 넷 + 주석·조각·shadow 중첩도 `MAX_DOM_DEPTH` 에 센다(root → host 를 건넘). 카운터 값은 `i32` 포화(명세), 카운터 중첩 인스턴스 상한 1,000(넘으면 새 인스턴스 안 만듦).

---

## 0단계 — 측정 정비

### 목표
6차 지표의 정의를 바꾸고, 옛 엔진(5.5차 끝 `2f87f46`)으로 `r6-base` 를 잰다. **⑦ 기준 다시 재기**: 위 168.9·150.3 은 절대값으로 쓰지 않는다. 5.5차 코퍼스 기록의 enwiki `style_layout_ms` 는 `r5-final` 168.9 → `r55-base` 184.9(**같은 코드** — ×1.09, 세션 간 흔들림) → `r55-q3` 190.5 다. 5.5차 Q2(시스템 글꼴 한 번 매핑)는 **첫** 레이아웃만 줄이고(hani 134 → 75 ms) 5회 최솟값은 폰트 캐시가 데워진 뒤라 거의 그대로다. 그래서 0단계에서 `fdb3b3a`·`2f87f46` 를 같은 세션에서 번갈아 재어(D9) 이 문서의 기준 칸을 고친다 — enwiki 목표 `fdb3b3a` × 1.05 는 그대로, `2f87f46` 값도 함께 적어 툴체인(1.94.1 → 1.100.1)·의존성 몫을 가른다. **옛 엔진 빌드 함정**: `fdb3b3a`(와 `19798dc`)에는 5.5차 3단계의 `[profile.release.build-override] strip = false` 가 없어 Xcode 27.2 에서 깨끗한 release 빌드가 E0463(`rquickjs_macro`)으로 실패한다 — 따로 작업 트리에서 `CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_STRIP=false` 로 빌드(코드 그대로)하고, 그 작업 트리는 자기 `rust-toolchain.toml`(1.94.1)을 쓴다.

### 세부 항목
- **P1 보충 시간 제한·UA**(D8·D1): `net::survey_refetch` 전용 에이전트(`timeout_global(30s)`, UA 는 D1 결정). `compat-corpus.sh` `refetch_list_file` 은 자식마다 감시. 테스트: 응답 안 하는 로컬 소켓으로 30초 안에 실패.
- **P2 에러 귀속**(D8): 런타임이 "지금 도는 스크립트"를 든다 — 클래식·모듈·동적은 그 스크립트, 타이머·리스너·rAF·MO 콜백·프라미스 작업은 **등록할 때의 스크립트**를 붙여 둔다. 잡히지 않은 에러마다 곁 목록에 (스크립트, 메시지)를 쌓고 probe 가 읽는다. 콘솔 줄은 그대로. `r5-final` 의 daum 줄이 index.js 로 귀속되는지 확인.
- **P3 `pointer-events:none`**(D8): `ReachContext::classify` 에 "대상 자신의 계산값 `none`"(`facts.pointer_none` 를 `id` 에) → `Interception::browser_too`. apple 11·hani 라디오 7 이 도구로 맞게 분류되는지 확인(5차 사람 판정과 같아야 함 — 다르면 멈춤).
- **P4 ④ 목록**: `scripts/compat-js-apis.tsv` 에 D9 의 이름·속성 행. 문서 먼저, 그다음 `r5-final` 재분류(5차 규칙).
- **P5 ⑥**(D5 A·C 일 때): `scripts/compat-shadow-mdn.tsv` 동결(설계 때 13 항목 → 구현에서 9, 아래 [구현](#구현-0단계-2026-12-06--사용자-0단계-시작) P5 — 역할 + 이름) + probe 열. 옛 엔진은 0/9.
- **세기**: D3 C 판단용 — 코퍼스에서 `typeof MutationObserver` 검사 없이 `new MutationObserver` 하는 스크립트 수. D11 노드 상한 확인용 — 사이트별 최대 노드 수.
- **G 골든 `compat6`**: 아래 12 항목의 단언 글을 **여기에 동결**하고 테스트는 `#[ignore]` 로(아직 없는 API 를 부르는 항목은 그 하위 부분에서 넣음). `#[ignore]` 는 테스트 수에 안 셈.

  | # | 시나리오(로컬 고정물) | 끝 상태 단언 | 단계 |
  |---|---|---|---|
  | 1 | `div.innerHTML = 'a<!--x-->b'` | `childNodes.length == 3`, 둘째 `nodeType == 8`·`data == "x"`, `innerHTML` 왕복 같음, 관찰 글 "ab" | 1a |
  | 2 | `<p id=e></p>` 에 `e.appendChild(document.createComment(""))`, 그리고 `e.firstChild instanceof Comment` | 참, `#e:empty` 규칙이 맞음(주석만 있는 요소는 비었음), `e.childNodes.length == 1` | 1a |
  | 3 | `t = createElement('template'); t.innerHTML = '<tr><td><button>x</button></td></tr>'` 뒤 `table.tBodies[0].appendChild(t.content.cloneNode(true))` | `t.childNodes.length == 0`, `t.content.firstChild.localName == "tr"`(템플릿 문맥 파싱), `t.innerHTML` 이 넣은 글과 같음, 붙은 버튼이 관찰에 있고 클릭 가능 | 1b |
  | 4 | `Object.getOwnPropertyDescriptor(Node.prototype,"firstChild").get.call(fragment)` | 조각의 첫 자식(던지지 않음), 조각을 붙이면 조각은 비고 자식은 옮겨짐 | 1b |
  | 5 | `document.importNode(t.content, true)`, Lit 식 `walker = createTreeWalker(document, 133); walker.currentNode = fragment; walker.nextNode()` | 새 조각·원본과 다른 노드, 주석·요소 모두 걸음(`SHOW_COMMENT`), 던지지 않음 | 1b |
  | 6 | Vue 2 식: `'visibility' in el.style`, `'--x' in el.style`, 그리고 `el.style.visibility = ''` | 참 · 거짓, 인라인 숨김 풀림, 요소 관찰에 나옴 | 1c |
  | 7 | `document.referrer`·`document.compatMode`·`innerWidth` | `""` · `"CSS1Compat"` · 뷰포트 폭 | 1c |
  | 8 | core-js 식 Promise: 글자 노드 `characterData` MO 로 콜백 예약 | 다음 타이머 **전에** 콜백 실행 | 2a |
  | 9 | MO `childList`+`subtree` 에 삽입 둘·`innerHTML` 로 지우기 하나, 그리고 자기 대상을 늘 바꾸는 MO | 기록 셋, 변경 순서, `removedNodes` 가 진짜 노드, 한 마이크로태스크에 전달 · 자기 고리는 전달 상한에서 멈추고 콘솔 한 줄, 프레임이 끝남 | 2a |
  | 10 | `ol{counter-reset:n} li{counter-increment:n} a::before{content:counter(n)}`, `ol>li×3>a`, 그리고 `ul.nav{list-style:none}>li×2` | 링크 이름 "1"·"2"·"3", `ol` 의 `li` 관찰 글에 마커 "1."…, `ul.nav` 의 `li` 에는 마커 없음 | 3c |
  | 11 | DSD `<template shadowrootmode=open>` 안 버튼 + 슬롯된 light 버튼 | 둘 다 관찰에 있고 클릭으로 닿음, 슬롯된 버튼의 이름 그대로, `host.shadowRoot` 있음, `<template>` 는 host 자식에 없음 | 4a |
  | 12 | `attachShadow({mode:"open"})` 안 버튼 클릭, host 에 리스너 | 리스너의 `event.target` 은 host, `composedPath()[0]` 은 버튼 | 4b |

- **기준선**: `r6-p0`(probe 만 — 옛 열이 같은 엔진의 `r55-q3` 과 `compat-compare.py` 로 같아야 함), `r6-base`. probe 가 보고서에 열을 더하므로 `compat-compare.py` 에 **기준 라벨에 있는 열만 비교**하는 선택을 더한다(새 열은 값만 보여 줌, 새 곁 파일은 비교 목록 밖) — probe 커밋에 함께.

### 테스트 (0단계)
P1 시간 제한 단위 테스트, P2 귀속(동적 스크립트·타이머 콜백·리스너 각각, 콘솔 줄 꼴 불변), P3 분류 단위 테스트(자기 자신 `none` · 조상 `none` 이지만 자신은 `auto` 로 되돌림).

### 측정·완료 기준 (0단계)
`verify.sh r6-p0 --base r55-q3 --corpus-base r55-q3 --added-tests --base-columns --corpus` 통과 — 옛 열이 `r55-q3` 과 같음(시간 말고, 잡음 필터 뒤; 테스트 목록은 P1–P3 의 새 테스트만 더해짐). `r6-base` 의 새 열 값을 이 문서에 적는다. ②′ 목표 창(D9) 확인 — 새 `intercepted6` 이 사람 판정(56)과 다르면 멈추고 보고.

### 위험 (0단계)
P2 가 콜백의 "등록한 스크립트"를 잘못 잡으면 ④ 첫 에러가 흔들린다 — 옛 열과 나란히 사람이 훑는다.

### 노력 (0단계)
2.5일.

### 구현 (0단계, 2026-12-06 — 사용자 "0단계 시작")
- **P1**: `net::survey_refetch` 가 엔진 에이전트 대신 **요청마다 새 에이전트**(`survey_fetch`) — UA `net::SURVEY_USER_AGENT` = D1 "나" 문자열, `timeout_global` 30초(`SURVEY_TIMEOUT`), 종류별 `Accept`·문서는 리다이렉트 안 따름(엔진과 같은 모양). `compat-corpus.sh` `refetch_list_file` 은 robots.txt 도 같은 UA(`SURVEY_UA`), 도우미마다 `timeout 45`(124 → `timeout` 상태). 녹화(`record`)는 엔진 UA 그대로. 테스트: 로컬 소켓으로 UA·`Accept` 확인, 답 안 하는 서버는 1초 제한으로 실패. **D1 의 429 재시도(`Retry-After`)는 아직 없다** — 2단계 보충 전에 넣는다.
- **P2**: `js/survey.rs` 에 스크립트 스택과 잡히지 않은 에러 곁 목록(`uncaught_survey`). 클래식(`execute_script`)·모듈(`run_module`)·동적(외부 작업·인라인 `run_inline`)이 자기 라벨로 들어가고 나온다. 콜백은 **등록할 때** `__mb_survey.src()` 를 적어 두고 그 아래서 돈다 — 타이머·`setInterval`(다시 넣을 때도)·rAF·리스너(`event_boot.js` 기록)·`IntersectionObserver`·사용자 정의 요소 반응(`define` 때). 호스트의 "Uncaught in script:" 넷은 `JsRuntime::report_uncaught(라벨, …)`, JS 경로(`__mb_report_error`)는 지금 스택 맨 위(인라인 동적 스크립트는 실패한 라벨을 잠깐 들고 있다가). 프라미스 작업은 따로 귀속하지 않는다 — 처리 안 된 거절은 콘솔 줄이 없다. 콘솔 줄 꼴 불변. 새 파일 `uncaught.tsv`, 새 열 `js_first_err6`(6차 목록의 첫 줄 종류)·`js_first_err6_src`(그 줄의 스크립트, 쿼리 뺌). 테스트: 인라인 다섯 개로 "맨 위 프레임은 앞 스크립트인데 귀속은 부른 스크립트"(5차 daum 모양)·타이머·리스너(보낸 쪽이 아니라 등록한 쪽)·인라인 동적.
- **P3**: `Interception::self_pointer_none`(대상 자신의 계산값) + `browser_too6()` — 옛 `browser_too()` 는 동결. 새 열 `obs_u_intercepted6`(5b 규칙 + P3). 테스트: 자기 자신 `none` 은 browser-too6, 조상 `none`·자신 `auto` 는 ours.
  - **멈춤 규칙 걸림(`r6-p0`)**: `intercepted6` **46** ≠ 사람 판정 56. apple 29 → 8, 옮겨진 21 = 사람이 고른 globalnav 메뉴 버튼 11 + **미디어 갤러리 링크 10**("Stream now …"·"Listen now …"·"Play now …"·"Watch now …"). 10 개는 apple CSS `.media-gallery-wrapper-link{pointer-events:none}` 라 규칙대로 browser-too 다. 다만 같은 CSS 의 `.current-item .media-gallery-wrapper-link{pointer-events:all}` 이 있고, 페이지 JS 가 `window.innerWidth`·`offsetWidth` 로 지금 타일(폭에 따라 이웃 1~2 개 더)에 `current-item` 을 붙인다 — 우리 엔진에선 안 붙었다(P4 `innerWidth` 미지원과 같은 줄기로 추정). 그래서 Chrome 에서 클릭되는 것은 10 개 중 **현재 보이는 1~5 개뿐**이고 나머지는 Chrome 도 못 누른다. 5차 사람 판정 56 은 이 10 개를 전부 ours 로 센 것. 진단: `compat-cache/diag/r6-apple/summary.txt`(`moved6_samples`). **결정(2026-12-06, 사용자 — "46으로 확정")**: `intercepted6` 도구 값 46 을 6차 ②′ 출발값으로 쓴다(사람 판정으로 고치지 않음 — 갤러리 링크 중 Chrome 이 누를 수 있는 1~5 개는 `current-item` 이 붙어야 생기는 것이라, 그것이 붙으면 도구 값이 스스로 따라간다). ②′ 목표 `intercepted ≤ r6-base-sup` 은 그대로 6 열로 판정.
- **P4**: `compat-js-apis.tsv` 에 `r6` 행 일곱(이름 `createComment`·`importNode`·`removeAttributeNode`, 속성 `compatMode`·`innerWidth`·`innerHeight`·`contentWindow`). `ResizeObserver`·`attachShadow` 는 4차부터 목록에 있다. `ApiList::parse` 는 이제 r5 까지(옛 열 동결), `parse_round6` 이 전부. 새 열 `js_api_any6`, `--classify` 도 `js_first_err6`·`js_api_any6` 를 낸다(옛 라벨 재분류 — 귀속은 없음).
- **P5**: `scripts/compat-shadow-mdn.tsv` 동결 + `compat_support/shadow_probe.rs` — 관찰(역할 같음·이름 같음, 요소마다 한 번)·닿음(`classify` 가 `Reached`, 또는 `Scrollable` 이고 스크롤 클릭이 닿음)·반응(닿은 것마다 **새로 불러온** 페이지에서 클릭 → `Document::revision` 이 바뀌거나 이동). 새 열 `shadow_ctl_found`·`_reached`·`_reacts`(`n/9`, 다른 사이트는 `-`), mdn 은 `shadow.txt`. **목록이 13 이 아니라 9 다** — 캐시의 mdn 문서에서 DSD 23 개 안의 컨트롤을 직접 세었더니, 진단의 "약 13"은 드롭다운 안 컨트롤을 섞은 근사였다(`mdn-dropdown` 의 `:host(:not([loaded],:focus-within)) slot[name=dropdown]{display:none}` — 테마 메뉴 셋·언어 메뉴의 "Remember language"·"Learn more"·언어 링크는 열기 전에 Chrome 에서도 안 보임). 처음부터 보이는 것: 검색 ×2 · Toggle sidebar · Switch color theme · English (US) · 피드백 Yes/No · "Filter sidebar" 입력칸 · Clear filter input. **결정(2026-12-06, 사용자 — "≥8/9로 변경")**: ⑥ 목표 ≥11/13 → **≥8/9**.
- **세기**: 새 열 `dom_nodes6`(불러온 뒤 살아 있는 아레나 노드 — D11 200만 상한의 여유). D3 C 용 정적 셈(캐시 본문): `new MutationObserver` 를 쓰는 본문 28, 그중 눈에 보이는 존재 검사(`typeof MutationObserver` 등)가 없는 것 17(bbc 4·github 2·GTM 2·yna 2·apple·google·adsense·gstatic·taboola·daum·kakaocorp 각 1) — D3 는 이미 A(진짜 MO)라 기록만.
- **G**: `crates/mb-agent/tests/compat6.rs` — 12 항목을 표의 단언대로, 각자 `#[ignore = "round 6 step …"]`. 지금은 12 개 모두 예상한 이유로 실패(1·2 주석, 3 **`table.tBodies` 도 없음** — 1b 에서 같이, 4·5 조각, 6·7 `in`·`referrer`, 8·9 MO, 10 카운터, 11·12 shadow).
- **검증 도구**: `verify.sh --added-tests`(기준 테스트 이름이 다 있고 새 것만 더해짐 — 더해진 이름을 보임)·`--base-columns`(→ `compat-compare.py --base-columns`: 기준 보고서의 열만 비교, 새 열은 이름만 보임).

### 결과 (0단계, 2026-12-06)
- `verify.sh r6-p0 --base r55-q3 --corpus-base r55-q3 --added-tests --base-columns --corpus` 통과 — 1579 → 1584(이름 17 더함: 새 테스트 5 + `#[ignore]` 골든 12), 옛 열 `r55-q3` == `r6-p0`, 새 열 8. `r6-base` = 커밋 `f9e1179` 그대로 다시 돌림 — `verify.sh r6-base --base r6-p0 --corpus-base r6-p0 --corpus` 통과(같은 테스트, `r6-p0 == r6-base`).
- 새 열 값(`r6-base`):
  - ②′ 6 열: hidden 0 · offscreen_x 1 · `intercepted6` **46**(5b 열 67 그대로) — apple 29 → 8(위 P3 멈춤 보고·결정).
  - ④ 6차 목록: 첫 줄 **3**(mdn·docsrs `attachShadow`, velog `removeAttributeNode`), 어느 줄 **4**(+ apple `ResizeObserver`). 옛 목록은 0 · 1 그대로.
  - P2 귀속: daum `js_first_err6_src` = `index.js`(5차 수동 판정과 같음 — 이제 도구가 낸다).
  - ⑥ mdn `shadow_ctl_found`·`_reached`·`_reacts` = 0/9 · 0/9 · 0/9.
  - `dom_nodes6` 최대 enwiki 7669(mdn 2931) — D11 200만 상한까지 약 260배.
- ⑦: 아래 [⑦ 기준 다시 재기](#⑦-기준-다시-재기-0단계-2026-12-06).

### ⑦ 기준 다시 재기 (0단계, 2026-12-06)
같은 세션, 같은 캐시(보충 전 — 보충 뒤엔 판정 때 다시 같은 방식으로 잰다), 다른 빌드·probe 없음(1분 load < 3 에서 시작, 끝 3.8 — 12코어). 엔진 A = `fdb3b3a`(작업 트리, 1.94.1, `CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_STRIP=false`), 엔진 B = `f9e1179` probe(스타일·레이아웃 코드는 `2f87f46` 과 같음, 1.100.1). 사이트마다 A×5 → B×5 → A×5 → B×5, 값은 각 실행의 `style_layout_ms`(그 자체가 5회 최솟값), 엔진별 10회 최솟값. 라벨 `r6-t-fdb3b3a-2f87f46`(`times.tsv`).

| 사이트 | `fdb3b3a` | `2f87f46` | 배 | 요소 수 A·B | 메모 |
|---|---|---|---|---|---|
| enwiki | **150.5**(152.0–159.3) | **177.9**(177.9–185.4) | ×1.18 | 415 · 492 | 4a 뒤 DOM 이 커짐(5차 퇴보) + 아래 공통 몫 |
| github | 269.3 | 291.0 | ×1.08 | 133 · 133 | DOM 같음 — 코드·툴체인·의존성 몫만 |
| yna | 302.9 | 323.0 | ×1.07 | 390 · 391 | 거의 같은 DOM |

- **enwiki 목표 = `fdb3b3a` × 1.05 = 158.0 ms**(이 세션 값 기준 — 판정 때는 같은 방식으로 다시 재어 그 세션의 A 값 × 1.05). 문서의 "참고 절대값 약 158ms" 와 우연히 같다.
- 툴체인 몫을 따로 가르지는 못했다: A·B 는 코드(5차 4a~5.5차)와 툴체인(1.94.1 → 1.100.1)·의존성이 함께 다르다. DOM 이 같은 github 의 ×1.08·yna ×1.07 이 "코드 + 툴체인" 공통 몫의 위쪽 한계 — enwiki 의 ×1.18 중 약 ×1.09 는 DOM 증가(415 → 492, 4a)로 읽힌다. 가르려면 `fdb3b3a` 를 1.100.1 로 빌드해야 하는데 이 판정에는 필요 없다(목표가 A 기준이므로).
- 그 밖 사이트 기준(`2f87f46` × 1.10): 판정 때 같은 세션에서 다시 잰다 — 위 B 값은 참고.

---

## 1단계 — DOM 기초

### 목표
엔진 노드 모델에 주석·조각을 넣고, 진단이 찾은 문서 API 를 채워 daum·velog·kakaocorp(2·3겹)·naver splugin 의 막힘을 걷는다.

### 세부 항목
- **1a 주석 노드**(D4):
  - `mb-dom` `NodeType::Comment { data }`. 파서는 주석을 노드로 만든다(`html.rs` 256 `create_node`). `innerHTML` 설정·읽기가 주석을 왕복(`serialize_node` 에 분기).
  - JS: `makeNode` 가 `nodeType 8` 을 감쌈, `Comment` 생성자·`instanceof`, `data`/`nodeValue`/`textContent`/`length`, `document.createComment`, TreeWalker·NodeIterator `SHOW_COMMENT`(`js/boot/traversal_boot.js` 64–69 — 거르기는 JS).
  - **무시하는 곳**(확인 목록 — 각각 테스트): 스타일 걷기·박스 트리·인라인 글 모음·요소의 `textContent`·`:empty`·`:nth-*`·`:first-child`/`:last-child`·`children`/`childElementCount`/`firstElementChild`·관찰 색인(`mb-agent/src/index.rs` `visit`·`push_text`)·이름 계산(`role.rs`)·`nodes_equal`(`dom_api.rs` 270 — 주석도 비교)·`insertion.rs` 의 삽입 검사.
- **1b 조각 = 아레나 노드**(D4 A):
  - `NodeType::DocumentFragment`. 부모 없는 뿌리로 아레나에 산다(`roots()` 에 안 넣음 — 스타일·뷰 뿌리는 문서 하나 그대로).
  - 선택자 `MatchingElement::parent_element`(`dom_select.rs` 112–114)는 요소 아닌 부모면 `None`. `frag.querySelector` 는 조각 아래를 검색(조각 자신은 맞지 않음).
  - JS 조각 흉내(`js/boot/dom_bootstrap.js` `makeFragment` 563–604·펼치기 143–173, `_isFragment` 사용처 다섯)를 아레나 연산으로 교체. 조각을 붙이면 자식을 옮기고 조각은 비움(명세).
  - `<template>`: 템플릿 ↔ 내용 조각은 **곁 표**(`BTreeMap<NodeId, NodeId>` — `ElementData` 에 자리 없음). 파서가 `template_contents` 를 그 조각으로 옮김. 템플릿 `innerHTML` 설정은 **내용 조각**을 비우고 **템플릿 문맥**으로 파싱해 넣음(지금은 늘 `<body>` 문맥 — `html.rs` 120–131 에 문맥 인자), 읽기는 내용을 직렬화. `content` 는 `protoFor`(`js/boot/dom_bootstrap.js` 463)로 `HTMLTemplateElement.prototype` 에. 템플릿 자식은 렌더·관찰 안 함(확인).
  - `clone_node`(`dom.rs` 692)는 템플릿이면 내용도 복제(명세 복제 단계), 글자·주석·조각도 복제. `document.importNode`. 묘비·문서 회수가 내용 조각을 따라감.
- **1c 작은 문서 API**(D7) + **D11 일부**: `document.referrer` · `document.compatMode`(상수) · `innerWidth`/`innerHeight`/`outerWidth`/`outerHeight` · `iframe.contentWindow`(iframe 프로토타입, 최소) · `el.style` `has`/`ownKeys` · `removeAttributeNode`(D7 결정대로) · 노드 수 상한 · `innerHTML =` 떼어 내기 · 엔진 받기 시간 제한.

### 설계 결정 (1단계)
- 주석·조각은 **아레나 노드**다 — 파서와 `innerHTML` 이 만들고, `ShadowRoot` 가 조각을 잇기 때문.
- 조각의 `NodeId` 는 일반 노드와 같은 공간. ~~관찰의 `eN` 은 요소에만 붙으므로 영향 없음.~~ **바로잡음(1a, 2026-12-06)**: `eN` 은 요소에만 붙지만 번호가 `NodeId` 에서 오므로, 앞쪽에 주석·조각·템플릿 내용 노드가 생기면 뒤 요소의 번호가 밀린다 — 골든 `compat3`·`4`·`5` 와 코퍼스 `observation.txt` 가 번호만 바뀌었다(요소·이름·순서는 같음).
- 재진입: 모든 새 Rust 진입점은 5차 3b 함정(JS 호출 안에서 `dom.borrow_mut()` 를 쥔 채 다시 부르기)을 피한다 — 조각 이동·템플릿 파싱은 `dom` 을 한 번 빌려 끝내고, JS 감싸기는 빌림이 끝난 뒤.

### 테스트 (1단계)
`compat6` 1–7 의 `#[ignore]` 떼기. 파서 단위(주석 위치·`<template>` 내용·템플릿 문맥 `<tr>`), DOM 단위(조각 이동·복제·`importNode`·템플릿 복제가 내용을 복제), 선택자 단위(조각 부모·`:empty`·`:nth-child` 가 주석 무시), 관찰 단위(주석이 글·이름에 안 섞임), D11 상한 단위. **퍼저 3만**(파서·레이아웃 경로가 바뀜).

### 측정·완료 기준 (1단계)
라벨 `r6-dom-1a`·`-1b`·`-1c`. 요소 diff 마다 판정. 기대: daum 앱 마운트(① 해소는 양파에 따라), velog 다음 겹, kakaocorp 는 1겹(MO) 때문에 아직 그대로. 새로 닿지 않음 0. 시간: 주석 노드가 늘어 `style_layout_ms` 가 ×1.05 넘는 사이트가 있으면 멈추고 보고 — 판정은 ⑦ 방식(`r6-base` 엔진과 같은 세션 번갈아)으로만. 다른 세션의 라벨 값끼리는 비교하지 않는다(같은 코드도 ×1.09).

### 위험 (1단계)
- **가장 큼 — 주석이 `childNodes` 에 나타나 페이지 스크립트가 달리 간다**(명세대로지만 지금까지 맞춰 온 사이트의 요소 diff 가 날 수 있음). 요소 diff 를 사이트별로 판정, 원인이 "명세대로"면 정상.
- 조각 교체는 JS 다리 전체(삽입·삭제 훅·`custom_elements.rs`/`js/boot/custom_elements_boot.js` 감싸기·`insertion.rs`/`js/boot/insertion_boot.js`)를 건드린다.
- 메모리: mdn 은 `<!--lit-part-->` 270 — 노드 상한(D11)과 0단계 셈으로 확인.

### 노력 (1단계)
7일(1a 2.5 · 1b 3.5 · 1c 1).

### 결과 (1단계, 2026-12-06)
작업 세션 하나가 1a → 1b → 1c 를 이어서 했다. 커밋 셋, 단계마다 `verify.sh <라벨> --base <앞 라벨> --corpus-base <앞 라벨> --added-tests --base-columns --corpus`(오프라인).

| 부분 | 커밋 | 테스트 | 라벨 | 요소 diff(앞 라벨 대비) | 새로 닿지 않음 |
|---|---|---|---|---|---|
| 1a 주석 노드 | `8666330` | 1584 → 1591 | `r6-dom-1a` | github "Issues ( 299)" → "Issues (299)"(주석 사이 공백이 사라짐 — 좋아짐) · **d2 퇴보**(아래) · 9곳은 `eN` 번호만 | 0 |
| 1b 조각·`template.content` | `c12e72f` | 1591 → 1601 | `r6-dom-1b` | 없음. `observation.txt` 는 `eN` 번호만(템플릿 내용이 아레나에 들어옴 — mdn `dom_nodes6` 2965 → 3581). korea-kr 높이 +16px·상자 +7(요소·이름 같음 — slick·jQuery 의 `createDocumentFragment` 경로, DOM 까지 대조하지는 않음) | 0 |
| 1c 작은 API·D11 | `340aa2e` | 1601 → 1608 | `r6-dom-1c` | **daum 깨어남** 0 → 232 요소(① 0/4 → 1/4, `link:뉴스`) · **velog 퇴보** 10 → 0(① 1/2 → 0/2, 아래) · google·hani·yna 스크립트 에러 하나씩 줄어듦 · mdn Glean 이 `referrer` 를 보고 핑 POST 를 시도(오프라인 캐시가 거절 — 콘솔 +1) | 0 |

- **d2·velog 퇴보 — 같은 원인, 4단계 몫**: 두 곳 다 Next.js 앱이다. 전에는 React 하이드레이션이 어긋나(#418) 클라이언트 렌더로 넘어가며 살아남았다. 1a(주석이 노드가 됨 — React 가 `<!--$-->` 표식을 읽음) 뒤 d2, 1c(`removeAttributeNode`) 뒤 velog 의 하이드레이션이 끝까지 가고, 이어서 Next 의 라우트 안내기(`route announcer`)가 `e.attachShadow({mode:"open"})` 를 부르다 `not a function` 으로 죽어 Next 의 에러 화면("Application error: a client-side exception…" / "This page couldn't load")이 된다. 진단은 임시로 콘솔에 `err.stack` 을 찍어서(되돌림 확인). velog 는 그 앞에 `SVGElement` 가 없다는 한 겹이 더 있었다 — 표 밖 1/2 로 넣음(framer-motion 의 `instanceof SVGElement`; 모든 요소가 HTML 이름공간이라 인스턴스는 없음). `attachShadow` 는 4단계(D5 A) — 4단계까지 받아들일지, 최소 `attachShadow`(그리지 않는 그림자 뿌리)를 앞당길지 물었고 **사용자 "최소 attachShadow 지금"**(2026-12-06) → [1d](#1d--최소-attachshadow-사용자-결정-2026-12-06).
- 지표(`r6-base` → `r6-dom-1c`, 오프라인): ① 못 맞춤 6/20 → **7/20**(d2 가 늘고, daum·velog 는 원래 못 맞춤 — daum 은 0/4 → 1/4, velog 는 1/2 → 0/2) · ②′ hidden 0 → 0 · offscreen_x 1 → 1 · `intercepted6` 46 → **80**(daum 이 깨어나며 39 새로 — velog 5 는 빠짐) · ③ classic 257/268 → 258/268 · module 8/19 그대로 · dynamic 45/75 → 43/75 · ④ 6차 목록 첫 줄 3 → **2**(velog `removeAttributeNode` 해소 — 남은 건 mdn·docsrs `attachShadow`), 어느 줄 4 → 3 · ⑥ 0/9 그대로 · `dom_nodes6` 최대 daum 10251(200만 상한까지 약 195배).
- **D11**: 노드 상한은 살아 있는 노드가 아니라 **아레나 슬롯**으로 센다(NodeId 를 다시 쓰지 않아 해제된 슬롯도 메모리를 씀). 파서는 상한에서 나머지 소스를 버리고, 스크립트 진입점(`create*`·`cloneNode`·`innerHTML`·`insertAdjacentHTML`·`textContent`·템플릿 `content`)은 `QuotaExceededError` + 문서당 콘솔 한 줄. 받기 시간 제한은 엔진 에이전트 전체(문서·하위 리소스·페이지의 `fetch`/XHR 도 같은 에이전트)에 걸린다 — 콘솔 줄은 JS 가 기다리는 동적 스크립트·CSS·모듈에만. `innerHTML =` 떼어 내기로 옛 리스너 정리(`__mb_listener_prune`)가 없어졌다 — 그 단언을 하던 테스트 하나는 새 뜻으로 바꿔 썼고(`inner_html_setter_detaches_old_children_with_their_listeners`), 그래서 1c 의 `verify.sh` 는 "base 테스트 이름 빠짐"으로 1단계에서 멈췄다 — 나머지 단계(clippy·fmt·추적 캐시·코퍼스·비교)는 같은 명령으로 따로 돌려 통과.
- 퍼저 3만(`MB_FUZZ_CASES=30000`, release): 레이아웃 30000(최대 트리 769 노드, 가장 느림 264 ms)·CSS 30000·이미지 30000 — 실패 0.
- ②s 3/3 → **4/8**: 퇴보 아님 — d2 의 스크롤 상자 1개가 에러 화면으로 사라졌고(1/1 → 없음), daum 이 깨어나며 시세 띠(`#stock_257` — 다우·나스닥·환율 링크 6, `clipped:scrollable`)가 새로 셈에 들어와 2/6. 2단계 뒤 다시 보고, 남으면 굴리기 계획 쪽(5차 1c) 조사 후보.
- ⑤ `compat6` 0/12 → **7/12**(1a 1–2 · 1b 3–5 · 1c 6–7 의 `#[ignore]` 를 뗌).
- 시간(⑦ 방식, 멈춤 조건 ×1.05): 아래 [1단계 시간](#1단계-시간-2026-12-06).

#### 1단계 시간 (2026-12-06)
같은 세션 번갈아(D9·리뷰 3): A = `e776887`(`r6-base` 엔진 + 0단계 문서 — 1a 직전, 임시 워크트리에서 release 빌드), B = `340aa2e`(HEAD probe 를 따로 복사해 고정). 사이트마다 A×5 B×5 A×5 B×5, 실행마다 `style_layout_ms` 는 probe 의 5회 최소, 표는 사이트·엔진별 20 실행 중 최솟값(ms). 결과 `compat-cache/corpus/r6-t1/times.tsv`(커밋 안 함). daum·velog 는 DOM 이 달라져(깨어남·에러 화면) 뺐다.

| 사이트 | A | B | B/A |
|---|---:|---:|---:|
| enwiki | 183.2 | 182.5 | 0.996 |
| github | 294.5 | 294.7 | 1.001 |
| yna | 322.0 | 325.2 | 1.010 |
| naver | 3.1 | 3.1 | 1.000 |
| hani | 57.2 | 57.4 | 1.003 |
| kakaocorp | 14.7 | 14.5 | 0.986 |
| korea-kr | 56.4 | 56.5 | 1.002 |
| kowiki | 99.5 | 99.9 | 1.004 |
| google | 7.1 | 7.2 | 1.014 |
| mdn | 26.6 | 26.6 | 1.000 |
| docsrs | 32.7 | 33.4 | 1.021 |
| rustlang | 9.6 | 9.5 | 0.990 |
| cratesio | 0.3 | 0.3 | 1.000 |
| hn | 13.9 | 14.2 | 1.022 |
| bbc | 49.3 | 48.9 | 0.992 |
| apple | 83.8 | 84.1 | 1.004 |
| microsoft | 15.7 | 15.5 | 0.987 |
| d2 | 14.5 | 0.5 | (에러 화면 — 비교 안 함) |
| **합(d2 뺌)** | **1269.6** | **1273.5** | **1.003** |

판정: **멈춤 조건 안 걸림** — 가장 큰 비가 hn ×1.022·docsrs ×1.021(둘 다 1ms 아래 차이). enwiki 182.5 는 ⑦ 목표 158.0(`fdb3b3a` 기준, 3단계 몫)과는 다른 비교다 — 1단계는 시간을 바꾸지 않았다는 것만 확인.

#### 1d — 최소 `attachShadow` (사용자 결정, 2026-12-06)
**결정**: 사용자 "최소 attachShadow 지금" — d2·velog 퇴보를 4단계까지 두지 않고, 그리지 않는 그림자 뿌리를 4단계에서 앞당겨 2단계 전에 넣는다. 4a/4b 는 이 노드 위에 짓는다.

- **노드**: 새 `NodeType` 없이 1b 의 `DocumentFragment` 를 쓴다 — `Document` 의 곁 표 `shadow_roots`(host → `dom::ShadowRoot { root, open }`)·`shadow_hosts`(root → host), `attach_shadow`·`shadow_root`·`shadow_host`. 4a 설계의 `NodeType::ShadowRoot { mode, host }` 대신이다(4a 에서 필요하면 바꾼다 — 지금은 노드 종류 분기를 늘리지 않음). 호스트 자격은 명세 목록(`article`…`span` 18) + 올바른 사용자 정의 요소 이름(`dom::can_host_shadow`), 두 번째 부름·자격 없음은 `NotSupportedError`, `mode` 가 없거나 틀리면 `TypeError`.
- **그리지 않고 관찰하지 않는다**: 뿌리는 부모 없는 조각이라 `roots()` 밖 — 스타일·레이아웃·색인·관찰 모두 모른다. 호스트는 지금처럼 **light DOM 자식**을 그린다(슬롯·평탄 트리·재타기팅·DSD 없음 — 4a/4b, `compat6` 11·12 는 `#[ignore]` 그대로). 뿌리 안 노드는 `isConnected` 거짓(사용자 정의 요소 반응도 없음).
- **JS**: `Element.attachShadow`·`shadowRoot`(열림만, 닫힘은 `null`), 전역 `ShadowRoot`(→ `DocumentFragment`), `host`·`mode`·`innerHTML`(요소 것을 그대로 — 본문 문맥 파싱)·`delegatesFocus`/`slotAssignment`/`clonable`/`serializable`/`activeElement` 상수, `getRootNode()` 는 뿌리, `{composed:true}` 는 호스트를 건너 문서. 노드 상한(D11) 셈.
- **DOM 규칙**: 명세의 "host-including inclusive ancestor" — 호스트(또는 그 조상)를 자기 그림자 트리에 넣으면 `HierarchyRequestError`(`check_insert` 가 뿌리 → 호스트를 건너 오름; 깊이는 트리마다 따로). 호스트를 묘비로 만들면 뿌리도, 복제는 뿌리를 안 가져감(`clonable` 거짓).
- **테스트**(1608 → 1611): `mb-dom` `attach_shadow_makes_one_unrendered_root_per_valid_host`, `js_api` `attach_shadow_makes_an_unconnected_root_on_valid_hosts`, `actions` `a_shadow_root_is_not_rendered_and_the_host_keeps_its_light_dom`. 옛 단언 하나(`custom_element_defined_after_parse_…` 의 `typeof attachShadow` `undefined` → `function`)를 고침.
- **코퍼스** `r6-dom-1d`(`verify.sh --base r6-dom-1c --corpus-base r6-dom-1c --added-tests --base-columns --corpus`, 오프라인 — 1–4 통과, 비교는 아래 차이로 종료 코드 1): **새로 닿지 않음 0**. 요소 diff 는 두 곳만 — **d2 돌아옴**(에러 화면 Back·Reload −2, 글 목록·구독 등 +89, ① 0/1 → 1/1) · **velog 돌아옴**(+14, ① 0/2 → 1/2 — `r6-base` 의 10 보다 "이번 주" 고르기 4 가 더 있음). mdn·docsrs 는 `elements.txt` 같음(light DOM 그대로 — `observation.txt` 는 `eN` 번호와 콘솔 줄만): mdn 콘솔 에러 24 → 5(Lit 요소 14개의 `attachShadow` 에러가 사라지고 남은 건 오프라인 캐시가 거절한 Glean POST·`whoami`), `dom_nodes6` 3581 → 3932(그림자 내용), docsrs `rustdoc-topbar` 에러가 사라져 첫 에러가 원래 있던 `menu.js` 페이지 버그로.
- 지표(`r6-dom-1c` → `r6-dom-1d`): ① 7/20 → **6/20** · ②′ hidden 0 · offscreen_x 1 → **3**(velog "이번 주" 고르기 2 — 돌아온 velog 의 새 요소) · `intercepted6` 80 → **87**(velog 7 — `r6-base` 때 5) · ②s 4/8 → 5/9(velog 1/1) · ③ classic 그대로 · module 8/19 그대로 · dynamic 43/75 → **46/78** · ④ 6차 목록 첫 줄 2 → **0**, 어느 줄 3 → **1**(apple `ResizeObserver`) · ⑤ 7/12 그대로 · ⑥ 0/9 그대로(DSD 는 4a).
- 시간: 레이아웃·스타일 코드를 건드리지 않아(DOM 곁 표·`check_insert`·JS 만) 재지 않음.

---

## 2단계 — 앱 깨우기

### 목표
깨어난 앱이 멈추지 않게 하고(MO), 막힌 캐시를 한 번 보충해 1·2단계 효과를 잰다. #418 은 시간을 정해 조사한다.

### 세부 항목
- **2a `MutationObserver`**(D3 A — C 면 껍데기 지우기만):
  - 등록은 노드별(`BTreeMap<NodeId, Vec<Registration>>`), `subtree` 는 조상 걷기.
  - 훅 자리(리뷰 4): **트리 변경 API**(삽입·삭제·`innerHTML`·`textContent` 대입·조각 펼치기)와 **콘텐츠 속성 API**(`setAttribute`·`removeAttribute`·`toggleAttribute`·반사 설정자·`style` 속성·`dataset`·`classList`) — `Document` 내부가 아님. 그래서 엔진이 상태를 속성에 쓰는 곳(타이핑의 `value` — `state/editing.rs` 26·55·`state/ime.rs` 212, 체크 토글의 `checked` — `js/boot/activation_boot.js` 30)은 기록을 내지 않는다(Chrome 은 IDL 상태라 안 냄).
  - 기록은 `dom` 과 따로인 `RefCell` 큐에 `NodeId` 로 — Rust 훅은 `dom.borrow_mut()` 를 쥔 채 돌므로 JS 감싸기는 **전달 때**.
  - 전달: 마이크로태스크 하나로 묶음(명세 "mutation observer microtask"), `takeRecords`·`disconnect`·옛 값. 상한은 D11.
- **2b `ResizeObserver`**: 레이아웃 뒤 관찰 요소의 content box 가 바뀌면 다음 rAF 전에 전달(`IntersectionObserver` — `js/boot/platform_boot.js` 326 와 같은 자리). 관찰 중이면 `next_frame_delay` 가 프레임을 요청하고 에이전트 settle 이 그것을 기다림. 고리 상한: 프레임당 한 번.
- **2c #418 조사**(시간 상한 1일): 서버 HTML 첫 화면 트리와 수화 직전 우리 DOM 을 노드 단위로 비교(오프라인 캐시, hani·velog·d2) — 공백 글자·`<head>` 요소 위치·속성 직렬화·자동 닫힘. 원인이 작으면 이 단계 끼워 넣기로, 크면 7차 후보로 기록. 주석 가설은 기각됨(캐시 HTML 주석 0).
- **2d 표적 보충**(D1): 2a 뒤 미스 목록 → 보충 → `r6-wake-sup`·`r6-base-sup`(보충 뒤 옛 엔진). 사이트별 양파 3겹(daum·kakaocorp·velog·enwiki), 겹마다 라벨.

### 설계 결정 (2단계)
- 보충은 **한 번**(5차 D1 과 같음). 양파 겹이 새 요청을 내면 그 겹은 `ok*` 로 남기고 기록.

### 테스트 (2단계)
`compat6` 8·9. MO 단위(속성 필터·옛 값·`subtree` 밖 무시·`disconnect` 뒤 무시·`takeRecords`·타이핑과 체크 토글은 기록 없음·전달 상한), RO 단위. 퍼저는 레이아웃 경로 변경 없으면 생략(2b 는 레이아웃 뒤 읽기만).

### 측정·완료 기준 (2단계)
라벨 `r6-wake-2a`·`-2b`·`r6-wake-sup`·겹 라벨. 기대: kakaocorp 숨김 풀림(보충 뒤), enwiki `link:main page`(보충 성공 시). ③ 동적·모듈 완주 수 상승. 새로 닿지 않음 0. D11 상한 걸림 0.

### 위험 (2단계)
- MO 가 켜지면 **지금까지 조용히 멈춰 있던 앱들이 깨어난다** — 요소 diff 가 클 수 있다(좋은 쪽이 기대지만 판정 필요). MO 폴백 번들 11 곳.
- 보충 청크가 404(해시 바뀜)면 kakaocorp 는 잴 수 없다 — D1 B 로 갈지 사용자에게.

### 노력 (2단계)
6일(2a 4 · 2b 0.5 · 2c 1 · 2d 0.5 + 양파).

### 결과 (2단계, 2026-12-06)
작업 세션 하나가 2a → 2b → 2c 를 이어서 하고 2d 앞에서 멈췄다(실사이트 방문은 사용자 승인 뒤). 단계마다 `MB_NET_CACHE_OFFLINE=1 scripts/verify.sh <라벨> --base <앞 라벨> --corpus-base <앞 라벨> --added-tests --base-columns --corpus`(오프라인 — 1–3 단계 통과, 코퍼스 비교는 아래 차이로 종료 코드 1).

| 부분 | 커밋 | 테스트 | 라벨 | 요소 diff(앞 라벨 대비) | 새로 닿지 않음 |
|---|---|---|---|---|---|
| 2a `MutationObserver` | `2b14ede` | 1611 → 1626 | `r6-wake-2a` | **없음**. kakaocorp: Nuxt 앱이 깨어나 녹화 때 요청한 적 없는 청크 2(`_nuxt/40bfd0a.js`·`d8fba5e.js`)를 요청 → 오프라인 미스 1 → 3, `ChunkLoadError` 한 줄(2d 보충 대상). mdn 은 Glean 핑 UUID(OS 난수)만 다름 — 잡음 | 0 |
| 2b `ResizeObserver` | `28c2a89` | 1626 → 1628 | `r6-wake-2b` | apple: `globalheader.umd.js` 의 `ResizeObserver is not defined` 사라짐(④ 어느 줄 해소). **hani**: Swiper 캐러셀이 깨어남 −1 +10(페이지 단추 "1–5페이지로 이동"·`clickable` 2, "Previous slide" 빠짐) — 미도달 50 → 46. korea-kr: Swiper 루프 경고 한 줄, 요소 같음(`eN` 번호만) | **2 — 슬라이드 교대**(아래) |
| 2c #418 조사 | (코드 없음) | — | — | — | — |
| 429 재시도(D1) | (이 문서 커밋) | 1628 → 1629 | — | 보충 도구만(`net::survey_refetch`) — 코퍼스 출력 안 바뀜 | — |

- **2a 구현**: 기록은 `js/mutation.rs` 의 따로인 `RefCell`(관찰자별 `VecDeque`, 등록은 `BTreeMap<노드, Vec<등록>>` + 문서 등록 하나)에 `NodeId` 로 — 훅은 `element.rs` 의 스크립트 변경 훅(삽입·삭제·교체는 `insert_recorded`/`replace_recorded` — 옛 부모·조각에서 나가는 기록 먼저, `innerHTML`·`textContent` 는 기록 하나, 속성·`classList`(`toggle` 은 바뀔 때만)·`style`·`CharacterData.data`). JS 감싸기는 전달 때(`boot/mutation_boot.js` — 기록 목록을 JSON 한 줄로 넘겨 부트스트랩이 붙잡은 `JSON.parse`). 관찰자가 하나도 없으면 훅은 기록 계산을 건너뜀. **엔진 상태 쓰기는 기록 없음**: 타이핑 `value` 는 원래 `Document` 를 직접 씀, 클릭의 `checked` 토글과 `checked`/`selected` 프로퍼티 세터는 새 `__mb_elem_{set,remove}_attribute_state` 쓰개로(`dialog.open`·`details` 토글은 Chrome 처럼 콘텐츠 속성이라 기록함). 근사(함정 문서에 적음): 일시 등록 없음, `observe(document)` 는 문서 뿌리 아래만(문서 자체의 `childList` 없음), 떨어진 문서는 기록 없음. 껍데기(`dom_globals_boot.js`)는 지움.
- **D11 상한**: 체크포인트(`exec.rs` `drain_microtasks` 한 번 — 모듈 평가의 작업 고리도)당 전달 100회·관찰자당 기록 10,000·작업 100,000(넘으면 남은 작업은 다음 프레임 — `has_microtasks_left` 가 `has_pending_work`·`next_frame_delay` 에). 콘솔 한 줄씩. **코퍼스 걸림 0**(2a·2b 모두 — `MutationObserver:`·`microtasks in one checkpoint` 줄 없음).
- **2b 구현**: `platform_boot.js` 의 IO 옆, 호스트가 레이아웃 뒤 IO 바로 앞에 `update_resize_observers`. `ElementRect` 에 내용 상자(패딩 왼쪽·위, 내용 폭·높이) 넷을 더해 `contentRect`·`contentBoxSize`·`borderBoxSize`·`devicePixelContentBoxSize`(DPR 1). 상자 없는 요소(인라인·안 그려짐)는 0×0, 첫 확인은 늘 보고(−1×−1에서 시작), 프레임당 한 번(명세의 깊이 고리 없음). 확인 안 된 관찰·이번 프레임의 전달이 있으면 `next_frame_delay` 0 이고 에이전트 `settle` 은 가까운 타이머처럼 기다린다. 레이아웃 경로는 안 바뀜(읽기만) — 퍼저 생략.
- **2b 의 "새로 닿지 않음" 2 — 판정: 정상(슬라이드 교대), 사용자 수용(2026-12-06, 메인 세션 "수용")**: 둘 다 Swiper 캐러셀이 깨어나 다른 장을 보이게 된 것이다. korea-kr `#swiper-wrapper-a2883…/li[1]/a[1]` "2027년 예산안 … 바로가기" 가 잘렸지만 **같은 이름의 루프 복제본** `li[4]/a[1]` 이 대신 닿는다(전엔 반대). hani `#swiper-wrapper-9a21…/div[1]/a[1]` "필사책 스마트스토어" 가 잘리고 `div[2]` "체험구독 이벤트" 가 닿게 됐다(두 장짜리 — Chrome 도 한 번에 한 장). 같은 hani 의 다른 캐러셀(`186c…`)은 8 링크가 새로 닿아 hani 미도달은 50 → 46. 4차 1b 의 갤러리 슬라이드처럼 완료 기준(0)의 글자와 어긋나므로 사용자에게 물었고, **받아들였다**: 둘 다 그 순간 실제 브라우저에서도 닿지 않는 캐러셀 장이라 앱을 깨운 데서 온 회귀가 아니다. 2단계 멈춤 검사의 "ours" 회귀 수에서 뺀다(2단계 새로 닿지 않음 ours = 0).
- **2c #418 — 결론: 엔진 원인 없음(캐시 날짜)**, 끼워 넣기 0. 지금 #418/#425/#423 이 나는 곳은 **hani 하나**(d2·velog 는 1a·1c·1d 뒤 하이드레이션이 끝까지 감). 진단(임시 — 저장소 밖 캐시 사본에서 문서 머리에 계측 스크립트를 넣어 오프라인 재생, 되돌릴 것 없음): `Error` 를 감싸 #418/#425 가 만들어질 때 마지막으로 읽힌 글자·`nextSibling`/`firstChild` 고리를 찍었다. #425 는 `div.index_date` 의 **"2026.11.26 목"**(녹화한 날의 서버 HTML) 대 클라이언트가 그린 오늘 날짜, #418 아홉은 모두 사이드 배너 카드("오늘의 운세" 뒤) 자리. 같은 계측에 `Date` 를 녹화 시각(2026-11-26 14:37:06 GMT — 캐시 `date` 머리)으로 돌리자 **#418·#425·#423 이 모두 사라졌고** 요소는 274 그대로 — 두 불일치 모두 날짜에 따라 다르게 그리는 앱이 오래된 캐시 HTML 위에 깨어난 것이다. 실사이트(서버·클라이언트 같은 날)에선 안 난다. 공백·`<head>` 위치·속성 직렬화·자동 닫힘 가설은 이 진단에서 볼 일이 없었다. 7차 후보로 남길 것은 **측정 쪽** 하나: 코퍼스 재생 때 가상 시계의 시작을 캐시 문서의 `date` 머리로 맞추는 선택(정의 변경 — D8 같은 사용자 결정 몫).
- **429 재시도(D1, 0단계가 남긴 것)**: `net::survey_refetch` 가 429 를 **한 번만** 다시 — `Retry-After`(초 또는 IMF 날짜, 없거나 못 읽으면 60초) 뒤, 120초(`SURVEY_MAX_RETRY_AFTER`)를 넘으면 다시 안 함(429 그대로). 감시 시간 `REFETCH_LIMIT_SECS` 45 → 200(30 + 120 + 30 초). 테스트 `retry_after_reads_seconds_and_http_dates_and_caps_the_wait`.
- 지표(`r6-dom-1d` → `r6-wake-2a` → `r6-wake-2b`, 오프라인): ① 6/20 · 6/20 · 6/20 · ②′ hidden 0 · 0 · 0, offscreen_x 3 · 3 · 3, `intercepted6` 87 · 87 · **91**(hani 페이지 단추 4 — `intercepted:other`) · ②s 5/9 그대로 · ③ classic 그대로 · module 8/19 그대로 · dynamic 46/78 · **46/80**(kakaocorp 3/4 → 3/6 — 받지 못한 청크) · 46/80 · ④ 6차 목록 첫 줄 0 · 0 · 0, 어느 줄 1 · 1 · **0**(apple `ResizeObserver`) · ⑤ 7/12 · **9/12** · 9/12 · ⑥ 0/9 그대로 · D11 상한 걸림 0 · 0.
- 시간: 스타일·레이아웃 코드를 안 건드려(2a 는 JS 훅·관찰자 없으면 건너뜀, 2b 는 레이아웃 뒤 읽기) 1d 처럼 재지 않음.

#### 2d 표적 보충 — 결과 (2026-12-06)
- 목록은 `r6-wake-2b` 의 미스에서 N6 거르개로 만들었다(`scripts/compat-corpus.sh refetch-list r6-wake-2b` — 오프라인, `compat-cache/corpus/r6-wake-2b/refetch-list.tsv`, 커밋 안 함): **61 URL · 31 호스트**, search.naver.com 0. 거르개가 뺀 것 29(yna 21 등).
- 방문 규칙(D1): 한 번만, robots.txt 새로 확인(막히면 `blocked`), GET 만, 순차·2초 간격, 설명형 UA `MiniBrowserCompatSurvey/6 (+https://github.com/Electornic/mini-browser)`, 200 일 때만 덮기, 429 는 재시도 한 번(`Retry-After` 뒤, 120초 넘으면 안 함), 403 은 `failed`. 도우미 실행 감시 시간은 200초(요청 하나는 30초 — 429 재시도를 기다릴 자리).
- **실행**: 사용자 승인("보충 진행") 뒤 **메인 세션이 사용자 요청으로 직접 돌렸다**(작업 세션의 실행은 Claude Code 자동 모드 권한 검사가 막음 — 승인이 다른 세션을 거쳐 와서). 같은 명령, 같은 목록 한 번. 결과(`refetched.tsv` 마지막 61 줄): **200 저장 31** · 404 7(kakaocorp Nuxt 청크 `40bfd0a.js`·`d8fba5e.js` 2 — 유지, github 그림 5) · robots 막힘 8(hani 4 — `api/auth/check-session`·`api/sitemap`·criteo·crwdcntrl, korea-kr 1, mdn `whoami` 1, microsoft 2) · korea-kr 전체 시간 초과 1(`rum.beusable.net`). 429 0.
- **D1 B(kakaocorp 문서부터 다시)**: 청크 404 뒤 메인 세션이 사용자에게 물었고, 14:25:52–14:27:03(KST) 에 kakaocorp 문서·청크·API 13 줄을 다시 받았다(`refetched.tsv` 254–266 — 이 작업 세션이 돌린 것 아님). 그래서 라벨마다 kakaocorp 캐시가 다르다: `r6-wake-sup`(14:25:06 측정)은 **D1 B 전**, `r6-base-sup`·`r6-wake-supb`·`r6-onion-1` 은 **D1 B 뒤**.

| 라벨 | 엔진 | 캐시 | 무엇 |
|---|---|---|---|
| `r6-wake-sup` | `4ae027d`(2단계 2c 끝) | 보충 뒤 · kakaocorp D1 B 전 | 보충 효과 |
| `r6-base-sup` | `f9e1179`(`r6-base` — 임시 작업 트리, 지움) | 보충 뒤 · D1 B 뒤 | ③④·②′ 의 기준(D9) |
| `r6-wake-supb` | `4ae027d`(임시 작업 트리, 지움) | 보충 뒤 · D1 B 뒤 | 양파 전 — kakaocorp 의 캐시 몫과 엔진 몫을 가름 |
| `r6-onion-1` | 이 커밋 | 보충 뒤 · D1 B 뒤 | 양파 1겹(velog·daum) |

- **보충 효과(`r6-wake-2b` → `r6-wake-sup`, 엔진 같음)**: 요소 diff 는 enwiki −48 +563(`load.php` 2 가 차서 둘러보기 상자·각주 되돌아가기 — `Jump up`·브라우저 목록 상자 링크) · kowiki −104 +64(`load.php` 3 — 같은 줄기, 닿지 않음 9 → 4) · hani +4(광고·추적 스크립트 — 미스 14 → 7). **새로 닿지 않음 0**. 동적 46/80 → **70/94**(bbc 2/5 → 5/5 · hani 11/23 → 20/24 · kowiki 0/3 → 4/10 · enwiki 1/3 → 4/8 · velog 1/2 → 2/2 · daum·yna·korea-kr·kakaocorp +1). `intercepted6` 91 → **89**(kowiki −5 · enwiki +3). velog: RSC 4 개가 캐시에 들어와 에러 문구가 "캐시에 없음" → `cannot read property 'get' of undefined` 로 바뀜(= 아래 1겹). enwiki·kowiki: 깨어난 `load.php` 가 새 `load.php` 를 요청(`ok*` — 보충은 한 번, D1) — enwiki 콘솔 `Failed dependency: mw.config.values.wbRepo` 한 줄. mdn 은 Glean UUID 잡음.
- **옛 엔진 `r6-base-sup`**(`r6-base` 대비): daum 요소 0 그대로(1a 전 엔진), kakaocorp 요소 2 그대로(MO 없음 — Nuxt 가 안 깨어남), 나머지는 보충 몫(enwiki 492 → 1020 · kowiki 997 → 963 · hani 265 → 269 · 동적 45/75 → 67/89). **값**: ① 6/20(naver·daum·hani·kakaocorp·velog·enwiki) · ②′ hidden 0 · offscreen_x 1 · `intercepted6` **44** · ③ 클래식 259/270 · 모듈 8/19 · 동적 67/89 · ④ 6차 목록 첫 0 · 어느 줄 4. → **②′ 목표 "intercepted ≤ `r6-base-sup`" 의 수는 44**(판정은 `r6-final`). 지금 엔진은 89–98 — 늘어난 것은 거의 1단계에서 깨어난 daum(+39~45)과 hani·velog·kakaocorp 의 새 요소다(새로 닿지 않음은 단계마다 0). 이 창을 어떻게 볼지는 3·4단계 뒤 판정 때 다시 적는다.
- 처음 `r6-base-sup` 시도는 버렸다: `target/` 안에 `git archive` 로 풀어 돌렸더니 옛 스크립트의 `ROOT=$(git rev-parse --show-toplevel)` 이 메인 저장소를 가리켜 **HEAD 바이너리**로 잰 것 — 진짜 `git worktree`(자기 최상위·자기 `target/`)와 캐시 사본(`cp -c`)으로 다시 쟀다. 다음에 옛 엔진을 잴 때도 작업 트리 + `MB_NET_CACHE`·`compat-cache/corpus` 를 그 안에(무시 경로) 두고, 끝나면 라벨 폴더만 옮긴다.

### 2단계 양파 기록

겹 세기는 5차 규칙(그 사이트의 첫 막힘에 걸린 API 가 들어간 실행만 겹). 사이트당 3겹. 표 밖 예산 단계당 2.

| 라벨 | 사이트 | 전 → 후 | 더한 것(표 밖?) | ① 기대 컨트롤 | 겹 | 멈춘 이유 |
|---|---|---|---|---|---|---|
| `r6-onion-1` | velog | 보충 뒤 Next 라우터 `n.headers.get` 에서 `cannot read property 'get' of undefined` ×4(RSC 미리 받기 실패) → **콘솔 에러 0** | `fetch` 응답 `headers`(읽기 전용 — 표 밖 **1/2**) | 1/2 그대로(`button:로그인`) | 1 | **2겹 = 측정 벽**: 로그인 단추는 `currentUser` 그래프QL 이 끝나야 그려짐(`isLoading` 동안 `HeaderSkeleton`). 그 호출부가 `new Headers(...)`(전역 `Headers` 없음 — 표 밖) — 캐시 사본에 `Headers` 를 흉내 내 넣으면 POST 를 보내지만 **오프라인 캐시는 GET 만**(녹화도 POST 안 보냄) → 거절 → React Query 재시도 타이머(1초+ — settle 지평 50ms 밖) 동안 뼈대. 전역 `Headers` 를 넣어도 코퍼스 ① 은 안 움직임 → 안 넣음(사용자 결정 몫으로 남김) |
| `r6-onion-1` | daum | 헤더(검색창·메일 GNB)가 아예 없음, 콘솔은 광고 에러 2 뿐(`na.min.js` `location`, AdSense `not a function`) → **헤더 그려짐** | `HTMLElement.prototype.focus`/`blur`(표 밖 **2/2**) — 헤더의 검색 상자 Svelte 액션 `g=function(t){t.focus()}` 가 `not a function` → `<svelte:boundary>` 가 잡고 헤더 전체를 지움(진단: 캐시 사본에 경계 `onerror` 계측) | **1/4 → 4/4** | 1 | 해소. 요소 232 → 244, `intercepted6` 39 → **45**(새 헤더 GNB 링크 6 — `a.link_service` 가 이웃 `a.link_service` 에 가려짐, ours, 원인 미확인 — 레이아웃 몫) · 페이지 높이 4518 → 4810. 다음 겹(같은 진단에서 보임): kamp 동영상 SDK 의 `querySelector([object Object])` — Chrome 도 `SyntaxError`(browser-too), 컨트롤과 무관 |
| `r6-wake-supb` | kakaocorp | `ChunkLoadError`(청크 2 미스) → D1 B 캐시로 Nuxt 앱 완주: 요소 2 → 100 · 동적 4/6 → 7/7 · 콘솔 에러 0 | — (엔진 그대로 — `r6-wake-supb` 는 양파 전 엔진) | **0/3 → 3/3** | 0 | 해소 — **엔진 겹이 아니다**: 2a `MutationObserver` + D1 B 캐시(옛 엔진 `r6-base-sup` 은 같은 캐시에서 요소 2 그대로). 새 요소 중 offscreen_x 2(캐러셀 "다음 슬라이드 보기"·"자동 재생 시작" — ours) · `intercepted6` +3. 새로 닿지 않음 0 |
| — | enwiki | `link:main page` 숨김 그대로(`visibility: hidden`) | — | 2/3 그대로 | 0 | **정의 문제 가능**: 캐시 HTML 의 `<html>` 이 `vector-feature-main-menu-pinned-disabled`(clientpref 아님) — 로그아웃 Vector 2022 는 Main menu 를 사이드바에 고정하지 않고 햄버거 드롭다운(`vector-dropdown-checkbox`)에 둔다. "Main page" 는 그 안이라 **Chrome 첫 화면에도 안 보일 것**(정적 확인 — 실제 Chrome 로 확인 안 함). 보충으로 `load.php` 는 찼고(요소 492 → 1007), 남은 것은 여는 단추 "Main menu"(`clickable` — 이제 보임). 5차 D11 korea-kr 처럼 기대 컨트롤을 여는 단추로 바꿀지 사용자 결정 |

**양파 1겹 측정**(`verify.sh r6-onion-1 --base r6-wake-sup --corpus-base r6-wake-sup --added-tests --base-columns --corpus`, 오프라인 — 1–3 통과, 비교는 차이로 종료 코드 1; 엔진 몫은 같은 캐시의 `r6-wake-supb` 대비): 요소 diff daum +12 뿐(새로 닿지 않음 0) · velog 콘솔 4 → 0 · 나머지 사이트 같음(mdn Glean 잡음). 테스트 1629 → **1631**(+2). 레이아웃 경로 안 바뀜 — 퍼저·시간 생략. D11 상한 걸림 0.

**2단계 지표**(오프라인):

| 라벨 | ① | ②′ hidden/offscreen_x/`intercepted6` | ②s | ③ 클래식 · 모듈 · 동적 | ④ 첫 · 어느 줄 | 견고성 | ⑤ | ⑥ |
|---|---|---|---|---|---|---|---|---|
| `r6-wake-2b` | 6/20 | 0/3/91 | 5/9 | 260/270 · 8/19 · 46/80 | 0 · 0 | 0/0/0 · `[mb-budget]` 0 | 9/12 | 0/9 |
| `r6-wake-sup` | 6/20 | 0/3/**89** | 5/9 | 260/270 · 8/19 · **70/94** | 0 · 0 | 0/0/0 · 0 | 9/12 | 0/9 |
| `r6-base-sup`(옛 엔진) | 6/20 | 0/1/**44** | 3/3 | 259/270 · 8/19 · 67/89 | 0 · 4 | 0/0/0 · 0 | — | 0/9 |
| `r6-wake-supb` | **5/20**(kakaocorp) | 0/**5**/92 | 5/9 | 260/270 · 8/19 · **73/95** | 0 · 0 | 0/0/0 · 0 | 9/12 | 0/9 |
| `r6-onion-1` | **4/20**(daum) | 0/5/**98** | 5/9 | 260/270 · 8/19 · 73/95 | 0 · 0 | 0/0/0 · 0 | 9/12 | 0/9 |

남은 ① 넷: naver(본문 모듈 — 3·4단계 전부터 그대로) · hani(`link:경제` — 5차부터) · velog(위 측정 벽) · enwiki(위 정의 문제 가능). 2b 의 "새로 닿지 않음" 2(슬라이드 교대)는 **사용자 수용**(2026-12-06 — ours 회귀 아님). **결정 대기**: (2) velog 전역 `Headers` 를 넣을지(코퍼스 ① 은 안 움직임 — 표 밖 예산은 2단계 2/2 다 씀) · (3) enwiki 기대 컨트롤을 "Main menu" 여는 단추로 바꿀지(측정 정의 변경) · (4) ②′ `intercepted6` 98 대 기준 44 — 판정은 `r6-final`.

#### kakaocorp 다시 기준 잡기 (D1 B, 2026-12-06)
D1 B(사용자가 메인 세션에서 직접 승인 — "kakaocorp 문서 받기")로 kakaocorp 캐시는 **다른 페이지 스냅숏**이 됐다: `https://www.kakaocorp.com/` → 301(유지), 진짜 문서 `/page/` 200 · 새 Nuxt 청크 8(`_nuxt/css/300cc09.css`·`515768a.js`·`aa2caf2.js`·`bae0b7e.js`·`cd6c80e.js`·`301198b.js`·`7b7239a.js`·`68fd780.js`) · API GET 3(`/api/v2/content/footer`·`/api/v3/content/home`·`/api/v3/search-bar`, `lang=KOR` — 전엔 캐시에 없음). `r6-base`(`intercepted6` = 46, 사용자 확정)의 kakaocorp 은 옛 스냅숏이라 **새 스냅숏 수치와 섞지 않는다** — kakaocorp 은 같은 새 캐시에서 기준 엔진과 지금 엔진을 따로 잰다.

| kakaocorp(새 스냅숏) | 엔진 | 결과 | 요소 | ① | 동적 | 미스 | hidden/offx/`intercepted6` | clipped5b |
|---|---|---|---|---|---|---|---|---|
| `r6-base-sup` | `f9e1179`(기준) | ok | 2 | 0/3 | — | 0 | 0/0/0 | 0 |
| `r6-wake-supb` | `4ae027d`(2단계 2c) | ok | 100 | 3/3 | 7/7 | 0 | 0/2/3 | 6 |
| `r6-onion-1` | 이 단계 끝(`d1cf036`) | ok | 100 | 3/3 | 7/7 | 0 | 0/2/3 | 6 |

- 옛 엔진은 새 스냅숏에서도 요소 2(`MutationObserver` 없음 — Nuxt 가 안 깨어남) → kakaocorp 의 기준 몫은 옛 스냅숏과 같이 **0**. 그래서 46(`r6-base`)·44(`r6-base-sup`) 둘 다 kakaocorp 몫은 0이고 기준이 오염되지 않았다.
- 지금 엔진의 kakaocorp `intercepted6` **3**·offscreen_x **2**(캐러셀 "다음 슬라이드 보기"·"자동 재생 시작")는 모두 새로 깨어난 요소다. ②′ 합계에서 kakaocorp 을 떼면: `r6-wake-supb` 92 → **89**, `r6-onion-1` 98 → **95**(offscreen_x 5 → 3) — 기준 44 와 비교할 수는 이쪽.
- 메인 세션 probe(HEAD, 같은 캐시)의 "intercepted 27(ours 24)"은 `obs_u_intercepted`(가려짐 전체, 5차 정의)라 위 `intercepted6` 와 다른 열이다. 미스 0 · ok · 3/3 · 요소 100 · 동적 7/7 은 같다.

---

## 3단계 — 카운터·성능

### 목표
5차 enwiki 시간 퇴보를 되돌리고(⑦), 카운터로 enwiki 되돌아가기 6·순위 번호·참고문헌 번호를 에이전트에게 보인다.

### 세부 항목
- **3a 레이아웃 복사 없애기**(5.5차 프로파일 H4 — 레이아웃 패스 안 깊은 복사가 yna 41%·github 33%·hani 22%, 과녁 확인): `box_tree::prepare` 가 `StyledNode` 트리를 **값으로 받아 제자리에서** 생성 상자를 끼운다(`needs_copy` 와 깊은 복사 제거). `build_document_view` 는 `styled` 를 소유하고 레이아웃 뒤엔 뿌리 값만 읽으므로(`view/mod.rs` 120–128·181–189) 그 값을 먼저 꺼내 둔다. 소스 검사 `layout_code_iterates_children_only_through_flattened_children` 그대로 통과. 4a 의 인라인 크기 메모·클립 표 키(`pseudo` 표시)는 그대로.
- **3b Bloom**(5.5차 프로파일 H1 — 선택자 매칭이 스타일 패스의 yna 60%·github 79%·korea-kr 53%, 조상 결합자마다 조상을 걸음, 과녁 확인. H5 `getComputedStyle` 전체 다시 스타일은 7차): 요소 캐스케이드에 `Some(filter)` + 규칙마다 한 번 만든 `AncestorHashes`(`rule_index` 에 저장, 의사 요소 경로와 공유 — 331 의 후보마다 다시 만들기 제거). **함정**: 뿌리 호출(`style/mod.rs` 346 `raw_root`)과 문서 뿌리 아닌 부분 다시 스타일은 필터가 비어 있는데 실제 조상이 있다 → 틀리게 거절. 조상을 미리 채운다(의사 요소 경로에 이미 숨은 같은 문제 — 같이 고침). `dom_select::add_element_unique_hashes` 의 낡은 주석 정리. **같이 고칠 것(5.5차 Q1 조사)**: `has_class` 시간의 98% 이상이 조상 걷기라 클래스 검사 자체를 빠르게 하는 것(옛 Q1)은 버리고 이 Bloom 으로 넘겼다. 또 `has_class`·`element_hashes`·`rule_index` 가 `split_whitespace`(유니코드 공백)로 나누는데 HTML 클래스는 ASCII 공백만 가른다 — `split_ascii_whitespace` 로 셋을 함께 바꾼다(골든에 `class="a\u00a0b"` 한 건).
- **3c 카운터·목록**(D6):
  - 파싱: `counter()`/`counters()` 의 이름·스타일·구분자, `counter-reset`/`-increment`/`-set` 값, `list-style` 축약·`list-style-type`. UA: `li{display:list-item}`, `ol,ul{counter-reset:list-item}`, `ul{list-style-type:disc}`, `ol{list-style-type:decimal}`.
  - `style_tree_inner`(`style/mod.rs` 439–535)의 순서: 요소에 들어갈 때 reset → ~~set → increment~~ **increment → set**(CSS Lists 3 — [3단계 결과](#결과-3단계-2026-12-06)에서 바로잡음) 적용(`display:none` 은 건너뜀, `display:contents` 는 셈, `list-item` 은 암묵 `list-item` 증가) → **`::before` 계산**(자기 `counter-increment` 포함 — enwiki 가 기대, 호스트 해시가 Bloom 에 있을 때) → 자식 재귀 → **`::after` 계산** → 나갈 때 이 요소의 자식들이 만든 인스턴스를 꺼냄. 지금의 `generated_content` 를 둘로 나눈다.
  - 상태: `Cascade` 의 `RefCell`(`ancestor_filter` 처럼 — `style/mod.rs` 320·422), **패스마다 새로**(`getComputedStyle`·probe 가 따로 패스를 돌림).
  - 이름·관찰: 계산된 상자 내용(카운터 글 포함, `var()` 포함)에서 이름, `list-style-type` 이 `none` 이 아닌 목록 항목의 마커 글을 관찰 글 앞에.
- **3d 작은 레이아웃**(D10): `-webkit-sticky` 키워드 별칭(`css/properties.rs` 647·`supports.rs` 41), taffy 경계 잎 `width`+`flex-grow`(`measure_boundary` → `legacy_block_layout` 이 선언 폭을 다시 씀 — taffy 의 확정 폭으로 덮음, `legacy_width` 의 `%` 경우처럼 `taffy_bridge.rs` 529).

### 설계 결정 (3단계)
- 3a·3b 는 **동작 변화 0** 이어야 한다(요소 diff 0, 상자 같음) — 시간만 바뀜. 각각 따로 라벨, ⑦ 방식으로 잼.
- 카운터 값의 출처는 스타일 단계 하나(레이아웃이 다시 세지 않음).

### 테스트 (3단계)
`compat6` 10. 카운터 단위(중첩 `reset`·앞 형제 이음·`counters()`·`display:none` 안 셈·`reversed`·`start`·`li value`·의사 요소 자신의 `increment`·패스마다 새 상태), `list-style` 축약(`none outside` 가 마커 지움), 마커가 `li` 안 링크 이름을 안 바꿈. 3a: 기존 레이아웃 테스트 전부 같음 + 생성 상자 있는/없는 문서의 상자 동일성. 3b: Bloom 켠/끈 캐스케이드 결과 같음(무작위 트리·선택자 속성 테스트, 부분 다시 스타일 포함). **퍼저 3만**(3a·3c·3d).

### 측정·완료 기준 (3단계)
라벨 `r6-perf-3a`·`-3b`·`r6-ctr-3c`·`r6-lay-3d`. ⑦: 3b 뒤 enwiki 판정(D9 — 같은 세션 번갈아). **참고 측정(목표 아님)**: 3a·3b 전후로 프레임 재생 타이핑 — `MB_NET_CACHE=$PWD/compat-cache/net MB_NET_CACHE_OFFLINE=1 cargo run --release -p mb-shell --example frame_replay -- https://en.wikipedia.org/wiki/Web_browser '#searchInput' 안녕하세요`, 입력 프레임 중앙값(5.5차 끝 약 186 ms — 레이아웃 약 117·스타일 약 43). 사람이 느끼는 렉에 3a·3b 가 얼마나 닿는지 적는다. 3c: enwiki 되돌아가기 77 → 83, yna·korea-kr 순위 링크 이름에 숫자, 참고문헌 마커 글, 내비 `li` 에 마커 없음. 새로 닿지 않음 0.

### 위험 (3단계)
- 3c 가 걷기 순서를 바꿔 5차 4a 의 생성 콘텐츠가 달라질 수 있다 — 상자 확인(5차 4a 방식).
- 마커 글이 관찰 글을 바꾼다(요소 키는 역할 + 이름이라 `li` 는 대개 키 밖) — 요소 diff 판정.

### 노력 (3단계)
7.5일(3a 1 · 3b 1 · 3c 5 · 3d 0.5).

### 결과 (3단계, 2026-12-06)
작업 세션 하나가 3a → 3b → 3c → 3d → 3c′ 를 이어서 했다. 단계마다 `MB_NET_CACHE_OFFLINE=1 scripts/verify.sh <라벨> --base <앞 라벨> --corpus-base <앞 라벨> --added-tests --base-columns --corpus`(오프라인 — 1–3 통과, 코퍼스 비교는 아래 차이로 종료 코드 1). 실사이트 방문 0. 퍼저 3만(`4dfabc6` — 3a·3c·3d 를 덮음): 레이아웃 30,000 실패 0 · CSS 30,000 패닉 0 · 이미지 30,000 실패 0.

| 부분 | 커밋 | 테스트 | 라벨 | 요소 diff(앞 라벨 대비) | 새로 닿지 않음 |
|---|---|---|---|---|---|
| 3a 레이아웃 제자리 손질 | `b4af68c` | 1631 → 1634 | `r6-perf-3a` | **없음**(동작 0 — 열은 시간만) | 0 |
| 3b 요소 캐스케이드 Bloom | `8ef9a41` | 1634 → 1638 | `r6-perf-3b` | **없음**(동작 0). hani 의 한 번뿐인 잡음은 다시 돌려 앞 값 7 로 돌아옴, mdn 은 Glean UUID | 0 |
| 3c 카운터·목록 | `1334a2f` | 1638 → 1650 | `r6-ctr-3c` | korea-kr −11 +11(순위 링크 이름 앞에 숫자) · enwiki −35 +41(되돌아가기 "a Jump up to: 1"·"b 2" … — 새 링크 6) · kowiki −40 +40(되돌아가기 이름에 "0" — 아래 캐시 공백). 열: `decl_kept` +282 · `parse_only` −110(16 사이트 — `counter-*`·`list-style*` 가 렌더링 속성이 됨) · enwiki `decl_drop_total` 42 → 38 · kowiki 10 → 8 · korea-kr `clip_boxes` 1044 → 1055(순위 `::before` 상자) · 관찰 글 7 곳(마커) | 0 |
| 3d `-webkit-sticky`·경계 잎 폭 | `4dfabc6` | 1650 → 1652 | `r6-lay-3d` | **없음**. 열: kakaocorp `decl_drop_total` 445 → 436 · `_ours` 76 → 67 · `keyword_fallback` 191 → 182(`-webkit-sticky` 9). mdn Glean 잡음 | 0 |
| 3c′ 마커 자리 | `48da0dc` | 1652 → 1653 | `r6-ctr-3c2` | **없음**. 열: github `text_blocks` 190 → 177(3c 전 값) · kowiki 689 → 678 · 관찰 글 둘. mdn Glean 잡음 | 0 |

- **3a 구현**: `box_tree::prepare` 가 `StyledNode` 를 값으로 받아 제자리에서 생성 상자를 끼운다(`needs_copy`·깊은 복사 없앰). 옛 복사 알고리즘은 `box_tree::reference`(`#[cfg(test)]`)로 남겨 기준 구현 — 무작위 300 문서에서 제자리 손질 = 옛 복사. **남은 복사 둘(7차 후보, 이번 범위 밖)**: `container_box_type` 이 상자마다 `node.clone()`(깊은 복사), `BoundaryContent::Node(StyledNode)` 가 사본을 소유한다.
- **3b 구현**: 요소 캐스케이드에 `Some(filter)` + 규칙마다 `AncestorHashes` 한 번(`rule_index` 에 저장, 의사 요소 경로와 공유). 뿌리·부분 다시 스타일의 조상 미리 채우기(의사 요소 경로의 같은 문제도). 클래스 나누기 셋을 `split_ascii_whitespace` 로. 켬/끔 같음 — 무작위 150 문서 × 요소마다의 부분 패스.
- **3c 구현**(D6 A): 파싱 `css/counters.rs`(`counter-reset`/`-increment`/`-set` — `reversed()` 포함, `list-style` 축약·`list-style-type` — 문자열 마커), `content` 의 `counter()`/`counters()` 가 이름·스타일·구분자를 가짐(모르는 스타일·`@counter-style` 이름은 decimal). 상태 `style/counters.rs` `CounterState`(`Cascade` 의 `RefCell`, 패스마다 새로, 인스턴스 상한 1000). `style_tree_inner`: 들어갈 때 카운터 → `::before`·`::after` 매칭 → `::before` 내용 풀기(의사 요소 자신의 `counter-*` 먼저) → 자식 → `::after` 풀기 → 나감. 이름은 계산된 상자 내용(`var()` 포함)에서. 마커는 `GeneratedContent.marker` → `mb-agent` `DomIndex::marker` → 관찰 글(이름엔 안 들어감).
- **문서 바로잡음 — 카운터 순서**: 세부 항목이 "reset → set → increment" 라 했으나 CSS Lists 3 은 **reset → increment → set** 이다(`set` 이 마지막에 이김). 구현은 명세대로.
- **근사 — 목록 항목**: UA 시트에 `li{display:list-item}` 을 넣지 않았다(계산값 지도에 `display` 를 새로 넣으면 레이아웃·캐스케이드가 다 바뀜). 대신 `CounterState` 가 "작성자 `display` 가 없는 `li` 또는 `display: list-item`" 을 목록 항목으로 보고, `ol`/`ul` 의 `list-item` reset·`start`·`reversed`·`li[value]`·UA 글머리(중첩 깊이에 따라 •◦▪)를 안에서 처리한다. 작성자 `display: block` 인 `li` 는 마커 없음(Chrome 과 같음).
- **3d 구현**(D10): `position: -webkit-sticky` → `sticky`(`supports` 도 참). taffy 경계 잎: `NodeBoundary::layout_known` 이 taffy 가 정한 폭과 **taffy 에 넘긴 선언 폭**(`max-width`·`min-width` 로 자른 `width`)의 차이만큼 내용 폭을 고쳐 다시 배치한다 — 패딩·`box-sizing` 이 섞여도 늘어난 몫만 더함(처음 시도 "taffy 폭으로 덮기"는 `content-box` + 패딩 잎을 줄여 ResizeObserver 테스트를 깼다). **줄어듦(shrink)은 범위 밖**: 고정 폭 잎의 min-content 탐침이 선언 폭을 보고해서 taffy 가 줄이지 않는다.
- **`compat6` 10**: `#[ignore]` 뗌. 입력 HTML 을 `<html><head><style>…</style></head><body>…</body></html>` 로 감쌌다 — 감싸지 않으면 조각 뿌리 여럿이 되어 마지막 뿌리만 그려진다([함정](gotchas/dom.md#테스트-html-과-루트)). 단언 글은 그대로. ⑤ 9/12 → **10/12**.

#### 3c 판정 (D6 기준)
- **enwiki 되돌아가기 77 → 83 ✓**: "Jump up" 42 + 묶인 되돌아가기 41(이름 "a Jump up to: 1"·"b 2" …) = 83. 참고문헌 번호 마커 글 48(관찰 "1. "…).
- **korea-kr 순위 링크 이름에 숫자 ✓**(−11 +11 — 같은 링크의 이름만 바뀜).
- **yna 순위 링크 — 바뀜 없음(캐시 공백, 엔진 원인 아님)**: 캐시된 `common.css` 에 `[class*='list-type'][class*='number0'] … .news-con:before{content:counter(number01)}` 류 규칙이 있으나, "많이 본 뉴스"·"오래 머문 뉴스"·"공감 많은 뉴스" 목록(`div.list-type040.number01`)은 핸들바 템플릿을 `cf-api.pfrt.yna.co.kr/awp/v1/recommend/news/{mostview,longstay,…}` 응답으로 채운다 — 이 fetch 들이 오프라인 미스(`misses.tsv`)라 목록이 비어 있다. 7차 보충 후보.
- **kowiki 되돌아가기 이름 "0 2" 류 — 캐시 공백**: kowiki 의 `ext.cite.styles` `load.php` 캐시 항목(`ab0fef8eb5bd4c66.body`)이 Wikimedia 429 에러 쪽이라 `counter-increment` 규칙이 없다 → 캐시된 CSS 로는 "0" 이 맞다. `@counter-style custom-backlink` 는 decimal 로 떨어진다(모델 밖).
- **내비 `li` 에 마커 없음 ✓**: `list-style: none`(축약의 `none outside` 포함)이 마커를 지운다(단위 테스트 `list_style_picks_the_marker_and_none_clears_it`).
- **생성 콘텐츠 회귀 없음 ✓**(위험 1): 세 사이트의 빠진 요소는 모두 같은 링크의 이름 바뀜(짝이 +쪽에 있음), 빠지기만 한 생성 콘텐츠 링크 0. 새로 닿지 않음(`!`) 0.

#### 3c′ 마커 자리 (`48da0dc`)
3c 의 관찰에서 `<li><p>…` 꼴(github 등)이 홀로 선 "•" 줄을 냈다(github `text_blocks` 177 → 190). 3c′: 마커는 항목의 **첫 비지 않은 글 앞**에 붙고, 글이 없는 항목(그림만)은 항목 끝에 홀로, 바깥 항목의 기다리던 마커는 안쪽 항목이 시작될 때 먼저 나간다. 단언 바뀜 0(골든 그대로 — `compat6` 10 의 "1." 유지).

#### ⑦ 시간 — enwiki 판정 **맞춤**
같은 세션 번갈아(A×5 B×5 A×5 B×5 — 각 엔진 10회 최솟값, 빌드·probe 가 안 돌 때, 시작 부하 2.94), 라벨 `r6-t-fdb3b3a-a796cde-8ef9a41`, `style_layout_ms`:

| 사이트 | A `fdb3b3a`(5차 4a 전) | C `a796cde`(3단계 전) | B `8ef9a41`(3b) | B/A |
|---|---|---|---|---|
| enwiki | 239.9 | 297.7 | **209.4** | **×0.873** |
| github | 275.6 | 298.7 | 152.3 | ×0.553 |
| yna | 305.6 | 328.7 | 184.3 | ×0.603 |

목표 B ≤ A × 1.05(= 251.9) → **맞춤**. 0단계의 150.5 ms 기준은 더 쓸 수 없다: 2d 보충으로 enwiki DOM 이 커졌다(요소 A 943 대 B·C 1007) — 같은 캐시에서 같은 세션으로 잰 비율이 판정이다.

#### 참고 — 프레임 재생 타이핑(목표 아님)
`frame_replay` enwiki `#searchInput` "안녕하세요", 입력 프레임 중앙값(ms), 세 번 번갈아:

| 회 | 3단계 전 | 3a | 3b |
|---|---|---|---|
| 1 | 198.9 | 197.6 | 164.7 |
| 2 | 198.9 | 197.4 | 164.9 |
| 3 | 198.0 | 198.1 | 166.7 |

3a 는 타이핑에 거의 안 닿음, 3b 는 약 −17%. 사람이 느끼는 렉은 아직 약 165 ms — 남은 몫은 레이아웃(3a 의 남은 복사 둘·전체 다시 레이아웃)과 H5 `getComputedStyle` 다시 스타일(7차).

- 지표(`r6-onion-1` → `r6-lay-3d` → `r6-ctr-3c2`, 오프라인): ①~④·⑥ **같음**(① 4/20 · ②′ 0/5/98 · ②s 5/9 · ③ 260/270 · 8/19 · 73/95 · ④ 0 · 0 · ⑥ 0/9). ⑤ 9/12 → **10/12**. D11 상한 걸림 0.

---

## 4단계 — Shadow DOM (D5 A)

### 목표
mdn DSD 23 root 의 내용을 에이전트가 보고 누를 수 있게 하고(⑥), `attachShadow` 를 쓰는 페이지(docsrs·mdn Lit)가 끝까지 돈다.

### 세부 항목
- **4a DSD 와 평탄 트리**:
  - (2026-12-06 [1d](#1d--최소-attachshadow-사용자-결정-2026-12-06) 가 뿌리를 먼저 만들었다 — 조각 + `Document` 곁 표 `shadow_roots`/`shadow_hosts`; 아래 `NodeType::ShadowRoot` 는 필요할 때만.) `NodeType::ShadowRoot { mode, host }`(조각을 이음 — 1b), `host → root` 표는 `BTreeMap`. DSD 는 **문서 파싱에서만**(`innerHTML` 은 shadow root 를 안 만듦 — 명세): rcdom 의 `attach_declarative_shadow` 는 `false`(markup5ever `tree_builder.rs` 279–286)라 `<template shadowrootmode>` 가 host 자식으로 남으므로 후처리에서 떼어 내고 내용 조각을 root 로.
  - 선택자: `dom_select.rs` 의 `parent_node_is_shadow_root`·`containing_shadow_host`·`is_html_slot_element`·`is_part` 스텁을 채우고 `assigned_slot`(지금은 `selectors::Element` 의 기본 구현 `None`)을 덮어쓰고 `css/selector.rs` 에서 `parse_host`/`parse_slotted`/`parse_part` 켬, `MatchingContext::with_shadow_host`.
  - 캐스케이드: 범위별 시트·색인(같은 글의 shadow `<style>` 은 한 번만 파싱 — mdn 23 root 에 9 종류). 순서 키는 **(출처·중요도, 문맥, 층, 명시도, 순서)** — Cascade 5: 문맥(shadow 안 / 밖)이 층보다 앞이고, 보통 선언은 바깥 문맥이 이기며 `!important` 에서 뒤집힌다. `js/sheet_list.rs` `sources` 가 shadow `<style>` 을 문서 시트로 모으지 않게.
  - 걷기: `style_tree_inner` 가 평탄 트리(슬롯은 `display: contents`)를 걷고 Bloom 필터도 따라감(3b).
  - **부모 걷기를 평탄 트리로**(확인 목록): `find_activation`·`contents_ancestor_href`·링크 판정·`reach::hit_reaches`·`:hover`/`:focus-within` 사슬·`inert`/`aria-hidden`/`lang` 상속·`js/insertion.rs` `connected()`(145)·`MAX_DOM_DEPTH`(root → host 를 건넘). 호버·포커스 경로(`resolve_relative_path` — 자식 번호)를 `NodeId` 로 — 제품 코드 약 27곳(`state/mod.rs` 11·`state/frame.rs` 7·`style/mod.rs` 4·`state/pointer.rs` 2·`state/events.rs`·`view/{hit,mod}.rs` 각 1) + 테스트 16곳. 5.5차 Q3 를 지킨다: `hover_held_by_wheel`(휠 동안 지난 프레임의 hover 를 붙잡음)과 뷰 캐시 키(`state/frame.rs` 157–158 `hover_path`·`focus_path`)가 같은 뜻으로 옮겨져야 한다(Q3 테스트 셋 그대로 통과).
  - 관찰: `mb-agent/src/index.rs` `visit`·`push_text`·`children` 이 평탄 트리. `ids`·`labels_for`·`aria_labelledby` 는 **트리 범위별**(mdn 필터 칸이 shadow 안 `id="input"` + `<label for="input">`).
- **4b JS 표면**: `attachShadow`/`shadowRoot`/`host`/`mode`(닫힘은 D5 하위 결정), `slot.assignedNodes()`/`assignedElements()`/`el.assignedSlot`, `slotchange`(MO 와 같은 마이크로태스크 고리·상한), `getRootNode({composed})`(`js/boot/dom_api_boot.js` 682), `js/boot/insertion_boot.js` 143–153·`js/boot/custom_elements_boot.js` 218–232 감싸기 목록에 `ShadowRoot` 메서드, 이벤트: Rust `dispatch_event_inner` 의 조상 사슬이 평탄 트리 + JS `runPath`/`__mb_dispatch_chain` 이 리스너마다 다시 겨눔·`composed`·`composedPath()`. `:defined` 명세대로(`dom_select.rs` 285) + 5차 N5 다시 셈.
- **4c mdn 확인**: Lit 수화(`defer-hydration`)가 도는지, ⑥ 판정(P5 목록). `mdn-button`(shadow `<button><slot>`)이 ⑥ 의 대표 경우.

### 설계 결정 (4단계)
- 레이아웃은 거의 안 바뀐다 — `box_tree::prepare` 가 `StyledNode` 위에서 일하므로 스타일이 평탄 트리를 내면 된다. 히트는 이미 `node_id` 를 들고 있다(`view/mod.rs` `HoverHit`).
- shadow 안 글은 관찰의 신뢰 안 함 블록, 닫힌 root 의 그려진 내용도 관찰에 나옴.

### 테스트 (4단계)
`compat6` 11·12. 선택자(`:host`·`:host()`·`::slotted`·`::part`·범위 밖 규칙이 안 들어감), 캐스케이드 순서(문맥 대 층·`!important` 뒤집힘), 슬롯 배정(이름·기본·늦은 삽입), 이벤트 다시 겨누기·`composed:false` 가 host 에서 멈춤, 범위별 `id`/`label for`, 평탄 트리 부모 걷기(슬롯된 버튼의 활성화·링크 판정·`inert` 상속), 깊이 상한. **퍼저 3만**(걷기·히트 경로).

### 측정·완료 기준 (4단계)
라벨 `r6-sd-4a`·`-4b`·`-4c`. ⑥ 반응 **≥8/9**. mdn `button:html`(슬롯) 그대로 발견 — 깨지면 멈춤. ④ docsrs·mdn `attachShadow` 사라짐. 새로 닿지 않음 0. mdn 시간(23 root) ≤ `2f87f46` × 1.10(⑦ 방식).

### 위험 (4단계)
- 호버·포커스 경로를 쓰는 곳이 초안(약 17)보다 많다(약 27 + 테스트 16) — 4a 가 늘 수 있다. 넘치면 개수 규칙대로 보고.
- **가장 큼 — 걷기·캐스케이드·이벤트·관찰을 동시에 바꾼다.** 하위 부분마다 따로 라벨, mdn·docsrs 외 사이트 요소 diff 0 이 기대(shadow 를 안 쓰므로).
- Lit 이 깨어나면 mdn 의 다음 겹(Lit 이 요구하는 다른 API) — 양파 3겹. 4단계 뒤 보충은 없다(D1) — 새 미스는 `ok*` 로 기록.
- 결정성: 슬롯 배정·root 표 순서.

### 노력 (4단계)
14일(4a 8 · 4b 4.5 · 4c 1.5). 닫힌 root "나"면 +3–4일.


### 결과 (4단계, 2026-12-06)
작업 세션 하나가 4a → 4b → 4c 를 이어서 했다(사용자 "4단계 시작", 출발 `43d7bd1`). 라벨마다 `MB_NET_CACHE_OFFLINE=1 scripts/verify.sh <라벨> --base <앞 라벨> --corpus-base <앞 라벨> --added-tests --base-columns --corpus` — **4a·4b 는 1단계(테스트 이름 다중 집합)에서 멈춘다**: 이름이 바뀐 테스트가 있어서다(4a 둘·4b 하나 — [history.md](history.md#테스트-기준선-이력)). 그 둘은 clippy `-D warnings`·fmt·추적 파일 검사·오프라인 코퍼스·`compat-compare.py --base-columns` 를 손으로 돌렸다(모두 통과, 비교는 아래 차이로 종료 코드 1). 실사이트 방문 0.

| 부분 | 커밋 | 테스트 | 라벨 | 요소 diff(앞 라벨 대비) | 새로 닿지 않음 |
|---|---|---|---|---|---|
| 4a 준비(hover/focus NodeId·평탄 트리 바탕) | `2f21586` | 1653 → 1653 | — | (4a 라벨에 합침) | — |
| 4a DSD·평탄 트리·범위 시트·관찰 | `95d56ee` | → 1670 | `r6-sd-4a` | mdn +6(Search the site · Switch color theme · English (US) · Yes · No · textbox Filter sidebar) · **d2 +1 · velog +1**(아래) | 0 |
| 4b JS 표면·이벤트·`slotchange`·`:defined` | `c7f1d77` | → 1677 | `r6-sd-4b` | mdn +2(`clickable` Yes · No — 아래) | 0 |
| 4c mdn Lit 수화 | `97cd83c` | → 1678 | `r6-sd-4c` | mdn +13(수화된 헤더 메뉴 `clickable` 11 — About·All·CSS·English (US)·HTML·JavaScript JS·Learn·Log in·Theme·Tools·Web APIs · `link` Log in · `link` 40% off Black Friday) | 0(새 `link` Log in 은 `intercepted:other` — ours, 새 요소라 "새로" 아님) |

- **4a 구현**: DSD 는 문서 파싱에서만(`html.rs` `declarative_shadow_root` — 첫 `<template shadowrootmode=open|closed>` 하나, host 가 될 수 있는 요소만, 템플릿 요소는 버림). 평탄 트리는 `mb-dom` `dom/shadow.rs`(`flat_children`·`flat_parent`·`assigned_slot`·`is_connected` — 슬롯 배정은 `revision` 마다 모든 host 를 한꺼번에 메모). 캐스케이드는 `mb-style` `style/shadow.rs`: 요소마다 매칭 범위 넷(자기 트리 · 자기 shadow root 의 `:host`(featureless) · 배정된 슬롯마다의 `::slotted` · 바깥 트리의 `::part` — 둘째 경계부터는 안쪽 host 의 `exportparts` 가 있을 때만), 정렬 키 보통 `(문맥 깊이 역순, 범위, 붙음, 층, 명시도, 순서)`·`!important` `(문맥 깊이, 범위, 붙음, 층 역순, …)` — 바깥 보통 선언이 이기고 `!important` 는 안쪽이 이긴다(층보다 앞). 같은 shadow `<style>` 글은 스레드마다 한 번 파싱(상한 256 종류). `sheet_list.rs` 는 문서 뿌리에서 걸으므로 shadow `<style>` 을 안 모은다. 부모 걷기 확인 목록(활성화·링크 판정·`hit_reaches`·`:hover`/`:focus-within` 사슬·`inert`/`aria-hidden`/`lang`·`connected()`·깊이 상한 root → host) 전부 평탄 트리. hover·focus 는 `NodeId`(Q3 테스트 셋 그대로 통과 — 단언 바뀜 0). 관찰 색인은 평탄 트리 + 트리 범위별 `id`/`label for`.
- **4a 판정 — d2·velog +1 은 명세대로(문서 기대의 전제 오류)**: 세부 항목의 "mdn·docsrs 외 요소 diff 0(shadow 를 안 쓰므로)"는 d2·velog 에 안 맞는다 — 둘은 1d 부터 Next 라우트 안내기(`#__next-route-announcer__`)를 `attachShadow` 로 만든다. 4a 에서 그 shadow 안이 그려지고 관찰되면서, React 포털 컨테이너(위임 click 리스너가 있는 빈 `div`)가 이름 없는 `clickable` 로 나왔다(잘려 보임 — `obs_unreachable_ours` d2 4 → 5, velog 도 +1, "새로 닿지 않음"은 0). Chrome 에서도 같은 요소가 있다. 멈춤 조건("shadow 를 안 쓰는 사이트의 요소 diff")에는 안 걸린다(두 곳은 shadow 를 쓴다).
- **4a mdn 열**: `display_contents` 16 → 30(슬롯) · `dom_nodes6` 3932 → 3703(DSD 템플릿 요소가 빠지고 그 내용은 shadow root 로 — 이 열은 문서 트리만 센다) · `::part()` 막힘 사라짐 · `controls_found` 3/3(`button:html` — 슬롯된 light DOM — 그대로 발견). docsrs `:host` 막힘 3 사라짐.
- **⑥ 의 세 개는 페이지 CSS 가 1280 px 에서 숨긴다(엔진 원인 아님)**: `Toggle sidebar` = `.breadcrumbs-bar mdn-toggle-sidebar{display:none}`(뷰포트 폭 ≥ 67rem 에서 — 좁을 때만 `display:block`), 둘째 `Search the site` = 좁은 화면용 `div.navigation__search` 가 `display:none`, `Clear filter input` = `:placeholder-shown~.button{visibility:hidden}`(빈 필터 칸). 0단계 P5 의 "처음부터 보이는 것"은 DSD 안 컨트롤을 센 것이지 CSS 를 적용해 본 것이 아니었다 — Chrome 1280 px 에서도 이 셋은 안 보인다. 그래서 **⑥ 의 상한은 6/9** 이고 목표 ≥8/9 는 이 목록으로는 닿을 수 없다(아래 판정).
- **4b 구현**: `Document::event_path`(DOM "get the parent" — 슬롯 → shadow root → host, `composed` 가 아니면 대상 자신의 root 에서 멈춤 — 와 항목마다 다시 겨눈 대상) 하나를 JS 디스패처의 모든 진입점(`__mb_dispatch_chain`·`__mb_fire_internal`·자원 이벤트·`dispatchEvent`)이 쓴다. host 는 안쪽에서 온 이벤트를 "대상에서"(phase 2) 받는다. 엔진 이벤트의 `composed` 는 종류별(`change`·`submit`·`reset`·`toggle`·`load`·`error`·`slotchange`·`scroll`·`select`·`cancel`·`close` 등은 아님), `composedPath()` 는 디스패치 동안. Text 대상은 평탄 부모로(슬롯된 글 → 슬롯 — Chrome 과 같음). `assignedSlot`·`assignedNodes`/`assignedElements`(`{flatten}`)·`HTMLSlotElement` 래퍼. `slotchange` 는 마이크로태스크 체크포인트에서 배정 스냅숏을 비교해(큐가 빌 때 — 근사: 명세는 MO 알림 단계), 체크포인트당 100 회 상한(D11 꼴 — 콘솔 한 줄). `ShadowRoot` 의 트리 메서드가 삽입·커스텀 요소 감싸기 목록에 들어가고, 커스텀 요소 후보는 shadow-including 순서(`define` 이 shadow 안 컴포넌트도 업그레이드 — mdn 에 필요). `:defined` 명세대로(`Document::set_custom_defined` — JS 레지스트리가 "custom" 상태를 기록).
- **4b 판정 — mdn +2 `clickable` Yes · No**: 피드백 위젯의 `mdn-button` host 에 Lit 이 붙인 click 리스너(수화가 일부 돎). 명세대로.
- **N5 다시 셈(`:defined`)**: 코퍼스의 `:defined` 규칙 0 그대로, 로드 끝 정의 안 된 커스텀 요소 mdn 0(모듈 5/5 가 다 정의) — 명세로 바꿔도 관찰은 안 바뀐다(4b 요소 diff 가 mdn +2 뿐 — 그것도 `:defined` 원인 아님).
- **닫힌 root(D5 가 — 근사)**: `mode` 만 "closed", `host.shadowRoot` 도 root 를 돌려주고, `composedPath()` 는 닫힌 트리를 숨기지 않는다. `AGENTS.md` 함정 색인·[gotchas/dom.md](gotchas/dom.md#평탄-트리--새-걷기는-flat_childrenflat_parent-호환성-6차-4a4b).
- **그 밖의 근사**: shadow 안 `<link rel=stylesheet>`·`@import` 는 안 읽음(Lit·DSD 는 `<style>`) · 포커스 순서는 평탄 트리 문서 순서(명세의 범위별 순서 아님) · `relatedTarget` 은 다시 겨누지 않음 · 새로 붙는 host 의 **중첩** shadow 트리 안 스크립트는 돌지 않음(직접 넣은 것은 돎) · `getAttributeNames()` 는 이름 순(속성 지도가 `BTreeMap` — 원문 순서 아님. Lit 은 한 요소에 묶인 속성이 둘 이상이면 원문 순서에 기대므로 원문 순서가 알파벳 순이 아니면 잘못 묶일 수 있다 — mdn 수화에서는 문제가 안 보였다).
- **4c 구현 — mdn Lit 양파 1겹**(`r6-sd-4c`): 4b 까지 DSD 를 가진 최상위 컴포넌트(`mdn-color-theme`·`mdn-content-feedback`·`mdn-sidebar-filter`·`mdn-toggle-sidebar`·`mdn-search-button`·`mdn-dropdown` …)는 첫 업데이트가 끝나지 않았다(`hasUpdated` 거짓 — 처리 안 된 Promise 거부라 콘솔에 안 보임; 진단은 `updateComplete` 에 `catch` 를 달아서). 원인 둘: 수화가 `<!--lit-node N-->` 표식 **주석의 `nextElementSibling`**(없어서 `undefined` → `removeAttribute of undefined`), 클라이언트 렌더가 템플릿 속성을 `getAttributeNames()`/`hasAttributes()` 로 걷는다(`not a function`). 더한 것 — **표 밖 2/2**(2단계처럼 짝을 한 항목으로 셈): `Element.getAttributeNames`/`hasAttributes` · `CharacterData.previousElementSibling`/`nextElementSibling`. 그리고 shadow 안 `<dialog>` 의 `showModal` 연결 판정을 shadow-including 으로(4a 확인 목록에서 빠졌던 `popover.rs`). 뒤에 모든 컴포넌트 `hasUpdated` 참.
- **다음 겹(보임, 안 넣음)**: 검색 대화상자 열기 처리기의 `input.select()`(`HTMLInputElement.select` — `not a function`, 대화상자가 열린 **뒤**). 넣으면 표 밖 3/2 — 개수 규칙 한도라 넣지 않았다. ⑥ 의 "Search the site" 반응에는 영향 없음(열림이 먼저).
- **probe 바로잡음(⑥ 반응)**: P5 의 반응 재기가 다시 불러온 페이지에서 `full_snapshot`(아이디를 발급하지 않는 관찰)으로 컨트롤을 찾아 눌러, 화면 아래의 Yes/No 는 늘 `StaleElement` 였다. 아이디를 발급하는 전체 관찰(`observe`, `Scope::Full`)로 바꿨다 — 정의는 그대로(새로 불러와 누르고 `revision` 이 바뀌거나 이동). `r6-sd-4c` 부터 적용.

#### ⑥ 판정 — **못 맞춤**(반응 5/9, 목표 ≥8/9)
| 컨트롤 | 관찰 | 닿음 | 반응 | 메모 |
|---|---|---|---|---|
| Search the site(1) | ✓ | ✓ | ✓ | 검색 대화상자 `showModal`(다음 겹 `select()` 는 그 뒤) |
| Search the site(2) | — | — | — | 좁은 화면용 — 페이지 CSS 가 1280 px 에서 숨김 |
| Toggle sidebar | — | — | — | 페이지 CSS(`display:none` ≥ 67rem) |
| Switch color theme | ✓ | ✓ | ✓ | 드롭다운 — DOM 바뀜 |
| English (US) | ✓ | ✓ | ✓ | 드롭다운 — DOM 바뀜 |
| Yes · No | ✓ ✓ | ✓ ✓ | ✓ ✓ | DOM 바뀜(probe 바로잡음 뒤 잼) |
| Filter sidebar(입력칸) | ✓ | ✓ | — | 글 칸을 누르면 포커스만 — DOM 변경·이동이 없다(정의상 "반응" 아님. Chrome 도 같음) |
| Clear filter input | — | — | — | 페이지 CSS(빈 칸이면 `visibility:hidden`) |

이 목록으로는 관찰 상한이 6/9, 반응 상한이 5/9 다 — 셋은 Chrome 1280 px 에서도 안 보이고, 입력칸은 정의상 반응하지 않는다. 엔진이 할 수 있는 것은 다 했다(보이는 버튼 5 모두 반응). **결정(2026-12-06, 사용자 — "못 맞춤 그대로")**: D9 규칙대로 조정 없이 **못 맞춤**으로 둔다. 동결 목록의 결함(1280 px 에서 페이지 CSS 가 숨기는 셋 · 정의상 반응 없는 입력칸)은 발견으로 남기고, 목록·정의 고치기는 7차 후보.

#### 그 밖 판정
- mdn `button:html`(슬롯된 light DOM) 그대로 발견 ✓(`controls_found` 3/3, 세 라벨 모두).
- ④ docsrs·mdn `attachShadow` 사라짐 ✓ — 1d 부터 이미 0(이번 단계에서 안 바뀜). docsrs 의 첫 에러(`menu.js` `firstElementChild.setAttribute`)는 3c2 와 같다(shadow 무관).
- 새로 닿지 않음 0 ✓(세 라벨). `intercepted6` 98 → 99(mdn 새 "Log in" 링크 — 수화로 생긴 새 요소, ours, 원인 미확인 — 레이아웃 몫).
- shadow 를 안 쓰는 사이트 요소 diff 0 ✓(d2·velog 는 shadow 를 씀 — 위 4a 판정).
- D11 상한 걸림 0 · `slotchange` 상한 걸림 0 · 코퍼스 fail/panic/timeout 0.
- 퍼저 3만(`97cd83c`, `compat-cache/fuzz-6-4.log`): 레이아웃 30,000 실패 0(가장 느림 276 ms, 최대 트리 769) · CSS 30,000 패닉 0 · 이미지 30,000 실패 0. 생성기는 shadow root 를 만들지 않는다 — 평탄 트리의 "shadow 없음" 빠른 길만 덮는다(DSD 생성은 7차 후보).
- ⑦ mdn 시간 **맞춤**: 같은 세션 번갈아(A×5 B×5 A×5 B×5 — 엔진마다 10회 최솟값, 빌드·퍼저가 안 돌 때), A = `2f87f46`(5.5차 끝 — 임시 작업 트리, `CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_STRIP=false`, 캐시는 `cp -c` 사본) · B = `97cd83c`, 라벨 `r6-t-2f87f46-97cd83c`, `style_layout_ms`: **A 27.3 · B 24.4 = ×0.894** ≤ ×1.10. B 는 DSD 23 root 를 그리고(요소 141 → 162) 그래도 빠르다 — 3단계 Bloom·제자리 손질 몫. 임시 작업 트리는 지웠다.

---

## 판정 — `r6-final` (2026-12-06 — 6차 완료, 사용자 확인 "이대로 닫기")

*측정·기록은 작업 세션. **6차 완료 — 사용자 확인 "이대로 닫기"(2026-12-06, 메인 세션), 판정 값 그대로.** 판정 때 정한 것은 아래 [사용자 결정](#판정-때의-사용자-결정-2026-12-06--권고대로-진행) 셋 — 모두 "목표·정의를 판정 때 바꾸지 않는다"(D9, ⑥ 결정 `751e4b0` 과 같은 원칙).*

**측정**: `HEAD` `751e4b0`(엔진 코드는 4c `97cd83c` 그대로 — 그 뒤 커밋은 문서만), 테스트 1678, release, 오프라인(실사이트 방문 0). **같은 엔진 확인**: `scripts/verify.sh r6-final --base r6-sd-4c --corpus-base r6-sd-4c --added-tests --base-columns --corpus` — 테스트 1678 = 1678(더한 이름 0)·clippy `-D warnings`·fmt·추적 캐시 0 통과, 코퍼스(`verify.sh` 4단계가 `MB_NET_CACHE_OFFLINE=1 compat-corpus.sh run r6-final` 을 돌림 — 따로 한 번 더 돌리지 않았다) **요소 diff 0**, `compat-compare.py` 차이는 mdn `console.txt`·`observation.txt` 의 Glean 핑 UUID(OS 난수 — 알려진 잡음) 둘뿐이라 종료 코드 1 은 그 잡음이다. → `r6-final` = `r6-sd-4c`(시간·잡음 말고). ⑤ 는 `compat6_*` 12/12 통과(`#[ignore]` 는 퍼저 긴 실행 3 뿐). 퍼저 3만은 같은 엔진 코드로 4c(`97cd83c`) 때 잼.

**기준 라벨(D9)**: ①②s⑤⑥ = `r6-base`, ③④·②′ = `r6-base-sup`(보충 뒤 옛 엔진 `f9e1179` — kakaocorp 은 D1 B 뒤 새 스냅숏, [아래](#kakaocorp-의-자리-d1-b)). ⑦ = 같은 세션 번갈아 잰 옛 엔진. 목표는 D9(+ 2026-12-06 ⑥ ≥8/9·⑦ 그 밖 `2f87f46`) 그대로, 조정 없음. 합계에서 crates.io 뺌.

| 지표 | 목표(D9) | 기준 | `r6-final` | 판정 |
|---|---|---|---|---|
| 견고성 | panic/timeout/nav-fail 0 · `[mb-budget]` 0 · 퍼저 3만 0 · D11 상한 걸림 0 | `r6-base` 0/0/0 · 0 | **0/0/0 · 0**(ok* 16 · ok 5 · blocked 2 · skipped 2) · 퍼저 3만 세 종류 0(`97cd83c`) · D11·`slotchange` 상한 콘솔 줄 0 | ✅ |
| ① 기대 컨트롤 누락(분모 20) | **≤3** | `r6-base` 6/20 | **4/20**(naver·hani·velog·enwiki) — 참고 열 분모 19(naver 뺌, D2) 3/19 | ❌ **못 맞춤** |
| ②′ hidden(ours, 5b) | 0 유지 | `r6-base-sup` 0 | **0** | ✅ |
| ②′ offscreen_x(ours, 5b) | ≤1 | `r6-base-sup` 1 | **5** — 두 라벨에 다 있는 요소 1 · 새 요소 4(velog 2 · kakaocorp 2) | ❌ **못 맞춤** |
| ②′ `intercepted6`(ours, 6 열) | ≤ `r6-base-sup` | `r6-base-sup` **44** | **99** — 두 라벨에 다 있는 요소 **44** · 새 요소 **55**([분해](#②-분해--두-라벨에-다-있는-요소-대-새-요소)) | ❌ **못 맞춤** |
| ②s 스크롤 도달 | ≥95% | `r6-base` 3/3 | **5/9 (56%)** — 기준 사이트(d2 1 · github 2) 3/3 · 새로 깨어난 daum 시세 띠 2/6 | ❌ **못 맞춤** |
| ③ 클래식 비율(`nomodule` 뺌) | 떨어지지 않음 | `r6-base-sup` 257/268 (95.9%) | **258/268 (96.3%)** | ✅ |
| ③ 모듈 완주 수 | 상승 | `r6-base-sup` 8/19 | **8/19**(그대로) | ❌ **못 맞춤** |
| ③ 동적 완주 수 | 상승 | `r6-base-sup` 67/89 | **73/95** | ✅ |
| ④ 6차 목록 첫 · 어느 줄 | ≤1 · ≤3 | `r6-base-sup` 3 · 4 | **0 · 0** | ✅ |
| ⑤ 행동 시험 `compat6` | 12/12 | `r6-base` 0/12 | **12/12** | ✅ |
| ⑥ mdn shadow 컨트롤 반응 | ≥8/9 | `r6-base` 0/9 | 관찰 6/9 · 닿음 6/9 · **반응 5/9** | ❌ **못 맞춤**(사용자 결정 `751e4b0` "못 맞춤 그대로") |
| ⑦ enwiki | ≤ `fdb3b3a` × 1.05(같은 세션) | A 239.9 | B 209.4 = **×0.873**(3단계 `8ef9a41` — 그 뒤 4단계는 enwiki 를 안 바꿈) | ✅ |
| ⑦ 그 밖 사이트 | ≤ `2f87f46` × 1.10(같은 세션) | 사이트마다 A(합 1012.8) | 판정 13곳 모두 ≤ ×1.000 — 가장 큰 비 naver ×0.967, 합 651.4 = **×0.643**([표](#⑦-그-밖-사이트--같은-세션-번갈아)) | ✅ |

- **못 맞춤 6 행(15 행 중)**: ① · ②′ offscreen_x · ②′ `intercepted6` · ②s · ③ 모듈 · ⑥. 판정 전 "결정 대기"에 올라 있던 것은 ②′ `intercepted6`·⑥ 둘이다 — **②′ offscreen_x(5)·②s(5/9)·③ 모듈(8/19)** 은 단계 표에 값은 있었지만(1d·2단계부터) 판정 전에 못 맞춤으로 읽은 적이 없다. 셋 다 D9 그대로 못 맞춤으로 적는다(조정 없음). offscreen_x·②s 는 `intercepted6` 과 같은 모양이다 — 두 라벨에 다 있는 요소만 보면 offscreen_x 1(≤1)·②s 3/3 이고, 넘친 몫은 모두 새로 깨어난 앱의 요소다(아래 분해). ③ 모듈은 엔진이 아니라 캐시 공백이다(아래).
- **③ 은 D9 대로 "모듈"·"동적" 을 따로 읽었다** — 둘을 합치면 75 → 81 로 오르지만, 판정 때 합쳐 읽는 것도 정의를 고르는 일이라 엄격한 쪽으로 둔다. 모듈 8/19 그대로인 사이트: github 1/6 · apple 1/5 · naver 0/2 — github·apple 은 모듈 청크가 오프라인 미스(github `github.githubassets.com` js 5 · apple `www.apple.com` js 3), naver 는 robots 막힘(D2).
- **바로잡음(옮겨 적기 실수 — 판정 값에는 영향 없음)**: (1) 2–4단계 표의 ③ 클래식 260/270·`r6-base-sup` 259/270 은 crates.io(2/2)를 넣은 합이다 — D9 대로 빼면 258/268·257/268(위 표). 비율 판정은 어느 쪽이든 같다(떨어지지 않음). (2) 2d 결과의 `r6-base-sup` ④ "첫 0 · 어느 줄 4" 는 **첫 3 · 어느 줄 4** 다(`r6-base` 와 같음 — velog `removeAttributeNode`·mdn·docsrs `attachShadow`; 옛 엔진이라 그대로).

### ⑦ 그 밖 사이트 — 같은 세션 번갈아

A = `2f87f46`(5.5차 끝 — 임시 작업 트리, `CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_STRIP=false`, 끝나고 지움) · B = `751e4b0`(HEAD probe 를 따로 복사해 고정). 사이트마다 A×5 → B×5 → A×5 → B×5, 실행마다 `style_layout_ms`(probe 의 5회 최소), 엔진별 10회 최솟값(ms). 같은 캐시(보충 뒤·D1 B 뒤), 오프라인, 그동안 다른 빌드·퍼저·probe 없음 — 1분 load 는 5.35(앞 빌드가 식는 중)에서 3.8–4.9 사이(12코어, probe 자신 포함 — 3단계 판정 때 시작 2.94 보다 높다; 두 엔진을 번갈아 재므로 같은 몫으로 받는다). 라벨 `r6-t-2f87f46-751e4b0`(`times.tsv`, 커밋 안 함). enwiki 는 3단계 값(위)을 인용하고 다시 재지 않았다 — 비교 엔진이 `fdb3b3a` 라 따로 빌드해야 한다.

| 사이트 | A `2f87f46` | B `751e4b0` | B/A | 요소 A·B |
|---|---:|---:|---:|---|
| github | 299.0 | 152.1 | 0.509 | 133 · 133 |
| yna | 327.9 | 185.2 | 0.565 | 391 · 391 |
| microsoft | 15.8 | 10.8 | 0.684 | 73 · 73 |
| bbc | 49.6 | 38.8 | 0.782 | 116 · 116 |
| kowiki | 111.1 | 87.7 | 0.789 | 963 · 957 |
| korea-kr | 57.6 | 45.6 | 0.792 | 132 · 132 |
| apple | 85.0 | 70.8 | 0.833 | 158 · 158 |
| docsrs | 33.3 | 29.0 | 0.871 | 125 · 125 |
| google | 6.9 | 6.4 | 0.928 | 20 · 20 |
| hn | 14.1 | 13.1 | 0.929 | 225 · 225 |
| rustlang | 9.4 | 8.9 | 0.947 | 37 · 37 |
| naver | 3.0 | 2.9 | 0.967 | 9 · 9 |
| example | 0.1 | 0.1 | 1.000 | 1 · 1 |
| **합(판정 13곳)** | **1012.8** | **651.4** | **0.643** | |

**판정에서 뺀 곳 — DOM 이 바뀜(따로 적음)**:

| 사이트 | A | B | B/A | 요소 A·B | 왜 뺌 |
|---|---:|---:|---:|---|---|
| mdn | 27.3 | 24.4 | 0.894 | 141 · 162 | DSD 23 root 가 그려짐(4단계 판정 ×0.894 와 같은 값 — 맞춤) |
| hani | 59.5 | 57.2 | 0.961 | 269 · 278 | Swiper 깨어남(2b) |
| d2 | 15.5 | 13.2 | 0.852 | 89 · 90 | 하이드레이션 끝까지(1a)·라우트 안내기 shadow(1d) — DOM 노드 1608 → 823 |
| kakaocorp | 15.1 | 22.0 | 1.457 | 2 · 100 | Nuxt 깨어남(2a + D1 B) |
| velog | 2.2 | 29.1 | 13.2 | 10 · 15 | 하이드레이션 끝까지(1c·1d) — DOM 노드 363 → 1519 |
| daum | 0.3 | 84.2 | 281 | 0 · 244 | Svelte 앱이 마운트됨(1단계·양파 1겹) |

뺀 곳 중 DOM 이 커진 셋(kakaocorp·velog·daum)은 그릴 것이 생겨 느려진 것이라 비교가 아니다. 판정 13곳의 줄어듦은 3단계(3a 제자리 손질·3b Bloom)의 몫이다(3단계 판정 때 github ×0.553·yna ×0.603 과 같은 크기). 코퍼스 한 번 실행의 `style_layout_ms`(`r6-final` 보고서)는 판정에 쓰지 않는다 — 그 실행은 `verify.sh` 의 빌드·테스트 직후라 apple 136.9 처럼 흔들린다(같은 세션 번갈아는 70.8).

### ②′ 분해 — 두 라벨에 다 있는 요소 대 새 요소

목표를 바꾸는 표가 아니다(판정은 위 99 대 44). 같은 캐시(보충 뒤·D1 B 뒤)의 `r6-base-sup` 과 `r6-final` 을 **요소 키**(`element_keys.txt`)로 짝지었다. 요소마다의 `intercepted6` 은 `unreachable.txt` 의 `intercepted:* ours` 줄에서 라벨로 닿는 것(5b — hani 라디오 7)과 P3 가 browser-too 로 옮긴 것(`summary.txt` "moved by P3" 역할 + 이름 — apple 21 · kakaocorp 21)을 뺀 것이고, 사이트마다 보고서 `obs_u_intercepted6` 와 같음을 확인했다(스크립트는 저장소 밖 — 일회성 후처리).

| | `intercepted6` | offscreen_x | hidden | ②s |
|---|---|---|---|---|
| (a) 두 라벨에 다 있는 요소 | **44** = yna 9 · korea-kr 2 · kowiki 4 · velog 5 · enwiki 15 · apple 8 · microsoft 1 — **요소 키 집합까지 기준과 같다**(기준에만 있던 것 0, 새로 가로채인 옛 요소 0) | **1**(microsoft — 기준과 같음) | 0 | 3/3(d2 1 · github 2) |
| (b) `r6-final` 에만 있는 요소(깨어난 앱) | **55** = daum 45 · hani 4 · kakaocorp 3 · velog 2 · mdn 1 | **4** = velog 2 · kakaocorp 2 | 0 | daum 2/6 |
| 합(판정 값) | 99 | 5 | 0 | 5/9 |

(a) 가 44 = 기준 44 라는 것은 6차가 **기존 요소를 하나도 새로 가로채이게 만들지 않았다**는 뜻이다 — 늘어난 55 는 전부 6차가 처음 그리게 한 요소(daum 0 → 244 · kakaocorp 2 → 100 · velog 10 → 15 · hani 269 → 278 · mdn 141 → 162)에서 나왔다.

(b) 사이트별 — 가로챈 쪽은 probe 표본(`summary.txt` "intercepted sample", 사이트마다 첫 20)에서 본 것, 표본 밖은 "원인 미확인":

| 사이트 | 새 `intercepted6` | 어디 | 가로챈 쪽 · 원인(아는 만큼) |
|---|---|---|---|
| daum | 45 | GNB 링크 6(지도·금융·메일·스포츠·날씨·커뮤니티) · 탭 머리 `clickable` 13(뉴스·스포츠·카페·티스토리·추천·푸드·언론사·종합·영상·멜론 TOP100·박스오피스 …) · 기사 링크 10 · LIVE 2 · 시세 2(코스피·코스닥) · 꼬리말 12 | GNB ← 이웃 `a.link_service`(같은 줄의 다음 링크가 덮음) · 탭 머리 ← `span.img_title`/`span.txt_tit`(같은 머리의 다른 칸) · 기사 링크 ← 이웃 `a.link_item` 의 `div.wrap_thumb`(옆 기사의 썸네일). 모두 "이웃 상자가 덮음" — 상자 폭·위치 오차로 추정(레이아웃 몫). 시세·LIVE·꼬리말은 표본 밖 — 미확인 |
| hani | 4 | Swiper 페이지 단추(`clickable` 1 · "1–3페이지로 이동" 3) | ← 활성 슬라이드 안의 광고 `iframe`. Chrome 은 페이지 단추 층이 슬라이드 위(쌓임 순서 — `z-index`) — 우리 히트 순서에서 iframe 이 위. 2b 에서 깨어난 캐러셀 |
| kakaocorp | 3 | 꼬리말 링크 3(위치정보 이용약관 · 개인정보처리방침 · 청소년보호정책) | 표본 밖 — 미확인(같은 사이트의 캐러셀 21 은 P3 로 browser-too) |
| velog | 2 (+ offscreen_x 2) | "이번 주" 고르기 `clickable` + 그 `svg` — 같은 고르기가 두 벌(한 벌은 가로챔, 다른 벌은 offscreen_x) | ← 다른 벌의 `div.HomeTab_wrapper…responsive_mainHeaderResponsive…`. 반응형 머리 두 벌이 동시에 그려짐 — 한 벌은 Chrome 1280 px 에서 숨었어야(추정 — `@media`·반응형 클래스 몫) |
| mdn | 1 | 수화된 헤더의 `link` Log in | ← 이름 없는 상자 — 미확인(4c 수화로 생긴 새 요소) |

offscreen_x 의 새 4: velog 위 2, kakaocorp 캐러셀 "다음 슬라이드 보기"·"자동 재생 시작"(2단계 D1 B 때부터 — ours). ②s 의 daum 2/6 은 1단계부터 있던 시세 띠(`#stock_257`, `clipped:scrollable` — 굴려도 닿지 않는 4).

#### kakaocorp 의 자리 (D1 B)
kakaocorp 은 2단계 D1 B 로 캐시가 **새 스냅숏**이다([다시 기준 잡기](#kakaocorp-다시-기준-잡기-d1-b-2026-12-06)). `r6-base-sup` 은 D1 B **뒤** 캐시에서 쟀으므로 두 라벨은 같은 스냅숏이다 — 옛 엔진은 거기서 요소 2(`MutationObserver` 없음 — Nuxt 가 안 깨어남)·`intercepted6` 0·offscreen_x 0 이라 기준 44 에 kakaocorp 몫은 0 이다(오염 없음). 지금 엔진의 kakaocorp `intercepted6` 3·offscreen_x 2 는 모두 (b) 새 요소이고 판정 합계(99·5)에 들어 있다. 빼고 읽으면 96·3 — 어느 쪽이든 못 맞춤.

### 판정 때의 사용자 결정 (2026-12-06 — "권고대로 진행")

원칙은 ⑥ 결정(`751e4b0`)과 같다: 판정 때 목표나 정의를 바꾸지 않고, 못 맞추면 "못 맞춤".

1. **velog 전역 `Headers` — 6차에 안 넣음.** 넣어도 코퍼스 ① 이 안 움직인다: 로그인 단추는 `currentUser` 그래프QL **POST** 가 끝나야 그려지는데 오프라인 캐시는 GET 만 재생한다(녹화도 POST 를 안 보냄 — [2단계 양파](#2단계-양파-기록)). 그리고 2단계 표 밖 예산 2/2 를 이미 썼다. **7차 첫 후보**로 남긴다(측정 방식 — POST 를 어떻게 잴지 — 과 함께).
2. **enwiki 기대 컨트롤 — `link:main page` 그대로 판정.** "Main menu" 여는 단추로 바꾸면 ① 이 4/20 → 3/20 이 되어 **판정 때 목표를 맞추게 된다** — D9 가 막는 조정이다. 발견으로 적는다: 캐시 HTML 의 `<html>` 이 `vector-feature-main-menu-pinned-disabled` 라 로그아웃 Vector 2022 는 Main menu 를 햄버거 드롭다운(`vector-dropdown-checkbox`)에 두고, "Main page" 는 그 안이다 — **Chrome 1280 px 첫 화면에서도 안 보일 것으로 의심**한다. 정적 확인만 했고 실제 Chrome 으로 보지 않았다. Chrome 다시 확인과 고치기(5차 D11 korea-kr 처럼 설계 문서 → tsv)는 7차.
3. **②′ `intercepted6` — 쓴 대로 `r6-base-sup` 44 대비 판정**(99 — 못 맞춤). 위 분해 표는 목표 변경이 아니라 읽기 도움이다 — (a) 44 는 기준과 직접 비교할 수 있는 수, (b) 55 의 원인은 7차 레이아웃 후보(아래).

### 발견

- **6차가 기존 요소를 퇴보시키지 않았다**: ②′ 의 세 못 맞춤 수(offscreen_x·`intercepted6`·②s)는 두 라벨에 다 있는 요소만 보면 모두 기준과 같다(1 · 44 · 3/3, 키 집합까지). 단계마다 "새로 닿지 않음 0"(2b 슬라이드 교대 2 는 사용자 수용)과 맞는다. ②′ 목표 꼴(`≤ r6-base-sup` 의 절대 수)은 앱을 깨우는 차수에서 새 요소의 가로채임을 그대로 센다 — 이번 차수의 못 맞춤은 그것이다. 다음 차수에 정의를 바꿀지(예: 짝지은 요소만)는 설계 때 사용자 결정 몫.
- **enwiki 기대 컨트롤 의심**(위 결정 2) · **⑥ 동결 목록의 결함**(1280 px 에서 페이지 CSS 가 숨기는 셋 · 정의상 반응 없는 입력칸 — [⑥ 판정](#⑥-판정--못-맞춤반응-59-목표-89)).
- **③ 모듈 = 캐시 공백**: github·apple 의 모듈 청크가 오프라인 미스 — 2d 보충은 `r6-wake-2b` 미스로 한 번만이었다(D1).
- **`verify.sh` 함정**: `MB_NET_CACHE` 를 내보낸 셸에서 `verify.sh` 를 돌리면 1단계(`cargo test`)의 로컬 테스트 서버 요청까지 오프라인 캐시를 지나 거절된다(첫 시도 — `mb-agent` actions 95 실패, "network connection failed"). 코퍼스 단계는 `verify.sh` 가 스스로 `MB_NET_CACHE`·`MB_NET_CACHE_OFFLINE=1` 을 정하므로 바깥에서 내보내지 말 것(앞 단계들은 `MB_NET_CACHE_OFFLINE=1` 만 줘서 걸리지 않았다 — `MB_NET_CACHE` 가 없으면 캐시가 꺼짐).
- **⑦ 은 넉넉히 맞췄다**: 판정 13곳 합 ×0.643, 하나도 ×1.0 을 넘지 않음 — 6차 목표(×1.10) 안쪽. 5차가 남긴 enwiki 퇴보(×1.16)는 3단계에서 되돌렸다(×0.873).

### 7차 후보 (우선순위는 7차 설계 때 사용자와)

| 후보 | 근거(6차에서 나온 곳) |
|---|---|
| **velog 전역 `Headers`**(첫 후보 — 사용자 결정 2026-12-06) + POST 를 쓰는 앱의 측정 방식 | ① velog `button:로그인` — 2단계 양파 2겹 "측정 벽" |
| **enwiki 기대 컨트롤** — Chrome 1280 px 로 다시 확인 → 정의 고치기(설계 문서 → tsv) | ① enwiki — 판정 결정 2 |
| **⑥ 목록·정의 고치기** | 1280 px 숨김 셋 · 입력칸 반응 정의(4단계 ⑥ 판정) |
| **(b) 가로채임 — 레이아웃 겹침** | daum 45(이웃 상자가 덮음 — GNB·탭 머리·기사 썸네일, 시세·꼬리말은 미확인) · hani Swiper 페이지 단추 위 `iframe`(쌓임 순서) 4 · velog 반응형 머리 두 벌(intercepted 2 + offscreen_x 2) · kakaocorp 꼬리말 3 · mdn Log in 1 · kakaocorp 캐러셀 단추 offscreen_x 2 · daum 시세 띠 ②s 2/6 |
| **`HTMLInputElement.select()`** | mdn 검색 대화상자 다음 겹(4c — 표 밖 한도라 안 넣음) |
| **캐시 공백 보충** | yna 순위 목록(`cf-api.pfrt.yna.co.kr` 추천 API — 3c) · kowiki `ext.cite.styles` 429 항목(3c) · github·apple 모듈 청크(③ 모듈) |
| **레이아웃 남은 복사 둘** | 3a — `container_box_type` 의 상자마다 `node.clone()` · `BoundaryContent::Node(StyledNode)` 사본 소유 |
| **H5 `getComputedStyle` 다시 스타일** + 부분 다시 스타일·레이아웃 · 스크롤 블릿 | 3단계 참고 — 타이핑 한 타 약 165 ms(5.5차 6단계 진단) |
| **DSD 퍼저 생성기** | 4단계 퍼저는 shadow root 를 만들지 않음 — 평탄 트리의 "shadow 없음" 빠른 길만 덮음 |
| hani #418 측정 쪽 — 재생 가상 시계를 캐시 `date` 머리로(정의 변경) | 2c — 날짜에 따라 그리는 앱 × 오래된 캐시 HTML |
| Shadow DOM 근사 | 4b — 닫힌 root 를 열림처럼 · shadow 안 `<link rel=stylesheet>`·`@import` · 범위별 포커스 순서 · `relatedTarget` 다시 겨누기 · 새 host 의 중첩 shadow 스크립트 · `getAttributeNames` 원문 순서 |
| 작은 것(D10 뺀 것 그대로) | `transform-origin` · 마커 상자 그리기 · `@counter-style`(kowiki 가나다) · `adoptedStyleSheets` · IndexedDB · `outerHTML`/`innerText` · `PromiseRejectionEvent` · 의사 요소 `background-image` 미리 받기 · 4차·5차 범위 밖 나머지 |
| 사용자 결정 대기(5.5차에서 넘어옴) | `pub` → `pub(crate)` 좁히기 방식 · 켤 clippy pedantic 규칙 |

---

## 6차 전체 노력·위험 요약

- 합계 **약 37일 상당**: 0(2.5) + 1(7) + 2(6) + 3(7.5) + 4(14). D5 "빼기"면 23일, C 면 약 31일.
- 가장 큰 불확실성: **깨어난 앱의 양파**(daum Svelte 마운트 뒤·kakaocorp 마운트 뒤·mdn Lit 수화 뒤) — 진단이 모두 그 앞에서 멈췄다.
- 가장 넓게 건드리는 변경: 1a 주석(모든 걷기가 무시해야 함)·2a MO(모든 변경 API 에 훅)·4a 평탄 트리(부모 걷기 전부).
- 새 견고성 위험: MO·`slotchange` 고리, 노드 폭주 — D11 의 상한.
- 측정 쪽: 0단계 P2·P3 은 옛 열을 동결하고 새 열로 판정 — 진전과 정의 변경을 섞어 읽지 않는다. ⑦ 은 같은 세션 번갈아 재기.

---

## 진행 표

| 단계 | 상태 | 커밋 | 테스트 수 | 코퍼스 fail/panic/timeout | ① | ②′ ours(6 열) hidden/offscreen_x/intercepted | ②s | ③ classic · module/dynamic | ④ 첫·어느 줄 | ⑤ | ⑥ | ⑦ enwiki ms | 메모 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 5차 끝(`r5-final`) | ✅ | `fcaa09f` · 문서 `19798dc` | 1570 | 0/0/0 · `[mb-budget]` 0 | 6/20 | 0/1/67(5b 도구 열) | 3/3 | 257/268 · 8/19 · 45/75 | 0 · 1 | — | 0/13 | 168.9 | 5차 판정 |
| 5.5차 끝(`r55-q3`) | ✅ | `2f87f46` | 1579 | 코퍼스 출력 = `r5-final`(`r55-base` 대조) | 6/20 | 0/1/67 | 3/3 | 그대로 | 0 · 1 | — | 0/13 | 0단계에서 다시 잼 | 출발점 — 파일 분리·툴체인·빠른 수정 Q2·Q3·Q4′(시간만 바뀜) |
| 0 측정 정비 | ✅ | `f9e1179` | 1584(+5, `#[ignore]` 골든 12 따로) | 0/0/0(옛 열 = `r55-q3`) | 6/20 | 0/1/**46**(6 열, 사용자 확정) | 3/3 | 그대로 | **3 · 4**(6차 목록) | 0/12 | 0/9 | 177.9(`fdb3b3a` 150.5) | `r6-p0` = `r6-base`(옛 열·새 열 모두, 시간 말고) |
| 1 DOM 기초 | ✅ | `8666330` · `c12e72f` · `340aa2e` | 1608(`compat6` 5 `#[ignore]` 남음) | 0/0/0 | **7/20** | 0/1/**80**(daum 깨어남 +39) | 4/8(daum 새로 6) | 258/268 · 8/19 · 43/75 | **2 · 3** | 7/12 | 0/9 | 182.5(같은 세션 A 183.2 — ×1.00) | d2·velog = Next 라우트 안내기 `attachShadow` 에러 화면 → 1d |
| 1d 최소 `attachShadow` | ✅ | `77ae2f5` | 1611 | 0/0/0 | **6/20** | 0/**3**/**87**(velog 돌아옴) | 5/9 | 258/268 · 8/19 · **46/78** | **0 · 1** | 7/12 | 0/9 | 안 잼(레이아웃 안 바뀜) | 사용자 "최소 attachShadow 지금" — 4단계에서 앞당김, d2·velog 돌아옴 |
| 2a `MutationObserver` | ✅ | `2b14ede` | 1626 | 0/0/0 | 6/20 | 0/3/87 | 5/9 | 그대로 · 8/19 · **46/80** | 0 · 1 | **9/12** | 0/9 | 안 잼(레이아웃 안 바뀜) | 요소 diff 0 · kakaocorp 청크 2 요청(미스 → 2d) · 상한 걸림 0 |
| 2b `ResizeObserver` | ✅ | `28c2a89` | 1628 | 0/0/0 | 6/20 | 0/3/**91** | 5/9 | 그대로 · 8/19 · 46/80 | **0 · 0** | 9/12 | 0/9 | 안 잼(읽기만) | apple 에러 해소 · hani·korea-kr Swiper 깨어남 · 새로 닿지 않음 2 = 슬라이드 교대(사용자 수용 2026-12-06 — ours 아님) |
| 2c #418 · 429 재시도 | ✅ | (문서 커밋) | 1629 | — | — | — | — | — | — | — | — | — | #418 = hani 캐시 날짜(엔진 원인 없음) · D1 429 재시도 |
| 2d 표적 보충 | ✅ | (실행 — 메인 세션) | 1629 | 0/0/0 | 6/20 | 0/3/**89** | 5/9 | 260/270 · 8/19 · **70/94** | 0 · 0 | 9/12 | 0/9 | 안 잼 | `r6-wake-sup` — 200 저장 31 · 404 7(kakaocorp 청크 2) · robots 막힘 8 · 시간 초과 1. 옛 엔진 `r6-base-sup` = ①6/20 · 0/1/**44** · 동적 67/89 · ④ 0·4 |
| 2d D1 B(kakaocorp) | ✅ | (실행 — 메인 세션) | 1629 | 0/0/0 | **5/20** | 0/**5**/92 | 5/9 | 260/270 · 8/19 · **73/95** | 0 · 0 | 9/12 | 0/9 | 안 잼 | `r6-wake-supb`(양파 전 엔진) — kakaocorp 0/3 → 3/3(2a MO + 다시 받은 문서·청크) |
| 2 양파 1겹 | ✅ | (이 커밋) | **1631** | 0/0/0 | **4/20** | 0/5/**98** | 5/9 | 그대로 | 0 · 0 | 9/12 | 0/9 | 안 잼(레이아웃 안 바뀜) | `r6-onion-1` — daum `focus`/`blur` 1/4 → 4/4(+6 intercepted — 새 GNB 겹침) · velog 응답 `headers`(콘솔 4 → 0, ① 은 측정 벽) · 표 밖 2/2 |
| 3 카운터·성능 | ✅ | `b4af68c` · `8ef9a41` · `1334a2f` · `4dfabc6` · `48da0dc` | **1653**(`compat6` 2 `#[ignore]` 남음) | 0/0/0 · 퍼저 3만 0 | 4/20 | 0/5/98 | 5/9 | 260/270 · 8/19 · 73/95 | 0 · 0 | **10/12** | 0/9 | **209.4**(같은 세션 A `fdb3b3a` 239.9 — ×0.873, **맞춤**) | 3a·3b 동작 0 · enwiki 되돌아가기 83 · korea-kr 순위 숫자 · yna·kowiki 캐시 공백 · 새로 닿지 않음 0 · 상한 걸림 0 |
| 4 Shadow DOM | ✅(⑥ 못 맞춤) | `2f21586` · `95d56ee` · `c7f1d77` · `97cd83c` | **1678**(`compat6` `#[ignore]` 0) | 0/0/0 · 퍼저 3만 0 | 4/20 | 0/5/**99**(mdn "Log in" +1) | 5/9 | 260/270 · 8/19 · 73/95 | 0 · 0 | 10/12 | **6/9 · 6/9 · 5/9**(목표 ≥8/9 — 못 맞춤, 상한 6/9) | mdn 24.4(같은 세션 A `2f87f46` 27.3 — ×0.894, **맞춤**) | `r6-sd-4a`·`-4b`·`-4c` — mdn Lit 수화 · d2·velog +1(라우트 안내기 포털 — 명세대로) · 표 밖 2/2 · 새로 닿지 않음 0 |
| 판정 `r6-final` | ✅ 측정·기록(15 행 중 6 못 맞춤 — 닫을지는 사용자 확인) | `751e4b0`(코드 = `97cd83c`) · 판정 문서(이 커밋) | 1678 | 0/0/0 · `[mb-budget]` 0 · 퍼저 3만 0 · D11 걸림 0 | **4/20 ❌**(분모 19 참고 3/19) | 0/**5**/**99** ❌ — 두 라벨에 다 있는 요소 0/1/44 · 새 요소 0/4/55 | **5/9 ❌**(공통 3/3) | 258/268 · **8/19 ❌** · 73/95(crates.io 뺌 — D9) | 0 · 0 | 12/12 | 6/9 · 6/9 · **5/9 ❌**(사용자 결정) | 209.4 = ×0.873 ✅(3단계 인용) · 그 밖 13곳 합 ×0.643 ✅ | `r6-final` = `r6-sd-4c` · ⑦ `r6-t-2f87f46-751e4b0` · 결정 셋(velog `Headers`·enwiki 정의·②′ 분해) · 7차 후보 — [판정](#판정--r6-final-2026-12-06--6차-완료-사용자-확인-이대로-닫기) |

---

## 부록 D — 라벨

- `r6-p0` — probe 만 바뀐 옛 엔진(옛 열이 `r55-q3` 과 `compat-compare.py` 로 같아야 함).
- `r6-base` — 0단계 끝, 5.5차 끝 `2f87f46` 엔진(+ probe). ①②s⑤⑥ 의 기준.
- `r6-dom-*` — 1단계 하위 부분.
- `r6-wake-*` — 2단계, `r6-wake-sup` = 보충 뒤 같은 엔진, `r6-base-sup` = 보충 뒤 옛 엔진(③④·②′ 의 기준 — kakaocorp 은 D1 B 뒤 캐시), `r6-wake-supb` = D1 B 뒤 캐시를 양파 전 엔진(`4ae027d`)으로.
- `r6-onion-*` — 2단계 양파 겹(사이트 여럿을 한 라벨에).
- `r6-perf-*`·`r6-ctr-*`·`r6-lay-*` — 3단계.
- `r6-sd-*` — 4단계.
- `r6-t-*` — ⑦ 같은 세션 번갈아 재기(엔진 커밋을 이름에).
- `r6-final` — 판정.

명령은 5차와 같다(`MB_NET_CACHE=$PWD/compat-cache/net MB_NET_CACHE_OFFLINE=1 scripts/compat-corpus.sh run <라벨>`, release). "같음" 판정은 `scripts/verify.sh`(위 [공통 규칙](#범위와-순서)).
