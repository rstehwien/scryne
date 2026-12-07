//! A TCP forwarder whose connections a test can cut, as a network that drops
//! does.

use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

/// Forwards TCP connections on a local port to a target until `cut` ends
/// the open ones; later connections are forwarded again.
pub struct Forwarder {
    pub port: u16,
    live: Arc<Mutex<Vec<TcpStream>>>,
}

impl Forwarder {
    pub fn to(target: SocketAddr) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let live = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&live);
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let Ok(server) = TcpStream::connect(target) else { continue };
                kept.lock().unwrap().extend([client.try_clone().unwrap(), server.try_clone().unwrap()]);
                for (mut from, mut to) in [(client.try_clone().unwrap(), server.try_clone().unwrap()), (server, client)]
                {
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut from, &mut to);
                        let _ = to.shutdown(Shutdown::Write);
                    });
                }
            }
        });
        Self { port, live }
    }

    /// Ends every open connection.
    pub fn cut(&self) {
        for stream in self.live.lock().unwrap().drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;

    #[test]
    fn a_cut_ends_open_connections_and_later_ones_still_forward() {
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = target.local_addr().unwrap();
        std::thread::spawn(move || {
            for mut stream in target.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut buffer = [0; 64];
                    while let Ok(n) = stream.read(&mut buffer) {
                        if n == 0 || stream.write_all(&buffer[..n]).is_err() {
                            break;
                        }
                    }
                });
            }
        });
        let forwarder = Forwarder::to(address);
        let echo = |stream: &mut TcpStream| {
            stream.write_all(b"ping").unwrap();
            let mut reply = [0; 4];
            stream.read_exact(&mut reply).map(|()| reply)
        };
        let mut first = TcpStream::connect(("127.0.0.1", forwarder.port)).unwrap();
        assert_eq!(echo(&mut first).unwrap(), *b"ping");
        forwarder.cut();
        assert!(echo(&mut first).is_err(), "the cut connection is closed");
        let mut second = TcpStream::connect(("127.0.0.1", forwarder.port)).unwrap();
        assert_eq!(echo(&mut second).unwrap(), *b"ping");
    }
}
