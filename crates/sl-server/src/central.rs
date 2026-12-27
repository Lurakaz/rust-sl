//! Central server URLs (`Centrals.CentralServerState`) and the public key refresh loop
//! (`ServerConsole.RefreshPublicKey`).
use sha2::{Digest, Sha256};
use sl_auth::keys::{self, CentralKey};
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tracing::{error, info};

/// `CentralServer.AllowedDomains`.
pub const ALLOWED_DOMAINS: [&str; 5] =
    ["scpslgame.com", "northwoodstudios.org", "scpsecretlab.com", "scpsecretlaboratory.com", "youshouldnthavebeenhacking.com"];

/// `CentralServerState` for a dedicated server (fallback server `api`, unless `-cs:` / test).
#[derive(Clone, Debug)]
pub struct Central {
    pub domain: String,
    pub selected: String,
    pub test: bool,
}

impl Default for Central {
    fn default() -> Self {
        Self { domain: "scpslgame.com".into(), selected: "api".into(), test: false }
    }
}

impl Central {
    /// `BuildUrl(server, path)`.
    pub fn build_url(&self, server: &str, path: &str) -> String {
        format!("https://{server}.{}/{path}", self.domain)
    }
    /// `StandardUrl`.
    pub fn standard_url(&self) -> String {
        self.build_url(&self.selected, "")
    }
    /// `MasterUrl`.
    pub fn master_url(&self) -> String {
        self.build_url(if self.test { "test" } else { "api" }, "")
    }

    /// Startup args: `-cs:<server>`, `-cstest` / `testserver.txt`, `--weak-http-security`.
    pub fn from_args(args: &[String], app_folder: &std::path::Path) -> Self {
        let mut c = Self::default();
        if args.iter().any(|a| a == "--weak-http-security") {
            c.domain = "scpsecretlaboratory.com".into();
        }
        for a in args {
            if a.len() > 4 && a.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("-cs:")) {
                let s = &a[4..];
                if is_valid_server(s) {
                    c.selected = s.to_string();
                } else {
                    error!("Failed to change Central Server - startup arg.");
                }
            } else if a.len() > 5 && a.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("-csd:")) {
                let d = a[5..].to_lowercase();
                if ALLOWED_DOMAINS.contains(&d.as_str()) {
                    c.domain = d;
                } else {
                    error!("Central Server second-level domain failed to change - startup arg.");
                }
            }
        }
        if app_folder.join("testserver.txt").exists() || args.iter().any(|a| a.eq_ignore_ascii_case("-cstest")) {
            c.selected = "test".into();
            c.test = true;
            info!("Using TEST central server: {}", c.master_url());
        }
        c
    }
}

/// `CentralServer.IsValidServer` (`^[a-zA-Z0-9]+$`).
fn is_valid_server(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[derive(serde::Deserialize)]
struct PublicKeyResponse {
    key: String,
    signature: String,
}

fn key_hash(pem: &str) -> String {
    Sha256::digest(pem.as_bytes()).iter().map(|b| format!("{b:02X}")).collect()
}

/// Background task: load cache, then download every 6 minutes. Never returns.
pub async fn refresh_public_key(central: Central, app_folder: PathBuf, major: u8, key: Arc<CentralKey>) {
    let mut cached_hash = String::new();
    if let Some(pem) = keys::read_cache(&app_folder) {
        match sl_auth::ecdsa::PublicKey::from_pem(&pem) {
            Ok(k) => {
                key.set(k);
                cached_hash = key_hash(&pem);
                info!("Loaded central server public key from cache.");
                info!("SHA256 of public key: {cached_hash}");
            }
            Err(e) => error!("Cached central server key is invalid: {e}"),
        }
    }
    info!("Downloading public key from central server...");
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(30)).build() {
        Ok(c) => c,
        Err(e) => {
            error!("Can't create HTTP client: {e}");
            return;
        }
    };
    let url = format!("{}v5/publickey.php?major={major}", central.standard_url());
    let mut last_hash = String::new();
    let mut first = true;
    loop {
        match fetch(&client, &url).await {
            Ok(r) => match keys::validate_download(&r.key, &r.signature) {
                Some(k) => {
                    key.set(k);
                    let h = key_hash(&r.key);
                    if h != last_hash {
                        last_hash = h.clone();
                        info!("Downloaded public key from central server.");
                        info!("SHA256 of public key: {h}");
                        if h != cached_hash {
                            if let Err(e) = keys::save_cache(&app_folder, &r.key, &r.signature) {
                                error!("Can't save central server key cache: {e}");
                            }
                        } else {
                            info!("SHA256 of cached key matches, no need to update cache.");
                        }
                    } else if first {
                        first = false;
                        info!("Refreshed public key of central server - key hash not changed.");
                    }
                }
                None => error!("Can't refresh central server public key - invalid signature!"),
            },
            Err(e) => info!("Can't refresh central server public key - {e}"),
        }
        tokio::time::sleep(Duration::from_secs(360)).await;
    }
}

