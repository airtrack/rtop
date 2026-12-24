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
}
