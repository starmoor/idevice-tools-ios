use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::error::{IdtError, IdtResult};

const MDNS_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;

pub const SERVICE_REMOTE_PAIRING: &str = "_remotepairing._tcp.local";
pub const SERVICE_APPLE_MOBDEV2: &str = "_apple-mobdev2._tcp.local";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LanDevice {
    pub name: String,
    pub service_type: String,
    pub protocol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    pub port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipv4: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipv6: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub txt: Vec<String>,
}

fn normalize_domain(raw: &str) -> String {
    raw.trim().trim_end_matches('.').to_string()
}

fn normalize_service_type(raw: &str) -> Option<String> {
    let s = normalize_domain(raw);
    if s.is_empty() {
        return None;
    }
    if s.to_ascii_lowercase().ends_with(".local") {
        Some(s)
    } else {
        Some(format!("{s}.local"))
    }
}

fn classify_protocol(service_type: &str) -> String {
    let lc = service_type.to_ascii_lowercase();
    if lc.starts_with("_remotepairing._tcp") {
        "remotepairing".into()
    } else if lc.starts_with("_apple-mobdev2._tcp") {
        "lockdown".into()
    } else {
        "other".into()
    }
}

/// Encodes a standard mDNS query packet with the QU (unicast response) bit set
/// so responders reply directly to our ephemeral UDP port without binding :5353.
fn build_mdns_query(qname: &str, qtype: u16, tx_id: u16) -> Option<Vec<u8>> {
    let clean = normalize_domain(qname);
    if clean.is_empty() {
        return None;
    }
    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&tx_id.to_be_bytes());
    pkt.extend_from_slice(&[0x00, 0x00]); // Standard query
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT = 1
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ANCOUNT = 0
    pkt.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT = 0
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT = 0

    for label in clean.split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty() || bytes.len() > 63 {
            return None;
        }
        pkt.push(bytes.len() as u8);
        pkt.extend_from_slice(bytes);
    }
    pkt.push(0); // Root label
    pkt.extend_from_slice(&qtype.to_be_bytes());
    pkt.extend_from_slice(&[0x80, 0x01]); // IN class + QU bit (0x8001)
    Some(pkt)
}

/// Parses a DNS name with RFC 1035 compression pointer support.
fn parse_dns_name(buf: &[u8], start: usize) -> Option<(String, usize)> {
    let mut labels = Vec::new();
    let mut pos = start;
    let mut end_offset = 0usize;
    let mut jumped = false;
    let mut jumps = 0u8;
    let mut total_len = 0usize;

    while pos < buf.len() {
        let c = buf[pos];
        if c == 0 {
            if !jumped {
                end_offset = pos + 1;
            }
            return Some((labels.join("."), end_offset));
        }
        if (c & 0xC0) == 0xC0 {
            if pos + 1 >= buf.len() || jumps >= 16 {
                return None;
            }
            let ptr = (((c & 0x3F) as usize) << 8) | (buf[pos + 1] as usize);
            if ptr >= buf.len() {
                return None;
            }
            if !jumped {
                end_offset = pos + 2;
                jumped = true;
            }
            pos = ptr;
            jumps += 1;
            continue;
        }
        if (c & 0xC0) != 0 {
            return None;
        }
        let len = c as usize;
        pos += 1;
        if pos + len > buf.len() {
            return None;
        }
        total_len += len + 1;
        if total_len > 255 {
            return None;
        }
        labels.push(String::from_utf8_lossy(&buf[pos..pos + len]).into_owned());
        pos += len;
    }
    None
}

#[derive(Default)]
struct DiscoveryState {
    /// lowercase full instance name -> (full_name, display_name, service_type)
    instances: HashMap<String, (String, String, String)>,
    /// lowercase full instance name -> (target_host, port)
    srvs: HashMap<String, (String, u16)>,
    /// lowercase full instance name -> TXT strings
    txts: HashMap<String, Vec<String>>,
    /// lowercase host -> IPv4
    a_records: HashMap<String, String>,
    /// lowercase host -> IPv6
    aaaa_records: HashMap<String, String>,
}

