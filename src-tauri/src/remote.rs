//! 服务端和游戏不在同一台电脑上时用到的判断：
//! - 连别的电脑上的服务端：地址怎么写、连不连得上、版本是不是一样；
//! - 本机当服务器：告诉朋友该填哪个地址，看有没有朋友正连着；
//! - 认出别的电脑上的共享文件夹：从那里启动的话，程序在本机运行，读写的却是对方的存档，不能当游戏目录。

use crate::error::{AppError, AppResult};
use crate::util::real_path;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::time::Duration;

/// SPT 服务端的默认端口
pub const PORT: u16 = 6969;

// ---------------------------------------------------------------- 地址

/// 用户填的地址 → `主机:端口`。可以只填 IP，也可以把 `https://…/` 整个粘进来；空的原样返回。
pub fn parse_address(input: &str) -> AppResult<String> {
    static SCHEME: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[a-z][a-z0-9+.-]*://").unwrap());
    static HOST: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9_]([A-Za-z0-9_.-]*[A-Za-z0-9_])?$").unwrap());
    let text = input.trim();
    let text = SCHEME.replace(text, "");
    let text = text.split(['/', '?', '#']).next().unwrap_or("").trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    let bad = || AppError::new("地址写法不对。填服务器的 IP 或主机名，例如 192.168.1.20:6969");
    let (host, port) = if let Some(rest) = text.strip_prefix('[') {
        let (host, tail) = rest.split_once(']').ok_or_else(bad)?;
        host.parse::<std::net::Ipv6Addr>().map_err(|_| bad())?;
        (format!("[{host}]"), tail.strip_prefix(':').or(tail.is_empty().then_some("")).ok_or_else(bad)?)
    } else if text.parse::<std::net::Ipv6Addr>().is_ok() {
        (format!("[{text}]"), "")
    } else {
        // 中文输入法打出来的冒号也认
        let (host, port) = text.split_once([':', '：']).unwrap_or((text, ""));
        // 全是数字和点的必须是完整的 IP，少一段时系统会当成别的地址去连
        let numeric = host.chars().all(|c| c.is_ascii_digit() || c == '.');
        if !HOST.is_match(host) || (numeric && host.parse::<Ipv4Addr>().is_err()) {
            return Err(bad());
        }
        (host.to_string(), port)
    };
    let port = match port {
        "" => PORT,
        p if p.chars().all(|c| c.is_ascii_digit()) => p.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(bad)?,
        _ => return Err(bad()),
    };
    Ok(format!("{host}:{port}"))
}

// ---------------------------------------------------------------- 连接

/// 服务端对 `/launcher/v2/version` 的回答里的 SPT 版本号。
/// 4.0 是 `{"response":{"sptVersion":"…","eftVersion":"…"}}`，以后的版本 `response` 直接是文字。
pub fn version_in(body: &str) -> Option<String> {
    static VERSION: Lazy<Regex> = Lazy::new(|| Regex::new(r"\b\d+\.\d+\.\d+").unwrap());
    let value: Value = serde_json::from_str(body).ok()?;
    let answer = ["response", "Response"].iter().find_map(|k| value.get(k)).unwrap_or(&value);
    let text = match answer {
        Value::Object(map) => map.iter().find(|(k, _)| k.eq_ignore_ascii_case("sptVersion"))?.1.as_str()?,
        other => other.as_str()?,
    };
    VERSION.find(text).map(|m| m.as_str().to_string())
}

/// 问服务端一个地址，返回能用的协议和 `read` 从回答里读出来的内容。先试 https，再试 http。
pub async fn ask<T>(address: &str, path: &str, read: impl Fn(&str) -> Option<T>) -> Option<(&'static str, T)> {
    // 服务端用的是自己签的证书；局域网地址也不该走系统代理
    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .ok()?;
    for scheme in ["https", "http"] {
        // 不写这个请求头，服务端会返回压缩过的内容
        let request = client.get(format!("{scheme}://{address}{path}")).header("responsecompressed", "0");
        let Ok(answer) = request.send().await else { continue };
        let Ok(body) = answer.text().await else { continue };
        if let Some(found) = read(&body) {
            return Some((scheme, found));
        }
    }
    None
}

