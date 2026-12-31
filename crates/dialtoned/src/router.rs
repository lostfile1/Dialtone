//! Asking the router at home to let visitors in, in the two ways most of
//! them understand: NAT-PMP, and UPnP. The opening is lent for an hour at a
//! time, renewed while the world runs, and given back when it stops.

use crate::Turn;
use crate::pass::Reach;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LEASE: u32 = 3600;
const RENEW: Duration = Duration::from_secs(20 * 60);
const SSDP: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(239, 255, 255, 250), 1900);

/// What was opened, so it can be closed again.
#[derive(Clone, Debug, PartialEq)]
enum Way {
    Pmp { gateway: SocketAddrV4, port: u16 },
    Upnp { service: Service, port: u16 },
}
static OPEN: Mutex<Option<Way>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq)]
struct Service {
    at: SocketAddrV4,
    path: String,
    kind: String,
}

pub fn keep_open(port: u16, reach: Reach) {
    let mut wait = Duration::from_secs(30);
    loop {
        let r = gateway().and_then(|g| pmp(SocketAddrV4::new(g, 5351), port)).or_else(|| upnp(SSDP, port));
        match r {
            Some((out, way)) => {
                *OPEN.held() = Some(way);
                if shared(*out.ip()) {
                    reach.set(false, "", "Your router let us in, but it has no address of its own on the internet: your provider shares one among several homes. People can still come through another world.");
                } else {
                    reach.set(true, &out.to_string(), "");
                }
                wait = Duration::from_secs(30);
                std::thread::sleep(RENEW);
            }
            None => {
                reach.set(false, "", &format!("Your router didn't agree to let visitors in. Turn on UPnP in its settings, have it pass on port {port} yourself, or let people come through another world."));
                std::thread::sleep(wait);
                wait = (wait * 2).min(RENEW);
            }
        }
    }
}

/// Give the opening back. Quick, as somebody is waiting for us to stop.
pub fn close() {
    match OPEN.lock().ok().and_then(|mut o| o.take()) {
        Some(Way::Pmp { gateway, port }) => {
            let mut m = [0u8; 12];
            m[1] = 2;
            m[4..6].copy_from_slice(&port.to_be_bytes());
            let _ = pmp_ask(gateway, &m, 1);
        }
        Some(Way::Upnp { service, port }) => {
            let _ = soap(&service, "DeletePortMapping", &format!("<NewRemoteHost></NewRemoteHost><NewExternalPort>{port}</NewExternalPort><NewProtocol>TCP</NewProtocol>"));
        }
        None => {}
    }
}

/// Not an address others can call: the router is itself behind another.
fn shared(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private() || ip.is_loopback() || ip.is_unspecified() || ip.is_link_local() || (o[0] == 100 && o[1] & 0xc0 == 64) || (o[0] == 192 && o[1] == 0 && o[2] == 0)
}

fn gateway() -> Option<Ipv4Addr> {
    std::fs::read_to_string("/proc/net/route").ok()?.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        let gw = u32::from_str_radix(f.get(2)?, 16).ok()?;
        (f[1] == "00000000" && gw != 0).then(|| Ipv4Addr::from(gw.to_ne_bytes()))
    })
}

// ---- NAT-PMP ----

fn pmp_ask(gateway: SocketAddrV4, m: &[u8], tries: u32) -> Option<Vec<u8>> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect(gateway).ok()?;
    let mut b = [0u8; 64];
    for n in 0..tries {
        s.set_read_timeout(Some(Duration::from_millis(250 << n))).ok()?;
        s.send(m).ok()?;
        if let Ok(n) = s.recv(&mut b) {
            // version 0, our question + 128, and no error
            return (n >= 12 && b[0] == 0 && b[1] == m[1] + 128 && b[2..4] == [0, 0]).then(|| b[..n].to_vec());
        }
    }
    None
}

fn pmp(gateway: SocketAddrV4, port: u16) -> Option<(SocketAddrV4, Way)> {
    let a = pmp_ask(gateway, &[0, 0], 3)?;
    let ip = Ipv4Addr::new(a[8], a[9], a[10], a[11]);
    let mut m = vec![0, 2, 0, 0];
    m.extend(port.to_be_bytes());
    m.extend(port.to_be_bytes());
    m.extend(LEASE.to_be_bytes());
    let a = pmp_ask(gateway, &m, 3).filter(|a| a.len() >= 16 && a[8..10] == port.to_be_bytes())?;
    // it may have chosen another door than we asked for
    let out = u16::from_be_bytes([a[10], a[11]]);
    Some((SocketAddrV4::new(ip, out), Way::Pmp { gateway, port }))
}

