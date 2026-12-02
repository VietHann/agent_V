//! Explicit local CLI updates only; never registered as a Telegram or GPT tool.
use reqwest::{Client, redirect::Policy};
use serde::Deserialize;
use sha2::{Digest,Sha256};
use std::{fs, io::{self,Write}, os::unix::fs::{DirBuilderExt,OpenOptionsExt}, path::PathBuf, process::Command, time::Duration};

const REPO: &str = "VietHann/agent_V";
const MAX_PACKAGE: usize = 64 * 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;
#[derive(Deserialize)]
struct Release { tag_name: String, draft: bool, prerelease: bool, assets: Vec<Asset>, body: Option<String>, published_at: Option<String> }
#[derive(Deserialize)]
struct Asset { name: String, size: usize, digest: Option<String> }

fn version(s: &str) -> Option<[u32;4]> {
    let (base, rank) = if let Some((base, rc)) = s.split_once("-rc.") {
        if rc.is_empty() || !rc.bytes().all(|b| b.is_ascii_digit()) || rc.starts_with('0') { return None; }
        let n = rc.parse::<u32>().ok()?;
        if n == u32::MAX { return None; }
        (base, n)
    } else { (s, u32::MAX) };
    let mut parts=base.split('.');
    let mut v=[0,0,0,rank];
    for item in &mut v[..3] {
        let part=parts.next()?;
        if part.is_empty() || !part.bytes().all(|b|b.is_ascii_digit()) || (part.len()>1 && part.starts_with('0')) { return None; }
        *item=part.parse().ok()?;
    }
    if parts.next().is_some() { None } else { Some(v) }
}
fn digest(s: &str) -> Option<&str> {
    let s=s.strip_prefix("sha256:")?;
    if s.len()==64 && s.bytes().all(|b|b.is_ascii_hexdigit()) { Some(s) } else { None }
}
fn client() -> Result<Client> {
    Client::builder().user_agent("Agent-V-update").connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(120))
        .redirect(Policy::custom(|a| {
            let u=a.url();
            if a.previous().len()<5 && u.scheme()=="https" && u.port_or_known_default()==Some(443)
                && matches!(u.host_str(),Some("github.com"|"release-assets.githubusercontent.com"|"objects.githubusercontent.com"|"api.github.com"))
                && u.username().is_empty() && u.password().is_none() { a.follow() } else { a.error("untrusted redirect") }
        })).build().map_err(|_|"Không tạo được HTTPS client.")
}
struct Temp(PathBuf);
impl Drop for Temp { fn drop(&mut self) { let _=fs::remove_dir_all(&self.0); } }
impl Temp {
    fn new() -> Result<Self> {
        let p=std::env::temp_dir().join(format!("agent-v-update-{}",uuid::Uuid::new_v4()));
        fs::DirBuilder::new().mode(0o700).create(&p).map_err(|_|"Không tạo được thư mục tải xuống.")?;
        Ok(Self(p))
    }
}
pub async fn run(install: bool) -> Result<()> {
    let current=env!("CARGO_PKG_VERSION");
    let http=client()?;
    let old=version(current).ok_or("Phiên bản hiện tại không hợp lệ.")?;
    // Only a user already running an RC opts into the RC channel.
    let candidate_channel=old[3]!=u32::MAX;
    let release: Release=if candidate_channel {
        let releases:Vec<Release>=http.get(format!("https://api.github.com/repos/{REPO}/releases?per_page=100")).send().await
            .map_err(|_|"Không kết nối được GitHub.")?.error_for_status().map_err(|_|"GitHub từ chối yêu cầu.")?.json().await.map_err(|_|"Metadata release không hợp lệ.")?;
        releases.into_iter().filter(|r| !r.draft && r.tag_name.strip_prefix('v').and_then(version).is_some_and(|v|r.prerelease==(v[3]!=u32::MAX)))
            .max_by_key(|r|r.tag_name.strip_prefix('v').and_then(version)).ok_or("Chưa có release hợp lệ.")?
    } else {
        let response=http.get(format!("https://api.github.com/repos/{REPO}/releases/latest")).send().await.map_err(|_|"Không kết nối được GitHub.")?;
        if response.status()==reqwest::StatusCode::NOT_FOUND { return Err("Chưa có bản phát hành chính thức trên GitHub Releases."); }
        response.error_for_status().map_err(|_|"GitHub từ chối yêu cầu.")?.json().await.map_err(|_|"Metadata release không hợp lệ.")?
    };
    if release.draft || (!candidate_channel && release.prerelease) { return Err("Không cập nhật từ kênh không phù hợp."); }
    let latest=release.tag_name.strip_prefix('v').ok_or("Tag không hợp lệ.")?;
    let new=version(latest).ok_or("Phiên bản release không hợp lệ.")?;
    if release.prerelease != (new[3]!=u32::MAX) { return Err("Kênh release không khớp tag."); }
    println!("Hiện tại: {current}\nMới nhất: {latest}");
    if new<=old { println!("Không có bản cập nhật mới hơn."); return Ok(()); }
    let asset_version=latest.replace("-rc.",".rc.");
    let deb_version=latest.replace("-rc.","~rc.");
    let filename=format!("agent-v_{asset_version}_amd64.deb");
    let asset=release.assets.iter().find(|a|a.name==filename).ok_or("Release không có gói Debian amd64.")?;
    let expected=asset.digest.as_deref().and_then(digest).ok_or("Release thiếu SHA256 asset digest.")?;
    if asset.size==0 || asset.size>MAX_PACKAGE { return Err("Kích thước gói không hợp lệ."); }
    println!("Có bản cập nhật: {filename}");
    if let Some(date)=release.published_at.as_deref() {
        let safe:String=date.chars().filter(|c|c.is_ascii_digit()||matches!(c,'-'|':'|'T'|'Z')).take(32).collect();
        println!("Phát hành (UTC): {safe}");
    }
    if let Some(notes)=release.body.as_deref() {
        let safe:String=notes.chars().filter(|c|!c.is_control()||*c=='\n').take(2400).collect();
        println!("\nNội dung phát hành:\n{safe}");
    }
    println!("Chi tiết: https://github.com/{REPO}/releases/tag/v{latest}");
    if !install { println!("Chạy agent-v --update để tải và cài tại máy."); return Ok(()); }
    if std::env::consts::ARCH!="x86_64" { return Err("Chỉ hỗ trợ Ubuntu amd64."); }
    let installed=Command::new("/usr/bin/dpkg-query").args(["-W","-f=${Version}","agent-v"]).output().map_err(|_|"Không đọc được trạng thái Debian package.")?;
    if !installed.status.success() { return Err("Chỉ hỗ trợ cập nhật bản đã cài bằng .deb."); }
    let installed_version=std::str::from_utf8(&installed.stdout).map_err(|_|"Metadata dpkg không hợp lệ.")?;
    if installed_version!=current.replace("-rc.","~rc.") { return Err("Phiên bản dpkg không khớp binary; kiểm tra bản cài trùng."); }
    let newer=Command::new("/usr/bin/dpkg").args(["--compare-versions",installed_version,"lt",&deb_version]).status().map_err(|_|"Không so sánh được phiên bản Debian.")?;
    if !newer.success() { return Err("Gói mới không lớn hơn phiên bản Debian đang cài."); }
    let uid=Command::new("/usr/bin/id").arg("-u").output().map_err(|_|"Không đọc được UID.")?;
    if !uid.status.success() || uid.stdout==b"0\n" { return Err("Chạy bằng tài khoản thường, không sudo agent-v."); }
    print!("Tải bản mới từ GitHub và cài qua apt? [y/N] ");
    io::stdout().flush().map_err(|_|"Không hiển thị được xác nhận.")?;
    let mut answer=String::new();
    io::stdin().read_line(&mut answer).map_err(|_|"Không đọc được xác nhận.")?;
    if !answer.trim().eq_ignore_ascii_case("y") { println!("Đã hủy."); return Ok(()); }
    let temp=Temp::new()?;
    let path=temp.0.join(&filename);
    let mut response=http.get(format!("https://github.com/{REPO}/releases/download/v{latest}/{filename}")).send().await
        .map_err(|_|"Không tải được package.")?.error_for_status().map_err(|_|"GitHub từ chối tải package.")?;
    let mut file=fs::OpenOptions::new().write(true).create_new(true).mode(0o644).open(&path).map_err(|_|"Không tạo được package.")?;
    let mut hash=Sha256::new(); let mut count=0usize;
    while let Some(chunk)=response.chunk().await.map_err(|_|"Tải xuống bị gián đoạn.")? {
        count=count.checked_add(chunk.len()).ok_or("Package quá lớn.")?;
        if count>asset.size || count>MAX_PACKAGE { return Err("Package vượt kích thước đã công bố."); }
        hash.update(&chunk);
        file.write_all(&chunk).map_err(|_|"Không lưu được package.")?;
    }
    file.sync_all().map_err(|_|"Không lưu được package.")?;
    drop(file);
    if count!=asset.size || !format!("{:x}",hash.finalize()).eq_ignore_ascii_case(expected) { return Err("SHA256 hoặc kích thước không khớp; không cài."); }
    for (field,expected_value) in [("Package","agent-v"),("Version",deb_version.as_str()),("Architecture","amd64")] {
        let out=Command::new("/usr/bin/dpkg-deb").arg("-f").arg(&path).arg(field).output().map_err(|_|"Không kiểm tra được metadata package.")?;
        if !out.status.success() || std::str::from_utf8(&out.stdout).ok().map(str::trim)!=Some(expected_value) { return Err("Metadata package không khớp; không cài."); }
    }
    println!("SHA256 và metadata hợp lệ. apt sẽ yêu cầu quyền cài đặt tại máy.");
    let status=Command::new("/usr/bin/sudo").args(["/usr/bin/apt","install"]).arg(&path).status().map_err(|_|"Không chạy được apt.")?;
    if !status.success() { return Err("Cài đặt không thành công."); }
    println!("Đã cập nhật lên {latest}. Cấu hình và phiên GPT không bị ghi đè.");
    let reload=Command::new("/usr/bin/systemctl").args(["--user","daemon-reload"]).status();
    let restart=Command::new("/usr/bin/systemctl").args(["--user","try-restart","agent-v.service"]).status();
    if !reload.is_ok_and(|s|s.success()) || !restart.is_ok_and(|s|s.success()) {
        println!("Kiểm tra lại user service bằng systemctl --user status agent-v.service.");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_order() {
        assert!(version("0.2.10")>version("0.2.2"));
        assert!(version("1.1.0-rc.2")>version("1.1.0-rc.1"));
        assert!(version("1.1.0")>version("1.1.0-rc.2"));
        assert!(version("1.1.0-rc.0").is_none());
        assert!(version("1.1.0-rc.01").is_none());
        for v in ["0.2","0.2.2-beta","../0.2.2","00.2.2","0.2.2.1"] { assert!(version(v).is_none()); }
    }
    #[test]
    fn digest_validation() {
        assert!(digest(&format!("sha256:{}","a".repeat(64))).is_some());
        assert!(digest("sha256:invalid").is_none());
    }
}
