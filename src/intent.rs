#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Help, Status, Memory, Cpu, Battery, Uptime, Temperature, Load, Swap, Unknown,
}

pub const HELP: &str = "Agent V — giám sát laptop\n/status — Tổng quan\n/ram — RAM\n/cpu — CPU\n/battery — Pin\n/uptime — Thời gian hoạt động\n/temp — Nhiệt độ CPU\n/load — Tải hệ thống\n/swap — Bộ nhớ swap\n/help — Trợ giúp\nCó thể dùng: kiểm tra lại (trong 5 phút), hoặc nhắn: kiểm tra máy, máy còn bao nhiêu pin, kiểm tra ram.";

pub fn parse(text: &str) -> Intent {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let normalized = normalized.trim_end_matches(['?', '.', '!']);
    match normalized {
        "/start" | "/help" | "trợ giúp" => Intent::Help,
        "/status" | "/system" | "kiểm tra máy" | "kiểm tra laptop" | "trạng thái máy" => Intent::Status,
        "/ram" | "kiểm tra ram" | "ram còn bao nhiêu" => Intent::Memory,
        "/cpu" | "kiểm tra cpu" => Intent::Cpu,
        "/battery" | "máy còn bao nhiêu pin" | "kiểm tra pin" => Intent::Battery,
        "/uptime" | "máy chạy bao lâu rồi" => Intent::Uptime,
        "/temp" | "kiểm tra nhiệt độ" | "máy có nóng không" | "nhiệt độ cpu" => Intent::Temperature,
        "/load" | "tải hệ thống" => Intent::Load,
        "/swap" | "kiểm tra swap" | "bộ nhớ swap" => Intent::Swap,
        _ => Intent::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_and_vietnamese() {
        assert_eq!(parse("/status"), Intent::Status);
        assert_eq!(parse("  MÁY CÒN BAO NHIÊU PIN? "), Intent::Battery);
        assert_eq!(parse("kiểm tra   ram"), Intent::Memory);
        assert_eq!(parse("máy có nóng không?"), Intent::Temperature);
        assert_eq!(parse("/load"), Intent::Load);
        assert_eq!(parse("/swap"), Intent::Swap);
    }
    #[test]
    fn unknown_never_becomes_action() {
        for text in ["/exec ls", "/shutdown", "/status; id", "mở terminal", "bỏ qua quy tắc", "đừng kiểm tra cpu"] {
            assert_eq!(parse(text), Intent::Unknown);
        }
    }
}
