//! Human-readable value formatting shared by frontends.

/// Formats a byte count using 1024-based units.
///
/// Values below 1 KB are shown as exact bytes. Larger values use KB, MB,
/// GB, or TB with two decimal places.
pub fn format_byte_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }

    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    // Promote values such as 1023.999 KB after two-decimal rounding would
    // display as 1024.00 KB.
    if (value * 100.0).round() / 100.0 >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.2} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_below_one_kb_exactly() {
        assert_eq!(format_byte_size(0), "0 B");
        assert_eq!(format_byte_size(512), "512 B");
        assert_eq!(format_byte_size(1023), "1023 B");
    }

    #[test]
    fn formats_kb_mb_gb_and_tb() {
        assert_eq!(format_byte_size(1024), "1.00 KB");
        assert_eq!(format_byte_size(1536), "1.50 KB");
        assert_eq!(format_byte_size(12 * 1024 * 1024 + 400 * 1024), "12.39 MB");
        assert_eq!(format_byte_size(1024 * 1024 * 1024), "1.00 GB");
        assert_eq!(format_byte_size(1024_u64.pow(4)), "1.00 TB");
    }

    #[test]
    fn promotes_near_boundary_values() {
        assert_eq!(format_byte_size(1024 * 1024 - 1), "1.00 MB");
    }
}
