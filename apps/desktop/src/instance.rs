use std::collections::hash_map::RandomState;
use std::fs::{self, File, TryLockError};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::fsio;
use crate::paths::AppPaths;

const COMMAND: &str = "OPEN_SETTINGS_AND_SUMMON";
const ACK: &[u8] = b"OK\n";
const IO_TIMEOUT: Duration = Duration::from_millis(200);
const SIGNAL_DEADLINE: Duration = Duration::from_secs(2);
const RETRY_DELAY: Duration = Duration::from_millis(20);
const MAX_LINE: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstanceCommand {
    OpenSettingsAndSummon,
}

#[derive(Debug)]
pub enum AcquireResult {
    Primary(InstanceServer),
    SignaledExisting,
}

type Waker = Box<dyn Fn() + Send>;

pub struct InstanceServer {
    paths: AppPaths,
    address: SocketAddr,
    endpoint: String,
    commands: Receiver<InstanceCommand>,
    waker: Arc<Mutex<Option<Waker>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    _lock: Option<File>,
}

impl std::fmt::Debug for InstanceServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstanceServer")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

pub struct InstanceGuard;

impl InstanceGuard {
    pub fn acquire(data_dir: &Path) -> io::Result<AcquireResult> {
        fs::create_dir_all(data_dir)?;
        let paths = AppPaths::at(data_dir.to_path_buf());
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(paths.instance_lock())?;
        let deadline = Instant::now() + SIGNAL_DEADLINE;
        loop {
            match lock.try_lock() {
                Ok(()) => return serve(paths, Some(lock)).map(AcquireResult::Primary),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(_)) => {
                    return if signal(&paths) {
                        Ok(AcquireResult::SignaledExisting)
                    } else {
                        serve(paths, None).map(AcquireResult::Primary)
                    };
                }
            }
            if signal(&paths) {
                return Ok(AcquireResult::SignaledExisting);
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "another instance is running but did not answer",
                ));
            }
            thread::sleep(RETRY_DELAY);
        }
    }
}

fn session_token() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u32(std::process::id());
    hasher.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos()),
    );
    hasher.finish()
}

fn signal(paths: &AppPaths) -> bool {
    let Ok(endpoint) = fs::read_to_string(paths.instance_endpoint()) else {
        return false;
    };
    let mut fields = endpoint.split_whitespace();
    let (Some(Ok(port)), Some(Ok(token))) = (
        fields.next().map(str::parse::<u16>),
        fields.next().map(str::parse::<u64>),
    ) else {
        return false;
    };
    let exchange = || -> io::Result<bool> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let mut stream = TcpStream::connect_timeout(&address, IO_TIMEOUT)?;
        stream.set_read_timeout(Some(IO_TIMEOUT))?;
        stream.set_write_timeout(Some(IO_TIMEOUT))?;
        stream.write_all(format!("{COMMAND} {token}\n").as_bytes())?;
        let mut reply = [0; ACK.len()];
        stream.read_exact(&mut reply)?;
        Ok(reply == ACK)
    };
    exchange().unwrap_or(false)
}

fn serve(paths: AppPaths, lock: Option<File>) -> io::Result<InstanceServer> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let address = listener.local_addr()?;
    let token = session_token();
    let endpoint = format!("{} {token}\n", address.port());
    let target = paths.instance_endpoint();
    let temp = target.with_extension("endpoint.tmp");
    fsio::write_private(&temp, endpoint.as_bytes())?;
    fsio::replace(&temp, &target)?;
    let (sender, commands) = channel();
    let waker = Arc::new(Mutex::new(None));
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let waker = Arc::clone(&waker);
        let stop = Arc::clone(&stop);
        let expected = format!("{COMMAND} {token}");
        thread::Builder::new()
            .name("instance-listener".to_string())
            .spawn(move || accept(&listener, &expected, &sender, &waker, &stop))?
    };
    Ok(InstanceServer {
        paths,
        address,
        endpoint,
        commands,
        waker,
        stop,
        thread: Some(thread),
        _lock: lock,
    })
}

fn accept(
    listener: &TcpListener,
    expected: &str,
    sender: &Sender<InstanceCommand>,
    waker: &Mutex<Option<Waker>>,
    stop: &AtomicBool,
) {
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(mut stream) = stream else {
            thread::sleep(RETRY_DELAY);
            continue;
        };
        if read_line(&mut stream).as_deref() != Some(expected) {
            continue;
        }
        if sender.send(InstanceCommand::OpenSettingsAndSummon).is_err() {
            return;
        }
        if let Some(wake) = waker.lock().ok().as_deref().and_then(Option::as_ref) {
            wake();
        }
        let _ = stream.write_all(ACK);
    }
}

fn read_line(stream: &mut TcpStream) -> Option<String> {
    stream.set_read_timeout(Some(IO_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(IO_TIMEOUT)).ok()?;
    let deadline = Instant::now() + IO_TIMEOUT;
    let mut line = Vec::new();
    let mut chunk = [0; MAX_LINE];
    while line.len() < MAX_LINE && Instant::now() < deadline {
        let read = stream.read(&mut chunk).ok().filter(|&read| read > 0)?;
        line.extend_from_slice(&chunk[..read]);
        if let Some(end) = line.iter().position(|&byte| byte == b'\n') {
            line.truncate(end);
            return String::from_utf8(line).ok();
        }
    }
    None
}

impl InstanceServer {
    pub fn try_recv(&self) -> Option<InstanceCommand> {
        self.commands.try_recv().ok()
    }

    pub fn set_waker(&self, wake: Waker) {
        if let Ok(mut slot) = self.waker.lock() {
            *slot = Some(wake);
        }
    }
}

impl Drop for InstanceServer {
    fn drop(&mut self) {
        let target = self.paths.instance_endpoint();
        if fs::read_to_string(&target).is_ok_and(|current| current == self.endpoint) {
            let _ = fs::remove_file(&target);
        }
        self.stop.store(true, Ordering::SeqCst);
        if TcpStream::connect_timeout(&self.address, IO_TIMEOUT).is_ok() {
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
}
