//! Minimal iroh dial probe for the P3 Phase 3 direct transport
//! (docs/15). Binds two endpoints in one process and dials the
//! server endpoint by an explicit [`EndpointAddr`], isolating iroh
//! from the engine's TLS/tunnel stack.
//!
//! Modes (first argument):
//! - `ip`    - relay disabled, IP candidates only
//! - `full`  - relays enabled, IP + relay candidates (production path)
//! - `relay` - relays enabled, relay candidate only
//!
//! Traces are enabled with `ET_TRACE=1` (iroh + noq at debug).
//! Run: `cargo run -p transfer-core --features direct-iroh --example dial_probe -- ip`

use futures_util::StreamExt;
use iroh::endpoint::{default_relay_mode, presets, RelayMode};
use iroh::{Endpoint, EndpointAddr, SecretKey};
use std::time::Duration;

const ALPN: &[u8] = b"et-dial-probe/1";

fn init_tracing() {
    if std::env::var("ET_TRACE").as_deref() != Ok("1") {
        return;
    }
    use tracing_subscriber::filter::{LevelFilter, Targets};
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;
    let filter = Targets::new()
        .with_target("iroh", LevelFilter::DEBUG)
        .with_target("noq", LevelFilter::DEBUG)
        .with_target("iroh_relay", LevelFilter::DEBUG)
        .with_default(LevelFilter::WARN);
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .try_init();
}

async fn bind(key: [u8; 32], relay: bool) -> anyhow::Result<Endpoint> {
    let builder = Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::from_bytes(&key))
        .alpns(vec![ALPN.to_vec()])
        .relay_mode(if relay {
            default_relay_mode()
        } else {
            RelayMode::Disabled
        });
    let ep = builder.bind().await?;
    if relay {
        match tokio::time::timeout(Duration::from_secs(10), ep.online()).await {
            Ok(()) => {}
            Err(_) => eprintln!("PROBE online() timed out"),
        }
    } else {
        // Let the initial direct-address report populate `addr()`.
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    Ok(ep)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();
    let mode = std::env::args().nth(1).unwrap_or_else(|| "full".into());
    let relay = mode != "ip";
    let ep1 = bind([7u8; 32], relay).await?;
    let ep2 = bind([9u8; 32], relay).await?;

    let mut addr: EndpointAddr = ep1.addr();
    match mode.as_str() {
        "ip" => addr.addrs.retain(|a| a.is_ip()),
        "relay" => addr.addrs.retain(|a| a.is_relay()),
        _ => {}
    }
    eprintln!(
        "PROBE mode={mode} server={} addrs={:?}",
        ep1.id(),
        addr.addrs.iter().collect::<Vec<_>>()
    );
    anyhow::ensure!(!addr.is_empty(), "no candidates after filtering");

    // `delayed` mirrors the engine's current serve flow: do not accept
    // until the client's connect has resolved, to check whether the
    // server accept is required for the handshake to complete.
    if mode == "delayed" {
        eprintln!("PROBE dialing before accept");
        match tokio::time::timeout(Duration::from_secs(15), ep2.connect(addr, ALPN)).await {
            Ok(Ok(conn)) => {
                eprintln!("PROBE CONNECTED-before-accept remote={}", conn.remote_id());
                conn.close(0u32.into(), b"done");
            }
            Ok(Err(e)) => eprintln!("PROBE connect error: {e:#}"),
            Err(_) => eprintln!("PROBE connect timeout (no accept)"),
        }
        eprintln!("PROBE now accepting");
        let _ = tokio::time::timeout(Duration::from_secs(3), ep1.accept()).await;
        ep2.close().await;
        ep1.close().await;
        return Ok(());
    }

    let accept = tokio::spawn({
        let ep1 = ep1.clone();
        async move {
            match tokio::time::timeout(Duration::from_secs(30), ep1.accept()).await {
                Ok(Some(incoming)) => {
                    eprintln!("PROBE incoming");
                    match incoming.accept() {
                        Ok(accepting) => match accepting.await {
                            Ok(conn) => {
                                eprintln!("PROBE accepted alpn={:?}", conn.alpn());
                                let _ =
                                    tokio::time::timeout(Duration::from_secs(5), conn.closed())
                                        .await;
                            }
                            Err(e) => eprintln!("PROBE accept handshake error: {e:#}"),
                        },
                        Err(e) => eprintln!("PROBE accept refused: {e:#}"),
                    }
                }
                Ok(None) => eprintln!("PROBE endpoint closed"),
                Err(_) => eprintln!("PROBE accept timed out"),
            }
        }
    });

    match tokio::time::timeout(Duration::from_secs(25), ep2.connect(addr, ALPN)).await {
        Ok(Ok(conn)) => {
            eprintln!(
                "PROBE CONNECTED remote={} alpn={:?}",
                conn.remote_id(),
                conn.alpn()
            );
            let mut events = conn.path_events();
            let _ = tokio::time::timeout(Duration::from_secs(3), async {
                while let Some(ev) = events.next().await {
                    eprintln!("PROBE path event: {ev:?}");
                }
            })
            .await;
            conn.close(0u32.into(), b"done");
        }
        Ok(Err(e)) => eprintln!("PROBE connect error: {e:#}"),
        Err(_) => eprintln!("PROBE connect timeout"),
    }

    let _ = tokio::time::timeout(Duration::from_secs(3), accept).await;
    ep2.close().await;
    ep1.close().await;
    Ok(())
}
