//! Pokretanje podprocesa sa hvatanjem izlaza.
//! stdin je uvek null: nasledjeni stdin MCP servera zaglavljuje dete (npr. git).
use std::{
    io,
    process::{ExitStatus, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::{Child, Command},
    task::JoinHandle,
};

/// Koliko se ceka ostatak izlaza kada unuk i posle kraja deteta drzi pipe otvoren.
const DRAIN: Duration = Duration::from_secs(2);

#[derive(Clone, Default)]
pub struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Buffer {
    pub fn is_empty(&self) -> bool {
        self.0.lock().unwrap().is_empty()
    }
    /// Uzima sakupljeni tekst. Nedovrsen UTF-8 znak na kraju ostaje za sledece citanje.
    pub fn take(&self, finished: bool) -> String {
        let mut data = self.0.lock().unwrap();
        let end = match std::str::from_utf8(&data) {
            Err(e) if !finished && e.error_len().is_none() => e.valid_up_to(),
            _ => data.len(),
        };
        let taken: Vec<u8> = data.drain(..end).collect();
        String::from_utf8_lossy(&taken).into_owned()
    }
}

fn collect(
    mut source: impl AsyncRead + Unpin + Send + 'static,
    buffer: Buffer,
    cap: usize,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut chunk = vec![0; 16 * 1024];
        while let Ok(n @ 1..) = source.read(&mut chunk).await {
            let mut data = buffer.0.lock().unwrap();
            data.extend_from_slice(&chunk[..n]);
            let excess = data.len().saturating_sub(cap);
            data.drain(..excess);
        }
    })
}

pub struct Running {
    pub child: Child,
    pub stdout: Buffer,
    pub stderr: Buffer,
    readers: Vec<JoinHandle<()>>,
}

/// `cap` je najveci broj neprocitanih bajtova po toku; visak se odbacuje od pocetka.
pub fn spawn(command: &mut Command, cap: usize) -> io::Result<Running> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let mut child = command.spawn()?;
    let (stdout, stderr) = (Buffer::default(), Buffer::default());
    let readers = vec![
        collect(child.stdout.take().unwrap(), stdout.clone(), cap),
        collect(child.stderr.take().unwrap(), stderr.clone(), cap),
    ];
    Ok(Running {
        child,
        stdout,
        stderr,
        readers,
    })
}

impl Running {
    pub async fn drain(&mut self) {
        for reader in self.readers.drain(..) {
            let _ = tokio::time::timeout(DRAIN, reader).await;
        }
    }

    /// Gasi proces i svu njegovu decu.
    pub async fn kill_tree(&mut self) {
        #[cfg(windows)]
        if let Some(pid) = self.child.id() {
            let mut kill = Command::new("taskkill.exe");
            kill.args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdin(Stdio::null())
                .creation_flags(0x0800_0000);
            let _ = tokio::time::timeout(Duration::from_secs(10), kill.output()).await;
        }
        let _ = self.child.start_kill();
        let _ = tokio::time::timeout(DRAIN, self.child.wait()).await;
    }
}

pub struct Output {
    /// None znaci da je isteklo vreme; izlaz tada sadrzi sve do prekida.
    pub status: Option<ExitStatus>,
    pub stdout: String,
    pub stderr: String,
}

pub async fn run(command: &mut Command, timeout: Duration) -> io::Result<Output> {
    let mut running = spawn(command, usize::MAX)?;
    let status = match tokio::time::timeout(timeout, running.child.wait()).await {
        Ok(status) => Some(status?),
        Err(_) => {
            running.kill_tree().await;
            None
        }
    };
    running.drain().await;
    Ok(Output {
        status,
        stdout: running.stdout.take(true),
        stderr: running.stderr.take(true),
    })
}
