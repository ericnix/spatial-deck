//! `spatial-deck-shot` — screenshot da saída do Spatial Deck.
//!
//! Uso (com o desktop rodando via `./run-rust.sh`):
//!
//! ```sh
//! target/debug/spatial-deck-shot                  # grava em ~/Pictures/spatial-deck-<hora>.png
//! target/debug/spatial-deck-shot /tmp/saida.png   # grava no caminho pedido
//! ```
//!
//! O caminho escolhido é impresso na saída padrão (é o que o compositor
//! respondeu em `screenshot_saved`).
//!
//! Por que não `grim`: o grim fala `wlr-screencopy` contra o compositor do
//! sistema; o Spatial Deck é um desktop **aninhado** com compositor próprio e
//! o Smithay 0.7 não implementa esse protocolo. A captura é feita pelo próprio
//! compositor (readback do framebuffer) e este tool só pede via IPC — é o
//! caminho canônico para este projeto.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use anyhow::{bail, Context};

const SOCKET: &str = "/tmp/spatial-deck.sock";
const TIMEOUT: Duration = Duration::from_secs(15);

fn main() {
    if let Err(error) = run() {
        eprintln!("spatial-deck-shot: {error:#}");
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!(
            "uso: spatial-deck-shot [caminho.png]\n\n\
             Sem caminho o compositor escolhe em ~/Pictures.\n\
             O desktop precisa estar rodando (./run-rust.sh)."
        );
        return Ok(());
    }

    let requested = args.first().map(String::as_str).unwrap_or("").to_owned();
    let request = serde_json::json!({
        "type": "screenshot_request",
        "path": requested,
    });

    let mut stream = UnixStream::connect(SOCKET).with_context(|| {
        format!(
            "não achei o socket {SOCKET} — o desktop está rodando? \
             suba com ./run-rust.sh"
        )
    })?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.write_all(format!("{request}\n").as_bytes())?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => bail!("o compositor fechou a conexão antes de responder"),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock
                || error.kind() == std::io::ErrorKind::TimedOut =>
            {
                bail!(
                    "espera de {}s expirou sem resposta — o desktop precisa \
                     estar visível (traga a janela do deck para frente e \
                     tente de novo; com a janela atrás de outra, o loop do \
                     compositor fica bloqueado no swap)",
                    TIMEOUT.as_secs()
                )
            }
            Err(error) => return Err(error.into()),
        }

        let Ok(message) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            continue;
        };
        if message.get("type").and_then(|value| value.as_str()) != Some("screenshot_saved") {
            continue;
        }
        let ok = message.get("ok").and_then(|value| value.as_bool()).unwrap_or(false);
        let path = message
            .get("path")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        if !ok {
            bail!("o compositor não conseguiu gravar o arquivo");
        }
        println!("{path}");
        return Ok(());
    }
}