/// `RefreshPublicKeyOnce`.
pub async fn refresh_public_key_once(central: Central, app_folder: PathBuf, major: u8, key: Arc<CentralKey>) {
    let url = format!("{}v5/publickey.php?major={major}", central.standard_url());
    let answer = get_text(&url).await.and_then(|text| {
        serde_json::from_str::<PublicKeyResponse>(&text).map_err(|e| e.to_string())
    });
    match answer.map(|r| (keys::validate_download(&r.key, &r.signature), r)) {
        Ok((Some(k), r)) => {
            key.set(k);
            info!("Downloaded public key from central server.");
            info!("SHA256 of public key: {}", key_hash(&r.key));
            if let Err(e) = keys::save_cache(&app_folder, &r.key, &r.signature) {
                error!("Can't save central server key cache: {e}");
            }
        }
        Ok((None, _)) => error!("Can't refresh central server public key - invalid signature!"),
        Err(e) => info!("Can't refresh central server public key - {e}"),
    }
}

/// HttpQuery.Get; the error text keeps the URL and its token out.
pub async fn get_text(url: &str) -> Result<String, String> {
    text(Duration::from_secs(30), |client| client.get(url)).await
}

/// HttpQuery.Post, with `ManagedHttp.TimeOut`.
pub async fn post(url: &str, body: String, content_type: &str) -> Result<String, String> {
    text(Duration::from_secs(15), |client| client.post(url).header("Content-Type", content_type).body(body.clone())).await
}
/// Over IPv4 where that works: the public list refuses servers that show up with an IPv6 address.
async fn text(timeout: Duration, request: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder) -> Result<String, String> {
    let send = async |from: Option<IpAddr>| {
        let client = reqwest::Client::builder().timeout(timeout).user_agent("SCPSL").local_address(from).build()?;
        request(&client).send().await
    };
    let answer = async {
        let mut answer = send(Some(Ipv4Addr::UNSPECIFIED.into())).await;
        if answer.as_ref().is_err_and(reqwest::Error::is_connect) {
            answer = send(None).await;
        }
        answer?.error_for_status()?.text().await
    };
    answer.await.map_err(|e: reqwest::Error| e.without_url().to_string())
}
pub async fn post_form(url: &str, body: String) -> Result<String, String> {
    post(url, body, "application/x-www-form-urlencoded").await
}

async fn fetch(client: &reqwest::Client, url: &str) -> reqwest::Result<PublicKeyResponse> {
    client.get(url).send().await?.error_for_status()?.json().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Answers one request with the kind of address it came from.
    async fn answer_one(listener: tokio::net::TcpListener) {
        let (mut stream, from) = listener.accept().await.unwrap();
        let _ = stream.read(&mut [0; 2048]).await.unwrap();
        let kind = if from.is_ipv4() { "IPv4" } else { "IPv6" };
        stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n{kind}").as_bytes()).await.unwrap();
    }

    #[tokio::test]
    async fn requests_use_ipv4_and_ipv6_only_without_it() {
        let v4 = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = v4.local_addr().unwrap().port();
        // Not every computer has IPv6.
        let v6 = tokio::net::TcpListener::bind(("::1", port)).await;
        tokio::spawn(answer_one(v4));
        assert_eq!(get_text(&format!("http://localhost:{port}/")).await.as_deref(), Ok("IPv4"));
        if let Ok(v6) = v6 {
            tokio::spawn(answer_one(v6));
            assert_eq!(post_form(&format!("http://[::1]:{port}/"), "a=b".into()).await.as_deref(), Ok("IPv6"));
        }
    }
}
