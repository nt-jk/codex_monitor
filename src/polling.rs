//! 한 번에 하나의 조회를 실행하고 처리 중 갱신 요청을 다음 한 건으로 합칩니다.
use std::time::{Duration, Instant};

pub(crate) struct Schedule {
    busy: bool,
    pending: bool,
    next: Instant,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            busy: false,
            pending: true,
            next: Instant::now(),
        }
    }
}

impl Schedule {
    /// 진행 중 요청과 별도로 다음 갱신 한 건을 예약합니다.
    pub(crate) fn request(&mut self) {
        self.pending = true;
    }
    /// 현재 요청이 없고 예약 또는 주기가 도래했는지 확인합니다.
    pub(crate) fn ready(&self, now: Instant) -> bool {
        !self.busy && (self.pending || now >= self.next)
    }
    /// 실제 전송 시 예약을 소비하며 중복 전송을 막습니다.
    pub(crate) fn start(&mut self) {
        self.busy = true;
        self.pending = false;
    }
    /// 완료는 처리 중 새로 들어온 예약을 지우지 않습니다.
    pub(crate) fn complete(&mut self, now: Instant, interval: Duration) {
        self.busy = false;
        self.next = now + interval;
    }
    pub(crate) fn busy(&self) -> bool {
        self.busy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_during_slow_poll_is_coalesced_and_runs_before_interval() {
        let now = Instant::now();
        for interval in [Duration::from_secs(5), Duration::from_secs(60)] {
            let mut schedule = Schedule::default();
            assert!(schedule.ready(now));
            schedule.start();
            schedule.request();
            schedule.request();
            assert!(!schedule.ready(now + interval));
            schedule.complete(now, interval);
            assert!(schedule.ready(now));
            schedule.start();
            schedule.complete(now, interval);
            assert!(!schedule.ready(now));
            assert!(schedule.ready(now + interval));
        }
    }
}
