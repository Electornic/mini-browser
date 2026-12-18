# 안드로이드 앱 — Rust 엔진 라이브러리 + Kotlin 셸 (설계)

> 상태: **설계 v1 (2026-12-19, 열린 결정 확정)** · 구현 전 · 사용자 결정: "3으로 잡고 설계문서 작성" (엔진을 `.so` 라이브러리로, 앱 껍데기는 Kotlin) · 목적: **사용자가 자기 안드로이드 폰에서 직접 써 보고 피드백을 남기는 테스트 앱** · 이 문서는 코드를 바꾸지 않는다.

## 한 줄

**엔진(mb-page·mb-render)은 그대로 `libmb_android.so` 로 묶고, 창·터치·키보드·한글 입력·피드백 버튼은 안드로이드 기본 부품이 맡는다. 둘 사이는 좁은 JNI 함수 열댓 개와 SurfaceView 하나.**

## 목차

1. [목표와 범위](#1-목표와-범위)
2. [결정 요약](#2-결정-요약)
3. [구조](#3-구조)
4. [엔진 쪽 변경](#4-엔진-쪽-변경)
5. [경계 API (JNI)](#5-경계-api-jni)
6. [그리기 경로](#6-그리기-경로)
7. [입력 — 터치·스크롤·키·한글](#7-입력--터치스크롤키한글)
8. [스레드와 생명주기](#8-스레드와-생명주기)
9. [빌드와 설치](#9-빌드와-설치)
10. [피드백 흐름](#10-피드백-흐름)
11. [저장소 규칙과의 관계](#11-저장소-규칙과의-관계)
12. [검토한 대안](#12-검토한-대안)
13. [위험과 아직 확인 못 한 것](#13-위험과-아직-확인-못-한-것)
14. [단계와 작업량](#14-단계와-작업량)
15. [정한 것](#15-정한-것-2026-12-19-사용자-확정)
16. [출처](#16-출처)

## 1. 목표와 범위

**목표**
- 사용자 폰(arm64 안드로이드)에서 미니-브라우저를 띄워 실사이트를 열고, 터치로 누르고 스크롤하고, 한글을 입력할 수 있다.
- 보다가 이상한 화면을 만나면 **버튼 하나로** 그 프레임의 스크린샷·URL·엔진 로그 끝·메모를 남기고, 맥북의 작업 세션이 그걸 읽어 차수 작업에 쓴다.
- 데스크톱 셸(`mb-shell`)과 같은 엔진 코드를 쓴다. 안드로이드 전용 분기는 셸 경계(`mb-android`)와 플랫폼 글꼴에만 둔다.

**비목표 (v1)**
- Play 스토어 배포, 다른 사람 기기, x86·armv7 ABI.
- 핀치 확대, 여러 탭, 다운로드, 파일 선택, 알림, 위치 같은 웹 권한.
- 폰에서 MCP(`mb-mcp`)를 여는 것. 에이전트 경로는 데스크톱 그대로 둔다 ([11절](#11-저장소-규칙과의-관계)).
- 모바일 렌더링 품질 자체를 맞추는 것 — 그건 피드백을 받아 차수 작업으로 한다.

## 2. 결정 요약

| # | 결정 | 고른 것 | 이유 한 줄 | 버린 것 |
|---|---|---|---|---|
| A1 | Rust ↔ Kotlin 바인딩 | `jni` 0.22 손으로 쓴 좁은 표면 | 함수 열댓 개, 픽셀은 JNI 를 안 건넘. 0.22 는 패닉→Java 예외가 기본, 시그니처 타입 검사 | UniFFI(JNA 의존·호출 비용, 지금 표면엔 과함), BoltFFI(젊음) |
| A2 | 그리기 | `SurfaceView` + `ANativeWindow_lock`/`unlockAndPost`, RGBA_8888 | 화면 합성 한 번, 엔진 스레드에서 바로 씀, 더티 사각형 지원 | `Bitmap`+`onDraw`(복사·업로드 한 번 더), `TextureView`(픽셀 두 번 합성), `AHardwareBuffer`(과함) |
| A3 | 엔진 스레드 | 전용 스레드 하나가 `BrowserState` 를 만들고 쥔다. Kotlin 은 명령만 넣는다 | `BrowserState` 는 `Rc<RefCell<…>>` 투성이라 `!Send` — 만든 스레드에서만 산다 | UI 스레드에서 엔진 돌리기(ANR), tokio 추가(엔진이 이미 블로킹 ureq) |
| A4 | 한글 입력 | **숨은 `EditText` 미러** → 엔진의 기존 `ImeEvent::{Preedit, Commit}` | 플랫폼 `Editable` 이 Gboard·삼성 키보드 버릇을 다 받아 줌. 엔진 IME 모델이 이미 "조합 = 값 끝" | 커스텀 View 의 `onCreateInputConnection` 직접 구현(나중에 갈아탈 수 있게 엔진 쪽 API 는 같게) |
| A5 | 크롬(주소창·뒤로앞) | **1단계는 엔진 크롬 그대로** | `CHROME_HEIGHT` 가 142곳, 에이전트 좌표·스크린샷과 묶임(`docs/gotchas/shell.md`). 테스트 앱이 데스크톱과 같은 화면을 보여야 피드백이 그대로 쓰임 | 처음부터 Kotlin 주소창(엔진에 "크롬 없는 모드"가 필요 — [15절 Q1](#15-정한-것-2026-12-19-사용자-확정)) |
| A6 | 캔버스 위치 | `mb_shell::window::Canvas`(부분 다시 그리기·스크롤 블릿)를 **winit 없는 `mb-render::canvas` 로 옮김** | mb-android 가 winit·softbuffer 를 끌고 오지 않게. 캔버스는 mb-render 타입만 씀 | mb-shell 에 `window` 기능 플래그(크레이트 경계가 흐려짐) |
| A7 | 글꼴 | NDK `ASystemFontIterator`(API 29+)로 시스템 글꼴 경로를 받아 fontdb 에 넣음, 한국어 대체는 `AFontMatcher` + `ko` | `fontdb::load_system_fonts` 는 안드로이드에서 **아무것도 안 읽는다**(확인함) | `/system/fonts` 경로·`fonts.xml` 하드코딩(OEM·버전마다 다름) |
| A8 | 최소 사양 | `minSdk 29`, `arm64-v8a` 만, NDK r28 이상, `cargo-ndk` 4 | A7 의 글꼴 API 가 29. NDK r28 부터 16KB 페이지 정렬이 기본 | 더 낮은 API(글꼴을 경로로 찾아야 함) |
| A9 | 설치 | `./gradlew installDebug` 또는 무선 디버깅 `adb` | 디버그 키·adb 설치는 2026 개발자 인증 대상에서 빠짐 | Firebase App Distribution(구글 의존), GitHub Releases APK |
| A10 | UA | **v1 은 지금 데스크톱 UA 그대로** | 코퍼스·차수 판정과 같은 HTML 을 받아야 피드백을 비교할 수 있음 | 모바일 UA([15절 Q3](#15-정한-것-2026-12-19-사용자-확정)) |

## 3. 구조

```
┌──────────────────────── Android 앱 (Kotlin, android/) ─────────────────────────┐
│ MainActivity                                                                   │
│  ├─ EngineSurfaceView (SurfaceView)   터치 → GestureDetector → 명령            │
│  ├─ ImeMirror (EditText, 0x0 투명)     setComposingText/commitText → 명령       │
│  ├─ 아래 띠: [피드백] [로그]            피드백 → 스냅샷 요청                      │
│  └─ MbEngine (object, external fun …)  ──────── JNI ────────┐                  │
└─────────────────────────────────────────────────────────────┼──────────────────┘
                                                              │ 명령 (채널에 넣기만)
┌──────────────────────── libmb_android.so (Rust, crates/mb-android) ─────────────┐
│ jni 진입점 (Java_…)   →  mpsc::Sender<Command>  →  엔진 스레드                   │
│                                                    ├─ BrowserState (mb-page)   │
│ 엔진 스레드 루프:                                   ├─ Canvas (mb-render::canvas)│
│   recv_timeout(next_frame_delay)                   ├─ ANativeWindow (ndk)      │
│   → WindowInput 한 장 → display_scene → Canvas      └─ android_logger           │
│   → 더티 줄만 ANativeWindow 로 복사(색 순서 바꿈) → unlockAndPost                 │
│   → ime_request 가 바뀌면 UI 스레드로 콜백 (키보드 열기/닫기, 칸 위치)            │
└────────────────────────────────────────────────────────────────────────────────┘
```

크레이트 그래프 (새 화살표만 굵게):

```
mb-dom ← mb-style ← mb-render ← mb-page ← mb-agent ← mb-mcp
                        ↑   ↑        ↑                  ↑
                        │   └── mb-shell ───────────────┘
                        └────── **mb-android** (cdylib; mb-page + mb-render 만, mb-shell·mb-mcp 안 씀)
```

## 4. 엔진 쪽 변경

모두 작은 단위다. 데스크톱 동작은 바뀌지 않아야 하고, 각 단계 끝에 `cargo test --workspace` 기준선이 유지돼야 한다(새 단위 테스트만 더해짐).

### 4.1 `Canvas` 를 `mb-render::canvas` 로 (A6)
- 옮길 것: `Canvas`, `PaintReport`, `Repaint`, `plan_repaint`, `paint_region`, `shift_rows`, `DAMAGE_PAD` (지금 `crates/mb-shell/src/window.rs` 앞부분). mb-render 의 `render::{damage_between, rasterize_into, rasterize_region_into, scale_display_list, cull_to, translate}` 만 쓴다 — winit 의존 없음.
- `mb-shell` 은 `mb_render::canvas::Canvas` 를 다시 내보내 기존 경로(`examples/frame_replay.rs`)를 안 깬다.
- 추가: 캔버스가 **마지막 페인트에서 바뀐 사각형 목록**을 돌려주게 한다(`PaintReport` 에 `regions` 또는 합친 `bounds`). 안드로이드 복사가 더티 줄만 옮기는 데 쓴다. 데스크톱은 안 써도 된다.

### 4.2 새 크레이트 `crates/mb-android`
- `crate-type = ["cdylib", "rlib"]` — `rlib` 은 호스트 단위 테스트용.
- 안드로이드 전용 의존은 전부 `[target.'cfg(target_os = "android")'.dependencies]` 아래: `jni = "0.22"`, `ndk = "0.9"`(`ANativeWindow`·`ALooper`·글꼴), `android_logger`. JNI 진입점 모듈도 `#[cfg(target_os = "android")]`.
- 호스트에서도 컴파일·테스트되는 순수 모듈:
  - `gesture.rs` — 터치 이벤트 열 → `WindowInput` 열 ([7.1](#71-터치--마우스-흉내)).
  - `pixels.rs` — `0x00RRGGBB` → RGBA_8888 바이트 복사(더티 사각형·stride).
  - `ime.rs` — 미러 상태(텍스트·조합 범위) 차이 → `ImeEvent` 열.
  - `engine.rs` — 명령 → 프레임 루프(플랫폼 표면은 트레이트 뒤).
  → `cargo test --workspace` 가 맥에서도 이 크레이트를 돈다. 안드로이드 전용 코드는 `cargo ndk … check` 로 따로 확인.
- `Cargo.toml` 워크스페이스 `members` 에 추가.

### 4.3 글꼴 (A7)
- `font_system::install_fonts` 의 macOS 고정 대체(`AppleSDGothicNeo.ttc`·`Menlo.ttc`)는 `cfg(target_os = "macos")` 로. 안드로이드는 `mb-android` 가 시작 때 `ASystemFontIterator` 로 받은 `(경로, 컬렉션 인덱스)` 목록을 넘기는 `install_fonts_with_system(paths)` 를 부른다.
- 한국어 대체: `AFontMatcher_setLocales("ko-KR")` + `AFontMatcher_match("가")` 로 고른 글꼴(보통 `NotoSansCJK-Regular.ttc` 의 한 인덱스)을 sans-serif 사슬 맨 앞에. monospace 는 `"0"` 을 `monospace` 로 매칭.
- `share_system_font_files` 의 "읽기 전용 볼륨" 조건이 `"/System/"`(macOS) 하드코딩이다. 안드로이드 `/system`·`/product` 도 읽기 전용 파티션이라 같은 매핑 공유가 안전하다 — 조건을 플랫폼별 접두어 목록으로. `/data/fonts`(업데이트된 글꼴)는 공유하지 않는다.
- 근거: `fontdb 0.23` `load_system_fonts` 의 리눅스 분기가 `not(target_os = "android")` 이고 안드로이드 분기는 없다 — 2026-12-19 소스로 확인.

### 4.4 저장 경로
- `recent.rs` 의 최근 방문 기록은 `HOME`/`XDG_DATA_HOME` 기준이다. 안드로이드 앱 프로세스엔 `HOME` 이 없다. `RecentStore` 를 경로를 받아 열 수 있게 하고(이미 `set_recent_store` 가 있다), `mb-android` 가 `Context.filesDir` 를 넘긴다.
- 네트워크 캐시·쿠키가 파일을 쓰는 자리가 있으면 같은 방식으로 경로를 주입한다(구현 때 `grep -rn "var(\"HOME\")"` 로 다시 확인).

### 4.5 QuickJS 바인딩
- `rquickjs-sys 0.14` 는 미리 만든 바인딩 20개 타깃을 싣지만 **안드로이드는 없다**. 없으면 경고만 내고 `include!` 에서 빌드가 깨진다(클라우드에서 재현).
- 안드로이드 타깃에서만 `rquickjs` 의 `bindgen` 기능을 켠다: 워크스페이스 `mb-page` 에 `[target.'cfg(target_os = "android")'.dependencies] rquickjs = { …, features = ["bindgen"] }`. 호스트 빌드는 지금처럼 번들 바인딩. 빌드 기계에 libclang 이 필요하다(맥은 Xcode 의 것 또는 NDK 의 `LIBCLANG_PATH`).
- 다른 C 의존(ring)은 `cargo-ndk` 가 넘기는 NDK clang 으로 그냥 빌드된다.

### 4.6 엔진 루프 (winit 없이)
`mb_shell::window::run_with` 가 하는 일을 mb-android 의 엔진 스레드가 직접 한다. 순서는 데스크톱 `main.rs` 와 같게:

```
loop {
    let delay = min(browser.next_frame_delay(clock_ms()),  // None = 입력까지 대기
                    bridge.next_delay())                    // 브리지에 남은 합성 입력이 있으면 Some(0)
    let floor = if 표면 있음 { MIN_FRAME_INTERVAL } else { BACKGROUND_INTERVAL }  // 16ms / 1s
    let due = delay.map(|d| last_frame + d.max(floor))
    match rx.recv_deadline(due) { 명령 → pending 에 쌓기, 시간 초과 → 그냥 프레임 }
    if 입력 명령만 왔고 now < last_frame + floor { 남은 시간만큼 더 모은 뒤 진행 }
    while let Ok(cmd) = rx.try_recv() { pending 에 쌓기 }  // 한 프레임에 몰아서
    browser.set_caret_clock(clock_ms())
    if 글꼴 수 바뀜 { install_fonts… }
    let input = pending.drain_into_window_input()          // 7절
    let scene = browser.display_scene(w_css, h_css, &input)  // 표면이 없어도 부름: rAF·타이머·마이크로태스크가 여기서 돈다
    last_frame = now
    if 표면 없음 { continue }                              // 백그라운드: 래스터·복사만 건너뜀
    canvas.paint_scene(&scene, w_px, h_px, density)
    surface.copy_dirty(&canvas)                            // 6절
    ime 요청이 바뀌었으면 UI 로 알림
}
```

**프레임 간격**: `next_frame_delay` 는 rAF 를 계속 거는 페이지에서 `Duration::ZERO` 를 돌려주고 속도 조절은 창 쪽에 맡긴다(`crates/mb-page/src/state/frame.rs`). 데스크톱은 `MIN_FRAME_INTERVAL`(16ms, `crates/mb-shell/src/window.rs`)로 막는다. 안드로이드 루프도 같은 하한을 두어, 마지막 프레임 시작에서 16ms 전에는 다시 그리지 않는다(입력은 그동안 모아 다음 프레임에 한 번에). **브리지에 남은 일도 마감에 넣는다**: `next_frame_delay` 는 엔진 일(캐럿, JS 타이머, rAF)만 안다. 브리지가 여러 프레임에 나눠 넣는 합성 입력 — 탭의 둘째(release) 프레임, IME 차이의 남은 백스페이스·`Commit`·`Preedit`, 진행 중인 플링 — 이 남아 있으면 `bridge.next_delay()` 가 `Some(0)` 을 돌려 다음 프레임이 하한(16ms) 뒤에 바로 돈다. 그렇지 않으면 정적인 링크를 탭했을 때 press 프레임 뒤 엔진이 `None` 을 돌려 release·click 이 다음 바깥 명령까지 멈춘다. 단위 테스트: 정적 페이지에서 탭 한 번이 명령 하나로 press·release 두 프레임을 모두 낸다.

**표면이 없을 때**(백그라운드): `display_scene` 은 계속 불러 JS 가 진행하게 하고(8절, Q6), 래스터·복사만 건너뛴다. 하한은 `BACKGROUND_INTERVAL`(1초)로 올린다 — rAF 를 거는 페이지가 `next_frame_delay` 를 0 으로 돌려줘도 초당 한 번만 돌아 바쁜 루프가 되지 않는다. 브라우저의 숨은 탭이 타이머를 1초로 묶는 것과 비슷한 수준이다. 레이아웃 크기는 마지막 표면 크기를 쓴다. rAF 를 숨은 탭처럼 아예 멈추려면 엔진이 rAF 와 타이머를 나눠 알려 줘야 해서(지금 `next_frame_delay` 는 하나로 합침) 나중 일로 둔다. 나중에 `AChoreographer_postFrameCallback64` 로 화면 vsync 에 맞추는 건 성능을 본 뒤의 개선으로 둔다(120Hz 폰에서 rAF 를 60 으로 묶는 정도는 테스트 앱에서 문제 아님).

`set_navigation_wake` 의 훅은 같은 채널에 `Command::Wake` 를 넣는다(백그라운드 로더가 문서를 다 받으면 프레임이 돈다).

### 4.7 `ImeRequest` 에 값·종류 더하기
지금 `ImeRequest` 는 `allowed` 와 `cursor` 만 있다(`crates/mb-page/src/state/ime.rs`). 미러를 맞추려면 `value: String`(포커스된 칸·주소창의 지금 값)과 `password: bool` 을 더한다. 데스크톱 셸은 안 써도 되고, 엔진이 값을 이미 들고 있어 계산은 작다. 비밀번호 값은 안드로이드 쪽에서도 로그에 남기지 않는다. **미러 재설정은 바깥 변경에만**: 조합 중에는 `Preedit` 하나하나가 칸 값을 바꾸므로(`state/ime.rs::replace_composition`), 값이 바뀔 때마다 미러를 다시 맞추면 엔진이 우리 입력을 되돌려 보낸 것까지 조합을 끊는다. 그래서 `onIme` 는 **포커스가 바뀌거나**(다른 칸·주소창으로, IME 켜짐/꺼짐, 비밀번호 여부) **바깥에서 값이 바뀐 때만** 보낸다. 판정은 엔진 스레드의 `ime.rs` 브리지가 한다: 입력 세션을 열 때의 칸 값(`base`)과 지금까지 적용한 미러 상태로 "기대 값"을 계산해 두고, 프레임 뒤 실제 칸 값이 기대 값과 다를 때만(스크립트가 값을 바꿈, 자동 완성 등) 재설정 콜백을 보낸다. 우리 입력의 메아리는 기대 값과 같으므로 콜백이 없다.
**순서 번호**: `imeState` 는 미러가 매기는 증가 번호 `rev` 를 함께 보내고, 재설정 콜백은 브리지가 마지막으로 적용한 `rev` 를 싣는다. Kotlin 은 콜백의 `rev` 가 지금 미러 번호보다 작으면(그 사이 사용자가 더 쳤음) 무시한다 — 바깥 변경이 아직 남아 있으면 다음 프레임에 브리지가 다시 알린다. 재설정할 때 조합 중이면 `finishComposingText` 로 끝낸 뒤 값을 바꾼다.

## 5. 경계 API (JNI)

Kotlin → Rust (모두 **채널에 넣고 바로 돌아온다**, 엔진을 기다리지 않음 — 예외는 `surfaceDestroyed` 하나):

| Kotlin (`object MbEngine`) | 의미 |
|---|---|
| `start(filesDir: String, density: Float, darkMode: Boolean, startUrl: String?)` | 엔진 스레드 시작(한 번). 글꼴 목록 준비 |
| `surfaceCreated(surface: Surface)` / `surfaceChanged(w, h)` | `ANativeWindow_fromSurface`, `setBuffersGeometry(w, h, RGBA_8888)`, 다음 프레임 전체 다시 그림 |
| `surfaceDestroyed()` | 공유 슬롯에서 `ANativeWindow` 를 빼서 놓는다. 엔진이 복사 중이면 그 복사(수 ms)가 끝날 때까지만 막힌다 — 8절 |
| `touch(action, x, y, timeMs)` | 손가락 하나의 down/move/up/cancel (물리 px). 제스처 판정은 Rust `gesture.rs` |
| `fling(vy)` | Kotlin `OverScroller` 대신 Rust 가 감속 스크롤을 프레임마다 나눠 넣음(초당 px) |
| `key(code, down)` | 하드웨어 키·키보드의 Enter/Backspace/Tab/Escape/화살표 |
| `imeState(rev, text, compStart, compEnd)` | 숨은 `EditText` 의 값과 조합 범위가 바뀔 때마다 통째로, 증가 번호 `rev` 와 함께(4.7) |
| `back()` | 시스템 뒤로 → `back_pressed` (엔진 기록이 없으면 false 를 돌려줘 앱 종료) |
| `feedback(note: String)` | 지금 캔버스 픽셀·URL·로그 끝을 파일로 — 10절 |
| `setDark(Boolean)` | 시스템 테마 변경 |

Rust → Kotlin (엔진 스레드에서 `JavaVM::attach_current_thread` 후 `Handler(mainLooper).post`):

| 콜백 | 의미 |
|---|---|
| `onIme(allowed, isPassword, x, y, w, h, value, rev)` | 포커스 바뀜 또는 바깥 값 변경일 때만(4.7) → 키보드 열기/닫기, 미러 초기화. 칸 위치만 바뀌면 `onImeRect(x, y, w, h)` 따로 |
| `onUrl(url, canBack, canForward)` | 주소·뒤로 가능 여부(시스템 뒤로 처리·피드백 메모용) |
| `onFeedbackSaved(path)` | 공유 인텐트 띄우기 |
| `onEngineCrashed(message)` | 엔진 스레드가 패닉 → "엔진 멈춤" 화면 + 피드백 버튼 유지 |

`jni 0.22` 의 `native_method!`/`jni_sig!` 로 시그니처를 컴파일 때 검사하고, 패닉은 Java 예외로 바뀌게 둔다. 엔진 스레드 자체는 `catch_unwind` 로 감싸고 패닉하면 `onEngineCrashed`. `panic = "abort"` 는 쓰지 않는다(AGENTS.md 규칙과 같음).

## 6. 그리기 경로

- `SurfaceView` 의 `Surface` → `ANativeWindow_fromSurface` → `setBuffersGeometry(w, h, R8G8B8A8_UNORM)`.
- 프레임마다 캔버스가 다시 그린 영역(4.1 의 `regions`)을 합친 사각형으로 `ANativeWindow_lock(&dirty)`. **lock 이 돌려준 사각형은 요청보다 넓어질 수 있다** — 돌려받은 사각형 전체를 캔버스에서 복사한다(캔버스는 항상 화면 전체 픽셀을 들고 있어 가능).
- 픽셀 형식: 캔버스는 `u32` `0x00RRGGBB`, 버퍼는 바이트 순서 R,G,B,A. 복사하며 순서를 바꾸고 A=255. `ndk 0.9` 의 `stride()` 는 **픽셀 단위**다.
- 좌표: 엔진 레이아웃은 CSS px(`w_px / density`), 캔버스는 물리 px — 데스크톱과 같은 규칙(`docs/gotchas/shell.md` "창 크기는 CSS px"). 폰은 density 2.6~3.5 라 물리 버퍼가 크다(예: 1080×2340 ≈ 250만 px).
- 느릴 때의 탈출구: `setBuffersGeometry` 를 화면보다 작게(예: density 2 로 그려 합성기가 늘림) — 글자가 약간 흐려지는 대신 래스터 넓이가 줄어든다. 설정 토글로 둔다.
- 화면 회전·크기 변경: `surfaceChanged` → 캔버스 무효화 → 전체 래스터.

## 7. 입력 — 터치·스크롤·키·한글

엔진의 사람 입력은 프레임마다 `WindowInput` 한 장이다(`crates/mb-render/src/input.rs`). 터치는 이 모양으로 바꿔 넣는다. **`from_agent` 는 항상 false** (사람 입력).

### 7.1 터치 → 마우스 흉내
모바일 브라우저가 터치 뒤에 합성 마우스 이벤트를 쏘는 방식과 맞춘다.

| 손가락 | 판정 | 엔진에 넣는 것 |
|---|---|---|
| down | 아직 모름 — 아무것도 안 넣음 | — |
| move, 누른 곳에서 8dp 이내 | 아직 탭 후보 | — |
| move, 8dp 넘음 | **스크롤** — 그때부터 탭 취소 | 프레임마다 `mouse_position = 손가락 위치`, `scroll_y = Δy_css / 24` (`PX_PER_WHEEL_TICK`; Δy 는 손가락 좌표 변화, 위로 밀면 음수) — 엔진이 `wheel = -scroll_y × 24` 로 한 번 뒤집으므로(`state/events.rs`) 위로 밀면 offset 이 늘어 페이지가 손가락을 따라 올라간다. 휠과 같은 길이라 손가락 아래 안쪽 스크롤 상자가 먼저 움직임 |
| up, 탭 후보 | **탭** | 프레임 1: `mouse_position` + `left_mouse_pressed = true` + `left_mouse_held = true` (hover·mousedown·포커스, 크롬 버튼도 이 edge 로 동작 — `state/pointer.rs`·`state/events.rs`) · 프레임 2: 같은 `mouse_position`, `left_mouse_pressed = false`, `left_mouse_held = false` (mouseup·click). 데스크톱 셸도 `left_mouse_pressed` 를 "직전 프레임엔 안 눌림 → 이번 프레임 눌림" edge 로 만든다(`mb-shell/src/window.rs`) |
| up, 스크롤 중 | 남은 속도 → `fling` | 감속 곡선으로 프레임마다 `scroll_y`. **플링이 끝날 때까지 `mouse_position` 을 손가락을 뗀 자리로 유지**한다 — 휠 대상(안쪽 `overflow: auto` 상자)을 포인터 위치로 찾으므로(`mb-render/src/view/hit.rs`, `state/events.rs` 의 `wheel_element`) 위치를 지우면 남은 플링이 바깥 페이지로 넘어간다. 새 손가락이 닿으면 플링을 멈춘다 |
| 500ms 누르고 안 움직임 | 길게 누름 | v1: 탭과 같게(호버 확인용). 문맥 메뉴는 없음 |
| 탭이 끝난 뒤 / 플링이 끝난 뒤 | 마우스 떠남 | `mouse_position = None` (hover 가 남지 않게 — 결정 [15절 Q4](#15-정한-것-2026-12-19-사용자-확정)). 플링 동안은 위 줄대로 위치를 남긴다 |

- 가로 스크롤(`scroll_x`)은 엔진 `WindowInput` 에 사람용 필드가 없다 — v1 은 세로만. 필요하면 엔진에 `scroll_x` 를 더하는 작은 변경(별도 단계).
- `scroll_moves`(정확한 이동)는 에이전트 전용이라 쓰지 않는다.
- 판정 로직은 `gesture.rs` 순수 함수 + 단위 테스트(탭·짧은 끌기·플링·취소).

### 7.2 한글 입력 (A4)
- 엔진 IME 모델: `ime_request()` 가 "지금 글자 칸에 포커스, 비밀번호 아님"이면 IME 를 켜라고 한다. 들어오는 것은 `ImeEvent::Preedit(조합 글자)` / `Commit(확정 글자)` / `Disabled`. **엔진의 캐럿은 항상 값 끝**이고 조합도 값 끝이다(`state/ime.rs` 머리말).
- Kotlin: `onIme(allowed=true)` 가 오면 0×0 투명 `EditText`(`ImeMirror`)에 포커스를 주고 `showSoftInput`. 미러는 **포커스된 칸의 지금 값으로 시작**하고 선택은 끝에 둔다(엔진 캐럿이 늘 끝이므로). 그래야 키보드가 Backspace 키 대신 `deleteSurroundingText` 로 기존 글자를 지워도 미러 값이 줄고, 아래 차이 계산이 그만큼 `backspace_pressed` 를 낸다. 값과 비밀번호 여부는 엔진의 `ImeRequest` 에 더해 넘긴다(4.7).
- 상태 알림은 `TextWatcher` 가 아니라 **`InputConnection` 감싸개**에서 한다. `TextWatcher` 는 글자 변화만 보는데, `finishComposingText()` 나 `setComposingRegion()` 은 글자는 그대로 두고 조합 범위만 바꾼다 — 그걸 놓치면 엔진은 조합이 남은 줄 알고 다음 Enter 를 조합 끝내기로 써 버린다(`dispatch_ime`). 그래서 `ImeMirror` 는 `EditText` 를 상속해 `onCreateInputConnection` 에서 부모의 연결을 `InputConnectionWrapper` 로 감싸고, `setComposingText`·`commitText`·`finishComposingText`·`setComposingRegion`·`deleteSurroundingText`·`sendKeyEvent` 뒤와 `endBatchEdit` 로 일괄 편집이 끝날 때 `imeState(rev, text, compStart, compEnd)` 를 보낸다(`getComposingSpanStart/End` 로 범위를 읽음, 직전과 같으면 보내지 않음). 일괄 편집 중에는 모았다가 끝날 때 한 번. `TextWatcher` 는 붙여 넣기처럼 연결을 안 거치는 변화를 잡는 보조로만 둔다. 단위 테스트(브리지 쪽): 글자 변화 없이 조합만 끝난 상태 → `Preedit("")` 한 번, 그 뒤 Enter 가 `enter_pressed` 로 간다.
- Rust `ime.rs` 가 직전 상태와 **글자 내용으로** 비교해 `ImeEvent` 와 `backspace_pressed` 로 바꾼다(길이만 보면 예측 입력이 `teh` → `the` 처럼 같은 길이로 고친 것을 놓친다):
  1. 확정 부분(조합 앞)끼리 공통 앞부분을 찾는다(문자 단위).
  2. 직전 확정 부분에서 공통 앞부분 뒤에 남은 글자 수만큼 `backspace_pressed` — 직전에 조합이 있었으면 먼저 `Preedit("")` 로 조합을 끝낸 뒤.
  3. 새 확정 부분에서 공통 앞부분 뒤의 글자를 `Commit` 으로(조합이 없는 상태에서 `Commit` 은 값 끝에 붙는다).
  4. 새 조합이 있으면 `Preedit(새 조합)`.
  순서가 섞이면 안 되므로 2→3→4 를 엔진에 넣는 프레임 순서로 지킨다(백스페이스는 프레임마다 하나이므로 여러 프레임에 걸칠 수 있다). 단위 테스트: 같은 길이 자동 수정(`teh`→`the`), 길어지는 수정(`dont`→`don't`), 조합 중 확정, `deleteSurroundingText` 로 기존 값 지우기, 한글 받침 이동(`안녕` 조합 흐름).
- 미러 커서를 사용자가 가운데로 옮기면(Gboard 스페이스바 끌기) 엔진이 못 따라간다 → 미러의 선택을 끝으로 되돌린다. v1 의 알려진 한계로 둔다.
- 비밀번호 칸: `onIme(isPassword=true)` → 미러 `inputType = TYPE_TEXT_VARIATION_PASSWORD`(키보드가 학습·추천을 끔), 글자는 조합 없이 `typed` 로. 엔진 규칙대로 로그에 남기지 않는다.
- Enter: 미러의 `onEditorAction`/`KEYCODE_ENTER` → `enter_pressed`. 엔진의 D8 규칙(조합 중 Enter 는 조합 끝냄)은 엔진이 그대로 처리한다.
- **반드시 실기기에서 확인**: Gboard·삼성 키보드 각각 예측 입력 켜고/끄고, 받침 이어 치기("안녕" → "안년ㅇ…"), 조합 중 백스페이스, 조합 중 칸 밖 탭. 로깅용 `MB_IME_TRACE` 를 안드로이드에도 둔다(logcat).

### 7.3 키
- 시스템 뒤로 버튼 → `back()`; 엔진이 뒤로 갈 곳이 없다고 하면 앱이 처리(종료).
- 하드웨어 키보드(블루투스): `KEYCODE_TAB/ESCAPE/DPAD_*/PAGE_*` → 해당 `WindowInput` 필드. v1 우선순위 낮음.
- 주소창(엔진 크롬)에 포커스가 가면 같은 IME 경로를 탄다 — 주소 입력도 한글·영문 키보드로 된다.

## 8. 스레드와 생명주기

- **UI 스레드**: 뷰·제스처·IME 미러. JNI 함수는 채널에 넣기만 하므로 막히지 않는다(ANR 없음).
- **엔진 스레드**: `BrowserState` 를 만들고 쥔다(`!Send`). `ANativeWindow` 도 이 스레드만 만진다.
- **엔진 안의 스레드**: 지금처럼 내비게이션 로더 등 엔진이 스스로 만드는 백그라운드 스레드. 바뀌지 않음.
- `surfaceDestroyed`: 안드로이드는 이 콜백이 돌아오면 표면을 없애고, 그 전에 그리기 스레드가 표면 접근을 멈춰야 한다. 명령 채널은 엔진이 `display_scene` 안에 있는 동안(레이아웃 감시는 넘침을 알리기만 하고 끊지 않음, `state/budget.rs`) 읽히지 않으므로 쓰지 않는다. 대신 `ANativeWindow` 를 **`Mutex<Option<NativeWindow>>` 슬롯**에 두고:
  - 엔진은 복사 단계에서만 슬롯을 잠그고, 잠근 채로 `Some` 인지 보고 `lock` → 복사 → `unlockAndPost` 한 뒤 푼다. `None` 이면 복사를 건너뛴다.
  - `surfaceDestroyed()` 는 UI 스레드에서 슬롯을 잠그고 `take()` 해 놓는다. 엔진이 복사 중이면 그 복사가 끝날 때까지만 기다리고(수 ms), 레이아웃·래스터 중이면 바로 잠긴다.
  - 그래서 시간 초과가 없고, 콜백이 돌아온 뒤에는 엔진이 표면을 만질 길이 없다. `surfaceCreated`/`surfaceChanged` 는 같은 슬롯에 새 창을 넣고 엔진에 "전체 다시 그림" 명령을 보낸다.
- `onPause`/`onStop`: 표면이 없어지므로 엔진은 그리지 않지만 `display_scene` 은 1초 하한으로 계속 불러 JS 타이머·로드가 돈다(4.6). v1 은 그대로 둔다(테스트 앱). 배터리가 문제면 `onStop` 에 `Command::Pause`(타이머 멈춤)를 더한다.
- 프로세스가 죽었다 살아나면: 마지막 URL 만 `SharedPreferences` 에 두고 다시 연다. 페이지 상태 복원은 안 함.
- 로그: `android_logger` 를 `init_once` 로, 태그 `mb`. 엔진의 `eprintln!` 은 안드로이드에서 사라지므로 stderr 를 logcat 으로 돌리는 작은 펌프(파이프 + 스레드)를 시작 때 건다 — 엔진 코드는 안 바꾼다.

## 9. 빌드와 설치

```
android/                      # Gradle 프로젝트 (새 디렉터리)
  settings.gradle.kts
  app/build.gradle.kts        # minSdk 29, targetSdk 최신, abiFilters "arm64-v8a"
  app/src/main/kotlin/…       # MainActivity, EngineSurfaceView, ImeMirror, MbEngine, Feedback
  app/src/main/jniLibs/       # cargo-ndk 출력 (git 에 안 올림)
crates/mb-android/            # Rust cdylib
scripts/android-build.sh      # cargo ndk 호출 + gradlew installDebug
```

- Rust: `cargo ndk -t arm64-v8a -P 29 -o android/app/src/main/jniLibs build --release -p mb-android`. Gradle `preBuild` 에 `Exec` 작업으로 붙이거나 스크립트에서 먼저 부른다. `mozilla/rust-android-gradle` 플러그인은 활동이 뜸해서 쓰지 않는다.
- 필요한 것(맥): Android Studio 또는 커맨드라인 SDK, NDK r28 이상, `rustup target add aarch64-linux-android`, `cargo install cargo-ndk`(4.x). libclang(4.5).
- 16KB 페이지: NDK r28+ 는 기본 정렬. 확인은 `zipalign -c -P 16 -v 4 app-debug.apk`.
- 릴리스 프로필의 `strip = false`(build-override) 규칙은 그대로 — 호스트 proc-macro 문제라 안드로이드 출력과 무관.
- 설치: 폰에서 개발자 옵션 → 무선 디버깅 → `adb pair`/`adb connect` → `./gradlew installDebug`. 디버그 키. 스토어·사이드로딩 인증 문제 없음.
- CI: v1 은 없음. 나중에 GitHub Actions 에 `cargo ndk … check` 한 줄을 더하면 안드로이드에서 깨지는 변경을 잡는다.

## 10. 피드백 흐름

1. 아래 띠의 **피드백** 버튼 → 메모 입력 시트(한 줄, 한글).
2. 엔진 스레드가 지금 캔버스 픽셀을 PNG 로(이미 `image` 크레이트의 PNG 인코더가 워크스페이스에 있음), URL(쿼리 제외 — 엔진 로그 규칙과 같게), 화면 크기·density, 엔진 로그 끝 200줄, 앱·엔진 커밋 해시를 `filesDir/feedback/<시각>/` 에 쓴다.
3. `onFeedbackSaved` → 안드로이드 공유 시트로 zip 을 보낸다(메일·드라이브·메신저 아무거나), 또는 맥에서 `adb pull /data/data/…/files/feedback`.
4. 맥북의 작업 세션은 그 폴더를 `compat-cache/feedback/`(추적 안 함)에 풀어 읽는다. 실사이트 스크린샷은 공개 저장소에 커밋하지 않는다(AGENTS.md "지킬 것").

비밀번호 칸이 포커스일 때도 화면은 마스킹돼 있으니 스크린샷은 그대로 둔다. 메모에는 사용자가 쓴 것만.

## 11. 저장소 규칙과의 관계

- **사람의 조종은 MCP 로 열지 않는다 / `from_agent` 는 mb-agent 만**: 앱은 사람 입력만 넣고 MCP 를 열지 않는다. mb-android 는 mb-agent·mb-mcp 에 의존하지 않는다.
- **결정성**: 엔진 출력 경로는 그대로. 벽시계는 데스크톱 셸처럼 캐럿 시계(`set_caret_clock`)에만.
- **panic = "abort" 금지**: 그대로(엔진 스레드 `catch_unwind` 가 의존).
- **새 dep 는 의식적으로**: `jni`·`ndk`·`android_logger` 는 안드로이드 타깃 전용 의존으로만 들어가 데스크톱 그래프는 안 바뀐다. `mb-render::canvas` 이동은 새 외부 dep 없음.
- **stdout 금지**: mb-android 도 `println!` 안 씀.
- **실사이트 방문은 사용자 확인**: 앱은 사용자가 직접 쓰는 것이라 해당. 자동 실사이트 순회 기능은 넣지 않는다.

## 12. 검토한 대안

| 대안 | 왜 안 고름 |
|---|---|
| 원격 화면(엔진은 맥, 폰은 브라우저로 보기) | 가장 빠르지만(약 하루) 맥이 켜져 있어야 하고 폰 성능·터치를 못 봄. 사용자가 3번을 고름 |
| winit `android-native-activity` 로 `mb-shell` 그대로 포팅 | 클라우드에서 약 40줄 수정으로 타입 검사까지 통과(2026-12-19). 하지만 winit 0.30 안드로이드는 `Ime` 이벤트를 안 내고 키 문자표만 넘겨 **한글 조합이 안 된다**(소스 확인), 터치도 직접 매핑해야 함. 결국 입력을 다 다시 짜야 해서 3번이 낫다 |
| UniFFI | 생성기가 편하지만 JNA `.aar` 의존, 호출마다 JNA 비용, Rust 스레드에서 Kotlin 부를 때 attach 문제. 지금 표면(함수 열댓 개, 픽셀은 표면으로 직행)엔 이득이 적다. 표면이 커지면 다시 본다 |
| `Bitmap` + `onDraw` | 통합은 쉽지만 소프트웨어 비트맵이 invalidate 마다 GPU 로 업로드 — 복사 한 번 더. 피드백 PNG 만들 때만 씀 |
| `TextureView` | 픽셀을 두 번 합성. 회전 때 표면 유지가 장점이지만 테스트 앱엔 필요 없음 |
| 커스텀 `InputConnection` 직접 구현 | 가장 깔끔하지만 삼성 키보드·예측 입력 버릇을 다 받아야 함(Flutter·Compose 의 실제 버그 사례). 미러 방식으로 시작하고 엔진 쪽 API(`ime.rs`)는 같게 둬 나중에 갈아끼울 수 있게 |
| `mb-mcp` 를 폰에서 열기 | 비목표. `arboard`(클립보드)가 안드로이드를 지원하지 않아 그대로는 컴파일도 안 됨(확인) |

## 13. 위험과 아직 확인 못 한 것

| 위험 | 지금 아는 것 | 확인할 방법 |
|---|---|---|
| **링크·실행 미검증** | 클라우드에 NDK 를 못 받아, C 부분은 대체 헤더로 컴파일만, Rust 부분은 `cargo check` 만 통과 | 0단계: 맥에서 빈 화면이라도 뜨는 APK |
| 폰에서의 속도 | 물리 버퍼가 데스크톱 창보다 큼. 부분 다시 그리기·스크롤 블릿이 있어 스크롤은 띠만 래스터 | 0단계 뒤 `MB_PROFILE` 를 logcat 으로, 느리면 6절의 낮은 해상도 토글 |
| 삼성 키보드 버릇 | 다른 프로젝트에서 조합 중복·첫 글자 덮어쓰기 사례 있음 | 7.2 체크리스트를 실기기 두 키보드로 |
| 캐럿이 항상 끝 | 엔진 한계. 글 가운데 고치기 불가 | 알려진 한계로 둠(데스크톱도 같음) |
| 데스크톱 UA | 사이트가 데스크톱 HTML 을 주고 400px 폭에서 `@media` 가 모바일 규칙을 켬 — 섞인 화면이 나올 수 있음 | v1 은 데스크톱(Q3), 앱 설정 토글로 비교 |
| 크롬이 폰에 큼 | 탭 줄 44 + 툴바 52 = 96 CSS px, 폰 화면의 약 12% | 탭 줄 숨김(Q2)으로 52px |
| 엔진 stderr | 많은 진단이 `eprintln!` | 8절 stderr 펌프 |
| QuickJS bindgen | 빌드 기계 libclang 필요, 안드로이드 바인딩 생성은 rquickjs 가 공식 지원(빌드 스크립트에 NDK 경로 처리 있음) | 0단계 |

## 14. 단계와 작업량

작업량은 하루 = 한 작업 세션 기준 추정.

| 단계 | 내용 | 끝 조건 | 추정 |
|---|---|---|---|
| 0 | `mb-android` 뼈대(JNI `start`·`surface*`), `android/` Gradle 프로젝트, `cargo-ndk` 스크립트, QuickJS bindgen, 글꼴(4.3) | 폰에서 시작 화면이 글자와 함께 뜬다 | 1~1.5일 |
| 1 | `Canvas` 를 `mb-render::canvas` 로(4.1, 데스크톱 무변경 확인), 더티 복사(6절), 엔진 루프(4.6), 탭 줄 숨김 옵션(Q2) | 실사이트 하나가 뜨고 다시 그리기가 부분으로 됨 | 0.5~1일 |
| 2 | 터치(7.1)·플링·시스템 뒤로 | 링크 탭·스크롤·뒤로가 된다 | 1일 |
| 3 | 한글 입력(7.2)·주소창 입력 | 검색창에 한글로 검색이 된다(두 키보드) | 1~1.5일 |
| 4 | 피드백(10절)·로그 펌프·크래시 화면 | 버튼 → zip 공유까지 | 0.5일 |
| 5 | 정리: 단위 테스트, AGENTS.md·history.md 기준선, 문서 갱신 | `scripts/verify.sh` 통과 | 0.5일 |

합계 **약 5~6일**. 0단계에서 링크·성능이 크게 어긋나면 이 표를 다시 본다.

## 15. 정한 것 (2026-12-19, 사용자 확정)

초안의 열린 결정 6개를 사용자가 모두 제안대로 정했다.

| # | 질문 | 결정 |
|---|---|---|
| Q1 | 크롬: 엔진이 그린 주소창 vs Kotlin 주소창 | **엔진 크롬 그대로**(A5). Kotlin 주소창은 엔진에 "임베더 크롬" 모드(`CHROME_HEIGHT` 를 상수 대신 상태로, 142곳)가 필요해 따로 한 차수 작업으로 둔다 |
| Q2 | 탭 줄(44px) — 폰에선 의미가 적다 | **탭 줄만 숨기는 옵션을 엔진에 넣는다**. 좁은 창 규칙(`strip_reserved`)과 같은 결로, 툴바(52px)는 남김. 1단계에 포함 |
| Q3 | UA: 데스크톱 vs 모바일 Chrome | **v1 은 데스크톱**(A10). 앱 설정 토글로 모바일 UA 를 바꿔 보며 피드백 |
| Q4 | 탭 뒤 hover 를 남길까 | **남기지 않음**(손가락을 떼면 `mouse_position = None`). hover 로만 열리는 메뉴가 문제가 되면 다시 본다 |
| Q5 | 앱 위치 | **이 저장소 `android/`** — 엔진과 같은 커밋으로 묶여 피드백이 어떤 엔진인지 분명 |
| Q6 | 백그라운드 JS 타이머 | **v1 은 안 멈춤**. 배터리가 문제되면 `Command::Pause` |

## 16. 출처

확인일 2026-12-18~19.

- 저장소 코드: `crates/mb-shell/src/window.rs`(Canvas·입력 모음), `crates/mb-render/src/input.rs`(`WindowInput`·`ImeEvent`), `crates/mb-page/src/state/ime.rs`(IME 모델·캐럿 끝), `crates/mb-page/src/state/scroll.rs`(`PX_PER_WHEEL_TICK` 24), `crates/mb-render/src/font_system.rs`(macOS 대체 글꼴), `docs/gotchas/shell.md`.
- 클라우드 확인(2026-12-19): `aarch64-linux-android` 타깃 `cargo check` — winit 기반 포팅 원형(약 40줄) 통과, `mb-mcp` 는 `arboard` 에서 실패, `rquickjs-sys 0.14` 안드로이드 바인딩 없음, `fontdb 0.23` 안드로이드 시스템 글꼴 미지원, `winit 0.30` 안드로이드 IME 이벤트 없음. NDK 를 받을 수 없어 링크는 못 함.
- jni 0.22 이전 안내: https://docs.rs/crate/jni/latest/source/docs/0.22-MIGRATION.md
- UniFFI Kotlin/Gradle: https://mozilla.github.io/uniffi-rs/latest/kotlin/gradle.html · 바이트 인자: https://mozilla.github.io/uniffi-rs/latest/types/bytes.html
- ANativeWindow: https://developer.android.com/ndk/reference/group/a-native-window · ndk 0.9 `NativeWindow`: https://docs.rs/crate/ndk/0.9.0/source/src/native_window.rs
- SurfaceView/TextureView: https://source.android.com/docs/core/graphics/arch-sv-glsv · https://source.android.com/docs/core/graphics/arch-tv
- InputConnection: https://developer.android.com/reference/android/view/inputmethod/InputConnection.html · 삼성 키보드 사례: https://forum.developer.samsung.com/t/facing-issues-with-textfield-when-using-samsung-keyboard/39420 · Flutter 사례: https://github.com/flutter/flutter/issues/31512
- 시스템 글꼴 NDK API: https://developer.android.com/ndk/reference/group/font · 글꼴 대체: https://source.android.com/docs/core/fonts/custom-font-fallback
- cargo-ndk: https://docs.rs/crate/cargo-ndk/latest/source/README.md · 16KB 페이지: https://developer.android.com/guide/practices/page-sizes · NDK 릴리스: https://github.com/android/ndk/releases
- ALooper: https://developer.android.com/ndk/reference/group/looper · android_logger: https://docs.rs/crate/android_logger/0.15.1/source/src/lib.rs
- 개발자 인증 FAQ(adb 설치 예외): https://developer.android.com/developer-verification/guides/faq