impl DiscoveryState {
    fn ingest_packet(&mut self, buf: &[u8]) {
        if buf.len() < 12 {
            return;
        }
        // Require QR = 1 (DNS response)
        if (buf[2] & 0x80) == 0 {
            return;
        }
        let qdcount = u16::from_be_bytes([buf[4], buf[5]]) as usize;
        let ancount = u16::from_be_bytes([buf[6], buf[7]]) as usize;
        let nscount = u16::from_be_bytes([buf[8], buf[9]]) as usize;
        let arcount = u16::from_be_bytes([buf[10], buf[11]]) as usize;

        let mut pos = 12usize;
        for _ in 0..qdcount {
            let Some((_, next)) = parse_dns_name(buf, pos) else {
                return;
            };
            if next + 4 > buf.len() {
                return;
            }
            pos = next + 4;
        }

        let total_rrs = ancount.saturating_add(nscount).saturating_add(arcount);
        for _ in 0..total_rrs {
            let Some((rr_name, next)) = parse_dns_name(buf, pos) else {
                break;
            };
            if next + 10 > buf.len() {
                break;
            }
            let rtype = u16::from_be_bytes([buf[next], buf[next + 1]]);
            let rdlen = u16::from_be_bytes([buf[next + 8], buf[next + 9]]) as usize;
            let rdata_pos = next + 10;
            if rdata_pos + rdlen > buf.len() {
                break;
            }

            let norm_owner = normalize_domain(&rr_name);
            let lc_owner = norm_owner.to_ascii_lowercase();

            match rtype {
                // PTR
                12 => {
                    if let Some((target, ptr_end)) = parse_dns_name(buf, rdata_pos) {
                        if ptr_end <= rdata_pos + rdlen && !target.is_empty() {
                            let norm_target = normalize_domain(&target);
                            let lc_target = norm_target.to_ascii_lowercase();
                            self.instances.entry(lc_target.clone()).or_insert_with(|| {
                                let suffix = format!(".{norm_owner}");
                                let display = if lc_target.ends_with(&suffix.to_ascii_lowercase())
                                    && norm_target.len() > suffix.len()
                                {
                                    norm_target[..norm_target.len() - suffix.len()].to_string()
                                } else {
                                    norm_target.clone()
                                };
                                (norm_target, display, norm_owner)
                            });
                        }
                    }
                }
                // SRV
                33 if rdlen >= 6 => {
                    let port = u16::from_be_bytes([buf[rdata_pos + 4], buf[rdata_pos + 5]]);
                    if let Some((target_host, srv_end)) = parse_dns_name(buf, rdata_pos + 6) {
                        if srv_end <= rdata_pos + rdlen && !target_host.is_empty() {
                            self.srvs
                                .insert(lc_owner, (normalize_domain(&target_host), port));
                        }
                    }
                }
                // TXT
                16 => {
                    let mut txts = Vec::new();
                    let mut tp = rdata_pos;
                    let tend = rdata_pos + rdlen;
                    while tp < tend {
                        let slen = buf[tp] as usize;
                        tp += 1;
                        if tp + slen > tend {
                            break;
                        }
                        if slen > 0 {
                            let s = String::from_utf8_lossy(&buf[tp..tp + slen]).into_owned();
                            if !s.is_empty() {
                                txts.push(s);
                            }
                        }
                        tp += slen;
                    }
                    if !txts.is_empty() {
                        self.txts.insert(lc_owner, txts);
                    }
                }
                // A
                1 if rdlen == 4 => {
                    let ip = Ipv4Addr::new(
                        buf[rdata_pos],
                        buf[rdata_pos + 1],
                        buf[rdata_pos + 2],
                        buf[rdata_pos + 3],
                    );
                    self.a_records.insert(lc_owner, ip.to_string());
                }
                // AAAA
                28 if rdlen == 16 => {
                    let mut octets = [0u8; 16];
                    octets.copy_from_slice(&buf[rdata_pos..rdata_pos + 16]);
                    let ip = Ipv6Addr::from(octets);
                    let s = ip.to_string();
                    let is_link_local = s.to_ascii_lowercase().starts_with("fe80:");
                    if !is_link_local || !self.aaaa_records.contains_key(&lc_owner) {
                        self.aaaa_records.insert(lc_owner, s);
                    }
                }
                _ => {}
            }

            pos = rdata_pos + rdlen;
        }
    }

