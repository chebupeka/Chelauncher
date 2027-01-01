use crate::AppState;
use chelauncher_platform::transfers::TransferView;
use tauri::State;

#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri injects State by value"
)]
pub(crate) fn transfer_center(
    state: State<'_, AppState>,
    id: Option<u64>,
    paused: Option<bool>,
    limit_kib: Option<u32>,
) -> TransferView {
    let queue = state.server_downloads.center();
    if paused.is_some() || limit_kib.is_some() {
        queue.configure(id, paused, limit_kib);
    }
    queue.snapshot()
}
