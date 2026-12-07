//! Join the public DHT for 40 s and print the addresses other PCs could use.
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let p = joy_p2p::P2p::start(&"cd".repeat(32), 1, true).await?;
    for i in 0..8 {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let a = p.addresses();
        println!("{}s: {} connections, {} addresses; public: {:?}", (i + 1) * 5, p.connections(), a.len(), a.iter().filter(|x| !x.contains("/192.168.") && !x.contains("/127.0.0.1/") && !x.contains("/172.") && !x.contains("/10.")).collect::<Vec<_>>());
    }
    Ok(())
}
