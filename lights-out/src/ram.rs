//! Keeps the RAM, GPU and motherboard dark while the daemon runs.
//!
//! The boot service turns them off, but they have been seen lit again later in
//! the same boot with nothing in the logs and no other program touching them
//! (RAM 2026-11-16; RAM, GPU and motherboard 2026-11-27). The hardware falls
//! back to its own effect while the OpenRGB server still believes it is dark.
//! Re-sending the mode a device is already in changes nothing on it, even as a
//! forced SDK mode update (tested on the lit RAM 2026-11-27). Only switching to
//! a different mode gets through, so each round goes "other dark mode" ->
//! "wanted mode". Both steps are black, so an already-dark device shows no
//! flicker.
//!
//! The RAM goes through Color Pulse, the only mode tested to wake it (see
//! `RAM_BRIDGE`), and less often: every RAM mode but Direct carries OpenRGB's
//! auto-save flag, so each switch may write the sticks' flash. Its stored
//! effect is no protection either (Custom black was stored and the sticks
//! still lit up), so the switch is the only thing that keeps them dark.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const RAM_NAME: &str = "Corsair Dominator Platinum RGB DDR5";
const GPU_NAME: &str = "ASUS TUF Radeon RX 7900 XTX Gaming OC";
const BOARD_NAME: &str = "ASRock X670E Taichi";
const INTERVAL: Duration = Duration::from_secs(60);
/// The RAM is switched every this many rounds (10 minutes).
const RAM_EVERY: u32 = 10;
/// The sticks were slow to take a switch made straight after another one.
const RAM_SETTLE: Duration = Duration::from_secs(2);
/// The mode the RAM passes through on the way back to Direct black. Custom
/// black -> Direct did nothing to lit sticks (tested twice 2026-11-27); Color
/// Pulse -> Direct turned them off both times, with no pulse visible.
const RAM_BRIDGE: &str = "Color Pulse";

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

/// Sets `device` to `mode`, black (or Off, or `RAM_BRIDGE` as it is).
fn set_dark(device: &str, mode: &str) -> Result<(), String> {
    let mut args = vec!["15", "openrgb", "--device", device, "--mode", mode];
    // Off takes no colour; Color Pulse runs its own colours (sending black
    // with it is untested, and the bare mode is what worked on lit RAM).
    if mode != "Off" && mode != RAM_BRIDGE {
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
    Ok(())
}

fn force_dark(device: &str, first: &str, last: &str) -> Result<(), String> {
    set_dark(device, first)?;
    set_dark(device, last)
}

fn blacken_ram() -> Result<usize, String> {
    let indices = ram_indices()?;
    if indices.is_empty() {
        return Err("no Corsair RAM listed by OpenRGB".to_owned());
    }
    for index in &indices {
        set_dark(index, RAM_BRIDGE)?;
    }
    std::thread::sleep(RAM_SETTLE);
    for index in &indices {
        set_dark(index, "Direct")?;
    }
    Ok(indices.len())
}

fn blacken(round: u32) -> Result<(), String> {
    force_dark(GPU_NAME, "Static", "Off")?;
    force_dark(BOARD_NAME, "Static", "Off")?;
    if round % RAM_EVERY == 0 {
        let sticks = blacken_ram()?;
        if round == 0 {
            println!(
                "  RGB: GPU and motherboard switched dark every {}s, {sticks} RAM stick(s) every {}s",
                INTERVAL.as_secs(),
                INTERVAL.as_secs() * u64::from(RAM_EVERY)
            );
        }
    }
    Ok(())
}

/// Runs until `stop_flag` is set. Failures are logged and retried next round;
/// they never affect cooling, which runs on another thread.
pub fn keep_dark(stop_flag: Arc<AtomicBool>) {
    let mut last_error = None;
    let mut round: u32 = 0;
    // The boot service has just done this; start one interval later.
    let mut last_run = Instant::now();
    while !stop_flag.load(Ordering::Relaxed) {
        if last_run.elapsed() >= INTERVAL {
            match blacken(round) {
                Ok(()) => {
                    if last_error.take().is_some() {
                        println!("  RGB: reapplying again");
                    }
                }
                Err(error) => {
                    if last_error.as_ref() != Some(&error) {
                        eprintln!("  RGB not reapplied: {error}");
                    }
                    last_error = Some(error);
                }
            }
            round = round.wrapping_add(1);
            last_run = Instant::now();
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
