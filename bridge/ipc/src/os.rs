//! OS primitives: named shared memory, cross-process wake-up, process liveness.
//!
//! - Windows: `Local\` file mappings + named auto-reset events.
//! - Linux: POSIX shm + futex on the shared sequence word.
//! - macOS / other unix: POSIX shm + spin / short-sleep polling.

use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

// ======================================================================== Windows

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, INVALID_HANDLE_VALUE,
        WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
        MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, GetCurrentThread, GetExitCodeProcess, OpenEventW, OpenProcess, SetEvent,
        SetThreadPriority, WaitForSingleObject, EVENT_MODIFY_STATE,
        PROCESS_QUERY_LIMITED_INFORMATION, SYNCHRONIZATION_SYNCHRONIZE,
        THREAD_PRIORITY_TIME_CRITICAL,
    };

    fn wide(name: &str) -> Vec<u16> {
        format!("Local\\{name}").encode_utf16().chain(Some(0)).collect()
    }

    pub struct Shm {
        handle: HANDLE,
        ptr: *mut u8,
        len: usize,
    }

    impl Shm {
        /// Create or open; returns `true` when this call created the segment (zero filled).
        pub fn create(name: &str, len: usize) -> io::Result<(Shm, bool)> {
            let w = wide(name);
            unsafe {
                let h = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    std::ptr::null(),
                    PAGE_READWRITE,
                    (len as u64 >> 32) as u32,
                    len as u32,
                    w.as_ptr(),
                );
                if h.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let created = GetLastError() != ERROR_ALREADY_EXISTS;
                Self::map(h, len).map(|s| (s, created))
            }
        }

        pub fn open(name: &str, len: usize) -> io::Result<Shm> {
            let w = wide(name);
            unsafe {
                let h = OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, w.as_ptr());
                if h.is_null() {
                    return Err(io::Error::last_os_error());
                }
                Self::map(h, len)
            }
        }

        unsafe fn map(h: HANDLE, len: usize) -> io::Result<Shm> {
            let view = MapViewOfFile(h, FILE_MAP_ALL_ACCESS, 0, 0, len);
            if view.Value.is_null() {
                let e = io::Error::last_os_error();
                CloseHandle(h);
                return Err(e);
            }
            Ok(Shm { handle: h, ptr: view.Value as *mut u8, len })
        }

        /// Named mappings vanish with their last handle: nothing to unlink.
        pub fn unlink_on_drop(&mut self, _name: &str) {}

        pub fn ptr(&self) -> *mut u8 {
            self.ptr
        }
        pub fn len(&self) -> usize {
            self.len
        }
    }

    impl Drop for Shm {
        fn drop(&mut self) {
            unsafe {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.ptr as _ });
                CloseHandle(self.handle);
            }
        }
    }

    pub struct Signal {
        handle: HANDLE,
    }

    impl Signal {
        pub fn create(name: &str) -> io::Result<Signal> {
            let w = wide(name);
            let h = unsafe { CreateEventW(std::ptr::null(), 0, 0, w.as_ptr()) };
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(Signal { handle: h })
        }

        pub fn open(name: &str) -> io::Result<Signal> {
            let w = wide(name);
            let h = unsafe {
                OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE, 0, w.as_ptr())
            };
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            Ok(Signal { handle: h })
        }

        pub fn notify(&self, _word: &AtomicU32) {
            unsafe {
                SetEvent(self.handle);
            }
        }

        /// Waits while `word == current`; `true` when it changed before the timeout.
        pub fn wait_while_eq(&self, word: &AtomicU32, current: u32, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            if spin_while_eq(word, current) {
                return true;
            }
            loop {
                if word.load(Ordering::Acquire) != current {
                    return true;
                }
                let now = Instant::now();
                if now >= deadline {
                    return false;
                }
                let ms = (deadline - now).as_micros().div_ceil(1000).max(1) as u32;
                let r = unsafe { WaitForSingleObject(self.handle, ms) };
                if r != WAIT_OBJECT_0 && word.load(Ordering::Acquire) == current {
                    // timeout (or failure): one last check against the deadline
                    if Instant::now() >= deadline {
                        return false;
                    }
                }
            }
        }
    }

    impl Drop for Signal {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }

    const STILL_ACTIVE: u32 = 259;

    pub fn process_alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        if pid == std::process::id() {
            return true;
        }
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                // access denied means it exists (other user / elevated)
                return GetLastError() == windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;
            }
            let mut code = 0u32;
            let ok = GetExitCodeProcess(h, &mut code) != 0;
            CloseHandle(h);
            !ok || code == STILL_ACTIVE
        }
    }

    pub fn boost_current_thread() {
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        }
    }
}

// ======================================================================== unix

#[cfg(unix)]
mod imp {
    use super::*;
    use std::ffi::CString;

    fn cname(name: &str) -> CString {
        CString::new(format!("/{name}")).expect("shm name without NUL")
    }

