# 함정 — 네트워크

> ureq·받기. `AGENTS.md` 의 함정 절에서 **글자 그대로** 옮겼다(2026-12-06, 5.5차 2단계 — [compat-round5.5.md D4](../compat-round5.5.md#d4-agentsmd-줄이기)). 이 영역을 만지기 전에 읽는다. 새 함정은 여기에 소절로 쓰고 `AGENTS.md` 색인에 한 줄을 더한다.

### ureq
- ureq 는 헤더 이름을 wire 에 lowercase 로 보냄 (RFC 9110 §5.1 적합). 헤더 contains 검증 테스트는 `to_ascii_lowercase()` 후 비교.
- redirect 정책: 301/302/303 → GET 다운그레이드 + body drop, 307/308 → method+body 유지.
- body cap 50 MB (`limit().read_to_vec`).
