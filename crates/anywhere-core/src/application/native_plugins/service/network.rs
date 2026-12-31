//! HTTPS tasks belong to one explicit action. No VM or broker lock crosses an await.
use super::super::runtime::{NativeCurrent, NativeHostError as Error};
use reqwest::{redirect::Policy, Client, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    net::IpAddr,
    sync::{mpsc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio::{runtime::Runtime, sync::Semaphore, task::JoinHandle};

const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_TASKS: u32 = 4;
static SLOTS: Semaphore = Semaphore::const_new(16);
static IO: LazyLock<std::io::Result<Runtime>> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .max_blocking_threads(8)
        .thread_name("plugin-https")
        .enable_all()
        .build()
});

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    url: Url,
    method: String,
    body: Option<String>,
    authorization: Option<String>,
}

impl Request {
    fn validate(&self, domains: &[String]) -> Result<(), Error> {
        let url = &self.url;
        let domain = url.domain().ok_or(Error::PermissionDenied)?;
        if url.scheme() != "https"
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
            || !domains.iter().any(|d| d == domain)
        {
            return Err(Error::PermissionDenied);
        }
        if !matches!(
            (&*self.method, &self.body),
            ("GET", None) | ("POST", Some(_))
        ) || self
            .authorization
            .as_ref()
            .is_some_and(|s| s.len() > 4096 || !s.bytes().all(|b| (32..=126).contains(&b)))
        {
            return Err(Error::InvalidRequest);
        }
        Ok(())
    }

