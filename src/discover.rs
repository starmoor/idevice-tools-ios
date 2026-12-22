use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::error::{IdtError, IdtResult};

const MDNS_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const MDNS_PORT: u16 = 5353;

pub const SERVICE_REMOTE_PAIRING: &str = "_remotepairing._tcp.local";
pub const SERVICE_APPLE_MOBDEV2: &str = "_apple-mobdev2._tcp.local";

/// Pluggable LAN discovery backend selector.
/// - `Auto`: Apple platforms try native `dns_sd` first and fall back to pure-Rust `udp`;
///   non-Apple platforms use `udp`.
/// - `DnsSd`: Apple system `mDNSResponder` (`libSystem` `dns_sd.h`).
/// - `Udp`: Pure-Rust ephemeral-port UDP mDNS queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiscoverBackend {
    #[default]
    Auto,
    DnsSd,
    Udp,
}

impl DiscoverBackend {
    pub fn from_str_name(raw: &str) -> IdtResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" | "" => Ok(Self::Auto),
            "dnssd" | "dns-sd" | "dns_sd" => Ok(Self::DnsSd),
            "udp" => Ok(Self::Udp),
            other => Err(IdtError::InvalidArg(format!(
                "unknown discover backend '{other}' (expected auto, dnssd, or udp)"
            ))),
        }
    }

    pub fn from_env() -> Self {
        std::env::var("IDEVICE_TOOLS_DISCOVER_BACKEND")
            .ok()
            .and_then(|v| Self::from_str_name(&v).ok())
            .unwrap_or(Self::Auto)
    }
}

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

