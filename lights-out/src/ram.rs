//! Keeps the RAM, GPU and motherboard dark while the daemon runs.
//!
//! The boot service turns them off, but they have been seen lit again later in
//! the same boot with nothing in the logs (RAM 2026-11-16; RAM, GPU and
//! motherboard 2026-11-27). The hardware falls back to its own effect while
//! the OpenRGB server still believes it is dark, and re-sending the same mode
//! changes nothing on the device (seen 2026-11-27: Direct black to lit RAM did
//! nothing). Switching to a neighbouring dark mode first forces a real write,
//! so each round goes "other dark mode" -> "wanted mode". Both steps are black,
//! so an already-dark device shows no flicker.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const RAM_NAME: &str = "Corsair Dominator Platinum RGB DDR5";
const GPU_NAME: &str = "ASUS TUF Radeon RX 7900 XTX Gaming OC";
const BOARD_NAME: &str = "ASRock X670E Taichi";
const INTERVAL: Duration = Duration::from_secs(60);

/// Device indices the OpenRGB server lists for the RAM sticks.
fn ram_indices() -> Result<Vec<String>, String> {
    let output = Command::new("timeout")
        .args(["15", "openrgb", "--list-devices"])
        .output()
        .map_err(|error| format!("cannot run openrgb: {error}"))?;
    if !output.status.success() {
        return Err(format!("openrgb --list-devices failed ({})", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split_once(": "))
        .filter(|(index, name)| name.trim() == RAM_NAME && index.parse::<u32>().is_ok())
        .map(|(index, _)| index.to_owned())
        .collect())
}

/// Sets `device` to `first` then `last`, both black (or Off).
fn force_dark(device: &str, first: &str, last: &str) -> Result<(), String> {
    for mode in [first, last] {
        let mut args = vec!["15", "openrgb", "--device", device, "--mode", mode];
        if mode != "Off" {
            args.extend(["--color", "000000"]);
        }
        let status = Command::new("timeout")
            .args(&args)
            .output()
            .map_err(|error| format!("cannot run openrgb: {error}"))?
            .status;
        if !status.success() {
            return Err(format!("setting {device} to {mode} failed ({status})"));
        }
    }
    Ok(())
}

fn blacken() -> Result<usize, String> {
    let indices = ram_indices()?;
    if indices.is_empty() {
        return Err("no Corsair RAM listed by OpenRGB".to_owned());
    }
    for index in &indices {
        force_dark(index, "Custom", "Direct")?;
    }
    force_dark(GPU_NAME, "Static", "Off")?;
    force_dark(BOARD_NAME, "Static", "Off")?;
    Ok(indices.len() + 2)
}

/// Runs until `stop_flag` is set. Failures are logged and retried next round;
/// they never affect cooling, which runs on another thread.
pub fn keep_dark(stop_flag: Arc<AtomicBool>) {
    let mut last_error = None;
    let mut logged_ok = false;
    // The boot service has just done this; start one interval later.
    let mut last_run = Instant::now();
    while !stop_flag.load(Ordering::Relaxed) {
        if last_run.elapsed() >= INTERVAL {
            match blacken() {
                Ok(count) => {
                    if !logged_ok || last_error.is_some() {
                        println!("  RGB: keeping {count} device(s) (RAM, GPU, motherboard) dark every {}s", INTERVAL.as_secs());
                        logged_ok = true;
                    }
                    last_error = None;
                }
                Err(error) => {
                    if last_error.as_ref() != Some(&error) {
                        eprintln!("  RGB not reapplied: {error}");
                    }
                    last_error = Some(error);
                }
            }
            last_run = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
