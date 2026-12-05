# 함정 — 에이전트·MCP

> settle·관찰. `AGENTS.md` 의 함정 절에서 **글자 그대로** 옮겼다(2026-12-06, 5.5차 2단계 — [compat-round5.5.md D4](../compat-round5.5.md#d4-agentsmd-줄이기)). 이 영역을 만지기 전에 읽는다. 새 함정은 여기에 소절로 쓰고 `AGENTS.md` 색인에 한 줄을 더한다.

### settle 의 두 예산
- `AgentBrowser::settle` 은 프레임 상한(`MAX_SETTLE_FRAMES` 600)과 벽시계(`settle_timeout`) 둘로 끝난다. **이동 대기 프레임은 프레임 상한에 안 센다** — 로드 스레드를 기다리는 건 실제 네트워크 시간이라 벽시계만 자를 수 있다. 세면 ~1.5초보다 느린 사이트가 로드 전 빈 화면(URL 없음, `settled: false`)으로 관찰된다(3차 코퍼스 daum·yna). 테스트 서버는 빠르니 이 차이는 실사이트나 `/slow` 같은 지연 라우트로만 보인다.