fn normalize_types(service_types: Vec<String>) -> Vec<String> {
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
    types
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

fn parse_txt_bytes(raw: &[u8]) -> Vec<String> {
    let mut txts = Vec::new();
    let mut tp = 0usize;
    while tp < raw.len() {
        let slen = raw[tp] as usize;
        tp += 1;
        if tp + slen > raw.len() {
            break;
        }
        if slen > 0 {
            let s = String::from_utf8_lossy(&raw[tp..tp + slen]).into_owned();
            if !s.is_empty() {
                txts.push(s);
            }
        }
        tp += slen;
    }
    txts
}

fn sort_devices(out: &mut [LanDevice]) {
    out.sort_by(|a, b| {
        a.protocol
            .cmp(&b.protocol)
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
}

// ---------------------------------------------------------------------------
// Apple native DNS-SD backend (libSystem dns_sd.h — zero port :5353 binding)
// ---------------------------------------------------------------------------
#[cfg(target_vendor = "apple")]
mod dnssd {
    use super::*;
    use std::collections::HashSet;
    use std::ffi::{CStr, CString};
    use std::os::raw::{c_char, c_int, c_void};

    type DNSServiceRef = *mut c_void;
    type DNSServiceFlags = u32;
    type DNSServiceErrorType = i32;
    type DNSServiceProtocol = u32;

    const K_DNS_SERVICE_ERR_NO_ERROR: DNSServiceErrorType = 0;
    const K_DNS_SERVICE_FLAGS_ADD: DNSServiceFlags = 0x2;
    const K_DNS_SERVICE_FLAGS_SHARE_CONNECTION: DNSServiceFlags = 0x4000;
    const K_DNS_SERVICE_PROTOCOL_IPV4: DNSServiceProtocol = 0x01;
    const K_DNS_SERVICE_PROTOCOL_IPV6: DNSServiceProtocol = 0x02;

    type DNSServiceBrowseReply = extern "C" fn(
        sd_ref: DNSServiceRef,
        flags: DNSServiceFlags,
        interface_index: u32,
        error_code: DNSServiceErrorType,
        service_name: *const c_char,
        regtype: *const c_char,
        reply_domain: *const c_char,
        context: *mut c_void,
    );

    type DNSServiceResolveReply = extern "C" fn(
        sd_ref: DNSServiceRef,
        flags: DNSServiceFlags,
        interface_index: u32,
        error_code: DNSServiceErrorType,
        fullname: *const c_char,
        hosttarget: *const c_char,
        port: u16,
        txt_len: u16,
        txt_record: *const u8,
        context: *mut c_void,
    );

    type DNSServiceGetAddrInfoReply = extern "C" fn(
        sd_ref: DNSServiceRef,
        flags: DNSServiceFlags,
        interface_index: u32,
        error_code: DNSServiceErrorType,
        hostname: *const c_char,
        address: *const libc::sockaddr,
        ttl: u32,
        context: *mut c_void,
    );

    extern "C" {
        fn DNSServiceCreateConnection(sd_ref: *mut DNSServiceRef) -> DNSServiceErrorType;
        fn DNSServiceRefSockFD(sd_ref: DNSServiceRef) -> c_int;
        fn DNSServiceProcessResult(sd_ref: DNSServiceRef) -> DNSServiceErrorType;
        fn DNSServiceRefDeallocate(sd_ref: DNSServiceRef);
        fn DNSServiceBrowse(
            sd_ref: *mut DNSServiceRef,
            flags: DNSServiceFlags,
            interface_index: u32,
            regtype: *const c_char,
            domain: *const c_char,
            callback: DNSServiceBrowseReply,
            context: *mut c_void,
        ) -> DNSServiceErrorType;
        fn DNSServiceResolve(
            sd_ref: *mut DNSServiceRef,
            flags: DNSServiceFlags,
            interface_index: u32,
            name: *const c_char,
            regtype: *const c_char,
            domain: *const c_char,
            callback: DNSServiceResolveReply,
            context: *mut c_void,
        ) -> DNSServiceErrorType;
        fn DNSServiceGetAddrInfo(
            sd_ref: *mut DNSServiceRef,
            flags: DNSServiceFlags,
            interface_index: u32,
            protocol: DNSServiceProtocol,
            hostname: *const c_char,
            callback: DNSServiceGetAddrInfoReply,
            context: *mut c_void,
        ) -> DNSServiceErrorType;
    }

    struct OwnedServiceRef(DNSServiceRef);
    impl Drop for OwnedServiceRef {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { DNSServiceRefDeallocate(self.0) };
            }
        }
    }

    #[derive(Clone)]
    struct BrowseHit {
        if_index: u32,
        name: String,
        regtype: String,
        domain: String,
    }

    struct ResolvedEntry {
        if_index: u32,
        name: String,
        service_type: String,
        hostname: String,
        port: u16,
        txt: Vec<String>,
    }

    #[derive(Default)]
    struct AddrPair {
        ipv4: Option<String>,
        ipv6: Option<String>,
    }

    #[derive(Default)]
    struct DnsSdState {
        pending_resolves: Vec<BrowseHit>,
        pending_addrs: Vec<(u32, String)>,
        resolved: Vec<ResolvedEntry>,
        addrs_by_if: HashMap<(u32, String), AddrPair>,
        addrs_by_host: HashMap<String, AddrPair>,
    }

    unsafe fn cstr_opt(ptr: *const c_char) -> Option<String> {
        if ptr.is_null() {
            return None;
        }
        Some(CStr::from_ptr(ptr).to_string_lossy().into_owned())
    }

    fn is_preferred_ipv4(ip: &str) -> bool {
        ip.parse::<Ipv4Addr>()
            .map(|a| !a.is_loopback() && !a.is_link_local())
            .unwrap_or(false)
    }

    fn update_addr_pair(pair: &mut AddrPair, v4: Option<Ipv4Addr>, v6: Option<Ipv6Addr>) {
        if let Some(ip) = v4 {
            let s = ip.to_string();
            let replace = match pair.ipv4.as_deref() {
                None => true,
                Some(cur) => !is_preferred_ipv4(cur) && is_preferred_ipv4(&s),
            };
            if replace {
                pair.ipv4 = Some(s);
            }
        }
        if let Some(ip) = v6 {
            let s = ip.to_string();
            let is_ll = s.to_ascii_lowercase().starts_with("fe80:");
            let is_lo = ip.is_loopback();
            let replace = match pair.ipv6.as_deref() {
                None => true,
                Some(cur) => {
                    let cur_ll = cur.to_ascii_lowercase().starts_with("fe80:");
                    let cur_lo = cur == "::1";
                    (!is_lo && cur_lo) || (!is_ll && !is_lo && cur_ll)
                }
            };
            if replace {
                pair.ipv6 = Some(s);
            }
        }
    }

    extern "C" fn browse_cb(
        _sd_ref: DNSServiceRef,
        flags: DNSServiceFlags,
        interface_index: u32,
        error_code: DNSServiceErrorType,
        service_name: *const c_char,
        regtype: *const c_char,
        reply_domain: *const c_char,
        context: *mut c_void,
    ) {
        if error_code != K_DNS_SERVICE_ERR_NO_ERROR || (flags & K_DNS_SERVICE_FLAGS_ADD) == 0 {
            return;
        }
        if context.is_null() {
            return;
        }
        unsafe {
            let state = &mut *(context as *mut DnsSdState);
            let (Some(name), Some(rt), Some(dom)) = (
                cstr_opt(service_name),
                cstr_opt(regtype),
                cstr_opt(reply_domain),
            ) else {
                return;
            };
            state.pending_resolves.push(BrowseHit {
                if_index: interface_index,
                name,
                regtype: rt,
                domain: dom,
            });
        }
    }

    extern "C" fn resolve_cb(
        _sd_ref: DNSServiceRef,
        _flags: DNSServiceFlags,
        interface_index: u32,
        error_code: DNSServiceErrorType,
        fullname: *const c_char,
        hosttarget: *const c_char,
        port: u16,
        txt_len: u16,
        txt_record: *const u8,
        context: *mut c_void,
    ) {
        if error_code != K_DNS_SERVICE_ERR_NO_ERROR || context.is_null() {
            return;
        }
        unsafe {
            let state = &mut *(context as *mut DnsSdState);
            let (Some(full_raw), Some(host_raw)) = (cstr_opt(fullname), cstr_opt(hosttarget)) else {
                return;
            };
            let full_norm = normalize_domain(&full_raw);
            let host_norm = normalize_domain(&host_raw);
            let port_host = u16::from_be(port);
            let txt = if !txt_record.is_null() && txt_len > 0 {
                let slice = std::slice::from_raw_parts(txt_record, txt_len as usize);
                parse_txt_bytes(slice)
            } else {
                Vec::new()
            };

            // Extract display name and service_type from fullname: <name>._type._tcp.local
            let (name, service_type) = split_fullname(&full_norm);
            state.resolved.push(ResolvedEntry {
                if_index: interface_index,
                name,
                service_type,
                hostname: host_norm.clone(),
                port: port_host,
                txt,
            });
            state.pending_addrs.push((interface_index, host_norm));
        }
    }

    extern "C" fn addr_cb(
        _sd_ref: DNSServiceRef,
        flags: DNSServiceFlags,
        interface_index: u32,
        error_code: DNSServiceErrorType,
        hostname: *const c_char,
        address: *const libc::sockaddr,
        _ttl: u32,
        context: *mut c_void,
    ) {
        if error_code != K_DNS_SERVICE_ERR_NO_ERROR
            || (flags & K_DNS_SERVICE_FLAGS_ADD) == 0
            || address.is_null()
            || context.is_null()
        {
            return;
        }
        unsafe {
            let state = &mut *(context as *mut DnsSdState);
            let Some(host_raw) = cstr_opt(hostname) else {
                return;
            };
            let lc_host = normalize_domain(&host_raw).to_ascii_lowercase();
            let family = (*address).sa_family as i32;
            let (mut v4, mut v6) = (None, None);
            if family == libc::AF_INET {
                let sin = &*(address as *const libc::sockaddr_in);
                v4 = Some(Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)));
            } else if family == libc::AF_INET6 {
                let sin6 = &*(address as *const libc::sockaddr_in6);
                v6 = Some(Ipv6Addr::from(sin6.sin6_addr.s6_addr));
            }
            if v4.is_some() || v6.is_some() {
                update_addr_pair(
                    state
                        .addrs_by_if
                        .entry((interface_index, lc_host.clone()))
                        .or_default(),
                    v4,
                    v6,
                );
                update_addr_pair(state.addrs_by_host.entry(lc_host).or_default(), v4, v6);
            }
        }
    }

    fn split_fullname(full_norm: &str) -> (String, String) {
        for needle in ["._remotepairing._tcp.", "._apple-mobdev2._tcp.", "._tcp.", "._udp."] {
            if let Some(idx) = full_norm.to_ascii_lowercase().find(needle) {
                // Find the leading underscore label before ._tcp. / ._udp. if generic match
                if needle == "._tcp." || needle == "._udp." {
                    if let Some(dot) = full_norm[..idx].rfind('.') {
                        let name = unescape_dnssd(&full_norm[..dot]);
                        let st = full_norm[dot + 1..].to_string();
                        return (name, st);
                    }
                } else {
                    let name = unescape_dnssd(&full_norm[..idx]);
                    let st = full_norm[idx + 1..].to_string();
                    return (name, st);
                }
            }
        }
        (unescape_dnssd(full_norm), String::new())
    }

    fn unescape_dnssd(raw: &str) -> String {
        let bytes = raw.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                if i + 3 < bytes.len()
                    && bytes[i + 1].is_ascii_digit()
                    && bytes[i + 2].is_ascii_digit()
                    && bytes[i + 3].is_ascii_digit()
                {
                    if let Ok(s) = std::str::from_utf8(&bytes[i + 1..i + 4]) {
                        if let Ok(v) = s.parse::<u8>() {
                            out.push(v);
                            i += 4;
                            continue;
                        }
                    }
                }
                out.push(bytes[i + 1]);
                i += 2;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    fn split_regtype_domain(service_type: &str) -> (String, String) {
        let norm = normalize_domain(service_type);
        let lc = norm.to_ascii_lowercase();
        if let Some(stripped) = lc.strip_suffix(".local") {
            let prefix = &norm[..stripped.len()];
            (format!("{prefix}."), "local.".to_string())
        } else {
            (format!("{norm}."), "local.".to_string())
        }
    }

    pub fn discover_blocking(
        service_types: Vec<String>,
        timeout_ms: u64,
    ) -> IdtResult<Vec<LanDevice>> {
        let timeout_ms = timeout_ms.clamp(400, 10_000);
        let types = normalize_types(service_types);

        let mut shared_raw: DNSServiceRef = std::ptr::null_mut();
        let err = unsafe { DNSServiceCreateConnection(&mut shared_raw) };
        if err != K_DNS_SERVICE_ERR_NO_ERROR || shared_raw.is_null() {
            return Err(IdtError::Internal(format!(
                "DNSServiceCreateConnection failed (code {err})"
            )));
        }
        // Drop order: child_refs drop before _shared_conn so every child op is
        // deallocated before the shared connection closes.
        let _shared_conn = OwnedServiceRef(shared_raw);
        let mut child_refs: Vec<OwnedServiceRef> = Vec::new();
        let mut state = Box::new(DnsSdState::default());
        let ctx_ptr = (&mut *state as *mut DnsSdState) as *mut c_void;

        for st in &types {
            let (rt, dom) = split_regtype_domain(st);
            let Ok(c_rt) = CString::new(rt) else {
                continue;
            };
            let Ok(c_dom) = CString::new(dom) else {
                continue;
            };
            let mut op_ref: DNSServiceRef = shared_raw;
            let b_err = unsafe {
                DNSServiceBrowse(
                    &mut op_ref,
                    K_DNS_SERVICE_FLAGS_SHARE_CONNECTION,
                    0,
                    c_rt.as_ptr(),
                    c_dom.as_ptr(),
                    browse_cb,
                    ctx_ptr,
                )
            };
            if b_err == K_DNS_SERVICE_ERR_NO_ERROR && !op_ref.is_null() {
                child_refs.push(OwnedServiceRef(op_ref));
            }
        }

        if child_refs.is_empty() {
            return Err(IdtError::Internal(
                "DNSServiceBrowse failed for all requested service types".into(),
            ));
        }

        let fd = unsafe { DNSServiceRefSockFD(shared_raw) };
        if fd < 0 {
            return Err(IdtError::Internal(
                "DNSServiceRefSockFD returned invalid fd".into(),
            ));
        }

        let mut started_resolves: HashSet<(u32, String, String)> = HashSet::new();
        let mut started_addrs: HashSet<(u32, String)> = HashSet::new();
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);

        loop {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let remaining_ms = deadline.duration_since(now).as_millis().min(80) as c_int;
            let mut pfd = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            let pr = unsafe { libc::poll(&mut pfd, 1, remaining_ms) };
            if pr > 0 && (pfd.revents & libc::POLLIN) != 0 {
                let proc_err = unsafe { DNSServiceProcessResult(shared_raw) };
                if proc_err != K_DNS_SERVICE_ERR_NO_ERROR {
                    break;
                }

                // Drain queued browse hits -> DNSServiceResolve
                let hits: Vec<BrowseHit> = state.pending_resolves.drain(..).collect();
                for hit in hits {
                    let key = (
                        hit.if_index,
                        hit.name.to_ascii_lowercase(),
                        hit.regtype.to_ascii_lowercase(),
                    );
                    if !started_resolves.insert(key) {
                        continue;
                    }
                    let (Ok(c_name), Ok(c_rt), Ok(c_dom)) = (
                        CString::new(hit.name),
                        CString::new(hit.regtype),
                        CString::new(hit.domain),
                    ) else {
                        continue;
                    };
                    let mut op_ref: DNSServiceRef = shared_raw;
                    let r_err = unsafe {
                        DNSServiceResolve(
                            &mut op_ref,
                            K_DNS_SERVICE_FLAGS_SHARE_CONNECTION,
                            hit.if_index,
                            c_name.as_ptr(),
                            c_rt.as_ptr(),
                            c_dom.as_ptr(),
                            resolve_cb,
                            ctx_ptr,
                        )
                    };
                    if r_err == K_DNS_SERVICE_ERR_NO_ERROR && !op_ref.is_null() {
                        child_refs.push(OwnedServiceRef(op_ref));
                    }
                }

                // Drain queued hostnames -> DNSServiceGetAddrInfo
                let addr_reqs: Vec<(u32, String)> = state.pending_addrs.drain(..).collect();
                for (if_idx, host) in addr_reqs {
                    let key = (if_idx, host.to_ascii_lowercase());
                    if !started_addrs.insert(key) {
                        continue;
                    }
                    let Ok(c_host) = CString::new(host) else {
                        continue;
                    };
                    let mut op_ref: DNSServiceRef = shared_raw;
                    let a_err = unsafe {
                        DNSServiceGetAddrInfo(
                            &mut op_ref,
                            K_DNS_SERVICE_FLAGS_SHARE_CONNECTION,
                            if_idx,
                            K_DNS_SERVICE_PROTOCOL_IPV4 | K_DNS_SERVICE_PROTOCOL_IPV6,
                            c_host.as_ptr(),
                            addr_cb,
                            ctx_ptr,
                        )
                    };
                    if a_err == K_DNS_SERVICE_ERR_NO_ERROR && !op_ref.is_null() {
                        child_refs.push(OwnedServiceRef(op_ref));
                    }
                }
            } else if pr < 0 {
                let os_err = std::io::Error::last_os_error();
                if os_err.kind() != std::io::ErrorKind::Interrupted {
                    break;
                }
            }
        }

        // Explicitly drop all child refs before _shared_conn drops.
        drop(child_refs);

        let allowed: Vec<String> = types.iter().map(|s| s.to_ascii_lowercase()).collect();
        let mut merged: HashMap<(String, String), LanDevice> = HashMap::new();

        for entry in &state.resolved {
            if !allowed.is_empty() && !allowed.contains(&entry.service_type.to_ascii_lowercase()) {
                continue;
            }
            let lc_host = entry.hostname.to_ascii_lowercase();
            let if_addrs = state.addrs_by_if.get(&(entry.if_index, lc_host.clone()));
            let host_addrs = state.addrs_by_host.get(&lc_host);
            let ipv4 = if_addrs
                .and_then(|a| a.ipv4.clone())
                .or_else(|| host_addrs.and_then(|a| a.ipv4.clone()));
            let ipv6 = if_addrs
                .and_then(|a| a.ipv6.clone())
                .or_else(|| host_addrs.and_then(|a| a.ipv6.clone()));

            let key = (
                entry.service_type.to_ascii_lowercase(),
                entry.name.to_ascii_lowercase(),
            );
            let cand = LanDevice {
                name: entry.name.clone(),
                service_type: entry.service_type.clone(),
                protocol: classify_protocol(&entry.service_type),
                hostname: Some(entry.hostname.clone()),
                port: entry.port,
                ipv4,
                ipv6,
                txt: entry.txt.clone(),
            };

            merged
                .entry(key)
                .and_modify(|existing| {
                    let cand_better_v4 = cand
                        .ipv4
                        .as_deref()
                        .is_some_and(is_preferred_ipv4)
                        && !existing.ipv4.as_deref().is_some_and(is_preferred_ipv4);
                    if cand_better_v4 || (existing.ipv4.is_none() && cand.ipv4.is_some()) {
                        existing.ipv4 = cand.ipv4.clone();
                    }
                    if existing.ipv6.is_none() && cand.ipv6.is_some() {
                        existing.ipv6 = cand.ipv6.clone();
                    }
                    if existing.txt.is_empty() && !cand.txt.is_empty() {
                        existing.txt = cand.txt.clone();
                    }
                    if existing.port == 0 && cand.port != 0 {
                        existing.port = cand.port;
                    }
                })
                .or_insert(cand);
        }

        let mut out: Vec<LanDevice> = merged.into_values().collect();
        sort_devices(&mut out);
        Ok(out)
    }
}

