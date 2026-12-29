//! Run on an idle desktop with TRIMASEL_TEST_SENDINPUT=1 and --ignored.
//! This checks input order only. Run send_input_live separately for D7.
#![cfg(windows)]

#[path = "common/child.rs"]
mod child;
#[path = "common/edit.rs"]
mod edit;
#[path = "common/order.rs"]
mod order;

#[test]
#[ignore = "injects real keyboard input on Windows; requires TRIMASEL_TEST_SENDINPUT=1"]
fn text_follows_editing_keys_without_a_pause() {
    order::check_order(&edit::focused_edit());
}