    async fn execute(self, current: NativeCurrent) -> Result<Value, Error> {
        let domain = self.url.domain().ok_or(Error::PermissionDenied)?;
        let addresses = tokio::net::lookup_host((domain, 443))
            .await
            .map_err(|_| Error::HostFailure)?
            .collect::<Vec<_>>();
        if addresses.is_empty() || addresses.iter().any(|addr| !public(addr.ip())) {
            return Err(Error::PermissionDenied);
        }
        // Pin exactly the checked answers. Do not allow a redirect or proxy to change the peer.
        let client = Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(Policy::none())
            .resolve_to_addrs(domain, &addresses)
            .build()
            .map_err(|_| Error::HostFailure)?;
        let mut request = match self.body {
            Some(body) => client
                .post(self.url)
                .header("content-type", "application/json")
                .body(body),
            None => client.get(self.url),
        };
        if let Some(auth) = self.authorization {
            request = request.header("authorization", auth);
        }
        if !current() {
            return Err(Error::Cancelled);
        }
        let mut response = request.send().await.map_err(|_| Error::HostFailure)?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::HostFailure)? {
            if body.len() + chunk.len() > 48 * 1024 {
                return Err(Error::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        let body = String::from_utf8(body).map_err(|_| Error::InvalidRequest)?;
        Ok(json!({"status":response.status().as_u16(), "body":body}))
    }
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => !matches!(
            ip.octets(),
            [0 | 10 | 127, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, ..]
                | [192, 88, 99, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
                | [224..=255, ..]
        ),
        IpAddr::V6(ip) => {
            matches!(ip.segments()[0], 0x2000..=0x3fff)
                && !matches!(
                    ip.segments(),
                    [0x2001, 0..=0x1ff | 0xdb8, ..] | [0x2002, ..] | [0x3fff, 0..=0xfff, ..]
                )
        }
    }
}

struct Task {
    job: JoinHandle<()>,
    result: mpsc::Receiver<Result<Value, Error>>,
}

impl Drop for Task {
    fn drop(&mut self) {
        self.job.abort();
    }
}

#[derive(Default)]
struct State {
    started: u32,
    deadline: Option<Instant>,
    pending: BTreeMap<u32, Task>,
}

#[derive(Default)]
pub(super) struct Tasks(Mutex<State>);

impl Tasks {
    pub(super) fn start(
        &self,
        params: Value,
        domains: &[String],
        current: NativeCurrent,
    ) -> Result<Value, Error> {
        let request: Request = serde_json::from_value(params).map_err(|_| Error::InvalidRequest)?;
        request.validate(domains)?;
        let mut state = self.0.lock().map_err(|_| Error::HostFailure)?;
        if state.started >= MAX_TASKS {
            return Err(Error::QuotaExceeded);
        }
        let slot = SLOTS.try_acquire().map_err(|_| Error::QuotaExceeded)?;
        let runtime = IO.as_ref().map_err(|_| Error::HostFailure)?;
        let deadline = *state
            .deadline
            .get_or_insert_with(|| Instant::now() + TIMEOUT);
        if Instant::now() >= deadline {
            return Err(Error::Timeout);
        }
        let (tx, result) = mpsc::channel();
        let job = runtime.spawn(async move {
            let _slot = slot;
            let value = tokio::time::timeout_at(deadline.into(), request.execute(current))
                .await
                .unwrap_or(Err(Error::Timeout));
            let _ = tx.send(value);
        });
        state.started += 1;
        let id = state.started;
        state.pending.insert(id, Task { job, result });
        Ok(json!(id))
    }

    pub(super) fn finish(
        &self,
        params: Value,
        cancel: bool,
        check: impl Fn() -> Result<(), Error>,
    ) -> Result<Value, Error> {
        let id: u32 = serde_json::from_value(params).map_err(|_| Error::InvalidRequest)?;
        let task = self
            .0
            .lock()
            .map_err(|_| Error::HostFailure)?
            .pending
            .remove(&id)
            .ok_or(Error::InvalidHandle)?;
        if cancel {
            return Ok(Value::Null);
        }
        loop {
            check()?;
            match task.result.recv_timeout(Duration::from_millis(25)) {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(Error::HostFailure),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_https_authority_and_finite_request_shape() {
        let domains = vec!["api.example.com".to_owned()];
        let validate = |url: &str, method: &str, body: Option<&str>| {
            let request: Request =
                serde_json::from_value(json!({"url":url,"method":method,"body":body})).unwrap();
            request.validate(&domains)
        };
        let good = "https://api.example.com/path?q=1";
        assert!(validate(good, "GET", None).is_ok());
        assert!(validate(good, "POST", Some("{}")).is_ok());
        for url in [
            "http://api.example.com",
            "https://user@api.example.com",
            "https://api.example.com:8443",
            "https://api.example.com.other.org",
            "https://sub.api.example.com",
            "https://127.0.0.1",
            "https://[::1]",
        ] {
            assert_eq!(validate(url, "GET", None), Err(Error::PermissionDenied));
        }
        assert_eq!(validate(good, "GET", Some("x")), Err(Error::InvalidRequest));
        assert_eq!(validate(good, "PUT", None), Err(Error::InvalidRequest));
    }

    #[test]
    fn only_global_addresses_can_be_pinned() {
        for addr in [
            "127.0.0.1",
            "169.254.169.254",
            "10.0.0.1",
            "100.64.1.2",
            "192.168.0.1",
            "172.31.0.1",
            "224.1.1.1",
            "::",
            "::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "fc00::1",
            "64:ff9b::1",
            "2002::1",
            "2001:db8::1",
        ] {
            assert!(!public(addr.parse().unwrap()), "{addr}");
        }
        for addr in ["8.8.8.8", "2606:4700:4700::1111"] {
            assert!(public(addr.parse().unwrap()));
        }
    }

    #[test]
    fn tasks_are_consumed_once_and_cancelled_on_expiry() {
        let tasks = Tasks::default();
        let (tx, result) = mpsc::channel();
        let job = IO.as_ref().unwrap().spawn(std::future::pending());
        let aborted = job.abort_handle();
        tasks
            .0
            .lock()
            .unwrap()
            .pending
            .insert(1, Task { job, result });
        assert_eq!(
            tasks.finish(json!(1), false, || Err(Error::Cancelled)),
            Err(Error::Cancelled)
        );
        assert_eq!(
            tasks.finish(json!(1), true, || Ok(())),
            Err(Error::InvalidHandle)
        );
        assert!(tx.send(Ok(Value::Null)).is_err());
        for _ in 0..100 {
            if aborted.is_finished() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("task outlived invocation");
    }
}
