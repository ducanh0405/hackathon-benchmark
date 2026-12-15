#[derive(Clone, Copy)]
pub(crate) struct RustLaneResources {
    pub n_workers: usize,
    pub affinity: Option<u64>,
}

impl RustLaneResources {
    pub fn unpinned(n_workers: usize) -> Self {
        Self {
            n_workers,
            affinity: None,
        }
    }

    pub fn pin(self) {
        pin_current_thread(self.affinity);
    }

    #[cfg(windows)]
    pub fn thread_pool(self) -> Option<rayon::ThreadPool> {
        let mask = self.affinity?;
        match rayon::ThreadPoolBuilder::new()
            .num_threads(self.n_workers)
            .start_handler(move |_| pin_current_thread(Some(mask)))
            .build()
        {
            Ok(pool) => Some(pool),
            Err(error) => {
                eprintln!("Hybrid Rust worker pool affinity unavailable: {error}");
                None
            }
        }
    }
}

pub(super) fn pin_current_thread(mask: Option<u64>) {
    #[cfg(windows)]
    if let Some(mask) = mask {
        windows::set_thread_affinity(mask);
    }
    #[cfg(not(windows))]
    let _ = mask;
}

#[cfg(windows)]
pub(super) use windows::ThreadAffinityGuard;

pub(super) fn available_mask() -> u64 {
    #[cfg(windows)]
    if let Some(mask) = windows::process_mask() {
        return mask;
    }
    u64::MAX
}

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, GetProcessAffinityMask, SetThreadAffinityMask,
    };

    pub fn process_mask() -> Option<u64> {
        let mut allowed = 0;
        let mut system = 0;
        // The pseudo-handle is valid for this process, and both output masks are writable.
        let ok = unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut allowed, &mut system) };
        (ok != 0 && allowed != 0).then_some(allowed as u64)
    }

    pub fn set_thread_affinity(mask: u64) -> Option<usize> {
        // The planner chooses nonzero bits from the process mask.
        let previous = unsafe { SetThreadAffinityMask(GetCurrentThread(), mask as usize) };
        if previous == 0 {
            eprintln!(
                "Hybrid Rust thread affinity {mask:#x} unavailable: {}",
                std::io::Error::last_os_error()
            );
        }
        (previous != 0).then_some(previous)
    }

    pub struct ThreadAffinityGuard(Option<usize>);

    impl ThreadAffinityGuard {
        pub fn pin(mask: u64) -> Self {
            Self(set_thread_affinity(mask))
        }
    }

    impl Drop for ThreadAffinityGuard {
        fn drop(&mut self) {
            if let Some(previous) = self.0 {
                // The guard is used on the calling coordinator thread.
                unsafe { SetThreadAffinityMask(GetCurrentThread(), previous) };
            }
        }
    }
}
