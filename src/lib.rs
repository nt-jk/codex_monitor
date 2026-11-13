//! 읽기 전용 모니터의 기능을 모듈로 나누어 공개하는 라이브러리 진입점입니다.
//!
//! 처음 읽는 순서: main(실행 분기) → model(자료형) → client(조회) → selection(선택 저장)
//! → tui(화면/입력). usage·rollout은 사용량, storage·logging은 뷰어 파일을 담당합니다.
//!
//! Rust 기초: `mod`는 모듈 선언, `pub`는 외부 공개, `use`는 이름 가져오기입니다.
//! `struct`는 여러 필드를 묶은 자료형, `enum`은 가능한 경우를 나열한 자료형이며
//! `impl` 안에는 그 자료형의 메서드를 정의합니다. `trait`는 구현해야 할 공통 동작입니다.
//! `Option<T>`는 Some(값)/None, `Result<T>`는 Ok(성공값)/Err(오류)를 표현합니다.
//! `?`는 성공값을 꺼내고 실패하면 현재 함수에서 오류를 즉시 반환합니다.
//! `&T`는 읽기용 빌림, `&mut T`는 수정 가능한 빌림이며 `mut`는 변수 변경 허용입니다.
//! `derive`는 Clone·JSON 변환 등의 구현을 자동 생성하고 `cfg`는 플랫폼/시험별 컴파일을 고릅니다.
//! 각 파일의 `//!`는 모듈 설명, 함수 앞 `///`는 문서 주석, `//`는 일반 주석입니다.

pub mod client;
mod history;
pub mod i18n;
pub mod logging;
pub mod model;
mod rollout;
pub mod selection;
pub mod storage;
pub mod tui;
pub mod usage;
#[cfg(windows)]
mod windows;
