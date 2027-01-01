mod cls;
mod editor;
mod native;
mod ui;

use crate::{
    config::{self, Config},
    document::{Cursor, Document, EditorMode, Point},
    suggestion::{Api, Kind, Query, Suggestion, Trigger, short},
    transport::{Event, Server, write_host},
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    sync::mpsc::{Receiver, RecvTimeoutError, SyncSender},
    time::{Duration, Instant},
};

enum Call {
    Initialize,
    SignIn,
    Finish,
    SignOut,
    Predict(Query),
    Feedback,
}

enum HostCall {
    Snapshot(Option<u64>, Option<Trigger>),
    Verify(Suggestion),
    Account,
    Login(Value),
    Logout,
    Message { id: Value, actions: Vec<Value> },
}

struct Pending<T> {
    until: Instant,
    kind: T,
}

#[derive(Default)]
struct Connection {
    process: Option<Server>,
    initialized: bool,
    authorized: bool,
    inactive: bool,
    signing_out: bool,
    login_requested: bool,
    failed: bool,
    retry_at: Option<Instant>,
    version: String,
    commands: Vec<String>,
    pending: HashMap<u64, Pending<Call>>,
    cancelled: VecDeque<(u64, Api)>,
    cooldown: Option<Instant>,
    focus: Option<u64>,
}

pub struct App {
    tx: SyncSender<Event>,
    exit: bool,
    sequence: u64,
    generation: u64,
    config: Config,
    winc_version: String,
    root: Value,
    extra: Value,
    folders: Vec<Value>,
    privacy: crate::privacy::Privacy,
    protected: std::collections::HashSet<u64>,
    privacy_due: Option<Instant>,
    privacy_indicator: bool,
    host: HashMap<u64, Pending<HostCall>>,
    cls: Connection,
    npm_prefix: Option<std::path::PathBuf>,
    prefix_requested: bool,
    status: String,
    detail: String,
    // Only eligible local documents have text. For files that become eligible
    // after a settings change we obtain a fresh snapshot on activation.
    docs: HashMap<u64, Document>,
    recency: VecDeque<u64>,
    followed: HashMap<u64, (String, String)>,
    needs_snapshot: std::collections::HashSet<u64>,
    active: Option<u64>,
    cursor: Option<Cursor>,
    mode: EditorMode,
    dirty: Option<(u64, u64, Trigger)>,
    after_accept: Option<(u64, u64)>,
    scheduled: Option<(Instant, Query)>,
    shown: Option<Suggestion>,
    // Only cross-file offers need an explicit file switch before native display.
    jump: Option<(Cursor, Instant)>,
}

impl App {
    pub fn new(tx: SyncSender<Event>) -> Self {
        Self {
            tx,
            exit: false,
            sequence: 0,
            generation: 0,
            config: Config::read(&Value::Null),
            winc_version: String::new(),
            root: Value::Null,
            extra: Value::Null,
            folders: Vec::new(),
            privacy: Default::default(),
            protected: Default::default(),
            privacy_due: None,
            privacy_indicator: false,
            host: HashMap::new(),
            cls: Connection::default(),
            npm_prefix: None,
            prefix_requested: false,
            status: String::new(),
            detail: String::new(),
            docs: HashMap::new(),
            recency: VecDeque::new(),
            followed: HashMap::new(),
            needs_snapshot: Default::default(),
            active: None,
            cursor: None,
            mode: EditorMode::Typing,
            dirty: None,
            after_accept: None,
            scheduled: None,
            shown: None,
            jump: None,
        }
    }

