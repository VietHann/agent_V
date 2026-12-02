use std::{fs, path::Path, time::Duration};

fn mem_field(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        if name != key { return None; }
        value.split_whitespace().next()?.parse().ok()
    })
}

pub fn memory() -> String {
    let Ok(text) = fs::read_to_string("/proc/meminfo") else { return "RAM: không khả dụng".into() };
    let (Some(total), Some(available)) = (mem_field(&text,"MemTotal"),mem_field(&text,"MemAvailable")) else {
        return "RAM: không khả dụng".into()
    };
    if total == 0 || available > total { return "RAM: không khả dụng".into(); }
    let used = total - available;
    format!("RAM: {:.2}/{:.2} GiB ({:.1}%)",
        used as f64 / 1048576.0, total as f64 / 1048576.0, used as f64 * 100.0 / total as f64)
}

pub fn swap() -> String {
    let Ok(text) = fs::read_to_string("/proc/meminfo") else { return "Swap: không khả dụng".into() };
    let (Some(total), Some(free)) = (mem_field(&text,"SwapTotal"),mem_field(&text,"SwapFree")) else {
        return "Swap: không khả dụng".into()
    };
    if free > total { return "Swap: không khả dụng".into(); }
    if total == 0 { return "Swap: không được cấu hình".into(); }
    format!("Swap: {:.2}/{:.2} GiB ({:.1}%)",
        (total-free) as f64 / 1048576.0,total as f64 / 1048576.0,
        (total-free) as f64 * 100.0 / total as f64)
}

fn cpu_ticks(text: &str) -> Option<(u64,u64)> {
    let mut line = text.lines().next()?.split_whitespace();
    if line.next()? != "cpu" { return None; }
    // Linux guest and guest_nice are already included in user and nice.
    let values: Vec<u64> = line.take(8).map(str::parse).collect::<Result<_,_>>().ok()?;
    if values.len() < 4 { return None; }
    let total = values.iter().try_fold(0u64, |a, &b| a.checked_add(b))?;
    let idle = values[3].checked_add(*values.get(4).unwrap_or(&0))?;
    Some((total,idle))
}

fn cpu_sample() -> Option<(u64,u64)> {
    cpu_ticks(&fs::read_to_string("/proc/stat").ok()?)
}

pub async fn cpu() -> String {
    let first = cpu_sample();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let second = cpu_sample();
    if let (Some((t1,i1)),Some((t2,i2))) = (first,second) {
        if let (Some(total),Some(idle)) = (t2.checked_sub(t1),i2.checked_sub(i1)) {
            if total > 0 && idle <= total {
                return format!("CPU: {:.1}%", (total-idle) as f64 * 100.0 / total as f64);
            }
        }
    }
    "CPU: không khả dụng".into()
}

fn read_trim(path: &Path) -> Option<String> {
    Some(fs::read_to_string(path).ok()?.trim().to_owned())
}

pub fn battery() -> String {
    let Ok(entries) = fs::read_dir("/sys/class/power_supply") else { return "Pin: không khả dụng".into() };
    for entry in entries.flatten() {
        let path = entry.path();
        if read_trim(&path.join("type")).as_deref() != Some("Battery") { continue; }
        let cap = read_trim(&path.join("capacity")).and_then(|s|s.parse::<u8>().ok()).filter(|c|*c<=100);
        let Some(cap) = cap else { continue };
        let status = match read_trim(&path.join("status")).as_deref() {
            Some("Charging") => "đang sạc",
            Some("Discharging") => "đang dùng pin",
            Some("Full") => "đầy",
            Some("Not charging") => "không sạc",
            _ => "không rõ",
        };
        return format!("Pin: {cap}% — {status}");
    }
    "Pin: không phát hiện thông tin".into()
}

pub fn uptime() -> String {
    let seconds = fs::read_to_string("/proc/uptime").ok()
        .and_then(|s| s.split_whitespace().next()?.split('.').next()?.parse::<u64>().ok());
    match seconds {
        Some(s) => format!("Uptime: {} ngày {} giờ {} phút", s/86400, s/3600%24, s/60%60),
        None => "Uptime: không khả dụng".into(),
    }
}

fn parse_temperature(raw: &str) -> Option<f64> {
    let value = raw.trim().parse::<i64>().ok()?;
    if !(-40000..=150000).contains(&value) { return None; }
    Some(value as f64 / 1000.0)
}

pub fn temperature() -> String {
    let Ok(entries) = fs::read_dir("/sys/class/thermal") else {
        return "Nhiệt độ CPU: không khả dụng".into();
    };
    let mut max: Option<f64> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_name().to_string_lossy().starts_with("thermal_zone") { continue; }
        let Some(kind) = read_trim(&path.join("type")) else { continue; };
        if !matches!(kind.as_str(), "x86_pkg_temp" | "cpu_thermal" | "cpu-thermal") { continue; }
        let Some(value) = read_trim(&path.join("temp")).and_then(|v| parse_temperature(&v)) else { continue; };
        max = Some(max.map_or(value, |old| old.max(value)));
    }
    match max {
        Some(value) => format!("Nhiệt độ CPU: {value:.1}°C"),
        None => "Nhiệt độ CPU: không phát hiện cảm biến phù hợp".into(),
    }
}

fn parse_load(raw: &str) -> Option<[f64; 3]> {
    let mut fields = raw.split_whitespace();
    let numbers = [
        fields.next()?.parse::<f64>().ok()?,
        fields.next()?.parse::<f64>().ok()?,
        fields.next()?.parse::<f64>().ok()?,
    ];
    if numbers.iter().all(|n| n.is_finite() && *n >= 0.0) {
        Some(numbers)
    } else {
        None
    }
}

pub fn load() -> String {
    match fs::read_to_string("/proc/loadavg").ok().and_then(|v| parse_load(&v)) {
        Some([a,b,c]) => format!("Load average (1/5/15 phút): {a:.2} / {b:.2} / {c:.2}"),
        None => "Load average: không khả dụng".into(),
    }
}

pub async fn status() -> String {
    format!("Laptop — tổng quan\n{}\n{}\n{}\n{}\n{}\n{}\n{}", cpu().await,memory(),swap(),battery(),temperature(),load(),uptime())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn linux_counters() {
        assert_eq!(parse_temperature("55000\n"), Some(55.0));
        assert_eq!(parse_temperature("999999"), None);
        assert_eq!(parse_load("0.50 1.00 2.50 1/20 42"), Some([0.5,1.0,2.5]));
        assert_eq!(parse_load("NaN 1 2"), None);
        assert_eq!(mem_field("MemTotal: 1024 kB\nMemAvailable: 512 kB","MemAvailable"),Some(512));
        assert_eq!(cpu_ticks("cpu 10 2 3 20 1 1 1 2 10 2"),Some((40,21)));
        assert_eq!(cpu_ticks("invalid"),None);
        assert_eq!(mem_field("MemTotal: invalid","MemTotal"),None);
    }
}
