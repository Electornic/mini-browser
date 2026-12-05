# 함정 — 의존성 버전·크레이트

> 외부 크레이트 버전의 함정·워크스페이스 나누기. `AGENTS.md` 의 함정 절에서 **글자 그대로** 옮겼다(2026-12-06, 5.5차 2단계 — [compat-round5.5.md D4](../compat-round5.5.md#d4-agentsmd-줄이기)). 이 영역을 만지기 전에 읽는다. 새 함정은 여기에 소절로 쓰고 `AGENTS.md` 색인에 한 줄을 더한다.

### Workspace split
- **orphan impl**: 타입을 다른 crate 로 옮기면 그 타입의 inherent impl 도 같이 옮겨야 함 (E0116). `impl Color { WHITE/BLACK }` 가 별도 파일에 있어서 마이그레이션 중 깨졌음.
- **unused-import warning**: `pub(crate) use mb_dom::html` 처럼 `#[cfg(test)]` 만 쓰는 경우 일반 빌드에서 경고. `#[cfg(test)] pub(crate) use ...` 로 분리.
- **`cargo build` vs `cargo build --tests`**: 일반 빌드만 통과하고 테스트 빌드에서 unresolved import 가 나는 케이스 있음. CI 전에 항상 `--tests` 로 한 번 더 확인.

### rquickjs
- closure 에서 `Ctx<'js>` + 다른 lifetime-bearing arg 를 같이 받으면 HRTB 통합 불가. 해결: **flat-hook 패턴** — 모든 Rust 콜백은 primitive (u32/String/bool/Vec) 만 받고 wrapper instance 는 JS bootstrap 이 `Object.defineProperty` 로 조립.
- `IntoJs` 가 plain tuple 미지원 — `convert::List<(...)>` wrapper 필요.

### cssparser 0.38 / selectors 0.42
- `Parser<'i, 't>` → `Parser<'i>`, `ParserInput` 제거 (`Parser::new(&str)` 직접). `ParseError`/`BasicParseError` 에서 lifetime 과 `location` 이 빠졌고, `UnexpectedToken`/`AtRuleInvalid` 는 payload 없는 unit variant → 우리 `css::ParseError.position` 은 basic 에러에서 0.
- `input.new_custom_error(e)` → `cssparser::ParseError::custom(e)`.
- selectors: `NonTSPseudoClass`/`PseudoElement` 의 `type Impl` 제거, `parse_non_ts_pseudo_class(&self, name: &str)` (location 인자 없음), `matches_selector` 는 element 를 by-value 로 받음 (`MatchingElement` 는 Copy).
- 둘은 버전이 묶여 있다 (selectors 가 cssparser 를 re-export 타입으로 노출) — 항상 같이 올릴 것.

### taffy 0.15
- `AlignItems`/`AlignContent`/`JustifyContent` 가 enum → struct + 상수 (`AlignItems::FLEX_START`). `align_items`/`align_content`/`justify_content` 필드는 `Option` 아님 (미지정 = `NORMAL`).
- `min_size`/`max_size` 는 `Size<LengthPercentageAuto>` (`size` 는 여전히 `Dimension`).
- `compute_layout_with_measure` 콜백이 `(LayoutInput, NodeId, ctx, &Style) -> LayoutOutput` — leaf 는 `taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, measure)` 로 감싼다.

### tiny-skia
- `Paint::default()` 의 `anti_alias = true` (docs 와 다름). 픽셀 핀 테스트가 partial coverage 로 깨지므로 `paint.anti_alias = false` 명시 필요.
- `gradient_transform` 은 `local → canvas` 방향.
