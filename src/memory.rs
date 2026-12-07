use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Releases unused physical memory pages back to Windows so Svara stays
/// in the kilobytes/low-megabyte working set range while idling in the tray.
pub fn trim_working_set() {
    unsafe {
        K32EmptyWorkingSet(GetCurrentProcess());
    }
}
