//! An injected serial backend serves both the port list and `open`. It lives in its own test binary
//! because the backend is set once per process.
use control_station_transport::{
    list_serial_ports, open, set_serial_backend, BoxFuture, Connection, Endpoint, SerialBackend,
    SerialPortInfo, TransportError,
};

struct Fake;

impl SerialBackend for Fake {
    fn list(&self) -> Vec<SerialPortInfo> {
        vec![SerialPortInfo {
            name: "usb#0".into(),
            description: "Fake autopilot".into(),
            vid: Some(1),
            pid: Some(2),
        }]
    }

    fn open<'a>(
        &'a self,
        port: &'a str,
        baud: u32,
    ) -> BoxFuture<'a, Result<Connection, TransportError>> {
        Box::pin(async move {
            if port != "usb#0" || baud != 115_200 {
                return Err(TransportError::Io("no such port".into()));
            }
            // An echo: what is written comes back.
            let (reader, writer) = tokio::io::simplex(64);
            Ok(Connection::from_io(reader, writer, "backend"))
        })
    }
}

#[tokio::test]
async fn injected_backend_replaces_the_system_ports() {
    assert!(set_serial_backend(Fake));
    assert!(!set_serial_backend(Fake), "only the first backend counts");
    assert_eq!(list_serial_ports()[0].name, "usb#0");

    let mut connection = open(&Endpoint::Serial {
        port: "usb#0".into(),
        baud: 115_200,
    })
    .await
    .unwrap();
    assert_eq!(connection.description, "usb#0 @ 115200");
    connection.writer.write(b"hi").await.unwrap();
    let mut buf = [0u8; 8];
    assert_eq!(connection.reader.read(&mut buf).await.unwrap(), 2);
    assert_eq!(&buf[..2], b"hi");

    let missing = open(&Endpoint::Serial {
        port: "usb#9".into(),
        baud: 115_200,
    })
    .await;
    assert!(matches!(missing, Err(TransportError::Io(_))));
}
