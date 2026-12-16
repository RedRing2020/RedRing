use std::time::Instant;

use winit::event_loop::ControlFlow;

use super::{MINIMIZED_CHECK_INTERVAL, next_wait};

#[test]
fn file_work_is_checked_again_at_intervals_only_while_minimized() {
    let now = Instant::now();

    assert_eq!(
        next_wait(true, true, now),
        ControlFlow::WaitUntil(now + MINIMIZED_CHECK_INTERVAL)
    );
    // 残っている操作がなければ、最小化している間は止まって待つ
    assert_eq!(next_wait(true, false, now), ControlFlow::Wait);
    // 最小化していなければ、描き直しのたびに確かめる
    assert_eq!(next_wait(false, true, now), ControlFlow::Wait);
    assert_eq!(next_wait(false, false, now), ControlFlow::Wait);
}