/// 连一下别的电脑上的服务端。`state`：ok 是 SPT 服务端 / other 有回应但不是 SPT / down 没有回应。
pub async fn probe(address: &str) -> (&'static str, String) {
    let connect = tokio::time::timeout(Duration::from_secs(4), tokio::net::TcpStream::connect(address)).await;
    if !matches!(connect, Ok(Ok(_))) {
        return ("down", String::new());
    }
    match ask(address, "/launcher/v2/version", version_in).await {
        Some((_, version)) => ("ok", version),
        None => ("other", String::new()),
    }
}

/// 测试连接的结果。`local` 是本机主端的 SPT 版本；认不全的（例如 4.1.x）不拿来比较。
pub async fn test(address: &str, local: &str) -> AppResult<Value> {
    let address = parse_address(address)?;
    if address.is_empty() {
        return Err(AppError::new("先填服务器的地址"));
    }
    let (state, version) = probe(&address).await;
    Ok(json!({ "address": address, "state": state, "version": version, "local": local, "same": same_version(&version, local) }))
}

/// 两边版本是否一样；有一边认不出来时返回空
fn same_version(remote: &str, local: &str) -> Option<bool> {
    let full = |v: &str| crate::compat::norm_ver(v).filter(|_| v.split('.').all(|p| p.parse::<u32>().is_ok()));
    Some(full(remote)? == full(local)?)
}

// ---------------------------------------------------------------- 给朋友的地址

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reach {
    pub name: &'static str,
    pub ip: String,
    /// 谁能用这个地址
    pub who: &'static str,
}

/// 一块网卡上的地址该不该告诉朋友。`about` 是网卡的名称和说明，`gateway`：有没有接到路由器。
fn reach(ip: Ipv4Addr, about: &str, gateway: bool) -> Option<Reach> {
    let about = about.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| about.contains(w));
    let made = |name, who| Some(Reach { name, ip: ip.to_string(), who });
    if ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() {
        return None;
    }
    const JOINED: &str = "加入了同一个虚拟局域网的朋友";
    for (word, name) in [("tailscale", "Tailscale"), ("zerotier", "ZeroTier"), ("radmin", "Radmin VPN"), ("hamachi", "Hamachi"), ("easytier", "EasyTier"), ("wireguard", "WireGuard")] {
        if about.contains(word) {
            return made(name, JOINED);
        }
    }
    // 虚拟机和代理软件的网卡，朋友连不到
    if has(&["hyper-v", "vethernet", "vmware", "virtualbox", "wsl", "docker", "loopback", "wintun", "tap-windows", "meta tunnel", "clash", "mihomo", "sing-box"]) {
        return None;
    }
    if ip.is_private() {
        return made("局域网", "同一个路由器下的朋友");
    }
    // 100.64.0.0/10 是运营商内网，198.18.0.0/15 是测试用地址，都不能从外面连进来
    let [a, b, ..] = ip.octets();
    if (a == 100 && (64..128).contains(&b)) || (a == 198 && (b & 0xfe) == 18) || !gateway {
        return None;
    }
    made("公网", "不在同一个网络里的朋友，要在防火墙里放行端口")
}

/// 朋友能用来连这台电脑的地址：局域网在前，然后是虚拟局域网。
pub fn reaches() -> Vec<Reach> {
    let mut list: Vec<Reach> = adapters().into_iter().filter_map(|(ip, about, gateway)| reach(ip, &about, gateway)).collect();
    list.sort_by_key(|r| match r.name { "局域网" => 0, "公网" => 2, _ => 1 });
    list.dedup();
    list
}

