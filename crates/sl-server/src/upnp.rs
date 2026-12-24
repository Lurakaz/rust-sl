//! LiteNetLib4MirrorUtils.ForwardPort: opens the game port on the router over UPnP.
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::Instant;

/// Simple Service Discovery Protocol.
const SSDP: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(239, 255, 255, 250)), 1900);
/// The services that map ports, in the order they are tried.
const SERVICES: [&str; 3] = [
    "urn:schemas-upnp-org:service:WANIPConnection:2",
    "urn:schemas-upnp-org:service:WANIPConnection:1",
    "urn:schemas-upnp-org:service:WANPPPConnection:1",
];
/// ApplicationName, shown by the router.
const DESCRIPTION: &str = "SCPSL";
const TIMEOUT: Duration = Duration::from_secs(10);

/// Runs once per process, in the background.
pub async fn forward_port(bind: Ipv4Addr, port: u16) {
    match forward(bind, port, SSDP, TIMEOUT).await {
        Ok(()) => tracing::info!("Port {port} forwarded successfully!"),
        Err(e) => tracing::warn!("UPnP failed: {e}"),
    }
}

async fn forward(bind: Ipv4Addr, port: u16, ssdp: SocketAddr, timeout: Duration) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    let socket = UdpSocket::bind((bind, 0)).await.map_err(text)?;
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())?;
    let deadline = Instant::now() + timeout;
    let mut search = tokio::time::interval(Duration::from_secs(1));
    let mut tried = Vec::new();
    let mut error = "No UPnP device was found.".to_owned();
    let mut buffer = [0; 2048];
    loop {
        let (size, from) = tokio::select! {
            () = tokio::time::sleep_until(deadline) => return Err(error),
            _ = search.tick() => {
                for service in SERVICES {
                    let request = format!(
                        "M-SEARCH * HTTP/1.1\r\nHOST: {ssdp}\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: {service}\r\n\r\n"
                    );
                    if let Err(e) = socket.send_to(request.as_bytes(), ssdp).await {
                        error = e.to_string();
                    }
                }
                continue;
            }
            // Windows reports unreachable hosts here.
            received = socket.recv_from(&mut buffer) => match received {
                Ok(received) => received,
                Err(_) => continue,
            },
        };
        let Some(location) = location(&buffer[..size], from.ip()) else { continue };
        if tried.contains(&location) {
            continue;
        }
        tried.push(location.clone());
        match map(&http, location, from, port).await {
            Ok(()) => return Ok(()),
            Err(e) => error = e,
        }
    }
}

/// The LOCATION of a search response. A device only describes itself.
fn location(response: &[u8], from: IpAddr) -> Option<reqwest::Url> {
    let response = std::str::from_utf8(response).ok()?;
    let value = response.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("location"))?.1;
    let url = reqwest::Url::parse(value.trim()).ok()?;
    (url.scheme() == "http" && url.host_str()?.parse() == Ok(from)).then_some(url)
}

/// The control URL of the first service that maps ports.
fn control(description: &str, location: &reqwest::Url) -> Option<(&'static str, reqwest::Url)> {
    let field = |text: &str, tag: &str| {
        let (_, rest) = text.split_once(&format!("<{tag}>"))?;
        Some(rest.split_once(&format!("</{tag}>"))?.0.trim().to_owned())
    };
    SERVICES.iter().find_map(|&service| {
        let block = description.split("<service>").skip(1).find(|b| field(b, "serviceType").as_deref() == Some(service))?;
        let url = location.join(&field(block, "controlURL")?).ok()?;
        (url.host_str() == location.host_str()).then_some((service, url))
    })
}

