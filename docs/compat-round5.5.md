# 5.5차 설계 — 코드 정비·엔진 점검 (크레이트 이름·경계, 큰 파일, 의존성, 성능)

> 상태: **5.5차 완료 (2026-12-06)** — 6단계(성능 프로파일 — 측정·프레임 재생·빠른 수정 Q2 `a3d881f`·Q4′ `0130b2a`·Q3 `2f87f46`, 테스트 1579 — [결과](#결과-2026-12-06-4))와 D10(6차 문서의 코드 위치·출발점을 5.5차 끝으로, `af8abde`)까지 끝. **다음 = 6차**([compat-round6.md](compat-round6.md), 출발 엔진 `2f87f46`). 아래는 진행 기록 — 설계 확정(결정 D1–D11 은 사용자가 권고안대로 정했다 — "권고대로"), 문서 커밋 `bfdebc5`, 검증 스크립트 만듦, 기준선 `r55-base` 잡음(테스트 1570, `r5-final` 과 잡음 필터 뒤 차이 0 — [0단계](#0단계--기준선)). 0단계 `41952be`, 1단계(크레이트 이름) `b53fe40`, 2단계(`AGENTS.md` 줄이기) `7e2bf97`, 3단계(건강 점검) 끝 — [점검 결과](#점검-결과-2026-12-06-7e2bf97-위): 깨끗한 release 빌드 실패(Xcode 27.2 `strip`)를 고쳤고, `url` 취약점이 페이지 스크립트로 닿는다는 것을 찾았다 → 사용자 "지금 올려"로 `url` 2.5.9(`d28a441`, 테스트 1571). 4단계(큰 파일 쪼개기 — 옮김만) 9 커밋 `d2dd69b`…`4195bfa`, 검증 `r55-split` 통과 — [결과](#결과-2026-12-06-2). 5단계(툴체인·의존성) 7 커밋 `5536b33`…`cc3b4cb` — 툴체인 1.100.1, `cargo update` 52 개(`ureq` 는 `~3.5`), 메이저 넷, 동작 차이는 `resvg` 의 합성 SVG 픽셀뿐(사용자가 보고 받아들임) — [결과](#결과-2026-12-06-3). 같은 날 코드 대조 검토를 반영했다 — [리뷰가 바로잡은 것](#리뷰가-바로잡은-것). 출발점은 `main` `19798dc`(테스트 1570, 호환성 5차 완료). 6차 설계([compat-round6.md](compat-round6.md) — 2026-12-05 확정, `bfdebc5` 에 커밋)는 **5.5차 뒤**에 시작한다.
>
> 이 문서의 수치는 `19798dc` 의 코드를 읽고 센 값이다(줄 수·참조 수·`cargo outdated`·`cargo update --dry-run`·`rustup check` — 2026-12-05/06). 큰 파일 구조는 읽기 전용 조사 한 갈래(빌드 없음)에서 나왔다. 실사이트 방문 0.

**왜 지금**: 5차까지 기능을 쌓는 동안 구조는 손대지 않았다. 6차는 DOM 노드 모델(주석·조각·`ShadowRoot`)과 캐스케이드·걷기를 크게 바꾸는 차수라, 그 전에 (1) 이름이 내용과 어긋난 크레이트를 바로잡고, (2) 5천 줄짜리 파일을 나누고, (3) 의존성·툴체인을 올리고, (4) 엔진이 어디서 시간을 쓰는지 재 두면 6차의 변경이 읽기 쉬워지고 6차 3단계(성능)의 과녁이 분명해진다.

**5.5차의 원칙 — 동작 변화 0**: 4·5차와 달리 지표를 올리는 차수가 아니다. 1–4단계의 모든 커밋은 **동작이 같아야** 한다. 5단계(툴체인·의존성)와 D9 의 수정만 동작이 바뀔 수 있고, 그것도 커밋마다 따로 판정한다. 매 커밋 [검증 프로토콜](#검증-프로토콜)로 확인한다. 바뀌면 멈추고 보고한다.

### 리뷰가 바로잡은 것

초안이 틀렸던 것(코드 대조 검토 — 본문은 이미 고쳤다):
1. **`AGENTS.md` 60KB 목표는 이력만 옮겨서는 안 된다.** 136KB 중 함정 절이 **90KB**, 빌드·테스트 절 14KB(그중 줄 105 가 13KB), 도구 절 11KB 다. 이력은 약 10% — "절반이 이력"은 틀렸다. → D4 에 함정 절을 옮기는 선택지를 넣었다.
2. **`compat-corpus.sh diff` 는 지표 열을 비교하지 않는다.** 정렬한 `elements.txt` 와 `element_keys`·`unreachable` 집합만 본다(`cmd_diff`) — "시간 열 말고 출력 없음"은 지표에 대해 아무것도 확인하지 않는다. 4·5차는 따로 했다: `corpus-report.tsv` 를 시간 열 다섯(`load_ms`·`raster_ms`·`raster_unclipped_ms`·`style_ms`·`style_layout_ms`)을 빼고 비교 + `observation.txt`·`unreachable.txt`·`element_keys.txt`·`console.txt` 바이트 비교(compat-round4.md 516·524·730). `r5-lay-4d`/`-t2` 등 같은 엔진 두 번 실행은 시간 밖 차이 0 이었다 — 실용적이다. 알려진 잡음: yna 콘솔의 캐시 버스터 URL, `[mb-budget]` 줄 수(벽시계로 걸림). 그리고 **코퍼스에는 픽셀 출력이 없다** — 래스터 변화는 안 보인다. → 0단계에 `scripts/verify.sh`.
3. **`resvg` 0.50 이 메이저 넷 중 유일하게 코드를 깨고 동작을 바꾼다.** usvg 0.50 은 `Group::abs_stroke_bounding_box()`/`abs_layer_bounding_box()` 등이 `Option` 을 돌려준다 — 우리 견고성 가드(`mb-dom/src/resource.rs` 약 226–229·322 `isolated_layer_pixels`, 3차 0c 안전 상한)가 그대로는 컴파일 안 된다. 그리고 픽셀이 바뀐다(패턴 타일 크기·feDisplacementMap 알파·레이어 상자 없는 그룹 건너뜀). → D8 을 다시 썼다.
4. **`ureq` 3.6 은 "semver 호환"이지만 TLS 암호 백엔드를 ring → aws-lc-rs 로 바꾼다**(`aws-lc-sys`·`cmake` — C 빌드). 오프라인 코퍼스·로컬 e2e 는 TLS 를 못 본다. → 새 결정 D11.
5. **`selectors` 0.43 은 가장 위험한 것이 아니라 가장 안전하다.** 0.42 와 소스 차이는 `matches_compound_selector` 가 `pub` 이 된 것뿐, `cssparser` 0.38 그대로, `parse_host`/`parse_slotted`/`parse_part`·`MatchingContext::with_shadow_host` 그대로. 다만 **두 매니페스트(스타일·페이지)를 한 번에** 올려야 한다(`js/document.rs` 19 가 `selectors::context` 를 직접 씀 — 아니면 두 버전이 섞여 타입이 안 맞음). `getrandom` 0.4(`fill()` 그대로)·`base64` 0.23(`STANDARD`·`Engine` 그대로)도 코드 변경 0 이고, 둘 다 이미 잠금 파일에 다른 경로로 있어 올리면 **중복 버전이 사라진다**.
6. **D1 C(엔진 둘로)의 진짜 막힘은 테스트가 아니라 제품 코드의 순환이다**: 레이아웃이 그리기를 부르고(`layout/inline.rs` 970·1027 `render::measure_text_wrap_with_family`, `layout/clip.rs` 66 `render::{Affine, transform_for}`, `font_system`), 그리기가 레이아웃을 부른다(`render/display_list.rs` 919·1095·1131·1550). 글자 재기·`Affine`·글꼴을 먼저 옮겨야 한다.
7. **"대상별 테스트 수 같음"은 그대로는 못 지킨다** — 결과 줄은 바이너리(크레이트) 이름별이고 1단계는 이름이, 4단계는 테스트 경로가 바뀐다. → `cargo test --workspace -- --list` 의 **테스트 이름 마지막 조각의 다중집합 + 합계**를 비교.
8. **레이아웃 소스 검사에 `box_tree.rs` 를 더하면 반드시 실패한다** — `box_tree.rs` 63 은 `"contents"` 를 읽도록 허락된 유일한 파일(펼치기 모듈)이다. → `line_clamp.rs`·`clip.rs` 만 더한다.
9. **`crates/mb-runtime/` 안에 추적 안 되는 사용자 파일**(`붙여넣음 2026-12-05 오후 11.10.58.textClipping`)이 있다 — `git mv` 가 디스크에서 같이 옮긴다. 사용자 파일이라 지우지 않고 묻는다(D10).
10. **3단계 "깨끗한 빌드"는 `target/release/mb-mcp`(사용자 MCP 설정이 가리킴)와 probe 를 지운다.** → 따로 `CARGO_TARGET_DIR=target/timings`.
11. 1단계 손댈 목록이 모자랐다: mb-render·mb-page 에 `mb-style` 의존 추가, `mb-shell` 은 정면을 거치지 않고 `mb_engine` 을 직접 씀(`window.rs` 28–30·685·743–744), `mb-mcp/Cargo.toml` 23 의 `mb-engine` 의존은 **안 쓰는 의존**(코드 사용 0 — 이름을 바꾸지 말고 뺌), 스타일 테스트는 `crate::html` 도 씀(`style/mod.rs` 984–991·1321·3662) → `mb-style` 의 `lib.rs` 에 `pub(crate) use mb_dom::dom;` + `#[cfg(test)] pub(crate) use mb_dom::html;`(바뀌는 줄 최소), 주석 속 옛 이름 18곳.
12. 6단계가 덜 정해졌다: samply 는 release 디버그 정보가 필요하고(`CARGO_PROFILE_RELEASE_DEBUG=line-tables-only` 환경 변수 — 커밋 안 함), 보기 UI 는 웹앱(profiler.firefox.com)이라 **자료를 올리지 않는다**(`--save-only` + 로컬 집계 스크립트), `profile::time_block` 은 `&'static str` 라벨만 받아 스크립트별 라벨은 API 를 더해야 하고, 외부 스크립트 라벨은 쿼리를 뗀다(AGENTS.md "URL 로그는 쿼리 제외").
13. 작은 것: 툴체인 1.94 → 1.100 의 호환성 메모는 위험 낮음(never 타입 폴백은 2024 판에서 이미 그렇고, deprecated `std::char`·옛 정수 모듈 사용 0) — 다만 rustfmt 가 1.98 에 바뀌어 **포맷만 바뀌는 커밋**이 생길 수 있고 새 clippy 경고가 `-D warnings` 에 걸린다. 퍼저의 `ten_thousand_levels_of_nesting_do_not_overflow_the_stack` 는 자기 바이너리를 `--exact` 이름으로 다시 부른다(`fuzz_layout.rs` 3896–3901 — `var_depth.rs` 27–31·`dom_depth.rs` 도 같은 꼴) → 나눌 때 `main.rs` 에 둠. 잠금 파일 갱신은 오늘 58개, `mb_runtime::` 는 30 파일 167곳(실행 때 다시 셈). D7·D8 승인은 static.rust-lang.org·crates.io 네트워크를 뜻함을 명시. 더할 것: `[workspace.dependencies]`(`selectors` ×2·`image` ×3·`getrandom` ×2·`url` ×2·`tokio` ×2), `.gitattributes` 에 `*.js`(D6).
14. **경계 확인(문제 없음)**: DOM 쪽 파일(테스트·`decode_peak.rs` 포함)은 css·style·`cssparser`·`selectors` 를 안 쓴다. DOM 타입의 impl 은 `dom.rs` 밖에 없다. `MatchingElement` 는 `dom_select.rs` 44 의 새 타입이라 고아 규칙 문제 없음. `dom.rs` 는 스타일 타입을 저장하지 않는다.

---

## 출발점 — 지금 구조와 문제 (코드 확인)

### 크레이트

| 크레이트 | 이름이 말하는 것 | 실제 내용(`src` 줄 수) | 문제 |
|---|---|---|---|
| `mb-dom` | DOM | DOM·HTML 파서·URL·이미지 디코드·프로파일(약 6k) **+ CSS 파서(`css/` 21 파일)·캐스케이드(`style/`)·선택자 매칭(`dom_select.rs`)**(약 17k) — 합 23,428 | 이름과 내용의 3/4 이 다르다. `lib.rs` 머리 주석은 "`resource` 는 4.9d 에 옮김" 같은 옛 계획을 말한다 |
| `mb-engine` | 엔진(모호) | 레이아웃 13,530 · 그리기(`render/`) 7,098 · 뷰 조립 2,541 · 크롬 UI 1,044 · 글꼴·입력 모양·디자인 토큰 — 합 24,921 | "엔진"은 브라우저 전체를 뜻하기도 해 모호. 문서에서 "엔진 몫"이 이 크레이트인지 전체인지 헷갈림 |
| `mb-runtime` | 런타임(모호) | JS(rquickjs 다리)·네트워크·이동·`BrowserState`(프레임 고리·입력·포커스) — 25,658 | 페이지 한 장의 상태와 실행. `pub use mb_dom::{…}; pub use mb_engine::{…}` 로 아래 크레이트 전부를 다시 내보내는 정면(facade) |
| `mb-agent` · `mb-mcp` · `mb-shell` | 에이전트 API · MCP 서버 · 사람 창 | 5,384 · 13,811 · 898 | 이름이 맞음 |

- **mb-dom 안의 경계는 이미 깨끗하다**: `dom`·`html`·`url`·`resource`·`profile` 은 `css`/`style` 을 쓰지 않는다(검색 0). `css` 는 `dom` 을 쓰지 않는다. `style` 은 `css`(84곳)·`dom`(11곳)을, `dom_select` 는 둘 다 쓴다. 외부 의존도 갈린다 — `html5ever`·`markup5ever_rcdom`·`image`·`resvg`·`url` 은 DOM 쪽만, `cssparser`·`selectors`·`precomputed-hash` 는 스타일 쪽만. 그래서 **나누기는 파일 이동 + 경로 고치기**다.
- 엔진 쪽 파일은 `pub(crate) use mb_dom::{css, dom, resource, style, url}` 로 `crate::css::…` 경로를 쓴다(이동 때의 지름길). 런타임도 같은 방식.

### 큰 파일 (1,500 줄 넘는 소스 — 테스트 포함)

| 파일 | 줄 | 테스트 아닌 코드 | 안쪽 테스트 | 판단 |
|---|---:|---|---|---|
| `mb-mcp/src/overlay.rs` | 5,526 | 1–3,907 | 1,619 | **코드도 나눔**(아이콘·배지·알약·카드·패널·좁은 창·재생·메뉴·에이전트 보기·허용 사이트 — 11 조각) |
| `mb-engine/src/layout/mod.rs` | 5,520 | 1–401 | 5,119 (199개) | 테스트만 옮김 |
| `mb-dom/src/css/mod.rs` | 4,346 | 1–1,458 | 2,888 (131) | 테스트 옮김 + `sheet.rs`·`declaration.rs` |
| `mb-dom/src/style/mod.rs` | 4,242 | 1–981 | 3,261 (151) | 테스트 옮김(+ 선택: `computed.rs`) |
| `mb-runtime/src/state/mod.rs` | 3,817 | 1–2,594 | 1,223 (61) | **코드도 나눔**(`scripts`·`frame`·`input`·`forms`·`boot`) |
| `mb-runtime/src/js/mod.rs` | 3,335 | 1–1,523 | 1,812 (91) | 테스트 옮김 + `exec`·`link_tasks`·`dispatch` |
| `mb-engine/src/render/mod.rs` | 3,134 | 1–497 | 2,637 (81, 두 모듈) | 테스트만 옮김 |
| `mb-mcp/src/worker.rs` | 2,747 | 1–1,491 | 1,255 | `tool.rs` + 테스트 옮김 |
| `mb-engine/src/view.rs` | 2,541 | 1–1,636 | 905 (28) | **코드도 나눔**(`links`·`scroll`·`hit`·`caret`) |
| `mb-runtime/src/js/element.rs` | 1,855 | 전부 | 없음 | 826 줄짜리 함수 하나 + JS 606 줄(원시 문자열) + 도우미 — 나눔(D6). **줄 97 에 NUL 바이트**(주석 안 — `grep` 이 파일을 이진으로 봄, AGENTS.md 171 함정) |

- **열 중 여섯은 대부분이 안쪽 테스트**다 — 그 여섯은 `x/tests/` 로 옮기는 것이 일의 전부다. 코드를 진짜로 나눌 것은 overlay·state·view·element(+ css·js·worker 일부).
- 테스트 파일: `mb-runtime/tests/main_tests.rs` 5,207(181개 — 통째로 `mod tests {}` 안), `mb-engine/tests/fuzz_layout.rs` 4,391(한 덩어리 하네스), `mb-agent/tests/actions.rs` 2,833(고정물·서버 약 700 줄), `mb-agent/examples/compat_probe.rs` 3,375.

### 경로에 기대는 것 (이름·파일 이동이 건드림)

| 종류 | 위치 |
|---|---|
| 소스를 읽는 테스트 | **하나** — `layout/mod.rs` 5007–5047 `layout_code_iterates_children_only_through_flattened_children`: `include_str!("mod.rs")` + 형제 8 파일. `mod.rs` 를 첫 `#[cfg(test)]` 에서 자르고 `layout_tree_with_viewport` → `layout_tree_pass` 순서와 `layout_tree_pass(` 가 정확히 두 번인지 본다. 목록에 `box_tree.rs`·`line_clamp.rs`·`clip.rs` 가 **빠져 있다**(새 파일은 조용히 건너뜀) |
| `#[path]` | `mb-agent/tests/compat_classify.rs` 6·`compat_refetch_filter.rs` 5·`examples/compat_probe.rs` 39·42·45 |
| 깊이에 기대는 상대 경로 | `compat_probe.rs` 896·902·`compat_classify.rs` 12·16(`../../../scripts/compat-js-apis.tsv`), `actions.rs` 693(`/../../examples/agent-demo/`), `mb-mcp/src/eval.rs` 640, `js_api.rs` 14–15, `golden.rs` 21, `snapshot_tests.rs` 25·29 — 크레이트 **디렉터리 이름**과는 무관(깊이만) |
| 바이너리·대상 이름 | `env!("CARGO_BIN_EXE_mb-mcp")`(e2e·http·replay), `scripts/package-macos.sh`(`mb-shell`), `scripts/eval-run.sh`(`mb-mcp`), `scripts/compat-corpus.sh` 84(`-p mb-agent --example compat_probe`)·88(`-p mb-runtime --example survey_cache`), 퍼저 명령 `-p mb-engine --test fuzz_layout`(AGENTS.md·코드 주석 4) |
| 매니페스트 | 루트 `Cargo.toml` 3–8, `crates/*/Cargo.toml` 의 `path = "../mb-…"` |
| 문서 | 크레이트 이름 언급: AGENTS.md·README·concept·spa-roadmap·compat-survey·compat-round3–6. **`파일.rs:줄` 인용은 큰 열 파일에 0**(저장소 전체에 9개뿐) — 경로 이름 언급은 element.rs 38·state/mod.rs 28·style/mod.rs 22·view.rs 20 … |
| 사용자 로컬 설정 | `.claude/settings.local.json` 129 의 권한 규칙 하나가 `crates/mb-runtime/tests/main_tests.rs` 를 가리킨다 — **사용자 파일이라 건드리지 않는다**. 이름을 바꾸면 그 규칙이 낡는다(사용자에게 알림) |
| 심볼릭 링크 | `examples/agent-demo/compat{3,4,5}.html` → `../../crates/mb-agent/tests/fixtures/…`(mb-agent 는 이름 그대로) |

### `AGENTS.md`

- **136KB·453 줄** — 모든 에이전트 세션이 처음에 읽는다. 줄 105(테스트 기준선) 하나가 **13KB** 다: 1081 → 1570 까지 테스트 수가 바뀔 때마다의 이력이 한 줄에 쌓였다. 2KB 넘는 줄이 넷 더(186·327·388·434).
- "Hot Paths" 크기 표(113–121)가 낡았다 — `state/mod.rs ~2320`(실제 3,817), `layout/mod.rs ~2920`(5,520) 등.
- 함정 절(146–)은 대부분 지금도 맞는 규칙이지만 "호환성 N차 X" 꼬리표로 이력이 섞여 있다.

### 의존성·툴체인 (`cargo outdated --root-deps-only`, `cargo update --dry-run`, `rustup check`)

| 항목 | 지금 | 최신 | 쓰는 곳 |
|---|---|---|---|
| 툴체인 | **1.94.1**(`rust-toolchain.toml` 핀, 2026-03) | 1.100.1(2026-11-25) | 전체 — 새 clippy 경고가 생길 것 |
| `selectors` | 0.42 | 0.43 | mb-dom(스타일 쪽)·mb-runtime — **선택자 매칭 동작이 바뀔 수 있음**. `cssparser` 0.38 짝 확인 필요 |
| `resvg` | 0.49 | 0.50 | mb-dom(SVG 이미지) |
| `getrandom` | 0.3 | 0.4 | mb-runtime(`crypto`)·mb-mcp |
| `base64` | 0.22 | 0.23 | mb-mcp |
| `ureq` | 3.5.1 | 3.6.0 | mb-runtime — semver 호환(`cargo update` 가 올림) |
| 잠금 파일 | — | 67 패키지 갱신 가능(semver 호환) | — |

그 밖(`taffy` 0.15·`cosmic-text` 0.19·`tiny-skia` 0.12·`rquickjs` 0.14·`html5ever` 0.40·`winit` 0.30 …)은 최신이다.

### 성능을 재는 수단 (지금 있는 것)

- probe 열: `load_ms`·`style_ms`·`style_layout_ms`·`raster_ms`·`raster_unclipped_ms`(사이트별, 5회 최솟값).
- `MB_PROFILE=1` 의 구간(`profile::time_block`/`Span`): `navigation::{fetch_html, parse_html, load_stylesheets, load_scripts, load_images, load_fonts, load_favicon}`, `view::{style_tree, layout_tree, compute_clips, build_display_list, collect_link_targets, collect_image_commands}`, `taffy::{build_tree, compute_layout, walk_result}`, `layout::{via_taffy_or_legacy, reposition_absolutes}`, `frame::{total, build_document_view, display_list, assemble_display_commands, rasterize_into}`. **JS 실행 시간 구간은 없다**(스크립트 평가·타이머·마이크로태스크).
- `mb-runtime/examples/profile_load.rs` — URL 하나를 실제 파이프라인으로 불러 첫(차가운)·둘째(따뜻한) 프레임 분해. 기본 URL 이 실사이트(Hacker News)라 오프라인 캐시로 돌려야 한다.
- 샘플링 프로파일러 없음(`samply`·`cargo-flamegraph` 미설치). `cargo-outdated` 만 있음.

---

## 결정 (사용자 — 2026-12-06)

각 결정은 선택지 → **권고** → 이유 → **결정** 순서다. 사용자가 2026-12-06 에 D1–D11 을 모두 권고안대로 정했다("권고대로" — 도구·툴체인·의존성 내려받기 포함).

### D1. 크레이트 이름·경계

| 선택지 | 대응 |
|---|---|
| **A (권고)** | `mb-dom` → **`mb-dom`**(dom·html·url·resource·profile) + **`mb-style`**(css·style·dom_select) · `mb-engine` → **`mb-render`** · `mb-runtime` → **`mb-page`** · 나머지 그대로 |
| B | A 와 같되 `mb-engine` → **`mb-layout`**(2026-12-05 질문 미리보기에 있던 이름) |
| C | B + `mb-engine` 을 `mb-layout`(레이아웃 13.5k)과 `mb-render`(그리기·뷰·크롬 11k)로 **둘로 나눔** |

권고 이유:
- `mb-engine` 의 절반 가까이(그리기 7.1k·뷰 2.5k·크롬 1k)는 레이아웃이 아니다. "렌더링"은 브라우저 용어로 스타일 뒤 레이아웃·페인트·합성을 묶어 부르는 말이라 내용과 맞는다. 다만 안쪽 모듈 `render/`(그리기 명령·래스터)와 이름이 겹친다 — 크레이트 이름 `mb_render::render::…` 가 어색하면 B.
- C 는 컴파일 병렬화 이득이 있지만 **제품 코드가 순환한다**(리뷰 6 — 레이아웃의 글자 재기·`Affine`·글꼴이 `render` 에, 그리기가 레이아웃 도우미를 씀). 글자 재기·변환·글꼴을 공용 자리로 먼저 옮기는 설계가 따로 든다 — 5.5차의 "이동 + 경로"를 넘는다. 7차 이후 후보.
- `mb-page` 는 "페이지 한 장의 상태·스크립트·네트워크"다. `mb-browser` 는 바이너리(`mb-shell`) 쪽 뜻과 겹친다.
- **정면 다시 내보내기는 유지**: `mb-page` 의 `pub use mb_dom::{dom, html, profile}; pub use mb_style::{css, dom_select, style}; pub use mb_render::{…}` — 위쪽 크레이트(agent·mcp·shell)의 `mb_runtime::css::…` 는 `mb_page::css::…` 로 기계적으로 바뀐다. 다시 내보내기를 걷어내는 것은 범위 밖(경로가 수백 곳).
- 크레이트 안의 `pub(crate) use mb_dom::{css, …}` 지름길도 유지하되 출처만 고친다(`crate::css::…` 경로가 그대로 삶 — 바뀌는 줄 수 최소).

**결정(2026-12-06, 사용자 — "권고대로")**: A — `mb-dom`(dom·html·url·resource·profile) + `mb-style`(css·style·dom_select), `mb-engine` → `mb-render`, `mb-runtime` → `mb-page`, 나머지 그대로. 정면 다시 내보내기·`pub(crate) use` 지름길 유지.

### D2. 옛 문서의 경로

compat-round3·4·5 와 survey 는 **그때 커밋 기준**으로 코드 위치를 적었다("코드 위치는 `8efaca8` 기준").

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | 옛 문서는 **고치지 않는다** + 각 문서 머리에 한 줄("크레이트 이름은 5.5차에서 바뀜 — [대응표](compat-round5.5.md#d1-크레이트-이름경계)") + AGENTS.md 에 대응표. 살아 있는 문서(AGENTS.md·README·concept·spa-roadmap·compat-round6)는 새 경로로 |
| 나 | 모든 문서를 일괄 치환 |

권고 이유: 옛 문서의 경로는 그 커밋에서 맞는 기록이다 — 치환하면 그 커밋으로 돌아가 읽을 때 틀린다.

**결정(2026-12-06, 사용자 — "권고대로")**: 가 — 옛 문서는 고치지 않고 머리에 한 줄 + AGENTS.md 대응표, 살아 있는 문서는 새 경로.

### D3. 바이너리·예제·테스트 대상 이름

`mb-mcp`·`mb-shell`(바이너리), `compat_probe`·`survey_cache`(예제), `main_tests`·`fuzz_layout`·`actions`(테스트 대상)는 **그대로** 둔다(권고). 사용자의 MCP 클라이언트 설정이 `target/release/mb-mcp` 를 가리키고, 스크립트·문서·사용자 명령(`cargo run --release --bin mb-shell -- …`)이 이 이름을 쓴다. 테스트 파일을 디렉터리로 나눌 때도 대상 이름이 같게 `tests/<이름>/main.rs` 꼴로 한다.

**결정(2026-12-06, 사용자 — "권고대로")**: 바이너리·예제·테스트 대상 이름 그대로.

### D4. `AGENTS.md` 줄이기

크기(바이트): 함정 절 **90,448** · 빌드·테스트 14.2K(줄 105 13K) · 도구 11.2K · 나머지 약 20K — 합 136,348.

| 선택지 | 내용 | 결과 크기 |
|---|---|---|
| A | 이력만 옮김: 줄 105 의 테스트 수 이력·차수 긴 줄 → `docs/history.md`(글자 그대로). 함정 절 그대로 | 약 120KB |
| **B (권고)** | A + **함정 절을 `docs/gotchas/<영역>.md` 로 글자 그대로 옮김**(영역: DOM·파서 / CSS·캐스케이드 / 레이아웃 / 그리기 / JS 다리 / 네트워크·캐시 / 에이전트·MCP / 의존성 버전 / 셸·창). AGENTS.md 에는 **함정마다 한 줄 색인**(제목 + 핵심 규칙 한 문장 + 링크)과 "그 영역을 만지기 전에 해당 파일을 읽는다" 규칙 | 약 40KB |
| C | 그대로 | 136KB |

권고 이유: 매 세션 136KB 를 읽는 비용이 크고, 함정 90KB 는 대부분 특정 영역을 만질 때만 필요하다. 원문은 **글자 그대로** 옮겨 잃는 것이 없고(옮기기 전후 문장 집합 비교로 확인), 한 줄 색인이 "어느 함정이 있는지"를 늘 보이게 한다. 위험: 한 줄 요약을 새로 쓰면서 뜻이 어긋날 수 있다 — 요약은 원문 첫 문장을 따오는 것을 기본으로. 앞으로의 규칙: 테스트 수가 바뀌면 AGENTS.md 한 줄 + `history.md` 덧붙임, 새 함정은 `docs/gotchas/` 에 쓰고 색인 한 줄.

**결정(2026-12-06, 사용자 — "권고대로")**: B — 이력은 `docs/history.md`, 함정은 `docs/gotchas/<영역>.md` 로 글자 그대로, AGENTS.md 는 한 줄 색인. 목표 ≤45KB, 지운 문장 0.

### D5. 도구 설치 (내려받기)

| 도구 | 쓰임 | 권고 |
|---|---|---|
| `samply` | 샘플링 프로파일러(macOS 지원, Firefox Profiler 형식) — 6단계 핫스팟. 보기 UI 는 웹앱(profiler.firefox.com)이므로 **`--save-only` 로 파일만 남기고 로컬 스크립트로 집계**, 웹앱에 올리지 않는다 | **설치**(`cargo install --locked samply`, crates.io) |
| `cargo-machete` | 안 쓰는 의존성 찾기 — 3단계 | **설치**(`cargo install --locked cargo-machete`) |
| `cargo-udeps` | 같은 일, nightly 필요 | 설치 안 함 |
| `cargo-audit`/`cargo-deny` | 알려진 취약점·라이선스 | 선택 — 설치하면 RustSec 권고 DB 를 받는다(네트워크). 권고: **설치**, 3단계에 한 번 |

모두 crates.io 의 소스를 내려받아 로컬에서 빌드한다. 내려받기라 사용자 확인이 필요하다.

**결정(2026-12-06, 사용자 — "권고대로")**: `samply`·`cargo-machete`·`cargo-audit` 설치(crates.io 내려받기 승인), `cargo-udeps` 안 함. samply 는 `--save-only` + 로컬 집계, 웹 UI 에 올리지 않음.

### D6. 내장 JS 를 `.js` 파일로

`element.rs` 의 `DOM_BOOTSTRAP`(약 606 줄), `js/mod.rs` 의 `INLINE_HANDLERS_BOOT`·`DISPLAY_HELPER` 는 Rust 원시 문자열이다. 다른 `js/*.rs` 에도 같은 꼴이 더 있을 수 있다(3단계에서 셈).

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | `.js` 파일 + `include_str!` — 편집기의 JS 문법 강조·괄호 맞추기, `node --check` 로 문법 검사 가능. **바이트가 같아야** 한다: 옮기는 커밋에서 옛 상수와 새 `include_str!` 의 같음을 일회성 테스트로 확인(커밋 전 지움), `r#"` 바로 뒤 줄바꿈 처리 주의 |
| 나 | 원시 문자열 그대로, `element/bootstrap.rs` 로 파일만 나눔 |

**결정(2026-12-06, 사용자 — "권고대로")**: 가 — `.js` 파일 + `include_str!`, 바이트 같음을 일회성 테스트로 확인.

### D7. 툴체인 1.94.1 → 1.100.1

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | 올림(`rust-toolchain.toml`) — rustup 이 static.rust-lang.org 에서 툴체인을 내려받음(승인 = 이 내려받기 포함). rustfmt 가 1.98 에 바뀌어 **포맷만 바뀌는 커밋**이 따로 생길 수 있음. 새 clippy 경고는 **동작 변화 0** 수정만(자동 수정 `cargo clippy --fix` 는 쓰되 사람이 diff 를 봄). 동작이 바뀌는 제안(예: 정수 산술 변경)은 `#[allow]` + 이유 주석으로 두고 목록화 |
| 나 | 그대로 1.94.1 |

권고 이유: 8개월 묵었다. 6차의 큰 변경 전에 올려야 6차 diff 에 경고 수정이 섞이지 않는다.

**결정(2026-12-06, 사용자 — "권고대로")**: 가 — 1.100.1 로 올림(static.rust-lang.org 내려받기 승인).

### D8. 메이저 의존성 넷

승인 = crates.io 내려받기 포함. 순서는 위험이 낮은 것부터, 각각 단독 커밋.

| 크레이트 | 코드 변경 | 동작 | 권고 |
|---|---|---|---|
| `base64` 0.22 → 0.23 | 0(`general_purpose::STANDARD`·`Engine` 그대로 — `server.rs` 13·288, `e2e.rs` 328·343) | 같음 | 올림 — 잠금 파일의 중복 버전 사라짐 |
| `getrandom` 0.3 → 0.4 | 0(`fill()` 그대로 — `js/crypto.rs` 23, `mb-mcp/src/http.rs` 74) | 같음 | 올림 — 중복 버전 사라짐 |
| `selectors` 0.42 → 0.43 | 0(`matches_compound_selector` 가 `pub` 이 된 것뿐, `cssparser` 0.38 그대로, 6차가 쓸 shadow API 그대로) | 같음 | 올림 — **스타일·페이지 두 매니페스트를 한 커밋에**(직접 의존 둘). AGENTS.md "cssparser 0.38 / selectors 0.42" 함정 절의 "늘 함께 올린다" 문장 고침 |
| `resvg` 0.49 → 0.50 | **있음** — `Group::abs_*_bounding_box()` 가 `Option`(우리 3차 0c 안전 상한 `resource.rs` 약 226–229·322) | **픽셀 바뀜**(패턴 타일 크기·feDisplacementMap 알파·레이어 상자 없는 그룹 건너뜀) | **올림 — 마지막, 따로 판정**: `None` 은 "그리지 않음"(안전 쪽 — 크기를 모르면 상한 검사를 통과시키지 않는다). 확인: 엔진 그림 테스트·퍼저의 SVG 이미지 줄(`fuzz_layout.rs` 3599)·크롬 아이콘(5차 1f SVG) 스냅샷. 픽셀이 바뀐 테스트는 바뀐 그림을 눈으로 확인해 사용자에게 보이고 받아들일 때만 기대값을 고침 |

semver 호환 갱신(`cargo update`, 오늘 58개 — `ureq` 제외, D11)은 그 앞에 한 커밋.

**결정(2026-12-06, 사용자 — "권고대로")**: 넷 다 올림 — `base64` → `getrandom` → `selectors`(두 매니페스트 한 번에) → `resvg`(마지막, `None` = 그리지 않음, 픽셀 변화는 보여 주고 받아들일 때만 기대값 고침). crates.io 내려받기 승인.

### D9. 성능 프로파일의 결과 처리

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | **보고만** + 1일 이하의 "빠른 수정"은 목록으로 사용자에게 올려 고른 것만 5.5차에서. 큰 것은 6차 3단계(레이아웃 복사·Bloom)에 근거로 붙이거나 7차 후보 |
| 나 | 보고만(수정 0) |
| 다 | 핫스팟 상위 셋을 5.5차에서 고침 |

권고 이유: 5.5차는 동작 변화 0 이 원칙이고, 6차 3단계가 이미 성능 단계다. 프로파일은 그 과녁을 확인·조정하는 근거다.

**결정(2026-12-06, 사용자 — "권고대로")**: 가 — 보고만 + 1일 이하 빠른 수정은 목록으로 올려 고른 것만.

### D10. 6차 문서와 커밋 순서

지금 작업 트리에 커밋 안 된 것: `docs/compat-round6.md`(6차 설계 확정)·`AGENTS.md` 로드맵 한 줄(6차 설계 확정)·이 문서. 그리고 **추적 안 되는 사용자 파일** `crates/mb-runtime/붙여넣음 2026-12-05 오후 11.10.58.textClipping` — 1단계의 `git mv` 가 디스크에서 같이 옮긴다. 사용자 파일이라 지우지 않는다: 1단계 전에 사용자가 지우거나 다른 곳으로 옮겨 달라고 한다(그대로 두면 `mb-page/` 안으로 따라가고, 커밋은 파일을 하나씩 더해 절대 넣지 않는다).

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | 0단계에서 **6차 문서 + 5.5차 문서를 먼저 커밋**(문서만) → 이름 변경 커밋이 문서와 섞이지 않음. 5.5차 끝에 6차 문서의 코드 위치(크레이트·파일 경로)를 새 구조로 고치고 "출발점" 커밋을 5.5차 끝 커밋으로 바꿈 |
| 나 | 6차 문서는 5.5차 끝까지 커밋하지 않고 끝에 경로를 고쳐 커밋 |

**결정(2026-12-06, 사용자 — "권고대로")**: 가 — 0단계에서 6차·5.5차 문서를 먼저 커밋, 5.5차 끝에 6차 문서의 코드 위치를 새 구조로. textClipping 파일은 사용자가 처리, 커밋은 파일을 하나씩 더함.

### D11. `ureq` 3.6 — TLS 백엔드 바뀜

`ureq` 3.6.0 은 `rustls` 기능의 암호 백엔드를 **ring → aws-lc-rs** 로 바꾼다(`cargo info` 기능 목록; `cargo update --dry-run` 이 `aws-lc-rs` 1.19·`aws-lc-sys` 0.47·`cmake` 를 더함). C/cmake 빌드가 생기고 TLS 스택이 바뀐다 — 오프라인 코퍼스·로컬 e2e(HTTP)로는 확인할 수 없다.

| 선택지 | 내용 |
|---|---|
| **가 (권고)** | `ureq = "~3.5"` 로 묶어 둔다(5.5차는 동작 변화 0 — TLS 를 안 바꿈). 7차 이후 따로 |
| 나 | 받아들임 — 확인하려면 실사이트 HTTPS 받기 시험이 필요(실사이트 방문이라 따로 승인) |
| 다 | `rustls-no-provider` + ring 을 명시 공급자로 — 3.6 의 다른 변경은 받고 암호는 그대로. 기능 조합 확인 필요 |

**결정(2026-12-06, 사용자 — "권고대로")**: 가 — `ureq = "~3.5"` 로 묶음(TLS 그대로).

---

## 범위와 순서

| 단계 | 내용 | 왜 이 순서 | 노력 |
|---|---|---|---|
| **0** | 기준선: 문서 커밋(D10) · `scripts/verify.sh`(검증 프로토콜 1–4 를 한 명령으로) · `r55-base`(HEAD 를 오프라인 코퍼스로 — `r5-final` 과 시간 열 밖 같아야 함) · 테스트 이름 목록 기록 | 이후 모든 커밋의 "같음"을 잴 자. CI 가 없어 매 커밋 손으로 돌리므로 스크립트로 | 1일 |
| **1** | 크레이트 이름·경계(D1·D2·D3) | 파일 경로가 다 바뀌므로 **맨 앞** — 뒤 단계가 새 경로에서 일함 | 1일 |
| **2** | `AGENTS.md` 줄이기(D4) + 대응표 | 1단계가 AGENTS.md 의 경로를 이미 건드림 — 이어서 | 1일 |
| **3** | 건강 점검 보고서 + 아주 작은 수정 | 새 구조에서 점검. 결과가 4·5단계 범위를 조정할 수 있음 | 1.5일 |
| **4** | 큰 파일 쪼개기(D6) | 툴체인 전에 — 새 clippy 수정이 큰 파일 diff 와 섞이지 않게(반대 순서도 가능, 아래) | 3일 |
| **5** | `[workspace.dependencies]` → 툴체인(D7) → semver 호환(`ureq` 제외 — D11) → 메이저(D8) | 동작이 바뀔 수 있는 단계 — 구조 정리 뒤 따로 | 2일 |
| **6** | 성능 프로파일(D5·D9) | 최종 코드에서, **조용한 기계**에서 | 2일 |

합계 **약 11.5일** 상당. 4와 5의 순서: 툴체인을 먼저 올리면 4단계에서 옮기는 코드가 이미 새 경고를 고친 상태라 좋지만, 5단계의 메이저 의존성(`selectors`)이 동작을 바꿀 수 있어 구조 이동과 원인이 섞인다 — **툴체인만 4단계 앞으로 당기는 것**도 가능(5a 를 3단계 뒤에). 권고는 위 표 그대로(구조 → 버전).

### 검증 프로토콜

`scripts/verify.sh <라벨>`(0단계에 만듦)이 1–4 를 차례로 돌리고 첫 실패에서 멈춘다. 1–4단계의 모든 커밋에서:
1. **테스트**: `cargo test --workspace` 통과 + 합계 **1570 그대로**. 그리고 `cargo test --workspace -- --list`(바이너리별 테스트 이름, `#[ignore]` 포함)에서 **테스트 이름의 마지막 조각 다중집합**이 0단계 기록과 같음 — 크레이트 이름이 바뀌고(1단계) 모듈 경로가 바뀌어도(4단계) 테스트가 조용히 빠지지 않았는지. 같은 이름이 둘이면 다중집합이 잡는다. 문서 테스트는 없다(코드 블록은 `text`/`sh` 뿐).
2. `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`.
3. `git ls-files | grep -c compat-cache` → 0.
4. **코퍼스 같음**(단계 끝마다 — 하위 커밋은 선택): `MB_NET_CACHE=$PWD/compat-cache/net MB_NET_CACHE_OFFLINE=1 scripts/compat-corpus.sh run r55-<단계>` 뒤 두 가지 —
   (a) `compat-corpus.sh diff r55-base r55-<단계>` — **참고로만 보인다**(잡음 필터가 없어, 오늘 날짜를 그리는 페이지가 날이 바뀌면 다르게 나온다 — 0단계 hani),
   (b) **판정 = 열 비교**: 사이트별 `corpus-report.tsv` 를 시간 열 여섯(`load_ms`·`raster_ms`·`raster_unclipped_ms`·`style_ms`·`style_layout_ms`, 그리고 벽시계로 걸리는 `[mb-budget]` 줄을 세는 `budget_lines`)을 빼고 같음 + `elements.txt`(정렬한 줄 목록 — (a) 가 보는 것과 같은 집합)·`observation.txt`·`unreachable.txt`·`element_keys.txt`·`console.txt` 같음. 알려진 잡음은 **모든 비교 파일에서** 걸러서 비교한다: yna 콘솔의 캐시 버스터 URL, `[mb-budget]` 줄, hani 페이지 스크립트가 찍는 벽시계 시각(`newsroom -> 22:34:03.588 -> …`)과 taboola `view.id`, hani 머리글이 그리는 오늘 날짜(`2026.12.05 토` — 접근 가능한 이름이라 `elements.txt`·`element_keys.txt`·`observation.txt` 에 들어감). 구현 `scripts/compat-compare.py` — 8자리 이상 숫자·`HH:MM:SS.mmm`·`20YY.MM.DD 요일` 을 `#` 로, `[mb-budget]` 줄 제외. 0단계에서 같은 엔진 두 번 실행 네 쌍(`r5-lay-4d`/`-t2`, `r5-lay-4a`/`-t2`, `r5-act-1a`/`-t2`, `r5-lay-4d-t2`/`r5-final`)이 이 필터로 차이 0 임을 확인. 다르면 멈춤.
   코퍼스에는 **픽셀 출력이 없다** — 그림 변화는 엔진 그림 테스트·스냅샷 테스트(1 에 포함)만 본다.
5. 레이아웃·그리기·히트 파일을 옮긴 커밋은 **퍼저 3만**(`MB_FUZZ_CASES=30000 cargo test --release -p <그리기 크레이트> --test fuzz_layout -- --ignored --nocapture --test-threads=1`).
6. 옮긴 파일은 `git mv` 로(이력 보존). 커밋에 파일을 **하나씩 더한다**(`git add -A` 금지 — 사용자 파일이 섞이지 않게).

5단계 커밋은 1–3 + 4 를 돌리되, 4 의 차이를 **판정**한다(멈추고 보고 → 원인이 의존성 변경이고 받아들일 만하면 사용자 확인 뒤 진행).

---

## 0단계 — 기준선

- D10 대로 문서 커밋. → ✅ `bfdebc5`(6차·5.5차 문서 + `AGENTS.md` 로드맵 한 줄).
- textClipping 사용자 파일(리뷰 9·D10): 사용자 요청으로 `~/Desktop/` 으로 옮김(2026-12-06, 지우지 않음) → `crates/mb-runtime/` 에 추적 안 되는 파일 없음, 1단계 `git mv` 가 끌고 갈 것 없음.
- `r55-base`: HEAD 오프라인 코퍼스. `r5-final` 과 검증 4 — 시간 열 밖 같아야 함(다르면 멈춤 — 캐시나 환경이 바뀐 것).
- `cargo test --workspace -- --list` 기준 목록과 합계를 이 문서에 적는다.
- 노력 1일.

### 만든 것 (커밋 전)

**`scripts/verify.sh <라벨> [--base <라벨>] [--corpus-base <라벨>] [--corpus]`** — 검증 프로토콜 1–4 를 차례로, 첫 실패에서 멈춤. `--base` 기본값 `r55-base`(테스트 목록·코퍼스 둘 다의 기준), `--corpus-base` 는 코퍼스 쪽 기준만 바꿈(기본 = `--base`). 결과 파일은 `compat-cache/verify/`(git 무시 — `cargo clean` 에도 남는다; 테스트 이름은 실사이트 내용이 아니지만 추적 안 하는 자리에 둠).
1. `cargo test --workspace` → 로그 `compat-cache/verify/<라벨>-test.log`. 실패면 `FAILED`·`panicked`·`error` 줄 40 개를 보여 주고 멈춤. `test result: ok.` 줄의 `passed` 를 더한 합계 → `<라벨>-passed.txt`.
   `cargo test --workspace -- --list` 에서 `: test`/`: bench` 줄의 **마지막 `::` 조각**만 정렬 → `<라벨>-tests.txt`(줄 수·겹친 이름 수·`shasum` 앞 12 자를 찍음; 빈 목록이면 멈춤). 라벨 = 기준이면 기록만. 아니면 기준 목록이 **없을 때 멈추고**(조용히 건너뛰지 않음), `diff`(다르면 `<라벨>-tests.diff` 에 남기고 멈춤) + 합계 같음.
2. `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`.
3. `git ls-files | grep -c compat-cache` → 0.
4. `--corpus` 일 때만: `MB_NET_CACHE`(기본 `$PWD/compat-cache/net`)·`MB_NET_CACHE_OFFLINE=1` 을 걸고(변수 이름은 코드에서 확인 — 이 둘뿐) `compat-corpus.sh run <라벨>`(release `compat_probe` 를 빌드). 라벨 ≠ 코퍼스 기준이면 `compat-corpus.sh diff <기준> <라벨>` 를 **참고로** 찍고(비어 있지 않아도 멈추지 않음), 판정은 `scripts/compat-compare.py <기준> <라벨>`.

검증 5(퍼저 3만)는 스크립트에 넣지 않았다 — release 빌드 + 레이아웃 30k 약 2분(5차 4d 122초)으로 매 커밋엔 무겁고, 레이아웃·그리기·히트 파일을 옮긴 커밋에만 필요해서 따로 돌린다.

**`scripts/compat-compare.py <기준> <라벨>`** — 검증 4(b). `compat-cache/corpus/<라벨>/corpus-report.tsv` 를 `name` 열로 짝짓고(열 순서가 바뀌어도 됨) 시간 열 여섯을 **이름으로** 뺀 나머지 열이 같은지, 사이트별 `elements.txt`(정렬)·`observation.txt`·`unreachable.txt`·`element_keys.txt`·`console.txt` 가 같은지 본다. 모든 파일이 알려진 잡음 필터를 거친다(검증 4(b)). TSV 는 따옴표를 해석하지 않고 읽는다(`QUOTE_NONE` — 값 속 `"` 가 줄을 합치지 않게). 사이트 목록이 다르거나 한쪽에만 파일이 있어도 차이. 차이마다 한 줄, 있으면 exit 1.

**잡음 필터를 정한 근거(2026-12-06)**: 같은 엔진 두 번 실행 `r5-lay-4d` 대 `r5-final` 이 처음엔 hani 의 `observation.txt`·`console.txt` 에서 달랐다(`compat-corpus.sh diff` 는 빈 출력). 차이는 페이지 스크립트(taboola newsroom)가 찍는 벽시계 시각 `22:34:03.588` ↔ `22:49:52.597` 과 `view.id` 18 자리 숫자뿐 — 엔진과 무관. `HH:MM:SS.mmm` 필터를 더하고 `observation.txt` 에도 같은 필터를 걸자 네 쌍(`r5-lay-4d`/`-t2`, `r5-lay-4a`/`-t2`, `r5-act-1a`/`-t2`, `r5-lay-4d-t2`/`r5-final`)이 모두 차이 0. 다른 엔진 쌍 `r5-lay-4c` 대 `r5-lay-4d`(4d 가 `outline` 을 그리게 됨)는 18 사이트의 `parse_only` 열 차이를 잡고 그 밖은 0 — 필터가 진짜 차이를 가리지 않는다.

**날짜 필터(2026-12-06, 사용자 — "날짜 필터 추가")**: 기준선 `r55-base` 를 `r5-final`(전날 실행)과 비교하자 `compat-corpus.sh diff` 가 hani 한 줄을 냈다 — 머리글 링크 이름의 `2026.12.05 토` → `2026.12.06 일`(페이지 스크립트가 그리는 오늘 날짜, 같은 날 실행한 위 네 쌍에는 안 보였음). `elements.txt`·`element_keys.txt`·`observation.txt` 셋이 이것 때문에 달랐다. 이 꼴(`20YY.MM.DD` + 한글 요일)은 코퍼스 전체에 그 한 곳뿐. 선택지는 가(비교에 날짜 필터 — 도구만) / 나(오프라인 실행의 JS 시계를 고정 시작 시각에서 — 엔진·도구 변경, 동작 변화 0 범위 밖, 기준선 다시)였고 가로 정했다. 그래서 `elements.txt` 도 compare 스크립트가 (정렬·필터 뒤) 비교하고, 필터 없는 `compat-corpus.sh diff` 는 참고로만 남겼다. 확인: 필터 뒤 위 같은 엔진 네 쌍·`r5-final`/`r55-base` 차이 0, 다른 엔진 쌍은 그대로 잡힘(`r5-lay-4c`/`4d` 18 사이트 `parse_only`, `r5-base`/`r5-final` 은 `elements.txt` 11 사이트, `r5-js-0`/`r5-js-8` 5, `r5-act-1a`/`1e` 2).

### 기준선 결과 (2026-12-06, HEAD `bfdebc5` + 커밋 전 스크립트)

명령 `scripts/verify.sh r55-base --corpus-base r5-final --corpus` (다른 빌드·에이전트 없이). 첫 실행은 날짜 잡음에서 멈췄고(위), 필터를 더한 뒤 코퍼스는 다시 돌리지 않고 `compat-compare.py r5-final r55-base` 만 다시 봤다(실행 결과는 그대로, 판정만 바뀜).

- **테스트**: 1570 통과(22 개 결과 줄의 합), `#[ignore]` 3(퍼저 긴 실행 — 합계 밖).
- **테스트 이름 목록**(`compat-cache/verify/r55-base-tests.txt`): **1573 줄**(= 1570 + `#[ignore]` 3), 겹친 이름 2 개(`absolute_box_resets_flow_clip_for_its_text`·`body_overflow_hidden_does_not_clip_page` — 다른 모듈의 같은 이름, 다중집합이 둘 다 센다), `shasum` 앞 12 자 **`c0245e7e2c09`**. 1–4단계의 모든 커밋은 이 목록과 같아야 한다.
- **clippy `-D warnings`·fmt**: 통과. **추적된 `compat-cache`**: 0.
- **코퍼스 `r55-base`**: 25 사이트, 결과 열은 `r5-final` 과 같음(`ok`·`ok*` 21, `skipped` 2 — 11st·oldreddit, `blocked` 2 — stackoverflow·w3c). `r5-final` 대비: 필터 없는 `diff` 는 hani 날짜 한 줄, **`compat-compare.py` 차이 0**.

### 남은 것

- 커밋(사용자 확인 뒤): `scripts/verify.sh`·`scripts/compat-compare.py`·이 문서. 파일을 하나씩 더함.

## 1단계 — 크레이트 이름·경계 (D1 A 기준)

### 세부 항목
1. `git mv crates/mb-engine crates/mb-render`, `git mv crates/mb-runtime crates/mb-page`.
2. `crates/mb-style/` 새로: `git mv` 로 `mb-dom/src/{css, style, dom_select.rs}`·`tests/var_depth.rs`·`examples/css_diag.rs` 를 옮김. `mb-style/Cargo.toml` = `cssparser`·`selectors`·`precomputed-hash` + `mb-dom`. `mb-dom/Cargo.toml` 에서 그 셋을 뺌.
3. `mb-style/src/lib.rs` 에 `pub(crate) use mb_dom::dom;` + `#[cfg(test)] pub(crate) use mb_dom::html;` — 스타일 코드의 `crate::dom::…`·테스트의 `crate::html::…` 가 그대로(바뀌는 줄 최소, 엔진·런타임의 기존 지름길과 같은 방식).
4. 매니페스트: 루트 `members`, 각 `path = "../…"`, `[package] name`. **mb-render·mb-page 에 `mb-style` 의존 추가**(mb-page 의 직접 `selectors` 의존은 그대로). **`mb-mcp/Cargo.toml` 23 의 `mb-engine` 의존은 뺀다**(코드 사용 0 — 안 쓰는 의존). `mb-shell` 은 정면을 거치지 않고 `mb_engine` 을 직접 쓴다(`window.rs` 28–30·685·743–744) → `mb_render`.
5. 경로 치환(코드): `mb_engine` → `mb_render`, `mb_runtime` → `mb_page`, `mb_dom::{css, style, dom_select}` → `mb_style::…`. 정면 다시 내보내기·`pub(crate) use` 지름길의 출처를 고침.
6. 스크립트·명령: `compat-corpus.sh` 88(`-p mb-page --example survey_cache`), 퍼저 명령(`-p mb-render --test fuzz_layout` — AGENTS.md·`fuzz_layout.rs` 주석 4곳), README·AGENTS.md 의 `-p` 명령.
7. 모듈 머리 주석(`lib.rs` 넷)을 새 경계로 다시 씀 — 옛 계획("4.9d") 문구 정리. 주석 속 옛 이름 18곳(`compat_probe.rs` 26·`var_depth.rs` 9·`resource.rs` 2·`url.rs` 16·`supports.rs` 33·`window.rs` 25·`error_location.rs` 340·`state/mod.rs` 2591 …). **완료 기준**: `grep -rnE "mb[-_](runtime|engine)"` 가 의도한 곳(옛 문서·대응표·이 문서)만.
8. 살아 있는 문서 경로(D2 가): AGENTS.md·README·concept·spa-roadmap·compat-round6. 옛 문서 머리에 한 줄.
9. 사용자에게: `.claude/settings.local.json` 129 의 규칙과 `.idea/mini-browser.iml`(git 무시)이 옛 경로를 가리킴(사용자 파일 — 사용자가 고침), 기억 메모의 퍼저 명령 갱신(이쪽은 내가).
10. 확인된 것(영향 없음): `build.rs` 없음, `CARGO_PKG_NAME`·`module_path!` 없음, `CARGO_MANIFEST_DIR` 은 깊이만, `#[path]` 는 mb-agent 안, `eval/scenarios` 는 mb-agent 경로만, 골든·고정물에 크레이트 이름 없음, 세션 로그의 `"mb_mcp"` 그대로.

### 위험
- `target/` 에 옛 크레이트 산출물이 남는다(디스크만 — 필요하면 `cargo clean -p`).
- 이름이 다른 크레이트끼리 같은 모듈 이름(`resource` 가 mb-dom 과 mb-runtime 둘)이 있다 — 그대로 두되 3단계 점검 항목.

### 노력
1일.

### 결과 (2026-12-06)

계획대로 했다 — 벗어난 것 없음.
- `git mv`: `crates/mb-engine` → `crates/mb-render`, `crates/mb-runtime` → `crates/mb-page`, `mb-dom/src/{css,style}/`·`dom_select.rs`·`tests/var_depth.rs`·`examples/css_diag.rs` → `crates/mb-style/`. 경계 재확인: 스타일 쪽 외부 의존은 `cssparser`·`selectors`·`precomputed_hash` 뿐, DOM 쪽(dom·html·url·resource·profile·`decode_peak.rs`)은 그 셋을 안 씀 → `mb-dom/Cargo.toml` 에서 셋을 뺌.
- 크레이트 머리 주석 넷(`mb-dom`·`mb-style`·`mb-render`·`mb-page` `lib.rs`)을 새 경계로 다시 씀. 옛 계획 문구("4.9d"·"4.9e"·"root crate")가 남아 있던 `mb-dom` `resource.rs`·`url.rs`, `mb-render` `input.rs` 머리 주석도 지금 구조로.
- 코드 치환은 바이트 단위(`element.rs` 의 NUL 보존 — 이 파일은 옛 이름이 없어 안 바뀜): `mb_engine`/`mb-engine` → `mb_render`/`mb-render`, `mb_runtime`/`mb-runtime` → `mb_page`/`mb-page`(36 파일). `mb_dom::{css,style}` 을 직접 쓰던 곳 넷(`var_depth.rs`·`css_diag.rs`·`fuzz_layout.rs`·`layout/mod.rs` `MAX_CSS_LENGTH`)을 `mb_style` 로. 첫 빌드에서 통과.
- 문서: 살아 있는 문서(AGENTS.md·README·concept·spa-roadmap·compat-round6)는 새 이름·경로(크레이트 트리 다시 씀, concept 의 상자 그림 폭 맞춤), 옛 문서 넷(compat-round3·4·5·survey)은 머리에 한 줄, AGENTS.md 에 대응표. 한국어 조사가 이름에 붙은 곳(`mb-page 이`)은 README 한 곳뿐 — 고침. 살아 있는 문서가 인용하는 `crates/…` 경로는 모두 있음(스크립트로 확인).
- 완료 기준 `git grep -nE "mb[-_](runtime|engine)"` → 옛 문서 넷·이 문서·AGENTS.md 대응표 두 줄만.
- 사용자 파일은 안 건드림: `.claude/settings.local.json` 129 와 `.idea/mini-browser.iml` 이 옛 경로를 가리킨다(사용자가 고침).
- **검증** `scripts/verify.sh r55-crate --corpus`: 테스트 1570, 이름 목록 같음(`c0245e7e2c09`), clippy·fmt 통과, 코퍼스 `r55-base` 와 같음(필터 없는 `diff` 도 빈 출력). 퍼저 3만(`-p mb-render`, release): 레이아웃 30,000 실패 0(4.54 ms/케이스 — 시간은 판정 밖)·CSS 토큰 30,000 패닉 0·이미지 30,000 실패 0.

## 2단계 — `AGENTS.md` 줄이기 (D4 B)

- 새 `docs/history.md`: "테스트 기준선 이력"(줄 105 를 글자 그대로), "호환성 차수 요약"(로드맵 긴 줄들), 그 밖 이력성 단락. 옮긴 단락마다 원래 절 이름을 적음.
- 새 `docs/gotchas/<영역>.md`(D4 의 영역들): 함정 절의 각 소절을 **글자 그대로** 옮김(1단계에서 바뀐 경로만 반영된 상태).
- AGENTS.md: 기준선 한 줄 + 링크, 차수당 한 줄, 크기 표를 새 경로·실제 줄 수로(4단계 뒤 한 번 더), 크레이트 대응표(D2), 함정 색인(함정마다 제목 + 원문 첫 문장 + 링크), 규칙 둘("그 영역을 만지기 전에 `docs/gotchas/<영역>.md` 를 읽는다", "테스트 수가 바뀌면 AGENTS.md 한 줄 + `history.md` 덧붙임, 새 함정은 `docs/gotchas/` + 색인 한 줄").
- 완료 기준: AGENTS.md ≤ 45KB, **지운 문장 0** — 옮기기 전 AGENTS.md 의 문장 집합이 (새 AGENTS.md ∪ history.md ∪ gotchas/*) 에 모두 있음(스크립트로 확인, 경로만 바뀐 문장은 1단계 대응표로 맞춤).

노력 1일.

### 결과 (2026-12-06)

- **AGENTS.md 137,755 → 42,099 바이트**(목표 ≤45KB). 옮긴 것:
  - `docs/history.md`(14.9KB): 테스트 기준선 줄(13KB) 글자 그대로 + 5.5차 한 줄, 로드맵의 호환성 차수 줄 글자 그대로. AGENTS.md 에는 기준선 한 줄(1570, `#[ignore]` 3, 이력 링크, 바뀌면 고칠 규칙)과 차수당 짧은 한 줄.
  - `docs/gotchas/`(9 파일, 함정 46 소절 — 글자 그대로): `dom`(3)·`css`(13)·`layout`(5)·`paint`(4)·`js`(11)·`network`(1)·`agent`(1)·`deps`(5)·`shell`(3)(괄호는 소절 수). 영역 나눔은 D4 의 영역 목록대로; "숨김은 계산값 셋, 히트는 페인트 순서"(히트·활성화·포인터·스크롤·핀이 한 소절)는 `paint`("그리기·히트·입력")에 뒀다 — 소절을 쪼개지 않음(글자 그대로 원칙). `element.rs` NUL 은 `js`, Workspace split 은 `deps`, 디자인 토큰은 `shell`.
- **색인**: 함정마다 한 줄 — 제목(코드 주석이 `AGENTS.md "테스트 HTML 과 루트"` 처럼 제목으로 가리키므로 제목은 원문 그대로, 꼬리표 "(호환성 N차 …)" 만 뗌) + 링크 + **원문 첫 문장이 300 바이트 이하일 때만** 그 문장(46 중 14). 첫 문장을 다 붙이면 색인이 22KB 라 목표를 넘는다 — 긴 문장을 줄여 쓰면 뜻이 어긋날 위험(D4 위험)이 있어 자르지 않고 뺐다.
- 규칙 둘을 함정 절 머리에: "그 영역을 만지기 전에 `docs/gotchas/<영역>.md` 를 읽는다", "새 함정은 그 파일 + 색인 한 줄". 기준선 줄에 "바뀌면 이 줄 + `history.md` 한 줄".
- Hot Paths 표의 줄 수를 실제 값으로(`state/mod.rs` ~2320 → 3,817, `layout/mod.rs` ~2920 → 5,520 …) — 4단계 뒤 한 번 더.
- **지운 문장 0** — 옮기기 전 AGENTS.md(`b53fe40`)의 비어 있지 않은 줄과 문장을 (새 AGENTS.md ∪ history.md ∪ gotchas/*) 에서 찾았다: 없는 것은 Hot Paths 표 일곱 줄(줄 수만 바꿈 — 의도)뿐.
- 검증: `scripts/verify.sh r55-agents`(1–3) — 1570·이름 같음·clippy·fmt. 바뀐 것이 `.md` 뿐이라 코퍼스(4)는 돌리지 않음.

## 3단계 — 건강 점검 보고서

새 구조에서 아래를 재고 결과를 이 문서의 "점검 결과" 절에 적는다. **바로 고치는 것은 동작 변화 0 이고 한 줄짜리**(주석 정리·`#[allow(dead_code)]` 중 실제로 죽은 코드 지우기·안 쓰는 의존성 빼기)만. 나머지는 목록으로 사용자에게.

| 점검 | 방법 | 결과 처리 |
|---|---|---|
| 안 쓰는 의존성 | `cargo machete`(D5) | 확인 뒤 뺌 |
| 죽은 코드 | `#[allow(dead_code)]` 6곳 하나씩, `pub` 인데 크레이트 밖에서 안 쓰는 항목(검색) | 지우거나 이유 주석 |
| clippy pedantic 맛보기 | `cargo clippy --workspace -- -W clippy::pedantic` 경고를 **규칙별 개수**로 | 보고만 — 켤 규칙 후보를 사용자에게 |
| `unsafe` | 4곳(`mb-dom/src/resource.rs`·`tests/decode_peak.rs`·`mb-page/examples/profile_load.rs`·`js/modules.rs` — 5차 3d 때 검토함) | `SAFETY:` 주석이 있는지·아직 필요한지 |
| NUL 바이트 | `element.rs` 97 | 주석 안의 `\0` 를 이스케이프 글(`\\0`)로 — 동작 0, `grep` 이 다시 읽음. AGENTS.md 함정 절 갱신 |
| 문서 ↔ 코드 | AGENTS.md 함정 절의 주장(경로·함수 이름)이 지금도 있는지 — 이름 검색 | 낡은 것 목록 |
| 크레이트 의존 방향 | `cargo tree -e normal --workspace -d`(중복 버전)·내부 의존 그래프 | 그림 + 중복 버전 목록 |
| 같은 이름 모듈 | `resource`(mb-dom·mb-page) 등 | 이름 바꿀지 목록 |
| `.gitattributes` | `*.rs` 만 있음 | D6 가면 `*.js` 더함 |
| 빌드 시간 | `CARGO_TARGET_DIR=target/timings cargo build --release --timings`(따로 대상 디렉터리 — `cargo clean` 은 `target/release/mb-mcp` 와 probe 를 지우므로 쓰지 않음) | 크레이트별 시간 — C(엔진 나누기) 판단 근거 |
| 테스트 시간 | 대상별 `cargo test` 시간, 느린 테스트 상위 10 | 보고 |
| 취약점·라이선스 | `cargo audit`(D5) | 보고, 심각하면 바로 사용자에게 |
| `TODO`/`FIXME` | 1개 | 보고 |

노력 1.5일.

### 점검 결과 (2026-12-06, `7e2bf97` 위)

**바로 고친 것**(동작 변화 0):
- **깨끗한 release 빌드가 실패하던 것** — 계획에 없던 발견. 따로 대상 디렉터리(`target/timings`)에서 `cargo build --release` 가 `E0463: can't find crate for \`rquickjs_macro\`` 로 멈췄다. 원인: Cargo release 기본 `strip = "debuginfo"` 가 proc-macro dylib 에도 Xcode `strip -S` 를 돌리고, Xcode 27.2 결과물을 dyld 가 `mis-aligned LINKEDIT string pool` 로 거절한다(Python `ctypes` 로 `dlopen` 해서 확인; 2026-11-14 에 만든 같은 해시의 dylib 으로 바꿔 끼우면 지나감). `target/release` 는 옛 dylib 을 다시 써서 안 드러났을 뿐 — 새 클론·5단계의 `cargo update`·툴체인 바꿈이 모두 걸린다. 해결: 루트 `Cargo.toml` 에 `[profile.release.build-override] strip = false`(proc-macro·빌드 스크립트만 — 배포 실행 파일은 그대로 strip, 새로 만든 `mb-mcp` 가 `initialize` 에 답함). 함정 `docs/gotchas/deps.md` + 색인 한 줄.
- 죽은 코드: `js/util.rs` 의 `#[allow(dead_code)]` 셋(`coerce_string`·`nth_arg_as_string`·`first_arg_as_string`) — 실제로 아무도 안 부름 → 지움. `layout/clip.rs` `ClipGraph::nearest_pin`(4b 에서 생김, `pub` 이라 경고가 안 났다 — 워크스페이스 어디서도 안 부름, 문서에도 없음) → 지움. 남은 `#[allow(dead_code)]` 넷은 `compat_probe` 예제와 테스트가 `#[path]` 로 같은 파일을 나눠 쓰는 것이라 정당 — 테스트 쪽 둘에 이유 주석.
- NUL 바이트: `element.rs` 의 NUL 이 든 주석은 아무것도 만들지도 읽지도 않는 옛 "stale 표식" 설명이었다 — 주석을 사실대로 다시 씀. 추적 파일의 NUL 0. 함정 절을 일반 규칙("소스에 NUL 바이트를 넣지 말 것")으로.
- 문서 ↔ 코드: 함정 절의 경로·함수 이름을 다 찾았다 — 낡은 것은 하나(`css.md` popover: `state::find_popover_invoker` → `JsRuntime::invoke_popover` 는 이제 `js/activation.rs` `popover_target` → `__mb_popover_invoke`) → 고침. 나머지 "없는 이름"은 코퍼스 출력 파일 이름·외부 상수·"이제 없음"이라 적은 옛 평평한 경로.

**잰 것**:

| 점검 | 결과 |
|---|---|
| 안 쓰는 의존성(`cargo machete` 0.9.1 — 0.10.1 은 rustc 1.94.1 에서 E0658) | 0 |
| `pub` 인데 다른 크레이트가 안 쓰는 항목 | agent 31·dom 5·mcp 124·page 105·render 49·shell 2·style 49 — 같은 크레이트 안에서는 다 쓰임(`nearest_pin` 하나 빼고 — 지움). `pub(crate)` 로 좁히기는 4단계·6차에서 파일 만질 때 |
| `unsafe` | 4곳 모두 `SAFETY:` 주석 있음, 아직 필요(`resource.rs` 149 바이트 보기·`decode_peak.rs` 할당 계측·`profile_load.rs` 같은 것·`js/modules.rs` QuickJS FFI) |
| `TODO`/`FIXME` | 1 — `mb-page/tests/main_tests.rs` 1455 |
| 같은 이름 모듈 | `resource`(mb-dom = 데이터·디코드, mb-page = 병렬 받기) — 하는 일이 달라 이름 바꿀 후보: mb-page 쪽 `subresource`·`fetch_resources` |
| `.gitattributes` | `*.rs`·`*.toml`·`*.md`·`*.lock` — D6(4단계)에서 `*.js` 더함 |
| 내장 JS(D6 준비) | `js/*.rs` 의 상수 31 개·6,271 줄 — 큰 것 `DOM_API_BOOT` 849·`DOM_BOOTSTRAP` 608·`PLATFORM_BOOT` 558·`CUSTOM_ELEMENTS_BOOT` 479·`EVENT_BOOT` 458·`HTML_API_BOOT` 373. `mod.rs`·`window.rs` 에 상수 아닌 원시 문자열도 있음 |

**취약점**(`cargo audit` 0.23.0):
- **`url` 2.5.8 — RUSTSEC-2026-0592(`Url::origin` 이 중첩 `blob:` URL 에서 끝없이 자기를 부름) — 페이지 스크립트가 닿는다.** `js/url_api.rs` `parts` 가 JS `new URL(…)` 마다 `url::quirks::origin` → `Url::origin` 을 미리 부른다(권고문이 예로 든 Servo `URL.origin` 과 같은 꼴). 잰 것(release `mb-mcp --preview`, 로컬 `127.0.0.1` 테스트 페이지 — `new URL("blob:".repeat(N) + "https://a.test/").origin`): N = 20,000 은 지나감(엔진이 메인 스레드 8 MiB 스택에서 돎), **N = 200,000 은 120 초 넘게 멈춤**(단계마다 남은 문자열을 다시 파싱 — 제곱 시간). 권고문: 2 MiB 스택 스레드면 N = 10,000(50KB)에서 스택 넘침 = **abort**(`catch_unwind` 로 못 막음 — 세션 통째로 죽음). 고침 = `url` 2.5.9(`blob:` 안쪽이 `http`·`https`·`file` 일 때만 그 출처, 아니면 불투명 — 자기를 안 부름; 명세대로라 `blob:blob:https://…` 의 `origin` 은 `"null"` 로 바뀜). 5단계 `cargo update` 에 들어 있었지만 **사용자 "지금 올려" — 4단계 전 커밋 하나로 앞당김**([3단계 뒤 — `url` 2.5.9](#3단계-뒤--url-259-사용자-지금-올려)). 처음 점검에서 "닿지 않음"이라 적었던 것은 `origin()` 직접 호출만 찾은 잘못 — `quirks::origin` 을 놓쳤다.
- 경고: `chrono`·`ttf-parser` 관리 안 됨(둘 다 간접 의존), `pin-project-lite` 0.2.17 yanked(5단계 `cargo update` 가 바꿈).

**중복 버전**(`cargo tree -d`): `base64` 0.22/0.23 · `bitflags` 1/2 · `font-types` 0.11/0.12 · `getrandom` 0.2/0.3/0.4 · `miniz_oxide` 0.8/0.9 · `objc2` 0.5/0.6(+ `app-kit`·`foundation`) · `read-fonts` 0.37/0.41 · `skrifa` 0.40/0.44 · `smol_str` 0.2/0.3 · `syn` 2/3. 우리가 고를 수 있는 것은 5단계의 `base64` 0.23·`getrandom` 0.4(D8) — 폰트 쌍(`read-fonts`·`skrifa`·`font-types`)은 `cosmic-text`/`swash` 와 `resvg` 가 따로 끌어온다(`resvg` 0.50 이 줄일 수도 — 5단계에서 다시 셈).

**내부 의존 그래프**(일반 의존만 — 순환 없음, 위에서 아래로):

```
mb-dom (2,491 줄)
  └─ mb-style (20,947)
       └─ mb-render (24,921)          ← mb-dom 도 직접
            └─ mb-page (25,616)       ← mb-dom·mb-style 도 직접
                 ├─ mb-agent (5,384)
                 ├─ mb-shell (898)    ← mb-render 도 직접
                 └─ mb-mcp (13,807)   ← mb-agent·mb-shell
```
(`src` 의 `.rs` 줄 수 — 테스트 디렉터리 제외, 인라인 테스트 포함)

**빌드 시간**(깨끗한 `target/timings`, `--release --workspace --timings`, 위 `strip` 고친 뒤): 벽시계 **49.2 초**, CPU 394 초, 단위 355. 가장 긴 단위: `image` 19.8 · `read-fonts` 0.41 16.0 · `skrifa` 0.44 15.7 · `read-fonts` 0.37 15.5 · `rustls` 14.3 · `swash` 13.8 · **`mb-style` 13.8** · `rquickjs-sys` 빌드 스크립트 13.6 · `mb-render` 11.2 · `mb-page` 10.0. 우리 크레이트는 사슬이라 줄지어 선다: `mb-dom` 12.8 초에 시작 → `mb-style` 20.7 → `mb-render` 25.7 → `mb-page` 27.5 → `mb-mcp` 42.0 → 끝 49.2. 크레이트 하나를 건드린 뒤 release 다시 빌드(`-p mb-mcp`): `mb-dom` 12.6 초 · `mb-style` 12.2 · `mb-render` 10.3 · `mb-page` 9.0 — 아래쪽 크레이트를 고쳐도 위쪽 재빌드 비용 차이가 3 초 남짓이라 **엔진을 더 나누는 것(C)의 빌드 시간 이득은 작다**. `mb-style` 이 줄 수에 비해 느린 것은 `selectors` 제네릭 구현(`dom_select`) 때문으로 보인다 — 6단계에서 볼 거리.

**테스트 시간**(debug, 데워진 캐시): 테스트 몸통 합 **14.1 초**(대상 30, 1570 통과) + 문서 테스트 12.4 초(문서 테스트 0 개지만 크레이트마다 `rustdoc --test` 가 돈다). 느린 대상: `fuzz_layout` 4.7 · `actions` 2.8 · `mb-mcp` 단위 1.7 · `e2e` 1.0 · `dom_depth` 0.8 · `var_depth` 0.6. 느린 테스트 상위 10: `layout_fuzz_default_seeds_hold_the_invariants` 4.74 · `ten_thousand_levels_of_nesting_do_not_overflow_the_stack` 3.28 · `settle_waits_for_a_slow_document_load_within_the_wall_clock_budget` 2.54(일부러 기다림) · `worker::tests::an_error_says_when_the_person_changed_the_page` 1.54 · e2e 다섯(각 ~1.0 — 실제 바이너리 띄움) · `script_built_depth_cannot_overflow_the_stack` 0.82.
- **벽시계의 대부분은 테스트가 아니다**: 코드를 고친 뒤 `cargo test --workspace` 는 컴파일 41 초 + 테스트·문서 26 초인데 실제로는 340 초 걸렸다. 차이는 **macOS 가 새로 링크한 실행 파일을 처음 띄울 때 검사하는 시간** — 같은 `actions` 테스트 바이너리를 링크 직후 `--list` 로 띄우면 6.1 초, 두 번째는 0.08 초. 테스트 바이너리 ~30 개 × 수 초. 줄이는 법(사용자 결정 — 아래 목록): 터미널 앱을 "개발자 도구"로 등록(시스템 설정 → 개인정보 보호 및 보안 → 개발자 도구; `spctl developer-mode enable-terminal` 이 그 항목을 보이게 함), 또는 통합 테스트 대상 수를 줄임. 4단계에서는 **테스트 대상을 늘리지 않는다**(계획대로 `main.rs` + 모듈 — 대상 이름 유지).
- 잰 방법: `RUSTC_BOOTSTRAP=1 cargo test --workspace -- -Z unstable-options --report-time`(안정 툴체인에서 libtest 시간 보고). 이 환경 변수가 지문을 바꿔 `target/debug` 를 통째로 다시 빌드한다(10 분) — 다시 잴 때 주의.

**clippy pedantic**(`-W clippy::pedantic`, 켜지 않고 세기만): 경고 1,252 · 규칙 44. 많은 순: `must_use_candidate` 226 · `cast_precision_loss` 161 · `cast_possible_truncation` 135 · `elidable_lifetime_names` 101(97 이 `mb-style`) · `cast_sign_loss` 92 · `redundant_closure_for_method_calls` 63 · `missing_errors_doc` 48 · `cast_lossless` 38 · `doc_markdown` 36 · `match_same_arms` 34 · `semicolon_if_nothing_returned` 28 · `format_push_string` 28 · `too_many_lines` 27 · `needless_pass_by_value` 23 · `single_match_else` 22 · `needless_raw_string_hashes` 20(D6 가면 사라짐) · 나머지 28 규칙은 각 18 이하.

**사용자에게 — 고를 것**(이번 단계에서 손대지 않음):
0. ~~`url` 2.5.9 를 지금 올릴지~~ — 결정됨: 사용자 "지금 올려"(아래 절).
1. **켤 pedantic 규칙 후보**(기계적으로 고쳐지고 뜻이 바뀌지 않는 것): `elidable_lifetime_names`(101 — 거의 `mb-style`, `cargo clippy --fix`)·`redundant_closure_for_method_calls`(63)·`semicolon_if_nothing_returned`(28)·`needless_raw_string_hashes`(D6 뒤 남는 것)·`manual_let_else`(14)·`unnested_or_patterns`(7). 켜지 말 것 권고: `cast_*`(그래픽 좌표 변환이 본업 — 소음), `must_use_candidate`·`missing_errors_doc`(내부 API), `too_many_lines`·`many_single_char_names`(기하 코드).
2. 테스트 벽시계 — 터미널을 "개발자 도구"로 등록할지(사용자 시스템 설정이라 내가 하지 않는다).
3. `resource` 이름 겹침 — mb-page 쪽 이름 바꿀지(바꾼다면 4단계 때 같이).
4. `pub` → `pub(crate)` 좁히기 — 하면 죽은 코드가 경고로 드러난다(이번엔 손으로 찾은 `nearest_pin` 하나). 6차에서 파일 만질 때 조금씩 할지, 한 번에 할지.
5. `TODO` 1 개(`main_tests.rs` 1455) — 그대로 둘지.

**사용자 쪽에서 고칠 것**(파일이 사용자 것): `.claude/settings.local.json` 129 줄과 `.idea/mini-browser.iml` 이 옛 경로(`crates/mb-runtime/…`)를 가리킨다.

### 3단계 뒤 — `url` 2.5.9 (사용자 "지금 올려")

- `cargo update -p url --precise 2.5.9` — `Cargo.lock` 에서 `url` 2.5.8 → 2.5.9 와 짝 `form_urlencoded` 1.2.2 → 1.2.3 만 바뀜.
- 회귀 테스트 `tests/js_api.rs` `nested_blob_url_origin_is_opaque_and_does_not_recurse`: `blob:https://a.test/x` 의 `origin` 은 그대로 `https://a.test`, `blob:blob:…` 과 `blob:` ×10,000 은 `null`. **2.5.8 로 잠깐 되돌려 돌리면 테스트 스레드가 스택 넘침으로 abort**(SIGABRT) — 엔진에서 실제로 죽는 것을 확인, 2.5.9 에서는 0.02 초.
- 테스트 1570 → **1571**(이름 하나 더 — 이름 목록 1574·sha `d8004106648f`; `verify.sh r55-url --base r55-url --corpus-base r55-base --corpus` 통과, `r55-base` 와 이름 차이는 이 테스트 하나, 코퍼스 차이 0). `verify.sh` 의 이름 비교 기준을 새 기준선 `r55-url` 로 바꾼다 — `r55-base` 와의 차이가 이 테스트 하나뿐인지 따로 확인. 4단계부터 `--base r55-url`(코퍼스는 계속 `--corpus-base r55-base`).
- 5단계 5c(`cargo update`)에서 `url` 은 이미 올라가 있음.

## 4단계 — 큰 파일 쪼개기

### 원칙
- **옮김만**: 함수 몸통을 고치지 않는다. 바뀌는 것은 `mod`·`use`·가시성(`pub(super)`)·경로 깊이(`super::` → `super::super::`)뿐.
- 조각 목표 **1,500 줄 이하**(자연스러운 곳에서). `mod.rs` 에는 `mod` 줄·공개 타입·다시 내보내기·핵심 진입점.
- 바깥 경로 유지: 공개 항목은 `mod.rs` 의 `pub use` 로 옛 경로(`overlay::X`, `view::ScrollState` …)가 그대로.
- **테스트 옮길 때 주의**(Rust 규칙): 테스트가 한 단계 깊어지면 `super::X` → `super::super::X`(또는 `crate::…`), `include_str!` 경로는 매크로가 있는 파일 기준, `use super::*` 는 부모 이름공간에 있는 이름만. 테스트 수는 대상별로 같아야 한다(검증 1).
- 크레이트 하나씩 커밋(조각이 많으면 파일 하나씩).

### 파일별 계획 (조사 — 줄 범위는 `19798dc`)

| 파일 | 계획 | 함정 |
|---|---|---|
| `overlay.rs` → `overlay/` | `mod.rs`(1–110·1034–1250 공개 타입·`button`·`contains`·`clip`, ~350) · `icons`(111–325) · `badges`(326–906) · `pill`(907–1033) · `cards`+`panel`(1251–2258, ~1,010 — 합침) · `narrow`(2259–2500) · `replay`(2501–2810) · `menu`(2811–3158) · `agent_view`(3159–3588) · `sites`(3589–3898) · `tests/`(배지 ~445·패널 카드 ~357·나머지 ~810) | 아이콘 함수 9 개·`clock`·`mode_word`·`paragraph`·`framed_card`·`minutes`·`clip_start`·`panel_timeline`·`panel_cards`·`VIEW_MARGIN`/`VIEW_PAD` 는 `pub(super)`. 테스트만 쓰는 13 항목(`BADGE_TUCK`·`RowIndex`·`view_rows` …)도 `pub(super)` + 테스트 import |
| `layout/mod.rs` | 코드 401 줄 그대로, 테스트 → `layout/tests/`(블록·인라인 / 위치 / 여백·줄·float / flex / grid / 견고성 / % 높이 / 3차 / contents·4차 — 각 300–760) | **소스 검사 테스트**: `layout/tests/` 안으로 가면 `include_str!` 경로가 `"../mod.rs"` 등으로. `layout_tree_with_viewport` → `layout_tree_pass` 순서는 mod.rs 에 그대로. **검사 목록에 `line_clamp.rs`·`clip.rs` 를 더한다**(빠져 있던 것 — 둘 다 `"contents"` 글자가 없음). `box_tree.rs` 는 더하지 않는다 — `"contents"` 를 읽도록 허락된 유일한 파일(펼치기 모듈, 63)이라 반드시 실패한다. 검사 안에 "`box_tree.rs` 는 일부러 뺌" 주석. 3761·3763 의 `super::inline::INLINE_SIZE_COMPUTATIONS` 경로 깊이 |
| `css/mod.rs` | `mod.rs`(1–602) · `sheet.rs`(603–878) · `declaration.rs`(879–1458) · `tests/`(8 주제) | `StylesheetHandler`·`SheetBuild`·`collect_rules`·`parse_declaration_block` 은 `pub(super)`. `CssError`·`selector_over_nesting_cap` 은 mod.rs 에(형제가 `super::` 로 씀) |
| `style/mod.rs` | 코드 그대로(선택: `computed.rs` 539–981), 테스트 → `style/tests/`(10 주제) | 테스트가 공개 API 만 씀 — 쉬움 |
| `state/mod.rs` | `mod.rs`(타입·핵심 impl, ~1,000) · `scripts.rs`(1604–1958 + 577–727 메서드를 둘째 `impl BrowserState`) · `frame.rs`(1171–1569) · `input.rs`(1959–2289) · `forms.rs`(2290–2462) · `boot.rs`(2463–2594) · `tests.rs` | 형제(`events`·`lifecycle`·`pointer`)가 `use super::{…}` 로 mod.rs 의 비공개 항목을 씀 — 옮기면 `pub(super)` + mod.rs 에서 다시 `use`. 파일 사이로 불리는 비공개 메서드(`run_scripts`·`refresh_stylesheets`·`build_or_reuse_view` …)는 `pub(super)` |
| `js/mod.rs` | `mod.rs`(1–734·1439–1523, ~820) · `exec.rs` · `link_tasks.rs` · `dispatch.rs` · `tests/`(6 주제) | `call_hook`·`script_error`·`run_link_tasks`·`settle_link`·`run_script_tasks`·`eval_and_display`·`drain_microtasks`·`in_input_scope`·`fire_details_toggles`·`dispatch_event_inner` 은 `pub(super)` |
| `render/mod.rs` | 코드 497 줄 그대로, 테스트 → `render/tests/`(5 주제 + 지금의 `clip_tests`) | 두 테스트 모듈이 각자 `display_list`·`texts` 도우미를 정의 — 합치면 이름 충돌(모듈 따로 유지) |
| `worker.rs` → `worker/` | `mod.rs`(1–1211) · `tool.rs`(1212–1491) · `tests.rs` | **`crate::worker::tests::{serve_page, worker_on}`**(`pub(crate)`)를 `window_mode.rs` 가 씀 — 모듈 경로·가시성 유지 |
| `view.rs` → `view/` | `mod.rs`(1–327) · `links`(328–568) · `scroll`(569–1222) · `hit`(1223–1438) · `caret`(1439–1636) · `tests.rs` | `collect_link_targets_into`·`collect_image_commands_into`·`moved`·`cut`·`hit_testable`·`box_key`·`node_id_for_layout_box` 는 `pub(super)` |
| `element.rs` → `element/` | `mod.rs`(훅 등록 함수 1–885) · `bootstrap.js`(D6 가) 또는 `bootstrap.rs` · `helpers.rs`(1495–1855) | 형제(`document.rs` 6·`dom_api.rs` 3·`mod.rs` 2)가 `element::X` 로 쓰는 `pub(super)` 도우미는 `pub(in crate::js)` + `element/mod.rs` 에서 다시 내보냄. NUL 바이트는 3단계에서 이미 없앰 |

테스트 파일:

| 파일 | 계획 |
|---|---|
| `mb-page/tests/main_tests.rs` | `tests/main_tests/main.rs` + 주제 모듈(기본·이벤트·타이머·타이핑·키·입력/변경·폼 제출·상태 의사 클래스·textarea·1a 활성화·1b 포인터·1c 스크롤·4b fixed/sticky) — 대상 이름 `main_tests` 유지 |
| `mb-render/tests/fuzz_layout.rs` | `tests/fuzz_layout/main.rs` + `gen`·`judge`·`shrink`·`css_soup`·`images` — 대상 이름 유지, 시드는 위치와 무관. **자기 바이너리를 `--exact` 이름으로 다시 부르는 테스트**(`ten_thousand_levels_of_nesting_do_not_overflow_the_stack` — 3896–3901)는 `main.rs` 에 둔다(경로가 바뀌면 이름이 안 맞음 — `var_depth.rs`·`dom_depth.rs` 도 같은 꼴) |
| `mb-agent/tests/actions.rs` | 고정물·서버(~700 줄) → `tests/actions/fixtures.rs` — `demo_file` 의 상대 경로 깊이 확인 |
| `mb-agent/examples/compat_probe.rs` | `compat_support/*.rs`(`#[path]`)를 더 — CSS 보고(~930)·이상·레이아웃 걷기(~850). `include_str!("../../../scripts/…")` 깊이 확인 |

### 완료 기준
검증 프로토콜 전부 + 퍼저 3만(레이아웃·그리기·뷰) + 1,500 줄 넘는 `src` 파일 목록(남은 것은 이유와 함께) + AGENTS.md 크기 표 갱신.

### 노력
3일.

### 결과 (2026-12-06)

크레이트 하나씩(테스트 파일은 파일 하나씩) 9 커밋 — `d2dd69b`(mb-style)·`e886b8e`(mb-render)·`6fdbce2`(mb-page state·js)·`3c8c0d4`(D6 부트스트랩 JS)·`6ba9a78`(mb-mcp)·`dc74acb`(`main_tests`)·`6c1a770`(`fuzz_layout`)·`87bf4c2`(`actions`)·`4195bfa`(`compat_probe`). 바뀐 것은 `mod`·`use`·`pub(super)`·경로 깊이·`include_str!` 경로뿐 — 커밋마다 원본과 새 파일들의 줄 다중집합을 비교해 차이가 이것들과 `cargo fmt` 의 줄 재배치뿐임을 확인했고, 대상마다 테스트 이름(끝 마디) 목록이 같음을 확인했다.

계획과 다르게 한 것:
- `state/input.rs` → **`state/editing.rs`**: `input` 은 `crate::input`(WindowInput)과 이름이 겹친다.
- `element.rs` 는 **나누지 않음**: D6 으로 JS 31 개(`js/boot/*.js`, `include_str!`)가 빠져 1,855 → 1,246 줄이라 목표 안. 바이트 같음은 일회성 테스트로 확인(커밋 전 지움), 31 개 모두 `node --check` 통과, `.gitattributes` 에 `*.js text`.
- `render/` 의 두 번째 테스트 모듈은 `render/tests/` 안이 아니라 **`render/clip_tests.rs`**(같은 깊이): 두 모듈이 각자 `display_list`·`texts` 도우미를 정의해 합치면 이름이 겹친다(계획의 함정 그대로) — 모듈을 따로 둔 채 파일만 뺐다.
- `layout/tests/contents.rs` 의 소스 검사에 `line_clamp.rs`·`clip.rs` 를 더했다(계획대로 — 빠져 있던 것), `box_tree.rs` 는 일부러 뺀다는 주석.
- 퍼저의 `gen` 모듈 → **`generator`**: `gen` 은 2024 판 예약어.
- `main_tests` 는 파일 전체를 감싸던 `#[cfg(test)] mod tests {}` 껍데기를 걷고 `main.rs`(공유 `use`·헬퍼) + 14 주제 모듈(`chrome`·`scripts`·`page_clicks`·`typing`·`key_events`·`input_events`·`forms`·`focus_links`·`textarea`·`loading`·`activation`·`pointer`·`scrolling`·`ime`) — 통합 테스트 대상은 늘 `cfg(test)` 라 동작 같음.
- `compat_probe` 는 계획의 둘(CSS 보고 `css_report.rs`·레이아웃 이상 `layout_anomalies.rs`)만으로는 본체가 1,594 줄이라 도달성 구역(4차 P1/P2·`missing_reason`)도 `compat_support/reachability.rs` 로 — 본체 1,161.
- 테스트 이름의 모듈 경로는 바뀐다(예: `css_soup::css_token_fuzz_long_run`) — 검증은 끝 마디로 비교하고, `--ignored` 긴 실행 셋은 그대로 잡힌다.

1,500 줄 넘게 남은 것(이유):
- `mb-render/src/render/display_list.rs` 1,612 · `mb-agent/src/browser.rs` 1,584 — 조사 표(`19798dc`)에 없던 둘(계획 밖), 둘 다 한 덩어리 패스(페인트 걷기 / `AgentBrowser` impl)이고 목표를 8% 안쪽으로 넘음. 6차에서 그 파일을 만질 때 나눈다.
- `mb-agent/tests/actions/main.rs` 2,160 — 계획대로 고정물(677)만 뺌, 테스트 95 개는 한 파일.
- `mb-page/tests/js_api.rs` 1,921 — 조사 표에 없던 테스트 파일(계획 밖).

**검증** `scripts/verify.sh r55-split --base r55-url --corpus-base r55-base --corpus`: 테스트 1571, 이름 목록 `r55-url` 과 같음(`d8004106648f`), clippy·fmt 통과, 코퍼스 `r55-base` 와 같음(시간 열 밖). 퍼저 3만(`-p mb-render`, release — 긴 실행 셋이 새 모듈 경로로도 잡힘): 레이아웃 30,000 실패 0(4.09 ms/케이스 — 시간은 판정 밖)·CSS 토큰 30,000 패닉 0·이미지 30,000 실패 0. AGENTS.md 크기 표를 새 구조·줄 수로 다시 씀(43.8KB), 살아 있는 문서의 옛 파일 경로 넷(`worker.rs`·`overlay.rs`·`fuzz_layout.rs`·`tests/actions.rs`)을 고침.

## 5단계 — 툴체인·의존성

- **5a `[workspace.dependencies]`**: 여러 크레이트가 같이 쓰는 의존(`selectors` ×2·`image` ×3·`getrandom` ×2·`url` ×2·`tokio` ×2 …)을 루트 한 곳으로 — 버전은 그대로(동작 0, 검증 1–4). 이후 올리기가 한 줄.
- **5b 툴체인**(D7): `rust-toolchain.toml` → 1.100.1. 포맷만 바뀌면 그것만 한 커밋, 새 clippy 경고 고침(동작 0 만 — 동작을 바꾸는 제안은 `#[allow]` + 이유). AGENTS.md "Rust 1.94.1 핀" 갱신. 검증 전부 — 컴파일러가 바뀌어 동작이 바뀔 수 있으니 4 의 차이를 판정.
- **5c semver 호환**: `cargo update`(오늘 58개, **`ureq` 는 D11 대로 `~3.5` 로 묶은 뒤**). 검증 전부 — 차이가 나면 범인 패키지를 반으로 나눠 찾음(`cargo update -p`).
- **5d 메이저**(D8): `base64` → `getrandom` → `selectors`(두 매니페스트 한 번에) → `resvg`(마지막, 따로 판정). AGENTS.md 함정 절의 버전 이름 갱신.
- 내려받기: rustup 툴체인(static.rust-lang.org)·crates.io 패키지(개발 도구 — 실사이트 아님, D7·D8 승인에 포함).

노력 2일(`resvg` 의 `Option` 처리·픽셀 판정 포함).

### 결과 (2026-12-06)

7 커밋, 모두 `scripts/verify.sh … --base r55-url --corpus-base r55-base` 통과(테스트 1571, 이름 목록 `d8004106648f` 그대로, clippy `-D warnings`·fmt, 코퍼스 `r55-base` 와 시간 열 밖 같음) + 동작이 바뀔 수 있는 커밋은 퍼저 3만(release — 레이아웃 3.8–4.0 ms/케이스, 모두 실패 0).

| 커밋 | 내용 | 라벨 | 메모 |
|---|---|---|---|
| `5536b33` 5a | `[workspace.dependencies]` — `getrandom`·`image`·`selectors`·`tokio`·`url` | `r55-ws` | `Cargo.lock` 바이트 같음, `cargo tree -f '{p} {f}'` 358 줄 같음. `tokio` 워크스페이스 항목은 `default-features = false`(아래 함정) |
| `be7786a` 5b | 툴체인 1.94.1 → 1.100.1(D7) | `r55-tc` | rustfmt 바뀐 것 0. clippy 새 경고 5 — 모두 동작 같은 고침(`as_chunks::<4>()`·`?`·`sort_by_key(Reverse)` ×3). AGENTS·README 줄 |
| `23c1cda` 5c | `cargo update` 52 개, `ureq` `~3.5`(D11) | `r55-semver` | rustls 0.23.48·`ureq` 3.5.2, `ring` 만 남음. `pin-project-lite` yanked 풀림 |
| `410ae88` 5d | `base64` 0.22 → 0.23 | `r55-b64` | 코드 0, 중복 버전 사라짐(코퍼스 생략 — `mb-mcp` 만 씀) |
| `b7875c6` 5d | `getrandom` 0.3 → 0.4 | `r55-grnd` | 코드 0 |
| `bb2f2d4` 5d | `selectors` 0.42 → 0.43(두 매니페스트 → 워크스페이스 한 줄) | `r55-sel` | 코드 0. 다시 풀면서 `cssparser-macros` 가 syn 3 으로, `getrandom` 0.3(+ `r-efi` 5·`wasip2`·`wit-bindgen`)이 잠금 파일에서 빠짐. `docs/gotchas/deps.md` 절 이름 0.43 |
| `cc3b4cb` 5d | `resvg` 0.49 → 0.50 | `r55-resvg` | 아래 |

**`resvg` 0.50 — 판정.** usvg 0.50 의 `Group::abs_stroke_bounding_box`·`abs_layer_bounding_box` 가 `Option`. `decode_svg` 의 캔버스 범위 검사는 **있는 상자만** 본다(빈 루트는 둘 다 `None` — 그릴 것이 없음), `isolated_layer_pixels` 는 레이어 상자가 없는 그룹을 0 으로 센다(resvg `render.rs` 도 `layer_bounding_box()?` 로 건너뜀). 계획의 "`None` = 그리지 않음"이 resvg 자신의 동작과 같아 렌더 호출을 따로 막지 않았다. 크기가 정해진 내용은 아무리 커도 루트 상자에 들어가 지금처럼 검사된다.
- **처음 시도 — 상자를 계산 못 하는 path 가 있으면 SVG 전체 거절** — 를 뺐다. 이미지 퍼저 디코드 수가 4524 → 4184 로 줄어 찾아보니, 크기 3e38 같은 값이 변환에 NaN 을 만드는 경우였다: 0.49 는 그런 path 를 파싱 때 버렸고, 0.50 은 남기되 상자 `None`·그리기 없음 — 두 버전 다 빈 그림(20 개 비교). 막는 것 없이 동작만 바꾸는 검사였다. 뺀 뒤 디코드 4524·가장 느린 입력 45 ms — 0.49 와 같음.
- **픽셀(D8 규칙).** 기대값을 고친 테스트는 없다. 따로 0.49·0.50 을 나란히 링크한 비교 도구(스크래치, 커밋 안 함)로: 넷 캐시의 실사이트 SVG 405 개(독립 69 + HTML 안 `<svg>` 336) — 그려진 263 개 픽셀 같음, 142 개는 두 버전 같은 에러. 크롬 새로고침 아이콘 8 변형 같음. 합성 SVG 165 개 중 16 개만 다름 — 전부 계획이 예상한 둘: **pattern 타일 가장자리**(원 테두리 몇 픽셀)와 **`feDisplacementMap`**(반투명 도형이 밀리는 모양이 크게 다름). "레이어 상자 없는 그룹 건너뜀"(투명도 그룹 안 높이 0 선)은 차이 없음. 비교 그림 `compat-cache/previews/resvg-049-vs-050.png`(무시됨) 을 사용자가 보고 받아들임(2026-12-06). 어느 쪽이 명세·크롬에 맞는지는 대 보지 못함.
- 폰트 크레이트 중복(`read-fonts` 0.37/0.41·`skrifa` 0.40/0.44·`font-types` 0.11/0.12)은 0.50 으로도 **안 줄었다** — `cosmic-text`/`swash` 쪽이 옛 짝을 끌어온다.

남은 중복(`cargo tree -d`, 3단계의 목록에서): `bitflags` 1/2 · 폰트 셋 · `getrandom` 0.2/0.4 · `miniz_oxide` 0.8/0.9 · `objc2` 0.5/0.6(+ `app-kit`·`foundation`) · `smol_str` 0.2/0.3 · `syn` 2/3 — 모두 간접 의존이라 우리가 고를 수 없다. `base64`·`getrandom` 0.3 은 사라짐.

곁에서 생긴 것:
- **rustup 이 1.29.3 으로 스스로 올라감** — 1.100.1 첫 설치가 rename 오류 뒤 "detected conflict: `bin/rust-gdb`" 로 실패, 핀을 되돌리고 `rustup toolchain uninstall 1.100.1` 후 다시 설치해 해결. 그 과정에서 rustup 자체 갱신(계획 밖 — 사용자에게 알림).
- **5a 코퍼스 잡음** — hani·yna 의 구글 광고 표본 요청(`pagead/js/rum.js`·`googleads … map/v6`)이 같은 빌드의 실행 사이에도 나타났다 사라진다. 세 번째 실행과 HEAD 재실행이 `r55-base` 와 같아 잡음으로 판정, 필터는 그대로(5c 이후에도 `ok*` 표시만 남고 같음).
- **`default-features` 규칙**(cargo 1.100 실험): 워크스페이스 항목이 기본값(켬)이면 멤버의 `default-features = false` 는 **조용히 무시**된다. 워크스페이스 쪽을 `false` 로 두면 멤버가 `default-features = true` 로 다시 켤 수 있다 — 그래서 `image`·`tokio` 의 워크스페이스 항목은 `false`.

## 6단계 — 성능 프로파일

### 목표
엔진이 어디서 시간을 쓰는지 사이트별·단계별로 분해하고 핫스팟 목록을 만든다. 6차 3단계(레이아웃 복사·Bloom)의 과녁을 확인한다. 2026-12-05 사용자 셸 "렉"에 대한 답도 여기서(프레임 시간).

### 세부 항목
- **조용한 기계**: 다른 `cargo`·에이전트·퍼저가 안 돌 때만(5차 교훈 — 병렬 에이전트가 CPU 560%). 시작 전 `uptime`·`ps` 기록.
- **JS 구간 더하기**(측정 코드만 — 동작 0): `MB_PROFILE` 에 `js::run_scripts`(문서 스크립트 전체)·`js::eval`(스크립트 하나)·`js::drain_jobs`(타이머+마이크로태스크)·`js::dispatch_event` 구간. `profile::time_block` 은 `&'static str` 라벨만 받으므로 스크립트별 라벨은 동적 라벨 함수를 더한다(켜졌을 때만 문자열 만듦). 외부 스크립트 라벨은 **쿼리를 뗀** URL(AGENTS.md "URL 로그는 쿼리 제외").
- **코퍼스 분해**: 오프라인 코퍼스 25곳 × 5회, 사이트별로 `load_ms` 를 받기(캐시)·파싱·스타일·레이아웃·그리기·래스터·JS 로 나눈 표. 상위 5 사이트 강조.
- **샘플링**(D5 `samply`): 가장 느린 셋(예: yna·github·enwiki)과 naver 를 `profile_load` 예제로(**오프라인 캐시** — `MB_NET_CACHE_OFFLINE=1`, 기본 URL 쓰지 않음) 차가운·따뜻한 프레임 각각 기록. 빌드는 `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only`(환경 변수 — 매니페스트에 커밋 안 함, 따로 대상 디렉터리). `samply record --save-only` 로 파일만, **웹 UI 에 올리지 않고** 로컬 스크립트(`scripts/profile-top.py` — 프로파일 JSON 에서 함수별 자기 시간 집계)로 상위 20.
- **프레임 시간(사람 창)**: `mb-shell` 은 사람이 조작해야 하므로 **사용자 실행**: `MB_PROFILE=1 cargo run --release --bin mb-shell -- <url>` 로 스크롤·타이핑할 때 `frame::total` 줄을 붙여 주면 분석. 오프라인 캐시로 띄울 수 있게 명령을 준비(`MB_NET_CACHE=… MB_NET_CACHE_OFFLINE=1`).
- **보고**: 핫스팟 표(위치·비중·원인 가설·고칠 크기) → D9 대로.

### 노력
2일(집계 스크립트 포함).

### 결과 (2026-12-06)

**측정 코드** `7eb598f`(동작 0 — 프로파일이 꺼지면 같은 경로): `js::run_scripts`·`js::eval`(스크립트마다, 상세 = 쿼리 뗀 URL — `profile::time_block_detail`·`url_without_query`, 단위 테스트 +1 → 1572)·`js::drain_jobs`·`js::dispatch_event`. `compat_probe` 가 `probe::navigate` 로 로드 끝을 표시. `scripts/profile-corpus.py`(사이트·구간 표, 5회 중앙값/`--min`, `--scripts N`)·`scripts/profile-top.py`(samply 집계 — 자기·포함 시간, `--under`·`--callers`). 검증 `r55-prof`: 테스트 1572(이름은 새 테스트 하나만 늘어남), 코퍼스 `r55-base` 와 같음 — `MB_PROFILE=1` 로 돌린 `r55-prof-try` 도 같음.

**기계**: M4 Pro 12코어. 다른 `cargo`·에이전트·퍼저 없음. 사용자 VM(`Virtualization`)·Android 에뮬레이터가 켜져 있어 부하 평균 4.5–6(`compat-cache/corpus/r55-prof-machine.log`). 5회 중앙값과 최솟값 차이 약 2% — 표는 안정.

#### 코퍼스 분해 — `r55-prof-1…5`(`MB_PROFILE=1`, 오프라인, ms 중앙값, 로드 = `probe::navigate`)

| 사이트 | 로드 | 받기·파싱(`load_remote_document`) | 스크립트(`run_scripts`) | 스타일(`style_tree`) | 레이아웃(`layout_tree`) | 나머지 |
|---|---|---|---|---|---|---|
| yna | 1031 | 48 | 187 | 497 | 194 | 105 |
| hani | 780 | 14 | 364 | 39 | 250 | 113 |
| korea-kr | 729 | 28 | 495 | 22 | 110 | 74 |
| apple | 546 | 21 | 123 | 73 | 144 | 185 |
| github | 537 | 36 | 91 | 206 | 160 | 44 |
| 23곳 합 | 6417 | 261(4%) | 2381(37%) | 1050(16%) | 1712(27%) | 1013(16%) |

- 레이아웃의 87% 가 `taffy::compute_layout`(그 안이 우리 `measure_boundary` → 블록·글 배치). 받기·파싱의 77% 는 이미지(`load_images` — 캐시에서 읽기 + 디코드). 그리기·래스터는 에이전트 로드에 없다(관찰은 상자까지).
- **한 로드에 스타일·레이아웃 전체 패스가 여러 번**: 빈 페이지 한 번(0 ms) 다음에 진짜 패스 1–4번(yna·apple·microsoft 2, hani 4). yna 는 255 + 251 ms — 스크립트·정착 뒤 DOM 이 바뀌어 처음부터 다시 함.
- "나머지" = 스크립트 뒤 정착(가상 시계 타이머·`load` 처리), 관찰 만들기 등 — 구간이 없는 곳.
- 느린 스크립트는 대개 남의 것(광고 `gpt.js`·`pubads_impl.js`, 분석 `gtag`, 결제벽 `tinypass`): 사이트당 상위 하나가 30–220 ms. hani 의 Next.js 페이지 번들 하나가 221 ms, google 검색 번들 하나가 162 ms.

#### 샘플링 — samply(`profile_load`, 오프라인, 4 kHz, `line-tables-only`, 파일은 `compat-cache/prof/`)

yna·hani·korea-kr·github(가장 느린 넷) + naver. 숫자는 프로파일 전체 샘플 대비(`profile_load` 는 받기·스크립트·첫 프레임·둘째 프레임 — 코퍼스 경로와 같은 부품).

| # | 핫스팟 | 위치 | 비중 | 원인 | 고칠 크기 → D9 |
|---|---|---|---|---|---|
| H1 | 선택자 매칭 | `selectors::matching::matches_complex_selector_internal`(`cascade::specified_values` 에서) | 스타일 패스의 53–79%(yna 60%·github 79%·korea-kr 53%) | 조상 결합자마다 조상을 걷는다 — Bloom 없음 | **6차 3b(Bloom) 과녁 확인** |
| H2 | 클래스 비교마다 공백 나누기 | `dom_select::MatchingElement::has_class` → `str::split_whitespace` | 전체의 yna 8.2%·github 12.1%·korea-kr 7.5%·hani 2.6% (자기 시간) | `class` 속성 글을 호출마다 나눔. 대부분은 없는 이름(조상 검사) | **빠른 수정 Q1** |
| H3 | 폰트 파일 다시 열기 | cosmic-text `FontMatchKey::new` 의 가변 굵기 검사 → fontdb `with_face_data` → `open`/`mmap`/`munmap` | 전체의 naver 13.1%·hani 9.7%·github 6.6%·yna 4.0%·korea-kr 2.8%. 레이아웃 패스 안에서는 27–43% | 시스템 폰트가 `Source::File` 이라 굵기가 다른 면을 볼 때마다 파일을 열고 매핑하고 닫음 | **빠른 수정 Q2** |
| H4 | 레이아웃 깊은 복사 | 레이아웃 패스 안 `Clone`(`StyledNode`·`Value`·`String`·`BTreeMap`) | 레이아웃 패스의 yna 41%·github 33%·hani 22% | `box_tree::prepare` 의 `needs_copy` 복사 | **6차 3a 과녁 확인** |
| H5 | `getComputedStyle` 이 전체 스타일을 다시 | `js::computed_style::ComputedStyles::values` → `style_tree_with_state` | korea-kr 57%·hani 17% | 캐시가 문서 `revision` 단위 — 스크립트가 DOM 을 바꾸고 읽기를 번갈아 하면 매번 전체 패스 | 큼(부분 다시 스타일) — **7차 후보** |
| H6 | 폰트 시스템 시작 | `font_system::install_fonts` → fontdb 시스템 폰트 훑기 + SipHash | 33–48 ms(프로세스·폰트 묶음당 한 번) | `FontSystem::new` | 세션당 한 번이라 낮음 — 손대지 않음 |
| H7 | JS 파싱·실행 | QuickJS(`JS_CallInternal`·`js_parse_*`) | hani 52%·korea-kr 68%(H5 포함) | 페이지·광고 스크립트 자체 | 엔진 밖 — 없음 |

**빠른 수정 후보(D9 가 — 사용자가 고른 것만, 동작 0)**:
- **Q1 `has_class` 앞에 부분 문자열 검사**(0.5일): 대소문자 구분일 때 `class` 글에 이름이 부분 문자열로도 없으면 바로 `false`(토큰이면 반드시 부분 문자열 — 답이 같음). 무작위 속성 테스트(앞뒤 같음). 기대: H2 의 대부분(없는 이름) 제거 — github 스타일 패스 약 −30%.
- **Q2 시스템 폰트 면을 공유 매핑으로**(0.5–1일): `FontSystem::new` 뒤 fontdb `make_shared_face_data` 로 파일당 한 번 매핑해 두면 `with_face_data` 가 다시 열지 않음. 시작 비용(H6)이 조금 늘 수 있어 재고, `unsafe`(매핑 중 파일이 바뀌면 안 됨 — 시스템 폰트라 받아들일 만한지) 판단 필요. 기대: H3 대부분 — naver 로드 약 −10%.

#### 프레임 시간 — 사람 창 재생(2026-12-05 "렉"의 답)

사용자가 한 것(naver 에서 검색창에 "안녕하세요", 스크롤)을 창 없이 재생해 쟀다 — `crates/mb-shell/examples/frame_replay.rs`(셸 프레임과 같은 경로: `display_list` → `window::Canvas::paint`, 손상 영역만 래스터, 배율 2, 창 800×600, 벽시계가 캐럿·타이머를 몬다). 입력: 마우스로 필드 클릭(필드 위치는 페이지의 `getBoundingClientRect` + 크롬 높이), 2벌식 IME 순서(자모마다 `Preedit`, 다음 음절에서 `Commit` — 12타, 150 ms 간격, **Enter 없음**), 트랙패드 스크롤(프레임마다 50 px, 90 번 내려가고 45 번 올라옴). `Canvas` 를 `pub` 으로 열었다(재생이 셸과 같은 그리기를 쓰게 — 동작 0).

**naver 는 오프라인으로 재현이 반만 된다**: 캐시의 naver 는 본문 피드(JS 가 네트워크로 받아 그림)가 없어 문서 높이 504 px — 창에 다 들어가 스크롤이 없고, 타이핑 프레임도 8 ms(목록 4.9 + 래스터 3.3)로 예산 안. 그래서 타이핑은 큰 페이지(enwiki 검색창)로, 스크롤은 캐시에 긴 페이지가 있는 넷으로 쟀다. 숫자는 프레임 하나의 ms 중앙값(목록 = `display_list`), 16.7 ms 가 60 fps 예산.

| 동작 | 사이트 | 입력 프레임 | 입력 사이 프레임(입력 없음) | 원인 |
|---|---|---|---|---|
| 타이핑(한 타) | enwiki | **226**(목록 182 + 래스터 45, 손상 100%) | 2 | 값이 바뀌면 문서 `revision` → 스타일·레이아웃 전체. 글자 명령이 바뀌면 손상 = 창 전체(`damage_between` — 글 범위를 셰이핑 전엔 모름) |
| 스크롤(한 번) | enwiki | 48(래스터 45) | **171**(목록 171) | 포인터 아래 요소가 바뀜 → hover 경로가 뷰 캐시 키 → 다음 프레임에 스타일·레이아웃 전체 |
| | yna | 75(목록 40 + 래스터 36) | 40 | 위 + 페이지의 `scroll` 처리기가 DOM 을 바꿈 → 레이아웃 전체(약 30 ms) |
| | github | 21(래스터 20) | 35 | hover |
| | hani | 52(목록 33 + 래스터 18) | 3 | 페이지 `scroll` 처리기 |

- **포인터를 뺀 비교**(`MB_REPLAY_NO_POINTER=1` — 사람의 휠로는 못 하는 가정): 입력 사이 프레임이 enwiki 171 → 0.1, yna 40 → 0.2, github 35 → 0.1 ms. hover 다시 계산이 원인임을 확인.
- 스크롤 입력 프레임의 래스터 18–45 ms 는 창 전체 다시 그리기(배율 2, 1600×1200) — 스크롤은 모든 명령의 위치를 바꿔 손상이 전체.
- 즉 사람이 느낀 렉 = **(1) 타이핑마다 전체 다시 스타일·레이아웃 + 전체 래스터, (2) 스크롤마다 hover 로 전체 다시 스타일·레이아웃, (3) 스크롤마다 전체 래스터, (4) 페이지 스크롤 처리기의 DOM 변경**. 라이브 naver 는 본문이 있어 (1)(2)가 enwiki 쪽에 가까웠을 것(미확인 — 오프라인 캐시에 없음).

**빠른 수정 후보 추가(D9 가)**:
- **Q3 휠 스크롤 중에는 hover 를 갱신하지 않음**(0.5–1일): Chrome 은 스크롤 중 hover 갱신을 미루고 스크롤 뒤 가짜 `mousemove` 로 갱신하는 것으로 알려져 있다(타이밍 세부는 미확인 — 고르면 먼저 확인). 사람의 휠만(에이전트의 `scroll_moves` 는 그대로). 동작이 바뀜(hover 시점 — Chrome 쪽으로) — 판단 필요. 기대: 스크롤 사이 프레임 enwiki 171 → 0 ms 근처, 스크롤 멈춘 뒤 한 번만 다시 계산.
- **Q4 글자 명령의 손상 범위**(1일 안팎, 조사 필요): 바뀐 글자 명령이 클립 안이면(입력 필드는 글을 자른다) 손상 = 클립 상자. 기대: 타이핑 래스터 45 → 수 ms. 동작 0(픽셀 같음 — 기존 `damage` 테스트의 "부분 래스터 = 전체 래스터" 규칙으로 확인).

**큰 것(5.5 밖)**: 값·DOM 변경의 부분 다시 스타일·레이아웃(타이핑 182 ms, 스크롤 처리기 30 ms, H5 와 같은 뿌리) — 7차 후보. 스크롤 블릿(옮긴 픽셀 재사용 + 드러난 띠만 래스터, 고정·sticky 요소 따로) — 7차 후보.

#### 빠른 수정 재검토(2026-12-06 — 고르기 전에 조사)

사용자 요청("Q1~Q4 대로 하는 게 맞을지 조사 먼저"). 코드 읽기 + 오프라인 재현만(실사이트 방문 0). 재생 도구에 넣은 임시 덤프는 되돌렸다(커밋 없음).

**enwiki 타이핑 한 타의 분해**(`MB_PROFILE=1` 재생, 입력 프레임 6개 합 ÷ 6): `frame::build_document_view` 약 165 ms = 레이아웃 약 117(`taffy::compute_layout` 94) + 스타일 약 43, 그리고 래스터 약 42. 아래 네 수정을 다 해도 **레이아웃 117 ms 는 그대로** — 타이핑 렉의 본체는 7차(부분 레이아웃)다.

| | 원래 안 | 조사 결과 | 판정 |
|---|---|---|---|
| Q1 | `has_class` 앞에 부분 문자열 검사 | `has_class` 표본의 **98% 이상이 조상 걷기 안**(호출 경로: `matches_complex_selector_internal` 2단 이상 — 요소 자신은 github 1.2%·yna 1.5%). 조상 Bloom 필터는 이미 걷기에서 채워지지만(`style/mod.rs` 478–510) 요소 캐스케이드는 `None` 을 넘긴다(`style/cascade.rs` 47·106) — 6차 3b 가 고칠 바로 그 자리. 부분 문자열 검사는 3b 뒤엔 거의 할 일이 없다 | **버림**. 3b 는 6차 그대로(뿌리·부분 다시 스타일의 빈 필터 함정과 속성 테스트가 설계에 있고, ⑦ 같은 세션 측정의 기준을 흔들지 않게). 덤: `split_whitespace` 는 유니코드 공백으로 나눈다 — HTML 클래스는 ASCII 공백만(`U+00A0` 이 든 클래스가 둘로 쪼개짐). `has_class`·`element_hashes`·`rule_index` 공통 — 3b 때 같이 고침 |
| Q2 | 시스템 폰트 면 공유 매핑 | 원인 확정: cosmic-text 0.19 `get_font_matches` 는 처음 보는 (글꼴, 굵기, 기울임, 너비)마다 **DB 의 모든 면(916)** 에 `FontMatchKey::new` — 굵기가 다르면 `with_face_data` 로 파일을 열고 매핑하고 닫는다. 결과는 `FontSystem` 안에 캐시(256개)되지만 `install_fonts` 가 폰트 묶음이 바뀔 때마다 새 `FontSystem` 을 만든다. 실측(scratch 프로그램, 3회): 조합 60개 처음 계산 **464–547 ms → 5.8–6.1 ms**, 916면(429파일) 미리 매핑 8.8–10.1 ms. 916면 중 913면이 `/System/` 아래(봉인된 읽기 전용 볼륨) | **맞음 — 범위만 좁힘**: `/System/` 아래 파일만 `make_shared_face_data`(그 밖 3면은 지금처럼 — 사용자가 폰트를 지우거나 덮어써 매핑이 깨질 일이 없음, `unsafe` 근거가 이것). 효과는 **로드 때**(새 조합을 처음 볼 때) — 키 입력마다는 이미 캐시됨. 0.5일 |
| Q3 | 휠 스크롤 중 hover 갱신 안 함 | **Chrome(소스 확인)**: 스크롤 단계마다 다시 계산하지 않는다. 스크롤이 *끝날 때*(`ScrollableArea::OnScrollFinished` — 휠·트랙패드는 제스처 래치가 풀릴 때, 단계 정보 없는 휠은 마지막 틱 500 ms 뒤 `kDefaultMouseWheelLatchingTransaction`)와 레이아웃 뒤에 `MouseEventManager::MarkHoverStateDirty` → 다음 `BeginMainFrame` 에서 마지막 포인터 위치로 가짜 mousemove 한 번(`RecomputeMouseHoverStateIfNeeded`). 그 가짜 이동은 over/out/enter/leave 경계 이벤트는 보내고 `mousemove`·`pointermove` 는 DOM 에 안 보낸다. (옛 M80 은 100 ms 디바운스 타이머 `kFakeMouseMoveIntervalDuringScroll`.) **Firefox**: 스크롤 위치가 바뀔 때마다 100 ms 타이머를 다시 걸고, 끝나면 다음 새로고침 틱에 합성 mousemove. **명세**(Pointer Events "Boundary events caused by layout changes"): 정지 포인터의 경계 이벤트는 내야 하지만 "성능 때문에 늦춰도 된다(MAY)", 정지 포인터는 `pointermove` 를 내지 않는다 | **맞음 — 방식은 Firefox 식 100 ms 디바운스**(셸이 휠·트랙패드 단계 정보를 다 주지 않으니 시간으로): 사람의 휠 뒤 100 ms 동안 hover 경로를 고정, 그 뒤 한 프레임에서 다시 계산(그 시각에 깨어나도록 `next_frame_delay`). 경계 이벤트는 그 프레임에서 — 우리 엔진이 hover 변화에 mouseover/out 을 보내는지는 구현 때 확인. 에이전트 `scroll_moves` 는 그대로. 동작 변화(hover 시점)는 두 엔진·명세와 같은 쪽. 0.5–1일 |
| Q4 | 바뀐 글자가 클립 안이면 손상 = 클립 상자 | **과녁이 틀렸다**: 재생 덤프(enwiki·naver)에서 입력 필드 글은 `ClipGroup` 밖 맨 위 단계 명령이다. 진짜 원인 둘: (가) **위치 앞뒤 비교** — 음절이 확정되는 타에서는 글(목록 앞쪽, 53번째)과 캐럿·밑줄(목록 끝 근처, 5205번째)이 같이 바뀌어 그 사이 **5153개 전부**가 "바뀜"으로 묶인다(같은 자리끼리 비교하면 실제로 다른 건 3개). 첫 글자처럼 명령이 하나 끼어들 때도 같다. (나) 한 줄 글(`wrap_width` 없음)은 높이가 정해져 있는데(4 × 글자 크기) 너비가 무한이라 바로 `Full` | **바꿈 — Q4′**: ① 길이가 같으면 같은 자리끼리 비교해 다른 쌍만 합침, 길이가 조금 다르면(끼움·뺌 몇 개) 짧은 정렬로 같은 것 건너뛰기, ② 너비 모르는 한 줄 글 = 창 오른쪽 끝까지의 띠(왼쪽·위·높이는 지금 그대로). 동작 0 — 기존 "부분 래스터 = 전체 래스터" 규칙 + 무작위 목록 속성 테스트. 기대: 타이핑 래스터 약 42 ms → 띠(창의 약 11%)만 — 수 ms. 1일 |

**정리**: Q2·Q3·Q4′ 가 맞는 방향(Q1 은 6차 3b 가 대신). 체감 기대 — 스크롤 사이 hover 렉(enwiki 171 ms)은 사라지고, 타이핑은 한 타 약 224 → 약 185 ms(래스터만 줄어듦, 레이아웃·스타일은 그대로), 로드는 폰트 조합 첫 계산만큼(naver 약 −10%) 줄어든다. 사용자 선택: **Q2·Q3·Q4′ 진행**(2026-12-06).

#### 빠른 수정 결과(2026-12-06)

| | 커밋 | 바뀐 것 | 측정 | 검증 |
|---|---|---|---|---|
| Q2 | `a3d881f` | `font_system::share_system_font_files` — `FontSystem::new` 직후 `/System/` 아래 면(913/916)을 `make_shared_face_data` 로 한 번 매핑. 그 밖(사용자가 깐 폰트)은 지금처럼 | `profile_load` 차가운 레이아웃 5회 중앙값: naver 17.3 → 2.7 · hani 134 → 75 · yna 128 → 91 · github 159 → 127 ms. 벽시계 233→229 · 791→753 · 1270→1265 · 678→666 ms(나머지는 JS·스타일) | `r55-q2` == `r55-base` · 1573(+1) |
| Q4′ | `0130b2a` | `damage_between`: 접두·접미 뒤 가운데를 **순서 보존 짝짓기**(같은 자리, 또는 8칸 안의 끼움·뺌) — 짝 없는 명령만 손상. 글 = 오른쪽 끝(줄바꿈이면 아래 끝)까지의 띠, `PixelRegion::covering` 이 무한 너비·높이를 버퍼 끝으로 자름. **부분 래스터를 제자리 그리기로**: `rasterize_region_into` 가 영역에 닿는 명령만 골라 전체 래스터와 같은 크기·좌표·시저로 그린 뒤 영역만 복사(`raster::rasterize_region_of_into`). 걸러내기(`cull`)는 1 px 여유 | enwiki 타이핑 입력 프레임 래스터 중앙값 41.7 → **1.0 ms**. 스크롤 입력 프레임 래스터 45 그대로(모든 명령이 움직임 → 전체 — 블릿은 7차). 캐럿 깜빡임 0.5 → 0.8 ms(전체 크기 pixmap 할당) | `r55-q4` == `r55-base` · 1576(+4 −1 이름 바꿈) · 무작위 속성 테스트 1000건(개발 중 시드 5개 × 3000건, 사각형·글·둥근 사각형·테두리·그림자·변환·클립 그룹) |
| Q3 | `2f87f46` | `pointer.rs` `hover_held_by_wheel`: 사람의 휠 뒤 100 ms(창 시계) 동안 hover·히트 테스트·포인터 이벤트를 지난 프레임 그대로. 포인터가 움직이거나 버튼이 눌렸거나(대기 중인 누름 포함) 에이전트 프레임이거나 시계가 없으면(테스트·MCP) 지금처럼. 끝난 뒤 첫 프레임이 지금 위치를 히트 테스트(경계 이벤트만, move 없음). `next_frame_delay` 가 끝나는 시각에 깨우고, hover 가 바뀌었으면 바로 한 프레임 더(그 스타일) | 휠 사이 프레임 중앙값: enwiki 171 → **0.1** · github 35 → 0.1 · yna 40 → 0.5 ms(yna p95 41 — 페이지 `scroll` 처리기의 DOM 변경, hover 아님). 멈춘 뒤 한 번 다시 계산(enwiki 188 ms 한 프레임) | `r55-q3` == `r55-base` · 1579(+3) |

**마지막 재생**(enwiki 검색창 "안녕하세요" + 스크롤, 2026-12-06, 프레임 중앙값 ms): 타이핑 입력 226 → **186**(목록 185 + 래스터 1), 스크롤 입력 48 → 47.5(래스터 45.6), 스크롤 사이 171 → **0.1**. 퍼저 3만(`MB_FUZZ_CASES=30000`, 121.5 s) 실패 0.

**남은 렉(7차 후보 — 그대로)**: 타이핑 한 타 185 ms 는 값이 바뀌면 문서 `revision` → 스타일(약 43)·레이아웃(약 117, `taffy::compute_layout` 94) 전체 — 부분 다시 스타일·레이아웃. 스크롤 한 번의 전체 래스터 45 ms — 스크롤 블릿. yna·hani 의 `scroll` 처리기 DOM 변경 → 레이아웃 전체.

**Q4′ 중 발견한 기존 버그(부분 래스터 ≠ 전체 래스터)** — 캐럿 깜빡임 영역에서도 날 수 있던 것: 옛 `rasterize_region_into` 는 영역 모서리로 **옮긴** 작은 pixmap 에 그렸는데, 래스터의 픽셀 맞춤이 위치마다 같지 않았다 — (1) cosmic-text 가 글리프 y 를 0 쪽으로 자르고(`truncf`) 테스트 비트맵 글꼴은 `.round()`(0 에서 먼 쪽) → 기준선이 영역 위로 나간 글의 아래 획이 한 줄 어긋남, (2) 반 픽셀 가장자리의 비-안티에일리어스 사각형과 `crop` 임시 pixmap 의 원점이 시저·위치에 따라 달라 한 열 어긋남(영역 시저만 씌워 제자리에 그려 봐도 `crop` 경로로 바뀌어 어긋났다), (3) 폭 0.5 px 사각형이 경계 밖(x −1~−0.5)인데 0열을 칠함 → 걸러내기가 빼먹음. 제자리·전체 시저 그리기로 (1)(2)를 구조적으로 없앴고(차이는 "어떤 명령을 그리나"뿐 — 걸러내기만 보수적이면 같다) (3)은 1 px 여유. 글자 반올림 자체는 고치지 않았다(전체 래스터 출력 불변 — 한 번 고쳤다가 제자리 그리기로 필요 없어져 되돌림).

---

## 5.5차 전체 노력·위험 요약

- 합계 **약 11.5일 상당**: 0(1) + 1(1) + 2(1) + 3(1.5) + 4(3) + 5(2) + 6(2).
- 가장 큰 위험: **테스트가 조용히 사라지는 것**(나누기에서 `mod` 줄 빠뜨림) — 테스트 이름 다중집합 비교로 막음. 그리고 **`resvg` 메이저**(코드 변경 + 픽셀) — 마지막 단독 커밋·그림 판정. 코퍼스는 픽셀을 못 본다.
- 동작이 바뀔 수 있는 곳은 5단계(툴체인·잠금 파일·메이저)와 D9 의 수정뿐. 1–4단계는 검증 4 의 차이가 0 이어야 한다.
- 6차 문서의 코드 위치는 5.5차 뒤 낡는다 — D10 대로 5.5차 끝에 고친다. → ✅ `af8abde`(2026-12-06): 경로·줄을 분리 뒤 구조로(`js/boot/*.js`·`js/exec.rs`·`state/editing.rs`·`view/mod.rs`·`css/properties.rs`), 출발점 `2f87f46`, ⑦ 기준은 6차 0단계에서 다시 잼(Q2 가 차가운 레이아웃을 줄임), 3b 에 Q1 조사·`split_whitespace` 메모.

---

## 진행 표

| 단계 | 상태 | 커밋 | 테스트 수 | 코퍼스 diff(시간 제외) | 메모 |
|---|---|---|---|---|---|
| 출발점 | ✅ | `19798dc` | 1570 | — | 5차 완료 |
| 0 기준선 | ✅ | `bfdebc5`(문서)·`41952be` | 1570 (이름 1573·`c0245e7e2c09`) | `r5-final` 대비 0(필터 뒤 — hani 날짜) | `verify.sh`·`compat-compare.py`, 날짜 필터 |
| 1 크레이트 이름·경계 | ✅ | `b53fe40` | 1570 (이름 같음) | 0 | `mb-style` 분리·`mb-render`·`mb-page`, 퍼저 3만 0 |
| 2 AGENTS.md | ✅ | `7e2bf97` | 1570 (이름 같음) | — (문서만) | 137.8 → 42.1KB, `docs/gotchas/` 9·`docs/history.md` |
| 3 건강 점검 | ✅ | `1032dc1` | 1570 (이름 같음) | 0 | release `strip` 고침(`build-override`), 죽은 코드 4 지움, `url` 취약점 닿음 — 결정 대기 |
| 3′ `url` 2.5.9 | ✅ | `d28a441` | 1571 (+1 `nested_blob_url_origin_is_opaque_and_does_not_recurse`) | | RUSTSEC-2026-0592 — 사용자 "지금 올려" |
| 4 큰 파일 | ✅ | `d2dd69b`·`e886b8e`·`6fdbce2`·`3c8c0d4`·`6ba9a78`·`dc74acb`·`6c1a770`·`87bf4c2`·`4195bfa` | 1571 (이름 같음) | 0 | 옮김만, `src` 1,500 줄 넘는 것 2(이유 — [결과](#결과-2026-12-06-2)), 퍼저 3만 0 |
| 5 툴체인·의존성 | ✅ | `5536b33`·`be7786a`·`23c1cda`·`410ae88`·`b7875c6`·`bb2f2d4`·`cc3b4cb` | 1571 (이름 같음) | 0(5a 광고 표본 잡음 — 재실행 같음) | 1.100.1, `cargo update` 52, 메이저 넷, `resvg` 합성 SVG 픽셀만 바뀜(사용자 받아들임), 퍼저 3만 0 — [결과](#결과-2026-12-06-3) |
| 6 성능 프로파일 | 완료 — 측정·보고·프레임 재생·빠른 수정 Q2·Q3·Q4′ | `7eb598f`(측정 코드)·`e1da4dc`(보고)·`1aa4331`(재생)·`c9c86d3`(재검토)·`a3d881f`(Q2)·`0130b2a`(Q4′)·`2f87f46`(Q3) | 1579 (+1 `url_without_query`, +1 Q2, +4 −1 Q4′, +3 Q3) | 0 | 핫스팟 H1–H7, 프레임 재생, Q1 버림(6차 3b), 타이핑 226 → 186 ms·스크롤 사이 171 → 0.1 ms·차가운 레이아웃 −20~−84% — [결과](#결과-2026-12-06-4) |
| D10 6차 문서 | ✅ | `af8abde` | 1579 | — (문서만) | 6차 코드 위치·출발점 `2f87f46` — 5.5차 완료 |

## 부록 — 라벨

- `r55-base` — 0단계, HEAD 오프라인(= `r5-final` 과 시간 말고 같아야 함).
- `r55-crate` · `r55-agents` · `r55-health` · `r55-split-*` · `r55-tc`(툴체인) · `r55-dep-*` — 단계별.
- `r55-prof-*` — 6단계 시간 측정(조용한 기계).

명령은 5차와 같다(`MB_NET_CACHE=$PWD/compat-cache/net MB_NET_CACHE_OFFLINE=1 scripts/compat-corpus.sh run <라벨>` — 변수는 이 둘뿐(0단계에 코드에서 확인), release. 보통은 `scripts/verify.sh <라벨> --corpus` 로).