/// 正在使用的网卡：地址、名称和说明、有没有网关
fn adapters() -> Vec<(Ipv4Addr, String, bool)> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 32 * 1024;
    let mut out = Vec::new();
    for _ in 0..3 {
        // 按 u64 分配，保证结构体对齐
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        let code = unsafe { GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(first), &mut size) };
        if code == 111 {
            continue; // 缓冲区不够大，size 已经改成需要的大小
        }
        if code != 0 {
            break;
        }
        let mut next = first as *const IP_ADAPTER_ADDRESSES_LH;
        while let Some(adapter) = unsafe { next.as_ref() } {
            next = adapter.Next;
            if adapter.OperStatus != IfOperStatusUp {
                continue;
            }
            let about = unsafe {
                format!("{} {}", adapter.FriendlyName.to_string().unwrap_or_default(), adapter.Description.to_string().unwrap_or_default())
            };
            let gateway = !adapter.FirstGatewayAddress.is_null();
            let mut address = adapter.FirstUnicastAddress;
            while let Some(item) = unsafe { address.as_ref() } {
                address = item.Next;
                let raw = item.Address.lpSockaddr as *const SOCKADDR_IN;
                if let Some(v4) = unsafe { raw.as_ref() }.filter(|a| a.sin_family == AF_INET) {
                    let ip = Ipv4Addr::from(u32::from_be(unsafe { v4.sin_addr.S_un.S_addr }));
                    out.push((ip, about.clone(), gateway));
                }
            }
        }
        break;
    }
    out
}

// ---------------------------------------------------------------- 谁连着

/// 一条 TCP 连接，或者一个正在监听的端口
#[derive(Debug, Clone)]
struct Conn {
    pid: u32,
    listening: bool,
    /// 本机这一头的端口
    port: u16,
    local: IpAddr,
    remote: IpAddr,
}

/// 正连着本机服务端的别的电脑。`pids` 是服务端的进程。
/// 经本机上的内网穿透工具转进来的，看起来就是本机自己，认不出来。
pub fn guests(pids: &[u32]) -> Vec<IpAddr> {
    if pids.is_empty() { Vec::new() } else { visitors(&connections(), pids, |ip| is_here(&ip.to_string())) }
}

/// 只数连到服务端监听端口上的：服务端自己也会往外连（模组检查更新之类），那些不是朋友。
/// Headless 和本机的游戏是从本机连过来的，也不算。
fn visitors(rows: &[Conn], pids: &[u32], here: impl Fn(&IpAddr) -> bool) -> Vec<IpAddr> {
    let own: Vec<&Conn> = rows.iter().filter(|c| pids.contains(&c.pid)).collect();
    let open: Vec<u16> = own.iter().filter(|c| c.listening).map(|c| c.port).collect();
    let mut out: Vec<IpAddr> =
        own.iter().filter(|c| !c.listening && open.contains(&c.port) && c.remote != c.local).map(|c| c.remote).collect();
    out.sort();
    out.dedup();
    out.retain(|ip| !here(ip));
    out
}

