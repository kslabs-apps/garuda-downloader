//! Name lookups that put an address that answers first (DM-009).
//!
//! hyper-util gives every address of a name an equal share of the connect timeout (30 s / 4 addresses = 7.5 s) and
//! tries them one after the other. When the first address of a name such as `release-assets.githubusercontent.com`
//! (four A records) cannot be reached from a network, each new connection waited 7.5 s for it, twice for a tiny
//! download (the probe, then the transfer): 15 s for 420 bytes, where curl, which races addresses, took 0.2 s.
use std::future::Future;
use std::net::SocketAddr;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use tokio::task::JoinSet;

/// The next address is tried this long after the one before it, like Happy Eyeballs (RFC 8305: 250 ms).
const STAGGER: Duration = Duration::from_millis(250);
/// Racing never takes longer than this; then the addresses are left in their order.
const LIMIT: Duration = Duration::from_secs(2);

/// Resolves a name and puts the address that connects first at the front.
pub(crate) struct ReachableFirst {
    pub port: u16,
}

impl Resolve for ReachableFirst {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        let port = self.port;
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port)).await?.collect();
            let ordered = reachable_first(addrs, STAGGER, LIMIT, |a| async move { tokio::net::TcpStream::connect(a).await.is_ok() }).await;
            crate::http::trace(|| format!("engine dns: {host} -> {ordered:?}"));
            Ok(Box::new(ordered.into_iter()) as Addrs)
        })
    }
}

/// [`addrs`] with the first one for which `connect` succeeds moved to the front. Each address is tried `stagger`
/// after the one before; nothing connecting within `limit` (or a single address) leaves the order as it was.
pub(crate) async fn reachable_first<F, Fut>(addrs: Vec<SocketAddr>, stagger: Duration, limit: Duration, connect: F) -> Vec<SocketAddr>
where
    F: Fn(SocketAddr) -> Fut + Clone + Send + 'static,
    Fut: Future<Output = bool> + Send + 'static,
{
    if addrs.len() < 2 {
        return addrs;
    }
    let mut set = JoinSet::new();
    for (i, addr) in addrs.iter().copied().enumerate() {
        let connect = connect.clone();
        set.spawn(async move {
            tokio::time::sleep(stagger * i as u32).await;
            (addr, connect(addr).await)
        });
    }
    let winner = tokio::time::timeout(limit, async {
        while let Some(done) = set.join_next().await {
            if let Ok((addr, true)) = done {
                return Some(addr);
            }
        }
        None
    })
    .await
    .ok()
    .flatten();
    // Dropping the set stops the attempts still running.
    drop(set);
    match winner {
        Some(w) => std::iter::once(w).chain(addrs.into_iter().filter(|a| *a != w)).collect(),
        None => addrs,
    }
}

#[cfg(test)]
mod tests {
    include!("dns_test.rs");
}
