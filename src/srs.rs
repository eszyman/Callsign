//! Control IL2-SRS over the UDP command port its client opens on this PC.
//!
//! That port takes single steps (channel up, channel down), a radio selection,
//! and a volume. It has no "go to channel 5", so a channel is reached by
//! stepping. Newer SRS versions also serve their state as JSON, which says how
//! many steps are needed. Older ones do not, so Callsign steps down to
//! channel 1 and counts up, which only works while SRS does not wrap around.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::config::Command;

/// The highest channel limit an SRS server can set.
pub const MAX_CHANNEL: u8 = 25;
/// Channels in the commands Callsign can add. SRS itself has 12 channel buttons.
const STARTER_CHANNELS: u8 = 12;
const STEP_WAIT: Duration = Duration::from_millis(15);
const STATUS_TIMEOUT: Duration = Duration::from_millis(300);
const SETTLE: Duration = Duration::from_millis(600);

const ACTIVE_RADIO: u8 = 1;
const CHANNEL_UP: u8 = 3;
const CHANNEL_DOWN: u8 = 4;
const SET_VOLUME: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Select { radio: u8 },
    Up { radio: u8 },
    Down { radio: u8 },
    Channel { radio: u8, channel: u8 },
    Volume { radio: u8, percent: u8 },
}

#[derive(Debug, Clone, Copy)]
pub struct Link {
    pub command_port: u16,
    pub status_port: u16,
    /// The pilot says "Wrap Next Radio" is off in SRS.
    pub wrap_off: bool,
}

/// Parse what follows `srs:`, such as `channel:1:5` or `volume:2:50`.
pub fn parse(rest: &str) -> Result<Action, String> {
    let lower = rest.to_ascii_lowercase();
    let parts: Vec<&str> = lower.split(':').map(str::trim).collect();
    let action = match parts.as_slice() {
        ["select", radio] => Action::Select {
            radio: number(radio, 0, 2, "radio")?,
        },
        ["up", radio] => Action::Up {
            radio: number(radio, 1, 2, "radio")?,
        },
        ["down", radio] => Action::Down {
            radio: number(radio, 1, 2, "radio")?,
        },
        ["channel", radio, channel] => Action::Channel {
            radio: number(radio, 1, 2, "radio")?,
            channel: number(channel, 1, MAX_CHANNEL, "channel")?,
        },
        ["volume", radio, percent] => Action::Volume {
            radio: number(radio, 0, 2, "radio")?,
            percent: number(percent, 0, 100, "volume")?,
        },
        _ => {
            return Err(format!(
                "\"srs:{rest}\" isn't an SRS action. Use srs:channel:1:5, srs:up:1, srs:down:1, srs:select:1, or srs:volume:1:50."
            ))
        }
    };
    Ok(action)
}

fn number(text: &str, low: u8, high: u8, what: &str) -> Result<u8, String> {
    text.parse::<u8>()
        .ok()
        .filter(|value| (low..=high).contains(value))
        .ok_or_else(|| format!("SRS {what} \"{text}\" has to be {low} to {high}."))
}

pub fn describe(action: Action) -> String {
    match action {
        Action::Select { radio } => format!("SRS select {}", radio_name(radio)),
        Action::Up { radio } => format!("SRS {} channel up", radio_name(radio)),
        Action::Down { radio } => format!("SRS {} channel down", radio_name(radio)),
        Action::Channel { radio, channel } => {
            format!("SRS {} channel {channel}", radio_name(radio))
        }
        Action::Volume { radio, percent } => {
            format!("SRS {} volume {percent}%", radio_name(radio))
        }
    }
}

fn radio_name(radio: u8) -> String {
    if radio == 0 {
        "intercom".into()
    } else {
        format!("radio {radio}")
    }
}

pub fn run(action: Action, link: Link, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    let port = Port::open(link)?;
    match action {
        Action::Select { radio } => port.send(ACTIVE_RADIO, radio, 0.0)?,
        Action::Up { radio } => port.send(CHANNEL_UP, radio, 0.0)?,
        Action::Down { radio } => port.send(CHANNEL_DOWN, radio, 0.0)?,
        Action::Volume { radio, percent } => {
            port.send(SET_VOLUME, radio, f32::from(percent) / 100.0)?
        }
        Action::Channel { radio, channel } => {
            return go_to_channel(&port, link, radio, channel, cancelled)
        }
    }
    port.check()
}

