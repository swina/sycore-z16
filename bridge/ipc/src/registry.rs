//! Process-wide list of the apps that accept a bridge connection.

use crate::layout::{self, slot_state, Registry as RegistryLayout, MAGIC, MAX_SLOTS, PROTOCOL_VERSION};
use crate::os::{process_alive, Shm};
use std::io;
use std::sync::atomic::Ordering;

/// A registered app, as seen by the plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEntry {
    pub slot: usize,
    pub pid: u32,
    pub generation: u32,
    pub num_outputs: u32,
    pub app_id: String,
    pub display_name: String,
}

pub struct Registry {
    shm: Shm,
}

impl Registry {
    /// Create-or-open the registry segment (all zero = empty).
    pub fn open() -> io::Result<Registry> {
        let (shm, _) = Shm::create(&layout::registry_name(), std::mem::size_of::<RegistryLayout>())?;
        let reg = Registry { shm };
        let h = &reg.layout().header;
        match h.magic.compare_exchange(0, MAGIC, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => h.version.store(PROTOCOL_VERSION, Ordering::Release),
            Err(m) if m == MAGIC => {}
            Err(_) => {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "bridge registry: bad magic"))
            }
        }
        Ok(reg)
    }

    fn layout(&self) -> &RegistryLayout {
        // SAFETY: mapped with exactly this size; every field is atomic.
        unsafe { &*(self.shm.ptr() as *const RegistryLayout) }
    }

    /// Frees READY / CLAIMING slots whose process is gone.
    pub fn reap_dead(&self) {
        for s in &self.layout().slots {
            let st = s.state.load(Ordering::Acquire);
            if st == slot_state::FREE {
                continue;
            }
            let pid = s.pid.load(Ordering::Acquire);
            if pid != 0 && !process_alive(pid) {
                let _ = s.state.compare_exchange(st, slot_state::FREE, Ordering::AcqRel, Ordering::Relaxed);
            }
        }
    }

    /// Reserves a slot (state CLAIMING). Publish it with [`Registry::publish`] once the channel
    /// segment exists.
    pub fn claim(&self, app_id: &str, display_name: &str, num_outputs: u32) -> io::Result<(usize, u32)> {
        self.reap_dead();
        let reg = self.layout();
        for (i, s) in reg.slots.iter().enumerate() {
            if s
                .state
                .compare_exchange(slot_state::FREE, slot_state::CLAIMING, Ordering::AcqRel, Ordering::Relaxed)
                .is_ok()
            {
                s.pid.store(std::process::id(), Ordering::Release);
                let gen = reg.header.next_generation.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
                s.generation.store(gen, Ordering::Relaxed);
                s.num_outputs.store(num_outputs, Ordering::Relaxed);
                layout::pack_name(app_id, &s.app_id);
                layout::pack_name(display_name, &s.display_name);
                return Ok((i, gen));
            }
        }
        Err(io::Error::new(io::ErrorKind::Other, "bridge registry full"))
    }

    pub fn publish(&self, slot: usize) {
        self.layout().slots[slot].state.store(slot_state::READY, Ordering::Release);
    }

    pub fn release(&self, slot: usize, generation: u32) {
        let s = &self.layout().slots[slot];
        if s.generation.load(Ordering::Acquire) == generation && s.pid.load(Ordering::Acquire) == std::process::id() {
            s.state.store(slot_state::FREE, Ordering::Release);
        }
    }

    /// READY apps whose process is alive.
    pub fn list(&self) -> Vec<AppEntry> {
        let mut out = Vec::new();
        for (i, s) in self.layout().slots.iter().enumerate().take(MAX_SLOTS) {
            if s.state.load(Ordering::Acquire) != slot_state::READY {
                continue;
            }
            let gen = s.generation.load(Ordering::Acquire);
            let e = AppEntry {
                slot: i,
                pid: s.pid.load(Ordering::Acquire),
                generation: gen,
                num_outputs: s.num_outputs.load(Ordering::Relaxed),
                app_id: layout::unpack_name(&s.app_id),
                display_name: layout::unpack_name(&s.display_name),
            };
            // re-check: the slot was not recycled while we read it
            if s.state.load(Ordering::Acquire) == slot_state::READY
                && s.generation.load(Ordering::Acquire) == gen
                && process_alive(e.pid)
            {
                out.push(e);
            }
        }
        out
    }
}
