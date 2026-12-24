//! Human-readable formatters for byte counts, transfer rates, and durations.

/// Formats a byte count using binary IEC units (B, KiB, MiB, GiB, TiB).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut idx = 0;
    while value >= 1024.0 && idx < UNITS.len() - 1 {
        value /= 1024.0;
        idx += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[idx])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[idx])
    } else {
        format!("{value:.2} {}", UNITS[idx])
    }
}

/// Formats a byte-per-second throughput rate.
pub fn format_rate(bytes_per_sec: f64) -> String {
    let clamped = bytes_per_sec.max(0.0);
    if clamped < 1024.0 {
        return format!("{clamped:.0} B/s");
    }
    const UNITS: [&str; 4] = ["KiB/s", "MiB/s", "GiB/s", "TiB/s"];
    let mut value = clamped / 1024.0;
    let mut idx = 0;
    while value >= 1024.0 && idx < UNITS.len() - 1 {
        value /= 1024.0;
        idx += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[idx])
    } else {
        format!("{value:.1} {}", UNITS[idx])
    }
}

/// Formats a compact byte-per-second throughput rate for tight badges (e.g. `1.2M/s`, `84K/s`).
pub fn format_rate_compact(bytes_per_sec: f64) -> String {
    let clamped = bytes_per_sec.max(0.0);
    if clamped < 1024.0 {
        return format!("{clamped:.0}B/s");
    }
    const UNITS: [&str; 4] = ["K/s", "M/s", "G/s", "T/s"];
    let mut value = clamped / 1024.0;
    let mut idx = 0;
    while value >= 1024.0 && idx < UNITS.len() - 1 {
        value /= 1024.0;
        idx += 1;
    }
    if value >= 10.0 {
        format!("{value:.0}{}", UNITS[idx])
    } else {
        format!("{value:.1}{}", UNITS[idx])
    }
}

/// Formats a duration in seconds as `Xd Xh`, `Xh Xm`, `Xm Xs`, or `Xs`.
pub fn format_duration(secs: u64) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    let rem_secs = secs % 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else if mins > 0 {
        format!("{mins}m {rem_secs:02}s")
    } else {
        format!("{rem_secs}s")
    }
}

/// Formats a percentage with one decimal place.
pub fn format_pct(pct: f32) -> String {
    format!("{:.1}%", pct.clamp(0.0, 9999.9))
}

/// Formats cumulative CPU time matching macOS Activity Monitor (`M:SS.ss` or `H:MM:SS`).
pub fn format_cpu_time(secs: f64) -> String {
    let clamped = secs.max(0.0);
    let total_centis = (clamped * 100.0).round() as u64;
    let total_secs = total_centis / 100;
    let centis = total_centis % 100;
    let hours = total_secs / 3_600;
    let mins = (total_secs % 3_600) / 60;
    let rem_secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{rem_secs:02}")
    } else {
        format!("{mins}:{rem_secs:02}.{centis:02}")
    }
}

/// Formats a per-second event rate (e.g. wakeups/s or context switches/s).
pub fn format_rate_count(per_sec: f64) -> String {
    let v = per_sec.max(0.0);
    if v >= 1_000_000.0 {
        format!("{:.1}M", v / 1_000_000.0)
    } else if v >= 10_000.0 {
        format!("{:.0}K", v / 1_000.0)
    } else if v >= 1_000.0 {
        format!("{:.1}K", v / 1_000.0)
    } else if v >= 100.0 {
        format!("{v:.0}")
    } else if v >= 0.05 {
        format!("{v:.1}")
    } else {
        "0.0".to_string()
    }
}

