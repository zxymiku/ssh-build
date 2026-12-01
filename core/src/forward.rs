use crate::ssh::{AGAIN, Api, Raw};
use crate::{Event, Profile, Worker};
use std::ffi::CString;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};

const BUFFER: usize = 16 * 1024;
const LIMIT: usize = 4;

pub(crate) struct Forward {
    listener: TcpListener,
    target: CString,
    port: u16,
    flows: Vec<Flow>,
}

impl Forward {
    pub(crate) fn bind(worker: &Worker, local: u16, target: Profile) -> io::Result<Self> {
        let result: io::Result<(TcpListener, u16)> = (|| {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, local))?;
            listener.set_nonblocking(true)?;
            let port = listener.local_addr()?.port();
            Ok((listener, port))
        })();
        match result {
            Err(error) => {
                worker.send(Event::ForwardStatus {
                    message: format!("无法监听本地端口（{}）。", error.kind()),
                    local_port: None,
                    failed: true,
                });
                Err(error)
            }
            Ok((listener, port)) => {
                worker.send(Event::ForwardStatus {
                    message: format!("127.0.0.1:{port} → {}", target.endpoint()),
                    local_port: Some(port),
                    failed: false,
                });
                Ok(Self {
                    listener,
                    target: CString::new(target.host).expect("validated host"),
                    port: target.port,
                    flows: Vec::new(),
                })
            }
        }
    }
}

pub(crate) fn tick(forward: &mut Forward, worker: &Worker, api: &'static Api, session: Raw) {
    if forward.flows.len() < LIMIT
        && let Ok((stream, peer)) = forward.listener.accept()
        && stream.set_nonblocking(true).is_ok()
    {
        let channel = unsafe {
            // Opening a forwarded channel is bounded independently of the PTY.
            (api.set_timeout)(session, 1500);
            (api.set_blocking)(session, 1);
            let channel = (api.direct)(
                session,
                forward.target.as_ptr(),
                forward.port.into(),
                c"127.0.0.1".as_ptr(),
                peer.port().into(),
            );
            (api.set_blocking)(session, 0);
            channel
        };
        if channel.is_null() {
            worker.send(Event::ForwardStatus {
                message: "服务器拒绝打开本地转发通道。".into(),
                local_port: forward
                    .listener
                    .local_addr()
                    .ok()
                    .map(|address| address.port()),
                failed: true,
            });
        } else {
            forward.flows.push(Flow::new(api, session, channel, stream));
        }
    }
    forward
        .flows
        .retain_mut(|flow| flow.step().unwrap_or(false));
}

struct Flow {
    api: &'static Api,
    session: Raw,
    channel: Raw,
    tcp: TcpStream,
    outgoing: Pending,
    incoming: Pending,
    local_eof: bool,
    remote_eof: bool,
    sent_eof: bool,
}

impl Flow {
    fn new(api: &'static Api, session: Raw, channel: Raw, tcp: TcpStream) -> Self {
        Self {
            api,
            session,
            channel,
            tcp,
            outgoing: Pending::new(),
            incoming: Pending::new(),
            local_eof: false,
            remote_eof: false,
            sent_eof: false,
        }
    }

    fn step(&mut self) -> io::Result<bool> {
        if self.outgoing.empty() && !self.local_eof {
            match self.tcp.read(&mut self.outgoing.data[..]) {
                Ok(0) => self.local_eof = true,
                Ok(n) => self.outgoing.fill(n),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error),
            }
        }
        if !self.outgoing.empty() {
            let bytes = self.outgoing.bytes();
            let n = unsafe { (self.api.write)(self.channel, 0, bytes.as_ptr(), bytes.len()) };
            if n > 0 {
                self.outgoing.position += n as usize;
            } else if n < 0 && n != AGAIN as isize {
                return Ok(false);
            }
        }
        if self.local_eof && self.outgoing.empty() && !self.sent_eof {
            let code = unsafe { (self.api.send_eof)(self.channel) };
            if code == 0 {
                self.sent_eof = true;
            } else if code != AGAIN {
                return Ok(false);
            }
        }
        if self.incoming.empty() && !self.remote_eof {
            let n = unsafe {
                (self.api.read)(self.channel, 0, self.incoming.data.as_mut_ptr(), BUFFER)
            };
            if n > 0 {
                self.incoming.fill(n as usize);
            } else if n < 0 && n != AGAIN as isize {
                return Ok(false);
            } else if unsafe { (self.api.eof)(self.channel) } != 0 {
                self.remote_eof = true;
                let _ = self.tcp.shutdown(Shutdown::Write);
            }
        }
        if !self.incoming.empty() {
            match self.tcp.write(self.incoming.bytes()) {
                Ok(0) => return Ok(false),
                Ok(n) => self.incoming.position += n,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error),
            }
        }
        Ok(!(self.local_eof && self.remote_eof && self.incoming.empty() && self.outgoing.empty()))
    }
}

impl Drop for Flow {
    fn drop(&mut self) {
        unsafe {
            (self.api.set_timeout)(self.session, 150);
            (self.api.set_blocking)(self.session, 1);
            (self.api.free_channel)(self.channel);
            (self.api.set_blocking)(self.session, 0);
        }
    }
}

struct Pending {
    data: Box<[u8; BUFFER]>,
    position: usize,
    len: usize,
}

impl Pending {
    fn new() -> Self {
        Self {
            data: Box::new([0; BUFFER]),
            position: 0,
            len: 0,
        }
    }
    fn empty(&self) -> bool {
        self.position == self.len
    }
    fn fill(&mut self, len: usize) {
        self.position = 0;
        self.len = len;
    }
    fn bytes(&self) -> &[u8] {
        &self.data[self.position..self.len]
    }
}
