//! Two PCs on one machine, B reaching A only through A's public relay
//! addresses (no local ones): `relay_pair`.
use tokio::io::{AsyncReadExt, AsyncWriteExt};
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let echo = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = echo.local_addr()?.port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = echo.accept().await {
            tokio::spawn(async move {
                let mut b = [0u8; 5];
                if s.read_exact(&mut b).await.is_ok() {
                    let _ = s.write_all(b"pong:").await;
                    let _ = s.write_all(&b).await;
                }
            });
        }
    });
    let a = joy_p2p::P2p::start(&"a1".repeat(32), port, true).await?;
    let b = joy_p2p::P2p::start(&"b2".repeat(32), 1, true).await?;
    let relayed = loop {
        let r: Vec<String> = a.addresses().into_iter().filter(|x| x.contains("p2p-circuit")).collect();
        if !r.is_empty() {
            break r;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    };
    println!("A {} relayed via {:?}", a.peer_id(), relayed);
    let t = std::time::Instant::now();
    let lp = b.port_for(&a.peer_id(), &relayed).await?;
    let mut c = tokio::net::TcpStream::connect(("127.0.0.1", lp)).await?;
    c.write_all(b"hello").await?;
    let mut out = [0u8; 10];
    tokio::time::timeout(std::time::Duration::from_secs(60), c.read_exact(&mut out)).await??;
    println!("B got {:?} through the relay in {:?}", std::str::from_utf8(&out)?, t.elapsed());
    Ok(())
}
