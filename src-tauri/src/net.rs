//! Renstek Server ile konuşma: ağda bulma, sürüm listesi, dosya indirme (PMS ve POS uygulamalarıyla aynı kod).
use serde::Serialize;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const DEFAULT_PORT: u16 = 3000;

#[derive(Serialize, Clone)]
pub struct Found {
    pub url: String,
    pub version: String,
    pub clients: u64,
    pub name: String,
}

/// Çok küçük HTTP/1.0 GET (yalnızca yerel ağdaki Renstek Server ile konuşmak için).
pub async fn get(addr: SocketAddr, path: &str, wait: Duration) -> Option<String> {
    let mut s = tokio::time::timeout(wait, TcpStream::connect(addr)).await.ok()?.ok()?;
    let req = format!("GET {path} HTTP/1.0\r\nHost: {addr}\r\nUser-Agent: renstek-shell\r\nConnection: close\r\n\r\n");
    tokio::time::timeout(wait, s.write_all(req.as_bytes())).await.ok()?.ok()?;
    let mut buf = Vec::new();
    tokio::time::timeout(wait * 2, s.read_to_end(&mut buf)).await.ok()?.ok()?;
    let text = String::from_utf8_lossy(&buf).to_string();
    let (head, body) = text.split_once("\r\n\r\n")?;
    head.starts_with("HTTP/1.").then_some(())?;
    head.split_whitespace().nth(1).filter(|c| *c == "200")?;
    Some(body.to_string())
}

/// Adreste Renstek Server var mı? Varsa sürümünü ve işletme adını döndürür.
async fn probe(addr: SocketAddr, wait: Duration) -> Option<Found> {
    let body = get(addr, "/api/health", wait).await?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    (v.get("app")?.as_str()? == "renstek-server").then_some(())?;
    let name = match get(addr, "/api/setup", wait).await.and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()) {
        Some(s) => s.get("name").and_then(|n| n.as_str()).unwrap_or("").to_string(),
        None => String::new(),
    };
    Some(Found {
        url: format!("http://{addr}"),
        version: v.get("version").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        clients: v.get("clients").and_then(|x| x.as_u64()).unwrap_or(0),
        name,
    })
}

/// "192.168.1.40", "192.168.1.40:3000", "http://pi.local:3000/renstek-pos/" → soket adresi
pub async fn parse_addr(input: &str) -> Result<SocketAddr, String> {
    let s = input.trim();
    let s = s.strip_prefix("http://").or_else(|| s.strip_prefix("https://")).unwrap_or(s);
    let host = s.split('/').next().unwrap_or("").trim();
    if host.is_empty() { return Err("Sunucu adresini yazın (ör. 192.168.1.40)".into()); }
    let with_port = if host.rsplit_once(':').map(|(_, p)| p.parse::<u16>().is_ok()).unwrap_or(false) { host.to_string() } else { format!("{host}:{DEFAULT_PORT}") };
    tokio::net::lookup_host(with_port.clone()).await.map_err(|_| format!("{host} bulunamadı"))?
        .find(|a| a.is_ipv4()).ok_or_else(|| format!("{host} bulunamadı"))
}

/// Girilen adresi dener.
#[tauri::command]
pub async fn check(addr: String) -> Result<Found, String> {
    let sa = parse_addr(&addr).await?;
    match probe(sa, Duration::from_millis(2500)).await {
        Some(mut f) => {
            // kullanıcının yazdığı ad (ör. pi.local) korunur
            let s = addr.trim();
            let s = s.strip_prefix("http://").or_else(|| s.strip_prefix("https://")).unwrap_or(s);
            let host = s.split('/').next().unwrap_or("");
            f.url = if host.contains(':') { format!("http://{host}") } else { format!("http://{host}:{}", sa.port()) };
            Ok(f)
        }
        None => Err(format!("{sa} adresinde Renstek Server yanıt vermiyor. Sunucu açık mı, aynı ağda mısınız?")),
    }
}

