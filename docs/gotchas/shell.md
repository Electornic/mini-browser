# 함정 — 셸·창·디자인

> winit·창 크기·디자인 토큰·크롬·오버레이. `AGENTS.md` 의 함정 절에서 **글자 그대로** 옮겼다(2026-12-06, 5.5차 2단계 — [compat-round5.5.md D4](../compat-round5.5.md#d4-agentsmd-줄이기)). 이 영역을 만지기 전에 읽는다. 새 함정은 여기에 소절로 쓰고 `AGENTS.md` 색인에 한 줄을 더한다.

### 창 크기는 CSS px (논리), 버퍼는 물리 픽셀
- `mb_shell::window::run` 의 콜백은 `Frame` 을 받는다: `frame.width/height` 와 `WindowInput.mouse_position` 은 **논리(CSS px)**, 그리기는 반드시 `frame.present(&commands)` 로 (기기 배율만큼 `scale_display_list` 후 물리 버퍼에 래스터). 물리 크기를 레이아웃에 넘기면 Retina 에서 글자가 반 크기가 되고 에이전트 관찰도 달라진다.

### winit
- `mb_shell::window::run` 은 **Escape = 창 종료**다(재생 창만 쓴다). 탭을 쥔 `mb-shell`(`run_tabs`)과 에이전트 세션을 쥔 창(`mb-mcp --window`)은 `run_with(…, escape_quits: false, …)` 로 Escape 를 `WindowInput::escape_pressed` 로 받는다 — 안 그러면 Escape 한 번에 이후 호출이 전부 `browser_closed`.
- **페이지를 돌리거나 그리는 일은 `Tabs::frame` 과 `Tabs::run_behind`(뒤 탭) 안에서만 한다**(탭 2b단계). 그 안에서 난 패닉은 그 탭만 오류 페이지로 바꾸고, 밖에서 난 패닉은 창을 닫는다. 그리는 함수는 패닉 뒤에 다시 불릴 수 있다. 엔진에서 `thread_local` 이나 나눠 쓰는 값을 잠깐 바꿀 때는 끝에서 되돌리지 말고 `Drop` 으로 되돌린다.
- **탭이 있는 창은 프레임을 낸 뒤에 `Tabs::run_behind` 를 부르고, 다음에 깰 때를 `Shown::next` 와 `Tabs::next_behind` 중 이른 쪽으로 정한다**(탭 3단계). 하나라도 빠지면 뒤 탭은 마우스를 움직일 때만 돈다. 프레임 안에서 부르면 뒤 탭의 배치만큼 앞 탭이 늦게 나온다.
- **탭이 있는 창은 입력을 `Tabs::route` 에 먼저 준다** — `route` 가 떼어 내고 남긴 것을 `Tabs::frame` 에. 앞 탭은 프레임 사이에 바뀌므로 `BrowserState` 를 프레임 너머로 들고 있지 말 것. 새 단축키가 탭을 바꾸면 `App::split_frame` 을 거쳐야 앞에 친 글자가 새 탭에 안 간다. 이 순서 지키기와 탭 단축키는 `window::run_tabs` 의 창에만 있다. `mb-mcp` 의 창(`run_with`)은 느린 프레임 안에 누르고 놓은 클릭을 전처럼 버린다 — 그 프레임 끝에 승인 카드가 누른 자리에 뜰 수 있다. 5단계에서 탭 줄을 열 때는 카드의 1초 막기를 먼저 넣을 것.
- winit `KeyEvent.text` 가 control char 도 흘려보냄 — `is_control()` 필터 안 걸면 input 박스에 invisible char 박힘.
- IME(5차 1e): 셸은 `Frame::set_ime` 로 켜고 끈다(안 부르면 끔) — 새 임베더는 프레임마다 `BrowserState::take_ime_request()` 로 채우고(안 그러면 한글이 자모로 풀려 `KeyEvent.text` 로 들어온다), `restart` 면 `Frame::restart_ime` 도 부를 것. 조합하던 자리가 없어졌거나(뒤로·앞으로가 주소창 글자를 바꿈, 페이지가 바뀜) 글자가 다른 데로 가면(다른 칸, 주소창) `TypedWith`(`state/ime.rs`)가 알아채고, 입력기가 그 글자를 늦게 확정해도 버린다. 조합 중엔 `KeyEvent.text` 를 버린다. 한 프레임에 `Commit` + `Preedit` 가 같이 오므로 `WindowInput::ime` 는 `Vec`. 한 줄 칸은 `input::edit_line_ime`(끝 `composing` 바이트 상태를 칸마다 들고 있을 것). 비밀번호 칸은 IME 를 끄고, 와도 넣지 않는다. 창 확인은 `MB_IME_TRACE=1`(키·IME 글자는 IME 가 켜진 칸에서만, 그 밖은 `<redacted>`). **알려진 OS 한계**: macOS 기본 한국어 IME 는 IME 를 켠 뒤 첫 키를 조합하지 않고 바로 넣는다(winit 이 `Ime::Enabled` 전에 키 글자로 넘김 — 첫 낱말의 첫 자모가 갈라짐; Apple 포럼 783005·Qt QTBUG-136128, 앱 쪽 우회 없음 — compat-round5.md 1e 메모). 고치려고 셸에서 키 글자를 조합으로 바꾸지 말 것(IME 상태에 그 자모가 없다). 확정 직후 같은 글자가 키로 다시 오지는 않는다(winit 이 막음 — 창 확인 2026-12-05).
- GUI 검증은 메인 스레드 blocking 이라 백그라운드 task 로 못 돌림. `cargo run --bin mb-shell` 로 직접 확인.
- 주소창에 스킴 없이 적은 주소는 `BrowserState::navigate` 가 `typed_address::with_scheme` 으로 채운다(`naver.com` → `https`, `localhost`·IP·`.test`·`.local`·`.lan` 따위·한 낱말 호스트·443 아닌 포트 → `http`, 크롬처럼). **`Url::parse` 에 넣지 말 것** — 페이지 링크와 에이전트의 `navigate` 도 그것을 쓴다. 정책 게이트는 채운 주소로 묻는다. `localhost:3000` 은 `url` 크레이트가 `localhost` 를 스킴으로 읽으니 포트를 먼저 가린다.
- 창은 **필요할 때만 프레임을 돈다**(유휴 CPU, 2026-12-05): 프레임 클로저는 `NextFrame`(`Idle` | `After(지연)`)을 돌려주고 셸은 `ControlFlow::WaitUntil` 로 잔다 — `BrowserState::next_frame_delay(frame.clock_ms)`(다음 캐럿 토글 500ms·다음 JS 타이머 마감·rAF 면 0 → 16ms 간격). `wants_continuous_redraw` 로 프레임마다 다시 요청하지 말 것(캐럿이 깜빡이는 동안 페이지 전체를 매 프레임 래스터해 100%). 캐럿 위상은 창이 프레임마다 `set_caret_clock(frame.clock_ms)` 로 정한다(그 프레임 한 번만 — 에이전트 프레임은 예전처럼 `frame_index` 30프레임 주기, 벽시계가 픽셀에 안 샌다); mb-mcp 는 에이전트 작업 **뒤**, `compose` 바로 앞에서 부른다. `Frame::present` 는 직전 표시 목록과 비교해(`render::damage_between`) 같으면 래스터·present 를 건너뛰고, 글자 아닌 명령만 바뀌었으면 그 영역만(`rasterize_region_into` — 닿지 않는 명령은 셰이핑 전에 뺌, 전체 래스터와 픽셀 동일) 다시 그린다. 남는 비용은 softbuffer CG 백엔드의 present(DeviceRGB 이미지를 CA 가 매번 전체 색변환, 토글당 수 ms).

### 디자인 토큰
- 크롬·오버레이 색은 `mb_page::palette` 에서만 가져온다 (시안 "Agent Browser" 보드 1). 주황(사람) 위 글자는 늘 ink. 새 색이 필요하면 palette 에 이름을 붙여 추가 — `Palette` 필드 + `LIGHT`·`DARK` 두 값 + `tokens!` 목록 (docs/concept.md "다크 모드").
- 토큰은 함수다(`p::ink()`): 지금 스레드의 테마 값. `const`/`static` 에 담거나 프레임을 넘겨 캐시하지 말 것(테마 전환이 안 먹는다) — 상태 문구처럼 오래 들고 있을 색은 `palette::Tone` 으로. 역할 색 채우기 위 글자는 `on_fill`(`page` 는 다크에서 검정). 에이전트에게 가는 픽셀(스크린샷)은 `with_theme(Light)` 안에서 그린다.
- 크롬 아이콘을 시안 SVG 그대로 그리려면 `chrome::refresh_icon_pixels` 처럼 `resource::decode_image` 로 2배 래스터 → `DisplayCommand::Image`(호환성 5차 1f). SVG 래스터는 **투명을 흰색에 눕힌다**(`decode_svg`) — SVG 맨 앞에 그 자리의 바탕 `<rect>`(쉼·호버 색)를 깔고, 캐시 키에 잉크·바탕 색을 둘 다 넣을 것(빠뜨리면 다크·호버에서 흰 사각형 또는 지난 테마 색). 선 그리기 명령(`StrokePath`)은 6차 후보.
- 관전 창의 대화상자(뷰어·허용 사이트)는 모달이다 — 열린 프레임엔 `page_input` 을 비워 클릭·키가 페이지·주소창에 안 가게 한다. 새 대화상자를 만들면 같은 자리(`window_mode` 의 모달 라우팅)에 넣고, 글자 칸은 `input::edit_line` 을 쓸 것.
- 오버레이 글자에 `⋮` 같은 기호를 쓰지 말 것 — 패널 폰트에 글리프가 없어 깨진다. ✓/✗ 도 글리프 대신 `overlay` 의 그린 아이콘.
- ID 배지 자리는 `overlay::place_badges`(순수 함수)가 정한다 — 배지를 그리는 새 경로를 만들면 `text_obstacles` 와 `page_area` 를 같이 넘길 것 (안 넘기면 배지가 글자·크롬을 덮는다). 프레임마다 도는 코드라 문서 전체를 훑는 일(화면 밖 글자 측정 등)은 먼저 위치로 거를 것. 규칙은 docs/concept.md "배지 자리".
- `CHROME_HEIGHT` 는 에이전트 클릭 좌표·스크린샷 자르기·창 크기와 묶여 있다. 크롬 줄을 창 종류마다 다르게 하거나 아래쪽 바를 두지 말 것 (docs/concept.md "디자인 적용"). 페이지 위에 띠를 겹쳐 그리는 것도 안 된다(에이전트만 보는 영역이 생김). 크롬에 임베더 것을 넣을 자리는 툴바 `accessory_width`(알약)와 탭 줄 `strip_reserved`(좁은 창의 에이전트 바) 둘 — docs/concept.md "좁은 창".
