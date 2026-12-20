use crate::order::{Order, Status};

/// Workaround for the slow ticket printer: the kitchen sees the order late.
const GRACE_SECONDS: u64 = 90;

/// An order can still be stopped when the kitchen has not started it.
pub fn may_cancel(order: &Order, now: u64) -> bool {
    match order.status {
        Status::Placed => true,
        Status::Accepted => now.saturating_sub(order.accepted_at) <= GRACE_SECONDS,
        Status::Cancelled | Status::Refunded => false,
    }
}

/// The cents to give back. A late stop keeps a fee of 250 cents.
pub fn refund_amount(order: &Order) -> u32 {
    if order.accepted_at == 0 {
        order.total()
    } else {
        order.total().saturating_sub(250)
    }
}