    fn into_devices(self, filter_types: &[String]) -> Vec<LanDevice> {
        let allowed: Vec<String> = filter_types
            .iter()
            .map(|s| s.to_ascii_lowercase())
            .collect();

        let mut out = Vec::new();
        for (lc, (_full_name, display_name, service_type)) in &self.instances {
            if !allowed.is_empty() && !allowed.contains(&service_type.to_ascii_lowercase()) {
                continue;
            }
            let (hostname, port) = match self.srvs.get(lc) {
                Some((h, p)) => (Some(h.clone()), *p),
                None => (None, 0),
            };
            let lc_host = hostname.as_deref().map(str::to_ascii_lowercase);
            let ipv4 = lc_host
                .as_deref()
                .and_then(|h| self.a_records.get(h).cloned());
            let ipv6 = lc_host
                .as_deref()
                .and_then(|h| self.aaaa_records.get(h).cloned());
            let txt = self.txts.get(lc).cloned().unwrap_or_default();

            out.push(LanDevice {
                name: display_name.clone(),
                service_type: service_type.clone(),
                protocol: classify_protocol(service_type),
                hostname,
                port,
                ipv4,
                ipv6,
                txt,
            });
        }

        out.sort_by(|a, b| {
            a.protocol
                .cmp(&b.protocol)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        out
    }
}

#[cfg(unix)]
fn active_multicast_ipv4s() -> Vec<Ipv4Addr> {
    let mut addrs = Vec::new();
    unsafe {
        let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifap) != 0 || ifap.is_null() {
            return addrs;
        }
        let mut cur = ifap;
        while !cur.is_null() {
            let ifa = &*cur;
            let flags = ifa.ifa_flags as i32;
            let up = (flags & libc::IFF_UP) != 0;
            let running = (flags & libc::IFF_RUNNING) != 0;
            let multicast = (flags & libc::IFF_MULTICAST) != 0;
            let loopback = (flags & libc::IFF_LOOPBACK) != 0;
            if up && running && multicast && !loopback && !ifa.ifa_addr.is_null() {
                if (*ifa.ifa_addr).sa_family as i32 == libc::AF_INET {
                    let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                    if !ip.is_loopback() && !ip.is_link_local() && !addrs.contains(&ip) {
                        addrs.push(ip);
                    }
                }
            }
            cur = ifa.ifa_next;
        }
        libc::freeifaddrs(ifap);
    }
    addrs
}

#[cfg(not(unix))]
fn active_multicast_ipv4s() -> Vec<Ipv4Addr> {
    Vec::new()
}

#[cfg(unix)]
fn set_multicast_if_v4(sock: &UdpSocket, ip: Ipv4Addr) -> bool {
    use std::os::unix::io::AsRawFd;
    let addr = libc::in_addr {
        s_addr: u32::from(ip).to_be(),
    };
    unsafe {
        libc::setsockopt(
            sock.as_raw_fd(),
            libc::IPPROTO_IP,
            libc::IP_MULTICAST_IF,
            &addr as *const libc::in_addr as *const libc::c_void,
            std::mem::size_of::<libc::in_addr>() as libc::socklen_t,
        ) == 0
    }
}

#[cfg(not(unix))]
fn set_multicast_if_v4(_sock: &UdpSocket, _ip: Ipv4Addr) -> bool {
    true
}

fn discover_lan_blocking(service_types: Vec<String>, timeout_ms: u64) -> IdtResult<Vec<LanDevice>> {
    let timeout_ms = timeout_ms.clamp(400, 10_000);
    let mut types = Vec::new();
    for t in service_types {
        if let Some(norm) = normalize_service_type(&t) {
            if !types.iter().any(|x: &String| x.eq_ignore_ascii_case(&norm)) {
                types.push(norm);
            }
        }
    }
    if types.is_empty() {
        types.push(SERVICE_REMOTE_PAIRING.to_string());
        types.push(SERVICE_APPLE_MOBDEV2.to_string());
    }

    // Bind ephemeral port (0) so we never contend with mDNSResponder or AirGate on :5353.
    let sock = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))?;
    sock.set_multicast_ttl_v4(255)?;
    sock.set_read_timeout(Some(Duration::from_millis(80)))?;

    let mcast_dst = SocketAddr::V4(SocketAddrV4::new(MDNS_ADDR, MDNS_PORT));
    let if_ips = active_multicast_ipv4s();

    let mut tx_seq: u16 = 1;
    let mut send_query = |qname: &str, qtype: u16| {
        let Some(pkt) = build_mdns_query(qname, qtype, tx_seq) else {
            return;
        };
        tx_seq = tx_seq.wrapping_add(1);
        if if_ips.is_empty() {
            let _ = sock.send_to(&pkt, mcast_dst);
        } else {
            for &ip in &if_ips {
                if set_multicast_if_v4(&sock, ip) {
                    let _ = sock.send_to(&pkt, mcast_dst);
                }
            }
        }
    };

    // Pass 1: PTR queries for requested service types.
    for st in &types {
        send_query(st, 12);
    }

    let mut state = DiscoveryState::default();
    let start = Instant::now();
    let deadline = start + Duration::from_millis(timeout_ms);
    let pass2_at = start + Duration::from_millis((timeout_ms / 3).min(450));
    let mut pass2_sent = false;
    let mut buf = [0u8; 9000];

    while Instant::now() < deadline {
        if !pass2_sent && Instant::now() >= pass2_at {
            pass2_sent = true;
            let pending_instances: Vec<(String, String)> = state
                .instances
                .iter()
                .map(|(lc, (full, _, _))| (lc.clone(), full.clone()))
                .collect();
            for (lc, full) in pending_instances {
                if !state.srvs.contains_key(&lc) {
                    send_query(&full, 33); // SRV
                }
                if !state.txts.contains_key(&lc) {
                    send_query(&full, 16); // TXT
                }
            }
            let pending_hosts: Vec<String> = state
                .srvs
                .values()
                .map(|(h, _)| h.clone())
                .filter(|h| !state.a_records.contains_key(&h.to_ascii_lowercase()))
                .collect();
            for host in pending_hosts {
                send_query(&host, 1); // A
            }
        }

        match sock.recv_from(&mut buf) {
            Ok((n, _)) => state.ingest_packet(&buf[..n]),
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(IdtError::Io(e)),
        }
    }

    Ok(state.into_devices(&types))
}

