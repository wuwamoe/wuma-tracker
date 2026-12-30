//! This process's own CPU time, memory and handle count, for `metrics.rs`.

use std::mem;

use winapi::shared::minwindef::FILETIME;
use winapi::um::processthreadsapi::{GetCurrentProcess, GetProcessHandleCount, GetProcessTimes};
use winapi::um::psapi::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};

use crate::metrics::ProcessSample;

fn filetime_100ns(t: &FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

/// `None` if any of the three calls fails.
pub(crate) fn sample() -> Option<ProcessSample> {
    // SAFETY: the pseudo handle from GetCurrentProcess needs no close, and
    // every out pointer is a live local of the type and size the call expects.
    unsafe {
        let process = GetCurrentProcess();

        let mut creation: FILETIME = mem::zeroed();
        let mut exit: FILETIME = mem::zeroed();
        let mut kernel: FILETIME = mem::zeroed();
        let mut user: FILETIME = mem::zeroed();
        if GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) == 0 {
            return None;
        }

        let mut memory: PROCESS_MEMORY_COUNTERS_EX = mem::zeroed();
        let size = mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        memory.cb = size;
        if GetProcessMemoryInfo(process, &mut memory as *mut _ as *mut _, size) == 0 {
            return None;
        }

        let mut handles: u32 = 0;
        if GetProcessHandleCount(process, &mut handles) == 0 {
            return None;
        }

        Some(ProcessSample {
            cpu_100ns: filetime_100ns(&kernel).saturating_add(filetime_100ns(&user)),
            working_set: memory.WorkingSetSize as u64,
            private_bytes: memory.PrivateUsage as u64,
            handles,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filetime_joins_high_and_low() {
        let t = FILETIME {
            dwLowDateTime: 5,
            dwHighDateTime: 2,
        };
        assert_eq!(filetime_100ns(&t), (2 << 32) + 5);
    }

    /// Reads the test process itself; CPU time only ever grows.
    #[test]
    fn sample_reads_this_process() {
        let first = sample().expect("process counters");
        assert!(first.working_set > 0);
        assert!(first.private_bytes > 0);
        assert!(first.handles > 0);
        let second = sample().expect("process counters");
        assert!(second.cpu_100ns >= first.cpu_100ns);
    }
}