/// 本机现在的 TCP 连接和监听端口。读不到时为空
fn connections() -> Vec<Conn> {
    use windows::Win32::NetworkManagement::IpHelper::{
        MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, MIB_TCP_STATE_ESTAB, MIB_TCP_STATE_LISTEN,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
    // 正在建立、正在断开的不要
    let listening = |state: u32| match state as i32 {
        s if s == MIB_TCP_STATE_LISTEN.0 => Some(true),
        s if s == MIB_TCP_STATE_ESTAB.0 => Some(false),
        _ => None,
    };
    let port = |raw: u32| u16::from_be(raw as u16);
    let v4 = |raw: u32| IpAddr::V4(Ipv4Addr::from(raw.to_ne_bytes()));
    let v6 = |raw: [u8; 16]| {
        let ip = Ipv6Addr::from(raw);
        ip.to_ipv4_mapped().map_or(IpAddr::V6(ip), IpAddr::V4)
    };
    let mut out = Vec::new();
    for r in tcp_rows::<MIB_TCPROW_OWNER_PID>(AF_INET.0 as u32) {
        if let Some(listening) = listening(r.dwState) {
            out.push(Conn { pid: r.dwOwningPid, listening, port: port(r.dwLocalPort), local: v4(r.dwLocalAddr), remote: v4(r.dwRemoteAddr) });
        }
    }
    for r in tcp_rows::<MIB_TCP6ROW_OWNER_PID>(AF_INET6.0 as u32) {
        if let Some(listening) = listening(r.dwState) {
            out.push(Conn { pid: r.dwOwningPid, listening, port: port(r.dwLocalPort), local: v6(r.ucLocalAddr), remote: v6(r.ucRemoteAddr) });
        }
    }
    out
}

/// 系统的 TCP 连接表：开头是条数（u32），后面紧跟着每一条。`T` 必须是 `family` 对应的那种
fn tcp_rows<T: Copy>(family: u32) -> Vec<T> {
    use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, TCP_TABLE_OWNER_PID_ALL};
    let mut size: u32 = 64 * 1024;
    for _ in 0..4 {
        let mut buffer = vec![0u8; size as usize];
        let code = unsafe { GetExtendedTcpTable(Some(buffer.as_mut_ptr().cast()), &mut size, false, family, TCP_TABLE_OWNER_PID_ALL, 0) };
        if code == 122 {
            continue; // 缓冲区不够大，size 已经改成需要的大小
        }
        if code != 0 {
            break;
        }
        let count = u32::from_ne_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]) as usize;
        let fits = (buffer.len() - 4) / std::mem::size_of::<T>();
        let first = unsafe { buffer.as_ptr().add(4) }.cast::<T>();
        return (0..count.min(fits)).map(|i| unsafe { first.add(i).read_unaligned() }).collect();
    }
    Vec::new()
}

// ---------------------------------------------------------------- 共享文件夹

/// `\\电脑名\共享\…` 里的电脑名；不是网络路径时返回空
fn unc_host(path: &str) -> Option<&str> {
    let host = path.strip_prefix(r"\\")?.split('\\').next()?;
    (!host.is_empty() && host != "?" && host != ".").then_some(host)
}

/// 这个文件夹实际在别的电脑上时，返回它的网络路径。映射成盘符的、经符号链接指过去的也认得出来；
/// 用网络路径写的本机文件夹不算。
pub fn share_of(path: &Path) -> Option<String> {
    let text = path.to_string_lossy().replace('/', "\\");
    // 写的就是网络路径时不用去访问它，那台电脑关着的话要等很久
    let real = if unc_host(&text).is_some() { text } else { real_path(path).to_string_lossy().replace('/', "\\") };
    if let Some(host) = unc_host(&real) {
        return (!host.to_lowercase().starts_with("wsl") && !is_here(host)).then_some(real);
    }
    // 网络盘断开时解析不出实际位置，只能看盘符的种类
    let drive = real.get(..2).filter(|d| d.ends_with(':'))?;
    let root: Vec<u16> = format!("{drive}\\").encode_utf16().chain([0]).collect();
    const DRIVE_REMOTE: u32 = 4;
    let kind = unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(windows::core::PCWSTR(root.as_ptr())) };
    (kind == DRIVE_REMOTE).then_some(real)
}

/// 设为游戏目录之前检查，在别的电脑上时返回给用户看的原因。
pub fn refuse_share(path: &Path) -> AppResult<()> {
    match share_of(path) {
        Some(real) => Err(AppError::new(format!(
            "这个文件夹在别的电脑上（{real}），不能设为游戏目录：从这里启动的话，服务端会在本机运行，读写的却是那台电脑上的存档。"
        ))),
        None => Ok(()),
    }
}

