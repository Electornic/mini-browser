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

### 받기의 한도 (2027-01-02 전수 점검 7번·B28·B30·B31)
- **한 종류를 한 번에 64개까지만 받는다**(`resource::MAX_AT_ONCE`, `fetch_each`). 주소마다 스레드를 하나씩 만들면 그림 수천 개인 페이지에서 스레드나 소켓이 모자란다. 새 받기도 `std::thread::spawn` 을 주소마다 부르지 말고 여기를 지난다. 글꼴은 하나씩 오는 대로 넣어야 해서 따로 줄을 세운다(`fonts::Downloads`, 같은 64개).
- **글꼴은 3초만 기다린다**(`fonts::FONT_WAIT`): 그때까지 안 온 파일은 버리지도 다시 청하지도 않고, 받던 것(`fonts::Downloads`)을 문서가 그대로 넘겨받아 온 프레임에 넣는다. "3초가 지났는지"를 한 묶음이 다 온 뒤에 보면 대답 없는 서버 하나가 제한 시간(30초)까지 붙든다.
- **헤더의 바이트는 아스키가 아닐 수 있다**: 한글이 그대로 든 `Location` 은 `%EA…` 로 바꾸고(`net::header_text`), 나머지 헤더는 바이트마다 한 글자다. 못 읽는다고 빈 값으로 두면 이동이 제자리를 돈다. 그림·스크립트 같은 것의 리다이렉트는 ureq 가 따라가는데, 거기서는 그런 `Location` 이 아직 오류다.
- **CSS·JS 에 UTF-8 이 아닌 바이트가 있어도 그 글자만 U+FFFD** 다(`net::text_of`). 옛 인코딩(EUC-KR)을 풀어 읽는 것은 아니다.