    pub struct Shm {
        ptr: *mut u8,
        len: usize,
        unlink: Option<CString>,
    }

    impl Shm {
        pub fn create(name: &str, len: usize) -> io::Result<(Shm, bool)> {
            let n = cname(name);
            unsafe {
                let mut created = true;
                let mut fd = libc::shm_open(n.as_ptr(), libc::O_RDWR | libc::O_CREAT | libc::O_EXCL, 0o600);
                if fd < 0 {
                    created = false;
                    fd = libc::shm_open(n.as_ptr(), libc::O_RDWR, 0o600);
                }
                if fd < 0 {
                    return Err(io::Error::last_os_error());
                }
                let mut st: libc::stat = std::mem::zeroed();
                if libc::fstat(fd, &mut st) == 0 && (st.st_size as usize) < len {
                    if libc::ftruncate(fd, len as libc::off_t) != 0 {
                        let e = io::Error::last_os_error();
                        libc::close(fd);
                        return Err(e);
                    }
                }
                Self::map(fd, len).map(|s| (s, created))
            }
        }

        pub fn open(name: &str, len: usize) -> io::Result<Shm> {
            let n = cname(name);
            unsafe {
                let fd = libc::shm_open(n.as_ptr(), libc::O_RDWR, 0o600);
                if fd < 0 {
                    return Err(io::Error::last_os_error());
                }
                let mut st: libc::stat = std::mem::zeroed();
                if libc::fstat(fd, &mut st) != 0 || (st.st_size as usize) < len {
                    libc::close(fd);
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "shm segment too small"));
                }
                Self::map(fd, len)
            }
        }

        unsafe fn map(fd: libc::c_int, len: usize) -> io::Result<Shm> {
            let p = libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            );
            libc::close(fd);
            if p == libc::MAP_FAILED {
                return Err(io::Error::last_os_error());
            }
            Ok(Shm { ptr: p as *mut u8, len, unlink: None })
        }

        pub fn unlink_on_drop(&mut self, name: &str) {
            self.unlink = Some(cname(name));
        }

        pub fn ptr(&self) -> *mut u8 {
            self.ptr
        }
        pub fn len(&self) -> usize {
            self.len
        }
    }

    impl Drop for Shm {
        fn drop(&mut self) {
            unsafe {
                libc::munmap(self.ptr as *mut libc::c_void, self.len);
                if let Some(n) = &self.unlink {
                    libc::shm_unlink(n.as_ptr());
                }
            }
        }
    }

    /// No kernel object: Linux waits with a futex on the shared word, other unix poll it.
    pub struct Signal;

    impl Signal {
        pub fn create(_name: &str) -> io::Result<Signal> {
            Ok(Signal)
        }
        pub fn open(_name: &str) -> io::Result<Signal> {
            Ok(Signal)
        }

        #[cfg(target_os = "linux")]
        pub fn notify(&self, word: &AtomicU32) {
            unsafe {
                libc::syscall(libc::SYS_futex, word.as_ptr(), libc::FUTEX_WAKE, i32::MAX, 0, 0, 0);
            }
        }

        #[cfg(not(target_os = "linux"))]
        pub fn notify(&self, _word: &AtomicU32) {}

        pub fn wait_while_eq(&self, word: &AtomicU32, current: u32, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            if spin_while_eq(word, current) {
                return true;
            }
            loop {
                if word.load(Ordering::Acquire) != current {
                    return true;
                }
                let now = Instant::now();
                if now >= deadline {
                    return false;
                }
                let left = deadline - now;
                #[cfg(target_os = "linux")]
                unsafe {
                    let ts = libc::timespec {
                        tv_sec: left.as_secs() as libc::time_t,
                        tv_nsec: left.subsec_nanos() as libc::c_long,
                    };
                    libc::syscall(
                        libc::SYS_futex,
                        word.as_ptr(),
                        libc::FUTEX_WAIT,
                        current,
                        &ts as *const libc::timespec,
                        0,
                        0,
                    );
                }
                #[cfg(not(target_os = "linux"))]
                std::thread::sleep(left.min(Duration::from_micros(50)));
            }
        }
    }

    pub fn process_alive(pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        unsafe {
            libc::kill(pid as libc::pid_t, 0) == 0
                || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
        }
    }

    pub fn boost_current_thread() {}
}

/// Short busy-wait: a fast app answers within a few µs, cheaper than a kernel round trip.
fn spin_while_eq(word: &AtomicU32, current: u32) -> bool {
    for _ in 0..2000 {
        if word.load(Ordering::Acquire) != current {
            return true;
        }
        std::hint::spin_loop();
    }
    false
}

pub use imp::{boost_current_thread, process_alive, Shm, Signal};

// SAFETY: the mapping is plain memory shared by design; synchronisation is the protocol's job.
unsafe impl Send for Shm {}
unsafe impl Sync for Shm {}
unsafe impl Send for Signal {}
unsafe impl Sync for Signal {}
