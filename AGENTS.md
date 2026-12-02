# poplar-watch

윈도우 바탕화면에 놓고 쓰는 경량 CPU, RAM, 네트워크 사용량 시스템 모니터.
가벼움이 이 프로젝트의 핵심이다. 메모리와 CPU 비용은 추측하지 않고 측정한다.

## 구조

| 크레이트 | 맡는 일 |
| --- | --- |
| `crates/poplar-core` | 규칙과 계산. 운영체제를 모른다 |
| `crates/poplar-win32` | Win32 호출과 `unsafe` 전부 |
| `crates/poplar-watch` | 실행 파일 |

의존은 `poplar-watch` → `poplar-win32` → `poplar-core` 방향으로만 흐른다.

## 코드 컨벤션

- Rust 코드를 쓰거나 검토하기 전에 `rust-anti-slop` 스킬을 불러와 따른다.
- `unsafe`와 Win32 호출은 `poplar-win32`에만 둔다.
- 문단 단위로 빈 줄을 넣는다.
- 린트를 완화하지 않는다. 예외는 `#[expect(lint, reason = "...")]`로만 둔다.
- 커밋은 영어 Conventional Commits, 제목 72자 이내. 요청받았을 때만 커밋한다.
