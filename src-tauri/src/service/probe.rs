//! Probe a registered service (mirrors upstream service-probe.ts).
use super::registration::Registration;
use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum ProbeResult {
    Ready { version: String, pid: u32 },
    Waiting,
    Failed,
    Incompatible,
    Unreachable,
}

#[derive(Deserialize)]
struct Info {
    version: String,
    pid: u32,
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().expect("http client")
}

pub async fn probe(client: &reqwest::Client, reg: &Registration) -> ProbeResult {
    let url = format!("{}/api/info", reg.url.trim_end_matches('/'));
    let mut req = client.get(url).timeout(Duration::from_secs(2));
    if let Some(pw) = &reg.password {
        req = req.basic_auth("opencode", Some(pw));
    }
    let res = match req.send().await {
        Ok(r) => r,
        Err(_) => return ProbeResult::Unreachable,
    };
    match res.status().as_u16() {
        200 => match res.json::<Info>().await {
            Ok(i) if i.pid == reg.pid && reg.version.as_ref().is_none_or(|v| *v == i.version) => {
                ProbeResult::Ready { version: i.version, pid: i.pid }
            }
            _ => ProbeResult::Unreachable,
        },
        404 => ProbeResult::Incompatible,
        500 => ProbeResult::Failed,
        _ => ProbeResult::Waiting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Serve one raw HTTP response; returns the base URL and a channel carrying the request text.
    async fn serve(status: &str, body: &str) -> (String, tokio::sync::oneshot::Receiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let (tx, rx) = tokio::sync::oneshot::channel();
        let resp = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{body}", body.len());
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut buf = vec![0u8; 4096];
            let n = s.read(&mut buf).await.unwrap();
            let _ = tx.send(String::from_utf8_lossy(&buf[..n]).to_string());
            s.write_all(resp.as_bytes()).await.unwrap();
        });
        (url, rx)
    }

    fn reg(url: &str, pid: u32, pw: Option<&str>, version: Option<&str>) -> Registration {
        Registration { id: None, version: version.map(Into::into), url: url.into(), pid, password: pw.map(Into::into) }
    }

    #[tokio::test]
    async fn ready_sends_basic_auth() {
        let (url, rx) = serve("200 OK", r#"{"version":"2.4.3","pid":7}"#).await;
        let r = probe(&client(), &reg(&url, 7, Some("pw"), Some("2.4.3"))).await;
        assert_eq!(r, ProbeResult::Ready { version: "2.4.3".into(), pid: 7 });
        let req = rx.await.unwrap().to_lowercase();
        // base64("opencode:pw") = b3BlbmNvZGU6cHc=
        assert!(req.contains("authorization: basic b3blbmnvzgu6chc="), "{req}");
    }

    #[tokio::test]
    async fn pid_and_version_mismatch_unreachable() {
        let (url, _rx) = serve("200 OK", r#"{"version":"2.4.3","pid":7}"#).await;
        assert_eq!(probe(&client(), &reg(&url, 8, None, None)).await, ProbeResult::Unreachable);
        let (url, _rx) = serve("200 OK", r#"{"version":"2.4.3","pid":7}"#).await;
        assert_eq!(probe(&client(), &reg(&url, 7, None, Some("9.9.9"))).await, ProbeResult::Unreachable);
        let (url, _rx) = serve("200 OK", "nope").await;
        assert_eq!(probe(&client(), &reg(&url, 7, None, None)).await, ProbeResult::Unreachable);
    }

    #[tokio::test]
    async fn status_branches() {
        for (st, want) in [("404 Not Found", ProbeResult::Incompatible), ("500 Internal Server Error", ProbeResult::Failed), ("503 Service Unavailable", ProbeResult::Waiting)] {
            let (url, _rx) = serve(st, "{}").await;
            assert_eq!(probe(&client(), &reg(&url, 1, None, None)).await, want, "{st}");
        }
        assert_eq!(probe(&client(), &reg("http://127.0.0.1:1", 1, None, None)).await, ProbeResult::Unreachable);
    }
}
