//! Optional, read-only startup hints from the two streams we already capture.
//! The UI gets an enum, never client output, usernames or paths. No match can
//! stop the process, mark a window as visible or affect the captured bytes.
use regex::bytes::RegexSet;
use serde::Serialize;
use std::sync::{
    LazyLock,
    atomic::{AtomicU8, Ordering},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum ClientPhase {
    Java,
    Loader,
    Mods,
    Client,
    Graphics,
}

const PHASES: [ClientPhase; 5] = [
    ClientPhase::Java,
    ClientPhase::Loader,
    ClientPhase::Mods,
    ClientPhase::Client,
    ClientPhase::Graphics,
];
const MARKERS: [&str; 4] = [
    r"Loading Minecraft |ModLauncher running|ModLauncher [0-9]|Fabric Loader ",
    r"Loading [0-9]{1,6} mods|SpongePowered MIXIN|Found mod file |Initializing Mixin",
    r"Launching target |Setting user:|Preparing Minecraft ",
    r"Backend library:|Loading ImmediateWindowProvider|Trying GL version|graphics backend:|Reloading ResourceManager:",
];
static DETECTOR: LazyLock<RegexSet> =
    LazyLock::new(|| RegexSet::new(MARKERS).expect("fixed client startup markers"));
const OVERLAP: usize = 48;

#[derive(Debug, Default)]
pub struct ClientBoot(AtomicU8);

impl ClientBoot {
    pub(super) fn reset(&self) {
        self.0.store(0, Ordering::Release);
    }

    #[must_use]
    pub fn phase(&self) -> ClientPhase {
        PHASES[usize::from(self.0.load(Ordering::Acquire))]
    }
}

// One observer per pipe. A message may straddle any read, even in a legacy
// encoding. Keep just a bounded suffix for the next chunk, not a line buffer.
#[derive(Default)]
pub(super) struct Observer {
    tail: Vec<u8>,
}
impl Observer {
    pub(super) fn observe(&mut self, boot: &ClientBoot, bytes: &[u8]) {
        if boot.phase() == ClientPhase::Graphics {
            return;
        }
        self.tail.extend_from_slice(bytes);
        if let Some(index) = DETECTOR.matches(&self.tail).iter().next_back() {
            boot.0.fetch_max(PHASES[index + 1] as u8, Ordering::Release);
        }
        let keep = self.tail.len().saturating_sub(OVERLAP);
        self.tail.drain(..keep);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_pipes_advance_one_way_and_the_next_process_starts_fresh() {
        let boot = ClientBoot::default();
        let mut out = Observer::default();
        let mut err = Observer::default();
        out.observe(&boot, b"Loading Minecraft 1.20.1 with Fabric Loader 0.16");
        assert_eq!(boot.phase(), ClientPhase::Loader);
        err.observe(&boot, b"\xff[SpongePowered MIXIN Subsystem Version]");
        out.observe(&boot, b"\r\nFabric Loader 0.16");
        assert_eq!(boot.phase(), ClientPhase::Mods);
        out.observe(&boot, b"[Render thread/INFO] Setting user: test\n");
        assert_eq!(boot.phase(), ClientPhase::Client);
        err.observe(&boot, b"Backend library: LWJGL");
        assert_eq!(boot.phase(), ClientPhase::Graphics);
        boot.reset();
        assert_eq!(boot.phase(), ClientPhase::Java);
    }

    #[test]
    fn forge_window_is_detected_at_every_chunk_boundary_and_on_one_byte_reads() {
        let marker = b"Loading ImmediateWindowProvider";
        for i in 0..=marker.len() {
            let boot = ClientBoot::default();
            let mut out = Observer::default();
            out.observe(&boot, &marker[..i]);
            out.observe(&boot, &marker[i..]);
            assert_eq!(boot.phase(), ClientPhase::Graphics);
        }
        let boot = ClientBoot::default();
        let mut out = Observer::default();
        for b in b"\xfeModLauncher running\nLoading 156 mods" {
            out.observe(&boot, &[*b]);
        }
        assert_eq!(boot.phase(), ClientPhase::Mods);
    }

    #[test]
    fn noisy_or_unknown_clients_do_not_claim_progress() {
        let mut out = Observer::default();
        let boot = ClientBoot::default();
        out.observe(&boot, &[0xFE; 16 * 1024]);
        out.observe(&boot, b"Loading world\nSaving game\n");
        assert!(out.tail.len() <= OVERLAP);
        assert_eq!(boot.phase(), ClientPhase::Java);
    }
}
