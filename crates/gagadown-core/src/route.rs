//! Route manager: direct first, proxies race in after a hedge delay (happy-eyeballs style),
//! the winner is cached per host, and running tasks can hop routes when one goes bad.
use crate::config::{ProxyMode, ProxySettings};
use crate::error::{DlError, DlResult, ErrorKind};
use crate::lang::{tr, trf};
use crate::probe::{probe_stream, ProbeInfo};
use crate::request::RequestSpec;
use futures_util::stream::{FuturesUnordered, StreamExt};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Route {
    pub name: String,
    pub proxy: Option<String>,
    pub client: reqwest::Client,
}

impl std::fmt::Debug for Route {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Route").field("name", &self.name).finish()
    }
}

pub const DIRECT: &str = "直连";

/// Well-known local proxy ports: Clash/Mihomo, Clash Verge, v2rayN, Shadowsocks, Surge, sing-box, Qv2ray.
pub const LOCAL_PROXY_PORTS: &[u16] = &[7890, 7897, 7891, 7893, 10809, 10808, 1080, 1081, 2080, 2081, 6152, 6153, 8889, 20171, 20170, 8080, 8888, 9090, 12334, 33210];

fn display_proxy(p: &str) -> String {
    match url::Url::parse(p) {
        Ok(u) => format!("{}://{}:{}", u.scheme(), u.host_str().unwrap_or(""), u.port_or_known_default().unwrap_or(0)),
        Err(_) => p.to_string(),
    }
}

pub fn build_client(proxy: Option<&str>, system: bool) -> DlResult<reqwest::Client> {
    let mut b = reqwest::Client::builder()
        .http1_only()
        .connect_timeout(Duration::from_secs(10))
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(30))
        .pool_max_idle_per_host(512)
        .pool_idle_timeout(Duration::from_secs(90))
        .redirect(reqwest::redirect::Policy::limited(20));
    match proxy {
        Some(p) => {
            let px = reqwest::Proxy::all(p).map_err(|e| DlError::new(ErrorKind::Other, trf("代理地址无效 {0}: {1}", &[&p, &e])))?;
            b = b.proxy(px);
        }
        None if !system => b = b.no_proxy(),
        None => {}
    }
    b.build().map_err(|e| DlError::new(ErrorKind::Other, e.to_string()))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct HostStat {
    /// Connection count that produced the best throughput last time.
    pub best_conns: usize,
    /// Learned upper bound after the server throttled us.
    pub ceiling: Option<usize>,
    pub best_speed: f64,
}

struct CachedProbe {
    route: std::sync::Weak<Route>,
    headers: reqwest::header::HeaderMap,
    info: ProbeInfo,
    response: Option<reqwest::Response>,
    expires: Instant,
}

pub struct RouteManager {
    settings: RwLock<ProxySettings>,
    routes: RwLock<Vec<Arc<Route>>>,
    detected: RwLock<Vec<String>>,
    cache: Mutex<HashMap<String, (String, Instant)>>,
    pub hosts: Mutex<HashMap<String, HostStat>>,
    probes: Arc<Mutex<HashMap<String, CachedProbe>>>,
}

const CACHE_TTL: Duration = Duration::from_secs(30 * 60);