// ---- UPnP ----

fn upnp(search: SocketAddrV4, port: u16) -> Option<(SocketAddrV4, Way)> {
    for (service, me) in find(search) {
        let Some(ip) = soap(&service, "GetExternalIPAddress", "").ok().and_then(|r| tag(&r, "NewExternalIPAddress")?.parse::<Ipv4Addr>().ok()) else { continue };
        let mut lease = LEASE;
        let mut out = port;
        // another program may have that door already, and some routers only
        // lend for good
        for _ in 0..6 {
            let r = soap(&service, "AddPortMapping", &format!("<NewRemoteHost></NewRemoteHost><NewExternalPort>{out}</NewExternalPort><NewProtocol>TCP</NewProtocol><NewInternalPort>{port}</NewInternalPort><NewInternalClient>{me}</NewInternalClient><NewEnabled>1</NewEnabled><NewPortMappingDescription>Dialtone</NewPortMappingDescription><NewLeaseDuration>{lease}</NewLeaseDuration>"));
            match r {
                Ok(_) => return Some((SocketAddrV4::new(ip, out), Way::Upnp { service, port: out })),
                Err(e) if e.contains(">725<") && lease != 0 => lease = 0,
                Err(e) if e.contains(">718<") => out = out.checked_add(1)?,
                Err(_) => break,
            }
        }
    }
    None
}

/// Routers that answer, with our own address as each of them sees it.
fn find(search: SocketAddrV4) -> Vec<(Service, IpAddr)> {
    let mut found: Vec<(Service, IpAddr)> = vec![];
    let Ok(s) = UdpSocket::bind("0.0.0.0:0") else { return found };
    for st in ["urn:schemas-upnp-org:device:InternetGatewayDevice:1", "urn:schemas-upnp-org:device:InternetGatewayDevice:2"] {
        let _ = s.send_to(format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {st}\r\n\r\n").as_bytes(), search);
    }
    let end = Instant::now() + Duration::from_secs(3);
    let mut asked = vec![];
    while let Some(left) = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
        let _ = s.set_read_timeout(Some(left));
        let mut b = [0u8; 2048];
        let Ok((n, SocketAddr::V4(who))) = s.recv_from(&mut b) else { break };
        let text = String::from_utf8_lossy(&b[..n]).into_owned();
        let Some(url) = text.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case("location")).map(|(_, v)| v.trim().to_string())) else { continue };
        if asked.len() >= 8 || asked.contains(&url) {
            continue;
        }
        asked.push(url.clone());
        // it may only send us to itself, never to some other machine
        let Some((at, path)) = place(&url).filter(|(a, _)| a.ip() == who.ip()) else { continue };
        let Ok((page, me)) = http(at, &format!("GET {path} HTTP/1.1\r\nHost: {at}\r\nConnection: close\r\n\r\n")) else { continue };
        if let Some(service) = service(&page, at) {
            found.push((service, me));
            break;
        }
    }
    found
}

fn place(url: &str) -> Option<(SocketAddrV4, String)> {
    let r = url.strip_prefix("http://")?;
    let (host, path) = r.find('/').map_or((r, "/"), |i| r.split_at(i));
    let at = host.parse().ok().or_else(|| Some(SocketAddrV4::new(host.parse().ok()?, 80)))?;
    fits(path).then(|| (at, path.into()))
}

/// A path that can't smuggle anything else into a request.
fn fits(path: &str) -> bool {
    path.len() < 500 && path.bytes().all(|b| (33..127).contains(&b))
}

fn tag(page: &str, name: &str) -> Option<String> {
    let from = page.find(&format!("<{name}>"))? + name.len() + 2;
    let to = page[from..].find(&format!("</{name}>"))?;
    Some(page[from..from + to].trim().to_string())
}

fn service(page: &str, at: SocketAddrV4) -> Option<Service> {
    page.split("<service>").skip(1).find_map(|s| {
        let kind = tag(s, "serviceType").filter(|k| (k.contains(":WANIPConnection:") || k.contains(":WANPPPConnection:")) && fits(k) && !k.contains(['<', '"', '&']))?;
        let url = tag(s, "controlURL")?;
        let (at, path) = if url.contains("://") { place(&url).filter(|(a, _)| a.ip() == at.ip())? } else { (at, format!("/{}", url.trim_start_matches('/'))) };
        fits(&path).then_some(Service { at, path, kind })
    })
}