fn go_to_channel(
    port: &Port,
    link: Link,
    radio: u8,
    channel: u8,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), String> {
    let Some(status) = read_status(link.status_port) else {
        if !link.wrap_off {
            return Err(
                "This SRS version can't tell Callsign its channel. Turn off Wrap Next Radio in SRS, then tick the matching box in Callsign's Setup.".into(),
            );
        }
        port.step(CHANNEL_DOWN, radio, MAX_CHANNEL - 1, cancelled)?;
        port.step(CHANNEL_UP, radio, channel - 1, cancelled)?;
        return port.check();
    };
    let Some(current) = channel_of(&status, radio) else {
        return Err(format!("SRS radio {radio} isn't available right now."));
    };
    let target = i64::from(channel);
    let steps = target.abs_diff(current).min(u64::from(MAX_CHANNEL)) as u8;
    let direction = if target > current {
        CHANNEL_UP
    } else {
        CHANNEL_DOWN
    };
    port.step(direction, radio, steps, cancelled)?;
    port.check()?;
    let deadline = Instant::now() + SETTLE;
    loop {
        let now = read_status(link.status_port).and_then(|status| channel_of(&status, radio));
        if now == Some(target) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(match now {
                Some(now) => format!(
                    "SRS radio {radio} is on channel {now}, not {channel}. The server may allow fewer channels."
                ),
                None => format!("Couldn't confirm that SRS radio {radio} is on channel {channel}."),
            });
        }
        thread::sleep(Duration::from_millis(40));
    }
}

struct Port {
    socket: UdpSocket,
}

impl Port {
    fn open(link: Link) -> Result<Self, String> {
        let open = || -> std::io::Result<UdpSocket> {
            let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?;
            socket.connect((Ipv4Addr::LOCALHOST, link.command_port))?;
            socket.set_read_timeout(Some(Duration::from_millis(60)))?;
            Ok(socket)
        };
        open()
            .map(|socket| Self { socket })
            .map_err(|err| format!("Couldn't open the SRS link. {err}"))
    }

    fn send(&self, command: u8, radio: u8, volume: f32) -> Result<(), String> {
        let message = json!({ "Command": command, "RadioId": radio, "Volume": volume });
        self.socket
            .send(message.to_string().as_bytes())
            .map(|_| ())
            .map_err(|err| describe_error(&err))
    }

    fn step(
        &self,
        command: u8,
        radio: u8,
        count: u8,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(), String> {
        for _ in 0..count {
            if cancelled() {
                return Err("Cancelled.".into());
            }
            self.send(command, radio, 0.0)?;
            thread::sleep(STEP_WAIT);
        }
        Ok(())
    }

    /// SRS never answers. A closed port does, with a refusal, so a read that
    /// only times out means something is listening.
    fn check(&self) -> Result<(), String> {
        match self.socket.recv(&mut [0u8; 16]) {
            Err(err) if is_closed(&err) => Err(describe_error(&err)),
            _ => Ok(()),
        }
    }
}

fn is_closed(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::ConnectionRefused | ErrorKind::ConnectionReset
    )
}

fn describe_error(err: &std::io::Error) -> String {
    if is_closed(err) {
        "SRS isn't listening. Start the SRS client, or check the SRS command port in Setup.".into()
    } else {
        format!("Couldn't reach SRS. {err}")
    }
}

/// `GET /status` from the SRS client. `None` when this SRS doesn't have it.
fn read_status(port: u16) -> Option<Value> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, STATUS_TIMEOUT).ok()?;
    stream.set_read_timeout(Some(STATUS_TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(STATUS_TIMEOUT)).ok()?;
    let request =
        format!("GET /status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).ok()?;
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply).ok()?;
    let reply = String::from_utf8_lossy(&reply);
    let (head, body) = reply.split_once("\r\n\r\n")?;
    if !head.lines().next()?.contains(" 200 ") {
        return None;
    }
    let status: Value = serde_json::from_str(body).ok()?;
    status.get("self")?;
    Some(status)
}

