use crate::metrics::system_tool;
use std::{
    io::{Read, Write},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
        Arc,
    },
    thread,
    time::Duration,
};
pub enum Stage {
    Upload(f64),
    Done(f64, f64),
    Failed,
}
pub struct Test {
    pub rx: Receiver<Stage>,
    stop: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}
impl Drop for Test {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.join.take() {
            let _ = t.join();
        }
    }
}
impl Test {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let join = thread::spawn(move || {
            let result = transfer(false, &flag).and_then(|down| {
                tx.send(Stage::Upload(down)).ok()?;
                transfer(true, &flag).map(|up| Stage::Done(down, up))
            });
            let _ = tx.send(result.unwrap_or(Stage::Failed));
        });
        Self {
            rx,
            stop,
            join: Some(join),
        }
    }
}
fn transfer(upload: bool, stop: &AtomicBool) -> Option<f64> {
    if stop.load(Ordering::Acquire) {
        return None;
    }
    let mut c = system_tool("curl.exe");
    #[cfg(not(test))]
    let address = "https://speed.cloudflare.com";
    #[cfg(test)]
    let address = LOCAL.get()?.as_str();
    #[cfg(test)]
    c.args(["-q", "--noproxy", "*"]);
    c.args([
        "-q",
        "-s",
        "--fail",
        "--connect-timeout",
        "6",
        "--max-time",
        "35",
        "-A",
        "Pulse",
        "-o",
        "NUL",
        "-w",
        "%{http_code} %{size_download} %{size_upload} %{time_total}",
    ])
    .stderr(Stdio::null())
    .stdout(Stdio::piped());
    if upload {
        c.args([
            "-H",
            "Content-Type: application/octet-stream",
            "--data-binary",
            "@-",
            &format!("{address}/__up"),
        ])
        .stdin(Stdio::piped());
    } else {
        c.arg(format!("{address}/__down?bytes=20000000"))
            .stdin(Stdio::null());
    }
    let mut child = c.spawn().ok()?;
    if let Some(mut w) = child.stdin.take() {
        thread::spawn(move || {
            let _ = w.write_all(&vec![0; 5_000_000]);
        });
    }
    loop {
        if stop.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        match child.try_wait() {
            Ok(Some(s)) => {
                if !s.success() {
                    return None;
                }
                break;
            }
            Ok(None) => thread::sleep(Duration::from_millis(50)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    child.stdout?.read_to_string(&mut out).ok()?;
    parse(&out, upload)
}
fn parse(out: &str, upload: bool) -> Option<f64> {
    let fields: Vec<_> = out.split_whitespace().collect();
    if fields.len() != 4 || !fields[0].starts_with('2') {
        return None;
    }
    let bytes = fields[if upload { 2 } else { 1 }].parse::<u64>().ok()?;
    let elapsed = fields[3].parse::<f64>().ok()?;
    (bytes == if upload { 5000000 } else { 20000000 } && elapsed > 0. && elapsed.is_finite())
        .then_some(bytes as f64 * 8e-6 / elapsed)
}
#[test]
fn speed_parse() {
    assert_eq!(parse("200 20000000 0 2.0", false), Some(80.));
    assert_eq!(parse("200 16 5000000 4", true), Some(10.));
    assert_eq!(parse("200 400 0 0.1", false), None);
    assert_eq!(parse("403 0 5000000 1", true), None)
}
#[cfg(test)]
static LOCAL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
#[test]
fn loopback() {
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    LOCAL
        .set(format!("http://{}", server.local_addr().unwrap()))
        .unwrap();
    let worker = thread::spawn(move || {
        for up in [false, true] {
            let (mut socket, _) = server.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(6)))
                .unwrap();
            let mut r = BufReader::new(socket.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            assert!(line.starts_with(if up {
                "POST /__up "
            } else {
                "GET /__down?bytes=20000000 "
            }));
            loop {
                line.clear();
                assert!(r.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                if line.to_lowercase().starts_with("expect:") {
                    socket.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap()
                }
            }
            if up {
                let mut payload = vec![1; 5_000_000];
                r.read_exact(&mut payload).unwrap();
                assert!(payload.iter().all(|b| *b == 0));
            }
            let n = if up { 0 } else { 20_000_000 };
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            socket.write_all(&vec![0; n]).unwrap();
        }
    });
    let t = Test::start();
    assert!(matches!(t.rx.recv_timeout(Duration::from_secs(8)),Ok(Stage::Upload(n)) if n>0.));
    assert!(matches!(t.rx.recv_timeout(Duration::from_secs(8)),Ok(Stage::Done(d,u)) if d>0.&&u>0.));
    worker.join().unwrap();
    assert!(transfer(false, &AtomicBool::new(true)).is_none());
}