fn env_proxy() -> Option<String> {
    for k in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy"] {
        if let Ok(v) = std::env::var(k) {
            if !v.trim().is_empty() {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

impl RouteManager {
    pub fn new(settings: ProxySettings) -> DlResult<Self> {
        let m = Self {
            settings: RwLock::new(settings),
            routes: RwLock::new(Vec::new()),
            detected: RwLock::new(Vec::new()),
            cache: Mutex::new(HashMap::new()),
            hosts: Mutex::new(HashMap::new()),
            probes: Default::default(),
        };
        m.rebuild()?;
        Ok(m)
    }

    pub fn update_settings(&self, s: ProxySettings) -> DlResult<()> {
        *self.settings.write() = s;
        self.cache.lock().clear();
        self.probes.lock().clear();
        self.rebuild()
    }

    pub fn set_detected(&self, list: Vec<String>) -> DlResult<()> {
        if *self.detected.read() == list && !self.settings.read().use_system {
            return Ok(());
        }
        *self.detected.write() = list;
        self.rebuild()
    }

    pub fn detected(&self) -> Vec<String> {
        self.detected.read().clone()
    }

    fn rebuild(&self) -> DlResult<()> {
        let s = self.settings.read().clone();
        // Discovery changes only a subset of the routes. Preserve the
        // connection pools of unchanged routes, including direct downloads.
        let previous = self.routes.read().clone();
        let direct = match previous.first() {
            Some(route) if route.name == tr(DIRECT) => route.clone(),
            _ => Arc::new(Route { name: tr(DIRECT).into(), proxy: None, client: build_client(None, false)? }),
        };
        let mut out = vec![direct];
        let mut seen: Vec<String> = Vec::new();
        let mut push = |name: String, p: Option<String>, system: bool, out: &mut Vec<Arc<Route>>| {
            let key = p.clone().unwrap_or_else(|| name.clone());
            if seen.contains(&key) {
                return;
            }
            // The OS can change its proxy without changing the route label.
            if let Some(route) = previous.iter().skip(1).find(|r| !system && r.name == name && r.proxy == p) {
                seen.push(key);
                out.push(route.clone());
                return;
            }
            match build_client(p.as_deref(), system) {
                Ok(client) => {
                    seen.push(key);
                    out.push(Arc::new(Route { name, proxy: p, client }));
                }
                Err(e) => tracing::warn!("skip proxy: {e}"),
            }
        };
        for p in s.proxies.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
            let p = if p.contains("://") { p.to_string() } else { format!("http://{p}") };
            push(trf("代理 {0}", &[&display_proxy(&p)]), Some(p), false, &mut out);
        }
        if s.auto_detect {
            for p in self.detected.read().iter() {
                push(trf("本机代理 {0}", &[&display_proxy(p)]), Some(p.clone()), false, &mut out);
            }
        }
        if s.use_system {
            if let Some(p) = env_proxy() {
                push(trf("环境变量代理 {0}", &[&display_proxy(&p)]), Some(p), false, &mut out);
            }
            if cfg!(any(windows, target_os = "macos")) {
                push(tr("系统代理").into(), None, true, &mut out);
            }
        }
        *self.routes.write() = out;
        Ok(())
    }

    pub fn all_routes(&self) -> Vec<Arc<Route>> {
        self.routes.read().clone()
    }

    pub fn ordered(&self, exclude: Option<&str>) -> Vec<Arc<Route>> {
        let mode = self.settings.read().mode;
        // Rebuild always puts the direct connection first. Localized
        // display labels can change while the process is running.
        let all = self.routes.read();
        let direct = all.first().cloned();
        let proxies = all.iter().skip(1).cloned();
        let mut v = match mode {
            ProxyMode::DirectThenProxy => direct.into_iter().chain(proxies).collect::<Vec<_>>(),
            ProxyMode::DirectOnly => direct.into_iter().collect(),
            ProxyMode::ProxyThenDirect => proxies.chain(direct).collect(),
            ProxyMode::ProxyOnly => proxies.collect(),
        };
        if let Some(x) = exclude {
            if v.len() > 1 {
                v.retain(|r| r.name != x);
            }
        }
        v
    }

    pub fn by_name(&self, name: &str) -> Option<Arc<Route>> {
        self.routes.read().iter().find(|r| r.name == name).cloned()
    }

    pub fn cached_route(&self, host: &str) -> Option<Arc<Route>> {
        let name = {
            let c = self.cache.lock();
            let (n, t) = c.get(host)?;
            if t.elapsed() > CACHE_TTL {
                return None;
            }
            n.clone()
        };
        self.by_name(&name)
    }

    pub fn remember(&self, host: &str, route: &str) {
        self.cache.lock().insert(host.to_string(), (route.to_string(), Instant::now()));
    }

    /// One-use handoff from browser admission to a task. Bound the number
    /// of open streams and drop them promptly even if the task never starts.
    pub(crate) fn stash(
        &self, spec: &RequestSpec, ua: &str, route: &Arc<Route>, info: &ProbeInfo,
        response: Option<reqwest::Response>,
    ) {
        let ttl = if response.is_some() { 2 } else { 20 };
        let expires = Instant::now() + Duration::from_secs(ttl);
        let mut probes = self.probes.lock();
        if probes.len() >= 128 || (response.is_some() && probes.values().filter(|v| v.response.is_some()).count() >= 16) {
            return;
        }
        probes.insert(spec.url.clone(), CachedProbe {
            route: Arc::downgrade(route),
            headers: spec.header_map(ua),
            info: info.clone(),
            response,
            expires,
        });
        drop(probes);
        let cache = Arc::downgrade(&self.probes);
        let url = spec.url.clone();
        tokio::spawn(async move {
            tokio::time::sleep_until(expires.into()).await;
            if let Some(cache) = cache.upgrade() {
                let mut probes = cache.lock();
                if probes.get(&url).is_some_and(|p| p.expires <= expires) {
                    probes.remove(&url);
                }
            }
        });
    }

    pub fn forget(&self, host: &str) {
        self.cache.lock().remove(host);
    }

    /// Find a working route for `url` and probe it. Routes race with staggered starts; the
    /// first success wins, a fast failure immediately releases the next candidate.
    pub async fn resolve(&self, spec: &RequestSpec, url: &str, ua: &str, exclude: Option<&str>) -> DlResult<(Arc<Route>, ProbeInfo)> {
        let (route, info, _) = self.resolve_stream(spec, url, ua, exclude).await?;
        Ok((route, info))
    }

    pub(crate) async fn resolve_stream(
        &self, spec: &RequestSpec, url: &str, ua: &str, exclude: Option<&str>,
    ) -> DlResult<(Arc<Route>, ProbeInfo, Option<reqwest::Response>)> {
        let timeout = Duration::from_secs(20);
        if exclude.is_none() {
            let hit = self.probes.lock().remove(url);
            if let Some(p) = hit
                && p.expires > Instant::now()
                && p.headers == spec.header_map(ua)
                && let Some(route) = p.route.upgrade()
                && self.ordered(None).iter().any(|r| Arc::ptr_eq(r, &route))
            {
                return Ok((route, p.info, p.response));
            }
        }
        let host = url::Url::parse(url).ok().and_then(|u| u.host_str().map(|s| s.to_string())).unwrap_or_default();
        // A previously fast route may now stall. Give it the first attempt
        // but keep the same hedge deadline and never retry it twice.
        let mut routes = self.ordered(exclude);
        if exclude.is_none()
            && let Some(cached) = self.cached_route(&host)
            && let Some(index) = routes.iter().position(|r| Arc::ptr_eq(r, &cached))
        {
            routes[..=index].rotate_right(1);
        }
        if routes.is_empty() {
            return Err(DlError::new(ErrorKind::Network, tr("没有可用线路（仅代理模式但未配置或探测到代理）")));
        }
        let hedge = Duration::from_millis(self.settings.read().hedge_delay_ms.max(100));
        let mut pending = FuturesUnordered::new();
        let mut next = 0usize;
        let mut errors: Vec<(String, DlError)> = Vec::new();
        let launch = |r: Arc<Route>| {
            async move {
                let res = probe_stream(&r.client, spec, url, ua, timeout).await;
                (r, res)
            }
        };
        pending.push(launch(routes[0].clone()));
        next += 1;
        let mut deadline = tokio::time::Instant::now() + hedge;
        loop {
            if pending.is_empty() && next >= routes.len() {
                break;
            }
            tokio::select! {
                Some((r, res)) = pending.next(), if !pending.is_empty() => {
                    match res {
                        Ok((mut info, response)) => {
                            info.route = r.name.clone();
                            self.remember(&host, &r.name);
                            return Ok((r, info, response));
                        }
                        Err(e) => {
                            tracing::debug!("route {} failed: {e}", r.name);
                            if !e.kind.route_related() && e.kind != ErrorKind::Auth && next == 1 && exclude.is_none()
                                && self.cached_route(&host).is_some_and(|prev| Arc::ptr_eq(&prev, &r))
                            {
                                return Err(e);
                            }
                            errors.push((r.name.clone(), e));
                            if next < routes.len() {
                                pending.push(launch(routes[next].clone()));
                                next += 1;
                                deadline = tokio::time::Instant::now() + Duration::from_millis(200);
                            }
                        }
                    }
                }
                _ = tokio::time::sleep_until(deadline), if next < routes.len() => {
                    pending.push(launch(routes[next].clone()));
                    next += 1;
                    deadline = tokio::time::Instant::now() + Duration::from_millis(200);
                }
            }
        }
        // Prefer an answer from a server (HTTP status) over a transport failure.
        errors.sort_by_key(|(_, e)| if e.status.is_some() { 0 } else { 1 });
        let routes = errors
            .iter()
            .map(|(n, e)| crate::error::RouteFailure { route: n.clone(), status: e.status, message: e.message.clone() })
            .collect();
        let mut e = errors.into_iter().next().map(|(_, e)| e).unwrap_or_else(|| DlError::new(ErrorKind::Network, tr("没有可用线路")));
        e.routes = routes;
        Err(e)
    }
}

/// Scan well-known local proxy ports and keep only the ones that actually forward traffic.
pub async fn detect_local_proxies() -> Vec<String> {
    let mut open = Vec::new();
    let mut scans = FuturesUnordered::new();
    for &port in LOCAL_PROXY_PORTS {
        scans.push(async move {
            let ok = tokio::time::timeout(Duration::from_millis(250), tokio::net::TcpStream::connect(("127.0.0.1", port)))
                .await
                .map(|r| r.is_ok())
                .unwrap_or(false);
            (port, ok)
        });
    }
    while let Some((port, ok)) = scans.next().await {
        if ok {
            open.push(port);
        }
    }
    open.sort_by_key(|p| LOCAL_PROXY_PORTS.iter().position(|x| x == p));
    let mut checks = FuturesUnordered::new();
    for (i, port) in open.into_iter().enumerate() {
        checks.push(async move {
            for scheme in ["http", "socks5h"] {
                let p = format!("{scheme}://127.0.0.1:{port}");
                if verify_proxy(&p).await {
                    return Some((i, p));
                }
            }
            None
        });
    }
    let mut found = Vec::new();
    while let Some(r) = checks.next().await {
        if let Some(x) = r {
            found.push(x);
        }
    }
    found.sort();
    found.into_iter().map(|(_, p)| p).collect()
}

pub async fn verify_proxy(p: &str) -> bool {
    let Ok(client) = build_client(Some(p), false) else { return false };
    for u in ["https://www.gstatic.com/generate_204", "https://cp.cloudflare.com/generate_204", "https://connectivitycheck.platform.hicloud.com/generate_204"] {
        if let Ok(Ok(r)) = tokio::time::timeout(Duration::from_secs(5), client.get(u).send()).await {
            if r.status().is_success() || r.status().as_u16() == 204 {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProxyMode;

    #[test]
    fn proxy_discovery_keeps_warm_connections_and_respects_mode() {
        let mut settings = ProxySettings::default();
        settings.use_system = false;
        settings.auto_detect = true;
        settings.mode = ProxyMode::DirectOnly;
        let routes = RouteManager::new(settings.clone()).unwrap();
        let direct = routes.ordered(None).pop().unwrap();
        routes.set_detected(vec!["http://127.0.0.1:12340".into()]).unwrap();
        assert!(Arc::ptr_eq(&direct, &routes.ordered(None)[0]));
        let proxy = routes.all_routes()[1].clone();
        settings.mode = ProxyMode::ProxyOnly;
        routes.update_settings(settings).unwrap();
        assert_eq!(routes.ordered(None).len(), 1);
        assert!(Arc::ptr_eq(&proxy, &routes.ordered(None)[0]));
    }
}