    fn id(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    fn emit(&mut self, msg: Value) {
        if !self.exit && !write_host(&msg) {
            self.exit = true;
        }
    }

    fn tell(&mut self, method: &str, params: Value) {
        self.emit(json!({"jsonrpc":"2.0","method":method,"params":params}));
    }

    fn ask(&mut self, method: &str, params: Value, kind: HostCall) {
        let id = self.id();
        let seconds = match &kind {
            HostCall::Verify(_) | HostCall::Snapshot(..) => 5,
            _ => 300,
        };
        self.host.insert(
            id,
            Pending {
                until: Instant::now() + Duration::from_secs(seconds),
                kind,
            },
        );
        self.emit(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}));
    }

    fn send(&mut self, msg: Value) {
        if let Some(server) = &self.cls.process
            && !server.send(msg)
        {
            self.cls.failed = true;
        }
    }

    fn lsp(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc":"2.0","method":method,"params":params}));
    }

    fn call(&mut self, method: &str, params: Value, kind: Call) {
        let id = self.id();
        let seconds = match kind {
            Call::Finish => 600,
            Call::Initialize | Call::SignIn | Call::SignOut => 30,
            Call::Predict(_) => 15,
            Call::Feedback => 10,
        };
        self.cls.pending.insert(
            id,
            Pending {
                until: Instant::now() + Duration::from_secs(seconds),
                kind,
            },
        );
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}));
    }

    fn wake(&self) -> Option<Instant> {
        self.host
            .values()
            .map(|p| p.until)
            .chain(self.cls.pending.values().map(|p| p.until))
            .chain(self.scheduled.map(|s| s.0))
            .chain(self.jump.map(|j| j.1))
            .chain(self.cls.retry_at)
            .chain(self.privacy_due)
            .min()
    }

    fn tick(&mut self) {
        let now = Instant::now();
        if self.privacy_due.is_some_and(|due| due <= now) {
            self.refresh_privacy(None);
        }
        if self.cls.retry_at.is_some_and(|due| due <= now) {
            self.retry_install();
        }
        if self.cls.failed && self.cls.process.is_some() {
            self.disconnected("服务器写入失败或处理过慢，请点击状态栏重新连接");
        }
        let timed_out: Vec<_> = self
            .cls
            .pending
            .iter()
            .filter(|(_, p)| p.until <= now)
            .map(|(&id, _)| id)
            .collect();
        for id in timed_out {
            if let Some(p) = self.cls.pending.remove(&id) {
                self.lsp("$/cancelRequest", json!({"id":id}));
                match p.kind {
                    Call::Initialize => self.disconnected("服务器初始化超时，请检查路径并重新连接"),
                    Call::Feedback => (),
                    Call::Predict(q) => {
                        self.remember_cancel(id, q.api);
                        self.temporary("建议请求超时，已暂缓自动请求", q.trigger.manual());
                    }
                    _ => {
                        self.cls.signing_out = false;
                        self.set_status("账户操作超时", "请检查网络后重新连接");
                        self.notify("账户操作超时，请检查网络后重试", true);
                    }
                }
            }
        }
        let expired: Vec<_> = self
            .host
            .iter()
            .filter(|(_, p)| p.until <= now)
            .map(|(&id, _)| id)
            .collect();
        for id in expired {
            if let Some(p) = self.host.remove(&id) {
                self.tell("$/cancelRequest", json!({"id":id}));
                self.host_result(p.kind, &Value::Null);
            }
        }
        if self.jump.is_some_and(|j| j.1 <= now) {
            self.invalidate();
        }
        if let Some((due, q)) = self.scheduled
            && now >= due
        {
            self.scheduled = None;
            self.predict(q);
        }
    }

    pub fn run(&mut self, rx: Receiver<Event>) {
        while !self.exit {
            self.tick();
            if self.exit {
                break;
            }
            let event = match self.wake() {
                Some(t) => match rx.recv_timeout(t.saturating_duration_since(Instant::now())) {
                    Ok(e) => e,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(_) => break,
                },
                None => match rx.recv() {
                    Ok(e) => e,
                    Err(_) => break,
                },
            };
            match event {
                Event::Host(v) => self.host_event(v),
                Event::Server(g, v) if self.generation == g && self.cls.process.is_some() => {
                    // A policy may have changed while a prediction was in flight.
                    self.refresh_privacy(None);
                    self.server_event(v)
                }
                Event::Disconnected(g) if self.generation == g && self.cls.process.is_some() => {
                    self.disconnected(
                        "语言服务器已停止。请检查 Node.js、服务器版本或网络，然后重新连接",
                    )
                }
                Event::NpmPrefix(prefix) => {
                    self.npm_prefix = prefix;
                    if self.cls.retry_at.is_some() {
                        self.retry_install();
                    }
                }
                Event::Exit => break,
                _ => (),
            }
        }
        self.exit = true;
        self.stop();
    }
}