/// Discovers Apple devices on the local network via mDNS/Bonjour
/// (`_remotepairing._tcp.local` and `_apple-mobdev2._tcp.local` by default).
pub async fn discover_lan_devices(
    service_types: Option<Vec<String>>,
    timeout_ms: u64,
) -> IdtResult<Vec<LanDevice>> {
    let types = service_types.unwrap_or_default();
    tokio::task::spawn_blocking(move || discover_lan_blocking(types, timeout_ms))
        .await
        .map_err(|e| IdtError::Internal(format!("mdns discovery task failed: {e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_labels(name: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for part in name.split('.') {
            out.push(part.len() as u8);
            out.extend_from_slice(part.as_bytes());
        }
        out.push(0);
        out
    }

    #[test]
    fn builds_valid_qu_mdns_query() {
        let pkt = build_mdns_query("_remotepairing._tcp.local", 12, 0x1234).unwrap();
        assert_eq!(&pkt[0..2], &[0x12, 0x34]);
        assert_eq!(&pkt[4..6], &[0x00, 0x01]);
        assert_eq!(&pkt[pkt.len() - 4..], &[0x00, 0x0C, 0x80, 0x01]);
        let (decoded, next) = parse_dns_name(&pkt, 12).unwrap();
        assert_eq!(decoded, "_remotepairing._tcp.local");
        assert_eq!(next + 4, pkt.len());
    }

    #[test]
    fn parses_ptr_srv_txt_and_a_records_with_compression() {
        let mut pkt = Vec::new();
        // Header: QR=1, QD=0, AN=4, NS=0, AR=0
        pkt.extend_from_slice(&[0x00, 0x00, 0x84, 0x00, 0, 0, 0, 4, 0, 0, 0, 0]);

        // 1) PTR: _remotepairing._tcp.local -> My-iPad._remotepairing._tcp.local
        let svc_offset = pkt.len();
        pkt.extend_from_slice(&encode_labels("_remotepairing._tcp.local"));
        pkt.extend_from_slice(&12u16.to_be_bytes()); // PTR
        pkt.extend_from_slice(&1u16.to_be_bytes()); // IN
        pkt.extend_from_slice(&120u32.to_be_bytes()); // TTL
        let mut ptr_rdata = Vec::new();
        ptr_rdata.push(7);
        ptr_rdata.extend_from_slice(b"My-iPad");
        ptr_rdata.extend_from_slice(&[0xC0, svc_offset as u8]); // pointer to _remotepairing._tcp.local
        pkt.extend_from_slice(&(ptr_rdata.len() as u16).to_be_bytes());
        let inst_offset = pkt.len();
        pkt.extend_from_slice(&ptr_rdata);

        // 2) SRV: <inst> -> My-iPad.local:49152
        pkt.extend_from_slice(&[0xC0, inst_offset as u8]);
        pkt.extend_from_slice(&33u16.to_be_bytes()); // SRV
        pkt.extend_from_slice(&1u16.to_be_bytes());
        pkt.extend_from_slice(&120u32.to_be_bytes());
        let mut srv_rdata = Vec::new();
        srv_rdata.extend_from_slice(&0u16.to_be_bytes()); // priority
        srv_rdata.extend_from_slice(&0u16.to_be_bytes()); // weight
        srv_rdata.extend_from_slice(&49152u16.to_be_bytes()); // port
        let host_in_srv = encode_labels("My-iPad.local");
        srv_rdata.extend_from_slice(&host_in_srv);
        pkt.extend_from_slice(&(srv_rdata.len() as u16).to_be_bytes());
        let host_offset = pkt.len() + 6;
        pkt.extend_from_slice(&srv_rdata);

        // 3) TXT: <inst> -> ["ver=1"]
        pkt.extend_from_slice(&[0xC0, inst_offset as u8]);
        pkt.extend_from_slice(&16u16.to_be_bytes()); // TXT
        pkt.extend_from_slice(&1u16.to_be_bytes());
        pkt.extend_from_slice(&120u32.to_be_bytes());
        let txt_rdata = b"\x05ver=1";
        pkt.extend_from_slice(&(txt_rdata.len() as u16).to_be_bytes());
        pkt.extend_from_slice(txt_rdata);

        // 4) A: My-iPad.local -> 192.168.2.32
        pkt.extend_from_slice(&[0xC0, host_offset as u8]);
        pkt.extend_from_slice(&1u16.to_be_bytes()); // A
        pkt.extend_from_slice(&1u16.to_be_bytes());
        pkt.extend_from_slice(&120u32.to_be_bytes());
        pkt.extend_from_slice(&4u16.to_be_bytes());
        pkt.extend_from_slice(&[192, 168, 2, 32]);

        let mut state = DiscoveryState::default();
        state.ingest_packet(&pkt);
        let devices = state.into_devices(&[SERVICE_REMOTE_PAIRING.to_string()]);
        assert_eq!(devices.len(), 1);
        let d = &devices[0];
        assert_eq!(d.name, "My-iPad");
        assert_eq!(d.protocol, "remotepairing");
        assert_eq!(d.hostname.as_deref(), Some("My-iPad.local"));
        assert_eq!(d.port, 49152);
        assert_eq!(d.ipv4.as_deref(), Some("192.168.2.32"));
        assert_eq!(d.txt, vec!["ver=1".to_string()]);
    }
}
