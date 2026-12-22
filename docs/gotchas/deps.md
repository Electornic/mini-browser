# 함정 — 의존성 버전·크레이트

> 외부 크레이트 버전의 함정·워크스페이스 나누기. `AGENTS.md` 의 함정 절에서 **글자 그대로** 옮겼다(2026-12-06, 5.5차 2단계 — [compat-round5.5.md D4](../compat-round5.5.md#d4-agentsmd-줄이기)). 이 영역을 만지기 전에 읽는다. 새 함정은 여기에 소절로 쓰고 `AGENTS.md` 색인에 한 줄을 더한다.

### Workspace split
- **orphan impl**: 타입을 다른 crate 로 옮기면 그 타입의 inherent impl 도 같이 옮겨야 함 (E0116). `impl Color { WHITE/BLACK }` 가 별도 파일에 있어서 마이그레이션 중 깨졌음.
- **unused-import warning**: `pub(crate) use mb_dom::html` 처럼 `#[cfg(test)]` 만 쓰는 경우 일반 빌드에서 경고. `#[cfg(test)] pub(crate) use ...` 로 분리.
- **`cargo build` vs `cargo build --tests`**: 일반 빌드만 통과하고 테스트 빌드에서 unresolved import 가 나는 케이스 있음. CI 전에 항상 `--tests` 로 한 번 더 확인.

### rquickjs
- closure 에서 `Ctx<'js>` + 다른 lifetime-bearing arg 를 같이 받으면 HRTB 통합 불가. 해결: **flat-hook 패턴** — 모든 Rust 콜백은 primitive (u32/String/bool/Vec) 만 받고 wrapper instance 는 JS bootstrap 이 `Object.defineProperty` 로 조립.
- `IntoJs` 가 plain tuple 미지원 — `convert::List<(...)>` wrapper 필요.

### cssparser 0.38 / selectors 0.43
- `Parser<'i, 't>` → `Parser<'i>`, `ParserInput` 제거 (`Parser::new(&str)` 직접). `ParseError`/`BasicParseError` 에서 lifetime 과 `location` 이 빠졌고, `UnexpectedToken`/`AtRuleInvalid` 는 payload 없는 unit variant → 우리 `css::ParseError.position` 은 basic 에러에서 0.
- `input.new_custom_error(e)` → `cssparser::ParseError::custom(e)`.
- selectors: `NonTSPseudoClass`/`PseudoElement` 의 `type Impl` 제거, `parse_non_ts_pseudo_class(&self, name: &str)` (location 인자 없음), `matches_selector` 는 element 를 by-value 로 받음 (`MatchingElement` 는 Copy).
- 둘은 버전이 묶여 있다 (selectors 가 cssparser 를 re-export 타입으로 노출) — cssparser 를 올리면 selectors 도 같이, selectors 를 올릴 땐 그 판이 요구하는 cssparser 가 우리 것과 같은지 본다(`Cargo.lock` 에 cssparser 가 둘이면 안 됨).
- selectors 0.43(5.5차 5d, 2026-12-06): cssparser 0.38 그대로라 selectors 만 올림, 코드 변경 0(`matches_compound_selector` 가 `pub` 이 된 것뿐). 버전은 루트 `[workspace.dependencies]` 한 줄(mb-style·mb-page 둘이 씀).

### taffy 0.15
- `AlignItems`/`AlignContent`/`JustifyContent` 가 enum → struct + 상수 (`AlignItems::FLEX_START`). `align_items`/`align_content`/`justify_content` 필드는 `Option` 아님 (미지정 = `NORMAL`).
- `min_size`/`max_size` 는 `Size<LengthPercentageAuto>` (`size` 는 여전히 `Dimension`).
- `compute_layout_with_measure` 콜백이 `(LayoutInput, NodeId, ctx, &Style) -> LayoutOutput` — leaf 는 `taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, measure)` 로 감싼다.

### cosmic-text 0.19
- **한 줄 안의 문단은 방향이 모두 같아야 한다** — 아니면 `ShapeLine::build` 의 `assert_eq!` 가 패닉한다(릴리스에서도). 문단을 나누는 글자(U+2029·U+0085·U+001C–1E)를 사이에 두고 라틴 글과 히브리 글이 한 글 노드에 있으면 난다. 글을 넘기는 곳은 모두 `font_system::one_paragraph` 를 지날 것 — 문단들의 방향이 다른(또는 모르는) 줄만, UTF-8 길이가 같고 줄을 나눌 수 있는 글자로 바꾸므로 글리프의 바이트 위치와 줄 끊는 자리는 그대로다(U+0085 는 빈칸 둘이라 글리프 하나가 글자 가운데서 시작할 수 있다). U+00AD 는 히브리 글자 뒤에서 줄을 못 끊는다(LB21a). 다른 패닉도 있다: U+202B U+202A 를 63번 겹친 글이 줄을 넘기면 `shape.rs:1537` 의 `expect("Level error")`(고치지 않음, `tests/e2e.rs` 의 `crashing_page`). 줄바꿈(CR·LF)은 cosmic-text 가 알아서 나눈다.
- **공유 글꼴은 `font_system::hold` 로 잡을 것** — `lock().ok()?` 는 쥔 채 패닉한 뒤로 늘 `None` 이라, 브라우저를 새로 만들어도 프로세스가 끝날 때까지 모든 글자가 7×7 시험 글꼴로 그려졌다(한글은 `?`).

### tiny-skia
- `Paint::default()` 의 `anti_alias = true` (docs 와 다름). 픽셀 핀 테스트가 partial coverage 로 깨지므로 `paint.anti_alias = false` 명시 필요.
- `gradient_transform` 은 `local → canvas` 방향.

### release 빌드의 proc-macro 를 strip 하지 말 것 (Xcode 27.2, 5.5차 3단계)
- **증상**: 깨끗한 대상 디렉터리에서 `cargo build --release` 가 `error[E0463]: can't find crate for \`rquickjs_macro\``(rquickjs 0.14 `lib.rs:129`)로 멈춘다. 파일(`target/…/deps/librquickjs_macro-*.dylib`)은 있다. 이미 빌드된 `target/release` 는 옛 dylib 을 다시 쓰므로 안 드러난다 — 새 클론·`cargo update`·툴체인 바꿈처럼 proc-macro 를 다시 만들 때만.
- **원인**: Cargo 의 release 기본값 `strip = "debuginfo"` 가 proc-macro dylib 에도 Xcode 의 `strip -S` 를 돌리는데, Xcode 27.2 의 결과물을 dyld 가 거절한다 — `dlopen` 하면 `mis-aligned LINKEDIT string pool`. rustc 는 이를 "크레이트를 못 찾음"(E0463)으로 보고한다. 2026-11-14 에 만든 같은 해시의 dylib(옛 Xcode)은 로드된다 — 그 파일로 바꿔 끼우면 빌드가 지나감(확인).
- **해결**: 루트 `Cargo.toml` 의 `[profile.release.build-override] strip = false` — proc-macro·빌드 스크립트만 strip 하지 않는다(배포하는 실행 파일은 여전히 strip; 실행 파일은 이 문제 없음 — 새로 만든 `mb-mcp` 가 `initialize` 에 답함). 지우려면 깨끗한 디렉터리에서 `cargo build --release` 가 지나는지 먼저 확인.

### image 의 그림 형식 = `mb-dom` 기능 목록 (WebP, 2026-12-19)

`decode_image` 가 읽는 래스터 형식은 `crates/mb-dom/Cargo.toml` 의 `image` 기능(`bmp`·`gif`·`jpeg`·`png`·`webp`)이 전부다 — 형식을 더하면 `net::RequestKind::default_accept` 의 그림 `Accept` 도 같이 본다(그림 CDN 이 그 목록으로 형식을 고른다; 못 읽는 AVIF 는 그래서 뺐다). WebP 디코더(`image-webp`)는 출력 말고도 그림 크기만 한 작업 버퍼를 잡는데(애니메이션 첫 프레임은 픽셀당 8바이트) `image` 의 512 MB 예산이 그걸 세지 않는다 — `decode_raster` 가 `WEBP_SCRATCH_BYTES_PER_PIXEL` 로 미리 떼어 둔다. 애니메이션 WebP·GIF 는 첫 프레임만 그린다.

### swash 색 글리프의 픽셀 (2026-12-22)
- `SwashContent::Color` 의 바이트는 **RGBA** 다(BGRA 로 읽어 페이지의 🍎 가 파랗게 나왔다). 알파는 두 가지: 그림 글리프(`sbix`·`CBDT`)는 PNG 그대로라 곱하지 않은 값, 층으로 그린 글리프(`COLR`)는 곱한 값. `raster::text::color_glyph_pixels` 가 둘 다 곱하지 않은 `Color` 로 준다.
