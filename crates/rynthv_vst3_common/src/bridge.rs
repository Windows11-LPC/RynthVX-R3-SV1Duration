use rynthvx::{
    model::{Meter, Tempo, TimeAxis},
    plugin::{AraBridgeUiStatus, HostMeterPoint, HostTempoPoint, PluginHostBridge, UiBridgeEvent},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

/// Exact JUCE InterprocessConnection framing magic used by the ARA Bridge IPC protocol.
pub const IPC_HEADER_MAGIC: u32 = 0xf2b4_9e2c;
pub const IPC_PORT_START: u16 = 40219; // 0x9d1b
pub const IPC_PORT_END: u16 = 40234; // 0x9d2a

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeMessage {
    pub command: String,
    #[serde(default)]
    pub host_name: Option<String>,
    #[serde(default)]
    pub document_attached: Option<bool>,
    #[serde(default)]
    pub playing: Option<bool>,
    #[serde(default)]
    pub seconds: Option<f64>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub start: Option<f64>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub tempos: Vec<HostTempoPoint>,
    #[serde(default)]
    pub meters: Vec<HostMeterPoint>,
}

impl BridgeMessage {
    pub fn encode_frame(&self) -> Option<Vec<u8>> {
        let payload = serde_json::to_vec(self).ok()?;
        let len = u32::try_from(payload.len()).ok()?;
        let mut frame = Vec::with_capacity(8 + payload.len());
        frame.extend_from_slice(&IPC_HEADER_MAGIC.to_le_bytes());
        frame.extend_from_slice(&len.to_le_bytes());
        frame.extend_from_slice(&payload);
        Some(frame)
    }

    pub fn try_decode_from(stream: &mut TcpStream) -> std::io::Result<Option<Self>> {
        let mut hdr = [0_u8; 8];
        match stream.read_exact(&mut hdr) {
            Ok(()) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Ok(None);
            }
            Err(e) => return Err(e),
        }
        let magic = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
        let len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
        if magic != IPC_HEADER_MAGIC || len > 16 * 1024 * 1024 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Invalid ARA Bridge frame magic/length",
            ));
        }
        let mut payload = vec![0_u8; len];
        stream.read_exact(&mut payload)?;
        serde_json::from_slice(&payload)
            .map(Some)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

#[derive(Clone, Debug)]
pub enum AraPlaybackDispatch {
    SetPlayback(bool),
    SetPlayhead(f64),
    SetLoopEnabled(bool),
    SetLoopRange { start: f64, duration: f64 },
}

pub struct AraBridgeServer {
    port: u16,
    stop: Arc<AtomicBool>,
    tx_broadcast: mpsc::Sender<BridgeMessage>,
    handle: Option<thread::JoinHandle<()>>,
}

impl AraBridgeServer {
    pub fn start(
        host_name: String,
        on_playback: Arc<dyn Fn(AraPlaybackDispatch) + Send + Sync>,
    ) -> Option<Self> {
        Self::start_in_range(IPC_PORT_START..=IPC_PORT_END, host_name, on_playback)
    }

