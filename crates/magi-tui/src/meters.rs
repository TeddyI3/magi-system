//! What the LOAD box measures on this machine: the video memory, which is where a
//! local model lives. Read from the kernel (amdgpu); without it there is no bar.

use std::path::Path;
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vram {
    pub used: u64,
    pub total: u64,
}

/// Reads the sensors now and then, not at every drawing.
#[derive(Default)]
pub struct Meters {
    pub vram: Option<Vram>,
    read_at: Option<Instant>,
}

impl Meters {
    pub fn refresh(&mut self) {
        if self.read_at.is_none_or(|t| t.elapsed() >= EVERY) {
            self.vram = vram(Path::new("/sys/class/drm"));
            self.read_at = Some(Instant::now());
        }
    }
}

/// The card with the most memory: next to a discrete one there is often an integrated one.
fn vram(drm: &Path) -> Option<Vram> {
    let number = |p: &Path| std::fs::read_to_string(p).ok()?.trim().parse::<u64>().ok();
    std::fs::read_dir(drm)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let device = e.path().join("device");
            let total = number(&device.join("mem_info_vram_total")).filter(|t| *t > 0)?;
            Some(Vram { used: number(&device.join("mem_info_vram_used"))?, total })
        })
        .max_by_key(|v| v.total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_backends::process::PrivateDir;

    #[test]
    fn the_largest_card_counts() {
        let dir = PrivateDir::new().unwrap();
        for (card, used, total) in [("card0", "1", "512"), ("card1", "4000", "16000"), ("card2", "x", "9")] {
            let device = dir.file(card).join("device");
            std::fs::create_dir_all(&device).unwrap();
            std::fs::write(device.join("mem_info_vram_used"), format!("{used}\n")).unwrap();
            std::fs::write(device.join("mem_info_vram_total"), format!("{total}\n")).unwrap();
        }
        std::fs::create_dir(dir.file("card1-DP-1")).unwrap();
        assert_eq!(vram(dir.path()), Some(Vram { used: 4000, total: 16000 }));
        assert_eq!(vram(&dir.file("missing")), None);
    }
}
