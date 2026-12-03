use opencode_tauri_lib::service::{ensure, Mode};

#[tokio::main]
async fn main() {
    match ensure("2.4.3", Mode::Strict).await {
        Ok(info) => println!("url={} version={}", info.url, info.version),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