    pub fn start_in_range(
        ports: std::ops::RangeInclusive<u16>,
        host_name: String,
        on_playback: Arc<dyn Fn(AraPlaybackDispatch) + Send + Sync>,
    ) -> Option<Self> {
        let mut listener = None;
        let mut bound_port = 0;
        for port in ports {
            if let Ok(l) = TcpListener::bind(("127.0.0.1", port)) {
                let _ = l.set_nonblocking(true);
                listener = Some(l);
                bound_port = port;
                break;
            }
        }
        let listener = listener?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let (tx_broadcast, rx_broadcast) = mpsc::channel::<BridgeMessage>();
        let latest_time_axis = Arc::new(Mutex::new(None::<BridgeMessage>));
        let latest_attached = Arc::new(AtomicBool::new(false));

        let handle = thread::Builder::new()
            .name("rynthv-ara-bridge-server".into())
            .spawn(move || {
                let mut clients: Vec<TcpStream> = Vec::new();
                while !stop_flag.load(Ordering::Acquire) {
                    while let Ok((stream, _)) = listener.accept() {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(5)));
                        let _ = stream.set_nodelay(true);
                        let attached = latest_attached.load(Ordering::Acquire);
                        let hello = BridgeMessage {
                            command: if attached {
                                "documentControllerAttached".into()
                            } else {
                                "heartbeat".into()
                            },
                            host_name: Some(host_name.clone()),
                            document_attached: Some(attached),
                            playing: None,
                            seconds: None,
                            enabled: None,
                            start: None,
                            duration: None,
                            tempos: Vec::new(),
                            meters: Vec::new(),
                        };
                        let mut s = stream;
                        if let Some(frame) = hello.encode_frame() {
                            let _ = s.write_all(&frame);
                        }
                        if let Ok(guard) = latest_time_axis.lock()
                            && let Some(msg) = guard.as_ref()
                            && let Some(frame) = msg.encode_frame()
                        {
                            let _ = s.write_all(&frame);
                        }
                        clients.push(s);
                    }

                    while let Ok(msg) = rx_broadcast.try_recv() {
                        if msg.command == "documentControllerAttached" {
                            latest_attached.store(true, Ordering::Release);
                        } else if msg.command == "documentControllerUnattached" {
                            latest_attached.store(false, Ordering::Release);
                        } else if msg.command == "requestPluginTimeAxisUpdate"
                            && let Ok(mut slot) = latest_time_axis.lock()
                        {
                            *slot = Some(msg.clone());
                        }
                        if let Some(frame) = msg.encode_frame() {
                            clients.retain_mut(|c| c.write_all(&frame).is_ok());
                        }
                    }

                    let mut i = 0;
                    while i < clients.len() {
                        let mut drop_client = false;
                        loop {
                            match BridgeMessage::try_decode_from(&mut clients[i]) {
                                Ok(Some(msg)) => match msg.command.as_str() {
                                    "heartbeat" => {
                                        let attached = latest_attached.load(Ordering::Acquire);
                                        let pong = BridgeMessage {
                                            command: "heartbeat".into(),
                                            host_name: Some(host_name.clone()),
                                            document_attached: Some(attached),
                                            playing: None,
                                            seconds: None,
                                            enabled: None,
                                            start: None,
                                            duration: None,
                                            tempos: Vec::new(),
                                            meters: Vec::new(),
                                        };
                                        if let Some(f) = pong.encode_frame()
                                            && clients[i].write_all(&f).is_err()
                                        {
                                            drop_client = true;
                                            break;
                                        }
                                    }
                                    "requestHostPlayback" => {
                                        if let Some(playing) = msg.playing {
                                            on_playback(AraPlaybackDispatch::SetPlayback(playing));
                                        }
                                    }
                                    "requestHostPlayheadPosition" => {
                                        if let Some(sec) = msg.seconds {
                                            on_playback(AraPlaybackDispatch::SetPlayhead(sec));
                                        }
                                    }
                                    "requestHostLoop" => {
                                        if let Some(en) = msg.enabled {
                                            on_playback(AraPlaybackDispatch::SetLoopEnabled(en));
                                        }
                                    }
                                    "requestHostLoopRange" => {
                                        if let (Some(start), Some(duration)) =
                                            (msg.start, msg.duration)
                                        {
                                            on_playback(AraPlaybackDispatch::SetLoopRange {
                                                start,
                                                duration,
                                            });
                                        }
                                    }
                                    _ => {}
                                },
                                Ok(None) => break,
                                Err(_) => {
                                    drop_client = true;
                                    break;
                                }
                            }
                        }
                        if drop_client {
                            clients.swap_remove(i);
                        } else {
                            i += 1;
                        }
                    }
                    thread::sleep(Duration::from_millis(12));
                }
            })
            .ok();

        Some(Self {
            port: bound_port,
            stop,
            tx_broadcast,
            handle,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn notify_document_attached(&self, attached: bool, host_name: &str) {
        let _ = self.tx_broadcast.send(BridgeMessage {
            command: if attached {
                "documentControllerAttached".into()
            } else {
                "documentControllerUnattached".into()
            },
            host_name: Some(host_name.to_owned()),
            document_attached: Some(attached),
            playing: None,
            seconds: None,
            enabled: None,
            start: None,
            duration: None,
            tempos: Vec::new(),
            meters: Vec::new(),
        });
    }

    pub fn broadcast_time_axis(&self, host_name: &str, time: &TimeAxis) {
        let tempos = time
            .tempo
            .iter()
            .map(|Tempo { position, bpm, .. }| HostTempoPoint {
                position_quarters: rynthvx::model::beats(*position),
                bpm: *bpm,
            })
            .collect();
        let meters = time
            .meter
            .iter()
            .map(
                |Meter {
                     index,
                     numerator,
                     denominator,
                     ..
                 }| HostMeterPoint {
                    bar_index: *index,
                    numerator: *numerator,
                    denominator: *denominator,
                },
            )
            .collect();
        let _ = self.tx_broadcast.send(BridgeMessage {
            command: "requestPluginTimeAxisUpdate".into(),
            host_name: Some(host_name.to_owned()),
            document_attached: Some(true),
            playing: None,
            seconds: None,
            enabled: None,
            start: None,
            duration: None,
            tempos,
            meters,
        });
    }
}

impl Drop for AraBridgeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

pub struct AraBridgeClient {
    stop: Arc<AtomicBool>,
    tx_outbound: mpsc::Sender<BridgeMessage>,
    handle: Option<thread::JoinHandle<()>>,
}

impl AraBridgeClient {
    pub fn start(bridge: Arc<PluginHostBridge>) -> Self {
        Self::start_in_range(IPC_PORT_START..=IPC_PORT_END, bridge)
    }

    pub fn start_in_range(
        ports: std::ops::RangeInclusive<u16>,
        bridge: Arc<PluginHostBridge>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let (tx_outbound, rx_outbound) = mpsc::channel::<BridgeMessage>();
        let port_list: Vec<u16> = ports.collect();

        let handle = thread::Builder::new()
            .name("rynthv-ara-bridge-client".into())
            .spawn(move || {
                let mut stream: Option<(TcpStream, u16)> = None;
                let mut last_heartbeat = std::time::Instant::now();
                while !stop_flag.load(Ordering::Acquire) {
                    let is_fl_host = bridge
                        .capabilities
                        .read()
                        .is_ok_and(|c| c.is_fl_studio());
                    let enabled = bridge
                        .saved_state
                        .read()
                        .is_ok_and(|s| s.session_configuration.ara_bridge_enabled);
                    if !enabled || is_fl_host {
                        stream = None;
                        set_status(&bridge, AraBridgeUiStatus::Disabled);
                        while rx_outbound.try_recv().is_ok() {}
                        thread::sleep(Duration::from_millis(120));
                        continue;
                    }

                    if stream.is_none() {
                        set_status(&bridge, AraBridgeUiStatus::Searching);
                        for &port in &port_list {
                            if stop_flag.load(Ordering::Acquire) {
                                break;
                            }
                            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
                            if let Ok(s) = TcpStream::connect_timeout(&addr, Duration::from_millis(35))
                            {
                                let _ = s.set_read_timeout(Some(Duration::from_millis(5)));
                                let _ = s.set_nodelay(true);
                                set_status(
                                    &bridge,
                                    AraBridgeUiStatus::Connected {
                                        host_name: "ARA2 Bridge".into(),
                                        document_attached: false,
                                        port,
                                    },
                                );
                                stream = Some((s, port));
                                last_heartbeat = std::time::Instant::now();
                                break;
                            }
                        }
                    }

                    if let Some((s, port)) = &mut stream {
                        let current_port = *port;
                        while let Ok(msg) = rx_outbound.try_recv() {
                            if let Some(frame) = msg.encode_frame()
                                && s.write_all(&frame).is_err()
                            {
                                stream = None;
                                break;
                            }
                        }
                        if let Some((s, _)) = &mut stream {
                            if last_heartbeat.elapsed() > Duration::from_secs(1) {
                                last_heartbeat = std::time::Instant::now();
                                let ping = BridgeMessage {
                                    command: "heartbeat".into(),
                                    host_name: None,
                                    document_attached: None,
                                    playing: None,
                                    seconds: None,
                                    enabled: None,
                                    start: None,
                                    duration: None,
                                    tempos: Vec::new(),
                                    meters: Vec::new(),
                                };
                                if let Some(frame) = ping.encode_frame()
                                    && s.write_all(&frame).is_err()
                                {
                                    stream = None;
                                    continue;
                                }
                            }
                            loop {
                                match BridgeMessage::try_decode_from(s) {
                                    Ok(Some(msg)) => {
                                        handle_client_message(&bridge, current_port, msg);
                                    }
                                    Ok(None) => break,
                                    Err(_) => {
                                        stream = None;
                                        break;
                                    }
                                }
                            }
                        }
                        thread::sleep(Duration::from_millis(15));
                    } else {
                        while rx_outbound.try_recv().is_ok() {}
                        thread::sleep(Duration::from_millis(250));
                    }
                }
            })
            .ok();

        Self {
            stop,
            tx_outbound,
            handle,
        }
    }

    pub fn send(&self, msg: BridgeMessage) {
        let _ = self.tx_outbound.send(msg);
    }

    pub fn request_playback(&self, playing: bool) {
        self.send(BridgeMessage {
            command: "requestHostPlayback".into(),
            host_name: None,
            document_attached: None,
            playing: Some(playing),
            seconds: None,
            enabled: None,
            start: None,
            duration: None,
            tempos: Vec::new(),
            meters: Vec::new(),
        });
    }

    pub fn request_playhead(&self, seconds: f64) {
        self.send(BridgeMessage {
            command: "requestHostPlayheadPosition".into(),
            host_name: None,
            document_attached: None,
            playing: None,
            seconds: Some(seconds),
            enabled: None,
            start: None,
            duration: None,
            tempos: Vec::new(),
            meters: Vec::new(),
        });
    }

    pub fn request_loop_enabled(&self, enabled: bool) {
        self.send(BridgeMessage {
            command: "requestHostLoop".into(),
            host_name: None,
            document_attached: None,
            playing: None,
            seconds: None,
            enabled: Some(enabled),
            start: None,
            duration: None,
            tempos: Vec::new(),
            meters: Vec::new(),
        });
    }

    pub fn request_loop_range(&self, start: f64, duration: f64) {
        self.send(BridgeMessage {
            command: "requestHostLoopRange".into(),
            host_name: None,
            document_attached: None,
            playing: None,
            seconds: None,
            enabled: None,
            start: Some(start),
            duration: Some(duration),
            tempos: Vec::new(),
            meters: Vec::new(),
        });
    }
}

impl Drop for AraBridgeClient {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn set_status(bridge: &Arc<PluginHostBridge>, status: AraBridgeUiStatus) {
    let changed = bridge
        .ara_bridge_status
        .read()
        .is_ok_and(|cur| *cur != status);
    if changed {
        if let Ok(mut slot) = bridge.ara_bridge_status.write() {
            *slot = status;
        }
        bridge.request_repaint();
    }
}

fn handle_client_message(bridge: &Arc<PluginHostBridge>, port: u16, msg: BridgeMessage) {
    match msg.command.as_str() {
        "heartbeat" | "documentControllerAttached" | "documentControllerUnattached" => {
            let attached = if msg.command == "documentControllerAttached" {
                true
            } else if msg.command == "documentControllerUnattached" {
                false
            } else {
                msg.document_attached.unwrap_or(false)
            };
            let host_name = msg.host_name.unwrap_or_else(|| "ARA2 Host".into());
            set_status(
                bridge,
                AraBridgeUiStatus::Connected {
                    host_name,
                    document_attached: attached,
                    port,
                },
            );
        }
        "requestPluginTimeAxisUpdate" => {
            if let Ok(mut transport) = bridge.transport.write() {
                if !msg.tempos.is_empty() {
                    transport.ara_tempo_map = msg.tempos;
                }
                if !msg.meters.is_empty() {
                    transport.ara_meter_map = msg.meters;
                }
                let snapshot = transport.clone();
                drop(transport);
                bridge.push_ui_event(UiBridgeEvent::HostTempoUpdated(snapshot));
            }
        }
        _ => {}
    }
}