/// 这个地址是不是本机。局域网和虚拟局域网的地址，看系统会不会用它自己来连（只选路，不发数据）
pub fn is_here(host: &str) -> bool {
    let host = host.trim_matches(|c| c == '[' || c == ']');
    let Ok(ip) = host.parse::<IpAddr>() else {
        return host.eq_ignore_ascii_case("localhost") || std::env::var("COMPUTERNAME").is_ok_and(|n| n.eq_ignore_ascii_case(host));
    };
    if ip.is_loopback() || ip.is_unspecified() {
        return true;
    }
    let any = if ip.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    std::net::UdpSocket::bind(any).and_then(|s| s.connect((ip, 9)).and_then(|()| s.local_addr())).is_ok_and(|a| a.ip() == ip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_other_computers_on_the_servers_port_are_guests() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let row = |pid, listening, port, local: &str, remote: &str| Conn { pid, listening, port, local: ip(local), remote: ip(remote) };
        let rows = [
            row(7, true, 6969, "0.0.0.0", "0.0.0.0"),
            row(7, false, 6969, "192.168.1.20", "192.168.1.35"),
            row(7, false, 6969, "192.168.1.20", "192.168.1.35"), // 同一个朋友开了两条连接
            row(7, false, 6969, "100.101.102.103", "100.101.102.7"),
            row(7, false, 6969, "127.0.0.1", "127.0.0.1"),       // 本机的 Headless
            row(7, false, 6969, "192.168.1.20", "192.168.1.20"), // 本机的游戏，填的是局域网地址
            row(7, false, 6969, "192.168.1.20", "100.101.102.103"), // 本机的另一个地址
            row(7, false, 51234, "192.168.1.20", "203.0.113.9"), // 服务端自己往外连
            row(8, false, 6969, "192.168.1.20", "192.168.1.36"), // 别的程序
        ];
        let here = |x: &IpAddr| x.is_loopback() || *x == ip("192.168.1.20") || *x == ip("100.101.102.103");
        assert_eq!(visitors(&rows, &[7], here), [ip("100.101.102.7"), ip("192.168.1.35")]);
        assert!(visitors(&rows, &[9], here).is_empty() && guests(&[]).is_empty());
    }

    #[test]
    fn reads_the_systems_connection_table() {
        let me = std::process::id();
        for at in ["127.0.0.1:0", "[::1]:0"] {
            let Ok(server) = std::net::TcpListener::bind(at) else { continue }; // 关掉了 IPv6
            let to = server.local_addr().unwrap();
            let _client = std::net::TcpStream::connect(to).unwrap();
            let _accepted = server.accept().unwrap();
            let rows = connections();
            assert!(rows.iter().any(|c| c.pid == me && c.listening && c.port == to.port()), "{at}");
            assert!(rows.iter().any(|c| c.pid == me && !c.listening && c.port == to.port() && c.remote == to.ip()), "{at}");
        }
        assert!(guests(&[me]).is_empty(), "本机自己连的不算");
    }

    #[test]
    fn reads_addresses_the_way_people_type_them() {
        let ok = |s: &str| parse_address(s).unwrap();
        assert_eq!(ok("192.168.1.20"), "192.168.1.20:6969");
        assert_eq!(ok("  https://192.168.1.20:6970/launcher "), "192.168.1.20:6970");
        assert_eq!(ok("HTTP://game-server"), "game-server:6969");
        assert_eq!(ok("play.example.com：7000"), "play.example.com:7000", "中文冒号");
        assert_eq!(ok("fd7a::1"), "[fd7a::1]:6969");
        assert_eq!(ok("[fd7a::1]:7000"), "[fd7a::1]:7000");
        assert_eq!(ok("  "), "");
        for bad in ["192.168.1", "192.168.1.256", "a b", "host:0", "host:70000", "host:abc", "1.2.3.4:5:6", "[fd7a::1", "我的电脑", "user@host"] {
            assert!(parse_address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn finds_the_version_in_each_servers_answer() {
        assert_eq!(version_in(r#"{"response":{"sptVersion":"4.0.13","eftVersion":"0.16.9.40087"}}"#).as_deref(), Some("4.0.13"));
        assert_eq!(version_in(r#"{"response":"SPT 4.1.5 - BLEEDINGEDGE"}"#).as_deref(), Some("4.1.5"));
        assert_eq!(version_in(r#"{"err":404,"errmsg":"UNHANDLED RESPONSE 1.2.3"}"#), None, "别的程序");
        assert_eq!(version_in("<html>1.2.3</html>"), None);
        assert_eq!((same_version("4.1.5", "4.1.5"), same_version("4.1.6", "4.1.5")), (Some(true), Some(false)));
        assert_eq!((same_version("4.1.5", "4.1.x"), same_version("4.1.5", "")), (None, None), "本机版本认不全，不能说不一样");
    }

    /// 起一个本机的假服务端：`body` 是它的回答
    async fn serve(body: &'static str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buffer = [0u8; 2048];
                    let n = stream.read(&mut buffer).await.unwrap_or(0);
                    let asked = String::from_utf8_lossy(&buffer[..n]).to_lowercase();
                    if asked.starts_with("get /launcher/v2/version") && asked.contains("responsecompressed: 0") {
                        let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                    }
                });
            }
        });
        address
    }

    #[tokio::test]
    async fn tells_a_server_from_silence_and_from_other_programs() {
        let spt = serve(r#"{"response":"4.1.6"}"#).await;
        let r = test(&format!("http://{spt}/"), "4.1.5").await.unwrap();
        assert_eq!((r["state"].as_str(), r["version"].as_str(), r["same"].as_bool()), (Some("ok"), Some("4.1.6"), Some(false)));
        assert_eq!(r["address"], json!(spt));
        assert_eq!(probe(&serve("hello").await).await.0, "other");
        let free = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap().local_addr().unwrap().to_string();
        assert_eq!(probe(&free).await.0, "down");
        assert!(test(" ", "").await.is_err());
    }

    #[test]
    fn only_lists_addresses_friends_can_use() {
        let name = |ip: &str, about: &str, gw: bool| reach(ip.parse().unwrap(), about, gw).map(|r| r.name);
        assert_eq!(name("192.168.1.20", "以太网 Realtek PCIe GbE", true), Some("局域网"));
        assert_eq!(name("100.101.102.103", "Tailscale Tailscale Tunnel", false), Some("Tailscale"));
        assert_eq!(name("10.147.17.5", "ZeroTier One [x] ZeroTier Virtual Port", false), Some("ZeroTier"));
        assert_eq!(name("26.1.2.3", "Radmin VPN Famatech Radmin VPN Ethernet Adapter", false), Some("Radmin VPN"));
        assert_eq!(name("172.28.0.1", "vEthernet (WSL) Hyper-V Virtual Ethernet Adapter", false), None);
        assert_eq!(name("198.18.0.1", "Meta Meta Tunnel", true), None);
        assert_eq!(name("100.70.1.2", "WLAN", true), None, "运营商内网");
        assert_eq!(name("169.254.3.4", "以太网", false), None);
        assert_eq!(name("127.0.0.1", "Loopback", false), None);
        // 真实网卡：能读出来，也不会混进本机回环地址
        assert!(reaches().iter().all(|r| !r.ip.starts_with("127.")));
    }

    #[test]
    fn spots_folders_on_other_computers() {
        assert_eq!(unc_host(r"\\GAME-SERVER\Games\SPT"), Some("GAME-SERVER"));
        assert_eq!((unc_host(r"\\?\D:\SPT"), unc_host(r"D:\SPT")), (None, None));
        let far = r"\\203.0.113.7\Games";
        assert_eq!(share_of(Path::new(far)).as_deref(), Some(far));
        assert!(refuse_share(Path::new(far)).unwrap_err().error.contains(far));
        assert_eq!(share_of(Path::new(r"\\127.0.0.1\Games")), None, "本机自己的共享");
        assert_eq!(share_of(Path::new(r"\\wsl.localhost\Ubuntu\srv")), None);
        assert_eq!(share_of(&std::env::temp_dir()), None);
    }
}
