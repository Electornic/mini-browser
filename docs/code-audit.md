# 코드 전수 점검 기준

> 상태: **기준만 정함(2026-12-26)**. 점검은 아직 안 했다. 지난 전수 정비는 [5.5차](compat-round5.5.md)(2026-12-06).

저장소 전체의 구조와 안전을 한 번에 훑을 때 쓰는 기준이다. PR 하나를 볼 때는 [PR 리뷰 지침](pr-review.md)을 쓴다.

## 언제

달력이 아니라 신호로 정한다. 큰 변경 묶음이 끝났을 때, 또는 작은 고침이 자꾸 여러 파일로 번지거나 같은 버그가 되풀이될 때 한다. 묶음 도중에는 하지 않는다. 훑은 코드가 곧 바뀌면 다시 봐야 한다.

**결정(2026-12-26, 사용자)** — 이번 순서:

1. 내용에 맞춘 폭(#82)
2. 페이지 안 링크(`#anchor`)로 굴러가기, 주소창에 `https` 붙이기
3. 탭 3–6단계([tabs.md](tabs.md#9-단계와-맥북에서-잴-것))
4. 전수 점검
5. 점검에서 고른 것 고치기
6. `README.md` 와 [spa-roadmap.md](spa-roadmap.md) 를 지금 코드에 맞추기

## 기준

| # | 묻는 것 | 찾는 법 |
|---|---|---|
| 1 | 파일·모듈 하나가 한 가지 일을 하는가 | 함께 바뀌는 것끼리 묶였는지 본다. 서로 상관없는 까닭으로 고쳐지는 파일이 나눌 후보다 |
| 2 | 같은 버그가 여러 곳에서 되풀이되는가 | `fix` 커밋이 몰리는 파일([명령](#고침이-번진-정도)), [`gotchas/`](gotchas) 에서 같은 까닭으로 쌓인 함정. 되풀이되면 구조를 손볼 신호다 |
| 3 | 작은 고침에 파일을 여러 개 건드리는가 | `fix` 커밋마다 바뀐 제품 파일 수([명령](#고침이-번진-정도)) |
| 4 | 이상한 페이지 하나에 브라우저가 죽을 수 있는가 | `unwrap`·`expect`·`panic!`·인덱싱·`unsafe`. 잣대는 `AGENTS.md` 의 Robustness Rules |
| 5 | 자주 도는 길에서 헛일을 하는가 | 스타일·레이아웃·그리기·프레임 루프의 복사와 다시 계산. 의심되면 `MB_PROFILE=1` 이나 `restyle_bench` 로 잰다. 재지 않은 것은 "추정"이라고 적는다 |
| 6 | 안 쓰는 코드, 테스트 없는 위험한 곳이 있는가 | 크레이트 밖에서 안 부르는 `pub`(컴파일러가 안 알려 준다), 4번에 걸렸는데 테스트가 안 지나는 곳 |
| 7 | Rust 를 제대로 쓰는가 | 아래 |

7번은 소유권과 타입이 실수를 막게 두었는지를 본다. 이것을 피해 가면 Rust 로 짜는 까닭이 줄어든다.

- **소유권**: 빌림 검사를 피하려고 `clone` 하거나 `Rc<RefCell<…>>`·`thread_local!` 로 미룬 곳. 정말 필요한가, 빌려 쓰거나 인자로 넘길 수 있는가.
- **실행 중 빌림**: `borrow_mut()` 을 쥔 채 페이지 스크립트나 다른 `borrow` 로 들어가는 길이 있는가. 있으면 패닉한다.
- **`unsafe`**: 자리마다 왜 필요하고 왜 안전한지 `SAFETY:` 로 적혔는가, 그 말이 지금도 맞는가, 없앨 수 있는가.
- **타입**: 잘못된 상태를 실행 중에 검사하는 대신 `enum`·newtype·`Result` 로 아예 못 만들 수 있는가.

## 문제로 치지 않는 것

- 길기만 한 파일. 같이 바뀌는 코드가 한데 있으면 그대로 둔다.
- 테스트 코드의 `unwrap`·`expect`·`clone`.
- 왜 늘 참인지 적힌 `expect`, 값싼 `clone`(`Rc`·`Arc`·작은 값), 스크립트 콜백이 요구하는 `Rc<RefCell<…>>`.
- 문서에 한계로 적어 둔 것, 취향.
- 개수 자체. 아래 값은 볼 곳을 찾는 데 쓰고 목표로 삼지 않는다.

## 결과 정리

먼저 읽고 정리만 한다. 코드는 고치지 않는다. 고칠 만한 것만 추려 **추천 순서**로 적고, 하나마다 자리(파일과 함수), 무엇이 문제인지, 그냥 두면 생기는 일, 고치는 크기(S·M·L)를 단다. 무엇을 고칠지는 사용자가 고르고, 고른 것마다 PR 을 따로 낸다. 구조만 바꾸는 PR 에는 동작 변화를 섞지 않는다.

끝나면 아래 표에 열을 더해 지난번과 견준다.

## 지금 값

`574a141`(2026-12-26)에서 셌다. **테스트를 뺀 제품 코드**(`crates/*/src`)만이다. 테스트 파일, 파일 안의 `#[cfg(test)]` 항목, 통째로 주석인 줄은 뺐다. 안쪽에 들여 쓴 `#[cfg(test)]` 11곳은 남아 있다. 글자로 센 것이라 어림이고, 한 줄에 둘이 있으면 둘로 센다.

표의 개수는 Rust 만이다. `include_str!` 로 들어가는 내장 JS(`mb-page/src/js/boot/*.js`)도 제품 코드라 점검 대상이고, `fix` 커밋을 셀 때는 넣었다.

| 무엇 | `574a141` | 메모 |
|---|---:|---|
| Rust 파일 | 217 | |
| Rust 줄(빈 줄 포함) | 79,123 | |
| 내장 JS | 41개 파일, 11,903줄 | 주석과 빈 줄 포함 |
| `unsafe` 줄 | 12 | 파일 5개: `mb-dom` `resource.rs`, `mb-page` `js/{canvas,modules,survey_hooks}.rs`, `mb-render` `font_system.rs` |
| `.unwrap()` | 3 | `eval.rs` 1, `display_list.rs` 2 |
| `.expect(` | 67 | `mb-page` 43 |
| `panic!`·`unreachable!`·`todo!`·`unimplemented!` | 3 | |
| `.clone()` | 878 | `mb-page` 488. 가장 많은 파일은 `js/element.rs` 83 |
| `RefCell<` | 108 | 그중 `Rc<RefCell<` 67(`mb-page` 63) |
| `.borrow_mut()` | 235 | `try_borrow` 는 0 |
| `thread_local!` | 22 | `mb-render` 16 |
| `fix` 커밋 하나가 바꾼 제품 파일 | 가운데값 4 | 5.5차 뒤 41개 중 14개가 6개 이상 |

`unsafe` 를 막는 lint 설정은 없다.

### 세는 명령

저장소 맨 위에서 `bash` 로 돌린다.

```sh
prod() {
  git ls-files 'crates/*/src/*.rs' | grep -vE '/tests/|tests\.rs$' | while read -r f; do
    awk -v f="$f" '
      skip { if (/^(}|\];|\);)/) skip = 0; next }
      /^#\[cfg\(test\)\]/ { gate = 1; next }
      gate && /^(#\[|[ \t]*\/\/)/ { next }
      gate { gate = 0; if (!/[;}][ \t]*(\/\/.*)?$/) skip = 1; next }
      /^[ \t]*\/\// { next }
      { print f ":" FNR ":" $0 }' "$f"
  done
}
count() { prod | grep -oE "$1" | wc -l; }

prod | cut -d: -f1 | sort -u | wc -l
prod | wc -l
git ls-files 'crates/*/src/*.js' | xargs cat | wc -l
count '\bunsafe\b'
count '\.unwrap\(\)'
count '\.expect\('
count '\b(panic|unreachable|todo|unimplemented)!\('
count '\.clone\(\)'
count 'RefCell<'
count 'Rc<RefCell<'
count '\.borrow_mut\(\)'
count '\bthread_local!'
```

자리를 보려면 `prod | grep -E '\.expect\('` 처럼, 크레이트 하나만 세려면 `prod | grep '^crates/mb-page/' | grep -oE '\.clone\(\)' | wc -l` 처럼 쓴다. 더 정확한 목록은 컴파일러가 준다. 인덱싱은 이쪽으로만 셀 수 있다. 이 저장소에서는 아직 안 돌려 봤다.

```sh
cargo clippy --workspace --lib --bins -- -W clippy::unwrap_used -W clippy::expect_used \
  -W clippy::panic -W clippy::indexing_slicing -W clippy::undocumented_unsafe_blocks
```

### 고침이 번진 정도

앞 커밋은 마지막으로 끝난 전수 점검(지금은 5.5차의 `af8abde`)이고, 뒤 커밋은 값을 세는 코드다. 다음 점검에서는 앞을 그대로 두고 뒤만 그때의 커밋으로 바꾼다. 앞은 그 점검이 끝난 뒤에 옮긴다. 첫 목록은 고침이 몰린 파일, 둘째는 고침마다 바꾼 제품 파일 수다.

```sh
git log --format='@%h %s' --name-only af8abde..574a141 -- 'crates/*/src/*.rs' 'crates/*/src/*.js' |
  awk '/^@/ { on = /^@[0-9a-f]+ fix/; h = $0; next }
       on && NF && !/\/tests\/|tests\.rs$/ { print h "\t" $0 }' > /tmp/fixes.tsv
cut -f2 /tmp/fixes.tsv | sort | uniq -c | sort -rn | head
cut -f1 /tmp/fixes.tsv | sort | uniq -c | sort -rn
```

이번에 고침이 가장 몰린 곳은 `mb-render` 의 `layout/inline.rs`(8), `layout/mod.rs`(7), `mb-page` 의 `state/mod.rs`(7)다.
