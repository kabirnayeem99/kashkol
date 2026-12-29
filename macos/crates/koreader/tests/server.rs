use kashkol_koreader::{Error, ServerConfig, WirelessServer};
use std::net::UdpSocket;
use std::time::Duration;

#[test]
fn answers_searching_devices_and_stops() {
    let server = WirelessServer::start(ServerConfig {
        port: Some(0),
        password: String::new(),
        library_name: "a (b);1,2".into(),
        library_uuid: String::new(),
        discoverable: true,
    })
    .unwrap();
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    socket
        .send_to(b"hello", ("127.0.0.1", server.discovery_port().unwrap()))
        .unwrap();
    let mut buf = [0; 200];
    let n = socket.recv(&mut buf).unwrap();
    assert_eq!(
        std::str::from_utf8(&buf[..n]).unwrap(),
        format!(
            "calibre wireless device client (on a b12);0,{}",
            server.port()
        )
    );

    let stopper = server.stopper();
    let waiting = std::thread::spawn(move || server.accept().map(|_| ()));
    stopper.stop();
    assert!(matches!(waiting.join().unwrap(), Err(Error::Stopped)));
}