fn soap(s: &Service, what: &str, args: &str) -> Result<String, String> {
    let body = format!("<?xml version=\"1.0\"?>\r\n<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{what} xmlns:u=\"{}\">{args}</u:{what}></s:Body></s:Envelope>\r\n", s.kind);
    let r = http(s.at, &format!("POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: text/xml; charset=\"utf-8\"\r\nSOAPAction: \"{}#{what}\"\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", s.path, s.at, s.kind, body.len())).map_err(|e| e.to_string())?.0;
    if r.lines().next().is_some_and(|l| l.split_whitespace().nth(1) == Some("200")) { Ok(r) } else { Err(r) }
}

/// Ask, and read the answer to its end, within limits.
fn http(at: SocketAddrV4, ask: &str) -> std::io::Result<(String, IpAddr)> {
    let mut s = TcpStream::connect_timeout(&at.into(), Duration::from_secs(2))?;
    let me = s.local_addr()?.ip();
    s.set_write_timeout(Some(Duration::from_secs(2)))?;
    s.set_read_timeout(Some(Duration::from_secs(2)))?;
    s.write_all(ask.as_bytes())?;
    let (mut all, mut b) = (vec![], [0u8; 4096]);
    let end = Instant::now() + Duration::from_secs(4);
    while all.len() < 256 << 10 && Instant::now() < end && !complete(&all) {
        match s.read(&mut b) {
            Ok(0) | Err(_) => break,
            Ok(n) => all.extend_from_slice(&b[..n]),
        }
    }
    Ok((String::from_utf8_lossy(&all).into_owned(), me))
}

/// Some routers keep the line open whatever they are asked.
fn complete(all: &[u8]) -> bool {
    let Some(i) = all.windows(4).position(|w| w == b"\r\n\r\n") else { return false };
    let head = String::from_utf8_lossy(&all[..i]).to_lowercase();
    head.lines().find_map(|l| l.strip_prefix("content-length:")?.trim().parse::<usize>().ok()).is_some_and(|n| all.len() >= i + 4 + n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_nobody_can_call() {
        for a in ["10.0.0.1", "100.64.3.4", "192.168.1.1", "0.0.0.0"] {
            assert!(shared(a.parse().unwrap()), "{a}");
        }
        for a in ["100.128.0.1", "203.0.113.9", "8.8.8.8"] {
            assert!(!shared(a.parse().unwrap()), "{a}");
        }
    }

    #[test]
    fn reads_a_description() {
        let at: SocketAddrV4 = "192.168.1.1:5000".parse().unwrap();
        let page = "<service><serviceType>urn:schemas-upnp-org:service:WANCommonInterfaceConfig:1</serviceType><controlURL>/no</controlURL></service><service>\n<serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>ctl/IPConn</controlURL></service>";
        assert_eq!(service(page, at).unwrap().path, "/ctl/IPConn");
        let away = page.replace("ctl/IPConn", "http://192.168.1.77/x");
        assert!(service(&away, at).is_none(), "sent to another machine");
        assert!(place("http://192.168.1.1/a\r\nX: y").is_none());
        assert!(place("https://192.168.1.1/a").is_none());
    }

    #[test]
    fn router_that_only_speaks_nat_pmp() {
        let r = UdpSocket::bind("127.0.0.1:0").unwrap();
        let SocketAddr::V4(at) = r.local_addr().unwrap() else { panic!() };
        std::thread::spawn(move || {
            let mut b = [0u8; 64];
            while let Ok((_, who)) = r.recv_from(&mut b) {
                let a: Vec<u8> = if b[1] == 0 { vec![0, 128, 0, 0, 0, 0, 0, 1, 203, 0, 113, 9] } else { vec![0, 130, 0, 0, 0, 0, 0, 1, b[4], b[5], 0x20, 0, 0, 0, 14, 16] };
                r.send_to(&a, who).unwrap();
            }
        });
        let (out, way) = pmp(at, 4040).unwrap();
        assert_eq!(out.to_string(), "203.0.113.9:8192");
        assert_eq!(way, Way::Pmp { gateway: at, port: 4040 });
    }
}
