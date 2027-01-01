# 함정 — 네트워크

> ureq·받기. `AGENTS.md` 의 함정 절에서 **글자 그대로** 옮겼다(2026-12-06, 5.5차 2단계 — [compat-round5.5.md D4](../compat-round5.5.md#d4-agentsmd-줄이기)). 이 영역을 만지기 전에 읽는다. 새 함정은 여기에 소절로 쓰고 `AGENTS.md` 색인에 한 줄을 더한다.

### ureq
- ureq 는 헤더 이름을 wire 에 lowercase 로 보냄 (RFC 9110 §5.1 적합). 헤더 contains 검증 테스트는 `to_ascii_lowercase()` 후 비교.
- redirect 정책: 301/302/303 → GET 다운그레이드 + body drop, 307/308 → method+body 유지.
- body cap 50 MB (`limit().read_to_vec`).

### 주소는 `Url::from_page` 로 푼다
- `://` 가 들어 있다고 완전한 주소가 아니다: `/login?next=https://…`, `/i?u=http://…`. 같은 조건문이 여섯 곳에 있어 로그인 링크가 안 열리고 그림이 안 나왔다(2027-01-01 전수 점검 3·B29). 이제 `Url::from_page(base, href)`(`mb-dom` `url.rs`)와, 내장 JS 쪽은 `js/util.rs` `resolve_against_document` 에만 묻는다.
- 그림 묶음의 열쇠는 `image_source::image_key` 하나다 — 받은 주소 그대로라 `<img>`·배경·마스크가 같은 열쇠를 쓴다.
- 다른 출처인지는 푼 **뒤에** 본다(`pushState`). 호스트 앞의 이름과 비밀번호까지 같아야 한다 — `https://bank.test@evil.test/` 가 주소창에 서지 않게.

### 창의 그림은 몇 번에 나눠 온다 (전수 점검 B34, 2027-01-02)
- 첫 그림 뒤로 미룬 이미지와 favicon(`state/deferred.rs`)은 묶음으로 온다: 처음 온 것부터 0.2초, 다음 묶음은 그 두 배씩(3초까지), 다 왔으면 바로. 하나씩 접으면 그림 수만큼 다시 배치하고, 한꺼번에 접으면 안 오는 그림 하나가 나머지를 제한 시간(30초)까지 붙든다.