/// Formats a large integer counter compactly (`420`, `12.4K`, `3.2M`).
pub fn format_count(count: u64) -> String {
    if count >= 1_000_000_000 {
        format!("{:.1}G", count as f64 / 1_000_000_000.0)
    } else if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 10_000 {
        format!("{:.0}K", count as f64 / 1_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

/// Formats live per-process power in milliwatts or watts.
pub fn format_energy_mw(mw: f64) -> String {
    let v = mw.max(0.0);
    if v >= 1_000.0 {
        format!("{:.2} W", v / 1_000.0)
    } else if v >= 100.0 {
        format!("{v:.0} mW")
    } else if v >= 0.05 {
        format!("{v:.1} mW")
    } else {
        "0.0 mW".to_string()
    }
}

/// Formats cumulative per-process energy from nanojoules into mJ, J, or kJ.
pub fn format_energy_nj(nj: u64) -> String {
    let joules = nj as f64 / 1_000_000_000.0;
    if joules >= 1_000.0 {
        format!("{:.1} kJ", joules / 1_000.0)
    } else if joules >= 10.0 {
        format!("{joules:.1} J")
    } else if joules >= 1.0 {
        format!("{joules:.2} J")
    } else {
        let mj = nj as f64 / 1_000_000.0;
        if mj >= 10.0 {
            format!("{mj:.0} mJ")
        } else if mj >= 0.1 {
            format!("{mj:.1} mJ")
        } else {
            "0 mJ".to_string()
        }
    }
}

/// Formats a macOS Activity Monitor-style energy impact score.
pub fn format_energy_impact(impact: f32) -> String {
    let v = impact.max(0.0);
    if v >= 100.0 {
        format!("{v:.0}")
    } else if v >= 0.05 {
        format!("{v:.1}")
    } else {
        "0.0".to_string()
    }
}

/// Formats power consumption in Watts.
pub fn format_watts(watts: f32) -> String {
    let w = watts.max(0.0);
    if w >= 100.0 {
        format!("{w:.0} W")
    } else if w >= 10.0 {
        format!("{w:.1} W")
    } else {
        format!("{w:.2} W")
    }
}

/// Formats a Celsius temperature reading.
pub fn format_temp(celsius: f32) -> String {
    format!("{celsius:.1}°C")
}

/// Formats a frequency in MHz as either `MHz` or `GHz`.
pub fn format_freq_mhz(mhz: u32) -> String {
    if mhz >= 1000 {
        format!("{:.2} GHz", f64::from(mhz) / 1000.0)
    } else {
        format!("{mhz} MHz")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_formatting_boundaries() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.00 KiB");
        assert_eq!(format_bytes(16 * 1024 * 1024 * 1024), "16.0 GiB");
    }

    #[test]
    fn rate_formatting_boundaries() {
        assert_eq!(format_rate(-5.0), "0 B/s");
        assert_eq!(format_rate(500.0), "500 B/s");
        assert_eq!(format_rate(2048.0), "2.0 KiB/s");
        assert_eq!(format_rate(5.5 * 1024.0 * 1024.0), "5.5 MiB/s");
        assert_eq!(format_rate_compact(0.0), "0B/s");
        assert_eq!(format_rate_compact(85.0 * 1024.0), "85K/s");
        assert_eq!(format_rate_compact(1.4 * 1024.0 * 1024.0), "1.4M/s");
    }

    #[test]
    fn duration_formatting() {
        assert_eq!(format_duration(42), "42s");
        assert_eq!(format_duration(125), "2m 05s");
        assert_eq!(format_duration(3665), "1h 1m");
        assert_eq!(format_duration(90_000), "1d 1h");
    }

    #[test]
    fn hardware_metric_formatting() {
        assert_eq!(format_watts(4.25), "4.25 W");
        assert_eq!(format_watts(18.4), "18.4 W");
        assert_eq!(format_temp(52.34), "52.3°C");
        assert_eq!(format_freq_mhz(720), "720 MHz");
        assert_eq!(format_freq_mhz(3500), "3.50 GHz");
    }

    #[test]
    fn activity_monitor_formatters() {
        assert_eq!(format_cpu_time(0.0), "0:00.00");
        assert_eq!(format_cpu_time(125.43), "2:05.43");
        assert_eq!(format_cpu_time(3665.2), "1:01:05");
        assert_eq!(format_rate_count(0.0), "0.0");
        assert_eq!(format_rate_count(18.4), "18.4");
        assert_eq!(format_rate_count(2_450.0), "2.5K");
        assert_eq!(format_energy_mw(8.76), "8.8 mW");
        assert_eq!(format_energy_mw(1_420.0), "1.42 W");
        assert_eq!(format_energy_nj(1_660_000_000), "1.66 J");
        assert_eq!(format_energy_nj(45_000_000), "45 mJ");
        assert_eq!(format_count(420), "420");
        assert_eq!(format_count(12_500), "12K");
    }
}
