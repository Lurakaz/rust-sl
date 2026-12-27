//! Web requests of plugins in WebAssembly, which have no sockets of their own.
//!
//! They run on one thread in the background. A plugin that waits for an answer asks for it every
//! frame.
use reqwest::{redirect, Client, Method};
use serde::{Deserialize, Serialize};
use sl_plugin::abi;
use std::error::Error;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::OnceLock;
use std::time::Duration;
use tokio::runtime::{Builder, Handle};

/// Starts a request and answers with its number.
pub const SEND: u32 = abi::id("loader::http_send(Request,)u32");
/// The requests that are over since the last time.
pub const DONE: u32 = abi::id("loader::http_done()Vec<(u32,Result<Response,String>)>");
/// The size an answer can have.
const BIGGEST: usize = 32 << 20;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// In seconds.
    pub timeout: f32,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
type Done = (u32, Result<Response, String>);

/// The requests of one plugin.
pub struct Requests {
    last: u32,
    sender: Sender<Done>,
    receiver: Receiver<Done>,
}
impl Default for Requests {
    fn default() -> Self {
        let (sender, receiver) = channel();
        Self { last: 0, sender, receiver }
    }
}
impl Requests {
    pub fn send(&mut self, request: Request) -> u32 {
        self.last = self.last.wrapping_add(1);
        let (number, sender) = (self.last, self.sender.clone());
        match background() {
            // Nobody waits anymore if the plugin was stopped meanwhile.
            Ok((handle, client)) => drop(handle.spawn(async move {
                let _ = sender.send((number, run(client, request).await));
            })),
            Err(e) => drop(sender.send((number, Err(e.clone())))),
        }
        number
    }
    pub fn done(&self) -> Vec<Done> {
        self.receiver.try_iter().collect()
    }
}

fn background() -> Result<&'static (Handle, Client), &'static String> {
    static BACKGROUND: OnceLock<Result<(Handle, Client), String>> = OnceLock::new();
    let start = || -> Result<_, Box<dyn Error>> {
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let handle = runtime.handle().clone();
        std::thread::Builder::new()
            .name("plugin requests".into())
            .spawn(move || runtime.block_on(std::future::pending::<()>()))?;
        let client = Client::builder().user_agent("rust-sl").redirect(redirect::Policy::limited(5)).build()?;
        Ok((handle, client))
    };
    BACKGROUND.get_or_init(|| start().map_err(|e| e.to_string())).as_ref()
}

async fn run(client: &Client, request: Request) -> Result<Response, String> {
    let method = Method::from_bytes(request.method.as_bytes()).map_err(|e| e.to_string())?;
    let timeout = Duration::try_from_secs_f32(request.timeout).unwrap_or(Duration::MAX);
    let mut builder = client.request(method, &request.url).timeout(timeout.min(Duration::from_secs(600)));
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    // Addresses can hold secrets, like the ones of webhooks, and errors end up in logs.
    let text = |e: reqwest::Error| {
        let e = e.without_url();
        // The outer error often only says that it failed.
        let (mut text, mut reason) = (e.to_string(), e.source());
        while let Some(r) = reason {
            text += &format!(": {r}");
            reason = r.source();
        }
        text
    };
    let mut response = builder.body(request.body).send().await.map_err(text)?;
    let header = |(name, value): (&reqwest::header::HeaderName, &reqwest::header::HeaderValue)| {
        (name.to_string(), String::from_utf8_lossy(value.as_bytes()).into_owned())
    };
    let (status, headers) = (response.status().as_u16(), response.headers().iter().map(header).collect());
    let mut body = Vec::new();
    while let Some(part) = response.chunk().await.map_err(text)? {
        if body.len() + part.len() > BIGGEST {
            return Err(format!("the answer is bigger than {} MB", BIGGEST >> 20));
        }
        body.extend_from_slice(&part);
    }
    Ok(Response { status, headers, body })
}

#[test]
fn requests_get_their_answers() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut asked = Vec::new();
        while !asked.ends_with(b"hello") {
            let mut part = [0; 1024];
            let count = stream.read(&mut part).unwrap();
            asked.extend(&part[..count]);
        }
        stream.write_all(b"HTTP/1.1 404 Not Found\r\nX-Test: yes\r\nContent-Length: 4\r\n\r\ngone").unwrap();
        String::from_utf8(asked).unwrap()
    });
    let mut requests = Requests::default();
    let request = |url: String| Request {
        method: "POST".into(),
        url,
        headers: vec![("X-Color".into(), "red".into())],
        body: b"hello".into(),
        timeout: 10.,
    };
    let first = requests.send(request(format!("http://{address}/secret")));
    let broken = requests.send(request("nothing".into()));
    let mut done = Vec::new();
    while done.len() < 2 {
        done.extend(requests.done());
        std::thread::sleep(Duration::from_millis(5));
    }
    done.sort_by_key(|d| d.0);
    assert_eq!([done[0].0, done[1].0], [first, broken]);
    let response = done[0].1.as_ref().unwrap();
    assert_eq!((response.status, response.body.as_slice()), (404, b"gone".as_slice()));
    assert!(response.headers.contains(&("x-test".into(), "yes".into())));
    assert!(done[1].1.is_err());
    let asked = server.join().unwrap();
    assert!(asked.starts_with("POST /secret HTTP/1.1\r\n") && asked.contains("x-color: red\r\n"), "{asked}");
    // Nothing listens there anymore, and the error does not tell the address.
    let number = requests.send(request(format!("http://{address}/secret")));
    let error = loop {
        if let Some((n, result)) = requests.done().pop() {
            break (n == number).then(|| result.unwrap_err()).unwrap();
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(!error.contains("secret") && error.len() > 10, "{error}");
}
