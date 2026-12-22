use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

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