/// Bu cihazın bağlı olduğu yerel ağları (/24) tarar ve Renstek Server'ları bulur.
#[tauri::command]
pub async fn scan(port: Option<u16>) -> Vec<Found> {
    let port = port.unwrap_or(DEFAULT_PORT);
    let mut targets: Vec<Ipv4Addr> = vec![Ipv4Addr::LOCALHOST];
    for i in if_addrs::get_if_addrs().unwrap_or_default() {
        if i.is_loopback() { continue; }
        let IpAddr::V4(ip) = i.ip() else { continue };
        if !ip.is_private() { continue; }   // yalnızca yerel ağ (192.168.x, 10.x, 172.16–31.x)
        let o = ip.octets();
        for h in 1..=254u8 { let t = Ipv4Addr::new(o[0], o[1], o[2], h); if !targets.contains(&t) { targets.push(t); } }
    }
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(96));
    let tasks = targets.into_iter().map(|ip| {
        let sem = sem.clone();
        async move {
            let _p = sem.acquire().await.ok()?;
            probe(SocketAddr::new(IpAddr::V4(ip), port), Duration::from_millis(600)).await
        }
    });
    let mut found: Vec<Found> = futures_util::future::join_all(tasks).await.into_iter().flatten().collect();
    // aynı sunucu hem 127.0.0.1 hem ağ adresiyle bulunursa ağ adresini göster (telefonlar onu kullanır)
    if found.len() > 1 { found.retain(|f| !f.url.starts_with("http://127.0.0.1")); }
    found
}

/// "1.10.2" > "1.9.0"; numaralar 0.1.0'dan yeniden başladığı için 0.x.y, eski 1.x.y'den yenidir
pub fn newer(a: &str, b: &str) -> bool {
    let p = |v: &str| { let v = v.split('.').map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>(); (v[0] == 0 && v.get(1).is_some_and(|m| *m > 0), v) };
    p(a) > p(b)
}

/// Dosyayı HTTP/1.0 ile indirir; ilerlemeyi "progress" olayıyla ({app, p: 0–100}) bildirir.
pub async fn download(app: &AppHandle, id: &str, url: &str, to: &std::path::Path) -> Result<(), String> {
    let rest = url.strip_prefix("http://").ok_or("Yalnızca http adresleri desteklenir")?;
    let (host, path) = rest.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap_or((rest, "/".into()));
    let sa = parse_addr(host).await?;
    let mut s = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(sa)).await.map_err(|_| "Sunucuya bağlanılamadı")?.map_err(|e| e.to_string())?;
    s.write_all(format!("GET {path} HTTP/1.0\r\nHost: {host}\r\nUser-Agent: renstek-shell\r\nConnection: close\r\n\r\n").as_bytes()).await.map_err(|e| e.to_string())?;
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if s.read(&mut b).await.map_err(|e| e.to_string())? == 0 || head.len() > 16384 { return Err("Sunucu yanıtı okunamadı".into()); }
        head.push(b[0]);
    }
    let head = String::from_utf8_lossy(&head).to_lowercase();
    if head.split_whitespace().nth(1) != Some("200") { return Err(format!("Dosya indirilemedi ({})", head.lines().next().unwrap_or(""))); }
    let total: u64 = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
    let mut f = tokio::fs::File::create(to).await.map_err(|e| e.to_string())?;
    let (mut done, mut last, mut buf) = (0u64, u64::MAX, vec![0u8; 64 * 1024]);
    loop {
        let n = tokio::time::timeout(Duration::from_secs(30), s.read(&mut buf)).await.map_err(|_| "İndirme zaman aşımına uğradı")?.map_err(|e| e.to_string())?;
        if n == 0 { break; }
        f.write_all(&buf[..n]).await.map_err(|e| e.to_string())?;
        done += n as u64;
        if total > 0 { let p = done * 100 / total; if p != last { last = p; let _ = app.emit("progress", serde_json::json!({ "app": id, "p": p })); } }
    }
    f.flush().await.map_err(|e| e.to_string())?;
    if total > 0 && done != total { return Err("İndirme yarım kaldı, tekrar deneyin".into()); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(newer("0.2.0", "0.1.9") && newer("0.1.10", "0.1.9") && !newer("0.1.0", "0.1.0"));
        assert!(newer("0.9.2", "1.1.1") && !newer("1.1.1", "0.9.2"));   // 0.x.y, eski 1.x.y'den yenidir
    }
}
