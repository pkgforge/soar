use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Instant,
};

use super::*;

#[test]
fn test_client_config_verifies_against_system_roots() {
    let agent = ClientConfig::default().build();
    let tls = agent.config().tls_config();
    assert!(!tls.disable_verification());
    if rustls_native_certs::load_native_certs().certs.is_empty() {
        assert!(matches!(tls.root_certs(), RootCerts::WebPki));
    } else {
        assert!(matches!(tls.root_certs(), RootCerts::Specific(_)));
    }
}

#[test]
fn test_client_config_sets_connect_timeout() {
    let agent = ClientConfig::default().build();
    assert_eq!(agent.config().timeouts().connect, Some(CONNECT_TIMEOUT));
}

#[test]
fn test_client_config_bounds_stalled_reads() {
    let agent = ClientConfig::default().build();
    let timeouts = agent.config().timeouts();
    assert_eq!(timeouts.recv_response, None);
    assert_eq!(timeouts.recv_body, None);
    assert_eq!(timeouts.global, None);
}

/// Serves one response whose body is `chunks`, sleeping `gap` before each.
fn serve_slowly(chunks: usize, gap: Duration) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf);
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", chunks + 1);
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(b"x");
        for _ in 0..chunks {
            thread::sleep(gap);
            if stream.write_all(b"x").is_err() {
                return;
            }
        }
    });
    format!("http://{addr}/")
}

#[test]
fn test_stalled_body_fails_within_bound() {
    let agent = ClientConfig::default().build_with_stall(Duration::from_millis(300));
    let url = serve_slowly(1, Duration::from_secs(5));

    let started = Instant::now();
    let result = agent.get(&url).call().unwrap().body_mut().read_to_vec();
    assert!(result.is_err(), "a stalled body must fail the read");
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[derive(Debug)]
struct FakeTls;

impl Transport for FakeTls {
    fn buffers(&mut self) -> &mut dyn Buffers {
        unimplemented!()
    }

    fn transmit_output(&mut self, _: usize, _: NextTimeout) -> Result<(), ureq::Error> {
        unimplemented!()
    }

    fn await_input(&mut self, _: NextTimeout) -> Result<bool, ureq::Error> {
        unimplemented!()
    }

    fn is_open(&mut self) -> bool {
        true
    }

    fn is_tls(&self) -> bool {
        true
    }
}

#[test]
fn test_stall_transport_keeps_tls() {
    let transport = StallTransport {
        inner: Box::new(FakeTls),
        stall: STALL_TIMEOUT,
    };
    assert!(transport.is_tls(), "https requests would be refused");
}

#[test]
fn test_silent_server_fails_within_bound() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (_stream, _) = listener.accept().unwrap();
        thread::sleep(Duration::from_secs(5));
    });
    let agent = ClientConfig::default().build_with_stall(Duration::from_millis(300));

    let started = Instant::now();
    assert!(agent.get(format!("http://{addr}/")).call().is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn test_slow_body_outlasts_stall_bound() {
    let agent = ClientConfig::default().build_with_stall(Duration::from_secs(1));
    let url = serve_slowly(10, Duration::from_millis(150));

    let body = agent.get(&url).call().unwrap().body_mut().read_to_vec();
    assert_eq!(body.unwrap().len(), 11);
}

#[test]
fn test_client_config_without_proxy_falls_back_to_env() {
    let agent = ClientConfig::default().build();
    assert_eq!(
        agent.config().proxy().is_some(),
        Proxy::try_from_env().is_some()
    );
}

#[test]
fn test_client_config_explicit_proxy_overrides_env() {
    let config = ClientConfig {
        proxy: Some(Proxy::new("http://127.0.0.1:8080").unwrap()),
        ..Default::default()
    };
    let agent = config.build();
    assert_eq!(agent.config().proxy().unwrap().port(), 8080);
}

#[test]
fn test_client_config_ip_family() {
    for family in [IpFamily::Any, IpFamily::Ipv4Only, IpFamily::Ipv6Only] {
        let config = ClientConfig {
            ip_family: family,
            ..Default::default()
        };
        let agent = config.build();
        assert_eq!(agent.config().ip_family(), family);
    }
}