/// AddPortMapping, for good.
async fn map(http: &reqwest::Client, location: reqwest::Url, device: SocketAddr, port: u16) -> Result<(), String> {
    let text = |e: reqwest::Error| e.to_string();
    let description = http.get(location.clone()).send().await.map_err(text)?.text().await.map_err(text)?;
    let (service, url) = control(&description, &location).ok_or("The router does not map ports.")?;
    // The address this machine uses to talk to the router.
    let route = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect(device).and_then(|()| s.local_addr()));
    let client = route.map_err(|e| e.to_string())?.ip();
    let body = format!(
        "<?xml version=\"1.0\"?>\
         <s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\
         <u:AddPortMapping xmlns:u=\"{service}\"><NewRemoteHost></NewRemoteHost>\
         <NewExternalPort>{port}</NewExternalPort><NewProtocol>UDP</NewProtocol>\
         <NewInternalPort>{port}</NewInternalPort><NewInternalClient>{client}</NewInternalClient>\
         <NewEnabled>1</NewEnabled><NewPortMappingDescription>{DESCRIPTION}</NewPortMappingDescription>\
         <NewLeaseDuration>0</NewLeaseDuration></u:AddPortMapping></s:Body></s:Envelope>"
    );
    let request = http
        .post(url)
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPAction", format!("\"{service}#AddPortMapping\""))
        .body(body);
    let response = request.send().await.map_err(text)?;
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    let answer = response.text().await.unwrap_or_default();
    let reason = answer.split_once("<errorDescription>").and_then(|(_, r)| r.split_once("</errorDescription>"));
    Err(reason.map_or_else(|| status.to_string(), |(reason, _)| reason.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// A router that answers searches and `status` to mappings, and tells what it was asked.
    async fn router(status: &'static str) -> (SocketAddr, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let ssdp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let web = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (address, port) = (ssdp.local_addr().unwrap(), web.local_addr().unwrap().port());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        tokio::spawn(async move {
            let mut buffer = [0; 1024];
            loop {
                let (size, from) = ssdp.recv_from(&mut buffer).await.unwrap();
                assert!(buffer[..size].starts_with(b"M-SEARCH * HTTP/1.1\r\n"));
                let answer = format!("HTTP/1.1 200 OK\r\nLocation: http://127.0.0.1:{port}/root.xml\r\n\r\n");
                ssdp.send_to(answer.as_bytes(), from).await.unwrap();
            }
        });
        tokio::spawn(async move {
            loop {
                let (mut stream, _) = web.accept().await.unwrap();
                let mut request = String::new();
                let mut buffer = [0; 4096];
                while !(request.starts_with("GET") && request.ends_with("\r\n\r\n") || request.ends_with("</s:Envelope>")) {
                    let size = stream.read(&mut buffer).await.unwrap();
                    request += std::str::from_utf8(&buffer[..size]).unwrap();
                }
                let (status, body) = if request.starts_with("GET /root.xml ") {
                    let service = "<serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType>";
                    let other = "<service><serviceType>urn:other:1</serviceType><controlURL>/no</controlURL></service>";
                    ("200 OK", format!("<root>{other}<service>{service}<controlURL>/ctl</controlURL></service></root>"))
                } else {
                    (status, "<errorDescription>ConflictInMappingEntry</errorDescription>".to_owned())
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                stream.write_all((head + &body).as_bytes()).await.unwrap();
                let _ = tx.send(request);
            }
        });
        (address, rx)
    }

    #[tokio::test]
    async fn the_router_maps_the_game_port() {
        let (ssdp, mut requests) = router("200 OK").await;
        forward(Ipv4Addr::LOCALHOST, 7777, ssdp, Duration::from_secs(5)).await.unwrap();
        assert!(requests.recv().await.unwrap().starts_with("GET /root.xml "));
        let map = requests.recv().await.unwrap();
        assert!(map.starts_with("POST /ctl "));
        assert!(map.to_lowercase().contains("soapaction: \"urn:schemas-upnp-org:service:wanipconnection:1#addportmapping\""));
        for field in [
            "<NewExternalPort>7777</NewExternalPort>",
            "<NewProtocol>UDP</NewProtocol>",
            "<NewInternalClient>127.0.0.1</NewInternalClient>",
            "<NewLeaseDuration>0</NewLeaseDuration>",
        ] {
            assert!(map.contains(field), "{map}");
        }
    }

    #[tokio::test]
    async fn failures_are_explained() {
        let short = Duration::from_millis(300);
        let (ssdp, _requests) = router("500 Internal Server Error").await;
        assert_eq!(forward(Ipv4Addr::LOCALHOST, 7777, ssdp, short).await, Err("ConflictInMappingEntry".into()));
        let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let result = forward(Ipv4Addr::LOCALHOST, 7777, silent.local_addr().unwrap(), short).await;
        assert_eq!(result, Err("No UPnP device was found.".into()));
        // Another machine is not contacted.
        let answer = b"HTTP/1.1 200 OK\r\nLOCATION: http://192.0.2.1/root.xml\r\n\r\n";
        assert_eq!(location(answer, Ipv4Addr::LOCALHOST.into()), None);
        assert!(location(answer, Ipv4Addr::new(192, 0, 2, 1).into()).is_some());
    }
}
