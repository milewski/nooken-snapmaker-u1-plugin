use crate::printer;
use serde_json::{Value, json};
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tungstenite::{Error, Message, WebSocket};

const LEASE: Duration = Duration::from_secs(4);
const STALE: Duration = Duration::from_secs(6);
const RENEW: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct Feed {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    target: Option<Target>,
    frame: Option<Arc<Frame>>,
    failed: bool,
}

#[derive(Clone)]
struct Target {
    address: String,
    generation: u64,
    expires: Instant,
}

pub struct Frame {
    pub jpeg: Vec<u8>,
    pub png: Vec<u8>,
}

pub enum Image {
    Waiting,
    Unavailable,
    Frame(Arc<Frame>),
}

struct Session {
    socket: WebSocket<TcpStream>,
    renew_at: Instant,
    last_change: Instant,
    previous: Vec<u8>,
}

impl Feed {
    pub fn latest(&self, address: String, generation: u64) -> Image {
        let mut state = self.state.lock().unwrap();
        let now = Instant::now();
        if state.target.as_ref().is_none_or(|target| {
            target.generation != generation || target.address != address || target.expires <= now
        }) {
            state.frame = None;
            state.failed = false;
        }
        state.target = Some(Target {
            address,
            generation,
            expires: now + LEASE,
        });
        match (&state.frame, state.failed) {
            (Some(frame), _) => Image::Frame(Arc::clone(frame)),
            (_, true) => Image::Unavailable,
            _ => Image::Waiting,
        }
    }

    pub fn run(&self) {
        let mut session = None;
        let mut active = None;
        let mut retry_at = Instant::now();
        loop {
            let now = Instant::now();
            let requested = self
                .state
                .lock()
                .unwrap()
                .target
                .clone()
                .filter(|picked| picked.expires > now);
            let generation = requested.as_ref().map(|target| target.generation);
            if generation != active {
                session = None;
                active = generation;
                retry_at = now;
            }
            if let Some(target) = requested {
                if session.is_none() && now >= retry_at {
                    session = Session::connect(&target.address).ok();
                    if session.is_none() {
                        self.publish(&target, None, true);
                        retry_at = now + Duration::from_secs(2);
                    }
                }
                if let Some(camera) = &mut session {
                    match camera.poll(&target.address) {
                        Ok(Some(frame)) => self.publish(&target, Some(frame), false),
                        Ok(None) => {}
                        Err(()) => {
                            self.publish(&target, None, true);
                            session = None;
                            retry_at = now + Duration::from_secs(2);
                        }
                    }
                }
            }
            std::thread::sleep(TICK);
        }
    }

    fn publish(&self, target: &Target, frame: Option<Frame>, failed: bool) {
        let mut state = self.state.lock().unwrap();
        if state.target.as_ref().is_some_and(|current| {
            current.generation == target.generation && current.expires > Instant::now()
        }) {
            state.frame = frame.map(Arc::new);
            state.failed = failed;
        }
    }
}

impl Session {
    fn connect(address: &str) -> Result<Self, ()> {
        let address: SocketAddr = address.parse().map_err(|_| ())?;
        let tcp = TcpStream::connect_timeout(&address, Duration::from_secs(2)).map_err(|_| ())?;
        tcp.set_read_timeout(Some(Duration::from_secs(2)))
            .map_err(|_| ())?;
        tcp.set_write_timeout(Some(Duration::from_secs(1)))
            .map_err(|_| ())?;
        let url = format!("ws://{address}/websocket");
        let (socket, _) = tungstenite::client(url, tcp).map_err(|_| ())?;
        socket
            .get_ref()
            .set_read_timeout(Some(Duration::from_millis(35)))
            .map_err(|_| ())?;
        let now = Instant::now();
        let mut camera = Self {
            socket,
            renew_at: now,
            last_change: now,
            previous: Vec::new(),
        };
        camera.start()?;
        Ok(camera)
    }

    fn start(&mut self) -> Result<(), ()> {
        self.socket
            .send(Message::text(
                json!({"jsonrpc":"2.0","id":1,"method":"camera.start_monitor",
            "params":{"domain":"lan","interval":0}})
                .to_string(),
            ))
            .map_err(|_| ())?;
        self.renew_at = Instant::now() + RENEW;
        Ok(())
    }

    fn poll(&mut self, address: &str) -> Result<Option<Frame>, ()> {
        let now = Instant::now();
        if now >= self.renew_at {
            self.start()?;
        }
        if now.duration_since(self.last_change) >= STALE {
            return Err(());
        }
        match self.socket.read() {
            Ok(Message::Text(message)) => {
                if serde_json::from_str::<Value>(&message)
                    .is_ok_and(|reply| reply["id"] == 1 && reply.get("error").is_some())
                {
                    return Err(());
                }
            }
            Ok(Message::Close(_)) => return Err(()),
            Ok(_) => {}
            Err(Error::Io(error))
                if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {}
            Err(_) => return Err(()),
        }
        let Ok(jpeg) = printer::camera(address) else {
            return Ok(None);
        };
        if jpeg == self.previous {
            return Ok(None);
        }
        let first = self.previous.is_empty();
        self.previous = jpeg;
        // Snapmaker keeps the previous session's JPEG on disk. Wait for a replacement.
        if first {
            return Ok(None);
        }
        let Some(png) = printer::monitor_frame(&self.previous) else {
            return Ok(None);
        };
        self.last_change = now;
        Ok(Some(Frame {
            jpeg: self.previous.clone(),
            png,
        }))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.socket.send(Message::text(
            json!({"jsonrpc":"2.0","id":2,"method":"camera.stop_monitor",
            "params":{"domain":"lan"}})
            .to_string(),
        ));
        let _ = self.socket.close(None);
    }
}
