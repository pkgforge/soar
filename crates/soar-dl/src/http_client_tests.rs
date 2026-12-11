use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Instant,
};

use super::*;

#[test]
fn test_client_config_default() {
    let config = ClientConfig::default();
    assert_eq!(config.user_agent, Some("pkgforge/soar".to_string()));
    assert!(config.proxy.is_none());
    assert!(config.headers.is_none());
    assert!(config.timeout.is_none());
    assert_eq!(config.ip_family, IpFamily::Any);
}

#[test]
fn test_client_config_build() {
    let config = ClientConfig::default();
    let agent = config.build();
    // Just verify it builds without panicking
    let _ = agent;
}

#[test]
fn test_client_config_with_timeout() {
    let config = ClientConfig {
        user_agent: Some("test-agent".to_string()),
        proxy: None,
        headers: None,
        timeout: Some(Duration::from_secs(30)),
        ip_family: IpFamily::Any,
    };
    let agent = config.build();
    let _ = agent;
}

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

#[test]
fn test_shared_agent_new() {
    let agent = SharedAgent::new();
    let _ = agent;
}

#[test]
fn test_shared_agent_get() {
    let agent = SharedAgent::new();
    let req = agent.get("https://example.com");
    // Verify the request builder was created
    let _ = req;
}

#[test]
fn test_shared_agent_post() {
    let agent = SharedAgent::new();
    let req = agent.post("https://example.com");
    let _ = req;
}

#[test]
fn test_shared_agent_put() {
    let agent = SharedAgent::new();
    let req = agent.put("https://example.com");
    let _ = req;
}

#[test]
fn test_shared_agent_delete() {
    let agent = SharedAgent::new();
    let req = agent.delete("https://example.com");
    let _ = req;
}

#[test]
fn test_shared_agent_head() {
    let agent = SharedAgent::new();
    let req = agent.head("https://example.com");
    let _ = req;
}

#[test]
fn test_configure_http_client() {
    configure_http_client(|cfg| {
        cfg.user_agent = Some("custom-agent/1.0".to_string());
    });

    // Verify configuration was applied by checking we can still create requests
    let agent = SharedAgent::new();
    let _ = agent.get("https://example.com");
}

#[test]
fn test_configure_http_client_timeout() {
    configure_http_client(|cfg| {
        cfg.timeout = Some(Duration::from_secs(10));
    });

    let agent = SharedAgent::new();
    let _ = agent.get("https://example.com");
}

#[test]
fn test_shared_agent_clone() {
    let agent1 = SharedAgent::new();
    let agent2 = agent1.clone();

    // Both should work
    let _ = agent1.get("https://example.com");
    let _ = agent2.get("https://example.com");
}

#[test]
fn test_shared_agent_default() {
    let agent = SharedAgent;
    let _ = agent.get("https://example.com");
}

#[test]
fn test_apply_headers_none() {
    let agent: ureq::Agent = ureq::Agent::config_builder().build().into();
    let req = agent.get("https://example.com");
    let req = apply_headers(req, &None);
    let _ = req;
}

#[test]
fn test_apply_headers_some() {
    let agent: ureq::Agent = ureq::Agent::config_builder().build().into();
    let req = agent.get("https://example.com");

    let mut headers = ureq::http::HeaderMap::new();
    headers.insert(
        ureq::http::header::USER_AGENT,
        ureq::http::HeaderValue::from_static("test-agent"),
    );

    let req = apply_headers(req, &Some(headers));
    let _ = req;
}

#[test]
fn test_client_config_clone() {
    let config1 = ClientConfig::default();
    let config2 = config1.clone();

    assert_eq!(config1.user_agent, config2.user_agent);
}

#[test]
fn test_client_config_debug() {
    let config = ClientConfig::default();
    let debug = format!("{:?}", config);
    assert!(debug.contains("ClientConfig"));
}
