use super::picker::{PickerAction, PickerState, MAX_SAVED_GAMES};
use uqm_engine::save::slots::SlotPreview;

fn empty() -> [SlotPreview; MAX_SAVED_GAMES] {
    std::array::from_fn(|_| SlotPreview::Empty)
}

#[test]
fn independent_pickers_use_prepared_summaries_and_remember_only_the_supplied_slot() {
    let mut summaries = empty();
    summaries[7] = SlotPreview::Occupied(Box::new(uqm_save::Summary {
        year_index: 2155,
        ..Default::default()
    }));
    summaries[12] = SlotPreview::Unreadable;
    let mut loading = PickerState::new(summaries, false, 7);
    let saving = PickerState::new(empty(), true, 12);
    assert_eq!(loading.action(false, false, true), PickerAction::Select);
    assert_eq!(saving.action(false, false, true), PickerAction::Select);
    assert_eq!(loading.slot, 7);
    loading.navigate(false, true, false, false);
    assert_eq!(loading.slot, 12);
    assert_eq!(loading.action(false, false, true), PickerAction::EmptySlot);
    assert_eq!(saving.slot, 12);
    assert!(!loading.success);
    assert!(!saving.success);
}

#[test]
fn prepared_picker_preserves_cancel_abort_and_current_page_priority() {
    let mut state = PickerState::new(empty(), false, 49);
    assert_eq!(state.action(true, true, true), PickerAction::Abort);
    assert_eq!(state.action(false, true, true), PickerAction::Cancel);
    assert!(!state.navigate(false, false, false, false));
    assert!(state.navigate(false, true, true, true));
    assert_eq!(state.slot, 0);
    assert!(state.navigate(true, false, false, false));
    assert_eq!(state.slot, 49);
}