fn channel_of(status: &Value, radio: u8) -> Option<i64> {
    status["self"]["radios"]
        .as_array()?
        .iter()
        .find(|entry| entry["radio"].as_i64() == Some(i64::from(radio)))?["channel"]
        .as_i64()
}

/// Commands for both SRS radios. Ids are given out when they are merged.
pub fn starter_commands() -> Vec<Command> {
    let mut commands = Vec::new();
    let mut add = |name: String, phrases: Vec<String>, sequence: String| {
        commands.push(Command {
            id: 0,
            name,
            group: "SRS radio".into(),
            phrases,
            sequence,
            enabled: true,
        });
    };
    for radio in 1..=2u8 {
        for channel in 1..=STARTER_CHANNELS {
            let mut phrases = vec![format!("radio {radio} channel {channel}")];
            if radio == 1 {
                phrases.push(format!("channel {channel}"));
            }
            add(
                format!("SRS radio {radio}: channel {channel:02}"),
                phrases,
                format!("srs:channel:{radio}:{channel}"),
            );
        }
        for (name, phrases, sequence) in [
            ("channel up", vec!["channel up"], format!("srs:up:{radio}")),
            (
                "channel down",
                vec!["channel down"],
                format!("srs:down:{radio}"),
            ),
            (
                "full volume",
                vec!["full volume"],
                format!("srs:volume:{radio}:100"),
            ),
            (
                "half volume",
                vec!["half volume"],
                format!("srs:volume:{radio}:50"),
            ),
        ] {
            add(
                format!("SRS radio {radio}: {name}"),
                phrases
                    .into_iter()
                    .map(|phrase| format!("radio {radio} {phrase}"))
                    .collect(),
                sequence,
            );
        }
        add(
            format!("SRS radio {radio}: mute"),
            vec![format!("mute radio {radio}")],
            format!("srs:volume:{radio}:0"),
        );
        add(
            format!("SRS radio {radio}: unmute"),
            vec![format!("unmute radio {radio}")],
            format!("srs:volume:{radio}:100"),
        );
        add(
            format!("SRS radio {radio}: select"),
            vec![format!("select radio {radio}")],
            format!("srs:select:{radio}"),
        );
    }
    commands
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
    use std::sync::Arc;

    /// Follows the stepping rules in SRS's RadioHelper.
    struct FakeSrs {
        channel: Arc<AtomicI64>,
        stop: Arc<AtomicBool>,
        link: Link,
    }

    impl FakeSrs {
        fn start(channel: i64, limit: i64, wrap: bool, with_status: bool) -> Self {
            let channel = Arc::new(AtomicI64::new(channel));
            let stop = Arc::new(AtomicBool::new(false));
            let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            udp.set_read_timeout(Some(Duration::from_millis(50)))
                .unwrap();
            let command_port = udp.local_addr().unwrap().port();
            let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let status_port = tcp.local_addr().unwrap().port();
            let (state, done) = (channel.clone(), stop.clone());
            thread::spawn(move || {
                let mut buffer = [0u8; 512];
                while !done.load(Ordering::SeqCst) {
                    let Ok(size) = udp.recv(&mut buffer) else {
                        continue;
                    };
                    let message: Value = serde_json::from_slice(&buffer[..size]).unwrap();
                    assert_eq!(message["RadioId"], 1);
                    let now = state.load(Ordering::SeqCst);
                    let next = match message["Command"].as_u64().unwrap() as u8 {
                        CHANNEL_UP if now + 1 > limit => {
                            if wrap {
                                1
                            } else {
                                limit
                            }
                        }
                        CHANNEL_UP => now + 1,
                        CHANNEL_DOWN if now - 1 < 1 => {
                            if wrap {
                                limit
                            } else {
                                1
                            }
                        }
                        CHANNEL_DOWN => now - 1,
                        _ => now,
                    };
                    state.store(next, Ordering::SeqCst);
                }
            });
            if with_status {
                let state = channel.clone();
                thread::spawn(move || {
                    for stream in tcp.incoming() {
                        let mut stream = stream.unwrap();
                        let _ = stream.read(&mut [0u8; 1024]);
                        let body = json!({ "self": { "radios": [
                            { "radio": 0, "channel": -1 },
                            { "radio": 1, "channel": state.load(Ordering::SeqCst) },
                        ] } });
                        let _ = write!(stream, "HTTP/1.1 200 OK\r\n\r\n{body}");
                    }
                });
            }
            Self {
                channel,
                stop,
                link: Link {
                    command_port,
                    status_port,
                    wrap_off: !wrap,
                },
            }
        }

        fn go(&self, channel: u8) -> Result<(), String> {
            run(Action::Channel { radio: 1, channel }, self.link, &|| false)
        }

        fn channel(&self) -> i64 {
            thread::sleep(Duration::from_millis(60));
            self.channel.load(Ordering::SeqCst)
        }
    }

    impl Drop for FakeSrs {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn actions_parse_and_bad_ones_explain_themselves() {
        assert_eq!(
            parse("channel:1:5"),
            Ok(Action::Channel {
                radio: 1,
                channel: 5
            })
        );
        assert_eq!(parse("Select:0"), Ok(Action::Select { radio: 0 }));
        assert!(parse("channel:1:26").is_err());
        assert!(parse("up:0").is_err());
        assert!(parse("mute:1").unwrap_err().contains("srs:volume"));
    }

    #[test]
    fn status_reaches_a_channel_even_when_srs_wraps() {
        let srs = FakeSrs::start(4, 12, true, true);
        srs.go(9).unwrap();
        assert_eq!(srs.channel(), 9);
        srs.go(2).unwrap();
        assert_eq!(srs.channel(), 2);
    }

    #[test]
    fn a_channel_over_the_server_limit_is_reported() {
        let srs = FakeSrs::start(4, 5, false, true);
        let err = srs.go(9).unwrap_err();
        assert!(err.contains("is on channel 5"), "{err}");
    }

    #[test]
    fn older_srs_counts_up_from_channel_one() {
        let srs = FakeSrs::start(7, 12, false, false);
        srs.go(5).unwrap();
        assert_eq!(srs.channel(), 5);
    }

    #[test]
    fn older_srs_that_may_wrap_is_left_alone() {
        let srs = FakeSrs::start(7, 12, true, false);
        assert!(srs.go(5).unwrap_err().contains("Wrap Next Radio"));
        assert_eq!(srs.channel(), 7);
    }

    #[test]
    fn a_closed_port_says_srs_is_not_listening() {
        let port = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let link = Link {
            command_port: port,
            status_port: port,
            wrap_off: true,
        };
        let err = run(Action::Select { radio: 1 }, link, &|| false).unwrap_err();
        assert!(err.contains("isn't listening"), "{err}");
    }

    #[test]
    fn starter_phrases_pick_the_right_command_beside_the_korea_list() {
        let mut commands = crate::config::korea_builtin_commands();
        let mut next_id = 10_000;
        crate::config::merge_commands(&mut commands, &mut next_id, starter_commands());
        let entries: Vec<_> = commands
            .iter()
            .map(|command| crate::match_cmd::Entry {
                name: &command.name,
                phrases: &command.phrases,
                enabled: command.enabled,
            })
            .collect();
        let opts = crate::match_cmd::MatchOpts {
            token_floor: 0.84,
            max_extra: 4,
        };
        for (heard, sequence) in [
            ("Channel five.", "srs:channel:1:5"),
            ("Channel 12", "srs:channel:1:12"),
            ("Channel eleven", "srs:channel:1:11"),
            ("Radio two, channel five.", "srs:channel:2:5"),
            ("Radio one channel up", "srs:up:1"),
            ("Mute radio two", "srs:volume:2:0"),
            ("Unmute radio two", "srs:volume:2:100"),
            ("Select radio one", "srs:select:1"),
            ("Next channel", "ralt+home"),
        ] {
            let hit = crate::match_cmd::best_match(&entries, heard, opts).unwrap();
            assert_eq!(commands[hit.index].sequence, sequence, "{heard}");
            crate::keys::parse_sequence(&commands[hit.index].sequence).unwrap();
        }
    }
}
