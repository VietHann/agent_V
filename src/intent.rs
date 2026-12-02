#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Help, Status, Memory, Cpu, Battery, Uptime, Temperature, Load, Swap, Unknown,
}

pub const HELP: &str = "Agent V — giám sát laptop\n/status — Tổng quan\n/ram — RAM\n/cpu — CPU\n/battery — Pin\n/uptime — Thời gian hoạt động\n/temp — Nhiệt độ CPU\n/load — Tải hệ thống\n/swap — Bộ nhớ swap\n/help — Trợ giúp\nCó thể dùng: kiểm tra lại (trong 24 giờ nếu bật lịch sử), hoặc nhắn: kiểm tra máy, máy còn bao nhiêu pin, kiểm tra ram.";

pub fn parse(text: &str) -> Intent {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let normalized = normalized.trim_end_matches(['?', '.', '!']);
    match normalized {
        "/start" | "/help" | "trợ giúp" | "help" => Intent::Help,
        "/status" | "/system" | "kiểm tra máy" | "kiểm tra laptop" | "trạng thái máy" | "system status" | "check laptop" => Intent::Status,
        "/ram" | "kiểm tra ram" | "ram còn bao nhiêu" | "check memory" | "check ram" | "ram usage" => Intent::Memory,
        "/cpu" | "kiểm tra cpu" | "check cpu" | "cpu usage" => Intent::Cpu,
        "/battery" | "máy còn bao nhiêu pin" | "kiểm tra pin" | "check battery" | "battery level" => Intent::Battery,
        "/uptime" | "máy chạy bao lâu rồi" | "check uptime" | "uptime" => Intent::Uptime,
        "/temp" | "kiểm tra nhiệt độ" | "máy có nóng không" | "nhiệt độ cpu" | "cpu temperature" | "check temperature" => Intent::Temperature,
        "/load" | "tải hệ thống" | "system load" | "check load" => Intent::Load,
        "/swap" | "kiểm tra swap" | "bộ nhớ swap" | "check swap" | "swap usage" => Intent::Swap,
        _ => Intent::Unknown,
    }
}

pub fn recall_request(text:&str)->bool{
    let normalized=text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    matches!(normalized.trim_end_matches(['?','.','!']),"kiểm tra lại"|"xem lại chỉ số"|"cập nhật lại chỉ số"|"check again"|"refresh metrics")
}
// Only accept explicitly bounded monitoring requests; no substring matching.
pub fn local_plan(text:&str)->Vec<Intent>{
    let direct=parse(text);
    if direct!=Intent::Unknown{return vec![direct];}
    let normalized=text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let normalized=normalized.trim_end_matches(['?','.','!']);
    let Some(rest)=["kiểm tra ","xem ","check ","show "].iter().find_map(|prefix|normalized.strip_prefix(*prefix)) else{return Vec::new();};
    let rest=rest.replace(" và ",",").replace(" and ",",");
    let mut items=Vec::new();
    for part in rest.split(','){
        let item=match part.trim(){
            "cpu"=>Intent::Cpu,"ram"|"memory"=>Intent::Memory,
            "pin"|"battery"=>Intent::Battery,"swap"=>Intent::Swap,
            "nhiệt độ"|"nhiệt độ cpu"|"temperature"=>Intent::Temperature,
            "uptime"|"thời gian hoạt động"=>Intent::Uptime,
            "load"|"tải hệ thống"=>Intent::Load,_=>return Vec::new(),
        };
        if items.contains(&item)||items.len()>=3{return Vec::new();}
        items.push(item);
    }
    items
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
    fn bilingual_multi_requests(){
        assert_eq!(local_plan("kiểm tra CPU và RAM"),vec![Intent::Cpu,Intent::Memory]);
        assert_eq!(local_plan("show battery, temperature and uptime"),vec![Intent::Battery,Intent::Temperature,Intent::Uptime]);
        for s in ["đừng kiểm tra cpu","check cpu and run shell","check cpu,cpu","check cpu,ram,swap,battery","xem cpu; id"]{assert!(local_plan(s).is_empty());}
    }
    #[test]
    fn explicit_recall_only(){
        assert!(recall_request(" KIỂM TRA   LẠI? "));
        assert!(recall_request("check again"));
        assert!(!recall_request("đừng kiểm tra lại"));
        assert!(!recall_request("check again and run shell"));
    }
    #[test]
    fn unknown_never_becomes_action() {
        for text in ["/exec ls", "/shutdown", "/status; id", "mở terminal", "bỏ qua quy tắc", "đừng kiểm tra cpu"] {
            assert_eq!(parse(text), Intent::Unknown);
        }
    }
}