// ---------------------------------------------------------------------------
// Pure-Rust ephemeral-port UDP mDNS backend (cross-platform / fallback)
// ---------------------------------------------------------------------------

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
    instances: HashMap<String, (String, String, String)>,
    srvs: HashMap<String, (String, u16)>,
    txts: HashMap<String, Vec<String>>,
    a_records: HashMap<String, String>,
    aaaa_records: HashMap<String, String>,
}

impl DiscoveryState {
    fn ingest_packet(&mut self, buf: &[u8]) {
        if buf.len() < 12 {
            return;
        }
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
                33 if rdlen >= 6 => {
                    let port = u16::from_be_bytes([buf[rdata_pos + 4], buf[rdata_pos + 5]]);
                    if let Some((target_host, srv_end)) = parse_dns_name(buf, rdata_pos + 6) {
                        if srv_end <= rdata_pos + rdlen && !target_host.is_empty() {
                            self.srvs
                                .insert(lc_owner, (normalize_domain(&target_host), port));
                        }
                    }
                }
                16 => {
                    let txts = parse_txt_bytes(&buf[rdata_pos..rdata_pos + rdlen]);
                    if !txts.is_empty() {
                        self.txts.insert(lc_owner, txts);
                    }
                }
                1 if rdlen == 4 => {
                    let ip = Ipv4Addr::new(
                        buf[rdata_pos],
                        buf[rdata_pos + 1],
                        buf[rdata_pos + 2],
                        buf[rdata_pos + 3],
                    );
                    self.a_records.insert(lc_owner, ip.to_string());
                }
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

        sort_devices(&mut out);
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

fn discover_lan_udp_blocking(
    service_types: Vec<String>,
    timeout_ms: u64,
) -> IdtResult<Vec<LanDevice>> {
    let timeout_ms = timeout_ms.clamp(400, 10_000);
    let types = normalize_types(service_types);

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
                    send_query(&full, 33);
                }
                if !state.txts.contains_key(&lc) {
                    send_query(&full, 16);
                }
            }
            let pending_hosts: Vec<String> = state
                .srvs
                .values()
                .map(|(h, _)| h.clone())
                .filter(|h| !state.a_records.contains_key(&h.to_ascii_lowercase()))
                .collect();
            for host in pending_hosts {
                send_query(&host, 1);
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

fn discover_lan_blocking(
    service_types: Vec<String>,
    timeout_ms: u64,
    backend: DiscoverBackend,
) -> IdtResult<Vec<LanDevice>> {
    match backend {
        DiscoverBackend::Udp => discover_lan_udp_blocking(service_types, timeout_ms),
        DiscoverBackend::DnsSd => {
            #[cfg(target_vendor = "apple")]
            {
                dnssd::discover_blocking(service_types, timeout_ms)
            }
            #[cfg(not(target_vendor = "apple"))]
            {
                let _ = (service_types, timeout_ms);
                Err(IdtError::InvalidArg(
                    "dnssd backend is only available on Apple platforms".into(),
                ))
            }
        }
        DiscoverBackend::Auto => {
            #[cfg(target_vendor = "apple")]
            {
                match dnssd::discover_blocking(service_types.clone(), timeout_ms) {
                    Ok(devs) => Ok(devs),
                    Err(_) => discover_lan_udp_blocking(service_types, timeout_ms),
                }
            }
            #[cfg(not(target_vendor = "apple"))]
            {
                discover_lan_udp_blocking(service_types, timeout_ms)
            }
        }
    }
}

/// Discovers Apple devices on the local network using the configured backend
/// (`IDEVICE_TOOLS_DISCOVER_BACKEND` or `DiscoverBackend::Auto`).
pub async fn discover_lan_devices(
    service_types: Option<Vec<String>>,
    timeout_ms: u64,
) -> IdtResult<Vec<LanDevice>> {
    discover_lan_devices_with_backend(service_types, timeout_ms, DiscoverBackend::from_env()).await
}

/// Discovers Apple devices on the local network with an explicit backend selection.
pub async fn discover_lan_devices_with_backend(
    service_types: Option<Vec<String>>,
    timeout_ms: u64,
    backend: DiscoverBackend,
) -> IdtResult<Vec<LanDevice>> {
    let types = service_types.unwrap_or_default();
    tokio::task::spawn_blocking(move || discover_lan_blocking(types, timeout_ms, backend))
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
    fn parses_discover_backend_names() {
        assert_eq!(
            DiscoverBackend::from_str_name("auto").unwrap(),
            DiscoverBackend::Auto
        );
        assert_eq!(
            DiscoverBackend::from_str_name("dnssd").unwrap(),
            DiscoverBackend::DnsSd
        );
        assert_eq!(
            DiscoverBackend::from_str_name("dns-sd").unwrap(),
            DiscoverBackend::DnsSd
        );
        assert_eq!(
            DiscoverBackend::from_str_name("udp").unwrap(),
            DiscoverBackend::Udp
        );
        assert!(DiscoverBackend::from_str_name("bogus").is_err());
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
        pkt.extend_from_slice(&[0x00, 0x00, 0x84, 0x00, 0, 0, 0, 4, 0, 0, 0, 0]);

        let svc_offset = pkt.len();
        pkt.extend_from_slice(&encode_labels("_remotepairing._tcp.local"));
        pkt.extend_from_slice(&12u16.to_be_bytes());
        pkt.extend_from_slice(&1u16.to_be_bytes());
        pkt.extend_from_slice(&120u32.to_be_bytes());
        let mut ptr_rdata = Vec::new();
        ptr_rdata.push(7);
        ptr_rdata.extend_from_slice(b"My-iPad");
        ptr_rdata.extend_from_slice(&[0xC0, svc_offset as u8]);
        pkt.extend_from_slice(&(ptr_rdata.len() as u16).to_be_bytes());
        let inst_offset = pkt.len();
        pkt.extend_from_slice(&ptr_rdata);

        pkt.extend_from_slice(&[0xC0, inst_offset as u8]);
        pkt.extend_from_slice(&33u16.to_be_bytes());
        pkt.extend_from_slice(&1u16.to_be_bytes());
        pkt.extend_from_slice(&120u32.to_be_bytes());
        let mut srv_rdata = Vec::new();
        srv_rdata.extend_from_slice(&0u16.to_be_bytes());
        srv_rdata.extend_from_slice(&0u16.to_be_bytes());
        srv_rdata.extend_from_slice(&49152u16.to_be_bytes());
        let host_in_srv = encode_labels("My-iPad.local");
        srv_rdata.extend_from_slice(&host_in_srv);
        pkt.extend_from_slice(&(srv_rdata.len() as u16).to_be_bytes());
        let host_offset = pkt.len() + 6;
        pkt.extend_from_slice(&srv_rdata);

        pkt.extend_from_slice(&[0xC0, inst_offset as u8]);
        pkt.extend_from_slice(&16u16.to_be_bytes());
        pkt.extend_from_slice(&1u16.to_be_bytes());
        pkt.extend_from_slice(&120u32.to_be_bytes());
        let txt_rdata = b"\x05ver=1";
        pkt.extend_from_slice(&(txt_rdata.len() as u16).to_be_bytes());
        pkt.extend_from_slice(txt_rdata);

        pkt.extend_from_slice(&[0xC0, host_offset as u8]);
        pkt.extend_from_slice(&1u16.to_be_bytes());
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
