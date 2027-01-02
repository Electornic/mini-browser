# 함정 — 에이전트·MCP

> settle·관찰. `AGENTS.md` 의 함정 절에서 **글자 그대로** 옮겼다(2026-12-06, 5.5차 2단계 — [compat-round5.5.md D4](../compat-round5.5.md#d4-agentsmd-줄이기)). 이 영역을 만지기 전에 읽는다. 새 함정은 여기에 소절로 쓰고 `AGENTS.md` 색인에 한 줄을 더한다.

### settle 의 두 예산
- `AgentBrowser::settle` 은 프레임 상한(`MAX_SETTLE_FRAMES` 600)과 벽시계(`settle_timeout`) 둘로 끝난다. **이동 대기 프레임은 프레임 상한에 안 센다** — 로드 스레드를 기다리는 건 실제 네트워크 시간이라 벽시계만 자를 수 있다. 세면 ~1.5초보다 느린 사이트가 로드 전 빈 화면(URL 없음, `settled: false`)으로 관찰된다(3차 코퍼스 daum·yna). 테스트 서버는 빠르니 이 차이는 실사이트나 `/slow` 같은 지연 라우트로만 보인다.

### 고정 머리글에 덮인 대상
- 목차 링크(`#위치`)를 누르면 그 아래 내용이 고정 머리글 밑에 깔린다. 클릭은 대상이 화면 안에 있으면 안 굴리므로, 덮였을 때만 `scroll_clear` 가 대상을 가운데로 굴려 다시 잰다. **굴리기 전에 그 자리에서 눌리는지 먼저 셈한다** — 대화상자에 덮인 것을 누르려다 페이지만 움직이면 안 된다. iframe 안의 대상은 안 한다.

### 관찰이 읽는 것 — 그려진 그대로 (2027-01-02 전수 점검 5번 묶음)
- **요소의 자리는 그려진 자리다**: `DomIndex::collect_rects` 가 상자마다 위에서부터의 transform 을 곱한 뒤 스크롤만큼 옮긴다(누를 자리를 정하는 `find_visible_rect` 와 같은 규칙). 상자의 좌표를 그대로 쓰면 transform 으로만 줄을 놓는 목록이 화면 밖으로, 닫힌 시트가 화면 안으로 읽힌다.
- **글도 요소도 평평한 나무(flat tree)로 걷는다**: `index.children` / `children_after_text`. `node.children` 을 돌면 shadow root 안의 글을 놓친다. 앞 형제가 글인지는 그 걸음이 알려 준다 — 노드마다 부모의 자식에서 제자리를 찾으면 형제 수의 제곱이다.
- **누르면 일어날 일은 역할이 아니라 태그로 본다**: `<a href role=button>` 도 주소로 간다(주소와 "다른 origin" 표시), 버튼의 `formaction`·`formmethod` 가 폼의 것을 이긴다(`try_submit_form` 과 같게), `role=combobox` 인 입력칸도 글을 치는 칸이다(`role::is_typed_in`).
- 페이지가 만든 스위치와 체크박스는 `aria-checked` 로 켜짐을, 안의 글로 이름을 읽는다. `mixed` 는 켜짐도 꺼짐도 아니라 `checked=mixed` 로 적고, 바뀐 것을 적는 줄도 `true → mixed` 다.
- 페이지가 길이를 정하는 것(값·주소·대화 글)은 한 줄에 500자까지다(`MAX_LINE_VALUE_CHARS`).
