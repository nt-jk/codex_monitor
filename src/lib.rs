//! 읽기 전용 모니터의 기능을 모듈로 나누어 공개하는 라이브러리 진입점입니다.
//!
//! 처음 읽는 순서: main(실행 분기) → model(자료형) → client(조회) → selection(메모리 선택)
//! → backend(갱신 및 조회 상태) → history(대화 조회) → tui(화면/입력) 순서입니다.
//! usage·rollout은 사용량, storage·logging은 뷰어 파일을 담당합니다.
//! 세션 상태·계정 한도·대화는 서로 다른 작업 스레드와 연결에서 조회합니다.
//!
//! Rust 기초: `mod`는 모듈 선언, `pub`는 외부 공개, `use`는 이름 가져오기입니다.
//! `struct`는 여러 필드를 묶은 자료형, `enum`은 가능한 경우를 나열한 자료형이며
//! `impl` 안에는 그 자료형의 메서드를 정의합니다. `trait`는 구현해야 할 공통 동작입니다.
//! `Option<T>`는 Some(값)/None, `Result<T>`는 Ok(성공값)/Err(오류)를 표현합니다.
//! `?`는 성공값을 꺼내고 실패하면 현재 함수에서 오류를 즉시 반환합니다.
//! `&T`는 읽기용 빌림, `&mut T`는 수정 가능한 빌림이며 `mut`는 변수 변경 허용입니다.
//! `derive`는 Clone·JSON 변환 등의 구현을 자동 생성하고 `cfg`는 플랫폼/시험별 컴파일을 고릅니다.
//! `match`는 enum의 경우별로 처리하고, `if let`은 관심 있는 한 경우만 꺼내 처리합니다.
//! `|값| 식`은 이름 없이 전달하는 함수(클로저), `move`는 캡처한 값의 소유권 이전을 뜻합니다.
//! `Vec<T>`는 순서 있는 가변 길이 목록, `BTreeMap<K, V>`는 키로 값을 찾는 정렬된 맵입니다.
//! `pub(crate)`는 같은 크레이트(여기서는 라이브러리) 안에서만 사용할 수 있다는 뜻입니다.
//! 각 파일의 `//!`는 모듈 설명, 함수 앞 `///`는 문서 주석, `//`는 일반 주석입니다.

mod backend;
pub mod client;
mod history;
pub mod i18n;
pub mod logging;
pub mod model;
mod polling;
mod rollout;
pub mod selection;
pub mod storage;
mod tree;
pub mod tui;
pub mod usage;
pub mod web;
#[cfg(windows)]
mod windows;

mod activity;
